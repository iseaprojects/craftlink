//! Localización de la interfaz y de los mensajes.
//!
//! El idioma de origen es el inglés: el código escribe los textos en inglés y
//! este módulo los sustituye por la traducción del idioma activo. Así una
//! traducción que falte nunca rompe nada: se ve el texto original.
//!
//! # Cómo se traduce el código
//!
//! * `t!("texto")` para un texto fijo.
//! * `tf!("texto con {}", valor)` cuando el texto lleva datos.
//! * `emit!` y `emit_err!` traducen solos su plantilla, así que todo el registro
//!   (tanto el de la consola como el de la ventana) sale en el idioma activo sin
//!   tocar cada llamada.
//!
//! # Añadir un idioma
//!
//! 1. Copia `locales/es.tsv` a `locales/<código>.tsv` y traduce la segunda
//!    columna.
//! 2. Añade una entrada a [`IDIOMAS`] con su código y su nombre nativo.
//! 3. `cargo test`: las pruebas comprueban que no falta ningún texto, que los
//!    huecos `{}` de cada traducción coinciden con los del original y que no
//!    sobran entradas.
//!
//! El formato del archivo es una línea por texto: `original<TAB>traducción`.
//! Las líneas vacías y las que empiezan por `#` se ignoran. Los caracteres
//! especiales se escriben con las mismas secuencias que en Rust (`\n`, `\t`,
//! `\\`), y dentro de cada texto los huecos son los de `format!` (`{}`,
//! `{:.1}`…), siempre en el mismo orden que en el original.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

/// Un idioma disponible en la ventana y en la consola.
pub struct Idioma {
    /// Código ISO 639-1 (`es`, `en`…).
    pub codigo: &'static str,
    /// Nombre en el propio idioma, para el selector.
    pub nombre: &'static str,
    /// Textos traducidos. `None` en el idioma de origen (inglés).
    textos: Option<&'static str>,
}

/// Idiomas que trae el programa, en el orden en que se ofrecen.
pub const IDIOMAS: &[Idioma] = &[
    Idioma {
        codigo: "en",
        nombre: "English",
        textos: None,
    },
    Idioma {
        codigo: "es",
        nombre: "Español",
        textos: Some(include_str!("../locales/es.tsv")),
    },
];

/// Índice del idioma activo dentro de [`IDIOMAS`].
static ACTIVO: AtomicU8 = AtomicU8::new(0);

/// Tablas de traducción ya cargadas, en el mismo orden que [`IDIOMAS`].
static TABLAS: OnceLock<Vec<HashMap<&'static str, String>>> = OnceLock::new();

fn tablas() -> &'static Vec<HashMap<&'static str, String>> {
    TABLAS.get_or_init(|| {
        IDIOMAS
            .iter()
            .map(|idioma| cargar(idioma.textos.unwrap_or("")))
            .collect()
    })
}

/// Convierte el TSV en un mapa. Tolera líneas mal formadas (se saltan): un
/// archivo de traducción roto nunca debe impedir arrancar.
fn cargar(textos: &'static str) -> HashMap<&'static str, String> {
    let mut mapa = HashMap::new();
    for linea in textos.lines() {
        let linea = linea.strip_suffix('\r').unwrap_or(linea);
        if linea.trim().is_empty() || linea.starts_with('#') {
            continue;
        }
        let Some((clave, valor)) = linea.split_once('\t') else {
            continue;
        };
        if clave.is_empty() || valor.is_empty() {
            continue;
        }
        let clave: &'static str = Box::leak(desescapar(clave).into_boxed_str());
        mapa.insert(clave, desescapar(valor));
    }
    mapa
}

/// Resuelve las secuencias `\n`, `\t`, `\r`, `\\` y `\"` del archivo de
/// traducción.
fn desescapar(texto: &str) -> String {
    let mut salida = String::with_capacity(texto.len());
    let mut caracteres = texto.chars();
    while let Some(c) = caracteres.next() {
        if c != '\\' {
            salida.push(c);
            continue;
        }
        match caracteres.next() {
            Some('n') => salida.push('\n'),
            Some('t') => salida.push('\t'),
            Some('r') => salida.push('\r'),
            Some('\\') => salida.push('\\'),
            Some('"') => salida.push('"'),
            Some(otro) => {
                salida.push('\\');
                salida.push(otro);
            }
            None => salida.push('\\'),
        }
    }
    salida
}

/// Índice del idioma activo.
pub fn indice() -> usize {
    ACTIVO.load(Ordering::Relaxed) as usize
}

/// Idioma activo.
pub fn actual() -> &'static Idioma {
    &IDIOMAS[indice()]
}

