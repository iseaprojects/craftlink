// Sin consola al abrirse con doble clic: el modo consola se pide con `--cli`.
#![cfg_attr(windows, windows_subsystem = "windows")]

//! # CraftLink (MVP)
//!
//! Juega mundos "Abrir en LAN" de Minecraft a través de Internet usando la red
//! P2P/Relay de Steamworks (AppID 480, "Spacewar"), **sin drivers de red
//! virtuales (sin TUN/TAP)**.
//!
//! ## Idea
//!
//! Minecraft sólo habla TCP (el mundo) y UDP multicast (el anuncio LAN). Este
//! programa hace de puente:
//!
//! ```text
//!  HOST                                          INVITADO
//!  ┌───────────────────┐                        ┌──────────────────────┐
//!  │ Minecraft servidor│                        │ Minecraft cliente    │
//!  └─────────┬─────────┘                        └──────────┬───────────┘
//!            │ TCP 127.0.0.1:55432                        │ TCP <ip-LAN>:60123
//!  ┌─────────┴─────────┐   Steam P2P (Reliable)  ┌─────────┴────────────┐
//!  │  CraftLink Host   │◄═══════════════════════►│  CraftLink Cliente   │
//!  └───────────────────┘                        └──────────────────────┘
//!        ▲ UDP 224.0.2.60:4445                        │ UDP 224.0.2.60:4445
//!        └── anuncio real de Minecraft                └── anuncio "falso"
//! ```
//!
//! El invitado escucha su proxy en `0.0.0.0` y anuncia desde la IPv4 LAN (no
//! desde loopback) porque Minecraft deduce la IP del servidor LAN del **origen**
//! del datagrama; en Windows, además, un socket atado a `127.0.0.1` ni siquiera
//! puede emitir multicast (`WSAENETUNREACH`).
//!
//! ## Protocolo propio sobre cada paquete P2P
//!
//! ```text
//! [ ConnID: u32 (LE) ][ Acción: u8 ][ Payload... ]
//!                       0 = Conectar   (invitado → host)
//!                       1 = Datos
//!                       2 = Desconectar
//!                       3 = ACK        (host → invitado)
//!                       4 = HELLO      (invitado → host: PIN de la sala)
//!                       5 = INFO       (host → invitado: MOTD en UTF-8)
//!                       6 = PING       (u64 ms monotónicos)
//!                       7 = PONG       (el mismo u64 de vuelta)
//!                       8 = RECHAZO    (host → invitado: PIN incorrecto)
//! ```
//!
//! Cada ConnID representa una conexión TCP de Minecraft distinta (el "ping" de
//! la lista de servidores y la conexión real de juego son dos ConnID distintos).
//! `HELLO`/`INFO`/`PING`/`PONG`/`RECHAZO` no llevan ConnID propio: usan 0.
//!
//! `HELLO` hace de autenticación: su payload es el PIN de la sala en UTF-8
//! (vacío si el Host no puso PIN). El Host no atiende `CONNECT` ni `DATA` a un
//! peer que no haya pasado ese paso, y puede expulsarlo o bloquearlo en
//! caliente desde la ventana.
//!
//! ## Código corto de sala (`CL-XXXX-XXXX`)
//!
//! El SteamID anónimo tiene 12 bits constantes (universo público + tipo
//! `AnonGameServer`) y 52 bits útiles (`Instance` + `AccountID`). Esos 52 bits
//! se escriben en base36 para que el código se pueda dictar por voz o por
//! WhatsApp: `CL-0028-AZ6X-0XSQ`. El número decimal largo se sigue aceptando,
//! así que las versiones anteriores pueden unirse a una sala nueva.
//!
//! ## Modelo de concurrencia
//!
//! * Hilo dedicado "steam-pump": único lugar donde se toca la API de Steam.
//!   Ejecuta `run_callbacks()` cada 12 ms, acepta sesiones P2P, atiende los
//!   comandos que llegan desde Tokio y reenvía los paquetes P2P recibidos.
//! * Runtime Tokio: sockets TCP, UDP multicast y el resto de la lógica.
//! * La comunicación entre ambos mundos se hace con canales `mpsc` (sin locks
//!   compartidos sobre la API de Steam, que no es reentrante).
//!
//! ## Identidad: GameServer anónimo
//!
//! CraftLink no usa cuentas de Steam ni necesita `steam.exe` en ejecución:
//! arranca como **game server anónimo** (`ISteamGameServer::LogOnAnonymous`,
//! `ServerMode::NoAuthentication`), y Valve le asigna a cada proceso su propio
//! SteamID de tipo `AnonGameServer`. Ese número es el "código de conexión" que
//! el Host le pasa al invitado, y la comunicación va por la misma red P2P/Relay
//! de Steamworks (AppID 480, "Spacewar").
//!
//! Como cada proceso tiene identidad propia, dos instancias en el mismo PC
//! funcionan (con dos cuentas de usuario el mismo SteamID devolvía los paquetes
//! al emisor). Aun así se descartan los paquetes cuyo peer sea uno mismo.
//!
//! ## Ruta: directa o relay
//!
//! El transporte va sobre `ISteamNetworkingSockets` (no sobre la API P2P
//! clásica): el Host abre dos puertos virtuales —uno que prefiere la ruta
//! directa y otro que sólo admite relay— y el invitado puede medir los dos.
//!
//! La ventana ofrece cuatro modos: **Inteligente** (por defecto, mide y elige),
//! **Automático Steam**, **Solo Directo** y **Forzar Relay**. `GetConnectionInfo`
//! dice en cada momento si la conexión activa va directa (`🟢 Directa P2P`) o
//! por un relay de Valve (`🔵 Relay SDR (POP: xxx)`), con su POP y su extremo.
//!
//! ## Requisitos de ejecución
//!
//! * **No** hace falta tener Steam abierto ni una cuenta.
//! * Junto al ejecutable van `steam_api64.dll` y `steam_appid.txt` (con `480`);
//!   el programa escribe este último al arrancar si falta.
//! * Las librerías del cliente (`steamclient64.dll`, `tier0_s64.dll`,
//!   `vstdlib_s64.dll`; en Linux `steamclient.so`) se toman de la instalación
//!   de Steam si existe y, si no, se descargan del CDN oficial de Valve. Sólo
//!   el AppImage las lleva dentro, para ser autosuficiente.
//! * Minecraft Java Edition en el mismo PC que CraftLink.
//! * Salida a Internet por UDP (Steam negocia relay si no hay conexión directa).
//! * En el cortafuegos conviene autorizar `craftlink.exe` (el puerto UDP de
//!   consultas lo elige el sistema en cada ejecución).

use std::collections::{HashMap, HashSet};
use std::io::{self, Write as _};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use socket2::{Domain, Protocol as SocketProtocol, Socket, Type};
use steamworks::{AccountType, Server, ServerMode, SteamId};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{mpsc, watch};

use sockets::ModoRuta;

// El idioma se decide al arrancar (argumento, variable de entorno, preferencia
// guardada o sistema) y puede cambiarse en la ventana y en la consola.
mod i18n;

// ============================================================================
// 0. Salida y estado compartido (consola o ventana)
// ============================================================================

/// Escribe una línea de registro. En el modo consola (`--cli`) va a stdout; en
/// el modo ventana, al panel de registro de la GUI.
///
/// La plantilla se traduce antes de mostrarla: `emit!("Hola {}", quién)` sale en
/// el idioma activo sin que cada llamada tenga que acordarse.
macro_rules! emit {
    () => { $crate::salida(String::new()) };
    ($texto:literal) => {{
        let __linea = format!($texto);
        $crate::salida($crate::i18n::linea_dinamica($texto, __linea))
    }};
    ($plantilla:literal, $($arg:expr),+ $(,)?) => {{
        let __linea = format!($plantilla, $($arg),+);
        $crate::salida($crate::i18n::linea_dinamica($plantilla, __linea))
    }};
    ($($arg:tt)*) => { $crate::salida(format!($($arg)*)) };
}

/// Igual que `emit!` pero para errores (stderr en consola, misma caja en la GUI).
macro_rules! emit_err {
    () => { $crate::salida_error(String::new()) };
    ($texto:literal) => {{
        let __linea = format!($texto);
        $crate::salida_error($crate::i18n::linea_dinamica($texto, __linea))
    }};
    ($plantilla:literal, $($arg:expr),+ $(,)?) => {{
        let __linea = format!($plantilla, $($arg),+);
        $crate::salida_error($crate::i18n::linea_dinamica($plantilla, __linea))
    }};
    ($($arg:tt)*) => { $crate::salida_error(format!($($arg)*)) };
}

// El transporte SDR vive aparte: es el único código que toca la API de sockets
// y se lleva casi toda la complejidad de rutas y sondeos. Va declarado después
// de las macros para que `emit!` y `emit_err!` estén en su ámbito.
mod sockets;

/// Canal hacia la ventana cuando corre el modo gráfico. Si está vacío, todo se
/// escribe en la consola: así el mismo código sirve para los dos modos sin
/// duplicar mensajes.
static SALIDA_VENTANA: OnceLock<Mutex<Option<std::sync::mpsc::Sender<String>>>> = OnceLock::new();

/// Líneas escritas antes de que exista la ventana.
///
/// El cliente de Steam se resuelve al arrancar, antes de crear la GUI: sin
/// esto, en el modo ventana se perderían los avisos de "copiando de Steam…" o
/// "descargando…" y el usuario vería el programa parado sin explicación.
/// Se guardan sólo las primeras (la ventana todavía no existe); en consola no
/// se leen nunca y el tope evita que crezcan sin fin.
static ARRANQUE: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn salida(linea: String) {
    if let Some(canal) = SALIDA_VENTANA.get() {
        if let Ok(guard) = canal.lock() {
            if let Some(tx) = guard.as_ref() {
                let _ = tx.send(linea);
                return;
            }
        }
    }
    if let Ok(mut previas) = ARRANQUE.lock() {
        if previas.len() < 64 {
            previas.push(linea.clone());
        }
    }
    // Escribimos directo a stdout: `emit!` volvería a caer aquí.
    println!("{linea}");
}

fn salida_error(linea: String) {
    let hay_ventana = SALIDA_VENTANA
        .get()
        .and_then(|c| c.lock().ok().map(|g| g.is_some()))
        .unwrap_or(false);
    if hay_ventana {
        salida(tf!("[error] {linea}"));
    } else {
        eprintln!("{linea}");
    }
}

/// En qué punto está el programa. La ventana deshabilita botones según esto.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Fase {
    /// Arrancando: inicializando Steamworks.
    Iniciando,
    /// Todo listo: el usuario puede elegir Host o Invitado.
    Listo,
    /// Siendo Host de un mundo.
    Host,
    /// Conectado a un mundo ajeno.
    Invitado,
    /// Algo falló; el mensaje está en `estado`.
    Error,
    /// La sesión acabó.
    Terminado,
}

/// Fila de la tabla de peers tal como la pinta la ventana.
///
/// Es una copia plana (sin locks ni referencias al núcleo): el núcleo la
/// rellena cada segundo y la ventana sólo la lee. Los textos ya vienen
/// formateados para que la interfaz no tenga que saber de protocolos.
#[derive(Clone, Debug, Default)]
struct FilaPeer {
    /// SteamID completo del peer.
    id: u64,
    /// Su código corto (`CL-…`) o el decimal si no tiene prefijo anónimo.
    codigo: String,
    /// Último RTT medido con PING/PONG.
    ping_ms: Option<u32>,
    /// Velocidad actual de bajada y subida, en KB/s.
    rx_kbps: f64,
    tx_kbps: f64,
    /// Total acumulado en los dos sentidos, en bytes.
    bytes: u64,
    /// Conexiones TCP de Minecraft vivas en este momento.
    conexiones: usize,
    /// `true` si Steam está usando un relay (SDR) en vez de ir directo.
    relay: bool,
    /// POP de Valve por el que pasa el relay (`iad`, `lax`…), si lo hay.
    pop: Option<String>,
    /// IP:puerto remoto según Steam.
    extremo: Option<String>,
}

impl FilaPeer {
    /// Etiqueta de ruta con el color que le corresponde en la interfaz.
    fn ruta(&self) -> String {
        if self.relay {
            match &self.pop {
                Some(pop) => tf!("🔵 SDR relay (POP: {pop})"),
                None => t!("🔵 SDR relay").to_string(),
            }
        } else {
            t!("🟢 Direct P2P").to_string()
        }
    }

    /// Ping legible.
    fn ping(&self) -> String {
        match self.ping_ms {
            Some(ms) => format!("{ms} ms"),
            None => "— ms".to_string(),
        }
    }

    /// Línea de métricas en vivo que comparten la tabla del Host y el panel
    /// del invitado.
    fn metricas(&self) -> String {
        tf!(
            "Ping: {}  |  ↓ {:.1} KB/s · ↑ {:.1} KB/s  |  {} MC conn.",
            self.ping(),
            self.rx_kbps,
            self.tx_kbps,
            self.conexiones
        )
    }

    /// Tráfico acumulado en los dos sentidos, en MB.
    fn total_mb(&self) -> f64 {
        self.bytes as f64 / (1024.0 * 1024.0)
    }

    /// Versión de una línea de las métricas, para columnas estrechas.
    fn metricas_corta(&self) -> String {
        tf!(
            "{} · ↓ {:.1} ↑ {:.1} KB/s · {} MC · {:.2} MB",
            self.ping(),
            self.rx_kbps,
            self.tx_kbps,
            self.conexiones,
            self.total_mb()
        )
    }
}

/// Datos que la ventana lee periódicamente para pintarse.
struct EstadoUi {
    fase: Fase,
    estado: String,
    /// Código de conexión del Host (SteamID anónimo) cuando ya se conoce.
    codigo: Option<String>,
    /// El mismo código en formato corto (`CL-XXXX-XXXX`).
    codigo_corto: Option<String>,
    /// Peers autenticados del Host, con sus métricas en vivo.
    peers: Vec<FilaPeer>,
    /// Estado del enlace del invitado con el Host.
    enlace: Option<FilaPeer>,
    /// Cuántos peers están bloqueados en esta sesión.
    bloqueados: usize,
    /// Puerto del proxy local del invitado (`127.0.0.1:<puerto>`).
    puerto_local: Option<u16>,
}

static ESTADO_UI: OnceLock<Arc<Mutex<EstadoUi>>> = OnceLock::new();

/// Prepara el estado compartido. Sólo se llama en modo ventana.
fn iniciar_estado_ui() {
    let _ = ESTADO_UI.set(Arc::new(Mutex::new(EstadoUi {
        fase: Fase::Iniciando,
        estado: t!("Connecting to Steam…").to_string(),
        codigo: None,
        codigo_corto: None,
        peers: Vec::new(),
        enlace: None,
        bloqueados: 0,
        puerto_local: None,
    })));
}

/// Cambia la fase y el texto de estado que muestra la ventana.
fn ui_set(fase: Fase, estado: impl Into<String>) {
    if let Some(ui) = ESTADO_UI.get() {
        if let Ok(mut guard) = ui.lock() {
            guard.fase = fase;
            guard.estado = estado.into();
        }
    }
}

/// Publica el código de conexión para que la ventana lo muestre y lo copie.
fn ui_codigo(codigo: u64) {
    if let Some(ui) = ESTADO_UI.get() {
        if let Ok(mut guard) = ui.lock() {
            guard.codigo = Some(codigo.to_string());
            guard.codigo_corto = Some(encode_short_code(codigo));
        }
    }
}

/// Publica la lista de jugadores del Host.
fn ui_peers(filas: Vec<FilaPeer>) {
    if let Some(ui) = ESTADO_UI.get() {
        if let Ok(mut guard) = ui.lock() {
            guard.peers = filas;
        }
    }
}

/// Publica el estado del enlace del invitado.
fn ui_enlace(fila: Option<FilaPeer>) {
    if let Some(ui) = ESTADO_UI.get() {
        if let Ok(mut guard) = ui.lock() {
            guard.enlace = fila;
        }
    }
}

/// Publica cuántos peers están bloqueados.
fn ui_bloqueados(cuantos: usize) {
    if let Some(ui) = ESTADO_UI.get() {
        if let Ok(mut guard) = ui.lock() {
            guard.bloqueados = cuantos;
        }
    }
}

/// Publica el puerto del proxy local del invitado.
fn ui_puerto_local(puerto: u16) {
    if let Some(ui) = ESTADO_UI.get() {
        if let Ok(mut guard) = ui.lock() {
            guard.puerto_local = Some(puerto);
        }
    }
}

/// De dónde sale el mundo que el Host publica.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
enum OrigenMundo {
    /// Escucha el anuncio «Abrir en LAN» de Minecraft (multicast).
    #[default]
    Lan,
    /// Servidor ya abierto en un puerto fijo (dedicado o lanzado a mano).
    Manual { puerto: u16, motd: String },
}

/// Puerto TCP válido a partir de lo que escribe el usuario.
fn validar_puerto(texto: &str) -> Result<u16, String> {
    let limpio = texto.trim();
    if limpio.is_empty() {
        return Err(t!("enter a TCP port").to_string());
    }
    let puerto: u32 = limpio
        .parse()
        .map_err(|_| tf!("\"{limpio}\" is not a port number"))?;
    if puerto == 0 || puerto > u32::from(u16::MAX) {
        return Err(tf!("port {puerto} does not exist (1-65535)"));
    }
    Ok(puerto as u16)
}

/// Órdenes que la ventana manda al núcleo asíncrono.
enum CmdGui {
    /// Abrir un mundo con el PIN indicado (vacío = sala pública).
    SerHost { pin: String, origen: OrigenMundo },
    /// Unirse con un código corto o el ID decimal, el PIN y el modo de ruta.
    Unirse {
        codigo: String,
        pin: String,
        modo: ModoRuta,
    },
    /// Cambiar el PIN con la sesión de Host ya abierta.
    FijarPin(String),
    /// Echar a un peer sin bloquearlo.
    Expulsar(u64),
    /// Echar a un peer y rechazar todo lo que mande en esta sesión.
    Bloquear(u64),
    /// Quitar todos los bloqueos de la sesión.
    DesbloquearTodos,
    /// Cambiar el modo de ruta con la sesión de invitado abierta.
    FijarModo(ModoRuta),
    /// Volver a medir la ruta (botón «Recalibrar ruta»).
    Recalibrar,
}

/// Siguiente orden de la ventana.
///
/// Si el canal se cierra (la ventana desaparece) esta espera ya no termina
/// nunca, pero el `select!` que la acompaña sigue atendiendo al resto: así el
/// modo consola, que no tiene ventana, usa la misma función sin girar en vacío.
async fn siguiente_orden(rx: &mut mpsc::UnboundedReceiver<CmdGui>) -> CmdGui {
    match rx.recv().await {
        Some(orden) => orden,
        None => std::future::pending().await,
    }
}

/// Espera a que el usuario pida parar: Ctrl+C en consola, cerrar en la ventana.
async fn esperar_parada(stop: &mut watch::Receiver<bool>) {
    loop {
        if *stop.borrow() {
            return;
        }
        if stop.changed().await.is_err() {
            // El emisor desapareció; nadie va a pedir parada nunca.
            std::future::pending::<()>().await;
            return;
        }
    }
}

// ============================================================================
// 1. Constantes
// ============================================================================

/// AppID de "Spacewar": el AppID público de pruebas de Steam. Cualquier cuenta
/// puede usarlo, y su red P2P/Relay funciona sin publicar nada en la tienda.
const APP_ID: u32 = 480;

/// Grupo multicast que usa Minecraft para el descubrimiento de mundos LAN.
const MC_MULTICAST_ADDR: Ipv4Addr = Ipv4Addr::new(224, 0, 2, 60);
/// Puerto multicast fijo de Minecraft (no se puede cambiar).
const MC_MULTICAST_PORT: u16 = 4445;

/// Sufijo que añadimos al MOTD en el anuncio falso del invitado. Sirve además
/// para que el Host ignore anuncios generados por CraftLink (y no confunda el
/// proxy de un invitado con un mundo real si ambos corren en la misma máquina).
const LAN_SUFFIX: &str = " (Vía Steam)";

/// Frecuencia con la que el hilo de Steam ejecuta callbacks y vacía colas.
///
/// 12 ms parecían inofensivos, pero cada paquete del túnel cruza dos veces
/// este hilo (ida y vuelta entre invitado y Host): con 12 ms el retardo añadido
/// medido era de ~37 ms por vuelta. A 2 ms baja a ~10 ms, que para un juego de
/// bloques es la diferencia entre «se nota» y «no se nota». El coste es un hilo
/// que despierta 500 veces por segundo haciendo dos consultas a Steam.
const STEAM_PUMP_INTERVAL: Duration = Duration::from_millis(2);

/// Tiempo máximo que esperamos a que Valve nos asigne la cuenta anónima.
const LOGON_TIMEOUT: Duration = Duration::from_secs(40);

/// Trozo máximo de flujo TCP que metemos en un paquete P2P. Muy por debajo del
/// límite de Steam y del MTU del relay, para que la latencia sea buena.
const TCP_CHUNK_SIZE: usize = 32 * 1024;

/// Cada cuánto re-anunciamos el mundo falso al Minecraft del invitado.
const ANNOUNCE_INTERVAL: Duration = Duration::from_millis(1500);

/// Cada cuánto reintenta el invitado su CONNECT mientras el Host no confirma.
const CONNECT_RETRY: Duration = Duration::from_millis(700);

/// Cuánto espera el invitado la confirmación del Host antes de rendirse.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

// ============================================================================
// 2. Protocolo CraftLink
// ============================================================================

const ACTION_CONNECT: u8 = 0;
const ACTION_DATA: u8 = 1;
const ACTION_DISCONNECT: u8 = 2;
/// El Host confirma que ya abrió el socket TCP hacia su Minecraft local.
/// Hasta recibirlo, el invitado no lee datos de su Minecraft: así un CONNECT
/// perdido (Steam tardó en crear la sesión P2P) no corrompe el flujo del juego.
const ACTION_ACK: u8 = 3;
/// El invitado pide al Host información del mundo (MOTD) y se identifica: el
/// payload es el PIN de la sala en UTF-8 (vacío si no hay PIN).
const ACTION_HELLO: u8 = 4;
/// Respuesta a `ACTION_HELLO`: el payload es el MOTD en UTF-8.
const ACTION_INFO: u8 = 5;
/// Sondeo de latencia: payload `u64` con milisegundos monotónicos.
const ACTION_PING: u8 = 6;
/// Respuesta a `ACTION_PING`: devuelve el mismo `u64`.
const ACTION_PONG: u8 = 7;
/// El Host no acepta al invitado (PIN incorrecto o distinto al exigido).
/// El payload es el motivo en UTF-8.
const ACTION_AUTH_REJECT: u8 = 8;

/// Texto que viaja en `ACTION_AUTH_REJECT` y que la ventana muestra tal cual.
const MSG_PIN: &str = "PIN incorrecto o requerido";

/// Acción de control que no pertenece a ninguna conexión de Minecraft.
const CONN_CONTROL: u32 = 0;

/// Longitud del encabezado: 4 bytes de ConnID + 1 byte de acción.
const HEADER_LEN: usize = 5;

/// Serializa `[ConnID][Acción][Payload]`.
fn encode_packet(conn_id: u32, action: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_LEN + payload.len());
    out.extend_from_slice(&conn_id.to_le_bytes());
    out.push(action);
    out.extend_from_slice(payload);
    out
}

/// Deserializa `[ConnID][Acción][Payload]`. Devuelve `None` si el paquete es
/// demasiado corto (basura de otro programa, versión distinta, etc.).
fn decode_packet(data: &[u8]) -> Option<(u32, u8, &[u8])> {
    if data.len() < HEADER_LEN {
        return None;
    }
    let conn_id = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
    Some((conn_id, data[4], &data[HEADER_LEN..]))
}

/// Bits constantes de un SteamID `AnonGameServer` del universo público:
/// universo 1 (público) en los bits 56-63 y tipo 4 (GameServer anónimo) en
/// los bits 52-55.
const PREFIJO_ANON_GAMESERVER: u64 = 0x0140_0000_0000_0000;
/// Los 12 bits superiores (universo + tipo de cuenta).
const MASCARA_UNIVERSO_TIPO: u64 = 0xFFF0_0000_0000_0000;
/// Los 52 bits útiles: `Instance` (20 bits) + `AccountID` (32 bits).
const MASCARA_PAYLOAD: u64 = 0x000F_FFFF_FFFF_FFFF;

/// Alfabeto del código corto: base36 en mayúsculas (0-9, A-Z).
const DIGITOS_BASE36: &[u8; 36] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";

/// Escribe un número en base36 mayúscula (sin ceros a la izquierda).
fn a_base36(mut valor: u64) -> String {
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
fn de_base36(texto: &str) -> Option<u64> {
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
fn encode_short_code(steam_id: u64) -> String {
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
fn decode_connection_code(input: &str) -> Result<u64, String> {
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
fn milisegundos_monotonicos() -> u64 {
    static ARRANQUE: OnceLock<Instant> = OnceLock::new();
    ARRANQUE.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// ¿Acepta el Host el PIN que le manda el invitado?
///
/// Un PIN vacío o en blanco significa sala pública: se acepta a cualquiera.
fn pin_aceptado(configurado: Option<&str>, recibido: &str) -> bool {
    match configurado.map(str::trim).filter(|p| !p.is_empty()) {
        None => true,
        Some(esperado) => esperado == recibido.trim(),
    }
}

/// Mensaje interno entre el bucle de paquetes P2P y la tarea de un túnel.
enum TunnelMsg {
    /// Bytes del otro extremo que hay que escribir en el socket TCP local.
    Data(Vec<u8>),
    /// El Host ya abrió su lado del túnel.
    Ack,
}

// ============================================================================
// 3. Anuncio LAN de Minecraft
// ============================================================================

/// Mundo detectado en la red local.
#[derive(Clone, Debug, PartialEq, Eq)]
struct LanWorld {
    motd: String,
    port: u16,
}

/// Extrae el texto entre dos delimitadores.
fn extract_between<'a>(haystack: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let from = haystack.find(start)? + start.len();
    let rest = &haystack[from..];
    let to = rest.find(end)?;
    Some(&rest[..to])
}

/// Parsea el anuncio de Minecraft: `[MOTD]Mi Mundo[/MOTD][AD]55432[/AD]`.
fn parse_lan_advertisement(text: &str) -> Option<LanWorld> {
    let motd = extract_between(text, "[MOTD]", "[/MOTD]")?;
    let port_text = extract_between(text, "[AD]", "[/AD]")?;
    let port: u16 = port_text.trim().parse().ok()?;
    if port == 0 {
        return None;
    }
    Some(LanWorld {
        motd: motd.trim().to_string(),
        port,
    })
}

/// Crea el socket UDP que escucha los anuncios de Minecraft.
///
/// En Windows no se puede hacer `bind("224.0.2.60:4445")`; hay que escuchar en
/// `0.0.0.0:4445`, activar `SO_REUSEADDR` (para convivir con Minecraft, que ya
/// tiene el puerto abierto) y unirse al grupo multicast.
fn create_lan_receiver_socket() -> io::Result<std::net::UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(SocketProtocol::UDP))?;
    socket.set_reuse_address(true)?;
    socket.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, MC_MULTICAST_PORT)).into())?;
    socket.join_multicast_v4(&MC_MULTICAST_ADDR, &Ipv4Addr::UNSPECIFIED)?;
    socket.set_nonblocking(true)?;
    Ok(socket.into())
}

