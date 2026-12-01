//! Modo Host: acepta peers, autentica el PIN y reenvía a Minecraft local.

use std::collections::{HashMap, HashSet};
use std::io;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use steamworks::SteamId;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};

use crate::*;

/// Clave de una conexión del Host: un peer de Steam + un ConnID suyo.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct ConnKey {
    peer: u64,
    conn_id: u32,
}

/// Lo que el Host sabe de un peer: si pasó el PIN y sus métricas.
pub(crate) struct PeerSesion {
    /// Ya mandó un `HELLO` con el PIN correcto.
    pub(crate) autenticado: bool,
    /// Último RTT que mide el transporte sobre la conexión activa.
    pub(crate) ping_ms: Option<u32>,
    /// Contadores acumulados de bytes de protocolo en cada sentido.
    pub(crate) rx_bytes: u64,
    pub(crate) tx_bytes: u64,
    /// Velocidad instantánea (KB/s) y contadores de la muestra anterior.
    pub(crate) rx_kbps: f64,
    pub(crate) tx_kbps: f64,
    pub(crate) rx_prev: u64,
    pub(crate) tx_prev: u64,
    pub(crate) muestreo: Instant,
    /// Ruta que está usando Steam ahora mismo.
    pub(crate) relay: bool,
    /// POP de Valve si va por relay.
    pub(crate) pop: Option<String>,
    pub(crate) extremo: Option<(Ipv4Addr, u16)>,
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
pub(crate) struct HostBridge {
    /// Conexiones TCP vivas hacia el Minecraft local.
    pub(crate) conns: Arc<Mutex<HashMap<ConnKey, mpsc::UnboundedSender<TunnelMsg>>>>,
    /// Último mundo LAN detectado (puerto + MOTD).
    pub(crate) world: Arc<Mutex<Option<LanWorld>>>,
    /// Canal hacia el hilo de Steam.
    pub(crate) steam_tx: mpsc::UnboundedSender<SteamCmd>,
    /// Nuestro propio SteamID anónimo (no debería aparecer como peer).
    pub(crate) me: SteamId,
    /// Evita repetir el aviso de loopback en cada paquete.
    pub(crate) warned_self: AtomicBool,
    /// PIN exigido. Vacío = sala pública. Se puede cambiar con la sesión viva.
    pub(crate) pin: Mutex<String>,
    /// Peers vistos, con su autenticación y sus métricas.
    pub(crate) peers: Mutex<HashMap<u64, PeerSesion>>,
    /// Peers bloqueados: se ignora todo lo que manden hasta cerrar la sesión.
    pub(crate) bloqueados: Mutex<HashSet<u64>>,
}

impl HostBridge {
    pub(crate) fn new(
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
    pub(crate) fn pin(&self) -> String {
        self.pin
            .lock()
            .map(|p| p.trim().to_string())
            .unwrap_or_default()
    }

    /// Cambia el PIN con la sesión abierta.
    ///
    /// Los invitados que ya entraron siguen dentro (no se les echa a mitad de
    /// partida); el PIN nuevo se exige a quien llegue a partir de ahora.
    pub(crate) fn poner_pin(&self, nuevo: &str) {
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

    pub(crate) fn esta_bloqueado(&self, id: u64) -> bool {
        self.bloqueados
            .lock()
            .map(|b| b.contains(&id))
            .unwrap_or(false)
    }

    /// Envía una acción contando el tráfico de subida del peer.
    pub(crate) fn enviar(&self, peer: SteamId, conn_id: u32, action: u8, payload: &[u8]) {
        let data = encode_packet(conn_id, action, payload);
        if let Ok(mut peers) = self.peers.lock() {
            let sesion = peers.entry(peer.raw()).or_insert_with(PeerSesion::nuevo);
            sesion.tx_bytes += data.len() as u64;
        }
        let _ = self.steam_tx.send(SteamCmd::Send { peer, data });
    }

    /// Recalcula velocidades y publica la tabla para la ventana.
    pub(crate) fn muestrear(&self) {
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
    pub(crate) fn actualizar_enlace(&self, peer: SteamId, estado: Option<&EstadoP2P>) {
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
    pub(crate) fn expulsar(&self, id: u64, banear: bool) {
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
    pub(crate) fn desbloquear_todos(&self) {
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
pub(crate) fn start_world_watcher(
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
pub(crate) fn host_handle_packet(bridge: &Arc<HostBridge>, peer: SteamId, data: &[u8]) {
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
pub(crate) async fn host_tunnel(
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
pub(crate) async fn run_host(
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
pub(crate) async fn puerto_responde(puerto: u16) -> bool {
    tokio::time::timeout(
        Duration::from_millis(700),
        TcpStream::connect((Ipv4Addr::LOCALHOST, puerto)),
    )
    .await
    .is_ok_and(|r| r.is_ok())
}
