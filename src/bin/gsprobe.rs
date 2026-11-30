//! Sonda de laboratorio: ¿puede un GameServer anónimo (sin Steam.exe, sin
//! cuenta) hablar P2P con otro GameServer anónimo por la red de Valve?
//!
//! Uso:
//!   gsprobe host  [puerto_juego]
//!   gsprobe guest <steamid_del_host> [puerto_juego]
//!
//! El host hace eco de cada paquete; el invitado manda PING-<n> y espera el
//! mismo texto de vuelta. Imprime GSID, P2P-SEND, P2P-RECV, STATE y RESULT.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use steamworks::{AccountType, SendType, Server, ServerMode, SteamId};

const APP_ID: &str = "480";

/// Pide al sistema un puerto UDP libre (0.0.0.0:0) y lo suelta enseguida.
/// Hay una carrera teórica entre soltarlo y que Steam lo abra; en la práctica
/// el SO no reutiliza el mismo puerto al instante.
fn free_udp_port() -> Option<u16> {
    let socket = std::net::UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    Some(socket.local_addr().ok()?.port())
}

fn main() {
    let start = Instant::now();
    let args: Vec<String> = std::env::args().collect();
    let mode = args
        .get(1)
        .map(String::as_str)
        .unwrap_or("host")
        .to_string();
    let (peer, port) = if mode == "guest" {
        let peer: u64 = args
            .get(2)
            .and_then(|s| s.parse().ok())
            .expect("uso: gsprobe guest <steamid_host> [puerto]");
        (
            Some(peer),
            args.get(3).and_then(|s| s.parse().ok()).unwrap_or(27017),
        )
    } else {
        (
            None,
            args.get(2).and_then(|s| s.parse().ok()).unwrap_or(27015),
        )
    };

    // Sin steam.exe, la API necesita saber el AppID antes de inicializar.
    // Se lee del directorio de trabajo (y del directorio del .exe por si acaso).
    let _ = std::fs::write("steam_appid.txt", APP_ID);
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let _ = std::fs::write(dir.join("steam_appid.txt"), APP_ID);
        }
    }

    println!("[probe] init GameServer NoAuthentication puerto {port} ...");
    // Cada instancia necesita su propio puerto de consultas libre: Steam lo
    // abre para el server browser. Sin esto, dos procesos en el mismo PC
    // chocan ("couldn't find an open port").
    let query_port = free_udp_port().expect("no hay puerto UDP libre");
    println!("[probe] puerto de consultas libre: {query_port}");
    let (server, client) = match Server::init(
        [0, 0, 0, 0].into(),
        port,
        query_port,
        ServerMode::NoAuthentication,
        "craftlink-gsprobe-1",
    ) {
        Ok(v) => v,
        Err(e) => {
            println!("RESULT FAIL init: {e:?}");
            return;
        }
    };

    server.set_product(APP_ID);
    server.set_game_description("CraftLink Anon GS probe");
    server.set_dedicated_server(true);
    server.log_on_anonymous();
    println!("[probe] LogOnAnonymous() enviado; esperando servidores de Steam...");

    let connected = Arc::new(AtomicBool::new(false));
    let c = Arc::clone(&connected);
    let _cb_ok = server.register_callback(move |_: steamworks::SteamServersConnected| {
        c.store(true, Ordering::Relaxed);
        println!("[probe] callback SteamServersConnected");
    });
    let _cb_fail = server.register_callback(move |f: steamworks::SteamServerConnectFailure| {
        println!(
            "[probe] callback SteamServerConnectFailure: motivo={:?} reintento={}",
            f.reason, f.still_retrying
        );
    });

    // Peticiones de sesión P2P pendientes (se aceptan fuera del callback).
    let requests: Arc<std::sync::Mutex<Vec<SteamId>>> = Arc::new(std::sync::Mutex::new(Vec::new()));
    let req_cb = Arc::clone(&requests);
    let _cb_req = server.register_callback(move |r: steamworks::P2PSessionRequest| {
        println!("[probe] P2PSessionRequest de {}", r.remote.raw());
        if let Ok(mut l) = req_cb.lock() {
            l.push(r.remote);
        }
    });
    let _cb_p2pfail = server.register_callback(move |f: steamworks::P2PSessionConnectFail| {
        println!(
            "[probe] P2PSessionConnectFail de {} error={}",
            f.remote.raw(),
            f.error
        );
    });

    let net = server.networking();
    let mut buf = vec![0u8; 64 * 1024];
    let mut my_id = SteamId::from_raw(0);
    let mut last_state = Instant::now() - Duration::from_secs(5);
    let mut last_send = Instant::now() - Duration::from_secs(5);
    let mut pings: u64 = 0;
    let deadline = Instant::now() + Duration::from_secs(40);

    while Instant::now() < deadline {
        client.run_callbacks();

        for remote in requests.lock().unwrap().drain(..) {
            let ok = net.accept_p2p_session(remote);
            println!("[probe] accept_p2p_session({}) -> {ok}", remote.raw());
        }

        let id = server.steam_id();
        if !id.is_invalid() && id != my_id {
            my_id = id;
            println!(
                "[+{:.1}s] GSID {} tipo={:?} cuenta={}",
                start.elapsed().as_secs_f64(),
                id.raw(),
                id.account_type(),
                id.account_id().raw()
            );
            if id.account_type() != AccountType::AnonGameServer {
                println!("[probe] AVISO: no es AnonGameServer");
            }
        }

        // Vaciar la cola P2P.
        while let Some((from, len)) = net.read_p2p_packet(&mut buf) {
            let len = len.min(buf.len());
            let text = String::from_utf8_lossy(&buf[..len]).to_string();
            println!(
                "[+{:.1}s] P2P-RECV {from} ({len} bytes): {text}",
                start.elapsed().as_secs_f64(),
                from = from.raw()
            );
            if mode == "host" {
                let echo = buf[..len].to_vec();
                let ok = net.send_p2p_packet(from, SendType::Reliable, &echo);
                println!("P2P-ECHO ok={ok} ({len} bytes)");
            } else if text.starts_with("PING-") {
                println!("[+{:.1}s] RESULT OK", start.elapsed().as_secs_f64());
                return;
            }
        }

        // Estado de la sesión (relay/directo/errores).
        if let Some(peer) = peer {
            if last_state.elapsed() >= Duration::from_secs(2) {
                last_state = Instant::now();
                match net.get_p2p_session_state(SteamId::from_raw(peer)) {
                    Some(s) => println!(
                        "STATE activo={} conectando={} relay={} error={:?} ip={:?}:{:?} cola={}B/{}p",
                        s.connection_active,
                        s.connecting,
                        s.using_relay,
                        s.error,
                        s.remote_ip,
                        s.remote_port,
                        s.bytes_queued_for_send,
                        s.packets_queued_for_send
                    ),
                    None => println!("STATE sin sesión todavía"),
                }
            }

            // El invitado insiste hasta que algo vuelva, pero sólo cuando el
            // logon anónimo ya terminó: enviar antes provoca un intento de
            // sesión con identidad incompleta que acaba en Timeout.
            if connected.load(Ordering::Relaxed)
                && !my_id.is_invalid()
                && last_send.elapsed() >= Duration::from_millis(700)
            {
                last_send = Instant::now();
                pings += 1;
                let msg = format!("PING-{pings}");
                let ok = net.send_p2p_packet(
                    SteamId::from_raw(peer),
                    SendType::Reliable,
                    msg.as_bytes(),
                );
                println!(
                    "[+{:.1}s] P2P-SEND ok={ok} -> {peer} ({msg})",
                    start.elapsed().as_secs_f64()
                );
            }
        }

        std::thread::sleep(Duration::from_millis(15));
    }

    println!(
        "[+{:.1}s] RESULT FAIL timeout",
        start.elapsed().as_secs_f64()
    );
}
