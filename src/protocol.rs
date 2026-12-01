//! Protocolo CraftLink: paquetes, códigos de sala y PIN.

use std::io;
use std::sync::OnceLock;
use std::time::Instant;

use steamworks::{AccountType, SteamId};

use crate::*;

pub(crate) const ACTION_CONNECT: u8 = 0;
pub(crate) const ACTION_DATA: u8 = 1;
pub(crate) const ACTION_DISCONNECT: u8 = 2;
/// El Host confirma que ya abrió el socket TCP hacia su Minecraft local.
/// Hasta recibirlo, el invitado no lee datos de su Minecraft: así un CONNECT
/// perdido (Steam tardó en crear la sesión P2P) no corrompe el flujo del juego.
pub(crate) const ACTION_ACK: u8 = 3;
/// El invitado pide al Host información del mundo (MOTD) y se identifica: el
/// payload es el PIN de la sala en UTF-8 (vacío si no hay PIN).
pub(crate) const ACTION_HELLO: u8 = 4;
/// Respuesta a `ACTION_HELLO`: el payload es el MOTD en UTF-8.
pub(crate) const ACTION_INFO: u8 = 5;
/// Sondeo de latencia: payload `u64` con milisegundos monotónicos.
pub(crate) const ACTION_PING: u8 = 6;
/// Respuesta a `ACTION_PING`: devuelve el mismo `u64`.
pub(crate) const ACTION_PONG: u8 = 7;
/// El Host no acepta al invitado (PIN incorrecto o distinto al exigido).
/// El payload es el motivo en UTF-8.
pub(crate) const ACTION_AUTH_REJECT: u8 = 8;

/// Texto que viaja en `ACTION_AUTH_REJECT` y que la ventana muestra tal cual.
pub(crate) const MSG_PIN: &str = "PIN incorrecto o requerido";

/// Acción de control que no pertenece a ninguna conexión de Minecraft.
pub(crate) const CONN_CONTROL: u32 = 0;

/// Longitud del encabezado: 4 bytes de ConnID + 1 byte de acción.
pub(crate) const HEADER_LEN: usize = 5;

/// Serializa `[ConnID][Acción][Payload]`.
pub(crate) fn encode_packet(conn_id: u32, action: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_LEN + payload.len());
    out.extend_from_slice(&conn_id.to_le_bytes());
    out.push(action);
    out.extend_from_slice(payload);
    out
}

/// Deserializa `[ConnID][Acción][Payload]`. Devuelve `None` si el paquete es
/// demasiado corto (basura de otro programa, versión distinta, etc.).
pub(crate) fn decode_packet(data: &[u8]) -> Option<(u32, u8, &[u8])> {
    if data.len() < HEADER_LEN {
        return None;
    }
    let conn_id = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
    Some((conn_id, data[4], &data[HEADER_LEN..]))
}

/// Bits constantes de un SteamID `AnonGameServer` del universo público:
/// universo 1 (público) en los bits 56-63 y tipo 4 (GameServer anónimo) en
/// los bits 52-55.
pub(crate) const PREFIJO_ANON_GAMESERVER: u64 = 0x0140_0000_0000_0000;
/// Los 12 bits superiores (universo + tipo de cuenta).
pub(crate) const MASCARA_UNIVERSO_TIPO: u64 = 0xFFF0_0000_0000_0000;
/// Los 52 bits útiles: `Instance` (20 bits) + `AccountID` (32 bits).
pub(crate) const MASCARA_PAYLOAD: u64 = 0x000F_FFFF_FFFF_FFFF;

/// Alfabeto del código corto: base36 en mayúsculas (0-9, A-Z).
pub(crate) const DIGITOS_BASE36: &[u8; 36] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";

/// Escribe un número en base36 mayúscula (sin ceros a la izquierda).
pub(crate) fn a_base36(mut valor: u64) -> String {
    if valor == 0 {
        return "0".to_string();
    }
    let mut digitos = Vec::with_capacity(11);
    while valor > 0 {
        digitos.push(DIGITOS_BASE36[(valor % 36) as usize]);
        valor /= 36;
    }
    digitos.reverse();
    String::from_utf8(digitos).expect("el alfabeto es ASCII")
}

/// Lee un número en base36 (acepta minúsculas). `None` si hay un carácter que
/// no pertenece al alfabeto o si el valor no cabe en 64 bits.
pub(crate) fn de_base36(texto: &str) -> Option<u64> {
    let mut valor: u64 = 0;
    for c in texto.chars() {
        let digito = c.to_digit(36)? as u64;
        valor = valor.checked_mul(36)?.checked_add(digito)?;
    }
    Some(valor)
}

