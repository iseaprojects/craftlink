// ============================================================================
// Transporte SDR (ISteamNetworkingSockets)
// ============================================================================
//
// CraftLink v0.2 hablaba P2P con la API antigua (`ISteamNetworking`): una sola
// sesión por peer, sin forma de elegir ni de leer la ruta real. Esta versión usa
// la API moderna (`ISteamNetworkingSockets`) con dos puertos virtuales:
//
// * vport 0 — «directo»: se abre con ICE habilitado, así que Steam intenta una
//   conexión UDP de igual a igual y sólo si no puede cae al relay.
// * vport 1 — «relay»: se abre con ICE deshabilitado, así que la única ruta
//   posible es el relay de Valve (SDR). Es la referencia contra la que se mide
//   la ruta directa.
//
// Con las dos conexiones vivas se puede medir de verdad cuál conviene
// (`SmartRoute`) en vez de suponerlo, y se consulta `GetConnectionInfo` para
// saber si la conexión activa va directa o por relay, con su POP y su extremo.
//
// Todo lo de este módulo vive en el hilo de Steam: aquí no hay `async` ni
// locks compartidos con la interfaz. El mundo asíncrono se comunica con
// `SteamCmd` / `SteamEvent`, igual que antes.

use crate::{t, tf};
use crate::{EstadoP2P, SteamCmd, SteamEvent};
use std::collections::{HashMap, HashSet, VecDeque};
use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use steamworks::networking_types::{NetworkingConfigEntry, NetworkingConfigValue};
use steamworks::{Callback, Server, SteamId};
use steamworks_sys as sys;
use tokio::sync::mpsc;

/// Puerto virtual cuya conexión prefiere la ruta directa (ICE habilitado).
pub const VPORT_DIRECTO: i32 = 0;
/// Puerto virtual que sólo admite relay de Valve (ICE deshabilitado).
pub const VPORT_RELAY: i32 = 1;

/// `k_ESteamNetworkingConnectionState_Connecting`.
const CONECTANDO: i32 = 1;
/// `k_ESteamNetworkingConnectionState_Connected`.
const CONECTADO: i32 = 3;
/// `k_ESteamNetworkingConnectionState_ClosedByPeer`.
const CERRADO_POR_PEER: i32 = 4;
/// `k_ESteamNetworkingConnectionState_ProblemDetectedLocally`.
const PROBLEMA_LOCAL: i32 = 5;

/// Sondas de una ronda de `SmartRoute` (la primera se descarta: calentamiento).
const SONDAS: usize = 6;
/// Separación entre sondas consecutivas.
const SONDA_SEPARACION: Duration = Duration::from_millis(150);
/// Margen extra tras la última sonda antes de dar por perdidas las que falten.
const SONDA_MARGEN: Duration = Duration::from_millis(900);
/// Bit que marca un token de sonda de `SmartRoute` (los PING normales no lo
/// llevan nunca: son milisegundos monotónicos, muy por debajo).
const TOKEN_SONDA: u64 = 1 << 62;
/// Cada cuánto se mide el RTT de cada conexión viva.
const PING_INTERVALO: Duration = Duration::from_secs(2);
/// Cada cuánto se refresca la ruta (directa/relay), el POP y el extremo.
const ESTADO_INTERVALO: Duration = Duration::from_secs(2);
/// Cada cuánto se pregunta por el estado de la red de relays.
const RELAY_INTERVALO: Duration = Duration::from_secs(5);
/// Cuánto se espera a que una conexión pase a «conectada» antes de rendirse.
const ESPERA_CONEXION: Duration = Duration::from_secs(12);

/// Búfer de envío mínimo por conexión. Valve pone 512 KiB por defecto y una
/// sola ráfaga de chunks de Minecraft lo llena; a partir de ahí `SendMessage`
/// devuelve `k_EResultLimitExceeded` y el paquete se pierde, lo que rompe el
/// flujo TCP del túnel (el invitado ve datos a medias).
const BUFFER_ENVIO_MIN: i32 = 4 * 1024 * 1024;
/// Tope del búfer de envío: más cola que esto sólo añade latencia.
const BUFFER_ENVIO_MAX: i32 = 32 * 1024 * 1024;
/// Búfer de recepción mínimo por conexión: el mismo problema a la inversa (el
/// Host reenvía a Minecraft a la vez que recibe del invitado).
const BUFFER_RECEPCION_MIN: i32 = 2 * 1024 * 1024;
/// Tope del búfer de recepción.
const BUFFER_RECEPCION_MAX: i32 = 16 * 1024 * 1024;

/// Ritmo de envío por conexión, en bytes/s: 32 MiB/s (256 Mbps).
///
/// Steam trae 256 KiB/s por defecto (pensado para voz) y, en el SDK actual,
/// `SendRateMin`/`SendRateMax` **no se adaptan solos**: son el ritmo manual y
/// Valve recomienda fijarlos al mismo valor. Ponerlos altos es lo correcto
/// aquí porque el túnel transporta TCP: quien regula de verdad es la ventana
/// de congestión de TCP y la ruta, y Steam sólo pone el techo. Si una ruta no
/// aguanta el ritmo, SDR pierde algún paquete y TCP lo retransmite; el mundo
/// sigue cargando en vez de quedarse clavado en 2 Mbps.
///
/// `CRAFTLINK_MBPS` lo cambia (1–1024 MiB/s); `0` deja el valor de Valve.
const RITMO_ENVIO: i32 = 32 * 1024 * 1024;
/// Ritmo que trae Valve por defecto, para `CRAFTLINK_MBPS=0`.
const RITMO_ENVIO_VALVE: i32 = 256 * 1024;

/// Lee `CRAFTLINK_MBPS`. Devuelve `None` si el valor no vale.
fn interpretar_ritmo(texto: &str) -> Option<i32> {
    match texto.trim().parse::<i32>() {
        Ok(0) => Some(RITMO_ENVIO_VALVE),
        Ok(mbps) if (1..=1024).contains(&mbps) => Some(mbps * 1024 * 1024),
        _ => None,
    }
}

/// Ritmo configurado por el usuario, o el de por defecto.
fn ritmo_envio() -> i32 {
    match std::env::var("CRAFTLINK_MBPS") {
        Ok(texto) => interpretar_ritmo(&texto).unwrap_or_else(|| {
            emit_err!(
                "[Steam] CRAFTLINK_MBPS=\"{texto}\" is not 0-1024 MiB/s; using {} MiB/s.",
                RITMO_ENVIO / (1024 * 1024)
            );
            RITMO_ENVIO
        }),
        Err(_) => RITMO_ENVIO,
    }
}

/// Búfer de envío proporcional al ritmo: 250 ms de datos, entre 4 y 32 MiB.
fn buffer_envio(ritmo: i32) -> i32 {
    (ritmo / 4).clamp(BUFFER_ENVIO_MIN, BUFFER_ENVIO_MAX)
}

/// Búfer de recepción: 125 ms de datos, entre 2 y 16 MiB.
fn buffer_recepcion(ritmo: i32) -> i32 {
    (ritmo / 8).clamp(BUFFER_RECEPCION_MIN, BUFFER_RECEPCION_MAX)
}

/// Tope de la cola de reintentos de una conexión. Si se supera, el túnel va
/// más rápido de lo que la red lo saca: se cierra antes que servir datos
/// incompletos, porque un flujo TCP truncado es peor que un corte visible.
const MAX_EN_ESPERA: usize = 32 * 1024 * 1024;

// Motivos propios de cierre. Steam deja el rango 1000+ para la aplicación y
// viaja en el mensaje de cierre, así que el invitado puede decir «te
// expulsaron» en vez de un «conexión perdida» genérico.
/// El Host echó al peer de la sala.
const MOTIVO_EXPULSADO: i32 = 1001;
/// El Host bloqueó al peer.
const MOTIVO_BLOQUEADO: i32 = 1002;

/// Texto de la expulsión tal y como lo ve el invitado (también lo compara
/// `main` para dejar de reintentar la conexión).
pub const TEXTO_EXPULSADO: &str = "Te expulsaron de la sala";
/// Texto del bloqueo tal y como lo ve el invitado.
pub const TEXTO_BLOQUEADO: &str = "El Host te bloqueó";

/// Traduce el motivo de cierre de una conexión a texto para el registro.
fn motivo_legible(codigo: i32) -> String {
    match codigo {
        MOTIVO_EXPULSADO => t!("the Host kicked you from the room").to_string(),
        MOTIVO_BLOQUEADO => t!("the Host blocked you").to_string(),
        otro => tf!("reason {otro}"),
    }
}

// ============================================================================
// Modo de ruta
// ============================================================================

/// Estrategia con la que el invitado elige por dónde van los datos.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ModoRuta {
    /// Mide las dos rutas y se queda con la mejor (por defecto).
    #[default]
    Inteligente,
    /// Deja que Steam elija, con preferencia por la ruta directa.
    Automatico,
    /// Sólo ruta directa: el relay queda como último recurso lejano.
    SoloDirecto,
    /// Fuerza el relay de Valve, aunque haya ruta directa.
    ForzarRelay,
}

impl ModoRuta {
    /// Los cuatro modos en el orden en que se ofrecen en la ventana.
    pub const TODOS: [Self; 4] = [
        Self::Inteligente,
        Self::Automatico,
        Self::SoloDirecto,
        Self::ForzarRelay,
    ];