/// Crea el socket UDP desde el que el invitado emite el anuncio falso.
///
/// Se ata a `0.0.0.0` y fija explícitamente la interfaz multicast a la IPv4
/// primaria de la máquina. Dos motivos aprendidos a base de tortas:
///
/// * Un socket atado a `127.0.0.1` no puede emitir multicast en Windows
///   (`WSAENETUNREACH`), y muchas VPN (WireGuard/Tailscale) rompen la ruta
///   multicast por defecto, así que hay que decirle la interfaz a mano.
/// * Minecraft deduce la IP del servidor LAN del **origen** del datagrama, así
///   que el anuncio sale con la IP LAN real y el cliente se conectará ahí. Por
///   eso el `TcpListener` del proxy escucha en `0.0.0.0` y no sólo en loopback.
fn create_lan_announcer_socket() -> io::Result<std::net::UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(SocketProtocol::UDP))?;
    socket.set_reuse_address(true)?;
    socket.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)).into())?;
    if let Some(local_ip) = primary_ipv4() {
        // Ignorar el error: si la interfaz no admite multicast, Windows usará
        // la ruta por defecto y el `send_to` fallará de forma visible.
        let _ = socket.set_multicast_if_v4(&local_ip);
    }
    socket.set_multicast_ttl_v4(1)?;
    socket.set_multicast_loop_v4(true)?;
    socket.set_nonblocking(true)?;
    Ok(socket.into())
}

/// Obtiene la IPv4 primaria de la máquina (la que usaría para salir a Internet)
/// sin enviar ni un solo byte: conectar un socket UDP sólo fija la ruta.
fn primary_ipv4() -> Option<Ipv4Addr> {
    let probe = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    probe.connect((Ipv4Addr::new(8, 8, 8, 8), 80)).ok()?;
    match probe.local_addr().ok()?.ip() {
        IpAddr::V4(v4) => Some(v4),
        IpAddr::V6(_) => None,
    }
}

/// Devuelve `true` si `addr` es una dirección local (loopback o la IPv4
/// primaria), es decir, si la conexión viene del Minecraft de este mismo PC.
fn is_local_peer(addr: SocketAddr, local_ip: Option<Ipv4Addr>) -> bool {
    match addr.ip() {
        IpAddr::V4(v4) => v4.is_loopback() || Some(v4) == local_ip,
        IpAddr::V6(v6) => v6.is_loopback(),
    }
}

/// Tarea que escucha los anuncios de Minecraft y publica el último mundo visto.
fn spawn_lan_listener() -> io::Result<watch::Receiver<Option<LanWorld>>> {
    let std_socket = create_lan_receiver_socket()?;
    let socket = UdpSocket::from_std(std_socket)?;
    let (tx, rx) = watch::channel(None);

    tokio::spawn(async move {
        let mut buf = [0u8; 1500];
        loop {
            match socket.recv_from(&mut buf).await {
                Ok((len, _from)) => {
                    let Ok(text) = std::str::from_utf8(&buf[..len]) else {
                        continue;
                    };
                    // Ignorar anuncios generados por otro CraftLink.
                    if text.contains(LAN_SUFFIX) {
                        continue;
                    }
                    let Some(world) = parse_lan_advertisement(text) else {
                        continue;
                    };
                    let changed = {
                        let current = tx.borrow();
                        current.as_ref() != Some(&world)
                    };
                    if changed {
                        emit!(
                            "[LAN] World detected: \"{}\" -> 127.0.0.1:{}",
                            world.motd,
                            world.port
                        );
                        let _ = tx.send(Some(world));
                    }
                }
                Err(e) => {
                    emit_err!("[LAN] Error receiving multicast: {e}");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            }
        }
    });

    Ok(rx)
}

/// Tarea que emite el anuncio falso cada 1,5 s para que el mundo aparezca
/// automáticamente en la lista de "Multijugador" del Minecraft del invitado.
fn spawn_lan_announcer(local_port: u16, motd_rx: watch::Receiver<Option<String>>) {
    tokio::spawn(async move {
        let socket = match create_lan_announcer_socket() {
            Ok(s) => UdpSocket::from_std(s).expect("socket UDP válido"),
            Err(e) => {
                emit_err!("[Client] Could not create the announcement socket: {e}");
                return;
            }
        };
        let destination = SocketAddr::V4(SocketAddrV4::new(MC_MULTICAST_ADDR, MC_MULTICAST_PORT));
        let mut ticker = tokio::time::interval(ANNOUNCE_INTERVAL);
        let mut errors = 0u32;

        loop {
            ticker.tick().await;
            let motd = motd_rx
                .borrow()
                .clone()
                .unwrap_or_else(|| t!("LAN World").to_string());
            // El sufijo que ve el jugador se traduce; LAN_SUFFIX se queda en
            // español porque es la marca que el Host busca para descartar
            // anuncios generados por CraftLink.
            let packet = format!(
                "[MOTD]{}{}[/MOTD][AD]{}[/AD]",
                motd,
                t!(" (via Steam)"),
                local_port
            );
            if let Err(e) = socket.send_to(packet.as_bytes(), destination).await {
                // No inundar la consola: el anuncio se repite cada 1,5 s.
                if errors < 3 {
                    emit_err!("[Client] Could not advertise over UDP: {e}");
                }
                errors = errors.saturating_add(1);
            }
        }
    });
}

// ============================================================================
// 4. Puente con Steam (hilo dedicado)
// ============================================================================

/// Comandos que el mundo asíncrono envía al hilo de Steam.
enum SteamCmd {
    /// Enviar un paquete por la ruta activa del peer.
    Send { peer: SteamId, data: Vec<u8> },
    /// Cerrar todas las conexiones del peer (expulsión o bloqueo).
    CerrarSesion { peer: SteamId, bloquear: bool },
    /// Abrir la conexión con el Host según el modo de ruta elegido.
    Conectar { peer: SteamId, modo: ModoRuta },
    /// Cambiar el modo de ruta con la sesión ya abierta.
    FijarModo(ModoRuta),
    /// Volver a medir la ruta de la conexión actual.
    Recalibrar,
    /// Abrir los dos puertos virtuales de escucha (modo Host).
    AbrirEscucha,
    /// Quitar todos los bloqueos del transporte (el Host ya no rechaza a nadie).
    LimpiarBloqueos,
}

/// Eventos que el hilo de Steam envía al mundo asíncrono.
enum SteamEvent {
    /// Logon anónimo completado: ya tenemos SteamID de GameServer.
    LoggedOn(SteamId),
    /// El logon anónimo no llegó a completarse.
    LogonFailed(String),
    /// Paquete P2P recibido.
    P2P { peer: SteamId, data: Vec<u8> },
    /// Foto del estado de la conexión activa (ruta, POP, extremo y ping).
    Enlace {
        peer: SteamId,
        estado: Option<EstadoP2P>,
    },
    /// La conexión activa de un peer cambió de ruta (o se perdió).
    Ruta {
        peer: SteamId,
        vport: Option<i32>,
        motivo: String,
    },
    /// Mensaje informativo para la consola.
    Log(String),
}

/// Pide al sistema un puerto UDP libre y lo suelta enseguida.
///
/// `Server::init` abre un socket UDP para las consultas del server browser.
/// Si dos instancias usan el mismo puerto, la segunda falla con "couldn't find
/// an open port"; por eso cada proceso reserva el suyo.
fn free_udp_port() -> io::Result<u16> {
    let socket = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    Ok(socket.local_addr()?.port())
}

/// Escribe `steam_appid.txt` (480) en el directorio actual y junto al .exe.
///
/// `steam_api64.dll` lo lee antes de inicializar: sin ese archivo no sabe a qué
/// AppID pertenece el proceso.
fn write_steam_appid_file() {
    let contents = APP_ID.to_string();
    let _ = std::fs::write("steam_appid.txt", &contents);
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let _ = std::fs::write(dir.join("steam_appid.txt"), &contents);
        }
    }
}

/// Librerías del cliente Steam embebido que hacen falta junto al ejecutable.
///
/// Sólo `steam_api*` se enlaza al compilar; el resto las carga Steam en tiempo
/// de ejecución, así que se toman de la instalación local de Steam o del CDN
/// oficial, para no repartir binarios de Valve en el paquete (salvo en el
/// AppImage, que los lleva dentro para funcionar en cualquier equipo).
///
/// En Linux basta `steamclient.so`: el cliente de 64 bits no usa
/// `libtier0_s.so` ni `libvstdlib_s.so` (esas son del cliente de 32 bits, que
/// es lo que Valve mete en `ubuntu12_32`).
#[cfg(windows)]
const CLIENTE_STEAM: [&str; 3] = ["steamclient64.dll", "tier0_s64.dll", "vstdlib_s64.dll"];
#[cfg(not(windows))]
const CLIENTE_STEAM: [&str; 1] = ["steamclient.so"];

/// Manifiesto del cliente de Steam para Linux (32 y 64 bits).
///
/// Es un VDF de texto con el nombre exacto —y el hash— de cada paquete del
/// cliente. Cambia con cada actualización, así que se lee en vez de suponer un
/// nombre de archivo fijo.
#[cfg(not(windows))]
const STEAM_MANIFIESTO: &str = "https://steamcdn-a.akamaihd.net/client/steam_client_ubuntu12";
#[cfg(not(windows))]
const STEAM_CDN: &str = "https://steamcdn-a.akamaihd.net/client";

/// Resultado de preparar el cliente de Steam al arrancar. Se resuelve antes de
/// abrir la ventana para que, si hay que descargar, no haya una interfaz
/// abierta esperando; aquí sólo queda el veredicto para el aviso.
static CLIENTE_STEAM_LISTO: AtomicBool = AtomicBool::new(false);

/// Paquete oficial del cliente ligero de Valve (SteamCMD).
///
/// Se usa sólo cuando no hay Steam instalado: es el que trae las DLL del
/// cliente embebido que necesita `steam_api`, sin instalar nada en el sistema.
#[cfg(windows)]
const STEAMCMD_URL: &str = "https://steamcdn-a.akamaihd.net/client/installer/steamcmd.zip";

/// Localiza la carpeta de instalación de Steam.
///
/// En Windows se consulta el registro (HKCU y HKLM, 64 y 32 bits) porque es lo
/// único fiable: el usuario puede haberlo instalado en cualquier unidad. Si el
/// registro no dice nada, se prueban las rutas por defecto.
#[cfg(windows)]
fn find_steam_dir() -> Option<std::path::PathBuf> {
    const CLAVES: [&str; 3] = [
        "HKCU\\Software\\Valve\\Steam",
        "HKLM\\SOFTWARE\\WOW6432Node\\Valve\\Steam",
        "HKLM\\SOFTWARE\\Valve\\Steam",
    ];

    for clave in CLAVES {
        let salida = match std::process::Command::new("reg")
            .args(["query", clave, "/v", "SteamPath"])
            .output()
        {
            Ok(s) => s,
            Err(_) => continue,
        };
        // En HKLM el valor se llama InstallPath.
        let texto = String::from_utf8_lossy(&salida.stdout);
        if let Some(ruta) = texto
            .lines()
            .find(|l| l.contains("SteamPath") || l.contains("InstallPath"))
            .and_then(|l| l.split("REG_SZ").nth(1))
            .map(str::trim)
            .filter(|r| !r.is_empty())
        {
            let ruta = std::path::PathBuf::from(ruta.replace('/', "\\"));
            if ruta.is_dir() {
                return Some(ruta);
            }
        }
    }

    for candidata in [r"C:\Program Files (x86)\Steam", r"C:\Program Files\Steam"] {
        let ruta = std::path::PathBuf::from(candidata);
        if ruta.is_dir() {
            return Some(ruta);
        }
    }
    None
}

/// Localiza la carpeta de Steam en Linux.
///
/// Steam no tiene un registro único: el paquete de la distribución lo pone en
/// `/usr/share/steam`, el instalador oficial en `~/.steam/steam` y la versión
/// Flatpak dentro de `~/.var`. Se devuelve la carpeta que contiene
/// `linux64/steamclient.so` (o el propio `steamclient.so`).
#[cfg(not(windows))]
fn find_steam_dir() -> Option<std::path::PathBuf> {
    let mut candidatas: Vec<std::path::PathBuf> = Vec::new();
    if let Some(home) = std::env::var_os("HOME") {
        let home = std::path::PathBuf::from(home);
        candidatas.push(home.join(".steam/steam"));
        candidatas.push(home.join(".steam/root"));
        candidatas.push(home.join(".local/share/Steam"));
        candidatas.push(home.join(".var/app/com.valvesoftware.Steam/data/Steam"));
    }
    candidatas.push(std::path::PathBuf::from("/usr/share/steam"));
    candidatas.push(std::path::PathBuf::from("/usr/lib/steam"));

    for base in candidatas {
        for sub in ["linux64", "ubuntu12_64", ""] {
            let ruta = if sub.is_empty() {
                base.clone()
            } else {
                base.join(sub)
            };
            if ruta.join("steamclient.so").is_file() {
                return Some(ruta);
            }
        }
    }
    None
}

/// Garantiza que el cliente Steam embebido tenga sus librerías junto al .exe.
///
/// `steam_api*` se carga al arrancar el proceso (import estático), así que
/// tiene que venir con el programa. Las demás las carga Steam de forma dinámica
/// cuando no hay ningún cliente al que conectarse.
///
/// Orden de búsqueda:
/// 1. Si ya están junto al ejecutable —el AppImage los trae dentro y, en los
///    demás formatos, quedan ahí desde la primera vez—, no se hace nada.
/// 2. La carpeta de datos del AppImage, por si el ejecutable está en un
///    montaje de sólo lectura.
/// 3. La instalación de Steam del equipo: se enlazan de ahí (enlace duro; si
///    el volumen no lo permite, se copian), sin descargar.
/// 4. Si no hay Steam, se descargan del CDN oficial de Valve: en Windows el
///    cliente de SteamCMD, en Linux `steamclient.so` del paquete del cliente.
///    Así funciona en un PC sin Steam, sin que el usuario copie nada a mano.
///
/// Devuelve `true` si el modo sin Steam abierto tiene todo lo que necesita.
fn ensure_steam_client_dlls() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Some(exe_dir) = exe.parent() else {
        return false;
    };
    if cliente_completo(exe_dir) {
        return true;
    }

    let dir_buf = carpeta_cliente_steam(exe_dir);
    let dir = dir_buf.as_path();
    if dir != exe_dir {
        // En AppImage la carpeta de datos puede no existir en el primer arranque.
        let _ = std::fs::create_dir_all(dir);
        if cliente_completo(dir) {
            return true;
        }
    }

    if let Some(steam) = find_steam_dir() {
        let puestas = colocar_librerias(&steam, dir);
        if !puestas.is_empty() {
            emit!(
                "[Steam] Embedded client ready from {}: {}",
                steam.display(),
                puestas.join(", ")
            );
        }
        if cliente_completo(dir) {
            return true;
        }
    }

    descargar_cliente_steam(dir) && cliente_completo(dir)
}

/// `true` si las tres librerías del cliente embebido están junto al .exe.
fn cliente_completo(dir: &std::path::Path) -> bool {
    CLIENTE_STEAM.iter().all(|l| dir.join(l).is_file())
}

/// Deja las librerías que falten en `destino` compartiendo los bytes con el
/// original cuando se puede. Devuelve las que se han colocado.
fn colocar_librerias(origen: &std::path::Path, destino: &std::path::Path) -> Vec<&'static str> {
    let mut puestas = Vec::new();
    for lib in CLIENTE_STEAM {
        let destino_lib = destino.join(lib);
        if destino_lib.is_file() {
            continue;
        }
        let origen_lib = origen.join(lib);
        if !origen_lib.is_file() {
            continue;
        }
        if enlazar_o_copiar(&origen_lib, &destino_lib).is_ok() {
            puestas.push(lib);
        }
    }
    puestas
}

/// Enlaza `origen` en `destino` y, si el sistema no deja, lo copia.
///
/// Enlace duro primero: no ocupa bytes extra, sobrevive a que Steam se
/// desinstale y en Windows no pide administrador. Si el volumen no lo admite
/// (otra unidad, FAT32, un recurso de red) se prueba un enlace simbólico; como
/// último recurso se copia. El contenido queda idéntico en los tres casos.
fn enlazar_o_copiar(origen: &std::path::Path, destino: &std::path::Path) -> std::io::Result<()> {
    if std::fs::hard_link(origen, destino).is_ok() {
        return Ok(());
    }
    #[cfg(unix)]
    if std::os::unix::fs::symlink(origen, destino).is_ok() {
        return Ok(());
    }
    #[cfg(windows)]
    if std::os::windows::fs::symlink_file(origen, destino).is_ok() {
        return Ok(());
    }
    std::fs::copy(origen, destino).map(|_| ())
}

/// Busca un archivo por nombre dentro de un árbol de directorios.
///
/// Sólo se usa al instalar el cliente descargado (Windows); en Linux las
/// librerías se copian de una ruta conocida.
#[cfg(windows)]
fn buscar_archivo(dir: &std::path::Path, nombre: &str, hondura: u8) -> Option<std::path::PathBuf> {
    if hondura == 0 {
        return None;
    }
    let entradas = std::fs::read_dir(dir).ok()?;

    let mut subcarpetas = Vec::new();
    for entrada in entradas.flatten() {
        let ruta = entrada.path();
        if ruta.is_dir() {
            subcarpetas.push(ruta);
            continue;
        }
        let coincide = ruta
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case(nombre));
        if coincide {
            return Some(ruta);
        }
    }

    for sub in subcarpetas {
        if let Some(hallado) = buscar_archivo(&sub, nombre, hondura - 1) {
            return Some(hallado);
        }
    }
    None
}

