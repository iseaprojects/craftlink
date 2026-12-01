//! Cliente de Steam embebido: localizarlo, enlazarlo o descargarlo, y
//! arrancar el GameServer anónimo.

use std::io;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use steamworks::{Server, ServerMode, SteamId};
use tokio::sync::mpsc;

use crate::*;

/// Comandos que el mundo asíncrono envía al hilo de Steam.
pub(crate) enum SteamCmd {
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
pub(crate) enum SteamEvent {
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
pub(crate) fn free_udp_port() -> io::Result<u16> {
    let socket = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    Ok(socket.local_addr()?.port())
}

/// Escribe `steam_appid.txt` (480) en el directorio actual y junto al .exe.
///
/// `steam_api64.dll` lo lee antes de inicializar: sin ese archivo no sabe a qué
/// AppID pertenece el proceso.
pub(crate) fn write_steam_appid_file() {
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
pub(crate) const CLIENTE_STEAM: [&str; 3] =
    ["steamclient64.dll", "tier0_s64.dll", "vstdlib_s64.dll"];
#[cfg(not(windows))]
pub(crate) const CLIENTE_STEAM: [&str; 1] = ["steamclient.so"];

/// Manifiesto del cliente de Steam para Linux (32 y 64 bits).
///
/// Es un VDF de texto con el nombre exacto —y el hash— de cada paquete del
/// cliente. Cambia con cada actualización, así que se lee en vez de suponer un
/// nombre de archivo fijo.
#[cfg(not(windows))]
pub(crate) const STEAM_MANIFIESTO: &str =
    "https://steamcdn-a.akamaihd.net/client/steam_client_ubuntu12";
#[cfg(not(windows))]
pub(crate) const STEAM_CDN: &str = "https://steamcdn-a.akamaihd.net/client";

/// Resultado de preparar el cliente de Steam al arrancar. Se resuelve antes de
/// abrir la ventana para que, si hay que descargar, no haya una interfaz
/// abierta esperando; aquí sólo queda el veredicto para el aviso.
pub(crate) static CLIENTE_STEAM_LISTO: AtomicBool = AtomicBool::new(false);

/// Paquete oficial del cliente ligero de Valve (SteamCMD).
///
/// Se usa sólo cuando no hay Steam instalado: es el que trae las DLL del
/// cliente embebido que necesita `steam_api`, sin instalar nada en el sistema.
#[cfg(windows)]
pub(crate) const STEAMCMD_URL: &str =
    "https://steamcdn-a.akamaihd.net/client/installer/steamcmd.zip";

/// Localiza la carpeta de instalación de Steam.
///
/// En Windows se consulta el registro (HKCU y HKLM, 64 y 32 bits) porque es lo
/// único fiable: el usuario puede haberlo instalado en cualquier unidad. Si el
/// registro no dice nada, se prueban las rutas por defecto.
#[cfg(windows)]
pub(crate) fn find_steam_dir() -> Option<std::path::PathBuf> {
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
pub(crate) fn find_steam_dir() -> Option<std::path::PathBuf> {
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
pub(crate) fn ensure_steam_client_dlls() -> bool {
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
pub(crate) fn cliente_completo(dir: &std::path::Path) -> bool {
    CLIENTE_STEAM.iter().all(|l| dir.join(l).is_file())
}

/// Deja las librerías que falten en `destino` compartiendo los bytes con el
/// original cuando se puede. Devuelve las que se han colocado.
pub(crate) fn colocar_librerias(
    origen: &std::path::Path,
    destino: &std::path::Path,
) -> Vec<&'static str> {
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
///
/// El origen se resuelve antes de enlazar: una instalación de Steam puede tener
/// `steamclient.so -> linux64/steamclient.so` o `~/.steam/steam` enlazado a
/// otro sitio, y un enlace relativo copiado a otra carpeta quedaría roto.
pub(crate) fn enlazar_o_copiar(
    origen: &std::path::Path,
    destino: &std::path::Path,
) -> std::io::Result<()> {
    let origen = origen
        .canonicalize()
        .unwrap_or_else(|_| origen.to_path_buf());

    // Un intento anterior pudo dejar un enlace roto o un archivo a medias; los
    // enlaces duros y simbólicos fallan con `AlreadyExists` si el nombre ya
    // está ocupado. Sólo se descarta un archivo, nunca una carpeta.
    if let Ok(meta) = std::fs::symlink_metadata(destino) {
        if meta.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "destination is a directory",
            ));
        }
        let _ = std::fs::remove_file(destino);
    }

    if std::fs::hard_link(&origen, destino).is_ok() {
        return Ok(());
    }
    #[cfg(unix)]
    if std::os::unix::fs::symlink(&origen, destino).is_ok() {
        return Ok(());
    }
    #[cfg(windows)]
    if std::os::windows::fs::symlink_file(&origen, destino).is_ok() {
        return Ok(());
    }
    std::fs::copy(&origen, destino).map(|_| ())
}

/// Busca un archivo por nombre dentro de un árbol de directorios.
///
/// Sólo se usa al instalar el cliente descargado (Windows); en Linux las
/// librerías se copian de una ruta conocida.
#[cfg(windows)]
pub(crate) fn buscar_archivo(
    dir: &std::path::Path,
    nombre: &str,
    hondura: u8,
) -> Option<std::path::PathBuf> {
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
pub(crate) fn descargar_cliente_steam(destino: &std::path::Path) -> bool {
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
pub(crate) fn descargar_cliente_steam(destino: &std::path::Path) -> bool {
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
pub(crate) fn descargar_linux(
    trabajo: &std::path::Path,
    destino: &std::path::Path,
) -> Result<(), String> {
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
pub(crate) fn bajar(url: &str, ruta: &std::path::Path) -> Result<(), String> {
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
pub(crate) fn archivo_del_paquete(manifiesto: &str, paquete: &str) -> Option<String> {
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

/// Espera a que Valve asigne el SteamID anónimo del GameServer.
pub(crate) async fn wait_for_logon(
    evt_rx: &mut mpsc::UnboundedReceiver<SteamEvent>,
) -> io::Result<SteamId> {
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

/// Arranca el GameServer anónimo y espera a que Valve asigne su SteamID.
pub(crate) async fn iniciar_steam() -> io::Result<(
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