/// Cambia el idioma activo por su índice. Devuelve el código aplicado.
pub fn fijar_indice(nuevo: usize) -> &'static str {
    let nuevo = nuevo.min(IDIOMAS.len() - 1);
    ACTIVO.store(nuevo as u8, Ordering::Relaxed);
    IDIOMAS[nuevo].codigo
}

/// Cambia el idioma por su código (`es`, `en`, `es-ES`…). `false` si no existe.
pub fn fijar(codigo: &str) -> bool {
    match por_codigo(codigo) {
        Some(i) => {
            fijar_indice(i);
            true
        }
        None => false,
    }
}

/// Busca un idioma por código, aceptando variantes regionales (`es-ES`, `EN`).
pub fn por_codigo(codigo: &str) -> Option<usize> {
    let corto = codigo
        .trim()
        .split(['-', '_'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    IDIOMAS.iter().position(|i| i.codigo == corto)
}

/// Traduce un texto. Si no hay traducción (o el idioma es el de origen),
/// devuelve el original tal cual.
pub fn t(clave: &'static str) -> &'static str {
    let i = indice();
    if i == 0 {
        return clave;
    }
    match tablas()[i].get(clave) {
        Some(valor) => valor.as_str(),
        None => clave,
    }
}

/// Traduce una línea ya montada. La usan `emit!` y `emit_err!`: la plantilla es
/// la clave y, si lleva huecos, se vuelven a colocar los valores en su sitio.
pub fn linea_dinamica(plantilla: &str, renderizado: String) -> String {
    let i = indice();
    if i == 0 {
        return renderizado;
    }
    let Some(traduccion) = tablas()[i].get(plantilla) else {
        return renderizado;
    };
    // Sin huecos (un aviso suelto) la traducción es el texto entero.
    if segmentos(plantilla).len() == 1 {
        return traduccion.to_string();
    }
    reconstruir(plantilla, traduccion, &renderizado).unwrap_or(renderizado)
}

/// Trocea una plantilla en el texto que queda entre huecos (`{}`, `{:.1}`…).
fn segmentos(plantilla: &str) -> Vec<&str> {
    let mut salida = Vec::new();
    let mut resto = plantilla;
    while let Some(abre) = resto.find('{') {
        let Some(cierra) = resto[abre..].find('}') else {
            break;
        };
        salida.push(&resto[..abre]);
        resto = &resto[abre + cierra + 1..];
    }
    salida.push(resto);
    salida
}

/// Vuelve a montar el texto traducido con los valores del texto original.
///
/// Los valores se extraen del texto ya formateado buscando los trozos fijos de
/// la plantilla original; si algo no encaja se devuelve `None` y se usa el texto
/// original. Nunca deja el registro a medias.
fn reconstruir(plantilla: &str, traduccion: &str, renderizado: &str) -> Option<String> {
    let es = segmentos(plantilla);
    let en = segmentos(traduccion);
    if es.len() != en.len() || es.len() < 2 {
        return None;
    }
    if es[..es.len() - 1].iter().any(|s| s.is_empty()) {
        return None;
    }

    let mut valores = Vec::with_capacity(es.len() - 1);
    let mut resto = renderizado.strip_prefix(es[0])?;
    for i in 1..es.len() {
        let separador = es[i];
        if i == es.len() - 1 {
            valores.push(resto.strip_suffix(separador)?);
        } else {
            let pos = resto.find(separador)?;
            valores.push(&resto[..pos]);
            resto = &resto[pos + separador.len()..];
        }
    }

    let mut salida = String::from(en[0]);
    for (i, valor) in valores.iter().enumerate() {
        salida.push_str(valor);
        salida.push_str(en[i + 1]);
    }
    Some(salida)
}

// ---------------------------------------------------------------------------
// Arranque: argumento, variable de entorno, preferencia guardada o sistema
// ---------------------------------------------------------------------------

/// Archivo de ajustes junto al ejecutable (o en la carpeta de datos del
/// AppImage). Hoy guarda el idioma; está pensado para más cosas.
const AJUSTES: &str = "craftlink.cfg";

/// Serializa la lectura y escritura de `craftlink.cfg`: lo tocan la ventana
/// (idioma) y el hilo de actualizaciones (fecha de la última consulta), y dos
/// `read_to_string` + `write` a la vez se pisarían.
static CERROJO_AJUSTES: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn ajustes_bloqueados() -> std::sync::MutexGuard<'static, ()> {
    CERROJO_AJUSTES.lock().unwrap_or_else(|e| e.into_inner())
}

/// Resuelve el idioma inicial. Orden: `--idioma`, `CRAFTLINK_IDIOMA`, lo que el
/// usuario eligiera la última vez y, si no hay nada, el idioma del sistema.
pub fn iniciar() {
    let pedido = argumento_idioma()
        .or_else(|| std::env::var("CRAFTLINK_IDIOMA").ok())
        .or_else(leer_preferencia)
        .unwrap_or_else(idioma_del_sistema);
    if let Some(i) = por_codigo(&pedido) {
        fijar_indice(i);
    }
}

/// Lee `--idioma xx`, `--idioma=xx`, `--lang xx` o `--lang=xx` de la línea de
/// órdenes. `--lang` existe para quien no hable español.
fn argumento_idioma() -> Option<String> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        for prefijo in ["--idioma=", "--lang="] {
            if let Some(valor) = arg.strip_prefix(prefijo) {
                return Some(valor.to_string());
            }
        }
        if arg == "--idioma" || arg == "--lang" {
            return args.next();
        }
    }
    None
}