    /// Texto del selector.
    pub fn etiqueta(self) -> &'static str {
        match self {
            Self::Inteligente => t!("🧠 Smart (Direct vs Relay Benchmark)"),
            Self::Automatico => t!("⚡ Steam Automatic (Prefer Direct)"),
            Self::SoloDirecto => t!("🟢 Direct Only (No Relay)"),
            Self::ForzarRelay => t!("🔵 Force Relay (Valve SDR)"),
        }
    }

    /// Texto corto para los chips del selector de la ventana.
    pub fn etiqueta_corta(self) -> &'static str {
        match self {
            Self::Inteligente => t!("🧠 Smart"),
            Self::Automatico => t!("⚡ Automatic"),
            Self::SoloDirecto => t!("🟢 Direct only"),
            Self::ForzarRelay => t!("🔵 Force relay"),
        }
    }

    /// Nombre completo para la línea de detalle bajo los chips.
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Inteligente => t!("Smart · direct vs relay benchmark"),
            Self::Automatico => t!("Steam Automatic · prefers the direct route"),
            Self::SoloDirecto => t!("Direct Only · no relay"),
            Self::ForzarRelay => t!("Force Relay · Valve SDR"),
        }
    }

    /// Explicación corta bajo el selector.
    pub fn ayuda(self) -> &'static str {
        match self {
            Self::Inteligente => {
                t!("Measures the round trip over both routes and uses the one that really performs better.")
            }
            Self::Automatico => {
                t!("Steam negotiates the route and prefers a direct connection when possible.")
            }
            Self::SoloDirecto => {
                t!("Penalizes the relay so it is only used when there is no way to go direct.")
            }
            Self::ForzarRelay => {
                t!("All traffic goes through Valve's network; useful if your network blocks P2P.")
            }
        }
    }
}

// ============================================================================
// Puntuación de una ruta
// ============================================================================

/// Resultado de medir una ruta con una ráfaga de PING.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RouteScore {
    /// RTT típico (mediana), en milisegundos.
    pub mediana_ms: f64,
    /// Variación media entre muestras consecutivas, en milisegundos.
    pub jitter_ms: f64,
    /// Sondas sin respuesta.
    pub perdidas: u32,
    /// Muestras útiles (sin contar el calentamiento).
    pub muestras: usize,
    /// Puntuación final: menor es mejor.
    pub score: f64,
}

impl RouteScore {
    /// Calcula la puntuación de una ronda.
    ///
    /// `mediana + 2·jitter + 80·perdidas`: la mediana describe la latencia, el
    /// jitter castiga las rutas inestables (que es lo que se nota jugando) y
    /// cada pérdida pesa como 80 ms de latencia, que es más o menos lo que se
    /// siente como tirón en Minecraft.
    pub fn calcular(muestras: &[u32], perdidas: u32) -> Option<Self> {
        if muestras.is_empty() {
            return None;
        }

        // El jitter se mide sobre el orden real de llegada, no sobre la lista
        // ordenada: es la variación entre una muestra y la siguiente.
        let jitter = if muestras.len() < 2 {
            0.0
        } else {
            let suma: f64 = muestras
                .windows(2)
                .map(|par| (f64::from(par[1]) - f64::from(par[0])).abs())
                .sum();
            suma / (muestras.len() - 1) as f64
        };

        let mut ordenadas = muestras.to_vec();
        ordenadas.sort_unstable();
        let mitad = ordenadas.len() / 2;
        let mediana = if ordenadas.len() % 2 == 1 {
            f64::from(ordenadas[mitad])
        } else {
            (f64::from(ordenadas[mitad - 1]) + f64::from(ordenadas[mitad])) / 2.0
        };

        let score = mediana + 2.0 * jitter + f64::from(perdidas) * 80.0;
        Some(Self {
            mediana_ms: mediana,
            jitter_ms: jitter,
            perdidas,
            muestras: muestras.len(),
            score,
        })
    }
}

/// Ruta ganadora de una comparación.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RutaElegida {
    Directa,
    Relay,
}

/// Decide entre la ruta directa y el relay.
///
/// La directa gana por defecto: el relay sólo se acepta si mejora de forma
/// clara, con dos márgenes a la vez. Así una diferencia de dos milisegundos por
/// jitter no hace que el jugador acabe pasando por un servidor de Valve sin
/// ganar nada.
pub fn select_best_route(directa: &RouteScore, relay: &RouteScore) -> RutaElegida {
    let gana_relay = relay.score + 15.0 <= directa.score && relay.score <= directa.score * 0.88;
    if gana_relay {
        RutaElegida::Relay
    } else {
        RutaElegida::Directa
    }
}

/// Texto en español del estado de disponibilidad de SDR.
fn texto_disponibilidad(valor: i32) -> &'static str {
    match valor {
        100 => t!("ready"),
        3 => t!("connecting to the relay network…"),
        2 => t!("waiting for its turn…"),
        1 => t!("not started"),
        -10 => t!("retrying…"),
        -100 => t!("previously available"),
        -101 => t!("unavailable"),
        -102 => t!("cannot try"),
        _ => t!("unknown"),
    }
}

/// POP de Valve (`iad`, `lax`…) a partir del entero que devuelve la API.
fn pop_legible(pop: u32) -> Option<String> {
    if pop == 0 {
        return None;
    }
    let limpio: String = pop
        .to_le_bytes()
        .iter()
        .take_while(|b| **b != 0)
        .filter(|b| b.is_ascii_alphanumeric())
        .map(|b| *b as char)
        .collect();
    if limpio.is_empty() {
        None
    } else {
        Some(limpio)
    }
}

// ============================================================================
// Sonda de latencia
// ============================================================================

/// Una ronda de [`SONDAS`] PING a una conexión concreta.
///
/// Las sondas se mandan de una en una cada [`SONDA_SEPARACION`]; la primera se
/// descarta porque justo después de conectar todavía se está negociando la ruta
/// y su RTT no representa nada.
pub struct SondaRtt {
    /// Conexión medida.
    pub handle: sys::HSteamNetConnection,
    /// Puerto virtual de esa conexión.
    pub vport: i32,
    /// RTT de cada sonda, por número de sonda (`None` = perdida).
    resultados: Vec<Option<u32>>,
    /// Sondas enviadas y aún sin respuesta: (índice, token, instante).
    pendientes: Vec<(usize, u64, Instant)>,
    /// Cuántas sondas se han enviado ya.
    enviadas: usize,
    /// Cuándo toca enviar la siguiente.
    proxima: Instant,
    /// Momento en que se dejan de esperar respuestas.
    limite: Instant,
}

impl SondaRtt {
    /// Prepara una ronda nueva que empieza en `ahora`.
    pub fn nueva(handle: sys::HSteamNetConnection, vport: i32, ahora: Instant) -> Self {
        let total = SONDA_SEPARACION * (SONDAS as u32 - 1) + SONDA_MARGEN;
        Self {
            handle,
            vport,
            resultados: vec![None; SONDAS],
            pendientes: Vec::with_capacity(SONDAS),
            enviadas: 0,
            proxima: ahora,
            limite: ahora + total,
        }
    }

    /// Token de la siguiente sonda que toca enviar, si ya toca.
    pub fn siguiente(&mut self, ahora: Instant) -> Option<u64> {
        if self.enviadas >= SONDAS || ahora < self.proxima {
            return None;
        }
        let indice = self.enviadas;
        let token = TOKEN_SONDA | indice as u64;
        self.pendientes.push((indice, token, ahora));
        self.enviadas += 1;
        self.proxima = ahora + SONDA_SEPARACION;
        Some(token)
    }

    /// Anota la respuesta de una sonda. `false` si el token no era de esta ronda.
    pub fn responder(&mut self, token: u64, ahora: Instant) -> bool {
        let Some(posicion) = self
            .pendientes
            .iter()
            .position(|(_, suyo, _)| *suyo == token)
        else {
            return false;
        };
        let (indice, _, enviado) = self.pendientes.remove(posicion);
        let rtt = ahora
            .duration_since(enviado)
            .as_millis()
            .min(u128::from(u32::MAX)) as u32;
        self.resultados[indice] = Some(rtt);
        true
    }

    /// ¿Ya hay veredicto (todas respondidas o se agotó el margen)?
    pub fn terminada(&self, ahora: Instant) -> bool {
        if self.enviadas < SONDAS {
            return false;
        }
        self.pendientes.is_empty() || ahora >= self.limite
    }

    /// Puntuación de la ronda, descartando la primera muestra.
    pub fn resultado(&self) -> Option<RouteScore> {
        let muestras: Vec<u32> = self.resultados.iter().skip(1).flatten().copied().collect();
        let perdidas = self
            .resultados
            .iter()
            .skip(1)
            .filter(|r| r.is_none())
            .count() as u32;
        RouteScore::calcular(&muestras, perdidas)
    }
}

// ============================================================================
// Callback de conexiones
// ============================================================================

/// Cambio de estado de una conexión, tal cual lo entrega Steam.
///
/// El crate `steamworks` traduce este callback a un tipo con los campos
/// privados, y justo los flags de ruta (`m_nFlags`) no los expone. Como el
/// despacho es manual y va por identificador, se registra este tipo propio con
/// el mismo identificador para recibir la estructura nativa completa.
pub struct CambioConexion(pub sys::SteamNetConnectionStatusChangedCallback_t);

// SAFETY: la estructura nativa sólo contiene enteros, enumerados y texto en
// línea (sin punteros), así que se puede mover entre hilos sin más.
unsafe impl Send for CambioConexion {}

impl CambioConexion {
    /// Copia de la información de la conexión.
    ///
    /// La estructura nativa viene empaquetada (`#[repr(packed)]`), así que no
    /// se puede tomar una referencia a sus campos: se copia con `read_unaligned`.
    fn info(&self) -> sys::SteamNetConnectionInfo_t {
        // SAFETY: `m_info` es un campo válido y la copia se hace sin alinear.
        unsafe { std::ptr::addr_of!(self.0.m_info).read_unaligned() }
    }

    /// SteamID del otro extremo, si la identidad es de Steam.
    fn peer(&self) -> Option<u64> {
        let info = self.info();
        // `SteamNetworkingIdentity` también va empaquetada: se leen sus campos
        // por puntero para no crear referencias desalineadas.
        let ident = &raw const info.m_identityRemote;
        let tipo: sys::ESteamNetworkingIdentityType =
            // SAFETY: puntero válido al campo de una copia local.
            unsafe { std::ptr::addr_of!((*ident).m_eType).read_unaligned() };
        if tipo != sys::ESteamNetworkingIdentityType::k_ESteamNetworkingIdentityType_SteamID {
            return None;
        }
        // SAFETY: igual que arriba; la unión contiene el SteamID de 64 bits.
        let valor =
            unsafe { std::ptr::addr_of!((*ident).__bindgen_anon_1.m_steamID64).read_unaligned() };
        if valor == 0 {
            None
        } else {
            Some(valor)
        }
    }
}