/// Descarga el cliente de Steam y copia de ahí las librerías que falten.
///
/// Valve no publica un paquete pequeño con las tres DLL: el ZIP oficial
/// (`steamcmd.zip`, menos de 1 MB) sólo trae `steamcmd.exe`, y es ese
/// ejecutable el que se baja el cliente completo la primera vez que arranca
/// (~150 MB). Así que el proceso es: descargar el ZIP, extraerlo, ejecutar
/// `steamcmd.exe +quit` en una carpeta temporal y copiar las tres DLL.
///
/// La carpeta temporal se borra al terminar: no se instala nada en el sistema,
/// no se toca el registro y no hace falta ser administrador. Se usan `curl` y
/// `tar`, que vienen con Windows 10 en adelante.
#[cfg(windows)]
fn descargar_cliente_steam(destino: &std::path::Path) -> bool {
    use std::os::windows::process::CommandExt as _;

    /// `CREATE_NO_WINDOW`: `steamcmd.exe` es de consola y abriría una ventana.
    const SIN_VENTANA: u32 = 0x0800_0000;

    emit!("[Steam] No Steam installation to copy the libraries from.");
    emit!("[Steam] Downloading the official Valve client (~150 MB the first");
    emit!("[Steam] time, only when Steam is not installed). It may take a minute.");

    let trabajo = std::env::temp_dir().join(format!("craftlink-steam-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&trabajo);
    if std::fs::create_dir_all(&trabajo).is_err() {
        emit_err!(
            "[Steam] Could not create the temporary folder {}",
            trabajo.display()
        );
        return false;
    }

    // --- 1. ZIP oficial (stub de SteamCMD) ---------------------------------
    let paquete = trabajo.join("steamcmd.zip");
    let descargado = std::process::Command::new("curl")
        .args(["-L", "-sS", "--fail", "--max-time", "180", "-o"])
        .arg(&paquete)
        .arg(STEAMCMD_URL)
        .status()
        .map(|estado| estado.success())
        .unwrap_or(false);

    if !descargado || !paquete.is_file() {
        emit_err!("[Steam] Could not download {STEAMCMD_URL}");
        let _ = std::fs::remove_dir_all(&trabajo);
        return false;
    }

    let cliente = trabajo.join("cliente");
    if std::fs::create_dir_all(&cliente).is_err() {
        let _ = std::fs::remove_dir_all(&trabajo);
        return false;
    }

    // `tar` de serie en Windows es bsdtar y detecta el formato solo.
    let extraido_ok = std::process::Command::new("tar")
        .arg("-xf")
        .arg(&paquete)
        .arg("-C")
        .arg(&cliente)
        .status()
        .map(|estado| estado.success())
        .unwrap_or(false);

    if !extraido_ok {
        emit_err!("[Steam] Could not extract the downloaded package (is tar missing?).");
        let _ = std::fs::remove_dir_all(&trabajo);
        return false;
    }

    // --- 2. Primera ejecución: se baja el cliente y deja las DLL -----------
    let steamcmd = cliente.join("steamcmd.exe");
    if !steamcmd.is_file() {
        emit_err!("[Steam] The downloaded package did not contain steamcmd.exe.");
        let _ = std::fs::remove_dir_all(&trabajo);
        return false;
    }

    let _ = std::process::Command::new(&steamcmd)
        .arg("+quit")
        .current_dir(&cliente)
        .creation_flags(SIN_VENTANA)
        .status();

    // El stub puede relevarse a sí mismo y seguir escribiendo después de
    // volver, así que se espera a que las tres DLL estén y su tamaño se
    // mantenga estable entre dos comprobaciones.
    let limite = std::time::Instant::now() + std::time::Duration::from_secs(180);
    let mut estable = false;
    while std::time::Instant::now() < limite {
        let completo = CLIENTE_STEAM.iter().all(|lib| {
            std::fs::metadata(cliente.join(lib))
                .map(|m| m.len() > 100_000)
                .unwrap_or(false)
        });
        if completo {
            if estable {
                break;
            }
            estable = true;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }

    // --- 3. Copia junto al ejecutable --------------------------------------
    let mut copiadas = Vec::new();
    for lib in CLIENTE_STEAM {
        if destino.join(lib).is_file() {
            continue;
        }
        let Some(origen) = buscar_archivo(&cliente, lib, 6) else {
            continue;
        };
        if std::fs::copy(&origen, destino.join(lib)).is_ok() {
            copiadas.push(lib);
        }
    }

    let _ = std::fs::remove_dir_all(&trabajo);

    if copiadas.is_empty() {
        emit_err!("[Steam] The download did not leave the expected libraries.");
        return false;
    }

    emit!(
        "[Steam] Embedded client installed next to the executable: {}",
        copiadas.join(", ")
    );
    true
}

/// Descarga `steamclient.so` (64 bits) del CDN oficial de Valve.
///
/// Valve no tiene un paquete pequeño con la librería suelta: lo que publica es
/// un manifiesto de texto (`steam_client_ubuntu12`) con el nombre exacto del
/// ZIP que contiene el cliente, y ese nombre lleva un hash que cambia con cada
/// actualización. Así que el proceso es: leer el manifiesto, sacar el nombre
/// del paquete de binarios del SDK, descargarlo (~35 MB) y extraer de dentro
/// `linux64/steamclient.so`.
///
/// No hace falta `unzip` ni `python3`: el ZIP se descomprime dentro del propio
/// programa, para que funcione en cualquier distribución. `curl` sí se usa
/// (viene de serie en todas) y la carpeta temporal se borra al terminar.
#[cfg(not(windows))]
fn descargar_cliente_steam(destino: &std::path::Path) -> bool {
    emit!("[Steam] No Steam installation to copy the library from.");
    emit!("[Steam] Downloading steamclient.so from Valve's official CDN...");
    emit!("[Steam] It is about 35 MB and only happens the first time.");

    let trabajo = std::env::temp_dir().join(format!("craftlink-steam-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&trabajo);
    if std::fs::create_dir_all(&trabajo).is_err() {
        emit_err!(
            "[Steam] Could not create the temporary folder {}",
            trabajo.display()
        );
        return false;
    }

    match descargar_linux(&trabajo, destino) {
        Ok(()) => {
            let _ = std::fs::remove_dir_all(&trabajo);
            emit!("[Steam] Embedded client installed: steamclient.so");
            true
        }
        Err(e) => {
            emit_err!("[Steam] {e}");
            let _ = std::fs::remove_dir_all(&trabajo);
            false
        }
    }
}

/// Parte de la descarga que puede fallar, para no repetir la limpieza.
#[cfg(not(windows))]
fn descargar_linux(trabajo: &std::path::Path, destino: &std::path::Path) -> Result<(), String> {
    let manifiesto = trabajo.join("manifiesto");
    bajar(STEAM_MANIFIESTO, &manifiesto)?;

    let texto = std::fs::read_to_string(&manifiesto)
        .map_err(|e| tf!("could not read Valve's manifest: {e}"))?;
    let paquete = archivo_del_paquete(&texto, "bins_sdk_ubuntu12").ok_or_else(|| {
        t!("Valve's manifest does not contain the bins_sdk_ubuntu12 package").to_string()
    })?;

    let zip = trabajo.join("cliente.zip");
    bajar(&format!("{STEAM_CDN}/{paquete}"), &zip)?;

    let archivo =
        std::fs::File::open(&zip).map_err(|e| tf!("could not open the downloaded package: {e}"))?;
    let mut lector =
        zip::ZipArchive::new(archivo).map_err(|e| tf!("the package is not a valid ZIP: {e}"))?;
    let mut entrada = lector
        .by_name("linux64/steamclient.so")
        .map_err(|e| tf!("the package does not contain linux64/steamclient.so: {e}"))?;

    let mut salida = std::fs::File::create(destino.join("steamclient.so"))
        .map_err(|e| tf!("could not write steamclient.so: {e}"))?;
    std::io::copy(&mut entrada, &mut salida)
        .map_err(|e| tf!("could not extract steamclient.so: {e}"))?;
    Ok(())
}

/// Descarga `url` en `ruta` con `curl`, que viene de serie en cualquier Linux.
#[cfg(not(windows))]
fn bajar(url: &str, ruta: &std::path::Path) -> Result<(), String> {
    let estado = std::process::Command::new("curl")
        .args(["-L", "-sS", "--fail", "--max-time", "600", "-o"])
        .arg(ruta)
        .arg(url)
        .status()
        .map_err(|e| tf!("could not run curl (is it installed?): {e}"))?;
    if estado.success() && ruta.is_file() {
        Ok(())
    } else {
        Err(tf!("could not download {url}"))
    }
}

/// Saca del manifiesto de Valve el nombre de archivo de un paquete.
///
/// El formato es el VDF de siempre: bloques de líneas con el nombre entre
/// comillas y, dentro, claves también entre comillas. Sólo interesa el `"file"`
/// del bloque pedido; el nombre real está en la segunda comilla de esa línea.
#[cfg(not(windows))]
fn archivo_del_paquete(manifiesto: &str, paquete: &str) -> Option<String> {
    let mut dentro = false;
    for linea in manifiesto.lines() {
        let texto = linea.trim();
        match texto.matches('"').count() {
            // Sólo dos comillas: es el nombre de un bloque.
            2 => dentro = texto.trim_matches('"') == paquete,
            // Cuatro: es una clave con valor.
            4 if dentro && texto.starts_with("\"file\"") => {
                return texto.rsplit('"').nth(1).map(str::to_string);
            }
            _ => {}
        }
    }
    None
}

/// Foto del estado de la conexión activa con un peer.
///
/// Sale de `ISteamNetworkingSockets::GetConnectionInfo`, que es la única fuente
/// que dice la verdad sobre la ruta: los flags de conexión, el POP del relay y
/// la dirección remota.
#[derive(Clone, PartialEq, Eq)]
struct EstadoP2P {
    /// La conexión está abierta y lista para enviar.
    activa: bool,
    /// Steam todavía está negociando la conexión.
    conectando: bool,
    /// `true` si los datos van por un relay de Valve en vez de ir directos.
    relay: bool,
    /// Extremo remoto según Steam: IP del peer, o la del relay si hay relay.
    extremo: Option<(Ipv4Addr, u16)>,
    /// POP de Valve por el que pasa el relay (`iad`, `lax`…).
    pop: Option<String>,
    /// Último RTT medido por el transporte.
    ping_ms: Option<u32>,
    /// Puerto virtual de la conexión activa (0 directo, 1 relay).
    vport: i32,
}

impl EstadoP2P {
    /// Texto para la consola: dice explícitamente si los datos pasan o no por
    /// servidores de Valve.
    fn describe(&self, peer: SteamId) -> String {
        // `m_addrRemote` sólo trae la dirección del peer en las conexiones
        // directas; Steam deja a cero todo lo que va por relay.
        let donde = match self.extremo {
            Some((ip, puerto)) => format!(" · {ip}:{puerto}"),
            None => String::new(),
        };
        let ping = match self.ping_ms {
            Some(ms) => format!(" · {ms} ms"),
            None => String::new(),
        };
        if self.activa {
            let via = if self.relay {
                match &self.pop {
                    Some(pop) => tf!("🔵 SDR relay (POP: {pop})"),
                    None => t!("🔵 SDR relay").to_string(),
                }
            } else {
                t!("🟢 Direct P2P").to_string()
            };
            let enlace = format!("{via}{donde}");
            let cola = format!("vport {}{ping}", self.vport);
            tf!("P2P with {} established: {} · {}", peer.raw(), enlace, cola)
        } else if self.conectando {
            tf!("P2P with {}: connecting…{donde}", peer.raw())
        } else {
            tf!("P2P with {}: inactive{donde}", peer.raw())
        }
    }
}

// ============================================================================
// 5. Host
// ============================================================================

/// Clave de una conexión del Host: un peer de Steam + un ConnID suyo.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct ConnKey {
    peer: u64,
    conn_id: u32,
}

/// Lo que el Host sabe de un peer: si pasó el PIN y sus métricas.
struct PeerSesion {
    /// Ya mandó un `HELLO` con el PIN correcto.
    autenticado: bool,
    /// Último RTT que mide el transporte sobre la conexión activa.
    ping_ms: Option<u32>,
    /// Contadores acumulados de bytes de protocolo en cada sentido.
    rx_bytes: u64,
    tx_bytes: u64,
    /// Velocidad instantánea (KB/s) y contadores de la muestra anterior.
    rx_kbps: f64,
    tx_kbps: f64,
    rx_prev: u64,
    tx_prev: u64,
    muestreo: Instant,
    /// Ruta que está usando Steam ahora mismo.
    relay: bool,
    /// POP de Valve si va por relay.
    pop: Option<String>,
    extremo: Option<(Ipv4Addr, u16)>,
}

impl PeerSesion {
    fn nuevo() -> Self {
        Self {
            autenticado: false,
            ping_ms: None,
            rx_bytes: 0,
            tx_bytes: 0,
            rx_kbps: 0.0,
            tx_kbps: 0.0,
            rx_prev: 0,
            tx_prev: 0,
            muestreo: Instant::now(),
            relay: false,
            pop: None,
            extremo: None,
        }
    }

    /// Recalcula las velocidades con los bytes llegados desde la última vez.
    fn muestrear(&mut self, ahora: Instant) {
        let segundos = ahora.duration_since(self.muestreo).as_secs_f64().max(0.001);
        self.rx_kbps = self.rx_bytes.saturating_sub(self.rx_prev) as f64 / 1024.0 / segundos;
        self.tx_kbps = self.tx_bytes.saturating_sub(self.tx_prev) as f64 / 1024.0 / segundos;
        self.rx_prev = self.rx_bytes;
        self.tx_prev = self.tx_bytes;
        self.muestreo = ahora;
    }

    fn fila(&self, id: u64, conexiones: usize) -> FilaPeer {
        FilaPeer {
            id,
            codigo: encode_short_code(id),
            ping_ms: self.ping_ms,
            rx_kbps: self.rx_kbps,
            tx_kbps: self.tx_kbps,
            bytes: self.rx_bytes + self.tx_bytes,
            conexiones,
            relay: self.relay,
            pop: self.pop.clone(),
            extremo: self.extremo.map(|(ip, puerto)| format!("{ip}:{puerto}")),
        }
    }
}

/// Estado compartido del puente del Host.
struct HostBridge {
    /// Conexiones TCP vivas hacia el Minecraft local.
    conns: Arc<Mutex<HashMap<ConnKey, mpsc::UnboundedSender<TunnelMsg>>>>,
    /// Último mundo LAN detectado (puerto + MOTD).
    world: Arc<Mutex<Option<LanWorld>>>,
    /// Canal hacia el hilo de Steam.
    steam_tx: mpsc::UnboundedSender<SteamCmd>,
    /// Nuestro propio SteamID anónimo (no debería aparecer como peer).
    me: SteamId,
    /// Evita repetir el aviso de loopback en cada paquete.
    warned_self: AtomicBool,
    /// PIN exigido. Vacío = sala pública. Se puede cambiar con la sesión viva.
    pin: Mutex<String>,
    /// Peers vistos, con su autenticación y sus métricas.
    peers: Mutex<HashMap<u64, PeerSesion>>,
    /// Peers bloqueados: se ignora todo lo que manden hasta cerrar la sesión.
    bloqueados: Mutex<HashSet<u64>>,
}

impl HostBridge {
    fn new(
        world: Arc<Mutex<Option<LanWorld>>>,
        steam_tx: mpsc::UnboundedSender<SteamCmd>,
        me: SteamId,
        pin: impl Into<String>,
    ) -> Self {
        Self {
            conns: Arc::new(Mutex::new(HashMap::new())),
            world,
            steam_tx,
            me,
            warned_self: AtomicBool::new(false),
            pin: Mutex::new(pin.into()),
            peers: Mutex::new(HashMap::new()),
            bloqueados: Mutex::new(HashSet::new()),
        }
    }

    /// PIN actual, ya recortado.
    fn pin(&self) -> String {
        self.pin
            .lock()
            .map(|p| p.trim().to_string())
            .unwrap_or_default()
    }

    /// Cambia el PIN con la sesión abierta.
    ///
    /// Los invitados que ya entraron siguen dentro (no se les echa a mitad de
    /// partida); el PIN nuevo se exige a quien llegue a partir de ahora.
    fn poner_pin(&self, nuevo: &str) {
        let nuevo = nuevo.trim();
        let Ok(mut actual) = self.pin.lock() else {
            return;
        };
        if actual.as_str() == nuevo {
            return;
        }
        *actual = nuevo.to_string();
        if nuevo.is_empty() {
            emit!("[Host] PIN disabled: the room is public again.");
        } else {
            emit!(
                "[Host] Room PIN updated ({} digits). Those already inside stay connected.",
                nuevo.chars().count()
            );
        }
        ui_set(
            Fase::Host,
            if nuevo.is_empty() {
                t!("Public room (no PIN)").to_string()
            } else {
                t!("Room protected with a PIN").to_string()
            },
        );
    }

    fn esta_bloqueado(&self, id: u64) -> bool {
        self.bloqueados
            .lock()
            .map(|b| b.contains(&id))
            .unwrap_or(false)
    }

    /// Envía una acción contando el tráfico de subida del peer.
    fn enviar(&self, peer: SteamId, conn_id: u32, action: u8, payload: &[u8]) {
        let data = encode_packet(conn_id, action, payload);
        if let Ok(mut peers) = self.peers.lock() {
            let sesion = peers.entry(peer.raw()).or_insert_with(PeerSesion::nuevo);
            sesion.tx_bytes += data.len() as u64;
        }
        let _ = self.steam_tx.send(SteamCmd::Send { peer, data });
    }

    /// Recalcula velocidades y publica la tabla para la ventana.
    fn muestrear(&self) {
        let ahora = Instant::now();
        let conexiones = {
            let conns = self.conns.lock().unwrap();
            let mut por_peer: HashMap<u64, usize> = HashMap::new();
            for clave in conns.keys() {
                *por_peer.entry(clave.peer).or_insert(0) += 1;
            }
            por_peer
        };

        let filas = {
            let mut peers = self.peers.lock().unwrap();
            let mut filas = Vec::with_capacity(peers.len());
            for (id, sesion) in peers.iter_mut() {
                sesion.muestrear(ahora);
                if sesion.autenticado {
                    filas.push(sesion.fila(*id, conexiones.get(id).copied().unwrap_or(0)));
                }
            }
            filas
        };
        // Orden estable por código para que las filas no bailen cada segundo.
        let mut filas = filas;
        filas.sort_by(|a, b| a.codigo.cmp(&b.codigo));
        ui_peers(filas);
        ui_bloqueados(self.bloqueados.lock().map(|b| b.len()).unwrap_or(0));
    }

    /// Actualiza la ruta (directa o relay), el POP y el extremo de un peer.
    ///
    /// La latencia la mide el transporte en cada conexión y llega en la misma
    /// foto: así el Host ve el RTT real del vport que está usando el invitado.
    fn actualizar_enlace(&self, peer: SteamId, estado: Option<&EstadoP2P>) {
        if let Ok(mut peers) = self.peers.lock() {
            let sesion = peers.entry(peer.raw()).or_insert_with(PeerSesion::nuevo);
            if let Some(estado) = estado {
                sesion.relay = estado.relay;
                sesion.pop = estado.pop.clone();
                sesion.extremo = estado.extremo;
                sesion.ping_ms = estado.ping_ms;
            }
        }
    }

    /// Echa a un peer de la sesión, con o sin bloqueo.
    ///
    /// Se sueltan sus canales (las tareas cierran los sockets TCP de Minecraft),
    /// se le avisa con `DISCONNECT` y se cierra la sesión P2P de Steam.
    fn expulsar(&self, id: u64, banear: bool) {
        let peer = SteamId::from_raw(id);
        let claves: Vec<ConnKey> = {
            let Ok(mut conns) = self.conns.lock() else {
                return;
            };
            let claves: Vec<ConnKey> = conns
                .keys()
                .filter(|clave| clave.peer == id)
                .copied()
                .collect();
            for clave in &claves {
                conns.remove(clave);
            }
            claves
        };
        for clave in &claves {
            self.enviar(peer, clave.conn_id, ACTION_DISCONNECT, &[]);
        }
        if let Ok(mut peers) = self.peers.lock() {
            peers.remove(&id);
        }
        if banear {
            if let Ok(mut bloqueados) = self.bloqueados.lock() {
                bloqueados.insert(id);
            }
            emit!(
                "[Host] {} blocked. They cannot rejoin until the session is closed.",
                encode_short_code(id)
            );
        } else {
            emit!("[Host] {} kicked from the room.", encode_short_code(id));
        }
        let _ = self.steam_tx.send(SteamCmd::CerrarSesion {
            peer,
            bloquear: banear,
        });
        self.muestrear();
    }

    /// Quita todos los bloqueos de la sesión.
    fn desbloquear_todos(&self) {
        let cuantos = match self.bloqueados.lock() {
            Ok(mut bloqueados) => {
                let cuantos = bloqueados.len();
                bloqueados.clear();
                cuantos
            }
            Err(_) => 0,
        };
        if cuantos > 0 {
            emit!("[Host] {cuantos} block(s) cleared.");
        }
        // El transporte es quien rechaza las conexiones entrantes: hay que
        // decirle que olvide la lista o el bloqueo seguiría vigente de hecho.
        let _ = self.steam_tx.send(SteamCmd::LimpiarBloqueos);
        ui_bloqueados(0);
    }
}

/// Vigila el `watch` del listener LAN y mantiene actualizado el mundo actual
/// (puerto y MOTD) que usan los túneles y la respuesta a `ACTION_HELLO`.
fn start_world_watcher(
    mut lan_rx: watch::Receiver<Option<LanWorld>>,
) -> Arc<Mutex<Option<LanWorld>>> {
    let shared = Arc::new(Mutex::new(lan_rx.borrow().clone()));
    let shared_task = Arc::clone(&shared);

    tokio::spawn(async move {
        loop {
            let current = lan_rx.borrow().clone();
            let differs = {
                let guard = shared_task.lock().unwrap();
                *guard != current
            };
            if differs {
                if let Some(world) = current.as_ref() {
                    emit!(
                        "[Host] World updated: \"{}\" -> 127.0.0.1:{}",
                        world.motd,
                        world.port
                    );
                }
                *shared_task.lock().unwrap() = current;
            }
            if lan_rx.changed().await.is_err() {
                break;
            }
        }
    });

    shared
}

/// Procesa un paquete P2P recibido en el Host.
fn host_handle_packet(bridge: &Arc<HostBridge>, peer: SteamId, data: &[u8]) {
    // Cada proceso anónimo tiene su propio SteamID, así que esto sólo puede
    // pasar si alguien pega el código del Host en el propio Host. Sin este
    // filtro, Steam reinyecta el flujo y Minecraft recibe su propio handshake.
    if peer == bridge.me {
        if !bridge.warned_self.swap(true, Ordering::Relaxed) {
            emit!(
                "[Host] NOTICE: packet from your own SteamID ({}); dropped.",
                peer.raw()
            );
        }
        return;
    }

    // Un peer bloqueado no existe para el Host: ni siquiera se cuenta su
    // tráfico. Si vuelve a intentarlo, se queda sin respuesta (y Steam le
    // cerró la sesión P2P en el momento del bloqueo).
    if bridge.esta_bloqueado(peer.raw()) {
        return;
    }

    let Some((conn_id, action, payload)) = decode_packet(data) else {
        return;
    };
    let key = ConnKey {
        peer: peer.raw(),
        conn_id,
    };

    let autenticado = {
        let mut peers = bridge.peers.lock().unwrap();
        let sesion = peers.entry(peer.raw()).or_insert_with(PeerSesion::nuevo);
        sesion.rx_bytes += data.len() as u64;
        sesion.autenticado
    };

    // El HELLO es lo único que se atiende sin autenticación: es justo el paso
    // que la obtiene.
    if action == ACTION_HELLO {
        let recibido = String::from_utf8_lossy(payload);
        let pin = bridge.pin();
        if !pin_aceptado(Some(&pin), &recibido) {
            emit!(
                "[Host] {} tried to join with a wrong PIN.",
                encode_short_code(peer.raw())
            );
            bridge.enviar(peer, CONN_CONTROL, ACTION_AUTH_REJECT, MSG_PIN.as_bytes());
            return;
        }

        let nueva = {
            let mut peers = bridge.peers.lock().unwrap();
            let sesion = peers.entry(peer.raw()).or_insert_with(PeerSesion::nuevo);
            let nueva = !sesion.autenticado;
            sesion.autenticado = true;
            nueva
        };
        if nueva {
            let como = if pin.is_empty() {
                t!("public room")
            } else {
                t!("correct PIN")
            };
            emit!(
                "[Host] Player authenticated: {} ({como})",
                encode_short_code(peer.raw())
            );
            bridge.muestrear();
        }

        let motd = bridge
            .world
            .lock()
            .unwrap()
            .as_ref()
            .map(|w| w.motd.clone())
            .unwrap_or_default();
        bridge.enviar(peer, CONN_CONTROL, ACTION_INFO, motd.as_bytes());
        return;
    }

    // Todo lo demás exige haber pasado el PIN: si no, se ignora (el invitado
    // reintenta y acaba entrando cuando su HELLO llegue).
    if !autenticado {
        return;
    }

    match action {
        ACTION_CONNECT => {
            let world = bridge.world.lock().unwrap().clone();
            let Some(world) = world else {
                // Todavía no hay mundo abierto en LAN: rechazamos educadamente.
                bridge.enviar(peer, conn_id, ACTION_DISCONNECT, &[]);
                return;
            };

            // Canal de salida (Steam -> TCP). El buffer del canal absorbe los
            // paquetes que lleguen mientras se establece la conexión TCP.
            let (out_tx, out_rx) = mpsc::unbounded_channel::<TunnelMsg>();

            {
                let mut guard = bridge.conns.lock().unwrap();
                // Ignorar un CONNECT duplicado (reintento del cliente).
                if guard.contains_key(&key) {
                    return;
                }
                guard.insert(key, out_tx);
            }

            emit!(
                "[Host] New ConnID {} connection from peer {}",
                conn_id,
                encode_short_code(peer.raw())
            );

            let bridge_hijo = Arc::clone(bridge);
            tokio::spawn(async move {
                match TcpStream::connect((Ipv4Addr::LOCALHOST, world.port)).await {
                    Ok(stream) => {
                        // Confirmar al invitado antes de que empiece a mandar
                        // datos de Minecraft: así ninguno de los dos lados
                        // escribe en un túnel que aún no existe.
                        bridge_hijo.enviar(peer, conn_id, ACTION_ACK, &[]);
                        host_tunnel(key, peer, conn_id, stream, out_rx, bridge_hijo).await;
                    }
                    Err(e) => {
                        emit_err!("[Host] Could not open 127.0.0.1:{}: {e}", world.port);
                        bridge_hijo.conns.lock().unwrap().remove(&key);
                        bridge_hijo.enviar(peer, conn_id, ACTION_DISCONNECT, &[]);
                    }
                }
            });
        }

        ACTION_DATA => {
            let sender = bridge.conns.lock().unwrap().get(&key).cloned();
            match sender {
                Some(tx) => {
                    // Si la tarea murió, el envío falla y limpiamos abajo.
                    if tx.send(TunnelMsg::Data(payload.to_vec())).is_err() {
                        bridge.conns.lock().unwrap().remove(&key);
                    }
                }
                None => {
                    // Datos para una conexión que ya no existe.
                    bridge.enviar(peer, conn_id, ACTION_DISCONNECT, &[]);
                }
            }
        }

        ACTION_DISCONNECT => {
            let existed = bridge.conns.lock().unwrap().remove(&key).is_some();
            if existed {
                emit!(
                    "[Host] Peer {} closed connection ConnID {}",
                    encode_short_code(peer.raw()),
                    conn_id
                );
            }
        }

        _ => {
            // Acción desconocida: ignorar (compatibilidad hacia adelante).
        }
    }
}

/// Bombea bytes entre un `TcpStream` local de Minecraft y el peer de Steam.
async fn host_tunnel(
    key: ConnKey,
    peer: SteamId,
    conn_id: u32,
    stream: TcpStream,
    mut incoming: mpsc::UnboundedReceiver<TunnelMsg>,
    bridge: Arc<HostBridge>,
) {
    let (mut reader, mut writer) = stream.into_split();
    let mut buf = vec![0u8; TCP_CHUNK_SIZE];
    let mut notify_peer = false;

    loop {
        tokio::select! {
            // Steam -> Minecraft
            maybe = incoming.recv() => {
                match maybe {
                    Some(TunnelMsg::Data(payload)) => {
                        if writer.write_all(&payload).await.is_err() {
                            notify_peer = true;
                            break;
                        }
                    }
                    // El invitado nunca nos manda ACK; se ignora por simetría.
                    Some(TunnelMsg::Ack) => {}
                    // El canal se cerró: el peer pidió desconectar o el mapa
                    // eliminó la entrada.
                    None => break,
                }
            }
            // Minecraft -> Steam
            read = reader.read(&mut buf) => {
                match read {
                    Ok(0) => { notify_peer = true; break; }   // EOF local
                    Ok(n) => bridge.enviar(peer, conn_id, ACTION_DATA, &buf[..n]),
                    Err(_) => { notify_peer = true; break; }
                }
            }
        }
    }

    bridge.conns.lock().unwrap().remove(&key);
    let _ = writer.shutdown().await;
    if notify_peer {
        bridge.enviar(peer, conn_id, ACTION_DISCONNECT, &[]);
    }
    emit!("[Host] Connection ConnID {conn_id} closed");
}

/// Modo Host completo: averigua qué mundo servir (anuncio «Abrir en LAN» o un
/// puerto fijo), publica su código de conexión (el SteamID anónimo) y ejecuta
/// el puente hasta que el usuario pare.
///
/// `ordenes` trae lo que la ventana pide con la sala ya abierta: cambiar el
/// PIN, expulsar o bloquear jugadores. En modo consola el canal está vacío y
/// la espera no molesta.
async fn run_host(
    cmd_tx: mpsc::UnboundedSender<SteamCmd>,
    mut evt_rx: mpsc::UnboundedReceiver<SteamEvent>,
    me: SteamId,
    mut stop: watch::Receiver<bool>,
    ordenes: &mut mpsc::UnboundedReceiver<CmdGui>,
    pin_inicial: String,
    origen: OrigenMundo,
) -> io::Result<()> {
    let pin = pin_inicial.trim().to_string();
    emit!();
    if pin.is_empty() {
        emit!("[Host] Public room (no PIN).");
    } else {
        emit!("[Host] Protected room: the PIN will be required to join.");
    }

    // El código ya es válido aunque falte el mundo: el invitado puede pegarlo
    // y quedarse esperando. Así se lo puedes pasar mientras abres el LAN.
    ui_codigo(me.raw());

    let (world, manual) = match origen {
        OrigenMundo::Lan => {
            emit!("[Host] Listening for Minecraft announcements on 224.0.2.60:4445 ...");
            emit!("[Host] Open your world in Minecraft with \"Open to LAN\".");
            ui_set(
                Fase::Host,
                t!("Waiting for you to open the world in Minecraft (Open to LAN)…").to_string(),
            );
            let mut lan_rx = spawn_lan_listener()?;
            let world = wait_for_lan_world(&mut lan_rx).await?;
            emit!(
                "[Host] World ready: \"{}\" (127.0.0.1:{})",
                world.motd,
                world.port
            );
            // El vigilante sigue el LAN por si cambias de mundo a mitad.
            (start_world_watcher(lan_rx), None)
        }
        OrigenMundo::Manual { puerto, motd } => {
            // Sin multicast y sin esperas: el servidor ya está abierto (o lo
            // abrirá el usuario) en `127.0.0.1:<puerto>`.
            emit!(
                "[Host] Manual server: \"{motd}\" -> 127.0.0.1:{puerto} (without waiting for the LAN announcement)."
            );
            let world = LanWorld { port: puerto, motd };
            let shared = Arc::new(Mutex::new(Some(world.clone())));
            (shared, Some(world))
        }
    };

    let corto = encode_short_code(me.raw());
    emit!();
    emit!("==================================================================");
    emit!("  Room code: {corto}");
    emit!("  Full ID:        {}", me.raw());
    emit!("  Give either of the two to your friend. It changes on every run.");
    emit!("==================================================================");
    emit!();

    // La ventana muestra el código corto en grande y permite copiarlo.
    ui_codigo(me.raw());

    let bridge = Arc::new(HostBridge::new(Arc::clone(&world), cmd_tx.clone(), me, pin));

    // Abrir los dos puertos virtuales (directo y relay) en cuanto se pueda.
    let _ = cmd_tx.send(SteamCmd::AbrirEscucha);

    // Modo manual: comprobar cada pocos segundos que el puerto responde, para
    // que el cartel diga si el servidor está de verdad abierto.
    let mut reloj_metricas = tokio::time::interval(Duration::from_secs(1));
    reloj_metricas.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut reloj_puerto = tokio::time::interval(Duration::from_secs(3));
    reloj_puerto.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let puerto_manual = manual.as_ref().map(|w| w.port);
    let mut puerto_arriba: Option<bool> = None;

    if let Some(world) = manual.as_ref() {
        ui_set(
            Fase::Host,
            tf!(
                "🟡 Port {} configured (make sure the server is running)",
                world.port
            ),
        );
    } else {
        ui_set(
            Fase::Host,
            tf!(
                "World: {} — waiting for players",
                world
                    .lock()
                    .unwrap()
                    .as_ref()
                    .map(|w| w.motd.clone())
                    .unwrap_or_default()
            ),
        );
    }

    emit!("[Host] Waiting for players...");

    loop {
        tokio::select! {
            event = evt_rx.recv() => {
                match event {
                    Some(SteamEvent::P2P { peer, data }) => {
                        host_handle_packet(&bridge, peer, &data);
                    }
                    Some(SteamEvent::Enlace { peer, estado }) => {
                        bridge.actualizar_enlace(peer, estado.as_ref());
                    }
                    Some(SteamEvent::Ruta { peer, vport, motivo }) => {
                        emit!(
                            "[Host] Route to {}: {} (vport {})",
                            encode_short_code(peer.raw()),
                            motivo_visible(&motivo),
                            vport.map(|v| v.to_string()).unwrap_or_else(|| "—".into())
                        );
                    }
                    Some(SteamEvent::Log(msg)) => emit!("[Steam] {msg}"),
                    Some(_) => {}
                    None => break,
                }
            }
            orden = siguiente_orden(ordenes) => {
                match orden {
                    CmdGui::FijarPin(nuevo) => bridge.poner_pin(&nuevo),
                    CmdGui::Expulsar(id) => bridge.expulsar(id, false),
                    CmdGui::Bloquear(id) => bridge.expulsar(id, true),
                    CmdGui::DesbloquearTodos => bridge.desbloquear_todos(),
                    // Abrir u unirse a otra sala con una ya abierta: se ignora.
                    CmdGui::SerHost { .. } | CmdGui::Unirse { .. } => {}
                    CmdGui::FijarModo(_) | CmdGui::Recalibrar => {}
                }
            }
            _ = reloj_metricas.tick() => bridge.muestrear(),
            _ = reloj_puerto.tick(), if puerto_manual.is_some() => {
                let puerto = puerto_manual.unwrap_or_default();
                let arriba = puerto_responde(puerto).await;
                if puerto_arriba != Some(arriba) {
                    puerto_arriba = Some(arriba);
                    if arriba {
                        emit!(
                            "[Host] Server up on port {puerto}: waiting for players."
                        );
                        ui_set(
                            Fase::Host,
                            tf!("🟢 Server up on port {puerto} — waiting for players"),
                        );
                    } else {
                        emit!(
                            "[Host] Port {puerto} is not responding yet. Open the Minecraft server on that port."
                        );
                        ui_set(
                            Fase::Host,
                            tf!(
                                "🟡 Port {puerto} configured (make sure the server is running)"
                            ),
                        );
                    }
                }
            }
            _ = esperar_parada(&mut stop) => {
                emit!("\n[Host] Shutting down...");
                break;
            }
        }
    }

    ui_peers(Vec::new());
    ui_bloqueados(0);
    Ok(())
}

/// ¿Hay algo escuchando en `127.0.0.1:<puerto>`? Sirve para el cartel del modo
/// servidor manual: un `connect` que termina bien significa que el servidor de
/// Minecraft está abierto.
async fn puerto_responde(puerto: u16) -> bool {
    tokio::time::timeout(
        Duration::from_millis(700),
        TcpStream::connect((Ipv4Addr::LOCALHOST, puerto)),
    )
    .await
    .is_ok_and(|r| r.is_ok())
}

// ============================================================================
// 6. Invitado (cliente)
// ============================================================================

/// Métricas del enlace del invitado con el Host.
struct MetricasCliente {
    rx_bytes: u64,
    tx_bytes: u64,
    rx_kbps: f64,
    tx_kbps: f64,
    rx_prev: u64,
    tx_prev: u64,
    muestreo: Instant,
    ping_ms: Option<u32>,
    relay: bool,
    pop: Option<String>,
    extremo: Option<(Ipv4Addr, u16)>,
}

impl MetricasCliente {
    fn nuevas() -> Self {
        Self {
            rx_bytes: 0,
            tx_bytes: 0,
            rx_kbps: 0.0,
            tx_kbps: 0.0,
            rx_prev: 0,
            tx_prev: 0,
            muestreo: Instant::now(),
            ping_ms: None,
            relay: false,
            pop: None,
            extremo: None,
        }
    }

    fn muestrear(&mut self, ahora: Instant) {
        let segundos = ahora.duration_since(self.muestreo).as_secs_f64().max(0.001);
        self.rx_kbps = self.rx_bytes.saturating_sub(self.rx_prev) as f64 / 1024.0 / segundos;
        self.tx_kbps = self.tx_bytes.saturating_sub(self.tx_prev) as f64 / 1024.0 / segundos;
        self.rx_prev = self.rx_bytes;
        self.tx_prev = self.tx_bytes;
        self.muestreo = ahora;
    }
}

/// Estado compartido del puente del invitado.
struct ClientBridge {
    host: SteamId,
    /// Conexiones TCP locales de Minecraft indexadas por ConnID.
    conns: Mutex<HashMap<u32, mpsc::UnboundedSender<TunnelMsg>>>,
    steam_tx: mpsc::UnboundedSender<SteamCmd>,
    next_conn_id: AtomicU32,
    /// Nuestro propio SteamID anónimo (para descartar un loopback imposible).
    me: SteamId,
    /// Evita repetir el aviso en cada paquete.
    warned_self: AtomicBool,
    /// MOTD que anuncia el proxy falso; se actualiza al recibir `ACTION_INFO`.
    motd_tx: watch::Sender<Option<String>>,
    /// Marca que ya llegó el MOTD real (deja de mandar HELLO).
    got_info: AtomicBool,
    /// PIN de la sala, tal como lo escribió el usuario (vacío = sin PIN).
    pin: String,
    /// El Host rechazó el PIN: se dejan de mandar HELLO y CONNECT.
    rechazado: AtomicBool,
    /// Ya se avisó de que el Host cerró la sesión (expulsión o bloqueo).
    avisado_cierre: AtomicBool,
    /// Tráfico, latencia y ruta del enlace.
    metricas: Mutex<MetricasCliente>,
}

impl ClientBridge {
    fn new(
        host: SteamId,
        steam_tx: mpsc::UnboundedSender<SteamCmd>,
        me: SteamId,
        motd_tx: watch::Sender<Option<String>>,
        pin: impl Into<String>,
    ) -> Self {
        Self {
            host,
            conns: Mutex::new(HashMap::new()),
            steam_tx,
            next_conn_id: AtomicU32::new(1),
            me,
            warned_self: AtomicBool::new(false),
            motd_tx,
            got_info: AtomicBool::new(false),
            pin: pin.into().trim().to_string(),
            rechazado: AtomicBool::new(false),
            avisado_cierre: AtomicBool::new(false),
            metricas: Mutex::new(MetricasCliente::nuevas()),
        }
    }

    /// Envía una acción al Host contando el tráfico de subida.
    fn enviar(&self, conn_id: u32, action: u8, payload: &[u8]) {
        let data = encode_packet(conn_id, action, payload);
        if let Ok(mut metricas) = self.metricas.lock() {
            metricas.tx_bytes += data.len() as u64;
        }
        let _ = self.steam_tx.send(SteamCmd::Send {
            peer: self.host,
            data,
        });
    }

    /// Recalcula velocidades y publica el estado del enlace para la ventana.
    fn muestrear(&self) {
        let ahora = Instant::now();
        let conexiones = self.conns.lock().map(|c| c.len()).unwrap_or(0);
        let fila = {
            let Ok(mut metricas) = self.metricas.lock() else {
                return;
            };
            metricas.muestrear(ahora);
            FilaPeer {
                id: self.host.raw(),
                codigo: encode_short_code(self.host.raw()),
                ping_ms: metricas.ping_ms,
                rx_kbps: metricas.rx_kbps,
                tx_kbps: metricas.tx_kbps,
                bytes: metricas.rx_bytes + metricas.tx_bytes,
                conexiones,
                relay: metricas.relay,
                pop: metricas.pop.clone(),
                extremo: metricas
                    .extremo
                    .map(|(ip, puerto)| format!("{ip}:{puerto}")),
            }
        };
        ui_enlace(Some(fila));
    }

    /// Guarda la ruta, el POP, el extremo y el ping que publica Steam.
    fn actualizar_enlace(&self, estado: Option<&EstadoP2P>) {
        let Some(estado) = estado else {
            return;
        };
        if let Ok(mut metricas) = self.metricas.lock() {
            metricas.relay = estado.relay;
            metricas.pop = estado.pop.clone();
            metricas.extremo = estado.extremo;
            metricas.ping_ms = estado.ping_ms;
        }
    }
}

/// Procesa un paquete P2P recibido en el invitado.
fn client_handle_packet(bridge: &ClientBridge, peer: SteamId, data: &[u8]) {
    // Un proceso no puede hablar consigo mismo: si el "Host" tiene nuestro
    // SteamID, Steam reinyecta los bytes y Minecraft recibiría su propio
    // handshake. Se descarta y se avisa una sola vez.
    if peer == bridge.me {
        if !bridge.warned_self.swap(true, Ordering::Relaxed) {
            emit!(
                "[Client] NOTICE: packet from your own SteamID ({}); dropped. The Host code cannot be this process's own.",
                peer.raw()
            );
        }
        return;
    }

    let Some((conn_id, action, payload)) = decode_packet(data) else {
        return;
    };
    if let Ok(mut metricas) = bridge.metricas.lock() {
        metricas.rx_bytes += data.len() as u64;
    }

    match action {
        ACTION_INFO => {
            // El Host nos dice cómo se llama su mundo para el anuncio LAN.
            if let Ok(text) = std::str::from_utf8(payload) {
                if !text.is_empty() {
                    if !bridge.got_info.swap(true, Ordering::Relaxed) {
                        emit!("[Client] Host MOTD: {text}");
                    }
                    let _ = bridge.motd_tx.send(Some(text.to_string()));
                }
            }
        }
        ACTION_AUTH_REJECT => {
            // El Host exige un PIN que no tenemos (o no coincide): dejar de
            // insistir y decírselo al usuario sin rodeos.
            if !bridge.rechazado.swap(true, Ordering::Relaxed) {
                let motivo = String::from_utf8_lossy(payload);
                emit!(
                    "[Client] Access denied by the Host: {}",
                    motivo_visible(&motivo)
                );
                ui_set(
                    Fase::Error,
                    t!("🔒 Access denied: the Host requires a valid PIN"),
                );
            }
        }
        ACTION_PING | ACTION_PONG => {
            // El transporte responde los PING en la conexión por la que llegan
            // y mide el RTT él mismo; aquí no hay nada que hacer.
        }
        ACTION_ACK => {
            if let Some(tx) = bridge.conns.lock().unwrap().get(&conn_id).cloned() {
                let _ = tx.send(TunnelMsg::Ack);
            }
        }
        ACTION_DATA => {
            let sender = bridge.conns.lock().unwrap().get(&conn_id).cloned();
            match sender {
                Some(tx) => {
                    if tx.send(TunnelMsg::Data(payload.to_vec())).is_err() {
                        // La conexión TCP local murió: avisar al Host.
                        bridge.conns.lock().unwrap().remove(&conn_id);
                        bridge.enviar(conn_id, ACTION_DISCONNECT, &[]);
                    }
                }
                None => {
                    bridge.enviar(conn_id, ACTION_DISCONNECT, &[]);
                }
            }
        }
        ACTION_DISCONNECT => {
            // Al quitar el emisor, la tarea del túnel cierra el socket.
            if bridge.conns.lock().unwrap().remove(&conn_id).is_some() {
                emit!("[Client] The Host closed connection ConnID {conn_id}");
            }
        }
        ACTION_CONNECT => {
            // El Host no inicia conexiones; se ignora.
        }
        _ => {}
    }
}

/// Acepta conexiones del Minecraft local (una por ping de la lista y otra por
/// cada intento de entrar al mundo) y las publica en el mapa de ConnIDs.
///
/// Como el anuncio sale con la IP LAN como origen, Minecraft puede conectar
/// tanto a `127.0.0.1:puerto` como a `<ip-lan>:puerto`; el listener escucha en
/// `0.0.0.0`, pero sólo se aceptan peers de la propia máquina para que nadie de
/// la red local use el proxy sin permiso.
async fn client_accept_loop(
    bridge: Arc<ClientBridge>,
    listener: TcpListener,
    local_ip: Option<Ipv4Addr>,
) {
    loop {
        match listener.accept().await {
            Ok((stream, addr)) => {
                if !is_local_peer(addr, local_ip) {
                    emit!("[Client] External connection rejected: {addr}");
                    drop(stream);
                    continue;
                }

                // Si el Host ya cerró la sesión (expulsión, bloqueo o PIN mal),
                // no hay a quién pedirle el túnel: se cierra al momento y se
                // avisa una sola vez, que Minecraft reintenta cada poco.
                if bridge.rechazado.load(Ordering::Relaxed) {
                    if !bridge.avisado_cierre.swap(true, Ordering::Relaxed) {
                        emit!(
                            "[Client] The Host closed the session: close CraftLink and join again when they let you back in."
                        );
                    }
                    drop(stream);
                    continue;
                }

                let conn_id = bridge.next_conn_id.fetch_add(1, Ordering::Relaxed);
                let (tx, rx) = mpsc::unbounded_channel::<TunnelMsg>();
                bridge.conns.lock().unwrap().insert(conn_id, tx);

                emit!("[Client] Minecraft connected from {addr} (ConnID {conn_id})");

                // El CONNECT (y sus reintentos) los gestiona el propio túnel:
                // no se lee nada de Minecraft hasta que el Host confirma.
                tokio::spawn(client_tunnel(conn_id, stream, rx, Arc::clone(&bridge)));
            }
            Err(e) => {
                emit_err!("[Client] Error accepting local connection: {e}");
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }
    }
}

/// Bombea bytes entre el Minecraft local y el Host por Steam.
///
/// Fase 1: manda `CONNECT` y lo reintenta hasta que el Host responde `ACK`
/// (o `DISCONNECT`/timeout). Mientras tanto NO lee del socket de Minecraft:
/// el handshake se queda en el buffer TCP del sistema y no se pierde si Steam
/// tarda en establecer la sesión P2P.
/// Fase 2: bombeo normal en ambos sentidos.
async fn client_tunnel(
    conn_id: u32,
    stream: TcpStream,
    mut incoming: mpsc::UnboundedReceiver<TunnelMsg>,
    bridge: Arc<ClientBridge>,
) {
    let (mut reader, mut writer) = stream.into_split();
    let mut buf = vec![0u8; TCP_CHUNK_SIZE];
    let mut notify_host = false;

    // --- Fase 1: handshake ------------------------------------------------
    let mut acked = false;
    let mut timed_out = false;
    let mut early_data: Vec<Vec<u8>> = Vec::new();

    {
        let deadline = Instant::now() + CONNECT_TIMEOUT;
        let mut retry = tokio::time::interval(CONNECT_RETRY);
        retry.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        loop {
            // Si el Host ya rechazó el PIN, insistir sólo daría la lata.
            if bridge.rechazado.load(Ordering::Relaxed) {
                break;
            }
            tokio::select! {
                _ = retry.tick() => {
                    if Instant::now() >= deadline {
                        timed_out = true;
                        break;
                    }
                    bridge.enviar(conn_id, ACTION_CONNECT, &[]);
                }
                maybe = incoming.recv() => {
                    match maybe {
                        Some(TunnelMsg::Ack) => {
                            acked = true;
                            break;
                        }
                        // Un DATA antes del ACK también confirma que el Host
                        // abrió su lado; se guarda para escribirlo después.
                        Some(TunnelMsg::Data(payload)) => {
                            acked = true;
                            early_data.push(payload);
                            break;
                        }
                        None => break,
                    }
                }
            }
        }
    }

    if !acked {
        bridge.conns.lock().unwrap().remove(&conn_id);
        let _ = writer.shutdown().await;
        if timed_out {
            bridge.enviar(conn_id, ACTION_DISCONNECT, &[]);
            emit!(
                "[Client] ConnID {conn_id}: the Host did not confirm the connection within {} s.",
                CONNECT_TIMEOUT.as_secs()
            );
        }
        return;
    }

    for payload in early_data {
        if writer.write_all(&payload).await.is_err() {
            notify_host = true;
            break;
        }
    }

    // --- Fase 2: bombeo normal -------------------------------------------
    if !notify_host {
        loop {
            tokio::select! {
                // Host -> Minecraft
                maybe = incoming.recv() => {
                    match maybe {
                        Some(TunnelMsg::Data(payload)) => {
                            if writer.write_all(&payload).await.is_err() {
                                notify_host = true;
                                break;
                            }
                        }
                        Some(TunnelMsg::Ack) => {}
                        None => break,
                    }
                }
                // Minecraft -> Host
                read = reader.read(&mut buf) => {
                    match read {
                        Ok(0) => { notify_host = true; break; }
                        Ok(n) => bridge.enviar(conn_id, ACTION_DATA, &buf[..n]),
                        Err(_) => { notify_host = true; break; }
                    }
                }
            }
        }
    }

    bridge.conns.lock().unwrap().remove(&conn_id);
    let _ = writer.shutdown().await;
    if notify_host {
        bridge.enviar(conn_id, ACTION_DISCONNECT, &[]);
    }
    emit!("[Client] Connection ConnID {conn_id} closed");
}

/// Modo Invitado completo: levanta el proxy local, anuncia el mundo falso con
/// el MOTD que le dé el Host y ejecuta el puente hasta que el usuario pare.
#[allow(clippy::too_many_arguments)]
async fn run_client(
    cmd_tx: mpsc::UnboundedSender<SteamCmd>,
    mut evt_rx: mpsc::UnboundedReceiver<SteamEvent>,
    host: SteamId,
    me: SteamId,
    mut stop: watch::Receiver<bool>,
    ordenes: &mut mpsc::UnboundedReceiver<CmdGui>,
    pin: String,
    modo: ModoRuta,
) -> io::Result<()> {
    emit!();
    emit!(
        "[Client] Host: {} ({})",
        encode_short_code(host.raw()),
        host.raw()
    );
    emit!("[Client] Route: {}", modo.etiqueta());
    ui_set(
        Fase::Invitado,
        tf!("Connecting to the Host {}…", encode_short_code(host.raw())),
    );

    // Un proceso no puede ser su propio Host: Steam reinyecta los paquetes y
    // Minecraft acabaría recibiendo su propio handshake. Con identidades
    // anónimas es imposible (cada proceso recibe un ID nuevo), pero el filtro
    // se queda como red de seguridad.
    if host == me {
        emit!();
        emit!("==================================================================");
        emit!(
            "  ERROR: that code belongs to this very process ({}).",
            me.raw()
        );
        emit!("  Paste the code shown in the Host window.");
        emit!("==================================================================");
        return Ok(());
    }

    // Proxy TCP local. Escucha en todas las interfaces porque el anuncio sale
    // con la IPv4 LAN como origen; el puerto lo elige el sistema operativo.
    let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
    let local_port = listener.local_addr()?.port();
    let local_ip = primary_ipv4();
    match local_ip {
        Some(ip) => emit!(
            "[Client] Local proxy listening on 127.0.0.1:{local_port} (and {ip}:{local_port})"
        ),
        None => emit!("[Client] Local proxy listening on port {local_port}"),
    }
    // Dirección para "Conexión directa" si prefieres no usar la lista LAN.
    emit!("[Client] Local address: 127.0.0.1:{local_port}");
    ui_puerto_local(local_port);

    // Abrir las conexiones de Steam cuanto antes: el HELLO que va justo debajo
    // se encola y sale en cuanto la ruta esté lista.
    let _ = cmd_tx.send(SteamCmd::Conectar { peer: host, modo });

    // Anuncio falso en la lista de Multijugador de Minecraft. Hasta que el
    // Host conteste a ACTION_HELLO usamos un nombre genérico.
    let (motd_tx, motd_rx) = watch::channel(Some(t!("Host's world").to_string()));
    spawn_lan_announcer(local_port, motd_rx);
    emit!("[Client] Advertising the world on 224.0.2.60:4445 (it will show in Multiplayer)");
    emit!("[Client] Join the world from the Minecraft list.");
    emit!();
    ui_set(
        Fase::Invitado,
        t!("Join the world from Multiplayer in Minecraft"),
    );

    let pin = pin.trim().to_string();
    if !pin.is_empty() {
        emit!("[Client] Room with PIN: it will be sent to the Host in the greeting.");
    }
    let bridge = Arc::new(ClientBridge::new(host, cmd_tx.clone(), me, motd_tx, pin));
    tokio::spawn(client_accept_loop(Arc::clone(&bridge), listener, local_ip));

    // Pedir al Host el MOTD real y autenticarse con el PIN. Se reintenta
    // porque el primer paquete puede perderse mientras Steam abre la sesión.
    {
        let bridge = Arc::clone(&bridge);
        tokio::spawn(async move {
            for _ in 0..30 {
                if bridge.got_info.load(Ordering::Relaxed)
                    || bridge.rechazado.load(Ordering::Relaxed)
                {
                    return;
                }
                bridge.enviar(CONN_CONTROL, ACTION_HELLO, bridge.pin.as_bytes());
                tokio::time::sleep(Duration::from_millis(1500)).await;
            }
            if !bridge.got_info.load(Ordering::Relaxed) && !bridge.rechazado.load(Ordering::Relaxed)
            {
                emit!(
                    "[Client] The Host did not answer the greeting. Check that the Host window is still open and that the code is theirs."
                );
            }
        });
    }

    let mut reloj_metricas = tokio::time::interval(Duration::from_secs(1));
    reloj_metricas.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            event = evt_rx.recv() => {
                match event {
                    Some(SteamEvent::P2P { peer, data }) => {
                        // Sólo confiamos en el Host al que nos hemos conectado.
                        if peer == host {
                            client_handle_packet(&bridge, peer, &data);
                        }
                    }
                    Some(SteamEvent::Enlace { peer, estado }) => {
                        if peer == host {
                            bridge.actualizar_enlace(estado.as_ref());
                        }
                    }
                    Some(SteamEvent::Ruta { peer, vport, motivo }) => {
                        if peer == host {
                            let como = match vport {
                                Some(0) => t!("🟢 direct").to_string(),
                                Some(1) => t!("🔵 SDR relay").to_string(),
                                Some(otro) => format!("vport {otro}"),
                                None => t!("no connection").to_string(),
                            };
                            emit!("[Client] Route: {como} — {}", motivo_visible(&motivo));
                            // Si el Host echó al invitado, insistir con HELLO o
                            // con túneles nuevos sólo daría la lata: se marca
                            // igual que un PIN rechazado.
                            let echado = motivo == sockets::TEXTO_EXPULSADO
                                || motivo == sockets::TEXTO_BLOQUEADO;
                            if echado {
                                bridge.rechazado.store(true, Ordering::Relaxed);
                            }
                            ui_set(
                                Fase::Invitado,
                                if echado {
                                    motivo_visible(&motivo)
                                } else if vport.is_some() {
                                    t!("Connected to the Host through Steam").to_string()
                                } else {
                                    t!("No connection to the Host").to_string()
                                },
                            );
                            // El HELLO del principio pudo salir antes de que la
                            // ruta elegida estuviera abierta: se repite para que
                            // el Host conteste el MOTD por la conexión buena.
                            if !bridge.rechazado.load(Ordering::Relaxed) {
                                bridge.enviar(CONN_CONTROL, ACTION_HELLO, bridge.pin.as_bytes());
                            }
                        }
                    }
                    Some(SteamEvent::Log(msg)) => emit!("[Steam] {msg}"),
                    Some(_) => {}
                    None => break,
                }
            }
            orden = siguiente_orden(ordenes) => {
                match orden {
                    CmdGui::FijarModo(nuevo) => {
                        emit!("[Client] Switching the route to: {}", nuevo.etiqueta());
                        let _ = cmd_tx.send(SteamCmd::FijarModo(nuevo));
                    }
                    CmdGui::Recalibrar => {
                        emit!("[Client] Measuring the route again…");
                        let _ = cmd_tx.send(SteamCmd::Recalibrar);
                    }
                    // La moderación no aplica al invitado: se descarta para no
                    // bloquear el canal de órdenes.
                    _ => {}
                }
            }
            _ = reloj_metricas.tick() => bridge.muestrear(),
            _ = esperar_parada(&mut stop) => {
                emit!("\n[Client] Disconnecting...");
                break;
            }
        }
    }

    ui_enlace(None);
    Ok(())
}

// ============================================================================
// 7. Esperas de eventos de Steam
// ============================================================================

/// Espera el primer mundo LAN detectado (Ctrl+C aborta el proceso de forma
/// natural, sin dejar el runtime colgado).
async fn wait_for_lan_world(
    lan_rx: &mut watch::Receiver<Option<LanWorld>>,
) -> io::Result<LanWorld> {
    if let Some(world) = lan_rx.borrow().clone() {
        return Ok(world);
    }

    let wait = async {
        loop {
            if lan_rx.changed().await.is_err() {
                return Err(io::Error::other(t!("the LAN listener stopped")));
            }
            if let Some(world) = lan_rx.borrow().clone() {
                return Ok(world);
            }
        }
    };

    match tokio::time::timeout(Duration::from_secs(600), wait).await {
        Ok(result) => result,
        Err(_) => Err(io::Error::other(t!(
            "no LAN world was detected in 10 minutes"
        ))),
    }
}

/// Espera a que Valve asigne el SteamID anónimo del GameServer.
async fn wait_for_logon(evt_rx: &mut mpsc::UnboundedReceiver<SteamEvent>) -> io::Result<SteamId> {
    let wait = async {
        loop {
            match evt_rx.recv().await {
                Some(SteamEvent::LoggedOn(id)) => return Ok(id),
                Some(SteamEvent::LogonFailed(e)) => return Err(io::Error::other(e)),
                Some(SteamEvent::Log(msg)) => emit!("[Steam] {msg}"),
                Some(_) => {}
                None => return Err(io::Error::other(t!("the Steam thread stopped"))),
            }
        }
    };

    match tokio::time::timeout(Duration::from_secs(60), wait).await {
        Ok(result) => result,
        Err(_) => Err(io::Error::other(t!(
            "Steam did not complete the anonymous logon within 60 s (blocked network?)"
        ))),
    }
}

// ============================================================================
// 8. Entrada de consola y `main`
// ============================================================================

/// Lee una línea de la consola sin bloquear el runtime.
async fn prompt_line(prompt: &str) -> io::Result<String> {
    print!("{prompt}");
    io::stdout().flush()?;

    let line = tokio::task::spawn_blocking(|| {
        let mut line = String::new();
        io::stdin().read_line(&mut line)?;
        Ok::<String, io::Error>(line.trim().to_string())
    })
    .await
    .map_err(|e| io::Error::other(tf!("console read cancelled: {e}")))??;

    Ok(line)
}

fn print_banner() {
    emit!("==================================================");
    emit!("  CraftLink  ·  Minecraft LAN over Steam P2P");
    emit!("  AppID {} · no TUN/TAP · local proxy", APP_ID);
    emit!("  Anonymous GameServer: no Steam running and no account.");
    emit!("==================================================");
}

/// Prepara la consola para el modo `--cli`.
///
/// El ejecutable usa el subsistema "windows" para que el doble clic no abra una
/// consola negra. Si se lanza desde una terminal, los handles ya son válidos y
/// aquí sólo se fija UTF-8; si no existen (por ejemplo `start craftlink.exe
/// --cli`), nos enganchamos a la consola del proceso padre y la reabrimos.
#[cfg(windows)]
fn preparar_consola() {
    use std::os::windows::io::AsRawHandle as _;

    extern "system" {
        fn GetStdHandle(nd: u32) -> *mut core::ffi::c_void;
        fn SetStdHandle(nd: u32, handle: *mut core::ffi::c_void) -> i32;
        fn AttachConsole(pid: u32) -> i32;
        fn GetConsoleWindow() -> *mut core::ffi::c_void;
        fn SetConsoleOutputCP(cp: u32) -> i32;
        fn SetConsoleCP(cp: u32) -> i32;
    }

    /// `STD_INPUT_HANDLE`
    const ENTRADA: u32 = -10i32 as u32;
    /// `STD_OUTPUT_HANDLE`
    const SALIDA: u32 = -11i32 as u32;
    /// `STD_ERROR_HANDLE`
    const SALIDA_ERROR: u32 = -12i32 as u32;
    /// `ATTACH_PARENT_PROCESS`
    const ADJUNTAR_PADRE: u32 = -1i32 as u32;

    // SAFETY: son llamadas Win32 sin punteros a memoria propia salvo los
    // handles, que se abren con `File` y se filtran a propósito para que sigan
    // vivos mientras dure el proceso.
    unsafe {
        let valido =
            |h: *mut core::ffi::c_void| !h.is_null() && h as isize != -1 && h as isize != 0;

        if !valido(GetStdHandle(SALIDA)) {
            if GetConsoleWindow().is_null() {
                AttachConsole(ADJUNTAR_PADRE);
            }
            if let Ok(f) = std::fs::File::options()
                .read(true)
                .write(true)
                .open("CONOUT$")
            {
                let h = f.as_raw_handle();
                SetStdHandle(SALIDA, h);
                SetStdHandle(SALIDA_ERROR, h);
                std::mem::forget(f);
            }
            if !valido(GetStdHandle(ENTRADA)) {
                if let Ok(f) = std::fs::File::options().read(true).open("CONIN$") {
                    SetStdHandle(ENTRADA, f.as_raw_handle());
                    std::mem::forget(f);
                }
            }
        }

        // 65001 = UTF-8: así el MOTD con acentos se ve bien.
        SetConsoleOutputCP(65001);
        SetConsoleCP(65001);
    }
}

#[cfg(not(windows))]
fn preparar_consola() {}

/// Prepara la carpeta de datos cuando el programa va empaquetado en AppImage.
///
/// Dentro de un AppImage el ejecutable está en un montaje de solo lectura, y
/// el cliente de Steam escribe en la carpeta actual sus `appcache`, `logs`,
/// `steam_appid.txt`… Si el lanzador define `CRAFTLINK_DATA_DIR`, se cambia a
/// esa carpeta (dentro del HOME del usuario) antes de tocar nada.
fn preparar_datos_portables() {
    let Some(dir) = std::env::var_os("CRAFTLINK_DATA_DIR") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    if std::fs::create_dir_all(&dir).is_ok() {
        if let Err(e) = std::env::set_current_dir(&dir) {
            eprintln!(
                "{}",
                tf!("Could not use the data folder {}: {e}", dir.display())
            );
        }
    }
}

/// Carpeta donde van las librerías del cliente de Steam.
///
/// Normalmente la del ejecutable. En un AppImage esa carpeta no se puede
/// escribir, así que se usa `CRAFTLINK_DATA_DIR` (la misma carpeta de datos).
fn carpeta_cliente_steam(exe_dir: &std::path::Path) -> std::path::PathBuf {
    std::env::var_os("CRAFTLINK_DATA_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| exe_dir.to_path_buf())
}

/// Vuelve a lanzar el proceso con `LD_LIBRARY_PATH` apuntando a la carpeta del
/// ejecutable, si es que ahí están las librerías del cliente de Steam.
///
/// `libsteam_api.so` carga el cliente con `dlopen("steamclient.so")`, es decir,
/// por nombre y sin ruta. En Linux esa búsqueda no mira el `RUNPATH` del
/// ejecutable ni el de la propia librería: sólo `LD_LIBRARY_PATH`. Y esa
/// variable se lee una sola vez, al arrancar el proceso, así que la única forma
/// de fijarla desde dentro del programa es relanzarse.
///
/// Se hace antes de crear la ventana o de tocar Steam, así que no se pierde
/// nada: la consola, los argumentos (`--cli`) y la entrada estándar se heredan.
/// `CRAFTLINK_RELANZADO` evita el bucle si alguna vez la variable no surte
/// efecto.
#[cfg(unix)]
fn relanzar_con_librerias() {
    if std::env::var_os("CRAFTLINK_RELANZADO").is_some() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(dir) = exe.parent() else {
        return;
    };
    if !dir.join("steamclient.so").is_file() {
        return;
    }

    let actual = std::env::var_os("LD_LIBRARY_PATH").unwrap_or_default();
    if std::env::split_paths(&actual).any(|p| p == dir) {
        return;
    }

    let mut nuevo = dir.as_os_str().to_os_string();
    if !actual.is_empty() {
        nuevo.push(":");
        nuevo.push(&actual);
    }

    // Las líneas que dejó la preparación del cliente (copia o descarga) se
    // pierden al relanzar: se pasan al hijo para que las muestre en su registro
    // en vez de que el usuario vea una espera sin explicación.
    let mut avisos = Vec::new();
    if let Ok(mut previas) = ARRANQUE.lock() {
        avisos.append(&mut previas);
    }

    let mut orden = std::process::Command::new(&exe);
    orden
        .args(std::env::args_os().skip(1))
        .env("LD_LIBRARY_PATH", &nuevo)
        .env("CRAFTLINK_RELANZADO", "1");
    if !avisos.is_empty() {
        orden.env(AVISOS_RELANZADO, avisos.join("\n"));
    }
    let hijo = orden.status();

    match hijo {
        // El hijo ya hizo el trabajo: se hereda su código de salida.
        Ok(estado) => std::process::exit(estado.code().unwrap_or(1)),
        // Si no se pudo relanzar se sigue igual: es peor abortar que intentarlo
        // sin las librerías del cliente.
        Err(e) => emit_err!("[Steam] Could not relaunch with LD_LIBRARY_PATH: {e}"),
    }
}

#[cfg(not(unix))]
fn relanzar_con_librerias() {}

/// Variable por la que el proceso relanzado recibe los avisos ya escritos.
const AVISOS_RELANZADO: &str = "CRAFTLINK_AVISOS";

/// Vuelve a escribir los avisos que dejó el proceso anterior antes de relanzar.
///
/// Sin esto, en el modo ventana la preparación del cliente de Steam (copiar o
/// descargar) quedaría invisible: el registro empieza en el relanzamiento.
fn mostrar_avisos_previos() {
    let Some(texto) = std::env::var_os(AVISOS_RELANZADO) else {
        return;
    };
    for linea in texto.to_string_lossy().lines() {
        emit!("{linea}");
    }
    std::env::remove_var(AVISOS_RELANZADO);
}

/// Lee órdenes de moderación por la consola mientras dura la sesión.
///
/// Es el equivalente de los botones de la ventana en el modo `--cli`: con la
/// sala abierta se pueden escribir `expulsar <código>`, `bloquear <código>`,
/// `desbloquear`, `pin <texto>`, `modo <1-4>` y `recalibrar`.
fn start_stdin_orders(tx: mpsc::UnboundedSender<CmdGui>) {
    tokio::spawn(async move {
        loop {
            let linea = tokio::task::spawn_blocking(|| {
                let mut linea = String::new();
                match io::stdin().read_line(&mut linea) {
                    Ok(0) => None,
                    Ok(_) => Some(linea.trim().to_string()),
                    Err(_) => None,
                }
            })
            .await;

            let Ok(Some(linea)) = linea else {
                break;
            };
            if linea.is_empty() {
                continue;
            }

            let mut partes = linea.splitn(2, char::is_whitespace);
            let orden = partes.next().unwrap_or("").to_ascii_lowercase();
            let resto = partes.next().unwrap_or("").trim().to_string();

            let cmd = match orden.as_str() {
                "expulsar" | "bloquear" | "kick" | "block" => {
                    match decode_connection_code(&resto) {
                        Ok(id) => {
                            if matches!(orden.as_str(), "expulsar" | "kick") {
                                CmdGui::Expulsar(id)
                            } else {
                                CmdGui::Bloquear(id)
                            }
                        }
                        Err(e) => {
                            emit_err!("[Console] Invalid code: {e}");
                            continue;
                        }
                    }
                }
                "desbloquear" | "unblock" => CmdGui::DesbloquearTodos,
                "pin" => CmdGui::FijarPin(resto),
                "modo" | "mode" => match resto.as_str() {
                    "1" | "" => CmdGui::FijarModo(ModoRuta::Inteligente),
                    "2" => CmdGui::FijarModo(ModoRuta::Automatico),
                    "3" => CmdGui::FijarModo(ModoRuta::SoloDirecto),
                    "4" => CmdGui::FijarModo(ModoRuta::ForzarRelay),
                    otro => {
                        emit_err!("[Console] Mode \"{otro}\": use 1, 2, 3 or 4.");
                        continue;
                    }
                },
                "recalibrar" | "recalibrate" => CmdGui::Recalibrar,
                "idioma" | "lang" | "language" | "lengua" => {
                    if resto.is_empty() {
                        emit!(
                            "[Console] Current language: {} ({}). Available: {}.",
                            crate::i18n::actual().nombre,
                            crate::i18n::actual().codigo,
                            lista_idiomas()
                        );
                    } else if crate::i18n::fijar(&resto) {
                        crate::i18n::guardar_preferencia(crate::i18n::actual().codigo);
                        emit!(
                            "[Console] Language changed to {}.",
                            crate::i18n::actual().nombre
                        );
                    } else {
                        emit_err!(
                            "[Console] Unknown language: \"{}\". Available: {}.",
                            resto,
                            lista_idiomas()
                        );
                    }
                    continue;
                }
                "ayuda" | "help" => {
                    emit!(
                        "[Console] kick <code> · block <code> · unblock · pin <text> · mode <1-4> · recalibrate · language <code>"
                    );
                    continue;
                }
                _ => {
                    emit_err!("[Console] Unknown command: \"{linea}\" (type `help`).");
                    continue;
                }
            };

            if tx.send(cmd).is_err() {
                break;
            }
        }
    });
}

/// Arranca el GameServer anónimo y espera a que Valve asigne su SteamID.
async fn iniciar_steam() -> io::Result<(
    mpsc::UnboundedSender<SteamCmd>,
    mpsc::UnboundedReceiver<SteamEvent>,
    SteamId,
)> {
    // --- Inicialización de Steamworks como GameServer anónimo ---------------
    // No usa la cuenta de Steam del usuario ni necesita el cliente abierto: el
    // cliente embebido (steamclient64.dll / steamclient.so) se registra como
    // game server anónimo y Valve le asigna un SteamID propio.
    write_steam_appid_file();
    if !CLIENTE_STEAM_LISTO.load(Ordering::Relaxed) {
        emit!();
        emit!("NOTICE: could not install the embedded Steam client.");
        emit!("  CraftLink can work without Steam running, but it needs");
        emit!("  {} next to the executable.", CLIENTE_STEAM.join(", "));
        emit!("  They are copied from Steam if installed, or downloaded from the");
        emit!("  Valve CDN. Check your Internet connection and make sure `curl`");
        emit!("  works.");
        emit!();
    }
    let query_port = free_udp_port()
        .map_err(|e| io::Error::other(tf!("could not reserve a local UDP port: {e}")))?;
    let (server, client) = Server::init(
        Ipv4Addr::UNSPECIFIED,
        27015,
        query_port,
        ServerMode::NoAuthentication,
        "craftlink-1",
    )
    .map_err(|e| {
        io::Error::other(tf!(
            "could not start the anonymous GameServer (AppID {APP_ID}): {e}"
        ))
    })?;

    // Hilo único que posee la API de Steam.
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel::<SteamCmd>();
    let (evt_tx, mut evt_rx) = mpsc::unbounded_channel::<SteamEvent>();
    sockets::start_steam_pump(server, client, cmd_rx, evt_tx);

    // El SteamID sólo es válido cuando Valve ya asignó la cuenta anónima.
    emit!("Connecting to Steam (anonymous game server)...");
    let me = wait_for_logon(&mut evt_rx).await?;
    Ok((cmd_tx, evt_rx, me))
}

/// Valida el código que pega el invitado (corto o decimal) y lo convierte en
/// SteamID.
fn parsear_codigo(texto: &str) -> io::Result<SteamId> {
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
fn motivo_visible(motivo: &str) -> String {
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
fn lista_idiomas() -> String {
    crate::i18n::IDIOMAS
        .iter()
        .map(|idioma| format!("{} ({})", idioma.codigo, idioma.nombre))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Modo consola clásico. Sólo se entra con `--cli` desde una terminal.
async fn run_cli() -> Result<(), Box<dyn std::error::Error>> {
    print_banner();
    let (cmd_tx, evt_rx, me) = iniciar_steam().await?;
    emit!("Steam: AnonGameServer {}\n", me.raw());

    // Ctrl+C se convierte en la misma señal de parada que usa la ventana al
    // cerrarse, así Host y Cliente tienen un único camino de salida.
    let (stop_tx, stop_rx) = watch::channel(false);
    tokio::spawn(async move {
        match tokio::signal::ctrl_c().await {
            Ok(()) => {
                let _ = stop_tx.send(true);
            }
            Err(e) => {
                emit_err!("Could not listen for Ctrl+C: {e}");
                // Mantener vivo el emisor: si se cae, el bucle creería que
                // alguien pidió parada y se cerraría solo.
                std::future::pending::<()>().await;
            }
        }
    });

    // --- Menú ---------------------------------------------------------------
    emit!("Select a mode:");
    emit!("  [1] Be Host (Create Room)");
    emit!("  [2] Join Room (Paste Host code)");
    let choice = prompt_line("> ").await?;

    // La consola no tiene ventana: se le da un canal de órdenes alimentado por
    // lo que se escriba, para que Host y Cliente usen el mismo bucle que en la
    // GUI (expulsar, bloquear, cambiar el PIN o el modo de ruta).
    let (ordenes_tx, mut ordenes) = mpsc::unbounded_channel::<CmdGui>();

    match choice.as_str() {
        "1" => {
            let pin = prompt_line(t!("Room PIN (optional, Enter = no PIN): ")).await?;
            emit!("Where the world comes from:");
            emit!("  [1] Detect \"Open to LAN\" (automatic)");
            emit!("  [2] Dedicated server / manual port");
            let origen = match prompt_line("> ").await?.as_str() {
                "2" => {
                    let texto = prompt_line(t!("Local TCP port (Enter = 25565): ")).await?;
                    let puerto = if texto.trim().is_empty() {
                        25565
                    } else {
                        match validar_puerto(&texto) {
                            Ok(puerto) => puerto,
                            Err(e) => return Err(io::Error::other(e).into()),
                        }
                    };
                    let texto = prompt_line(t!("Server name (Enter = CraftLink Server): ")).await?;
                    let motd = if texto.trim().is_empty() {
                        t!("CraftLink Server").to_string()
                    } else {
                        texto
                    };
                    OrigenMundo::Manual { puerto, motd }
                }
                _ => OrigenMundo::Lan,
            };
            emit!("[Console] With the room open you can type `ayuda` (or `help`) to see the commands.");
            start_stdin_orders(ordenes_tx.clone());
            run_host(cmd_tx, evt_rx, me, stop_rx, &mut ordenes, pin, origen).await?
        }
        "2" => {
            let raw = prompt_line(t!("Paste the Host code (CL-… or the ID): ")).await?;
            let host = parsear_codigo(&raw)?;
            let pin = prompt_line(t!("PIN (optional, Enter = no PIN): ")).await?;
            emit!("Connection route:");
            for (i, modo) in ModoRuta::TODOS.iter().enumerate() {
                emit!("  [{}] {}", i + 1, modo.etiqueta());
            }
            let modo = match prompt_line("> ").await?.trim() {
                "2" => ModoRuta::Automatico,
                "3" => ModoRuta::SoloDirecto,
                "4" => ModoRuta::ForzarRelay,
                _ => ModoRuta::Inteligente,
            };
            start_stdin_orders(ordenes_tx.clone());
            run_client(cmd_tx, evt_rx, host, me, stop_rx, &mut ordenes, pin, modo).await?;
        }
        other => {
            return Err(io::Error::other(tf!("invalid option: \"{other}\" (use 1 or 2)")).into());
        }
    }

    Ok(())
}

/// Modo ventana: arranca Steam y espera la orden de los botones.
async fn run_gui(
    mut ordenes: mpsc::UnboundedReceiver<CmdGui>,
) -> Result<(), Box<dyn std::error::Error>> {
    emit!("CraftLink · Minecraft LAN over Steam P2P");

    let (cmd_tx, evt_rx, me) = match iniciar_steam().await {
        Ok(partes) => partes,
        Err(e) => {
            ui_set(Fase::Error, tf!("Could not connect to Steam: {e}"));
            emit_err!("{e}");
            return Ok(());
        }
    };
    emit!("Steam: AnonGameServer {}", me.raw());
    // El código de sala no se enseña hasta que hay sala: hasta aquí sólo
    // sabemos que Steam respondió.
    ui_set(Fase::Listo, t!("Ready").to_string());

    // El emisor debe seguir vivo: si se suelta, `esperar_parada` interpreta el
    // cierre del canal como una orden de parada.
    let (_stop_tx, stop_rx) = watch::channel(false);

    // Espera la orden que abre sesión. Los interruptores globales de Steam
    // (modo relay) se atienden aquí mismo y se sigue esperando: si no, tocar
    // la casilla antes de empezar cerraría la ventana.
    let resultado: Result<(), Box<dyn std::error::Error>> = match ordenes.recv().await {
        Some(CmdGui::SerHost { pin, origen }) => {
            emit!("[Window] Host mode");
            run_host(cmd_tx, evt_rx, me, stop_rx, &mut ordenes, pin, origen)
                .await
                .map_err(Into::into)
        }
        Some(CmdGui::Unirse { codigo, pin, modo }) => {
            emit!("[Window] Joining {codigo}");
            match parsear_codigo(&codigo) {
                Ok(host) => run_client(cmd_tx, evt_rx, host, me, stop_rx, &mut ordenes, pin, modo)
                    .await
                    .map_err(Into::into),
                Err(e) => Err(e.into()),
            }
        }
        // Moderación o cambio de PIN sin sala abierta: no hay a quién aplicarlo.
        Some(_) => Ok(()),
        None => Ok(()),
    };

    match &resultado {
        Ok(()) => ui_set(
            Fase::Terminado,
            t!("Session ended. You can close the window now."),
        ),
        Err(e) => {
            ui_set(Fase::Error, e.to_string());
            emit_err!("{e}");
        }
    }
    resultado
}

fn main() {
    // En un AppImage el ejecutable vive en un montaje de solo lectura y Steam
    // escribe en la carpeta actual: `AppRun` deja aquí un directorio propio del
    // usuario y el programa trabaja desde él.
    preparar_datos_portables();
    i18n::iniciar();

    // Si venimos de un relanzamiento, lo que ya se contó antes de relanzar
    // (copiar o descargar el cliente de Steam) va primero al registro.
    mostrar_avisos_previos();

    // Cliente de Steam: si Steam está instalado se usan sus librerías; si no,
    // se descargan del CDN de Valve. Va antes de abrir la ventana y antes del
    // relanzamiento, porque el relanzamiento de Linux necesita las librerías
    // ya en el disco.
    let cliente_ok = ensure_steam_client_dlls();
    CLIENTE_STEAM_LISTO.store(cliente_ok, Ordering::Relaxed);

    // En Linux el cliente de Steam se busca por `LD_LIBRARY_PATH`, que sólo se
    // puede fijar al arrancar: si hace falta, se relanza el proceso una vez.
    relanzar_con_librerias();

    // El modo consola sólo se activa a mano desde una terminal. Sin `--cli`
    // (doble clic) se abre la ventana.
    let pide_cli = std::env::args()
        .skip(1)
        .any(|arg| matches!(arg.as_str(), "--cli" | "-cli" | "cli"));

    if pide_cli {
        preparar_consola();
        let runtime = match tokio::runtime::Runtime::new() {
            Ok(rt) => rt,
            Err(e) => {
                eprintln!("{}", tf!("Could not create the async runtime: {e}"));
                std::process::exit(1);
            }
        };
        match runtime.block_on(run_cli()) {
            Ok(()) => {
                emit!("CraftLink finished.");
                std::process::exit(0);
            }
            Err(e) => {
                emit_err!("\n[Error] {e}");
                emit_err!(
                    "Suggestion: check your Internet connection and that steam_appid.txt (480) and steam_api64.dll are next to the .exe."
                );
                std::process::exit(1);
            }
        }
    }

    #[cfg(any(windows, unix))]
    {
        gui::run(run_gui);
    }

    #[cfg(not(any(windows, unix)))]
    {
        eprintln!(
            "{}",
            t!("Window mode is only available on Windows and Linux.")
        );
        eprintln!("{}", t!("Use `craftlink --cli` for console mode."));
        std::process::exit(1);
    }
}

// ============================================================================
// 9. Ventana (egui / eframe)
// ============================================================================

/// Ventana de CraftLink, dibujada con `egui` a través de `eframe`.
///
/// egui es un motor de interfaz inmediato: cada repintado declara la interfaz
/// completa y el motor resuelve el layout, el scroll, las fuentes, el escalado
/// por DPI, el foco, el teclado y el portapapeles. Se escribe en Rust puro (no
/// hace falta C++ ni un runtime web).
///
/// La ventana es **oscura por defecto** (gris azulado muy oscuro, no negro
/// puro) y tiene un botón para pasar al tema claro. En Windows el tema oscuro
/// se aplica también a la barra de título, para que no quede un marco blanco.
///
/// Reparto de trabajo, igual que en el resto del programa:
/// * Este módulo vive en el hilo principal y **sólo pinta**.
/// * El núcleo (Tokio + Steamworks) corre en otro hilo; aquí se le mandan
///   órdenes por canal y se leen sus mensajes en cada repintado. Así la ventana
///   nunca se congela esperando a la red ni a Steam.
///
/// En Linux funciona igual: `eframe` usa wgpu sobre Vulkan (o GL) y las fuentes
/// se buscan en las rutas habituales de `fontconfig`.
mod gui {
    use super::{
        iniciar_estado_ui, salida_error, validar_puerto, CmdGui, Fase, FilaPeer, ModoRuta,
        OrigenMundo, ESTADO_UI, SALIDA_VENTANA,
    };
    use crate::{t, tf};
    use eframe::egui;
    use egui::{Color32, FontFamily, FontId, RichText, Stroke};
    #[cfg(windows)]
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    /// Líneas de registro que se conservan. Las más viejas se descartan para
    /// que una partida de varias horas no se coma la memoria.
    const MAX_LINEAS: usize = 3000;

    /// Cuánto dura un aviso efímero ("copiado", "pega un código"...).
    const DURACION_AVISO: Duration = Duration::from_secs(3);

    /// Ancho máximo del contenido: en pantallas grandes no se estira sin
    /// sentido, se queda centrado.
    const ANCHO_MAX: f32 = 960.0;

    /// Ancho mínimo para repartir el contenido en dos columnas. Por debajo,
    /// las tarjetas se apilan para que sigan siendo legibles.
    const ANCHO_DOS_COLUMNAS: f32 = 820.0;

    /// Hueco entre las dos columnas del rediseño (coincide con el espaciado
    /// horizontal por defecto de egui, así que no hace falta forzarlo).
    const HUECO_COLUMNAS: f32 = 10.0;

    /// Margen entre el contenido y los bordes de la ventana.
    const MARGEN: f32 = 20.0;

    /// Nombre de la familia tipográfica seminegrita (títulos y botones).
    const FAMILIA_FUERTE: &str = "craftlink-fuerte";

    // --- Paleta -------------------------------------------------------------

    /// Colores de un tema completo.
    ///
    /// Todos los widgets leen de aquí, así que cambiar de tema es cambiar de
    /// struct: no hay ni un color suelto por el código de la interfaz.
    #[derive(Clone, Copy)]
    struct Paleta {
        /// Fondo de la ventana (detrás de las tarjetas).
        fondo: Color32,
        /// Fondo de las tarjetas.
        tarjeta: Color32,
        /// Borde de 1 px de tarjetas y controles.
        borde: Color32,
        /// Texto principal.
        texto: Color32,
        /// Texto secundario, ayudas y textos de relleno.
        tenue: Color32,
        /// Texto del registro: algo más suave que el principal.
        log: Color32,
        /// Acento: verde de Minecraft, para acciones y estado correcto.
        acento: Color32,
        /// Acento al pasar el ratón o pulsar.
        acento_fuerte: Color32,
        /// Texto sobre el acento (el botón principal).
        acento_texto: Color32,
        /// Fondo teñido del acento (píldora de estado y caja del código).
        acento_suave: Color32,
        /// Rojo para errores.
        error: Color32,
        /// Fondo teñido del error.
        error_suave: Color32,
        /// Azul de la ruta por relay de Valve (opuesto al verde de la directa).
        relay: Color32,
        /// Fondo de lo deshabilitado.
        apagado: Color32,
        /// Relleno de botones secundarios y barra de scroll.
        control: Color32,
        /// Fondo de los campos de texto (un escalón por debajo de la tarjeta).
        campo: Color32,
        /// Sombra de las tarjetas.
        sombra: egui::epaint::Shadow,
        /// Si es el tema oscuro (sólo para elegir la base de `Visuals`).
        oscura: bool,
    }

    impl Paleta {
        /// Tema oscuro: gris azulado muy oscuro, tarjetas un escalón más
        /// claras, bordes fríos y un verde vivo para lo accionable.
        ///
        /// No se usa negro puro (#000): cansa la vista y aplana las sombras.
        fn oscura() -> Self {
            Self {
                fondo: Color32::from_rgb(0x0E, 0x10, 0x14),
                tarjeta: Color32::from_rgb(0x16, 0x19, 0x1F),
                borde: Color32::from_rgb(0x26, 0x2B, 0x33),
                texto: Color32::from_rgb(0xE8, 0xEB, 0xF0),
                tenue: Color32::from_rgb(0x98, 0xA1, 0xAE),
                log: Color32::from_rgb(0xC0, 0xC7, 0xD2),
                acento: Color32::from_rgb(0x35, 0xC4, 0x6B),
                acento_fuerte: Color32::from_rgb(0x4A, 0xDA, 0x81),
                acento_texto: Color32::from_rgb(0x06, 0x14, 0x0B),
                acento_suave: Color32::from_rgb(0x11, 0x29, 0x1D),
                error: Color32::from_rgb(0xFF, 0x7A, 0x6B),
                error_suave: Color32::from_rgb(0x2B, 0x15, 0x12),
                relay: Color32::from_rgb(0x6C, 0xB6, 0xF2),
                apagado: Color32::from_rgb(0x1A, 0x1E, 0x24),
                control: Color32::from_rgb(0x1C, 0x21, 0x29),
                campo: Color32::from_rgb(0x10, 0x13, 0x18),
                sombra: egui::epaint::Shadow {
                    offset: [0, 2],
                    blur: 8,
                    spread: 0,
                    color: Color32::from_black_alpha(110),
                },
                oscura: true,
            }
        }

        /// Tema claro: el mismo diseño sobre papel.
        fn clara() -> Self {
            Self {
                fondo: Color32::from_rgb(0xF6, 0xF7, 0xF9),
                tarjeta: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                borde: Color32::from_rgb(0xE3, 0xE7, 0xEC),
                texto: Color32::from_rgb(0x17, 0x1A, 0x1F),
                tenue: Color32::from_rgb(0x6B, 0x74, 0x82),
                log: Color32::from_rgb(0x3B, 0x43, 0x50),
                acento: Color32::from_rgb(0x1B, 0x7D, 0x45),
                acento_fuerte: Color32::from_rgb(0x14, 0x62, 0x35),
                acento_texto: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                acento_suave: Color32::from_rgb(0xEA, 0xF5, 0xEF),
                error: Color32::from_rgb(0xA9, 0x33, 0x27),
                error_suave: Color32::from_rgb(0xFC, 0xEC, 0xEA),
                relay: Color32::from_rgb(0x1F, 0x6F, 0xB8),
                apagado: Color32::from_rgb(0xF3, 0xF4, 0xF6),
                control: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                campo: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                sombra: egui::epaint::Shadow {
                    offset: [0, 1],
                    blur: 4,
                    spread: 0,
                    color: Color32::from_black_alpha(16),
                },
                oscura: false,
            }
        }

        /// Paleta del tema pedido.
        fn de(oscura: bool) -> Self {
            if oscura {
                Self::oscura()
            } else {
                Self::clara()
            }
        }

        /// Construye los `Visuals` de egui a partir de la paleta.
        fn visuals(&self) -> egui::Visuals {
            let mut v = if self.oscura {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            };

            v.panel_fill = self.fondo;
            v.window_fill = self.fondo;
            v.extreme_bg_color = self.campo;
            v.faint_bg_color = self.apagado;
            v.hyperlink_color = self.acento;
            v.window_shadow = self.sombra;
            v.popup_shadow = self.sombra;

            let w = &mut v.widgets;
            w.noninteractive.bg_fill = self.tarjeta;
            w.noninteractive.weak_bg_fill = self.tarjeta;
            w.noninteractive.bg_stroke = Stroke::new(1.0, self.borde);
            w.noninteractive.fg_stroke = Stroke::new(1.0, self.texto);
            w.noninteractive.corner_radius = egui::CornerRadius::same(7);

            w.inactive.bg_fill = self.control;
            w.inactive.weak_bg_fill = self.control;
            w.inactive.bg_stroke = Stroke::new(1.0, self.borde);
            w.inactive.fg_stroke = Stroke::new(1.0, self.texto);
            w.inactive.corner_radius = egui::CornerRadius::same(7);

            w.hovered.bg_fill = self.acento_suave;
            w.hovered.weak_bg_fill = self.acento_suave;
            w.hovered.bg_stroke = Stroke::new(1.0, self.acento);
            w.hovered.fg_stroke = Stroke::new(1.0, self.acento_fuerte);
            w.hovered.corner_radius = egui::CornerRadius::same(7);

            w.active.bg_fill = self.acento_suave;
            w.active.weak_bg_fill = self.acento_suave;
            w.active.bg_stroke = Stroke::new(1.0, self.acento);
            w.active.fg_stroke = Stroke::new(1.0, self.acento_fuerte);
            w.active.corner_radius = egui::CornerRadius::same(7);

            v.selection.bg_fill = self.acento_suave;
            v.selection.stroke = Stroke::new(1.0, self.acento);

            v
        }
    }

    /// Pestaña activa de la tarjeta «Juega»: sólo una de las dos acciones se
    /// muestra a la vez, para no competir por el mismo espacio.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Pestana {
        Host,
        Invitado,
    }

    /// Copia de lo que publica el núcleo para pintar un repintado completo.
    struct Vista {
        fase: Fase,
        codigo: Option<String>,
        codigo_corto: Option<String>,
        peers: Vec<FilaPeer>,
        enlace: Option<FilaPeer>,
        bloqueados: usize,
        puerto_local: Option<u16>,
    }

    /// Estado propio de la ventana: lo que el usuario escribe y lo que ya se ha
    /// leído del canal de registro.
    struct Ventana {
        /// Órdenes hacia el núcleo asíncrono.
        ordenes: tokio::sync::mpsc::UnboundedSender<CmdGui>,
        /// Líneas que emite el núcleo con `emit!`.
        lineas: std::sync::mpsc::Receiver<String>,
        registro: Vec<String>,
        /// Contenido del campo "Código del Host".
        entrada: String,
        /// PIN que se usará al abrir el mundo (y que se puede cambiar en vivo).
        pin_host: String,
        /// PIN que se enviará al unirse.
        pin_guest: String,
        /// Último PIN que se mandó al núcleo con la sala ya abierta: evita
        /// repetir la orden en cada repintado.
        pin_aplicado: String,
        /// Modo de ruta elegido para la próxima conexión de invitado.
        modo: ModoRuta,
        /// `true` si el Host servirá un puerto fijo en vez de esperar el LAN.
        origen_manual: bool,
        /// Pestaña abierta en la tarjeta «Juega» antes de abrir sesión.
        pestana: Pestana,
        /// Puerto TCP del servidor dedicado/manual.
        puerto_manual: String,
        /// Nombre que se publica como MOTD en el modo manual.
        motd_manual: String,
        /// Último modo enviado al núcleo con la sesión de invitado abierta.
        modo_aplicado: ModoRuta,
        /// Instante en que se pidió el último cambio de ruta. Mientras esté
        /// puesto, la tarjeta del enlace enseña «cambiando…» en vez de la ruta
        /// vieja, que es lo que hacía parecer que no surtía efecto.
        cambio_ruta: Option<Instant>,
        /// Aviso breve con la marca de tiempo en que caduca.
        aviso: Option<(String, Instant)>,
        /// Tema activo. Arranca en oscuro.
        oscuro: bool,
        /// Último tema aplicado a egui (para no repetir el cambio cada frame).
        tema_aplicado: bool,
        /// Ventana nativa, para pedirle a Windows la barra de título oscura.
        #[cfg_attr(not(windows), allow(dead_code))]
        hwnd: isize,
    }

    impl Ventana {
        fn new(
            ordenes: tokio::sync::mpsc::UnboundedSender<CmdGui>,
            lineas: std::sync::mpsc::Receiver<String>,
        ) -> Self {
            Self {
                ordenes,
                lineas,
                registro: Vec::with_capacity(256),
                entrada: String::new(),
                pin_host: String::new(),
                pin_guest: String::new(),
                pin_aplicado: String::new(),
                modo: ModoRuta::default(),
                origen_manual: false,
                pestana: Pestana::Host,
                puerto_manual: "25565".to_string(),
                motd_manual: t!("CraftLink Server").to_string(),
                modo_aplicado: ModoRuta::default(),
                cambio_ruta: None,
                aviso: None,
                oscuro: true,
                tema_aplicado: true,
                hwnd: 0,
            }
        }

        /// Vuelca al registro las líneas nuevas que haya dejado el núcleo.
        fn drenar(&mut self) {
            while let Ok(linea) = self.lineas.try_recv() {
                self.registro.push(linea);
            }
            if self.registro.len() > MAX_LINEAS {
                let sobran = self.registro.len() - MAX_LINEAS;
                self.registro.drain(..sobran);
            }
        }

        /// Muestra un mensaje corto durante unos segundos.
        fn avisar(&mut self, texto: impl Into<String>) {
            self.aviso = Some((texto.into(), Instant::now()));
        }

        /// Aviso vigente, si todavía no ha caducado.
        fn aviso_vigente(&self) -> Option<&str> {
            match &self.aviso {
                Some((texto, cuando)) if cuando.elapsed() < DURACION_AVISO => Some(texto),
                _ => None,
            }
        }

        /// Abre el mundo con el PIN escrito (vacío = sala pública).
        fn ser_host(&mut self) {
            let pin = self.pin_host.trim().to_string();
            let origen = if self.origen_manual {
                let puerto = match validar_puerto(&self.puerto_manual) {
                    Ok(puerto) => puerto,
                    Err(e) => {
                        self.avisar(tf!("Invalid port: {e}"));
                        return;
                    }
                };
                let motd = self.motd_manual.trim();
                OrigenMundo::Manual {
                    puerto,
                    motd: if motd.is_empty() {
                        t!("CraftLink Server").to_string()
                    } else {
                        motd.to_string()
                    },
                }
            } else {
                OrigenMundo::Lan
            };
            match self.ordenes.send(CmdGui::SerHost {
                pin: pin.clone(),
                origen,
            }) {
                Ok(()) => {
                    self.pin_aplicado = pin;
                    self.avisar(if self.origen_manual {
                        t!("Waiting for players on the manual port…")
                    } else {
                        t!("Waiting for you to open the world in Minecraft…")
                    });
                }
                Err(_) => self.avisar(t!("The previous session is still open")),
            }
        }

        /// Manda el código (y el PIN) al núcleo. Devuelve `false` si no se pudo.
        fn conectar(&mut self) -> bool {
            let codigo = self.entrada.trim().to_string();
            if codigo.is_empty() {
                self.avisar(t!("Paste the Host code first"));
                return false;
            }
            let orden = CmdGui::Unirse {
                codigo,
                pin: self.pin_guest.trim().to_string(),
                modo: self.modo,
            };
            match self.ordenes.send(orden) {
                Ok(()) => {
                    // La ruta elegida viaja en la propia orden: no hace falta
                    // mandarla otra vez al núcleo en el primer repintado.
                    self.modo_aplicado = self.modo;
                    self.avisar(t!("Connecting to the Host…"));
                    true
                }
                Err(_) => {
                    self.avisar(t!("The previous session is still open"));
                    false
                }
            }
        }

        /// «Pegar y conectar»: lee el portapapeles, limpia el código y conecta.
        fn pegar_y_conectar(&mut self) {
            let texto = match arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
                Ok(texto) => texto,
                Err(_) => {
                    self.avisar(t!("Could not read the clipboard; paste with Ctrl+V"));
                    return;
                }
            };
            // Un mensaje copiado del registro puede traer el código en medio:
            // se queda con la primera palabra que parezca un código.
            let candidato = texto
                .split_whitespace()
                .find(|trozo| trozo.to_ascii_uppercase().starts_with("CL-"))
                .map(str::to_string)
                .or_else(|| {
                    texto
                        .split_whitespace()
                        .find(|trozo| {
                            let limpio: String =
                                trozo.chars().filter(|c| c.is_ascii_digit()).collect();
                            limpio.len() >= 15 && limpio.len() <= 20
                        })
                        .map(str::to_string)
                });
            let Some(candidato) = candidato else {
                self.avisar(t!("The clipboard does not contain a room code"));
                return;
            };
            self.entrada = candidato;
            self.conectar();
        }
    }

    // --- Icono --------------------------------------------------------------

    /// Icono de la ventana: un bloque de tierra con hierba, dibujado aquí mismo
    /// para no depender de archivos externos ni del empaquetado de recursos.
    fn icono() -> egui::IconData {
        const LADO: usize = 64;
        const RADIO: f32 = 13.0;

        const HIERBA: [u8; 3] = [0x74, 0xAE, 0x47];
        const HIERBA_OSCURA: [u8; 3] = [0x5C, 0x8F, 0x36];
        const TIERRA: [u8; 3] = [0x8B, 0x5E, 0x3C];
        const TIERRA_OSCURA: [u8; 3] = [0x6E, 0x49, 0x2D];

        let mut rgba = vec![0u8; LADO * LADO * 4];
        for y in 0..LADO {
            for x in 0..LADO {
                // Esquinas redondeadas: fuera del radio el píxel es transparente.
                let fx = (x as f32 + 0.5).min((LADO - x) as f32);
                let fy = (y as f32 + 0.5).min((LADO - y) as f32);
                let dentro = if fx < RADIO && fy < RADIO {
                    let dx = RADIO - fx;
                    let dy = RADIO - fy;
                    dx * dx + dy * dy <= RADIO * RADIO
                } else {
                    true
                };
                if !dentro {
                    continue;
                }

                // Franja de hierba arriba (con una línea más oscura al borde),
                // tierra debajo con algunas motas para que no sea un plano.
                let color = match y {
                    0..=5 => HIERBA,
                    6 => HIERBA_OSCURA,
                    7..=19 => HIERBA,
                    20..=22 => HIERBA_OSCURA,
                    _ => {
                        let mota = (x * 7 + y * 13) % 23 == 0 || (x * 5 + y * 3) % 41 == 0;
                        if mota {
                            TIERRA_OSCURA
                        } else {
                            TIERRA
                        }
                    }
                };

                let i = (y * LADO + x) * 4;
                rgba[i] = color[0];
                rgba[i + 1] = color[1];
                rgba[i + 2] = color[2];
                rgba[i + 3] = 0xFF;
            }
        }

        egui::IconData {
            rgba,
            width: LADO as u32,
            height: LADO as u32,
        }
    }

    // --- Tipografía ---------------------------------------------------------

    /// Identificador de fuente seminegrita del tamaño indicado.
    fn fuerte(tam: f32) -> FontId {
        FontId::new(tam, FontFamily::Name(FAMILIA_FUERTE.into()))
    }

    /// Carpetas del sistema donde viven las fuentes instaladas.
    fn carpetas_de_fuentes() -> Vec<std::path::PathBuf> {
        #[cfg(windows)]
        {
            let base = std::env::var_os("WINDIR")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"));
            vec![base.join("Fonts")]
        }
        #[cfg(not(windows))]
        {
            let mut salida = vec![
                std::path::PathBuf::from("/usr/share/fonts"),
                std::path::PathBuf::from("/usr/local/share/fonts"),
                std::path::PathBuf::from("/run/host/fonts"),
            ];
            if let Some(home) = std::env::var_os("HOME") {
                let home = std::path::PathBuf::from(home);
                salida.push(home.join(".local/share/fonts"));
                salida.push(home.join(".fonts"));
            }
            salida
        }
    }

    /// Busca el primer archivo cuyo nombre coincida, recorriendo las carpetas
    /// de fuentes (hasta tres niveles: `/usr/share/fonts/truetype/dejavu/…`).
    fn buscar_fuente(nombres: &[&str]) -> Option<Vec<u8>> {
        fn recorrer(
            dir: &std::path::Path,
            nombres: &[&str],
            hondura: u8,
            encontrada: &mut Option<Vec<u8>>,
        ) {
            if encontrada.is_some() || hondura == 0 {
                return;
            }
            let Ok(entradas) = std::fs::read_dir(dir) else {
                return;
            };
            for entrada in entradas.flatten() {
                if encontrada.is_some() {
                    return;
                }
                let ruta = entrada.path();
                if ruta.is_dir() {
                    recorrer(&ruta, nombres, hondura - 1, encontrada);
                    continue;
                }
                let Some(nombre) = ruta.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if nombres.iter().any(|b| b.eq_ignore_ascii_case(nombre)) {
                    *encontrada = std::fs::read(&ruta).ok();
                }
            }
        }

        let mut encontrada = None;
        for carpeta in carpetas_de_fuentes() {
            recorrer(&carpeta, nombres, 3, &mut encontrada);
            if encontrada.is_some() {
                break;
            }
        }
        encontrada
    }

    /// Carga las fuentes del sistema: Segoe UI y Consolas en Windows, DejaVu o
    /// Liberation en Linux.
    ///
    /// Las fuentes son archivos del sistema, no se empaquetan en el ejecutable:
    /// si no existen (por ejemplo en un Windows recortado) se mantienen las que
    /// trae egui y la ventana sigue funcionando igual, sólo cambia el tipo de
    /// letra.
    fn cargar_fuentes(ctx: &egui::Context) {
        let normal = buscar_fuente(&[
            "segoeui.ttf",
            "DejaVuSans.ttf",
            "LiberationSans-Regular.ttf",
            "Cantarell-Regular.ttf",
            "Ubuntu-R.ttf",
        ]);
        let seminegrita = buscar_fuente(&[
            "seguisb.ttf",
            "NotoSans-SemiBold.ttf",
            "DejaVuSans-Bold.ttf",
            "LiberationSans-Bold.ttf",
            "Ubuntu-B.ttf",
        ]);
        let monoespaciada = buscar_fuente(&[
            "consola.ttf",
            "DejaVuSansMono.ttf",
            "LiberationMono-Regular.ttf",
            "UbuntuMono-R.ttf",
        ]);

        let mut fuentes = egui::FontDefinitions::default();

        let mut hay_normal = false;
        if let Some(datos) = normal {
            fuentes.font_data.insert(
                "craftlink-texto".to_owned(),
                Arc::new(egui::FontData::from_owned(datos)),
            );
            fuentes
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .insert(0, "craftlink-texto".to_owned());
            hay_normal = true;
        }

        let mut hay_fuerte = false;
        if let Some(datos) = seminegrita {
            fuentes.font_data.insert(
                "craftlink-titulo".to_owned(),
                Arc::new(egui::FontData::from_owned(datos)),
            );
            hay_fuerte = true;
        }

        if let Some(datos) = monoespaciada {
            fuentes.font_data.insert(
                "craftlink-mono".to_owned(),
                Arc::new(egui::FontData::from_owned(datos)),
            );
            fuentes
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .insert(0, "craftlink-mono".to_owned());
        }

        // Familia seminegrita: Segoe UI Semibold si está, y detrás la cadena
        // normal para los caracteres que falten (flechas, símbolos…).
        let mut cadena: Vec<String> = Vec::new();
        if hay_fuerte {
            cadena.push("craftlink-titulo".to_owned());
        }
        if hay_normal {
            cadena.push("craftlink-texto".to_owned());
        }
        if let Some(resto) = fuentes.families.get(&FontFamily::Proportional) {
            cadena.extend(resto.iter().cloned());
        }
        fuentes
            .families
            .insert(FontFamily::Name(FAMILIA_FUERTE.into()), cadena);

        ctx.set_fonts(fuentes);
    }

    // --- Estilo -------------------------------------------------------------

    /// Tipografías y espaciados comunes a los dos temas.
    fn ajustar_estilo(estilo: &mut egui::Style) {
        estilo.text_styles.insert(
            egui::TextStyle::Heading,
            FontId::new(26.0, FontFamily::Proportional),
        );
        estilo.text_styles.insert(
            egui::TextStyle::Body,
            FontId::new(13.5, FontFamily::Proportional),
        );
        estilo.text_styles.insert(
            egui::TextStyle::Button,
            FontId::new(13.5, FontFamily::Proportional),
        );
        estilo.text_styles.insert(
            egui::TextStyle::Monospace,
            FontId::new(12.5, FontFamily::Monospace),
        );
        estilo.text_styles.insert(
            egui::TextStyle::Small,
            FontId::new(11.5, FontFamily::Proportional),
        );

        estilo.spacing.item_spacing = egui::vec2(10.0, 10.0);
        estilo.spacing.button_padding = egui::vec2(14.0, 7.0);
    }

    /// Deja preparados los dos temas; el activo se elige con `Context::set_theme`.
    fn aplicar_estilos(ctx: &egui::Context) {
        for (tema, paleta) in [
            (egui::Theme::Light, Paleta::clara()),
            (egui::Theme::Dark, Paleta::oscura()),
        ] {
            let mut estilo = (*ctx.style_of(tema)).clone();
            ajustar_estilo(&mut estilo);
            estilo.visuals = paleta.visuals();
            ctx.set_style_of(tema, estilo);
        }
    }

    /// Pide a Windows que pinte la barra de título en oscuro (o en claro).
    ///
    /// Sin esto, una ventana oscura sale con un marco blanco que rompe el
    /// diseño. En Windows 11 y Windows 10 2004+ el atributo es el 20; en
    /// versiones anteriores de Windows 10 era el 19. Se prueban los dos.
    ///
    /// En Linux el marco lo pinta el gestor de ventanas y no se toca.
    #[cfg(windows)]
    fn titulo_oscuro(hwnd: isize, oscuro: bool) {
        extern "system" {
            fn DwmSetWindowAttribute(
                hwnd: isize,
                atributo: u32,
                valor: *const core::ffi::c_void,
                tam: u32,
            ) -> i32;
        }

        /// `DWMWA_USE_IMMERSIVE_DARK_MODE`
        const MODO_OSCURO: u32 = 20;
        /// El mismo atributo en Windows 10 anterior a 2004.
        const MODO_OSCURO_ANTIGUO: u32 = 19;

        let valor: i32 = i32::from(oscuro);
        let puntero = std::ptr::addr_of!(valor).cast();

        // SAFETY: `hwnd` es la ventana de eframe mientras está viva y `puntero`
        // apunta a un `i32` local que dura toda la llamada, con su tamaño real.
        unsafe {
            if DwmSetWindowAttribute(hwnd, MODO_OSCURO, puntero, 4) != 0 {
                let _ = DwmSetWindowAttribute(hwnd, MODO_OSCURO_ANTIGUO, puntero, 4);
            }
        }
    }

    // --- Piezas de interfaz -------------------------------------------------

    /// Tarjeta con borde fino y sombra suave: la unidad visual de la ventana.
    fn tarjeta(ui: &mut egui::Ui, p: &Paleta, contenido: impl FnOnce(&mut egui::Ui)) {
        egui::Frame::default()
            .fill(p.tarjeta)
            .stroke(Stroke::new(1.0, p.borde))
            .corner_radius(egui::CornerRadius::same(10))
            .inner_margin(egui::Margin::same(16))
            .shadow(p.sombra)
            .show(ui, |ui| {
                // Sin esto la tarjeta se encoge al ancho de su contenido.
                ui.set_width(ui.available_width());
                contenido(ui);
            });
    }

    /// Título y ayuda de una sección.
    fn seccion(ui: &mut egui::Ui, p: &Paleta, titulo: &str, ayuda: &str) {
        ui.label(RichText::new(titulo).font(fuerte(15.5)).color(p.texto));
        ui.add_space(3.0);
        ui.label(RichText::new(ayuda).size(12.5).color(p.tenue));
        ui.add_space(12.0);
    }

    /// Botón secundario: usa los colores del tema, así que ya cambia solo al
    /// pasar el ratón (fondo teñido y texto en verde).
    fn boton_secundario(ui: &mut egui::Ui, texto: &str) -> bool {
        ui.scope(|ui| {
            let widgets = &mut ui.style_mut().visuals.widgets;
            widgets.inactive.corner_radius = egui::CornerRadius::same(6);
            widgets.hovered.corner_radius = egui::CornerRadius::same(6);
            widgets.active.corner_radius = egui::CornerRadius::same(6);
            ui.add(egui::Button::new(RichText::new(texto).size(12.0)))
        })
        .inner
        .clicked()
    }

    /// Chip seleccionable: la opción activa se tiñe de verde y el resto queda
    /// plano con borde. Es el selector de pestañas y del modo de ruta.
    fn chip(ui: &mut egui::Ui, p: &Paleta, activo: bool, texto: &str, ancho: f32) -> bool {
        let fondo = if activo { p.acento_suave } else { p.apagado };
        let color = if activo { p.acento } else { p.tenue };
        let borde = if activo { p.acento } else { p.borde };
        let hover = if activo {
            p.acento_suave
        } else if p.oscura {
            p.control
        } else {
            p.apagado
        };

        ui.scope(|ui| {
            let widgets = &mut ui.style_mut().visuals.widgets;
            for (estado, relleno) in [
                (&mut widgets.inactive, fondo),
                (&mut widgets.hovered, hover),
                (&mut widgets.active, fondo),
            ] {
                estado.bg_fill = relleno;
                estado.weak_bg_fill = relleno;
                estado.bg_stroke = Stroke::new(1.0, borde);
                estado.fg_stroke = Stroke::new(1.0, color);
                estado.corner_radius = egui::CornerRadius::same(7);
            }
            ui.add(
                egui::Button::new(RichText::new(texto).size(12.0).color(color))
                    .min_size(egui::vec2(ancho, 30.0)),
            )
        })
        .inner
        .clicked()
    }

    /// Separador de 1 px dentro de una tarjeta.
    fn divisor(ui: &mut egui::Ui, p: &Paleta) {
        let (linea, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
        ui.painter().rect_filled(linea, 0.0, p.borde);
    }

    /// Tarjeta de ayuda de la columna derecha: el flujo en tres pasos.
    fn tarjeta_consejo(ui: &mut egui::Ui, p: &Paleta) {
        tarjeta(ui, p, |ui| {
            ui.label(
                RichText::new(t!("How it works"))
                    .font(fuerte(14.0))
                    .color(p.texto),
            );
            ui.add_space(8.0);
            for (numero, texto) in [
                (
                    "1",
                    t!("Open your world with \"Open to LAN\", or ask the Host for the code."),
                ),
                ("2", t!("Send the CL-XXXX-XXXX-XXXX code however you like.")),
                (
                    "3",
                    t!("Join from Minecraft → Multiplayer → \"LAN Worlds\"."),
                ),
            ] {
                ui.horizontal(|ui| {
                    let (badge, _) =
                        ui.allocate_exact_size(egui::vec2(17.0, 17.0), egui::Sense::hover());
                    ui.painter()
                        .rect_filled(badge, egui::CornerRadius::same(5), p.acento_suave);
                    ui.painter().text(
                        badge.center(),
                        egui::Align2::CENTER_CENTER,
                        numero,
                        fuerte(10.5),
                        p.acento,
                    );
                    ui.add_space(7.0);
                    ui.label(RichText::new(texto).size(11.5).color(p.tenue));
                });
                ui.add_space(7.0);
            }
        });
    }

    impl eframe::App for Ventana {
        /// Fondo de la ventana: así no hay destello blanco al abrir ni al
        /// redimensionar.
        fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
            let [r, g, b, _] = Paleta::de(self.oscuro).fondo.to_normalized_gamma_f32();
            [r, g, b, 1.0]
        }

        /// egui llama aquí en cada repintado.
        fn ui(&mut self, ui: &mut egui::Ui, marco: &mut eframe::Frame) {
            self.drenar();

            // El HWND no se conoce hasta el primer repintado: en cuanto llega,
            // se le pide a Windows el marco oscuro.
            #[cfg(windows)]
            if self.hwnd == 0 {
                if let Ok(handle) = marco.window_handle() {
                    if let RawWindowHandle::Win32(nativa) = handle.as_raw() {
                        self.hwnd = nativa.hwnd.get();
                        titulo_oscuro(self.hwnd, self.oscuro);
                    }
                }
            }
            #[cfg(not(windows))]
            let _ = &marco;

            // Cambio de tema pedido desde la cabecera.
            if self.tema_aplicado != self.oscuro {
                ui.ctx().set_theme(if self.oscuro {
                    egui::ThemePreference::Dark
                } else {
                    egui::ThemePreference::Light
                });
                #[cfg(windows)]
                if self.hwnd != 0 {
                    titulo_oscuro(self.hwnd, self.oscuro);
                }
                self.tema_aplicado = self.oscuro;
            }

            let p = Paleta::de(self.oscuro);

            // Fase, texto de estado, código y telemetría los publica el núcleo.
            let (fase, estado, codigo, codigo_corto, peers, enlace, bloqueados, puerto_local) =
                match ESTADO_UI.get().and_then(|m| m.lock().ok()) {
                    Some(guard) => (
                        guard.fase,
                        guard.estado.clone(),
                        guard.codigo.clone(),
                        guard.codigo_corto.clone(),
                        guard.peers.clone(),
                        guard.enlace.clone(),
                        guard.bloqueados,
                        guard.puerto_local,
                    ),
                    None => (
                        Fase::Iniciando,
                        t!("Starting…").to_string(),
                        None,
                        None,
                        Vec::new(),
                        None,
                        0,
                        None,
                    ),
                };
            let vista = Vista {
                fase,
                codigo,
                codigo_corto,
                peers,
                enlace,
                bloqueados,
                puerto_local,
            };

            // El cambio de ruta se da por aplicado cuando la ruta publicada ya
            // coincide con lo pedido (o cuando Steam tarda demasiado en
            // contestar y es mejor enseñar lo que haya).
            if let Some(desde) = self.cambio_ruta {
                let coincide = match (&vista.enlace, self.modo_aplicado) {
                    (Some(fila), ModoRuta::ForzarRelay) => fila.relay,
                    (Some(fila), ModoRuta::SoloDirecto) => !fila.relay,
                    _ => desde.elapsed() >= Duration::from_millis(1500),
                };
                if coincide || desde.elapsed() >= Duration::from_secs(8) {
                    self.cambio_ruta = None;
                }
            }
            let (color_fase, fondo_fase) = match fase {
                Fase::Error => (p.error, p.error_suave),
                Fase::Listo | Fase::Host | Fase::Invitado => (p.acento, p.acento_suave),
                _ => (p.tenue, p.apagado),
            };

            // El registro vive en su propio panel abajo: se queda siempre a la
            // vista y deja de robar alto a las tarjetas (y de scroll anidado).
            self.panel_registro(ui, &p);

            // Columna centrada de ancho máximo, ocupando lo que queda arriba.
            let area = ui.available_rect_before_wrap();
            let ancho = (area.width() - 2.0 * MARGEN).clamp(280.0, ANCHO_MAX);
            let x = area.left() + ((area.width() - ancho) / 2.0).max(0.0);
            let rect = egui::Rect::from_min_size(
                egui::pos2(x, area.top() + MARGEN),
                egui::vec2(ancho, (area.height() - 2.0 * MARGEN).max(200.0)),
            );

            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());

                        // --- Cabecera ----------------------------------
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new("CraftLink").font(fuerte(26.0)).color(p.texto),
                                );
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new(t!("Minecraft LAN through Steam · no TUN/TAP"))
                                        .size(12.5)
                                        .color(p.tenue),
                                );
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                                        .size(11.5)
                                        .color(p.tenue),
                                );
                                ui.add_space(4.0);
                                if boton_secundario(
                                    ui,
                                    if self.oscuro {
                                        t!("Light mode")
                                    } else {
                                        t!("Dark mode")
                                    },
                                ) {
                                    self.oscuro = !self.oscuro;
                                    ui.ctx().request_repaint();
                                }
                                ui.add_space(4.0);
                                // Selector de idioma: se dibuja a partir de la
                                // lista de idiomas, así que uno nuevo aparece
                                // aquí sin tocar esta parte.
                                let idioma = crate::i18n::actual();
                                ui.menu_button(format!("🌐 {}", idioma.nombre), |ui| {
                                    for (i, opcion) in crate::i18n::IDIOMAS.iter().enumerate() {
                                        let elegido = i == crate::i18n::indice();
                                        if ui.selectable_label(elegido, opcion.nombre).clicked()
                                            && !elegido
                                        {
                                            crate::i18n::fijar_indice(i);
                                            crate::i18n::guardar_preferencia(opcion.codigo);
                                            ui.close();
                                        }
                                    }
                                })
                                .response
                                .on_hover_text(t!("Language"));
                            });
                        });

                        ui.add_space(14.0);

                        // --- Estado ------------------------------------
                        egui::Frame::default()
                            .fill(fondo_fase)
                            .corner_radius(egui::CornerRadius::same(8))
                            .inner_margin(egui::Margin::symmetric(12, 9))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    let (punto, _) = ui.allocate_exact_size(
                                        egui::vec2(8.0, 8.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().circle_filled(punto.center(), 4.0, color_fase);
                                    ui.add_space(2.0);
                                    // El estado puede ser una frase larga (el
                                    // error de Steam, por ejemplo): se recorta
                                    // con puntos suspensivos en vez de estirar
                                    // la tarjeta. El texto completo está
                                    // siempre en el registro.
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&estado)
                                                .size(13.5)
                                                .color(color_fase)
                                                .font(fuerte(13.5)),
                                        )
                                        .truncate(),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if let Some(texto) = self.aviso_vigente() {
                                                ui.label(
                                                    RichText::new(texto).size(12.0).color(p.tenue),
                                                );
                                            }
                                        },
                                    );
                                });
                            });

                        ui.add_space(12.0);

                        // --- Dos columnas (o apiladas si no caben) -----
                        if ui.available_width() >= ANCHO_DOS_COLUMNAS {
                            ui.horizontal_top(|ui| {
                                let total = ui.available_width();
                                let izq = ((total - HUECO_COLUMNAS) * 0.56).floor();
                                let der = (total - HUECO_COLUMNAS - izq).max(260.0);
                                ui.vertical(|ui| {
                                    ui.set_width(izq);
                                    self.columna_izquierda(ui, &p, &vista);
                                });
                                ui.vertical(|ui| {
                                    ui.set_width(der);
                                    self.columna_derecha(ui, &p, &vista);
                                });
                            });
                        } else {
                            self.columna_izquierda(ui, &p, &vista);
                            ui.add_space(HUECO_COLUMNAS);
                            self.columna_derecha(ui, &p, &vista);
                        }

                        ui.add_space(10.0);
                    });
            });

            // Sin esto egui sólo repintaría al mover el ratón: el registro se
            // quedaría congelado y los avisos no caducarían.
            ui.ctx().request_repaint_after(Duration::from_millis(150));
        }
    }

    impl Ventana {
        /// Registro fijo en la parte inferior. Es un panel redimensionable:
        /// arrastrando su borde superior se le da más o menos alto sin tocar
        /// el resto de la ventana.
        fn panel_registro(&mut self, ui: &mut egui::Ui, p: &Paleta) {
            let marco = egui::Frame::default()
                .fill(p.tarjeta)
                .inner_margin(egui::Margin::symmetric(24, 10));

            let panel = egui::Panel::bottom("craftlink-registro")
                .resizable(true)
                .default_size(180.0)
                .size_range(egui::Rangef::new(110.0, 430.0))
                .frame(marco)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(t!("Log")).font(fuerte(14.0)).color(p.texto));
                        ui.label(
                            RichText::new(t!("· drag the top edge to enlarge it"))
                                .size(10.5)
                                .color(p.tenue),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if boton_secundario(ui, t!("Clear")) {
                                self.registro.clear();
                            }
                            if boton_secundario(ui, t!("Copy log")) {
                                ui.ctx().copy_text(self.registro.join("\r\n"));
                                self.avisar(t!("Log copied"));
                            }
                        });
                    });

                    ui.add_space(7.0);
                    divisor(ui, p);
                    ui.add_space(7.0);

                    egui::ScrollArea::vertical()
                        .stick_to_bottom(true)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 3.0;

                            if self.registro.is_empty() {
                                ui.label(
                                    RichText::new(t!("No activity yet."))
                                        .size(12.0)
                                        .italics()
                                        .color(p.tenue),
                                );
                            }
                            for linea in &self.registro {
                                let color = if linea.to_lowercase().contains("error") {
                                    p.error
                                } else {
                                    p.log
                                };
                                ui.add(egui::Label::new(
                                    RichText::new(linea).monospace().size(12.0).color(color),
                                ));
                            }
                        });
                });

            // Línea de separación con el contenido de arriba.
            ui.painter().hline(
                panel.response.rect.x_range(),
                panel.response.rect.top(),
                Stroke::new(1.0, p.borde),
            );
        }

        // --- Columnas ---------------------------------------------------

        fn columna_izquierda(&mut self, ui: &mut egui::Ui, p: &Paleta, v: &Vista) {
            match v.fase {
                Fase::Host => self.tarjeta_sala(ui, p, v),
                Fase::Invitado => self.tarjeta_enlace(ui, p, v),
                _ => self.tarjeta_juega(ui, p, v),
            }
        }

        fn columna_derecha(&mut self, ui: &mut egui::Ui, p: &Paleta, v: &Vista) {
            match v.fase {
                Fase::Host => self.tarjeta_jugadores(ui, p, v),
                Fase::Invitado => self.tarjeta_ruta(ui, p, v),
                _ => {
                    self.tarjeta_ruta(ui, p, v);
                    ui.add_space(HUECO_COLUMNAS);
                    tarjeta_consejo(ui, p);
                }
            }
        }

        // --- Tarjeta «Juega» (antes de abrir sesión) --------------------

        fn tarjeta_juega(&mut self, ui: &mut egui::Ui, p: &Paleta, v: &Vista) {
            tarjeta(ui, p, |ui| {
                let hueco = 8.0;
                let ancho = ((ui.available_width() - hueco) / 2.0).floor();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = hueco;
                    let mut nueva = self.pestana;
                    if chip(
                        ui,
                        p,
                        self.pestana == Pestana::Host,
                        t!("🏠 Open my world"),
                        ancho,
                    ) {
                        nueva = Pestana::Host;
                    }
                    if chip(
                        ui,
                        p,
                        self.pestana == Pestana::Invitado,
                        t!("🎮 Join a world"),
                        ancho,
                    ) {
                        nueva = Pestana::Invitado;
                    }
                    self.pestana = nueva;
                });

                ui.add_space(14.0);

                match self.pestana {
                    Pestana::Host => self.form_host(ui, p, v),
                    Pestana::Invitado => self.form_invitado(ui, p, v),
                }
            });
        }

        /// Formulario del Host: origen del mundo, PIN y código de sala.
        fn form_host(&mut self, ui: &mut egui::Ui, p: &Paleta, v: &Vista) {
            let listo = v.fase == Fase::Listo;

            ui.label(RichText::new(t!("World source")).size(11.5).color(p.tenue));
            ui.add_space(6.0);

            let hueco = 8.0;
            let ancho = ((ui.available_width() - hueco) / 2.0).floor();
            let antes = self.origen_manual;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = hueco;
                if chip(ui, p, !self.origen_manual, t!("📡 Open to LAN"), ancho) {
                    self.origen_manual = false;
                }
                if chip(ui, p, self.origen_manual, t!("🖥️ Fixed port"), ancho) {
                    self.origen_manual = true;
                }
            });
            if antes != self.origen_manual {
                self.avisar(if self.origen_manual {
                    t!("Manual server: enter the world port")
                } else {
                    t!("The world from \"Open to LAN\" will be detected")
                });
            }

            ui.add_space(6.0);
            ui.label(
                RichText::new(if self.origen_manual {
                    t!("CraftLink connects to 127.0.0.1:<port> without waiting for Minecraft's announcement.")
                } else {
                    t!("In Minecraft: Esc → \"Open to LAN\". CraftLink detects the world and port.")
                })
                .size(11.0)
                .color(p.tenue),
            );

            if self.origen_manual {
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(t!("Port")).size(11.5).color(p.tenue));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.puerto_manual)
                            .hint_text("25565")
                            .desired_width(72.0)
                            .char_limit(5)
                            .font(egui::TextStyle::Monospace)
                            .margin(egui::Margin::symmetric(8, 6)),
                    );
                    ui.add_space(6.0);
                    ui.label(RichText::new("MOTD").size(11.5).color(p.tenue));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.motd_manual)
                            .hint_text(t!("CraftLink Server"))
                            .desired_width((ui.available_width() - 4.0).max(110.0))
                            .char_limit(60)
                            .margin(egui::Margin::symmetric(8, 6)),
                    );
                });
                if let Err(e) = validar_puerto(&self.puerto_manual) {
                    ui.add_space(3.0);
                    ui.label(RichText::new(e).size(10.5).color(p.error));
                }
            }

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                self.boton_principal(ui, p, t!("Be Host"), listo, |v| v.ser_host());
                ui.add(
                    egui::TextEdit::singleline(&mut self.pin_host)
                        .hint_text(t!("Room PIN (optional)"))
                        .desired_width((ui.available_width() - 4.0).max(120.0))
                        .char_limit(16)
                        .margin(egui::Margin::symmetric(10, 9)),
                );
            });

            self.caja_codigo(ui, p, v);
        }

        /// Formulario del invitado: código del Host, PIN y botones.
        fn form_invitado(&mut self, ui: &mut egui::Ui, p: &Paleta, v: &Vista) {
            let listo = v.fase == Fase::Listo;

            ui.label(RichText::new(t!("Host code")).size(11.5).color(p.tenue));
            ui.add_space(6.0);

            let ancho_pin = 116.0;
            let ancho_codigo = (ui.available_width() - ancho_pin - 8.0).max(140.0);
            let mut enter = false;
            ui.horizontal(|ui| {
                let campo = ui.add(
                    egui::TextEdit::singleline(&mut self.entrada)
                        .hint_text("CL-XXXX-XXXX-XXXX")
                        .desired_width(ancho_codigo)
                        .font(egui::TextStyle::Monospace)
                        .margin(egui::Margin::symmetric(10, 9)),
                );
                enter = campo.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.add(
                    egui::TextEdit::singleline(&mut self.pin_guest)
                        .hint_text(t!("PIN (optional)"))
                        .desired_width(ancho_pin)
                        .char_limit(16)
                        .margin(egui::Margin::symmetric(10, 9)),
                );
            });

            ui.add_space(12.0);
            let puede = listo && !self.entrada.trim().is_empty();
            ui.horizontal(|ui| {
                self.boton_principal(ui, p, t!("Connect"), puede, |v| {
                    v.conectar();
                });
                if listo && boton_secundario(ui, t!("Paste and connect")) {
                    self.pegar_y_conectar();
                }
            });
            if enter && puede {
                self.conectar();
            }

            ui.add_space(10.0);
            ui.label(
                RichText::new(t!(
                    "The world will appear in Minecraft → Multiplayer → \"LAN Worlds\"."
                ))
                .size(11.0)
                .color(p.tenue),
            );
        }

        /// Caja con el código corto y el ID largo del Host.
        fn caja_codigo(&mut self, ui: &mut egui::Ui, p: &Paleta, v: &Vista) {
            ui.add_space(14.0);
            ui.label(RichText::new(t!("Room code")).size(11.5).color(p.tenue));
            ui.add_space(5.0);

            egui::Frame::default()
                .fill(if v.codigo.is_some() {
                    p.acento_suave
                } else {
                    p.apagado
                })
                .corner_radius(egui::CornerRadius::same(9))
                .inner_margin(egui::Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match (&v.codigo_corto, &v.codigo) {
                        (Some(corto), Some(largo)) => {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(corto).monospace().size(23.0).color(p.texto),
                                    );
                                    ui.label(
                                        RichText::new(tf!("Steam ID: {largo}"))
                                            .size(11.0)
                                            .color(p.tenue),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if boton_secundario(ui, t!("Copy")) {
                                            ui.ctx().copy_text(corto.clone());
                                            self.avisar(t!("Code copied"));
                                        }
                                    },
                                );
                            });
                        }
                        _ => {
                            ui.label(
                                RichText::new(t!(
                                    "It appears here as soon as you press \"Be Host\""
                                ))
                                .size(12.5)
                                .color(p.tenue),
                            );
                        }
                    }
                });
        }

        // --- Tarjetas de sesión -----------------------------------------

        /// Host: código de la sala, origen del mundo y PIN editable en vivo.
        fn tarjeta_sala(&mut self, ui: &mut egui::Ui, p: &Paleta, v: &Vista) {
            tarjeta(ui, p, |ui| {
                seccion(
                    ui,
                    p,
                    t!("Your room is open"),
                    t!("Give the code to your friend and leave CraftLink open while you play."),
                );

                let origen = if self.origen_manual {
                    tf!(
                        "🖥️ Server at 127.0.0.1:{} · \"{}\"",
                        self.puerto_manual.trim(),
                        self.motd_manual.trim()
                    )
                } else {
                    t!("📡 World detected through \"Open to LAN\"").to_string()
                };
                ui.label(RichText::new(origen).size(11.5).color(p.tenue));

                self.caja_codigo(ui, p, v);

                ui.add_space(14.0);
                ui.label(RichText::new(t!("Room PIN")).size(11.5).color(p.tenue));
                ui.add_space(4.0);
                let campo = ui.add(
                    egui::TextEdit::singleline(&mut self.pin_host)
                        .hint_text(t!("Empty: anyone can join"))
                        .desired_width(ui.available_width())
                        .char_limit(16)
                        .margin(egui::Margin::symmetric(10, 9)),
                );
                if campo.changed()
                    && self.pin_host != self.pin_aplicado
                    && self
                        .ordenes
                        .send(CmdGui::FijarPin(self.pin_host.clone()))
                        .is_ok()
                {
                    self.pin_aplicado = self.pin_host.clone();
                }
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        t!("Applied immediately: those already inside stay, new players need the new PIN."),
                    )
                    .size(10.5)
                    .color(p.tenue),
                );
            });
        }

        /// Invitado: dirección local del proxy, ruta real y métricas.
        fn tarjeta_enlace(&mut self, ui: &mut egui::Ui, p: &Paleta, v: &Vista) {
            tarjeta(ui, p, |ui| {
                seccion(
                    ui,
                    p,
                    t!("Your link to the Host"),
                    t!("The world is already in Minecraft: Multiplayer → \"LAN Worlds\"."),
                );

                if let Some(puerto) = v.puerto_local {
                    egui::Frame::default()
                        .fill(p.campo)
                        .stroke(Stroke::new(1.0, p.borde))
                        .corner_radius(egui::CornerRadius::same(9))
                        .inner_margin(egui::Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("127.0.0.1:{puerto}"))
                                        .monospace()
                                        .size(19.0)
                                        .color(p.texto),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if boton_secundario(ui, t!("Copy")) {
                                            ui.ctx().copy_text(format!("127.0.0.1:{puerto}"));
                                            self.avisar(t!("Address copied"));
                                        }
                                    },
                                );
                            });
                            ui.label(
                                RichText::new(t!("\"Direct Connection\" in Minecraft"))
                                    .size(10.5)
                                    .color(p.tenue),
                            );
                        });
                    ui.add_space(12.0);
                }

                match &v.enlace {
                    Some(fila) if self.cambio_ruta.is_some() => {
                        // La ruta publicada es todavía la anterior: mejor decirlo
                        // que enseñar «Directa» mientras el registro dice relay.
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new().size(13.0).color(p.acento));
                            ui.add_space(5.0);
                            ui.label(
                                RichText::new(tf!("Switching to \"{}\"…", self.modo.nombre()))
                                    .size(12.5)
                                    .color(p.acento),
                            );
                        });
                    }
                    Some(fila) => {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(fila.ruta()).size(13.0).color(if fila.relay {
                                p.relay
                            } else {
                                p.acento
                            }));
                            if let Some(extremo) = &fila.extremo {
                                ui.label(RichText::new(extremo).size(11.0).color(p.tenue));
                            }
                        });
                        ui.add_space(5.0);
                        ui.label(RichText::new(fila.metricas()).size(11.5).color(p.log));
                        ui.label(
                            RichText::new(tf!("Total traffic: {:.2} MB", fila.total_mb()))
                                .size(11.0)
                                .color(p.tenue),
                        );
                    }
                    None => {
                        ui.label(
                            RichText::new(t!("Measuring the link…"))
                                .size(12.0)
                                .color(p.tenue),
                        );
                    }
                }
            });
        }

        /// Selector de ruta: cuatro chips en dos filas y la explicación del
        /// modo elegido. Con la sesión abierta se aplica al momento.
        fn tarjeta_ruta(&mut self, ui: &mut egui::Ui, p: &Paleta, v: &Vista) {
            tarjeta(ui, p, |ui| {
                seccion(
                    ui,
                    p,
                    t!("Connection route"),
                    t!("How Steam carries the guest's data."),
                );

                let conectado = v.fase == Fase::Invitado;
                let hueco = 8.0;
                let ancho = ((ui.available_width() - hueco) / 2.0).floor();
                let mut elegido = self.modo;

                for fila in [&ModoRuta::TODOS[..2], &ModoRuta::TODOS[2..]] {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = hueco;
                        for &modo in fila {
                            if chip(ui, p, self.modo == modo, modo.etiqueta_corta(), ancho) {
                                elegido = modo;
                            }
                        }
                    });
                    ui.add_space(6.0);
                }
                self.modo = elegido;

                // Sólo se manda al núcleo si ya hay sesión de invitado: antes
                // de conectar, el modo viaja con la propia orden «Unirse».
                if conectado
                    && self.modo != self.modo_aplicado
                    && self.ordenes.send(CmdGui::FijarModo(self.modo)).is_ok()
                {
                    self.modo_aplicado = self.modo;
                    self.cambio_ruta = Some(Instant::now());
                    self.avisar(t!("Switching the route with Steam…"));
                }

                ui.add_space(3.0);
                ui.label(RichText::new(self.modo.nombre()).size(11.5).color(p.texto));
                ui.add_space(2.0);
                ui.label(RichText::new(self.modo.ayuda()).size(11.0).color(p.tenue));

                if conectado {
                    ui.add_space(10.0);
                    if boton_secundario(ui, t!("Recalibrate route"))
                        && self.ordenes.send(CmdGui::Recalibrar).is_ok()
                    {
                        self.avisar(t!("Measuring direct and relay again…"));
                    }
                }
            });
        }

        /// Host: jugadores conectados con su ruta, ping y botones de moderación.
        fn tarjeta_jugadores(&mut self, ui: &mut egui::Ui, p: &Paleta, v: &Vista) {
            tarjeta(ui, p, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(tf!("Players ({})", v.peers.len()))
                            .font(fuerte(15.5))
                            .color(p.texto),
                    );
                    if v.bloqueados > 0 {
                        ui.label(
                            RichText::new(tf!("· {} blocked", v.bloqueados))
                                .size(11.5)
                                .color(p.tenue),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if v.bloqueados > 0
                            && boton_secundario(ui, &tf!("Unblock ({})", v.bloqueados))
                            && self.ordenes.send(CmdGui::DesbloquearTodos).is_ok()
                        {
                            self.avisar(t!("Blocks cleared"));
                        }
                    });
                });
                ui.add_space(10.0);

                if v.peers.is_empty() {
                    egui::Frame::default()
                        .fill(p.apagado)
                        .corner_radius(egui::CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new(t!(
                                    "Nobody connected yet. Give the room code to your friend."
                                ))
                                .size(11.5)
                                .color(p.tenue),
                            );
                        });
                }

                for fila in &v.peers {
                    egui::Frame::default()
                        .fill(p.campo)
                        .stroke(Stroke::new(1.0, p.borde))
                        .corner_radius(egui::CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(12, 9))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&fila.codigo)
                                        .monospace()
                                        .size(13.5)
                                        .color(p.texto),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if boton_secundario(ui, t!("Block"))
                                            && self.ordenes.send(CmdGui::Bloquear(fila.id)).is_ok()
                                        {
                                            self.avisar(t!("Player blocked"));
                                        }
                                        if boton_secundario(ui, t!("Kick"))
                                            && self.ordenes.send(CmdGui::Expulsar(fila.id)).is_ok()
                                        {
                                            self.avisar(t!("Player kicked"));
                                        }
                                    },
                                );
                            });
                            ui.add_space(3.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(fila.ruta()).size(11.0).color(if fila.relay {
                                        p.relay
                                    } else {
                                        p.acento
                                    }),
                                );
                                if let Some(extremo) = &fila.extremo {
                                    ui.label(RichText::new(extremo).size(10.5).color(p.tenue));
                                }
                            });
                            ui.label(
                                RichText::new(fila.metricas_corta())
                                    .size(10.5)
                                    .color(p.tenue),
                            );
                        });
                    ui.add_space(6.0);
                }
            });
        }
    }

    impl Ventana {
        /// Botón de acción: relleno de acento y texto oscuro (o blanco en el
        /// tema claro), con estados de hover/pulsado; gris plano cuando está
        /// deshabilitado. Devuelve si se ha pulsado.
        fn boton_principal(
            &mut self,
            ui: &mut egui::Ui,
            p: &Paleta,
            texto: &str,
            habilitado: bool,
            accion: impl FnOnce(&mut Self),
        ) -> bool {
            let tamano = egui::vec2(132.0, 36.0);

            let pulsado = if habilitado {
                ui.scope(|ui| {
                    let widgets = &mut ui.style_mut().visuals.widgets;
                    for (estado, relleno) in [
                        (&mut widgets.inactive, p.acento),
                        (&mut widgets.hovered, p.acento_fuerte),
                        (&mut widgets.active, p.acento_fuerte),
                    ] {
                        estado.bg_fill = relleno;
                        estado.weak_bg_fill = relleno;
                        estado.bg_stroke = Stroke::NONE;
                        estado.fg_stroke = Stroke::new(1.0, p.acento_texto);
                        estado.corner_radius = egui::CornerRadius::same(7);
                    }
                    ui.add(
                        egui::Button::new(RichText::new(texto).size(13.5).color(p.acento_texto))
                            .min_size(tamano),
                    )
                    .clicked()
                })
                .inner
            } else {
                ui.add(
                    egui::Button::new(RichText::new(texto).size(13.5).color(p.tenue))
                        .fill(p.apagado)
                        .stroke(Stroke::new(1.0, p.borde))
                        .corner_radius(egui::CornerRadius::same(7))
                        .min_size(tamano),
                )
                .clicked()
            };

            if pulsado {
                accion(self);
            }
            pulsado
        }
    }

    /// Arranca el núcleo en un hilo aparte y abre la ventana en el actual.
    ///
    /// No vuelve hasta que el usuario cierra la ventana, y entonces el proceso
    /// termina igual que al pulsar Ctrl+C en el modo consola.
    pub fn run<F, Fut>(nucleo: F)
    where
        F: FnOnce(tokio::sync::mpsc::UnboundedReceiver<CmdGui>) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = Result<(), Box<dyn std::error::Error>>> + 'static,
    {
        let (ordenes_tx, ordenes_rx) = tokio::sync::mpsc::unbounded_channel::<CmdGui>();
        let (lineas_tx, lineas_rx) = std::sync::mpsc::channel::<String>();

        // Lo que se escribió antes de que existiera la ventana (la preparación
        // del cliente de Steam) va primero al registro.
        if let Ok(mut previas) = crate::ARRANQUE.lock() {
            for linea in previas.drain(..) {
                let _ = lineas_tx.send(linea);
            }
        }

        // A partir de aquí `emit!` escribe en el registro de la ventana.
        let _ = SALIDA_VENTANA.set(Mutex::new(Some(lineas_tx)));
        iniciar_estado_ui();

        std::thread::Builder::new()
            .name("craftlink-nucleo".to_string())
            .spawn(move || match tokio::runtime::Runtime::new() {
                Ok(rt) => {
                    let _ = rt.block_on(nucleo(ordenes_rx));
                }
                Err(e) => emit_err!("Could not create the runtime: {e}"),
            })
            .expect(t!("could not create the core thread"));

        let opciones = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_title(t!("CraftLink — Minecraft LAN over Steam"))
                .with_inner_size([960.0, 800.0])
                .with_min_inner_size([700.0, 620.0])
                .with_icon(Arc::new(icono())),
            ..Default::default()
        };

        let resultado = eframe::run_native(
            "CraftLink",
            opciones,
            Box::new(move |cc| {
                // Oscuro por defecto: la ventana, su marco y el fondo.
                cc.egui_ctx.set_theme(egui::ThemePreference::Dark);
                cargar_fuentes(&cc.egui_ctx);
                aplicar_estilos(&cc.egui_ctx);
                Ok(Box::new(Ventana::new(ordenes_tx, lineas_rx)))
            }),
        );

        if let Err(e) = resultado {
            // Sin ventana no hay registro: devolvemos la salida a la consola
            // para que el error no se pierda.
            if let Some(canal) = SALIDA_VENTANA.get() {
                if let Ok(mut guard) = canal.lock() {
                    guard.take();
                }
            }
            salida_error(tf!("could not open the window: {e}"));
        }
    }
}

