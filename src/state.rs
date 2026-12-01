//! Estado compartido entre el núcleo y la ventana: registro, fase, peers y
//! órdenes que la GUI manda al mundo asíncrono.

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex, OnceLock};

use steamworks::SteamId;
use tokio::sync::{mpsc, watch};

use crate::*;

/// Canal hacia la ventana cuando corre el modo gráfico. Si está vacío, todo se
/// escribe en la consola: así el mismo código sirve para los dos modos sin
/// duplicar mensajes.
pub(crate) static SALIDA_VENTANA: OnceLock<Mutex<Option<std::sync::mpsc::Sender<String>>>> =
    OnceLock::new();

/// Líneas escritas antes de que exista la ventana.
///
/// El cliente de Steam se resuelve al arrancar, antes de crear la GUI: sin
/// esto, en el modo ventana se perderían los avisos de "copiando de Steam…" o
/// "descargando…" y el usuario vería el programa parado sin explicación.
/// Se guardan sólo las primeras (la ventana todavía no existe); en consola no
/// se leen nunca y el tope evita que crezcan sin fin.
pub(crate) static ARRANQUE: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub(crate) fn salida(linea: String) {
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

pub(crate) fn salida_error(linea: String) {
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
pub(crate) enum Fase {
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
pub(crate) struct FilaPeer {
    /// SteamID completo del peer.
    pub(crate) id: u64,
    /// Su código corto (`CL-…`) o el decimal si no tiene prefijo anónimo.
    pub(crate) codigo: String,
    /// Último RTT medido con PING/PONG.
    pub(crate) ping_ms: Option<u32>,
    /// Velocidad actual de bajada y subida, en KB/s.
    pub(crate) rx_kbps: f64,
    pub(crate) tx_kbps: f64,
    /// Total acumulado en los dos sentidos, en bytes.
    pub(crate) bytes: u64,
    /// Conexiones TCP de Minecraft vivas en este momento.
    pub(crate) conexiones: usize,
    /// `true` si Steam está usando un relay (SDR) en vez de ir directo.
    pub(crate) relay: bool,
    /// POP de Valve por el que pasa el relay (`iad`, `lax`…), si lo hay.
    pub(crate) pop: Option<String>,
    /// IP:puerto remoto según Steam.
    pub(crate) extremo: Option<String>,
}

impl FilaPeer {
    /// Etiqueta de ruta con el color que le corresponde en la interfaz.
    pub(crate) fn ruta(&self) -> String {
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
    pub(crate) fn ping(&self) -> String {
        match self.ping_ms {
            Some(ms) => format!("{ms} ms"),
            None => "— ms".to_string(),
        }
    }

    /// Línea de métricas en vivo que comparten la tabla del Host y el panel
    /// del invitado.
    pub(crate) fn metricas(&self) -> String {
        tf!(
            "Ping: {}  |  ↓ {:.1} KB/s · ↑ {:.1} KB/s  |  {} MC conn.",
            self.ping(),
            self.rx_kbps,
            self.tx_kbps,
            self.conexiones
        )
    }

    /// Tráfico acumulado en los dos sentidos, en MB.
    pub(crate) fn total_mb(&self) -> f64 {
        self.bytes as f64 / (1024.0 * 1024.0)
    }

    /// Versión de una línea de las métricas, para columnas estrechas.
    pub(crate) fn metricas_corta(&self) -> String {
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
pub(crate) struct EstadoUi {
    pub(crate) fase: Fase,
    pub(crate) estado: String,
    /// Código de conexión del Host (SteamID anónimo) cuando ya se conoce.
    pub(crate) codigo: Option<String>,
    /// El mismo código en formato corto (`CL-XXXX-XXXX`).
    pub(crate) codigo_corto: Option<String>,
    /// Peers autenticados del Host, con sus métricas en vivo.
    pub(crate) peers: Vec<FilaPeer>,
    /// Estado del enlace del invitado con el Host.
    pub(crate) enlace: Option<FilaPeer>,
    /// Cuántos peers están bloqueados en esta sesión.
    pub(crate) bloqueados: usize,
    /// Puerto del proxy local del invitado (`127.0.0.1:<puerto>`).
    pub(crate) puerto_local: Option<u16>,
}

pub(crate) static ESTADO_UI: OnceLock<Arc<Mutex<EstadoUi>>> = OnceLock::new();

/// Prepara el estado compartido. Sólo se llama en modo ventana.
pub(crate) fn iniciar_estado_ui() {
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
pub(crate) fn ui_set(fase: Fase, estado: impl Into<String>) {
    if let Some(ui) = ESTADO_UI.get() {
        if let Ok(mut guard) = ui.lock() {
            guard.fase = fase;
            guard.estado = estado.into();
        }
    }
}

/// Publica el código de conexión para que la ventana lo muestre y lo copie.
pub(crate) fn ui_codigo(codigo: u64) {
    if let Some(ui) = ESTADO_UI.get() {
        if let Ok(mut guard) = ui.lock() {
            guard.codigo = Some(codigo.to_string());
            guard.codigo_corto = Some(encode_short_code(codigo));
        }
    }
}

/// Publica la lista de jugadores del Host.
pub(crate) fn ui_peers(filas: Vec<FilaPeer>) {
    if let Some(ui) = ESTADO_UI.get() {
        if let Ok(mut guard) = ui.lock() {
            guard.peers = filas;
        }
    }
}

/// Publica el estado del enlace del invitado.
pub(crate) fn ui_enlace(fila: Option<FilaPeer>) {
    if let Some(ui) = ESTADO_UI.get() {
        if let Ok(mut guard) = ui.lock() {
            guard.enlace = fila;
        }
    }
}

/// Publica cuántos peers están bloqueados.
pub(crate) fn ui_bloqueados(cuantos: usize) {
    if let Some(ui) = ESTADO_UI.get() {
        if let Ok(mut guard) = ui.lock() {
            guard.bloqueados = cuantos;
        }
    }
}

/// Publica el puerto del proxy local del invitado.
pub(crate) fn ui_puerto_local(puerto: u16) {
    if let Some(ui) = ESTADO_UI.get() {
        if let Ok(mut guard) = ui.lock() {
            guard.puerto_local = Some(puerto);
        }
    }
}

/// De dónde sale el mundo que el Host publica.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub(crate) enum OrigenMundo {
    /// Escucha el anuncio «Abrir en LAN» de Minecraft (multicast).
    #[default]
    Lan,
    /// Servidor ya abierto en un puerto fijo (dedicado o lanzado a mano).
    Manual { puerto: u16, motd: String },
}

/// Puerto TCP válido a partir de lo que escribe el usuario.
pub(crate) fn validar_puerto(texto: &str) -> Result<u16, String> {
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
pub(crate) enum CmdGui {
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
pub(crate) async fn siguiente_orden(rx: &mut mpsc::UnboundedReceiver<CmdGui>) -> CmdGui {
    match rx.recv().await {
        Some(orden) => orden,
        None => std::future::pending().await,
    }
}

/// Espera a que el usuario pida parar: Ctrl+C en consola, cerrar en la ventana.
pub(crate) async fn esperar_parada(stop: &mut watch::Receiver<bool>) {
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

/// Foto del estado de la conexión activa con un peer.
///
/// Sale de `ISteamNetworkingSockets::GetConnectionInfo`, que es la única fuente
/// que dice la verdad sobre la ruta: los flags de conexión, el POP del relay y
/// la dirección remota.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct EstadoP2P {
    /// La conexión está abierta y lista para enviar.
    pub(crate) activa: bool,
    /// Steam todavía está negociando la conexión.
    pub(crate) conectando: bool,
    /// `true` si los datos van por un relay de Valve en vez de ir directos.
    pub(crate) relay: bool,
    /// Extremo remoto según Steam: IP del peer, o la del relay si hay relay.
    pub(crate) extremo: Option<(Ipv4Addr, u16)>,
    /// POP de Valve por el que pasa el relay (`iad`, `lax`…).
    pub(crate) pop: Option<String>,
    /// Último RTT medido por el transporte.
    pub(crate) ping_ms: Option<u32>,
    /// Puerto virtual de la conexión activa (0 directo, 1 relay).
    pub(crate) vport: i32,
}

impl EstadoP2P {
    /// Texto para la consola: dice explícitamente si los datos pasan o no por
    /// servidores de Valve.
    pub(crate) fn describe(&self, peer: SteamId) -> String {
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