unsafe impl Callback for CambioConexion {
    const ID: i32 = <steamworks::networking_types::NetConnectionStatusChanged as Callback>::ID;

    unsafe fn from_raw(raw: *mut std::ffi::c_void) -> Self {
        Self(
            raw.cast::<sys::SteamNetConnectionStatusChangedCallback_t>()
                .read_unaligned(),
        )
    }
}

// ============================================================================
// Conexiones y peers
// ============================================================================

/// Una conexión SDR viva.
struct Conexion {
    handle: sys::HSteamNetConnection,
    /// `ESteamNetworkingConnectionState` como entero (la API usa negativos).
    estado: i32,
    /// `true` si los datos van por un relay de Valve.
    relay: bool,
    /// Extremo remoto: IP y puerto UDP del peer (o del relay).
    extremo: Option<(Ipv4Addr, u16)>,
    /// POP del relay que se está usando, si lo hay.
    pop: Option<String>,
    ping_ms: Option<u32>,
    ping_enviado: Option<(u64, Instant)>,
}

impl Conexion {
    fn nueva(handle: sys::HSteamNetConnection, estado: i32, relay: bool) -> Self {
        Self {
            handle,
            estado,
            relay,
            extremo: None,
            pop: None,
            ping_ms: None,
            ping_enviado: None,
        }
    }
}

/// Paso actual de la elección de ruta de un invitado.
enum Paso {
    /// Esperando a que la conexión inicial llegue a «conectada».
    Conectando { vport: i32, desde: Instant },
    /// Midiendo con PING la ruta que ya está conectada.
    Midiendo(SondaRtt),
    /// La ruta actual está medida: abriendo la alternativa.
    AbriendoOtro {
        actual: RouteScore,
        vport_actual: i32,
        desde: Instant,
    },
    /// Midiendo la alternativa abierta.
    MidiendoOtro {
        sonda: SondaRtt,
        actual: RouteScore,
        vport_actual: i32,
    },
}

/// Elección de ruta en curso.
struct Seleccion {
    modo: ModoRuta,
    paso: Paso,
}

/// Un paquete que no cabía en el búfer de Steam y espera su turno.
struct Envio {
    datos: Vec<u8>,
    /// `true` si es datos del túnel (fiable); los PING van sueltos y no se
    /// encolan para no falsear su RTT.
    fiable: bool,
}

/// Todo lo que el hilo de Steam sabe de un peer.
#[derive(Default)]
struct PeerSdr {
    /// Conexiones vivas, indexadas por puerto virtual.
    conexiones: HashMap<i32, Conexion>,
    /// Puerto virtual por el que salen los datos de la aplicación.
    activa: Option<i32>,
    /// Elección de ruta en curso (sólo en el invitado).
    seleccion: Option<Seleccion>,
    /// Conexiones que hay que cerrar al final del ciclo.
    cerrar: Vec<i32>,
    /// Paquetes que hay que enviar al final del ciclo (sondas).
    salientes: Vec<(sys::HSteamNetConnection, Vec<u8>)>,
    /// Conexión que hay que abrir al final del ciclo.
    abrir: Option<i32>,
    /// Aviso de cambio de ruta para la ventana: (vport, motivo).
    aviso_ruta: Option<(Option<i32>, String)>,
    /// Última foto publicada, para no repetir el mismo aviso.
    ultima: Option<EstadoP2P>,
}

impl PeerSdr {
    /// Conexión activa, si la hay.
    fn activa(&self) -> Option<&Conexion> {
        self.conexiones.get(&self.activa?)
    }

    /// Pide el cambio de ruta que verá la ventana.
    fn avisar_ruta(&mut self, vport: Option<i32>, motivo: String) {
        self.aviso_ruta = Some((vport, motivo));
    }

    /// Avanza la elección de ruta. Deja en `salientes`, `cerrar` y `abrir` lo
    /// que el transporte tiene que hacer fuera de este préstamo.
    ///
    /// Un paso que ya está esperando algo (conexión, sondas) termina el turno
    /// con `break`; uno que acaba de cumplirse encadena el siguiente con
    /// `continue`; y cuando hay veredicto se guarda el resultado y se `return`.
    fn avanzar(&mut self, ahora: Instant) {
        let Some(mut seleccion) = self.seleccion.take() else {
            return;
        };

        loop {
            match seleccion.paso {
                Paso::Conectando { vport, desde } => match self.conexiones.get(&vport) {
                    Some(conexion) if conexion.estado == CONECTADO => {
                        if seleccion.modo == ModoRuta::Inteligente {
                            emit!("[SmartRoute] Measuring the route on vport {vport}…");
                            seleccion.paso =
                                Paso::Midiendo(SondaRtt::nueva(conexion.handle, vport, ahora));
                            continue;
                        }
                        self.activa = Some(vport);
                        self.avisar_ruta(
                            Some(vport),
                            tf!("Route locked: {}", seleccion.modo.etiqueta()),
                        );
                        return;
                    }
                    Some(conexion)
                        if conexion.estado == CERRADO_POR_PEER
                            || conexion.estado == PROBLEMA_LOCAL =>
                    {
                        emit_err!("[Route] Steam could not open the vport {vport} connection.");
                        self.avisar_ruta(None, t!("Could not open the connection").to_string());
                        return;
                    }
                    _ if ahora.duration_since(desde) > ESPERA_CONEXION => {
                        emit_err!(
                            "[Route] The vport {vport} connection did not respond within {} s.",
                            ESPERA_CONEXION.as_secs()
                        );
                        self.avisar_ruta(None, t!("The connection did not respond").to_string());
                        return;
                    }
                    _ => {
                        seleccion.paso = Paso::Conectando { vport, desde };
                        break;
                    }
                },

                Paso::Midiendo(mut sonda) => {
                    while let Some(token) = sonda.siguiente(ahora) {
                        self.salientes.push((
                            sonda.handle,
                            crate::encode_packet(
                                crate::CONN_CONTROL,
                                crate::ACTION_PING,
                                &token.to_le_bytes(),
                            ),
                        ));
                    }
                    if !sonda.terminada(ahora) {
                        seleccion.paso = Paso::Midiendo(sonda);
                        break;
                    }
                    let Some(actual) = sonda.resultado() else {
                        emit_err!(
                            "[SmartRoute] vport {} did not answer any probe.",
                            sonda.vport
                        );
                        self.avisar_ruta(None, t!("The probes got no answer").into());
                        return;
                    };
                    let Some(es_relay) = self
                        .conexiones
                        .get(&sonda.vport)
                        .map(|conexion| conexion.relay)
                    else {
                        emit_err!("[SmartRoute] The measured connection closed.");
                        return;
                    };
                    // Si la que debería ir directa ya va por relay, comparar
                    // con el vport 1 daría lo mismo: se ahorra la espera.
                    if sonda.vport == VPORT_DIRECTO && es_relay {
                        emit!(
                            "[SmartRoute] The direct route is already going through the SDR relay (median {:.0} ms): skipping the comparison with vport 1.",
                            actual.mediana_ms
                        );
                        self.activa = Some(VPORT_DIRECTO);
                        self.avisar_ruta(
                            Some(VPORT_DIRECTO),
                            t!("Steam already chose the relay on its own").to_string(),
                        );
                        return;
                    }
                    let otro = if sonda.vport == VPORT_DIRECTO {
                        VPORT_RELAY
                    } else {
                        VPORT_DIRECTO
                    };
                    emit!(
                        "[SmartRoute] Vport {}: median {:.0} ms, jitter {:.1} ms, score {:.1}. Opening vport {otro} to compare…",
                        sonda.vport,
                        actual.mediana_ms,
                        actual.jitter_ms,
                        actual.score
                    );
                    self.abrir = Some(otro);
                    seleccion.paso = Paso::AbriendoOtro {
                        actual,
                        vport_actual: sonda.vport,
                        desde: ahora,
                    };
                    continue;
                }

                Paso::AbriendoOtro {
                    actual,
                    vport_actual,
                    desde,
                } => {
                    let otro = if vport_actual == VPORT_DIRECTO {
                        VPORT_RELAY
                    } else {
                        VPORT_DIRECTO
                    };
                    match self.conexiones.get(&otro) {
                        Some(conexion) if conexion.estado == CONECTADO => {
                            let handle = conexion.handle;
                            emit!("[SmartRoute] Measuring the route on vport {otro}…");
                            seleccion.paso = Paso::MidiendoOtro {
                                sonda: SondaRtt::nueva(handle, otro, ahora),
                                actual,
                                vport_actual,
                            };
                            continue;
                        }
                        Some(conexion)
                            if conexion.estado == CERRADO_POR_PEER
                                || conexion.estado == PROBLEMA_LOCAL =>
                        {
                            emit!(
                                "[SmartRoute] Could not open vport {otro}; keeping vport {vport_actual}."
                            );
                            self.activa = Some(vport_actual);
                            self.avisar_ruta(
                                Some(vport_actual),
                                t!("The alternative route could not be opened").to_string(),
                            );
                            return;
                        }
                        _ if ahora.duration_since(desde) > ESPERA_CONEXION => {
                            emit!(
                                "[SmartRoute] vport {otro} did not connect within {} s; keeping vport {vport_actual}.",
                                ESPERA_CONEXION.as_secs()
                            );
                            self.activa = Some(vport_actual);
                            self.avisar_ruta(
                                Some(vport_actual),
                                t!("The alternative route took too long").to_string(),
                            );
                            return;
                        }
                        _ => {
                            seleccion.paso = Paso::AbriendoOtro {
                                actual,
                                vport_actual,
                                desde,
                            };
                            break;
                        }
                    }
                }

                Paso::MidiendoOtro {
                    mut sonda,
                    actual,
                    vport_actual,
                } => {
                    while let Some(token) = sonda.siguiente(ahora) {
                        self.salientes.push((
                            sonda.handle,
                            crate::encode_packet(
                                crate::CONN_CONTROL,
                                crate::ACTION_PING,
                                &token.to_le_bytes(),
                            ),
                        ));
                    }
                    if !sonda.terminada(ahora) {
                        seleccion.paso = Paso::MidiendoOtro {
                            sonda,
                            actual,
                            vport_actual,
                        };
                        break;
                    }
                    let Some(otro) = sonda.resultado() else {
                        emit!(
                            "[SmartRoute] vport {} did not answer; keeping vport {vport_actual}.",
                            sonda.vport
                        );
                        self.activa = Some(vport_actual);
                        self.avisar_ruta(
                            Some(vport_actual),
                            t!("The alternative route did not respond").to_string(),
                        );
                        return;
                    };
                    self.decidir(vport_actual, actual, otro);
                    return;
                }
            }
        }

        self.seleccion = Some(seleccion);
    }

