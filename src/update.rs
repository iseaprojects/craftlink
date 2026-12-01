//! Comprobación de la última versión publicada en GitHub.
//!
//! El programa no lleva cliente HTTP ni TLS propios: usa `curl`, que ya es una
//! dependencia de facto para descargar el cliente de Steam y está en Windows 10
//! y en cualquier distribución de escritorio. La consulta es una sola petición
//! HTTPS al endpoint público de GitHub (sin cuenta, sin token), como mucho una
//! vez al día, y en un hilo aparte para no retrasar el arranque ni la ventana.
//!
//! Lo que se comprueba es la etiqueta de la última release (`v0.6.0`). Si es más
//! nueva que `CARGO_PKG_VERSION`, la ventana enseña un aviso con un botón que
//! abre la página de la release; no se descarga ni se reemplaza nada solo.

use std::sync::{Mutex, OnceLock};

use crate::i18n::{guardar_ajuste, leer_ajuste};

/// Endpoint público: la release marcada como *latest* en GitHub.
const API: &str = "https://api.github.com/repos/iseaprojects/craftlink/releases/latest";
/// Raíz del proyecto, para construir la página de una etiqueta concreta.
const REPO: &str = "https://github.com/iseaprojects/craftlink";
/// Página que se abre si no hay una etiqueta utilizable.
const PAGINA: &str = "https://github.com/iseaprojects/craftlink/releases/latest";
/// Ajuste donde se apunta la última consulta (segundos desde la época).
const CLAVE_FECHA: &str = "actualizacion_comprobada";
/// Una consulta al día basta: las releases no cambian cada hora y así no se
/// gasta la cuota anónima de la API (60 peticiones por hora y dirección).
const CADUCIDAD: u64 = 24 * 60 * 60;

/// Versión nueva encontrada en GitHub.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Actualizacion {
    /// Número sin la `v` (`0.6.1`).
    pub(crate) version: String,
    /// Página de la release, para el botón de descarga.
    pub(crate) url: String,
}

/// Resultado de una consulta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Comprobacion {
    /// La versión instalada es la última (o más nueva).
    AlDia,
    /// Hay una release más nueva.
    Nueva(Actualizacion),
    /// No se pudo consultar: sin `curl`, sin red o GitHub no contestó.
    SinConexion,
}

/// Aviso listo para la ventana. Se rellena desde el hilo de comprobación y se
/// lee desde la interfaz sin bloquear.
static AVISO: OnceLock<Mutex<Option<Actualizacion>>> = OnceLock::new();

fn aviso() -> &'static Mutex<Option<Actualizacion>> {
    AVISO.get_or_init(|| Mutex::new(None))
}

/// Última versión nueva conocida, si la hay.
pub(crate) fn disponible() -> Option<Actualizacion> {
    aviso().lock().ok().and_then(|guard| guard.clone())
}

/// Lanza la comprobación en segundo plano si toca. No bloquea ni avisa de los
/// fallos: sin conexión el programa funciona igual.
pub(crate) fn iniciar_en_segundo_plano() {
    if desactivado() || !toca_comprobar() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("actualizaciones".to_string())
        .spawn(|| {
            let resultado = comprobar();
            anotar_comprobacion();
            if let Comprobacion::Nueva(actualizacion) = resultado {
                if let Ok(mut guard) = aviso().lock() {
                    *guard = Some(actualizacion);
                }
            }
        });
}

/// Consulta ahora, sin caché. La usa `--check-updates`.
pub(crate) fn comprobar_ahora() -> Comprobacion {
    let resultado = comprobar();
    anotar_comprobacion();
    if let Comprobacion::Nueva(actualizacion) = &resultado {
        if let Ok(mut guard) = aviso().lock() {
            *guard = Some(actualizacion.clone());
        }
    }
    resultado
}