// ============================================================================
// 10. Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_protocol_roundtrip() {
        let packet = encode_packet(0xDEAD_BEEF, ACTION_DATA, b"hola mundo");
        let (conn_id, action, payload) = decode_packet(&packet).expect("paquete válido");
        assert_eq!(conn_id, 0xDEAD_BEEF);
        assert_eq!(action, ACTION_DATA);
        assert_eq!(payload, b"hola mundo");
    }

    #[test]
    fn test_protocol_rejects_short_packets() {
        assert!(decode_packet(&[]).is_none());
        assert!(decode_packet(&[1, 2, 3]).is_none());
        // Cabecera sin payload es válida (CONNECT/DISCONNECT).
        assert!(decode_packet(&[0, 0, 0, 0, ACTION_CONNECT]).is_some());
    }

    #[test]
    fn test_parse_vanilla_lan_packet() {
        let world =
            parse_lan_advertisement("[MOTD]Mi Mundo[/MOTD][AD]55432[/AD]").expect("anuncio válido");
        assert_eq!(world.motd, "Mi Mundo");
        assert_eq!(world.port, 55432);
    }

    #[test]
    fn test_parse_rejects_garbage() {
        assert!(parse_lan_advertisement("hola").is_none());
        assert!(parse_lan_advertisement("[MOTD]X[/MOTD]").is_none());
        assert!(parse_lan_advertisement("[AD]0[/AD][MOTD]X[/MOTD]").is_none());
    }

    #[test]
    fn test_enlazar_o_copiar_comparte_los_bytes() {
        let sello = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("reloj del sistema")
            .as_nanos();
        let base = std::env::temp_dir().join(format!("craftlink-enlace-{sello}"));
        std::fs::create_dir_all(&base).expect("carpeta temporal");
        let origen = base.join("steamclient64.dll");
        let destino = base.join("junto-al-exe.dll");
        std::fs::write(&origen, b"cliente de steam").expect("escribir el original");

        enlazar_o_copiar(&origen, &destino).expect("enlazar o copiar");
        assert_eq!(
            std::fs::read(&destino).expect("leer el destino"),
            b"cliente de steam"
        );

        // El enlace duro no depende del nombre original: si se borra, sigue.
        std::fs::remove_file(&origen).expect("borrar el original");
        assert_eq!(
            std::fs::read(&destino).expect("leer tras borrar el original"),
            b"cliente de steam"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    /// Recibe el siguiente paquete que un túnel manda a Steam.
    async fn next_steam_packet(
        rx: &mut mpsc::UnboundedReceiver<SteamCmd>,
    ) -> (SteamId, u32, u8, Vec<u8>) {
        let cmd = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("el túnel debía enviar algo a Steam")
            .expect("canal de Steam cerrado");
        let SteamCmd::Send { peer, data } = cmd else {
            panic!("se esperaba un envío a Steam");
        };
        let (conn_id, action, payload) = decode_packet(&data).expect("paquete CraftLink válido");
        (peer, conn_id, action, payload.to_vec())
    }

    /// Espera un `CerrarSesion` en el canal de Steam.
    async fn next_close(rx: &mut mpsc::UnboundedReceiver<SteamCmd>) -> SteamId {
        let cmd = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("debía cerrarse la sesión P2P")
            .expect("canal de Steam cerrado");
        match cmd {
            SteamCmd::CerrarSesion { peer, .. } => peer,
            _ => panic!("se esperaba CerrarSesion"),
        }
    }

    /// IDs reales de salas anónimas de Valve, para probar el código corto con
    /// datos de verdad y no inventados.
    const IDS_REALES: [u64; 4] = [
        90298541587297306,
        90298541702201352,
        90298544248098824,
        90298533878061082,
    ];

    #[test]
    fn test_codigo_corto_ida_y_vuelta() {
        for id in IDS_REALES {
            let corto = encode_short_code(id);
            assert!(corto.starts_with("CL-"), "{corto} debería empezar por CL-");
            // Bloques de 4 caracteres, siempre en mayúsculas.
            let bloques: Vec<&str> = corto[3..].split('-').collect();
            assert!(bloques.len() >= 2, "{corto} necesita al menos dos bloques");
            for bloque in &bloques {
                assert_eq!(bloque.len(), 4, "{corto} tiene un bloque raro");
                assert!(
                    bloque
                        .chars()
                        .all(|c| c.is_ascii_digit() || c.is_ascii_uppercase()),
                    "{corto} debería ser base36 en mayúsculas"
                );
            }

            // Las cuatro formas que puede escribir o pegar un usuario.
            for variante in [
                corto.clone(),
                corto.to_lowercase(),
                corto.replace('-', ""),
                format!("  {}  ", corto),
                corto.replace('-', " - "),
            ] {
                assert_eq!(
                    decode_connection_code(&variante).as_ref(),
                    Ok(&id),
                    "«{variante}» debería decodificar al ID original"
                );
            }

            // Y el formato antiguo (decimal) sigue funcionando.
            assert_eq!(decode_connection_code(&id.to_string()).as_ref(), Ok(&id));
        }
    }

    #[test]
    fn test_codigo_corto_ejemplo() {
        // El payload de estos IDs ocupa 10 dígitos base36; con bloques de 4
        // sale un código de 12 caracteres que conserva todos los bits.
        assert_eq!(encode_short_code(90298541587297306), "CL-0028-AZ6X-0XSQ");
        assert_eq!(encode_short_code(90298533878061082), "CL-0028-AVNF-5922");
        // Un payload pequeño sí cabe en el formato corto de 8 caracteres.
        assert_eq!(
            encode_short_code(PREFIJO_ANON_GAMESERVER | 1),
            "CL-0000-0001"
        );
        assert_eq!(
            decode_connection_code("cl-0000-0001").as_ref(),
            Ok(&(PREFIJO_ANON_GAMESERVER | 1))
        );
    }

    #[test]
    fn test_codigo_corto_rechaza_basura() {
        assert!(decode_connection_code("").is_err());
        assert!(decode_connection_code("   ").is_err());
        assert!(decode_connection_code("CL-@@@@-@@@@").is_err());
        assert!(decode_connection_code("CL-").is_err());
        // Un ID que no sea de GameServer anónimo no se acorta: se deja tal cual
        // para no inventar un código que no se pueda reconstruir.
        let usuario = 76561197960287930; // tipo "Individual", no anónimo
        assert_eq!(encode_short_code(usuario), usuario.to_string());
    }

    #[test]
    fn test_pin_aceptado() {
        // Sin PIN configurado entra cualquiera, incluso mandando uno.
        assert!(pin_aceptado(None, ""));
        assert!(pin_aceptado(Some("   "), "1234"));
        // Con PIN, sólo el correcto (se recortan espacios al comparar).
        assert!(pin_aceptado(Some("1234"), "1234"));
        assert!(pin_aceptado(Some(" 1234 "), "1234"));
        assert!(!pin_aceptado(Some("1234"), ""));
        assert!(!pin_aceptado(Some("1234"), "12345"));
        assert!(!pin_aceptado(Some("1234"), "4321"));
        // El PIN distingue mayúsculas: es una contraseña, no un número.
        assert!(pin_aceptado(Some("AbC"), "AbC"));
        assert!(!pin_aceptado(Some("AbC"), "abc"));
    }

    /// Host de prueba con un mundo abierto en el puerto indicado.
    fn host_de_prueba(
        pin: &str,
        puerto: u16,
        steam_tx: mpsc::UnboundedSender<SteamCmd>,
    ) -> Arc<HostBridge> {
        Arc::new(HostBridge::new(
            Arc::new(Mutex::new(Some(LanWorld {
                motd: "Mundo de prueba".into(),
                port: puerto,
            }))),
            steam_tx,
            SteamId::from_raw(111),
            pin,
        ))
    }

    /// PIN incorrecto: se rechaza, no se marca autenticado y no se responde
    /// con INFO. PIN correcto o sala sin PIN: entra y recibe el MOTD.
    #[tokio::test]
    async fn test_handshake_con_pin_incorrecto_y_correcto() {
        let (steam_tx, mut steam_rx) = mpsc::unbounded_channel::<SteamCmd>();
        let bridge = host_de_prueba("1234", 1, steam_tx);
        let peer = SteamId::from_raw(90298541587297306);

        // --- PIN que no es ---
        host_handle_packet(&bridge, peer, &encode_packet(0, ACTION_HELLO, b"0000"));
        let (destino, conn_id, action, payload) = next_steam_packet(&mut steam_rx).await;
        assert_eq!(destino, peer);
        assert_eq!(conn_id, CONN_CONTROL);
        assert_eq!(action, ACTION_AUTH_REJECT);
        assert_eq!(payload, MSG_PIN.as_bytes());
        assert!(
            !bridge.peers.lock().unwrap()[&peer.raw()].autenticado,
            "un PIN incorrecto no debe autenticar al peer"
        );

        // --- Sin PIN (payload vacío) tampoco ---
        host_handle_packet(&bridge, peer, &encode_packet(0, ACTION_HELLO, b""));
        let (_, _, action, _) = next_steam_packet(&mut steam_rx).await;
        assert_eq!(action, ACTION_AUTH_REJECT);

        // --- Y sin autenticar no se atiende ni CONNECT ni DATA ---
        host_handle_packet(&bridge, peer, &encode_packet(7, ACTION_CONNECT, &[]));
        host_handle_packet(&bridge, peer, &encode_packet(7, ACTION_DATA, b"hola"));
        assert!(
            tokio::time::timeout(Duration::from_millis(250), steam_rx.recv())
                .await
                .is_err(),
            "sin HELLO válido no debe salir ni ACK ni DISCONNECT"
        );

        // --- PIN correcto ---
        host_handle_packet(&bridge, peer, &encode_packet(0, ACTION_HELLO, b"1234"));
        let (_, conn_id, action, payload) = next_steam_packet(&mut steam_rx).await;
        assert_eq!(conn_id, CONN_CONTROL);
        assert_eq!(action, ACTION_INFO);
        assert_eq!(payload, b"Mundo de prueba");
        assert!(bridge.peers.lock().unwrap()[&peer.raw()].autenticado);
    }

    /// Sala pública: cualquier invitado entra con HELLO vacío, y a partir de
    /// ahí sí se atienden sus CONNECT.
    #[tokio::test]
    async fn test_handshake_sin_pin() {
        let mc = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = mc.local_addr().unwrap().port();
        let (steam_tx, mut steam_rx) = mpsc::unbounded_channel::<SteamCmd>();
        let bridge = host_de_prueba("", port, steam_tx);
        let peer = SteamId::from_raw(90298541702201352);

        // Antes del saludo, el CONNECT no llega a abrir nada.
        host_handle_packet(&bridge, peer, &encode_packet(3, ACTION_CONNECT, &[]));
        assert!(bridge.conns.lock().unwrap().is_empty());

        host_handle_packet(&bridge, peer, &encode_packet(0, ACTION_HELLO, b""));
        let (_, _, action, payload) = next_steam_packet(&mut steam_rx).await;
        assert_eq!(action, ACTION_INFO);
        assert_eq!(payload, b"Mundo de prueba");

        // Con el saludo hecho, el CONNECT se atiende y el Host confirma.
        host_handle_packet(&bridge, peer, &encode_packet(3, ACTION_CONNECT, &[]));
        let (_, conn_id, action, _) = next_steam_packet(&mut steam_rx).await;
        assert_eq!(conn_id, 3);
        assert_eq!(action, ACTION_ACK);
        let (_mc, _) = mc.accept().await.unwrap();
    }

    /// El bloqueo ignora incluso un HELLO correcto y cierra la sesión P2P.
    #[tokio::test]
    async fn test_bloqueo_ignora_al_peer() {
        let (steam_tx, mut steam_rx) = mpsc::unbounded_channel::<SteamCmd>();
        let bridge = Arc::clone(&host_de_prueba("", 1, steam_tx));
        let peer = SteamId::from_raw(90298544248098824);

        host_handle_packet(&bridge, peer, &encode_packet(0, ACTION_HELLO, b""));
        let (_, _, action, _) = next_steam_packet(&mut steam_rx).await;
        assert_eq!(action, ACTION_INFO);

        bridge.expulsar(peer.raw(), true);
        assert_eq!(next_close(&mut steam_rx).await, peer);
        assert!(bridge.esta_bloqueado(peer.raw()));

        host_handle_packet(&bridge, peer, &encode_packet(0, ACTION_HELLO, b""));
        assert!(
            tokio::time::timeout(Duration::from_millis(250), steam_rx.recv())
                .await
                .is_err(),
            "un peer bloqueado no debe recibir respuesta"
        );

        bridge.desbloquear_todos();
        assert!(!bridge.esta_bloqueado(peer.raw()));
    }

    /// El puerto que escribe el usuario en el modo servidor dedicado tiene que
    /// ser un número válido antes de llegar a ninguna parte.
    #[test]
    fn test_validar_puerto() {
        assert_eq!(validar_puerto("25565"), Ok(25565));
        assert_eq!(validar_puerto("  25565  "), Ok(25565));
        assert_eq!(validar_puerto("1"), Ok(1));
        assert_eq!(validar_puerto("65535"), Ok(65535));
        assert!(validar_puerto("").is_err());
        assert!(validar_puerto("   ").is_err());
        assert!(validar_puerto("0").is_err());
        assert!(validar_puerto("65536").is_err());
        assert!(validar_puerto("999999").is_err());
        assert!(validar_puerto("abc").is_err());
        assert!(validar_puerto("25565abc").is_err());
        assert!(validar_puerto("-1").is_err());
    }

    /// El modo servidor manual usa exactamente el puerto pedido, sin esperar
    /// ningún anuncio LAN.
    #[tokio::test]
    async fn test_origen_manual_no_espera_lan() {
        let origen = OrigenMundo::Manual {
            puerto: 25565,
            motd: "Servidor CraftLink".to_string(),
        };
        match &origen {
            OrigenMundo::Manual { puerto, motd } => {
                assert_eq!(*puerto, 25565);
                assert_eq!(motd, "Servidor CraftLink");
            }
            OrigenMundo::Lan => panic!("se pidió el modo manual"),
        }
        assert_eq!(OrigenMundo::default(), OrigenMundo::Lan);
    }

    /// El cartel del modo manual se apoya en esta sonda: un puerto con algo
    /// escuchando responde y uno cerrado no.
    #[tokio::test]
    async fn test_puerto_responde() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let puerto = listener.local_addr().unwrap().port();
        assert!(puerto_responde(puerto).await);

        // Se cierra el listener y el mismo puerto deja de responder.
        drop(listener);
        assert!(!puerto_responde(puerto).await);
    }

    /// El invitado no debe leer de Minecraft hasta que el Host confirme (ACK),
    /// y después el flujo debe ir y volver sin tocar la API de Steam.
    #[tokio::test]
    async fn test_client_tunnel_waits_for_ack_and_relays() {
        // "Minecraft local": un listener y su extremo conectado.
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let mut mc = TcpStream::connect(addr).await.unwrap();
        let (proxy_side, _) = listener.accept().await.unwrap();

        let host = SteamId::from_raw(1_000);
        let me = SteamId::from_raw(2_000);
        let (steam_tx, mut steam_rx) = mpsc::unbounded_channel::<SteamCmd>();
        let (motd_tx, _motd_rx) = watch::channel(None);
        let bridge = Arc::new(ClientBridge::new(host, steam_tx, me, motd_tx, ""));

        let (tx, rx) = mpsc::unbounded_channel::<TunnelMsg>();
        bridge.conns.lock().unwrap().insert(1, tx);
        let task = tokio::spawn(client_tunnel(1, proxy_side, rx, Arc::clone(&bridge)));

        // 1) El primer CONNECT sale de inmediato.
        let (peer, conn_id, action, _) = next_steam_packet(&mut steam_rx).await;
        assert_eq!(peer, host);
        assert_eq!(conn_id, 1);
        assert_eq!(action, ACTION_CONNECT);

        // 2) Sin ACK, lo que escribe Minecraft no se envía: se queda en el
        //    buffer TCP (antes se mandaba y el Host podía rechazarlo).
        mc.write_all(b"handshake").await.unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(250), steam_rx.recv())
                .await
                .is_err(),
            "no debería salir nada hacia el Host antes del ACK"
        );

        // 3) Con el ACK, el handshake retenido fluye.
        bridge
            .conns
            .lock()
            .unwrap()
            .get(&1)
            .unwrap()
            .send(TunnelMsg::Ack)
            .unwrap();
        let (_, conn_id, action, payload) = next_steam_packet(&mut steam_rx).await;
        assert_eq!(conn_id, 1);
        assert_eq!(action, ACTION_DATA);
        assert_eq!(payload, b"handshake");

        // 4) Host -> Minecraft.
        bridge
            .conns
            .lock()
            .unwrap()
            .get(&1)
            .unwrap()
            .send(TunnelMsg::Data(b"login_ok".to_vec()))
            .unwrap();
        let mut buf = [0u8; 8];
        let n = tokio::time::timeout(Duration::from_secs(2), mc.read(&mut buf))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(&buf[..n], b"login_ok");

        drop(mc);
        let _ = tokio::time::timeout(Duration::from_secs(2), task).await;
    }

    /// El Host debe confirmar con ACK y reenviar bytes en ambos sentidos.
    #[tokio::test]
    async fn test_host_connect_ack_and_relays() {
        let mc_listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = mc_listener.local_addr().unwrap().port();

        let (steam_tx, mut steam_rx) = mpsc::unbounded_channel::<SteamCmd>();
        let me = SteamId::from_raw(111);
        let peer = SteamId::from_raw(222);
        let bridge = host_de_prueba("", port, steam_tx);

        // Primero el saludo (sala pública): sin él, el CONNECT se ignoraría.
        host_handle_packet(&bridge, peer, &encode_packet(0, ACTION_HELLO, b""));
        let (_, _, action, _) = next_steam_packet(&mut steam_rx).await;
        assert_eq!(action, ACTION_INFO);

        host_handle_packet(&bridge, peer, &encode_packet(7, ACTION_CONNECT, &[]));

        // El Host abre su lado y confirma.
        let (_, conn_id, action, _) = next_steam_packet(&mut steam_rx).await;
        assert_eq!(conn_id, 7);
        assert_eq!(action, ACTION_ACK);
        let (mut mc, _) = mc_listener.accept().await.unwrap();

        // Peer -> Minecraft.
        host_handle_packet(&bridge, peer, &encode_packet(7, ACTION_DATA, b"hola"));
        let mut buf = [0u8; 4];
        mc.read_exact(&mut buf).await.unwrap();
        assert_eq!(&buf, b"hola");

        // Minecraft -> peer.
        mc.write_all(b"mundo").await.unwrap();
        let (dest, conn_id, action, payload) = next_steam_packet(&mut steam_rx).await;
        assert_eq!(dest, peer);
        assert_eq!(conn_id, 7);
        assert_eq!(action, ACTION_DATA);
        assert_eq!(payload, b"mundo");

        // Un peer que es nuestra propia cuenta se ignora (loopback de Steam).
        host_handle_packet(&bridge, me, &encode_packet(9, ACTION_CONNECT, &[]));
        assert!(
            tokio::time::timeout(Duration::from_millis(250), steam_rx.recv())
                .await
                .is_err(),
            "un CONNECT de la propia cuenta no debe generar ACK"
        );

        drop(mc);
    }

    /// Comprueba que la descarga del cliente ligero oficial de Valve funciona
    /// y deja las tres DLL en la carpeta de destino.
    ///
    /// Va marcado como `#[ignore]` porque usa la red y baja unos 2,5 MB; se
    /// lanza a mano:
    ///
    /// ```text
    /// cargo test -- --ignored descarga_steamcmd --nocapture
    /// ```
    #[cfg(windows)]
    #[test]
    #[ignore = "descarga el paquete oficial de Valve; se lanza a mano"]
    fn descarga_steamcmd() {
        let destino =
            std::env::temp_dir().join(format!("craftlink-descarga-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&destino);
        std::fs::create_dir_all(&destino).expect("carpeta de prueba");

        assert!(
            descargar_cliente_steam(&destino),
            "la descarga debería haber funcionado"
        );

        for lib in CLIENTE_STEAM {
            let ruta = destino.join(lib);
            assert!(ruta.is_file(), "falta {lib}");
            let tam = std::fs::metadata(&ruta).expect("metadatos").len();
            assert!(tam > 100_000, "{lib} parece vacía ({tam} bytes)");
        }

        let _ = std::fs::remove_dir_all(&destino);
    }
}