    /// Compara las dos mediciones, aplica la ganadora y cierra la perdedora.
    fn decidir(&mut self, vport_actual: i32, actual: RouteScore, otro: RouteScore) {
        let (directa, relay) = if vport_actual == VPORT_DIRECTO {
            (actual, otro)
        } else {
            (otro, actual)
        };
        let ganadora = select_best_route(&directa, &relay);
        emit!(
            "[SmartRoute] Direct (median {:.0} ms, jitter {:.1} ms, score {:.1}) vs SDR relay (median {:.0} ms, jitter {:.1} ms, score {:.1}) -> Winner: {}",
            directa.mediana_ms,
            directa.jitter_ms,
            directa.score,
            relay.mediana_ms,
            relay.jitter_ms,
            relay.score,
            match ganadora {
                RutaElegida::Directa => t!("Direct"),
                RutaElegida::Relay => t!("SDR relay"),
            }
        );

        let ganador = match ganadora {
            RutaElegida::Directa => VPORT_DIRECTO,
            RutaElegida::Relay => VPORT_RELAY,
        };
        let perdedor = if ganador == VPORT_DIRECTO {
            VPORT_RELAY
        } else {
            VPORT_DIRECTO
        };

        self.cerrar.push(perdedor);
        self.activa = Some(ganador);
        self.avisar_ruta(
            Some(ganador),
            match ganadora {
                RutaElegida::Directa => t!("SmartRoute chose the direct route"),
                RutaElegida::Relay => t!("SmartRoute chose the SDR relay"),
            }
            .to_string(),
        );
    }

    /// Primer PONG que llega de una sonda de esta ronda.
    fn responder_sonda(&mut self, handle: sys::HSteamNetConnection, token: u64, ahora: Instant) {
        let Some(seleccion) = self.seleccion.as_mut() else {
            return;
        };
        match &mut seleccion.paso {
            Paso::Midiendo(sonda) | Paso::MidiendoOtro { sonda, .. } if sonda.handle == handle => {
                sonda.responder(token, ahora);
            }
            _ => {}
        }
    }
}

// ============================================================================
// Transporte
// ============================================================================

/// Dueño de las conexiones SDR. Vive en el hilo de Steam.
struct Transporte {
    sockets: *mut sys::ISteamNetworkingSockets,
    utils: *mut sys::ISteamNetworkingUtils,
    evt_tx: mpsc::UnboundedSender<SteamEvent>,
    /// Nuestra cuenta, para no conectar con nosotros mismos.
    me: SteamId,
    /// Escuchas del Host, indexadas por handle y con su puerto virtual.
    escuchas: HashMap<sys::HSteamListenSocket, i32>,
    /// Peers con conexión abierta.
    peers: HashMap<u64, PeerSdr>,
    /// Peer al que llamamos, si somos el invitado.
    invitado: Option<u64>,
    /// Modo de ruta pedido por la ventana.
    modo: ModoRuta,
    /// Peers bloqueados: se rechaza cualquier conexión entrante suya.
    bloqueados: HashSet<u64>,
    /// La ventana pidió abrir las escuchas (aunque aún no hubiera sockets).
    escucha_pedida: bool,
    /// Paquetes que no cabían en el búfer de Steam, por handle y en orden.
    reintentos: HashMap<sys::HSteamNetConnection, VecDeque<Envio>>,
    /// Último texto de estado de la red de relays, para no repetirlo.
    relay_texto: String,
    ultimo_estado: Instant,
    ultimo_ping: Instant,
    ultimo_relay: Instant,
    /// Evita repetir el aviso de un envío fallido en cada paquete.
    ultimo_error_envio: Instant,
    /// Evita repetir en cada ciclo que hay paquetes esperando búfer.
    ultimo_aviso_cola: Instant,
}

impl Transporte {
    fn nuevo(evt_tx: mpsc::UnboundedSender<SteamEvent>, me: SteamId) -> Self {
        // SAFETY: las dos interfaces son singletons que Steam inicializa con el
        // GameServer; mientras el GameServer viva, los punteros son válidos.
        let sockets = unsafe { sys::SteamAPI_SteamGameServerNetworkingSockets_SteamAPI_v012() };
        let utils = unsafe { sys::SteamAPI_SteamNetworkingUtils_SteamAPI_v004() };
        let ahora = Instant::now();
        Self {
            sockets,
            utils,
            evt_tx,
            me,
            escuchas: HashMap::new(),
            peers: HashMap::new(),
            invitado: None,
            modo: ModoRuta::default(),
            bloqueados: HashSet::new(),
            escucha_pedida: false,
            reintentos: HashMap::new(),
            relay_texto: String::new(),
            ultimo_estado: ahora - ESTADO_INTERVALO,
            ultimo_ping: ahora,
            ultimo_relay: ahora - RELAY_INTERVALO,
            ultimo_error_envio: ahora - Duration::from_secs(10),
            ultimo_aviso_cola: ahora - Duration::from_secs(10),
        }
    }

    // --- Ajustes de la red ------------------------------------------------

    /// Deja lista la red de relays y la autenticación de conexiones.
    fn preparar_red(&mut self) {
        if self.sockets.is_null() {
            emit_err!("[Steam] The sockets interface is not available.");
            return;
        }

        // Sin esto, Steam exige un ticket de autenticación a cada peer y las
        // conexiones entre dos GameServer anónimos se quedan en «conectando».
        let permitido = unsafe {
            sys::SteamAPI_ISteamNetworkingUtils_SetGlobalConfigValueInt32(
                self.utils,
                sys::ESteamNetworkingConfigValue::k_ESteamNetworkingConfig_IP_AllowWithoutAuth,
                1,
            )
        };
        if !permitido {
            emit_err!("[Steam] Could not allow unauthenticated traffic.");
        }

        // Búferes y ritmo por conexión. Con los 512 KiB por defecto, cargar
        // chunks hace que Steam rechace paquetes y el túnel pierda datos (ver
        // BUFFER_ENVIO_MIN); con los 256 KiB/s por defecto, el mundo carga a
        // velocidad de llamada (ver RITMO_ENVIO).
        let ritmo = ritmo_envio();
        for (clave, valor) in [
            (
                sys::ESteamNetworkingConfigValue::k_ESteamNetworkingConfig_SendBufferSize,
                buffer_envio(ritmo),
            ),
            (
                sys::ESteamNetworkingConfigValue::k_ESteamNetworkingConfig_RecvBufferSize,
                buffer_recepcion(ritmo),
            ),
            (
                sys::ESteamNetworkingConfigValue::k_ESteamNetworkingConfig_SendRateMin,
                ritmo,
            ),
            (
                sys::ESteamNetworkingConfigValue::k_ESteamNetworkingConfig_SendRateMax,
                ritmo,
            ),
        ] {
            let aplicado = unsafe {
                sys::SteamAPI_ISteamNetworkingUtils_SetGlobalConfigValueInt32(
                    self.utils, clave, valor,
                )
            };
            if !aplicado {
                emit_err!("[Steam] Could not enlarge a network buffer ({clave:?}).");
            }
        }
        emit!(
            "[Steam] Send rate: {:.0} MiB/s per connection.",
            ritmo as f64 / (1024.0 * 1024.0)
        );

        unsafe { sys::SteamAPI_ISteamNetworkingUtils_InitRelayNetworkAccess(self.utils) };
        let mut detalles: sys::SteamRelayNetworkStatus_t = unsafe { std::mem::zeroed() };
        let estado = unsafe {
            sys::SteamAPI_ISteamNetworkingUtils_GetRelayNetworkStatus(self.utils, &mut detalles)
        };
        emit!(
            "[Steam] Relay network (SDR): {}",
            texto_disponibilidad(estado as i32)
        );

        let auth =
            unsafe { sys::SteamAPI_ISteamNetworkingSockets_InitAuthentication(self.sockets) };
        emit!(
            "[Steam] Connection authentication: {}",
            texto_disponibilidad(auth as i32)
        );
    }

    /// Pregunta cada pocos segundos por la red de relays y avisa sólo si cambia.
    fn refrescar_relay(&mut self) {
        let mut detalles: sys::SteamRelayNetworkStatus_t = unsafe { std::mem::zeroed() };
        let estado = unsafe {
            sys::SteamAPI_ISteamNetworkingUtils_GetRelayNetworkStatus(self.utils, &mut detalles)
        };
        let texto = texto_disponibilidad(estado as i32).to_string();
        if texto != self.relay_texto {
            emit!("[Steam] Relay network (SDR): {texto}");
            self.relay_texto = texto;
        }
    }

    // --- Escuchas del Host ------------------------------------------------