/// Idioma del sistema. En Windows se mira el registro (no hay API estable sin
/// dependencias); en el resto, las variables `LC_ALL`/`LANG`.
fn idioma_del_sistema() -> String {
    #[cfg(windows)]
    {
        if let Some(locale) = locale_de_windows() {
            return if locale.to_ascii_lowercase().starts_with("es") {
                "es".to_string()
            } else {
                "en".to_string()
            };
        }
    }

    let entorno = std::env::var("LC_ALL")
        .or_else(|_| std::env::var("LC_MESSAGES"))
        .or_else(|_| std::env::var("LANG"))
        .unwrap_or_default();
    if entorno.to_ascii_lowercase().starts_with("es") {
        "es".to_string()
    } else {
        "en".to_string()
    }
}

/// `LocaleName` del usuario en Windows (`es-ES`, `en-US`…).
#[cfg(windows)]
fn locale_de_windows() -> Option<String> {
    let mut orden = std::process::Command::new("reg");
    orden.args([
        "query",
        r"HKCU\Control Panel\International",
        "/v",
        "LocaleName",
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        orden.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let salida = orden.output().ok()?;
    let texto = String::from_utf8_lossy(&salida.stdout);
    texto
        .split("REG_SZ")
        .nth(1)
        .map(|resto| resto.trim().to_string())
        .filter(|resto| !resto.is_empty())
}

// ---------------------------------------------------------------------------
// Preferencia guardada
// ---------------------------------------------------------------------------

fn ruta_ajustes() -> std::path::PathBuf {
    std::env::current_dir()
        .unwrap_or_else(|_| std::path::PathBuf::from("."))
        .join(AJUSTES)
}

fn leer_preferencia() -> Option<String> {
    leer_ajuste("idioma")
}

/// Lee un ajuste de `craftlink.cfg` (`clave=valor`). Compartido con el
/// comprobador de actualizaciones para no tener dos formatos de archivo.
pub(crate) fn leer_ajuste(clave: &str) -> Option<String> {
    let _guardia = ajustes_bloqueados();
    let texto = std::fs::read_to_string(ruta_ajustes()).ok()?;
    let prefijo = format!("{clave}=");
    for linea in texto.lines() {
        if let Some(valor) = linea.trim().strip_prefix(&prefijo) {
            let valor = valor.trim();
            if !valor.is_empty() {
                return Some(valor.to_string());
            }
        }
    }
    None
}

/// Guarda el idioma elegido sin tocar el resto de ajustes.
pub fn guardar_preferencia(codigo: &str) {
    guardar_ajuste("idioma", codigo);
}

/// Escribe (o reemplaza) un ajuste conservando las demás líneas.
pub(crate) fn guardar_ajuste(clave: &str, valor: &str) {
    let _guardia = ajustes_bloqueados();
    let ruta = ruta_ajustes();
    let prefijo = format!("{clave}=");
    let mut lineas: Vec<String> = std::fs::read_to_string(&ruta)
        .map(|texto| {
            texto
                .lines()
                .filter(|l| !l.trim_start().starts_with(&prefijo))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    lineas.push(format!("{prefijo}{valor}"));
    let texto = format!("{}\n", lineas.join("\n"));
    let _ = std::fs::write(ruta, texto);
}

// ---------------------------------------------------------------------------
// Macros de traducción
// ---------------------------------------------------------------------------

/// Traduce un texto fijo. `t!("Ser Host")`.
#[macro_export]
macro_rules! t {
    ($texto:literal) => {
        $crate::i18n::t($texto)
    };
}

/// Traduce y formatea un texto con datos: `tf!("Jugadores ({})", n)`.
#[macro_export]
macro_rules! tf {
    ($plantilla:literal $(, $arg:expr)* $(,)?) => {{
        let __render = format!($plantilla $(, $arg)*);
        $crate::i18n::linea_dinamica($plantilla, __render)
    }};
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// El idioma activo es global: estas pruebas lo cambian y no pueden correr
    /// a la vez que las demás.
    static CERROJO: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn cerrojo() -> std::sync::MutexGuard<'static, ()> {
        CERROJO.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Líneas útiles del archivo de traducción, con su número.
    fn lineas_de(codigo: &str) -> Vec<(usize, String)> {
        let idioma = IDIOMAS
            .iter()
            .find(|i| i.codigo == codigo)
            .expect("idioma conocido");
        idioma
            .textos
            .unwrap_or("")
            .lines()
            .enumerate()
            .map(|(n, l)| (n + 1, l.strip_suffix('\r').unwrap_or(l).to_string()))
            .filter(|(_, l)| !l.trim().is_empty() && !l.starts_with('#'))
            .collect()
    }

    #[test]
    fn el_archivo_de_traduccion_esta_bien_formado() {
        for (numero, linea) in lineas_de("es") {
            let campos: Vec<&str> = linea.split('\t').collect();
            assert_eq!(
                campos.len(),
                2,
                "la línea {numero} de es.tsv no tiene exactamente dos columnas: {linea:?}"
            );
            assert!(
                !campos[0].trim().is_empty() && !campos[1].trim().is_empty(),
                "la línea {numero} de es.tsv tiene una columna vacía"
            );
        }
    }

    #[test]
    fn no_hay_claves_repetidas() {
        let mut vistas = std::collections::HashSet::new();
        for (numero, linea) in lineas_de("es") {
            let clave = linea.split('\t').next().unwrap();
            assert!(
                vistas.insert(clave.to_string()),
                "clave repetida en es.tsv (línea {numero}): {clave:?}"
            );
        }
    }

    /// Los huecos de la traducción deben ser los mismos que los del original:
    /// mismo número y mismas especificaciones de formato.
    #[test]
    fn los_huecos_coinciden() {
        for (numero, linea) in lineas_de("es") {
            let (clave, valor) = linea.split_once('\t').unwrap();
            let mut en_clave = huecos(clave);
            let mut en_valor = huecos(valor);
            en_clave.sort();
            en_valor.sort();
            assert_eq!(
                en_clave, en_valor,
                "los huecos no coinciden en la línea {numero}: {clave:?} -> {valor:?}"
            );
        }
    }

    fn huecos(texto: &str) -> Vec<String> {
        let mut salida = Vec::new();
        let mut resto = texto;
        while let Some(abre) = resto.find('{') {
            let Some(cierra) = resto[abre..].find('}') else {
                break;
            };
            salida.push(resto[abre..abre + cierra + 1].to_string());
            resto = &resto[abre + cierra + 1..];
        }
        salida
    }

    // -----------------------------------------------------------------------
    // Cobertura: ninguna llamada puede quedarse sin traducir
    // -----------------------------------------------------------------------

    /// Todos los `.rs` de `src/`, para que un módulo nuevo quede cubierto sin
    /// que nadie tenga que acordarse de añadirlo a una lista.
    fn fuentes() -> Vec<(String, String)> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut rutas: Vec<_> = std::fs::read_dir(&dir)
            .expect("no se pudo leer src")
            .filter_map(|entrada| entrada.ok())
            .map(|entrada| entrada.path())
            .filter(|camino| camino.extension().is_some_and(|ext| ext == "rs"))
            .collect();
        rutas.sort();
        rutas
            .into_iter()
            .map(|camino| {
                let texto = std::fs::read_to_string(&camino)
                    .unwrap_or_else(|e| panic!("no se pudo leer {}: {e}", camino.display()));
                (camino.display().to_string(), texto)
            })
            .collect()
    }

    /// `true` si el texto tiene algo que traducir fuera de los huecos `{}`.
    fn tiene_texto(plantilla: &str) -> bool {
        segmentos(plantilla)
            .iter()
            .any(|trozo| trozo.chars().filter(|c| c.is_alphabetic()).count() >= 2)
    }

    #[test]
    fn todas_las_claves_estan_traducidas() {
        let mut faltan: Vec<String> = Vec::new();
        for (_, texto) in fuentes() {
            for clave in claves_usadas(&texto) {
                if tiene_texto(&clave) && !tablas()[1].contains_key(clave.as_str()) {
                    faltan.push(clave);
                }
            }
        }
        faltan.sort();
        faltan.dedup();
        assert!(
            faltan.is_empty(),
            "faltan {} textos en locales/es.tsv:\n{}",
            faltan.len(),
            faltan.join("\n")
        );
    }

    #[test]
    fn no_sobran_traducciones() {
        let mut usadas = std::collections::HashSet::new();
        for (_, texto) in fuentes() {
            for clave in claves_usadas(&texto) {
                usadas.insert(clave);
            }
        }
        let lineas = lineas_de("es");
        let mut sobran: Vec<String> = lineas
            .iter()
            .map(|(_, linea)| desescapar(linea.split('\t').next().unwrap()))
            .filter(|clave| !usadas.contains(clave))
            .collect();
        sobran.sort();
        assert!(
            sobran.is_empty(),
            "sobran entradas en locales/es.tsv (ninguna llamada las usa):\n{}",
            sobran.join("\n")
        );
    }

    /// Literales pasados a `t!`, `tf!`, `emit!` y `emit_err!`. Se saltan los
    /// comentarios y las cadenas que no son de una macro.
    fn claves_usadas(texto: &str) -> Vec<String> {
        const MACROS: [&str; 4] = ["t", "tf", "emit", "emit_err"];
        let bytes = texto.as_bytes();
        let mut salida = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            // Comentarios.
            if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i = (i + 2).min(bytes.len());
                continue;
            }
            // Cadenas y caracteres: se saltan enteros.
            if bytes[i] == b'"' {
                let (_, fin) = leer_literal(texto, i).expect("cadena cerrada");
                i = fin;
                continue;
            }
            if bytes[i] == b'\'' {
                i = saltar_caracter(bytes, i);
                continue;
            }
            // Identificador: ¿es una macro de traducción?
            if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
                let inicio = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                let nombre = &texto[inicio..i];
                if MACROS.contains(&nombre) {
                    let mut j = i;
                    while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if j < bytes.len() && bytes[j] == b'!' {
                        j += 1;
                        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                            j += 1;
                        }
                        if j < bytes.len() && bytes[j] == b'(' {
                            j += 1;
                            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                                j += 1;
                            }
                            if j < bytes.len() && bytes[j] == b'"' {
                                let (literal, fin) =
                                    leer_literal(texto, j).expect("cadena cerrada");
                                salida.push(literal);
                                i = fin;
                                continue;
                            }
                        }
                    }
                }
                continue;
            }
            i += 1;
        }
        salida
    }

    /// Salta un literal de carácter o un apóstrofo de tiempo de vida.
    fn saltar_caracter(bytes: &[u8], inicio: usize) -> usize {
        if inicio + 1 < bytes.len() && bytes[inicio + 1] == b'\\' {
            let mut j = inicio + 2;
            while j < bytes.len() && bytes[j] != b'\'' {
                j += 1;
            }
            (j + 1).min(bytes.len())
        } else if inicio + 2 < bytes.len() && bytes[inicio + 2] == b'\'' {
            inicio + 3
        } else {
            inicio + 1
        }
    }

    /// Lee una cadena de Rust y devuelve su valor y la posición siguiente.
    fn leer_literal(texto: &str, inicio: usize) -> Option<(String, usize)> {
        let bytes = texto.as_bytes();
        debug_assert_eq!(bytes[inicio], b'"');
        let mut i = inicio + 1;
        let mut salida = String::new();
        while i < bytes.len() {
            match bytes[i] {
                b'"' => return Some((salida, i + 1)),
                b'\\' => {
                    i += 1;
                    let Some(&sig) = bytes.get(i) else {
                        break;
                    };
                    match sig {
                        b'n' => salida.push('\n'),
                        b't' => salida.push('\t'),
                        b'r' => salida.push('\r'),
                        b'0' => salida.push('\0'),
                        b'\n' => {
                            // Continuación de línea: se come el salto y el
                            // espacio inicial de la línea siguiente.
                            i += 1;
                            while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
                                i += 1;
                            }
                            continue;
                        }
                        b'u' if bytes.get(i + 1) == Some(&b'{') => {
                            let mut j = i + 2;
                            while j < bytes.len() && bytes[j] != b'}' {
                                j += 1;
                            }
                            let hex = &texto[i + 2..j];
                            if let Ok(c) = u32::from_str_radix(hex, 16) {
                                if let Some(c) = char::from_u32(c) {
                                    salida.push(c);
                                }
                            }
                            i = j + 1;
                            continue;
                        }
                        otro => {
                            let trozo = &texto[i..];
                            let c = trozo.chars().next().unwrap_or(otro as char);
                            salida.push(c);
                        }
                    }
                    i += 1;
                }
                _ => {
                    let c = texto[i..].chars().next().unwrap_or('\u{fffd}');
                    salida.push(c);
                    i += c.len_utf8();
                }
            }
        }
        None
    }

    // -----------------------------------------------------------------------
    // Motor
    // -----------------------------------------------------------------------

    #[test]
    fn el_idioma_de_origen_no_traduce() {
        let _guardia = cerrojo();
        fijar_indice(0);
        assert_eq!(t!("Be Host"), "Be Host");
        assert_eq!(actual().codigo, "en");
    }

    #[test]
    fn se_puede_cambiar_de_idioma() {
        let _guardia = cerrojo();
        assert!(fijar("es"));
        assert_eq!(actual().codigo, "es");
        assert_eq!(t!("Be Host"), "Ser Host");
        assert!(fijar("en-GB"));
        assert_eq!(t!("Be Host"), "Be Host");
    }

    #[test]
    fn un_codigo_desconocido_no_cambia_nada() {
        let _guardia = cerrojo();
        fijar_indice(0);
        assert!(!fijar("klingon"));
        assert_eq!(actual().codigo, "en");
    }

    /// Lo que falte en el catálogo se queda tal cual: una traducción a medias
    /// nunca deja la interfaz en blanco.
    #[test]
    fn una_clave_sin_traducir_se_queda_igual() {
        let _guardia = cerrojo();
        fijar("es");
        let clave: &'static str = "texto que no esta en el catalogo";
        assert_eq!(t(clave), clave);
        fijar("en");
    }

    #[test]
    fn las_lineas_con_datos_conservan_los_valores() {
        let _guardia = cerrojo();
        fijar("es");
        let traducida = linea_dinamica(
            "[Host] {} kicked from the room.",
            "[Host] CL-0000-0001 kicked from the room.".to_string(),
        );
        assert_eq!(traducida, "[Host] CL-0000-0001 expulsado de la sala.");
        fijar("en");
    }
}
