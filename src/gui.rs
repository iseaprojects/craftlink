//! Ventana de CraftLink, dibujada con `egui` a través de `eframe`.
//!
//! egui es un motor de interfaz inmediato: cada repintado declara la interfaz
//! completa y el motor resuelve el layout, el scroll, las fuentes, el escalado
//! por DPI, el foco, el teclado y el portapapeles. Se escribe en Rust puro (no
//! hace falta C++ ni un runtime web).
//!
//! La ventana es **oscura por defecto** (gris azulado muy oscuro, no negro
//! puro) y tiene un botón para pasar al tema claro. En Windows el tema oscuro
//! se aplica también a la barra de título, para que no quede un marco blanco.
//!
//! Reparto de trabajo, igual que en el resto del programa:
//! * Este módulo vive en el hilo principal y **sólo pinta**.
//! * El núcleo (Tokio + Steamworks) corre en otro hilo; aquí se le mandan
//!   órdenes por canal y se leen sus mensajes en cada repintado. Así la ventana
//!   nunca se congela esperando a la red ni a Steam.
//!
//! En Linux funciona igual: `eframe` usa wgpu sobre Vulkan (o GL) y las fuentes
//! se buscan en las rutas habituales de `fontconfig`.

use super::{
    iniciar_estado_ui, salida_error, validar_puerto, CmdGui, Fase, FilaPeer, ModoRuta, OrigenMundo,
    ESTADO_UI, SALIDA_VENTANA,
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
pub(crate) const MAX_LINEAS: usize = 3000;

/// Cuánto dura un aviso efímero ("copiado", "pega un código"...).
pub(crate) const DURACION_AVISO: Duration = Duration::from_secs(3);

/// Ancho máximo del contenido: en pantallas grandes no se estira sin
/// sentido, se queda centrado.
pub(crate) const ANCHO_MAX: f32 = 960.0;

/// Ancho mínimo para repartir el contenido en dos columnas. Por debajo,
/// las tarjetas se apilan para que sigan siendo legibles.
pub(crate) const ANCHO_DOS_COLUMNAS: f32 = 820.0;

/// Hueco entre las dos columnas del rediseño (coincide con el espaciado
/// horizontal por defecto de egui, así que no hace falta forzarlo).
pub(crate) const HUECO_COLUMNAS: f32 = 10.0;

/// Margen entre el contenido y los bordes de la ventana.
pub(crate) const MARGEN: f32 = 20.0;

/// Nombre de la familia tipográfica seminegrita (títulos y botones).
pub(crate) const FAMILIA_FUERTE: &str = "craftlink-fuerte";

// --- Paleta -------------------------------------------------------------

/// Colores de un tema completo.
///
/// Todos los widgets leen de aquí, así que cambiar de tema es cambiar de
/// struct: no hay ni un color suelto por el código de la interfaz.
#[derive(Clone, Copy)]
pub(crate) struct Paleta {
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
pub(crate) enum Pestana {
    Host,
    Invitado,
}

/// Copia de lo que publica el núcleo para pintar un repintado completo.
pub(crate) struct Vista {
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
pub(crate) struct Ventana {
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
                        let limpio: String = trozo.chars().filter(|c| c.is_ascii_digit()).collect();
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
pub(crate) fn icono() -> egui::IconData {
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
pub(crate) fn fuerte(tam: f32) -> FontId {
    FontId::new(tam, FontFamily::Name(FAMILIA_FUERTE.into()))
}

/// Carpetas del sistema donde viven las fuentes instaladas.
pub(crate) fn carpetas_de_fuentes() -> Vec<std::path::PathBuf> {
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
pub(crate) fn buscar_fuente(nombres: &[&str]) -> Option<Vec<u8>> {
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
pub(crate) fn cargar_fuentes(ctx: &egui::Context) {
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
pub(crate) fn ajustar_estilo(estilo: &mut egui::Style) {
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
pub(crate) fn aplicar_estilos(ctx: &egui::Context) {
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
pub(crate) fn titulo_oscuro(hwnd: isize, oscuro: bool) {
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
pub(crate) fn tarjeta(ui: &mut egui::Ui, p: &Paleta, contenido: impl FnOnce(&mut egui::Ui)) {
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
pub(crate) fn seccion(ui: &mut egui::Ui, p: &Paleta, titulo: &str, ayuda: &str) {
    ui.label(RichText::new(titulo).font(fuerte(15.5)).color(p.texto));
    ui.add_space(3.0);
    ui.label(RichText::new(ayuda).size(12.5).color(p.tenue));
    ui.add_space(12.0);
}

/// Botón secundario: usa los colores del tema, así que ya cambia solo al
/// pasar el ratón (fondo teñido y texto en verde).
pub(crate) fn boton_secundario(ui: &mut egui::Ui, texto: &str) -> bool {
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
pub(crate) fn chip(ui: &mut egui::Ui, p: &Paleta, activo: bool, texto: &str, ancho: f32) -> bool {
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
pub(crate) fn divisor(ui: &mut egui::Ui, p: &Paleta) {
    let (linea, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().rect_filled(linea, 0.0, p.borde);
}

/// Tarjeta de ayuda de la columna derecha: el flujo en tres pasos.
pub(crate) fn tarjeta_consejo(ui: &mut egui::Ui, p: &Paleta) {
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
                            ui.label(RichText::new("CraftLink").font(fuerte(26.0)).color(p.texto));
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

                    // --- Actualización disponible -------------------
                    // Sólo aparece si el hilo de comprobación encontró una
                    // release más nueva. El aviso no bloquea ni descarga nada:
                    // abre la página de la release en el navegador.
                    if let Some(actualizacion) = crate::update::disponible() {
                        egui::Frame::default()
                            .fill(p.acento_suave)
                            .corner_radius(egui::CornerRadius::same(8))
                            .inner_margin(egui::Margin::symmetric(12, 9))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(tf!(
                                            "New version available: v{}",
                                            actualizacion.version
                                        ))
                                        .size(12.5)
                                        .color(p.acento)
                                        .font(fuerte(12.5)),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if boton_secundario(ui, t!("Download")) {
                                                ui.ctx().open_url(egui::OpenUrl::new_tab(
                                                    &actualizacion.url,
                                                ));
                                            }
                                        },
                                    );
                                });
                            });
                        ui.add_space(10.0);
                    }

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
                            RichText::new(t!("It appears here as soon as you press \"Be Host\""))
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
                RichText::new(t!(
                    "Applied immediately: those already inside stay, new players need the new PIN."
                ))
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
                            ui.label(RichText::new(fila.ruta()).size(11.0).color(if fila.relay {
                                p.relay
                            } else {
                                p.acento
                            }));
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