    /// Abre los dos puertos virtuales del Host (directo y relay).
    ///
    /// Es idempotente: si ya estaban abiertos no hace nada.
    fn abrir_escuchas(&mut self) {
        self.escucha_pedida = true;
        if self.sockets.is_null() {
            // Todavía no hay interfaz; `atender` lo reintentará.
            return;
        }
        if !self.escuchas.is_empty() {
            return;
        }
        for (vport, ice) in [(VPORT_DIRECTO, 3), (VPORT_RELAY, 0)] {
            let opcion: sys::SteamNetworkingConfigValue_t =
                NetworkingConfigEntry::new_int32(NetworkingConfigValue::P2PTransportICEEnable, ice)
                    .into();
            let handle = unsafe {
                sys::SteamAPI_ISteamNetworkingSockets_CreateListenSocketP2P(
                    self.sockets,
                    vport,
                    1,
                    &opcion,
                )
            };
            if handle == sys::k_HSteamListenSocket_Invalid {
                emit_err!("[Host] Could not open Steam virtual port {vport}.");
                continue;
            }
            self.escuchas.insert(handle, vport);
            emit!(
                "[Host] Virtual port {vport} open ({}).",
                if vport == VPORT_RELAY {
                    t!("SDR relay only")
                } else {
                    t!("prefers the direct route")
                }
            );
        }
    }

    // --- Conexiones -------------------------------------------------------

    /// Abre una conexión con `peer` en el puerto virtual indicado.
    fn conectar_vport(&mut self, id: u64, vport: i32) {
        if self
            .peers
            .get(&id)
            .is_some_and(|peer| peer.conexiones.contains_key(&vport))
        {
            return;
        }

        let mut opciones = Vec::new();
        match vport {
            VPORT_RELAY => opciones.push(NetworkingConfigEntry::new_int32(
                NetworkingConfigValue::P2PTransportICEEnable,
                0,
            )),
            _ => {
                opciones.push(NetworkingConfigEntry::new_int32(
                    NetworkingConfigValue::P2PTransportICEEnable,
                    3,
                ));
                // «Solo Directo»: el relay queda tan penalizado que Steam sólo
                // lo usará si no hay ninguna ruta directa posible.
                if self.modo == ModoRuta::SoloDirecto {
                    opciones.push(NetworkingConfigEntry::new_int32(
                        NetworkingConfigValue::P2PTransportSDRPenalty,
                        100_000,
                    ));
                }
            }
        }
        let opciones: Vec<sys::SteamNetworkingConfigValue_t> =
            opciones.into_iter().map(Into::into).collect();

        let mut identidad: sys::SteamNetworkingIdentity = unsafe { std::mem::zeroed() };
        unsafe {
            sys::SteamAPI_SteamNetworkingIdentity_SetSteamID64(&mut identidad, id);
        }

        let handle = unsafe {
            sys::SteamAPI_ISteamNetworkingSockets_ConnectP2P(
                self.sockets,
                &identidad,
                vport,
                opciones.len() as i32,
                opciones.as_ptr(),
            )
        };
        if handle == sys::k_HSteamNetConnection_Invalid {
            emit_err!(
                "[Route] Steam rejected the connection to {} on vport {vport}.",
                crate::encode_short_code(id)
            );
            return;
        }

        emit!(
            "[Route] Connecting to {} on vport {vport} ({})…",
            crate::encode_short_code(id),
            if vport == VPORT_RELAY {
                t!("SDR relay")
            } else {
                t!("direct route")
            }
        );
        let peer = self.peers.entry(id).or_default();
        peer.conexiones
            .insert(vport, Conexion::nueva(handle, CONECTANDO, false));
    }

    /// Cierra una conexión concreta de un peer.
    fn cerrar_vport(&mut self, id: u64, vport: i32) {
        let cerrada = self
            .peers
            .get_mut(&id)
            .and_then(|peer| peer.conexiones.remove(&vport));
        if let Some(conexion) = cerrada {
            self.cerrar_handle(conexion.handle);
        }
        if let Some(peer) = self.peers.get_mut(&id) {
            if peer.activa == Some(vport) {
                peer.activa = None;
            }
        }
    }

    /// Cierra todas las conexiones de un peer (expulsión, bloqueo o salida).
    fn cerrar_peer(&mut self, id: u64, motivo: i32) {
        if let Some(peer) = self.peers.remove(&id) {
            for conexion in peer.conexiones.into_values() {
                self.cerrar_handle_con(conexion.handle, motivo);
            }
        }
    }

    /// Cierra un handle en Steam, sin esperar a vaciar la cola.
    fn cerrar_handle(&self, handle: sys::HSteamNetConnection) {
        self.cerrar_handle_con(handle, 0);
    }

    /// Cierra un handle con un motivo propio, que el otro extremo recibe en
    /// `m_eEndReason` y puede traducir.
    fn cerrar_handle_con(&self, handle: sys::HSteamNetConnection, motivo: i32) {
        unsafe {
            sys::SteamAPI_ISteamNetworkingSockets_CloseConnection(
                self.sockets,
                handle,
                motivo,
                std::ptr::null(),
                false,
            );
        }
    }

    // --- Envío ------------------------------------------------------------

    /// Envía un paquete de la aplicación por la ruta activa del peer.
    fn enviar_app(&mut self, id: u64, data: &[u8]) {
        let handle = self
            .peers
            .get(&id)
            .and_then(|peer| peer.activa().map(|conexion| conexion.handle));
        if let Some(handle) = handle {
            self.enviar_crudo(handle, data, true);
        }
    }

    /// Envía bytes a una conexión concreta.
    ///
    /// Si el búfer de Steam está lleno (pasa con ráfagas de chunks), el
    /// paquete no se pierde: se encola y se reintenta en el siguiente ciclo del
    /// hilo. Perder un paquete fiable rompería el flujo TCP que va por dentro.
    fn enviar_crudo(&mut self, handle: sys::HSteamNetConnection, data: &[u8], fiable: bool) {
        if fiable {
            // Con algo pendiente, todo va detrás para no adelantarlo.
            if self.reintentos.contains_key(&handle) {
                self.encolar(handle, data, true);
                return;
            }
            match self.enviar_ahora(handle, data, true) {
                c if c == sys::EResult::k_EResultOK as i32 => {}
                c if c == sys::EResult::k_EResultLimitExceeded as i32 => {
                    self.encolar(handle, data, true);
                }
                // La conexión ya no existe: no hay nada que reintentar.
                c if c == sys::EResult::k_EResultNoConnection as i32 => {
                    self.reintentos.remove(&handle);
                }
                c => self.avisar_envio(data.len(), c),
            }
            return;
        }

        // Los PING y las sondas no se encolan: si no caben, se descartan (es
        // lo normal en una ruta ocupada) y no deben esperar detrás de datos.
        let codigo = self.enviar_ahora(handle, data, false);
        if codigo != sys::EResult::k_EResultOK as i32
            && codigo != sys::EResult::k_EResultLimitExceeded as i32
        {
            self.avisar_envio(data.len(), codigo);
        }
    }

    /// `SendMessageToConnection` en crudo; devuelve el `EResult` como entero.
    fn enviar_ahora(&mut self, handle: sys::HSteamNetConnection, data: &[u8], fiable: bool) -> i32 {
        let banderas = if fiable {
            // Sin `NoNagle`, Steam agrupa los mensajes fiables y cada uno puede
            // esperar ~10 ms: en un túnel eso es latencia añadida a cada paquete
            // del juego y un techo de risa al mover chunks. El túnel ya manda
            // bloques de 32 KiB, así que no hace falta agrupar nada.
            sys::k_nSteamNetworkingSend_ReliableNoNagle
        } else {
            sys::k_nSteamNetworkingSend_UnreliableNoNagle
        };
        unsafe {
            sys::SteamAPI_ISteamNetworkingSockets_SendMessageToConnection(
                self.sockets,
                handle,
                data.as_ptr().cast(),
                data.len() as u32,
                banderas,
                std::ptr::null_mut(),
            ) as i32
        }
    }

    /// Guarda un paquete para el siguiente ciclo, respetando el orden.
    fn encolar(&mut self, handle: sys::HSteamNetConnection, data: &[u8], fiable: bool) {
        let en_espera: usize = self
            .reintentos
            .get(&handle)
            .map(|cola| cola.iter().map(|e| e.datos.len()).sum())
            .unwrap_or(0);
        if en_espera + data.len() > MAX_EN_ESPERA {
            // El túnel produce más de lo que la red saca: cerrar es honesto,
            // servir un flujo a medias no.
            self.reintentos.remove(&handle);
            emit_err!(
                "[Steam] The send buffer is overwhelmed ({} MiB pending); closing the connection to avoid corrupting the tunnel.",
                en_espera / (1024 * 1024)
            );
            self.cerrar_handle(handle);
            return;
        }

        let primera_vez = !self.reintentos.contains_key(&handle);
        self.reintentos.entry(handle).or_default().push_back(Envio {
            datos: data.to_vec(),
            fiable,
        });

        if primera_vez {
            self.avisar_cola();
        }
    }

    /// Reintenta los paquetes que esperaban búfer, en orden y sin bloquear.
    fn reenviar_pendientes(&mut self) {
        let handles: Vec<sys::HSteamNetConnection> = self.reintentos.keys().copied().collect();
        for handle in handles {
            while let Some(envio) = self
                .reintentos
                .get_mut(&handle)
                .and_then(|cola| cola.pop_front())
            {
                let codigo = self.enviar_ahora(handle, &envio.datos, envio.fiable);
                if codigo == sys::EResult::k_EResultOK as i32 {
                    continue;
                }
                if codigo == sys::EResult::k_EResultNoConnection as i32 {
                    self.reintentos.remove(&handle);
                    break;
                }
                // Sigue lleno: vuelve al frente y se prueba en el próximo ciclo.
                self.reintentos.entry(handle).or_default().push_front(envio);
                break;
            }
            if self
                .reintentos
                .get(&handle)
                .is_some_and(|cola| cola.is_empty())
            {
                self.reintentos.remove(&handle);
            }
        }
    }

    /// Aviso con cuenta de lo que está esperando (como mucho cada 5 s).
    fn avisar_cola(&mut self) {
        if self.ultimo_aviso_cola.elapsed() <= Duration::from_secs(5) {
            return;
        }
        self.ultimo_aviso_cola = Instant::now();
        let paquetes: usize = self.reintentos.values().map(VecDeque::len).sum();
        let bytes: usize = self
            .reintentos
            .values()
            .flat_map(|cola| cola.iter())
            .map(|e| e.datos.len())
            .sum();
        if paquetes == 0 {
            return;
        }
        let _ = self.evt_tx.send(SteamEvent::Log(tf!(
            "Send buffer full: {paquetes} packets ({} KiB) pending.",
            bytes / 1024
        )));
    }

