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

use std::sync::atomic::Ordering;

// El idioma se decide al arrancar (argumento, variable de entorno, preferencia
// guardada o sistema) y puede cambiarse en la ventana y en la consola.
mod i18n;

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

mod app;
mod cli;
mod config;
mod console;
mod guest;
mod gui;
mod host;
mod lan;
mod protocol;
mod sockets;
mod state;
mod steam;
mod update;

#[cfg(test)]
mod tests;

pub(crate) use app::*;
pub(crate) use cli::*;
pub(crate) use config::*;
pub(crate) use console::*;
pub(crate) use guest::*;
pub(crate) use host::*;
pub(crate) use lan::*;
pub(crate) use protocol::*;
pub(crate) use sockets::ModoRuta;
pub(crate) use state::*;
pub(crate) use steam::*;
pub(crate) use update::*;

fn main() {
    // En un AppImage el ejecutable vive en un montaje de solo lectura y Steam
    // escribe en la carpeta actual: `AppRun` deja aquí un directorio propio del
    // usuario y el programa trabaja desde él.
    preparar_datos_portables();
    i18n::iniciar();

    // `--help`, `--version` y `--check-updates` se resuelven sin Steam y sin
    // ventana. Si ya se hizo todo, no se sigue arrancando.
    if atender_argumentos_informativos() {
        return;
    }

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
        // Una consulta al día, en su propio hilo: la ventana no espera a GitHub
        // y, si no hay red o `curl`, no se muestra nada.
        update::iniciar_en_segundo_plano();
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
