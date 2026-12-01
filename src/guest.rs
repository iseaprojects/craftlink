//! Modo invitado: anuncia un mundo falso, se conecta al Host y bombea TCP.

use std::collections::HashMap;
use std::io;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use steamworks::SteamId;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};

use crate::sockets::ModoRuta;

use crate::*;

/// Métricas del enlace del invitado con el Host.
pub(crate) struct MetricasCliente {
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
pub(crate) struct ClientBridge {
    pub(crate) host: SteamId,
    /// Conexiones TCP locales de Minecraft indexadas por ConnID.
    pub(crate) conns: Mutex<HashMap<u32, mpsc::UnboundedSender<TunnelMsg>>>,
    pub(crate) steam_tx: mpsc::UnboundedSender<SteamCmd>,
    pub(crate) next_conn_id: AtomicU32,
    /// Nuestro propio SteamID anónimo (para descartar un loopback imposible).
    pub(crate) me: SteamId,
    /// Evita repetir el aviso en cada paquete.
    pub(crate) warned_self: AtomicBool,
    /// MOTD que anuncia el proxy falso; se actualiza al recibir `ACTION_INFO`.
    pub(crate) motd_tx: watch::Sender<Option<String>>,
    /// Marca que ya llegó el MOTD real (deja de mandar HELLO).
    pub(crate) got_info: AtomicBool,
    /// PIN de la sala, tal como lo escribió el usuario (vacío = sin PIN).
    pub(crate) pin: String,
    /// El Host rechazó el PIN: se dejan de mandar HELLO y CONNECT.
    pub(crate) rechazado: AtomicBool,
    /// Ya se avisó de que el Host cerró la sesión (expulsión o bloqueo).
    pub(crate) avisado_cierre: AtomicBool,
    /// Tráfico, latencia y ruta del enlace.
    pub(crate) metricas: Mutex<MetricasCliente>,
}

impl ClientBridge {
    pub(crate) fn new(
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
    pub(crate) fn enviar(&self, conn_id: u32, action: u8, payload: &[u8]) {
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
    pub(crate) fn muestrear(&self) {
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
    pub(crate) fn actualizar_enlace(&self, estado: Option<&EstadoP2P>) {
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
pub(crate) fn client_handle_packet(bridge: &ClientBridge, peer: SteamId, data: &[u8]) {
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
pub(crate) async fn client_accept_loop(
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
pub(crate) async fn client_tunnel(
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
pub(crate) async fn run_client(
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