    fn avisar_envio(&mut self, bytes: usize, codigo: i32) {
        if self.ultimo_error_envio.elapsed() > Duration::from_secs(3) {
            self.ultimo_error_envio = Instant::now();
            let _ = self.evt_tx.send(SteamEvent::Log(tf!(
                "Steam dropped a {bytes}-byte packet (code {codigo})."
            )));
        }
    }

    // --- Recepción --------------------------------------------------------

    /// Vacía la cola de todas las conexiones vivas.
    fn recibir_todo(&mut self) {
        let mut destinos: Vec<(u64, i32, sys::HSteamNetConnection)> = Vec::new();
        for (id, peer) in &self.peers {
            for (vport, conexion) in &peer.conexiones {
                destinos.push((*id, *vport, conexion.handle));
            }
        }
        for (id, vport, handle) in destinos {
            self.recibir_de(id, vport, handle);
        }
    }

    /// Vacía la cola de una conexión y reparte los paquetes.
    fn recibir_de(&mut self, id: u64, vport: i32, handle: sys::HSteamNetConnection) {
        let mut mensajes: [*mut sys::SteamNetworkingMessage_t; 8] = [std::ptr::null_mut(); 8];
        loop {
            let cuantos = unsafe {
                sys::SteamAPI_ISteamNetworkingSockets_ReceiveMessagesOnConnection(
                    self.sockets,
                    handle,
                    mensajes.as_mut_ptr(),
                    mensajes.len() as i32,
                )
            };
            if cuantos <= 0 {
                return;
            }
            for ranura in mensajes.iter().take(cuantos as usize) {
                let puntero = *ranura;
                if puntero.is_null() {
                    continue;
                }
                // SAFETY: Steam entrega un mensaje válido por cada ranura que
                // ha escrito; hay que copiar los datos antes de liberarlo.
                let datos = unsafe {
                    let mensaje = &*puntero;
                    std::slice::from_raw_parts(
                        mensaje.m_pData.cast::<u8>(),
                        mensaje.m_cbSize.max(0) as usize,
                    )
                    .to_vec()
                };
                unsafe { sys::SteamAPI_SteamNetworkingMessage_t_Release(puntero) };
                self.procesar(id, vport, handle, &datos);
            }
            if (cuantos as usize) < mensajes.len() {
                return;
            }
        }
    }

    /// Procesa un paquete ya deserializado.
    fn procesar(&mut self, id: u64, vport: i32, handle: sys::HSteamNetConnection, datos: &[u8]) {
        if datos.len() < crate::HEADER_LEN {
            return;
        }

        match datos[4] {
            // El PING es del transporte: se responde en la misma conexión y no
            // se reenvía, así las sondas de SmartRoute miden la ruta exacta
            // sobre la que viajan y no hace falta que el peer esté autenticado.
            crate::ACTION_PING => {
                let mut eco = datos.to_vec();
                eco[4] = crate::ACTION_PONG;
                self.enviar_crudo(handle, &eco, false);
            }
            crate::ACTION_PONG => {
                let payload = &datos[crate::HEADER_LEN..];
                if payload.len() < 8 {
                    return;
                }
                let Ok(bytes) = payload[..8].try_into() else {
                    return;
                };
                let token = u64::from_le_bytes(bytes);
                let ahora = Instant::now();
                if token & TOKEN_SONDA != 0 {
                    if let Some(peer) = self.peers.get_mut(&id) {
                        peer.responder_sonda(handle, token, ahora);
                    }
                } else if let Some((_, conexion)) = self.ubicar_mut(handle) {
                    if let Some((suyo, cuando)) = conexion.ping_enviado {
                        if suyo == token {
                            conexion.ping_enviado = None;
                            conexion.ping_ms = Some(
                                ahora
                                    .duration_since(cuando)
                                    .as_millis()
                                    .min(u128::from(u32::MAX))
                                    as u32,
                            );
                        }
                    }
                }
            }
            _ => {
                // Tráfico de la aplicación: esta conexión pasa a ser la activa
                // del peer. En el Host es lo que decide por dónde responder.
                if let Some(peer) = self.peers.get_mut(&id) {
                    if peer.activa != Some(vport) {
                        peer.activa = Some(vport);
                    }
                }
                let _ = self.evt_tx.send(SteamEvent::P2P {
                    peer: SteamId::from_raw(id),
                    data: datos.to_vec(),
                });
            }
        }
    }

    // --- Utilidades de búsqueda -------------------------------------------

    /// Busca la conexión de un handle.
    fn ubicar(&self, handle: sys::HSteamNetConnection) -> Option<(u64, i32)> {
        for (id, peer) in &self.peers {
            for (vport, conexion) in &peer.conexiones {
                if conexion.handle == handle {
                    return Some((*id, *vport));
                }
            }
        }
        None
    }

    /// Busca la conexión de un handle, mutable.
    fn ubicar_mut(&mut self, handle: sys::HSteamNetConnection) -> Option<(u64, &mut Conexion)> {
        for (id, peer) in self.peers.iter_mut() {
            for conexion in peer.conexiones.values_mut() {
                if conexion.handle == handle {
                    return Some((*id, conexion));
                }
            }
        }
        None
    }

    // --- Callbacks de conexión --------------------------------------------

    /// Aplica los cambios de estado que dejó el callback.
    fn procesar_cambios(&mut self, cambios: Vec<CambioConexion>) {
        for cambio in cambios {
            let info = cambio.info();
            let handle = cambio.0.m_hConn;
            let estado = info.m_eState as i32;
            let peer = cambio.peer();

            // Conexión entrante nueva: hay que aceptarla.
            if estado == CONECTANDO {
                if let Some(&vport) = self.escuchas.get(&info.m_hListenSocket) {
                    let Some(peer) = peer else {
                        self.cerrar_handle(handle);
                        continue;
                    };
                    if peer == self.me.raw() || self.bloqueados.contains(&peer) {
                        self.cerrar_handle(handle);
                        continue;
                    }
                    let resultado = unsafe {
                        sys::SteamAPI_ISteamNetworkingSockets_AcceptConnection(self.sockets, handle)
                    };
                    if resultado as i32 != sys::EResult::k_EResultOK as i32 {
                        emit_err!(
                            "[Route] Could not accept the connection from {} (code {}).",
                            crate::encode_short_code(peer),
                            resultado as i32
                        );
                        continue;
                    }
                    emit!(
                        "[Route] Incoming connection from {} on vport {vport}.",
                        crate::encode_short_code(peer)
                    );
                    // Si ya había una conexión en ese vport (reconexión), la
                    // vieja se cierra: la nueva es la buena.
                    let vieja = self
                        .peers
                        .entry(peer)
                        .or_default()
                        .conexiones
                        .insert(vport, Conexion::nueva(handle, CONECTANDO, false));
                    if let Some(vieja) = vieja {
                        self.cerrar_handle(vieja.handle);
                    }
                    continue;
                }
            }

            match estado {
                CONECTADO | CONECTANDO => {
                    if let Some((_, conexion)) = self.ubicar_mut(handle) {
                        conexion.estado = estado;
                    }
                }
                CERRADO_POR_PEER | PROBLEMA_LOCAL => {
                    let Some((peer_id, vport)) = self.ubicar(handle) else {
                        self.cerrar_handle(handle);
                        continue;
                    };
                    let era_activa = self
                        .peers
                        .get(&peer_id)
                        .is_some_and(|peer| peer.activa == Some(vport));
                    if let Some(peer) = self.peers.get_mut(&peer_id) {
                        peer.conexiones.remove(&vport);
                        if era_activa {
                            peer.activa = None;
                            let texto = match info.m_eEndReason {
                                MOTIVO_EXPULSADO => TEXTO_EXPULSADO.to_string(),
                                MOTIVO_BLOQUEADO => TEXTO_BLOQUEADO.to_string(),
                                _ => tf!("Lost the connection on vport {vport}"),
                            };
                            peer.avisar_ruta(None, texto);
                        }
                    }
                    self.cerrar_handle(handle);
                    emit!(
                        "[Route] Connection to {} closed (vport {vport}, {}).",
                        crate::encode_short_code(peer_id),
                        motivo_legible(info.m_eEndReason)
                    );
                    self.atender_peer(peer_id);
                }
                _ => {
                    if let Some((_, conexion)) = self.ubicar_mut(handle) {
                        conexion.estado = estado;
                    }
                }
            }
        }
    }

    // --- Comandos ---------------------------------------------------------

    /// Ejecuta una orden de la ventana o del mundo asíncrono.
    fn ejecutar(&mut self, cmd: SteamCmd) {
        match cmd {
            SteamCmd::Send { peer, data } => self.enviar_app(peer.raw(), &data),
            SteamCmd::CerrarSesion { peer, bloquear } => {
                if bloquear {
                    self.bloqueados.insert(peer.raw());
                }
                let motivo = if bloquear {
                    MOTIVO_BLOQUEADO
                } else {
                    MOTIVO_EXPULSADO
                };
                self.cerrar_peer(peer.raw(), motivo);
            }
            SteamCmd::Conectar { peer, modo } => {
                self.invitado = Some(peer.raw());
                self.modo = modo;
                self.reiniciar(peer.raw(), modo);
            }
            SteamCmd::FijarModo(modo) => {
                self.modo = modo;
                if let Some(id) = self.invitado {
                    self.reiniciar(id, modo);
                }
            }
            SteamCmd::Recalibrar => {
                if let Some(id) = self.invitado {
                    self.reiniciar(id, self.modo);
                }
            }
            SteamCmd::AbrirEscucha => self.abrir_escuchas(),
            SteamCmd::LimpiarBloqueos => {
                if !self.bloqueados.is_empty() {
                    self.bloqueados.clear();
                    emit!("[Route] Blocks cleared: anyone is accepted again.");
                }
            }
        }
    }