/// `CRAFTLINK_NO_UPDATE=1` (o `true`/`yes`) apaga la comprobación.
fn desactivado() -> bool {
    let Ok(valor) = std::env::var("CRAFTLINK_NO_UPDATE") else {
        return false;
    };
    !matches!(
        valor.trim().to_ascii_lowercase().as_str(),
        "" | "0" | "false" | "no"
    )
}

fn toca_comprobar() -> bool {
    let Some(ultima) = leer_ajuste(CLAVE_FECHA).and_then(|v| v.parse::<u64>().ok()) else {
        return true;
    };
    ahora().saturating_sub(ultima) >= CADUCIDAD
}

fn anotar_comprobacion() {
    guardar_ajuste(CLAVE_FECHA, &ahora().to_string());
}

fn ahora() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Una petición HTTPS y nada más. `curl` viene con Windows 10/11 y con las
/// distribuciones de escritorio; si falta, se trata como "sin conexión".
fn comprobar() -> Comprobacion {
    let Some(cuerpo) = leer_url(API) else {
        return Comprobacion::SinConexion;
    };
    let Some(etiqueta) = campo_json(&cuerpo, "tag_name") else {
        return Comprobacion::SinConexion;
    };
    if !es_mas_nueva(&etiqueta, env!("CARGO_PKG_VERSION")) {
        return Comprobacion::AlDia;
    }
    let version = etiqueta.trim().trim_start_matches(['v', 'V']).to_string();
    let url = if etiqueta.trim().is_empty() {
        PAGINA.to_string()
    } else {
        format!("{REPO}/releases/tag/{}", etiqueta.trim())
    };
    Comprobacion::Nueva(Actualizacion { version, url })
}

fn leer_url(url: &str) -> Option<String> {
    let agente = format!("User-Agent: CraftLink/{}", env!("CARGO_PKG_VERSION"));
    let mut orden = std::process::Command::new("curl");
    orden.args([
        "-fsSL",
        "--compressed",
        "--max-time",
        "8",
        "-H",
        "Accept: application/vnd.github+json",
        "-H",
        &agente,
        url,
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        orden.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let salida = orden.output().ok()?;
    if !salida.status.success() {
        return None;
    }
    String::from_utf8(salida.stdout).ok()
}

/// Extrae un campo de cadena del JSON de GitHub.
///
/// No se añade un analizador completo: la respuesta es conocida y sólo se
/// necesitan dos campos. Se respetan los escapes básicos para que una etiqueta
/// como `v1.0.0-beta\"2` no rompa la lectura.
pub(crate) fn campo_json(texto: &str, campo: &str) -> Option<String> {
    let clave = format!("\"{campo}\"");
    let resto = &texto[texto.find(&clave)? + clave.len()..];
    let resto = resto.trim_start().strip_prefix(':')?.trim_start();
    let resto = resto.strip_prefix('"')?;

    let mut valor = String::new();
    let mut caracteres = resto.chars();
    while let Some(c) = caracteres.next() {
        match c {
            '"' => return Some(valor),
            '\\' => valor.push(caracteres.next()?),
            _ => valor.push(c),
        }
    }
    None
}

/// `true` si `remota` es una versión semántica mayor que `local`.
pub(crate) fn es_mas_nueva(remota: &str, local: &str) -> bool {
    match (triplete(remota), triplete(local)) {
        (Some(remota), Some(local)) => remota > local,
        _ => false,
    }
}

/// `v1.2.3-beta.1` → `(1, 2, 3)`. Se ignora el sufijo de preestreno: una
/// `0.7.0-beta` se anuncia como 0.7.0, que es lo que el usuario va a instalar.
fn triplete(version: &str) -> Option<(u64, u64, u64)> {
    let version = version.trim().trim_start_matches(['v', 'V']);
    let nucleo = version.split(['-', '+']).next()?;
    let mut partes = nucleo.split('.');
    let mayor = partes.next()?.parse().ok()?;
    let menor = partes.next().unwrap_or("0").parse().ok()?;
    let parche = partes.next().unwrap_or("0").parse().ok()?;
    Some((mayor, menor, parche))
}