/// Código corto de una sala: `CL-XXXX-XXXX` (o más bloques si el ID lo pide).
///
/// Sólo se acorta si el SteamID tiene el prefijo de los `AnonGameServer`
/// públicos; cualquier otro ID se devuelve en decimal para no inventar códigos
/// que luego no se puedan reconstruir.
///
/// El mínimo son 8 caracteres, pero un `AnonGameServer` real lleva el
/// `Instance` de la sesión en los bits 32-51 (por ejemplo 52747), así que el
/// payload de 52 bits no cabe en 8 dígitos base36 (36^8 ≈ 2,8·10^12 frente a
/// 4,5·10^15). En ese caso se usan bloques de 4 hasta 12: `CL-0028-AZ6X-0XSQ`.
/// Recortar a 8 perdería los bits altos y dos salas distintas acabarían con el
/// mismo código, así que se mantiene sin pérdidas a costa de un bloque más.
pub(crate) fn encode_short_code(steam_id: u64) -> String {
    if steam_id & MASCARA_UNIVERSO_TIPO != PREFIJO_ANON_GAMESERVER {
        return steam_id.to_string();
    }

    let payload = steam_id & MASCARA_PAYLOAD;
    let mut digitos = a_base36(payload);

    // Relleno a bloques de 4, con un mínimo de dos bloques (8 caracteres).
    let bloques = digitos.len().max(8).div_ceil(4);
    while digitos.len() < bloques * 4 {
        digitos.insert(0, '0');
    }

    let mut codigo = String::with_capacity(3 + digitos.len() + digitos.len() / 4);
    codigo.push_str("CL-");
    for (i, trozo) in digitos.as_bytes().chunks(4).enumerate() {
        if i > 0 {
            codigo.push('-');
        }
        codigo.push_str(std::str::from_utf8(trozo).expect("ASCII"));
    }
    codigo
}

/// Convierte lo que pega el invitado en un SteamID.
///
/// Acepta las dos formas, indistintamente:
/// * el ID decimal completo (`90298541587297306`), que es lo que daban las
///   versiones anteriores: 100 % retrocompatible;
/// * el código corto `CL-XXXX-XXXX`, con o sin guiones, en mayúsculas o
///   minúsculas, con espacios alrededor o entre los bloques.
pub(crate) fn decode_connection_code(input: &str) -> Result<u64, String> {
    let limpio = input.trim();
    if limpio.is_empty() {
        return Err(t!("enter a connection code").to_string());
    }

    // Formato antiguo: sólo dígitos y con la longitud de un SteamID decimal.
    let solo_digitos = limpio.chars().all(|c| c.is_ascii_digit());
    if solo_digitos && (15..=20).contains(&limpio.chars().count()) {
        return limpio
            .parse::<u64>()
            .map_err(|_| tf!("\"{limpio}\" is not a valid Steam ID"));
    }

    let mayusculas = limpio.to_ascii_uppercase();
    let sin_prefijo = mayusculas.strip_prefix("CL").unwrap_or(&mayusculas);
    let compacto: String = sin_prefijo
        .chars()
        .filter(|c| *c != '-' && !c.is_whitespace())
        .collect();
    if compacto.is_empty() {
        return Err(t!("the code is empty").to_string());
    }

    let payload =
        de_base36(&compacto).ok_or_else(|| tf!("\"{limpio}\" is not a valid room code"))?;
    if payload > MASCARA_PAYLOAD {
        return Err(t!("that code does not fit in a SteamID").to_string());
    }
    Ok(PREFIJO_ANON_GAMESERVER | payload)
}

/// Milisegundos desde que arrancó el proceso (reloj monotónico).
///
/// Se usa como marca de tiempo en `ACTION_PING`: no depende de la hora del
/// sistema, así que un cambio de reloj no rompe la medida del RTT.
pub(crate) fn milisegundos_monotonicos() -> u64 {
    static ARRANQUE: OnceLock<Instant> = OnceLock::new();
    ARRANQUE.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// ¿Acepta el Host el PIN que le manda el invitado?
///
/// Un PIN vacío o en blanco significa sala pública: se acepta a cualquiera.
pub(crate) fn pin_aceptado(configurado: Option<&str>, recibido: &str) -> bool {
    match configurado.map(str::trim).filter(|p| !p.is_empty()) {
        None => true,
        Some(esperado) => esperado == recibido.trim(),
    }
}

/// Mensaje interno entre el bucle de paquetes P2P y la tarea de un túnel.
pub(crate) enum TunnelMsg {
    /// Bytes del otro extremo que hay que escribir en el socket TCP local.
    Data(Vec<u8>),
    /// El Host ya abrió su lado del túnel.
    Ack,
}

/// Valida el código que pega el invitado (corto o decimal) y lo convierte en
/// SteamID.
pub(crate) fn parsear_codigo(texto: &str) -> io::Result<SteamId> {
    let raw = decode_connection_code(texto).map_err(io::Error::other)?;
    let id = SteamId::from_raw(raw);
    if id.is_invalid() || id.account_type() != AccountType::AnonGameServer {
        return Err(io::Error::other(t!(
            "that code is not from a CraftLink anonymous GameServer"
        )));
    }
    Ok(id)
}

/// Texto visible de un motivo de cierre.
///
/// Los dos motivos que viajan por la red (`TEXTO_EXPULSADO` y `TEXTO_BLOQUEADO`)
/// son parte del protocolo y se comparan tal cual, así que se guardan siempre en
/// español y sólo se traducen al mostrarlos.
pub(crate) fn motivo_visible(motivo: &str) -> String {
    if motivo == sockets::TEXTO_EXPULSADO {
        t!("You were kicked from the room").to_string()
    } else if motivo == sockets::TEXTO_BLOQUEADO {
        t!("The Host blocked you").to_string()
    } else if motivo == MSG_PIN {
        t!("Wrong or missing PIN").to_string()
    } else {
        motivo.to_string()
    }
}

/// Idiomas disponibles para la ayuda de la consola: `es (Español), en (English)`.
pub(crate) fn lista_idiomas() -> String {
    crate::i18n::IDIOMAS
        .iter()
        .map(|idioma| format!("{} ({})", idioma.codigo, idioma.nombre))
        .collect::<Vec<_>>()
        .join(", ")
}