    /// Cierra lo que hubiera y empieza de cero la ruta de un invitado.
    fn reiniciar(&mut self, id: u64, modo: ModoRuta) {
        let vports: Vec<i32> = self
            .peers
            .get(&id)
            .map(|peer| peer.conexiones.keys().copied().collect())
            .unwrap_or_default();
        for vport in vports {
            self.cerrar_vport(id, vport);
        }

        let inicio = if modo == ModoRuta::ForzarRelay {
            VPORT_RELAY
        } else {
            VPORT_DIRECTO
        };

        {
            let peer = self.peers.entry(id).or_default();
            peer.activa = None;
            peer.ultima = None;
            peer.salientes.clear();
            peer.cerrar.clear();
            peer.abrir = None;
            peer.seleccion = Some(Seleccion {
                modo,
                paso: Paso::Conectando {
                    vport: inicio,
                    desde: Instant::now(),
                },
            });
        }
        self.conectar_vport(id, inicio);
    }

    // --- Ciclo periódico --------------------------------------------------

    /// Avanza la elección de ruta y aplica lo que haya dejado pendiente.
    fn atender_peer(&mut self, id: u64) {
        let ahora = Instant::now();
        let (salientes, cerrar, abrir, aviso) = {
            let Some(peer) = self.peers.get_mut(&id) else {
                return;
            };
            peer.avanzar(ahora);
            (
                std::mem::take(&mut peer.salientes),
                std::mem::take(&mut peer.cerrar),
                peer.abrir.take(),
                peer.aviso_ruta.take(),
            )
        };

        for (handle, datos) in salientes {
            self.enviar_crudo(handle, &datos, false);
        }
        for vport in cerrar {
            self.cerrar_vport(id, vport);
        }
        if let Some(vport) = abrir {
            self.conectar_vport(id, vport);
        }
        if let Some((vport, motivo)) = aviso {
            if let Some(vport) = vport {
                emit!("[Route] Route on vport {vport} enabled: {motivo}");
            }
            let _ = self.evt_tx.send(SteamEvent::Ruta {
                peer: SteamId::from_raw(id),
                vport,
                motivo,
            });
        }
    }

    /// Refresca ruta, POP y extremo de cada conexión con `GetConnectionInfo`.
    fn refrescar(&mut self) {
        let mut destinos: Vec<(u64, i32, sys::HSteamNetConnection)> = Vec::new();
        for (id, peer) in &self.peers {
            for (vport, conexion) in &peer.conexiones {
                destinos.push((*id, *vport, conexion.handle));
            }
        }
        for (_id, _vport, handle) in destinos {
            let mut info: sys::SteamNetConnectionInfo_t = unsafe { std::mem::zeroed() };
            let ok = unsafe {
                sys::SteamAPI_ISteamNetworkingSockets_GetConnectionInfo(
                    self.sockets,
                    handle,
                    &mut info,
                )
            };
            if !ok {
                continue;
            }
            if let Some((_, conexion)) = self.ubicar_mut(handle) {
                conexion.relay =
                    info.m_nFlags & sys::k_nSteamNetworkConnectionInfoFlags_Relayed != 0;
                conexion.extremo = extremo_de(&info.m_addrRemote);
                conexion.pop = pop_legible(info.m_idPOPRelay);
                if info.m_eState as i32 == CONECTADO {
                    conexion.estado = CONECTADO;
                }
            }
        }
    }

    /// Publica la foto del enlace de cada peer para la ventana.
    fn publicar(&mut self) {
        let ids: Vec<u64> = self.peers.keys().copied().collect();
        for id in ids {
            let foto = {
                let Some(peer) = self.peers.get_mut(&id) else {
                    continue;
                };
                let Some(vport) = peer.activa else {
                    continue;
                };
                let Some(conexion) = peer.conexiones.get(&vport) else {
                    continue;
                };
                let estado = EstadoP2P {
                    activa: conexion.estado == CONECTADO,
                    conectando: conexion.estado == CONECTANDO,
                    relay: conexion.relay,
                    extremo: conexion.extremo,
                    pop: conexion.pop.clone(),
                    ping_ms: conexion.ping_ms,
                    vport,
                };
                let cambio = peer.ultima.as_ref().is_none_or(|antes| {
                    // El ping cambia cada dos segundos: no es un cambio de
                    // ruta y no debe llenar el registro.
                    antes.activa != estado.activa
                        || antes.conectando != estado.conectando
                        || antes.relay != estado.relay
                        || antes.extremo != estado.extremo
                        || antes.pop != estado.pop
                        || antes.vport != estado.vport
                });
                peer.ultima = Some(estado.clone());
                Some((estado, cambio))
            };
            let Some((estado, cambio)) = foto else {
                continue;
            };
            if cambio {
                emit!("{}", estado.describe(SteamId::from_raw(id)));
            }
            let _ = self.evt_tx.send(SteamEvent::Enlace {
                peer: SteamId::from_raw(id),
                estado: Some(estado),
            });
        }
    }

    /// Manda el PING periódico de cada conexión conectada.
    fn enviar_pings(&mut self, ahora: Instant) {
        let mut envios: Vec<(sys::HSteamNetConnection, u64)> = Vec::new();
        for peer in self.peers.values_mut() {
            for conexion in peer.conexiones.values_mut() {
                if conexion.estado != CONECTADO {
                    continue;
                }
                let token = crate::milisegundos_monotonicos();
                conexion.ping_enviado = Some((token, ahora));
                envios.push((conexion.handle, token));
            }
        }
        for (handle, token) in envios {
            let paquete = crate::encode_packet(
                crate::CONN_CONTROL,
                crate::ACTION_PING,
                &token.to_le_bytes(),
            );
            self.enviar_crudo(handle, &paquete, false);
        }
    }

    // --- Bucle de trabajo -------------------------------------------------

    /// Atiende todo lo que haya pendiente en este ciclo del hilo de Steam.
    fn atender(
        &mut self,
        cmd_rx: &mut mpsc::UnboundedReceiver<SteamCmd>,
        cambios: &Arc<Mutex<Vec<CambioConexion>>>,
    ) {
        let ahora = Instant::now();

        // La interfaz de sockets sólo existe cuando el GameServer ya está
        // logueado. Si la primera vez devolvió nulo, se reintenta aquí.
        if self.sockets.is_null() {
            // SAFETY: singleton de Steamworks; sigue viva mientras el
            // GameServer viva.
            self.sockets =
                unsafe { sys::SteamAPI_SteamGameServerNetworkingSockets_SteamAPI_v012() };
            if !self.sockets.is_null() {
                self.preparar_red();
                // Si la ventana ya había pedido escuchar, se abre ahora.
                if self.escucha_pedida {
                    self.abrir_escuchas();
                }
            }
        }

        let lista = match cambios.lock() {
            Ok(mut guard) => std::mem::take(&mut *guard),
            Err(_) => Vec::new(),
        };
        self.procesar_cambios(lista);
        self.recibir_todo();
        self.reenviar_pendientes();

        while let Ok(cmd) = cmd_rx.try_recv() {
            self.ejecutar(cmd);
        }

        let ids: Vec<u64> = self.peers.keys().copied().collect();
        for id in ids {
            self.atender_peer(id);
        }

        if ahora.duration_since(self.ultimo_estado) >= ESTADO_INTERVALO {
            self.ultimo_estado = ahora;
            self.refrescar();
            self.publicar();
        }
        if ahora.duration_since(self.ultimo_ping) >= PING_INTERVALO {
            self.ultimo_ping = ahora;
            self.enviar_pings(ahora);
        }
        if ahora.duration_since(self.ultimo_relay) >= RELAY_INTERVALO {
            self.ultimo_relay = ahora;
            self.refrescar_relay();
        }
    }
}

/// Traduce la dirección UDP que publica Steam a IPv4 + puerto.
fn extremo_de(addr: &sys::SteamNetworkingIPAddr) -> Option<(Ipv4Addr, u16)> {
    if addr.m_port == 0 {
        return None;
    }
    let bytes = unsafe { addr.__bindgen_anon_1.m_ipv6 };
    let v4 = Ipv6Addr::from(bytes).to_ipv4_mapped()?;
    Some((v4, u16::from_be(addr.m_port)))
}

// ============================================================================
// Arranque del hilo
// ============================================================================

