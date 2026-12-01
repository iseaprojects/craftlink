//! Descubrimiento del mundo LAN de Minecraft: escucha y anuncio multicast.

use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::Duration;

use socket2::{Domain, Protocol as SocketProtocol, Socket, Type};
use tokio::net::UdpSocket;
use tokio::sync::watch;

use crate::*;

/// Mundo detectado en la red local.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LanWorld {
    pub(crate) motd: String,
    pub(crate) port: u16,
}

/// Extrae el texto entre dos delimitadores.
pub(crate) fn extract_between<'a>(haystack: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let from = haystack.find(start)? + start.len();
    let rest = &haystack[from..];
    let to = rest.find(end)?;
    Some(&rest[..to])
}

/// Parsea el anuncio de Minecraft: `[MOTD]Mi Mundo[/MOTD][AD]55432[/AD]`.
pub(crate) fn parse_lan_advertisement(text: &str) -> Option<LanWorld> {
    let motd = extract_between(text, "[MOTD]", "[/MOTD]")?;
    let port_text = extract_between(text, "[AD]", "[/AD]")?;
    let port: u16 = port_text.trim().parse().ok()?;
    if port == 0 {
        return None;
    }
    Some(LanWorld {
        motd: motd.trim().to_string(),
        port,
    })
}

/// Crea el socket UDP que escucha los anuncios de Minecraft.
///
/// En Windows no se puede hacer `bind("224.0.2.60:4445")`; hay que escuchar en
/// `0.0.0.0:4445`, activar `SO_REUSEADDR` (para convivir con Minecraft, que ya
/// tiene el puerto abierto) y unirse al grupo multicast.
pub(crate) fn create_lan_receiver_socket() -> io::Result<std::net::UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(SocketProtocol::UDP))?;
    socket.set_reuse_address(true)?;
    socket.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, MC_MULTICAST_PORT)).into())?;
    socket.join_multicast_v4(&MC_MULTICAST_ADDR, &Ipv4Addr::UNSPECIFIED)?;
    socket.set_nonblocking(true)?;
    Ok(socket.into())
}

/// Crea el socket UDP desde el que el invitado emite el anuncio falso.
///
/// Se ata a `0.0.0.0` y fija explícitamente la interfaz multicast a la IPv4
/// primaria de la máquina. Dos motivos aprendidos a base de tortas:
///
/// * Un socket atado a `127.0.0.1` no puede emitir multicast en Windows
///   (`WSAENETUNREACH`), y muchas VPN (WireGuard/Tailscale) rompen la ruta
///   multicast por defecto, así que hay que decirle la interfaz a mano.
/// * Minecraft deduce la IP del servidor LAN del **origen** del datagrama, así
///   que el anuncio sale con la IP LAN real y el cliente se conectará ahí. Por
///   eso el `TcpListener` del proxy escucha en `0.0.0.0` y no sólo en loopback.
pub(crate) fn create_lan_announcer_socket() -> io::Result<std::net::UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(SocketProtocol::UDP))?;
    socket.set_reuse_address(true)?;
    socket.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)).into())?;
    if let Some(local_ip) = primary_ipv4() {
        // Ignorar el error: si la interfaz no admite multicast, Windows usará
        // la ruta por defecto y el `send_to` fallará de forma visible.
        let _ = socket.set_multicast_if_v4(&local_ip);
    }
    socket.set_multicast_ttl_v4(1)?;
    socket.set_multicast_loop_v4(true)?;
    socket.set_nonblocking(true)?;
    Ok(socket.into())
}

/// Obtiene la IPv4 primaria de la máquina (la que usaría para salir a Internet)
/// sin enviar ni un solo byte: conectar un socket UDP sólo fija la ruta.
pub(crate) fn primary_ipv4() -> Option<Ipv4Addr> {
    let probe = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    probe.connect((Ipv4Addr::new(8, 8, 8, 8), 80)).ok()?;
    match probe.local_addr().ok()?.ip() {
        IpAddr::V4(v4) => Some(v4),
        IpAddr::V6(_) => None,
    }
}

