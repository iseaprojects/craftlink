//! Arranque de consola: banner, entrada de órdenes y utilidades de texto.

use std::io::{self, Write as _};

use tokio::sync::mpsc;

use crate::*;

/// Lee una línea de la consola sin bloquear el runtime.
pub(crate) async fn prompt_line(prompt: &str) -> io::Result<String> {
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

pub(crate) fn print_banner() {
    emit!("==================================================");
    emit!("  CraftLink  ·  Minecraft LAN over Steam P2P");
    emit!("  AppID {} · no TUN/TAP · local proxy", APP_ID);
    emit!("  Anonymous GameServer: no Steam running and no account.");
    emit!("==================================================");
}

/// Atiende las órdenes informativas antes de tocar Steam o abrir la ventana.
///
/// `--help`, `--version` y `--check-updates` no necesitan el cliente de Steam,
/// ni red (salvo la última), ni la ventana: se resuelven y el proceso termina.
/// Devuelve `true` si ya se hizo todo y `main` debe salir.
pub(crate) fn atender_argumentos_informativos() -> bool {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let pide = |nombres: &[&str]| args.iter().any(|a| nombres.contains(&a.as_str()));

    if pide(&["--help", "-h", "--ayuda"]) {
        preparar_consola();
        print_ayuda();
        return true;
    }
    if pide(&["--version", "-V"]) {
        preparar_consola();
        emit!("CraftLink {}", env!("CARGO_PKG_VERSION"));
        return true;
    }
    if pide(&["--check-updates"]) {
        preparar_consola();
        match update::comprobar_ahora() {
            Comprobacion::AlDia => {
                emit!("CraftLink {} is up to date.", env!("CARGO_PKG_VERSION"));
            }
            Comprobacion::Nueva(actualizacion) => {
                emit!(
                    "New version available: v{} (installed: v{}).",
                    actualizacion.version,
                    env!("CARGO_PKG_VERSION")
                );
            }
            Comprobacion::SinConexion => {
                emit_err!(
                    "Could not check GitHub for updates. Check your connection and that `curl` is installed."
                );
            }
        }
        return true;
    }
    false
}

/// Texto de `--help`. Cada línea pasa por `emit!`, así que sale traducida y
/// también se puede leer desde el registro de la ventana.
fn print_ayuda() {
    emit!("CraftLink {}", env!("CARGO_PKG_VERSION"));
    emit!("Minecraft LAN worlds over Steam P2P. No account, no TUN/TAP.");
    emit!();
    emit!("Usage:");
    emit!("  craftlink                  Open the window (Host or Guest)");
    emit!("  craftlink --cli            Console mode");
    emit!("  craftlink --help           Show this help and exit");
    emit!("  craftlink --version        Show the version and exit");
    emit!("  craftlink --check-updates  Look for a newer release and exit");
    emit!();
    emit!("Options:");
    emit!("  --cli                      Console mode instead of the window");
    emit!("  --lang <code>              Interface language: en, es");
    emit!("  --idioma <code>            Same as --lang");
    emit!("  --check-updates            Look for a newer release and exit");
    emit!();
    emit!("Environment:");
    emit!("  CRAFTLINK_IDIOMA           Interface language: en, es");
    emit!("  CRAFTLINK_MBPS             Rate per connection, 1-1024 (0 = Valve's)");
    emit!("  CRAFTLINK_NO_UPDATE=1      Skip the automatic update check");
    emit!("  CRAFTLINK_DATA_DIR         Data folder (used by the AppImage)");
    emit!();
    emit!("Release notes and downloads:");
    emit!("  https://github.com/iseaprojects/craftlink/releases");
}

/// Prepara la consola para el modo `--cli`.
///
/// El ejecutable usa el subsistema "windows" para que el doble clic no abra una
/// consola negra. Si se lanza desde una terminal, los handles ya son válidos y
/// aquí sólo se fija UTF-8; si no existen (por ejemplo `start craftlink.exe
/// --cli`), nos enganchamos a la consola del proceso padre y la reabrimos.
#[cfg(windows)]
pub(crate) fn preparar_consola() {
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
pub(crate) fn preparar_consola() {}

/// Prepara la carpeta de datos cuando el programa va empaquetado en AppImage.
///
/// Dentro de un AppImage el ejecutable está en un montaje de solo lectura, y
/// el cliente de Steam escribe en la carpeta actual sus `appcache`, `logs`,
/// `steam_appid.txt`… Si el lanzador define `CRAFTLINK_DATA_DIR`, se cambia a
/// esa carpeta (dentro del HOME del usuario) antes de tocar nada.
pub(crate) fn preparar_datos_portables() {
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
pub(crate) fn carpeta_cliente_steam(exe_dir: &std::path::Path) -> std::path::PathBuf {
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
pub(crate) fn relanzar_con_librerias() {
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
pub(crate) fn relanzar_con_librerias() {}

/// Variable por la que el proceso relanzado recibe los avisos ya escritos.
pub(crate) const AVISOS_RELANZADO: &str = "CRAFTLINK_AVISOS";

/// Vuelve a escribir los avisos que dejó el proceso anterior antes de relanzar.
///
/// Sin esto, en el modo ventana la preparación del cliente de Steam (copiar o
/// descargar) quedaría invisible: el registro empieza en el relanzamiento.
pub(crate) fn mostrar_avisos_previos() {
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
pub(crate) fn start_stdin_orders(tx: mpsc::UnboundedSender<CmdGui>) {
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