/// Lanza el hilo que es el **único** dueño de la API de Steam.
///
/// Modo GameServer anónimo: no hace falta Steam.exe ni cuenta de Steam. Valve
/// asigna a cada proceso su propio SteamID `AnonGameServer`, así que dos
/// instancias en el mismo PC son peers distintos (sin el efecto espejo que
/// tiene usar la misma cuenta de usuario en las dos).
pub fn start_steam_pump(
    server: Server,
    client: steamworks::Client,
    mut cmd_rx: mpsc::UnboundedReceiver<SteamCmd>,
    evt_tx: mpsc::UnboundedSender<SteamEvent>,
) {
    std::thread::Builder::new()
        .name("craftlink-steam".to_string())
        .spawn(move || {
            // Mantener vivo el segundo handle de la API durante todo el hilo.
            let _client = client;

            // --- Datos que Steam exige antes del LogOnAnonymous ------------
            server.set_product(&crate::APP_ID.to_string());
            server.set_game_description("CraftLink");
            server.set_dedicated_server(true);

            // --- Cambios de estado de las conexiones SDR -------------------
            // Se apunta sólo el cambio; se procesa fuera del callback para no
            // reentrar en la API mientras Steam despacha eventos.
            let cambios: Arc<Mutex<Vec<CambioConexion>>> = Arc::new(Mutex::new(Vec::new()));
            let cambios_cb = Arc::clone(&cambios);
            let _conexiones_cb = server.register_callback(move |cambio: CambioConexion| {
                if let Ok(mut lista) = cambios_cb.lock() {
                    lista.push(cambio);
                }
            });

            // --- Fallo del logon anónimo -----------------------------------
            let logon_evt = evt_tx.clone();
            let _logon_fail_cb =
                server.register_callback(move |f: steamworks::SteamServerConnectFailure| {
                    let _ = logon_evt.send(SteamEvent::Log(tf!(
                        "Anonymous logon: reason {:?} (retrying={})",
                        f.reason, f.still_retrying
                    )));
                });

            // --- Logon anónimo ---------------------------------------------
            server.log_on_anonymous();

            let mut transporte: Option<Transporte> = None;
            let mut intento_relog = Instant::now();
            let arranque = Instant::now();
            let mut avisado = false;

            loop {
                // 1) Despachar callbacks (conexiones, fallos, etc.).
                server.run_callbacks();

                // 2) ¿Ya nos asignó Valve la cuenta anónima?
                if transporte.is_none() {
                    let id = server.steam_id();
                    let asignada = !id.is_invalid()
                        && id.account_type() == steamworks::AccountType::AnonGameServer
                        && id.account_id().raw() != 0;
                    if asignada {
                        let mut nuevo = Transporte::nuevo(evt_tx.clone(), id);
                        nuevo.preparar_red();
                        transporte = Some(nuevo);
                        let _ = evt_tx.send(SteamEvent::LoggedOn(id));
                    } else {
                        if intento_relog.elapsed() >= Duration::from_secs(10) {
                            intento_relog = Instant::now();
                            server.log_on_anonymous();
                        }
                        if !avisado && arranque.elapsed() >= crate::LOGON_TIMEOUT {
                            avisado = true;
                            let _ = evt_tx.send(SteamEvent::LogonFailed(tf!(
                                "Steam did not assign an anonymous GameServer within {} s. Check your Internet connection and that the UDP query port is not blocked.",
                                crate::LOGON_TIMEOUT.as_secs()
                            )));
                        }
                    }
                }

                // 3) Trabajo del transporte.
                if let Some(transporte) = transporte.as_mut() {
                    transporte.atender(&mut cmd_rx, &cambios);
                }

                // 4) Dejar respirar al hilo (10-15 ms, como pide Steamworks).
                std::thread::sleep(crate::STEAM_PUMP_INTERVAL);
            }
        })
        .expect(t!("could not create the Steam thread"));
}

// ============================================================================
// Pruebas
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_ritmo_por_defecto_es_alto_y_los_buffers_lo_siguen() {
        assert_eq!(interpretar_ritmo("0"), Some(RITMO_ENVIO_VALVE));
        assert_eq!(interpretar_ritmo("1"), Some(1024 * 1024));
        assert_eq!(interpretar_ritmo("64"), Some(64 * 1024 * 1024));
        assert_eq!(interpretar_ritmo("1024"), Some(1024 * 1024 * 1024));
        assert_eq!(interpretar_ritmo(" 32 "), Some(32 * 1024 * 1024));
        assert_eq!(interpretar_ritmo("1025"), None);
        assert_eq!(interpretar_ritmo("-1"), None);
        assert_eq!(interpretar_ritmo("mucho"), None);
        assert_eq!(interpretar_ritmo(""), None);

        // 32 MiB/s: 8 MiB de envío y 4 MiB de recepción.
        assert_eq!(buffer_envio(RITMO_ENVIO), 8 * 1024 * 1024);
        assert_eq!(buffer_recepcion(RITMO_ENVIO), 4 * 1024 * 1024);
        // Los extremos quedan dentro de los topes.
        assert_eq!(buffer_envio(256 * 1024), BUFFER_ENVIO_MIN);
        assert_eq!(buffer_envio(1024 * 1024 * 1024), BUFFER_ENVIO_MAX);
        assert_eq!(buffer_recepcion(256 * 1024), BUFFER_RECEPCION_MIN);
        assert_eq!(buffer_recepcion(1024 * 1024 * 1024), BUFFER_RECEPCION_MAX);
    }

    #[test]
    fn mediana_y_jitter_de_una_ronda() {
        // 20, 30, 40, 50, 60: mediana 40; saltos 10+10+10+10 = 40 / 4 = 10.
        let score = RouteScore::calcular(&[20, 30, 40, 50, 60], 0).expect("hay muestras");
        assert_eq!(score.mediana_ms, 40.0);
        assert_eq!(score.jitter_ms, 10.0);
        assert_eq!(score.perdidas, 0);
        assert_eq!(score.muestras, 5);
        assert!((score.score - 60.0).abs() < 1e-9);
    }

    #[test]
    fn mediana_con_numero_par_de_muestras() {
        let score = RouteScore::calcular(&[10, 20, 30, 40], 0).expect("hay muestras");
        assert_eq!(score.mediana_ms, 25.0);
        // Saltos: 10 + 10 + 10 = 30 / 3 = 10.
        assert_eq!(score.jitter_ms, 10.0);
    }

    #[test]
    fn las_perdidas_pesan_en_la_puntuacion() {
        let sano = RouteScore::calcular(&[40, 40, 40, 40], 0).unwrap();
        let roto = RouteScore::calcular(&[40, 40, 40, 40], 2).unwrap();
        assert_eq!(sano.score, 40.0);
        assert_eq!(roto.score, 40.0 + 2.0 * 80.0);
    }

    #[test]
    fn sin_muestras_no_hay_puntuacion() {
        assert!(RouteScore::calcular(&[], 3).is_none());
    }

    #[test]
    fn la_directa_gana_por_defecto() {
        let directa = RouteScore::calcular(&[30, 30, 30, 30, 30], 0).unwrap();
        let relay = RouteScore::calcular(&[28, 28, 28, 28, 28], 0).unwrap();
        // 2 ms de mejora no compensan el desvío: gana la directa.
        assert_eq!(select_best_route(&directa, &relay), RutaElegida::Directa);
    }

    #[test]
    fn el_relay_gana_si_mejora_lo_suficiente() {
        let directa = RouteScore::calcular(&[120, 120, 120, 120, 120], 0).unwrap();
        let relay = RouteScore::calcular(&[70, 70, 70, 70, 70], 0).unwrap();
        // 70 <= 120 - 15 y además 70 <= 120 * 0.88 = 105.6.
        assert_eq!(select_best_route(&directa, &relay), RutaElegida::Relay);
    }

    #[test]
    fn el_margen_de_15_ms_es_obligatorio() {
        // El relay mejora un 20 % pero sólo 12 ms: no basta.
        let directa = RouteScore::calcular(&[60, 60, 60, 60, 60], 0).unwrap();
        let relay = RouteScore::calcular(&[48, 48, 48, 48, 48], 0).unwrap();
        assert_eq!(select_best_route(&directa, &relay), RutaElegida::Directa);
    }

    #[test]
    fn el_margen_del_12_por_cien_es_obligatorio() {
        // 20 ms de mejora (sobra el margen absoluto), pero el relay baja de
        // 300 a 280: un 6,7 %, que no llega al 12 % exigido.
        let directa = RouteScore::calcular(&[300, 300, 300, 300, 300], 0).unwrap();
        let relay = RouteScore::calcular(&[280, 280, 280, 280, 280], 0).unwrap();
        assert_eq!(select_best_route(&directa, &relay), RutaElegida::Directa);
    }

    #[test]
    fn el_relay_gana_cuando_la_directa_pierde_paquetes() {
        let directa = RouteScore::calcular(&[40, 40, 40, 40], 3).unwrap();
        let relay = RouteScore::calcular(&[45, 45, 45, 45], 0).unwrap();
        assert_eq!(select_best_route(&directa, &relay), RutaElegida::Relay);
    }

    #[test]
    fn sonda_descarta_la_primera_muestra() {
        let ahora = Instant::now();
        let mut sonda = SondaRtt::nueva(7, VPORT_DIRECTO, ahora);
        // Se fuerza el envío de las seis sondas sin esperar entre ellas.
        let mut tokens = Vec::new();
        let mut momento = ahora;
        while let Some(token) = sonda.siguiente(momento) {
            tokens.push(token);
            momento += SONDA_SEPARACION;
        }
        assert_eq!(tokens.len(), SONDAS);

        // La primera respuesta es lentísima (calentamiento) y no debe contar.
        assert!(sonda.responder(tokens[0], momento));
        for (i, token) in tokens.iter().enumerate().skip(1) {
            assert!(sonda.responder(*token, ahora + SONDA_SEPARACION * i as u32));
        }
        let score = sonda.resultado().expect("hay muestras");
        assert_eq!(score.muestras, SONDAS - 1);
        assert_eq!(score.perdidas, 0);
        assert!(score.mediana_ms < 60.0, "el calentamiento no debe contar");
    }

    #[test]
    fn sonda_cuenta_las_perdidas() {
        let ahora = Instant::now();
        let mut sonda = SondaRtt::nueva(7, VPORT_RELAY, ahora);
        let mut tokens = Vec::new();
        let mut momento = ahora;
        while let Some(token) = sonda.siguiente(momento) {
            tokens.push(token);
            momento += SONDA_SEPARACION;
        }
        // Se responden la 0, 1 y 2; el resto se pierde.
        for (i, token) in tokens.iter().take(3).enumerate() {
            sonda.responder(*token, ahora + SONDA_SEPARACION * i as u32);
        }
        assert!(!sonda.terminada(ahora));
        assert!(sonda.terminada(momento + SONDA_MARGEN));
        let score = sonda.resultado().expect("queda alguna muestra");
        assert_eq!(score.muestras, 2);
        assert_eq!(score.perdidas, 3);
    }

    #[test]
    fn pop_se_lee_como_texto() {
        assert_eq!(pop_legible(0), None);
        // «iad» se empaqueta como tres letras en los bytes bajos.
        assert_eq!(
            pop_legible(u32::from_le_bytes(*b"iad\0")),
            Some("iad".to_string())
        );
    }

    #[test]
    fn el_modo_se_ofrece_en_orden() {
        let etiquetas: Vec<&str> = ModoRuta::TODOS.iter().map(|m| m.etiqueta()).collect();
        assert!(etiquetas[0].starts_with("🧠"));
        assert!(etiquetas[1].starts_with("⚡"));
        assert!(etiquetas[2].starts_with("🟢"));
        assert!(etiquetas[3].starts_with("🔵"));
        assert_eq!(ModoRuta::default(), ModoRuta::Inteligente);
    }
}