/// Devuelve `true` si `addr` es una dirección local (loopback o la IPv4
/// primaria), es decir, si la conexión viene del Minecraft de este mismo PC.
pub(crate) fn is_local_peer(addr: SocketAddr, local_ip: Option<Ipv4Addr>) -> bool {
    match addr.ip() {
        IpAddr::V4(v4) => v4.is_loopback() || Some(v4) == local_ip,
        IpAddr::V6(v6) => v6.is_loopback(),
    }
}

/// Tarea que escucha los anuncios de Minecraft y publica el último mundo visto.
pub(crate) fn spawn_lan_listener() -> io::Result<watch::Receiver<Option<LanWorld>>> {
    let std_socket = create_lan_receiver_socket()?;
    let socket = UdpSocket::from_std(std_socket)?;
    let (tx, rx) = watch::channel(None);

    tokio::spawn(async move {
        let mut buf = [0u8; 1500];
        loop {
            match socket.recv_from(&mut buf).await {
                Ok((len, _from)) => {
                    let Ok(text) = std::str::from_utf8(&buf[..len]) else {
                        continue;
                    };
                    // Ignorar anuncios generados por otro CraftLink.
                    if text.contains(LAN_SUFFIX) {
                        continue;
                    }
                    let Some(world) = parse_lan_advertisement(text) else {
                        continue;
                    };
                    let changed = {
                        let current = tx.borrow();
                        current.as_ref() != Some(&world)
                    };
                    if changed {
                        emit!(
                            "[LAN] World detected: \"{}\" -> 127.0.0.1:{}",
                            world.motd,
                            world.port
                        );
                        let _ = tx.send(Some(world));
                    }
                }
                Err(e) => {
                    emit_err!("[LAN] Error receiving multicast: {e}");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            }
        }
    });

    Ok(rx)
}

/// Tarea que emite el anuncio falso cada 1,5 s para que el mundo aparezca
/// automáticamente en la lista de "Multijugador" del Minecraft del invitado.
pub(crate) fn spawn_lan_announcer(local_port: u16, motd_rx: watch::Receiver<Option<String>>) {
    tokio::spawn(async move {
        let socket = match create_lan_announcer_socket() {
            Ok(s) => UdpSocket::from_std(s).expect("socket UDP válido"),
            Err(e) => {
                emit_err!("[Client] Could not create the announcement socket: {e}");
                return;
            }
        };
        let destination = SocketAddr::V4(SocketAddrV4::new(MC_MULTICAST_ADDR, MC_MULTICAST_PORT));
        let mut ticker = tokio::time::interval(ANNOUNCE_INTERVAL);
        let mut errors = 0u32;

        loop {
            ticker.tick().await;
            let motd = motd_rx
                .borrow()
                .clone()
                .unwrap_or_else(|| t!("LAN World").to_string());
            // El sufijo que ve el jugador se traduce; LAN_SUFFIX se queda en
            // español porque es la marca que el Host busca para descartar
            // anuncios generados por CraftLink.
            let packet = format!(
                "[MOTD]{}{}[/MOTD][AD]{}[/AD]",
                motd,
                t!(" (via Steam)"),
                local_port
            );
            if let Err(e) = socket.send_to(packet.as_bytes(), destination).await {
                // No inundar la consola: el anuncio se repite cada 1,5 s.
                if errors < 3 {
                    emit_err!("[Client] Could not advertise over UDP: {e}");
                }
                errors = errors.saturating_add(1);
            }
        }
    });
}

/// Espera el primer mundo LAN detectado (Ctrl+C aborta el proceso de forma
/// natural, sin dejar el runtime colgado).
pub(crate) async fn wait_for_lan_world(
    lan_rx: &mut watch::Receiver<Option<LanWorld>>,
) -> io::Result<LanWorld> {
    if let Some(world) = lan_rx.borrow().clone() {
        return Ok(world);
    }

    let wait = async {
        loop {
            if lan_rx.changed().await.is_err() {
                return Err(io::Error::other(t!("the LAN listener stopped")));
            }
            if let Some(world) = lan_rx.borrow().clone() {
                return Ok(world);
            }
        }
    };

    match tokio::time::timeout(Duration::from_secs(600), wait).await {
        Ok(result) => result,
        Err(_) => Err(io::Error::other(t!(
            "no LAN world was detected in 10 minutes"
        ))),
    }
}
