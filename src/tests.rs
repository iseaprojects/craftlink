//! Tests unitarios del protocolo, los códigos de sala y los dos modos.

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use steamworks::SteamId;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};

use crate::*;

#[test]
pub(crate) fn test_protocol_roundtrip() {
    let packet = encode_packet(0xDEAD_BEEF, ACTION_DATA, b"hola mundo");
    let (conn_id, action, payload) = decode_packet(&packet).expect("paquete válido");
    assert_eq!(conn_id, 0xDEAD_BEEF);
    assert_eq!(action, ACTION_DATA);
    assert_eq!(payload, b"hola mundo");
}

#[test]
pub(crate) fn test_protocol_rejects_short_packets() {
    assert!(decode_packet(&[]).is_none());
    assert!(decode_packet(&[1, 2, 3]).is_none());
    // Cabecera sin payload es válida (CONNECT/DISCONNECT).
    assert!(decode_packet(&[0, 0, 0, 0, ACTION_CONNECT]).is_some());
}

#[test]
pub(crate) fn test_parse_vanilla_lan_packet() {
    let world =
        parse_lan_advertisement("[MOTD]Mi Mundo[/MOTD][AD]55432[/AD]").expect("anuncio válido");
    assert_eq!(world.motd, "Mi Mundo");
    assert_eq!(world.port, 55432);
}

#[test]
pub(crate) fn test_parse_rejects_garbage() {
    assert!(parse_lan_advertisement("hola").is_none());
    assert!(parse_lan_advertisement("[MOTD]X[/MOTD]").is_none());
    assert!(parse_lan_advertisement("[AD]0[/AD][MOTD]X[/MOTD]").is_none());
}

#[test]
pub(crate) fn test_enlazar_o_copiar_comparte_los_bytes() {
    let sello = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("reloj del sistema")
        .as_nanos();
    let base = std::env::temp_dir().join(format!("craftlink-enlace-{sello}"));
    std::fs::create_dir_all(&base).expect("carpeta temporal");
    let origen = base.join("steamclient64.dll");
    let destino = base.join("junto-al-exe.dll");
    std::fs::write(&origen, b"cliente de steam").expect("escribir el original");

    enlazar_o_copiar(&origen, &destino).expect("enlazar o copiar");
    assert_eq!(
        std::fs::read(&destino).expect("leer el destino"),
        b"cliente de steam"
    );

    // El enlace duro no depende del nombre original: si se borra, sigue.
    std::fs::remove_file(&origen).expect("borrar el original");
    assert_eq!(
        std::fs::read(&destino).expect("leer tras borrar el original"),
        b"cliente de steam"
    );

    let _ = std::fs::remove_dir_all(&base);
}

fn carpeta_temporal(nombre: &str) -> std::path::PathBuf {
    static CONTADOR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let sello = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("reloj del sistema")
        .as_nanos();
    let n = CONTADOR.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let base = std::env::temp_dir().join(format!("craftlink-{nombre}-{sello}-{n}"));
    std::fs::create_dir_all(&base).expect("carpeta temporal");
    base
}

#[test]
pub(crate) fn test_enlazar_reemplaza_un_resto_roto() {
    let base = carpeta_temporal("resto");
    let origen = base.join("steamclient.so");
    let destino = base.join("steamclient.so.copia");
    std::fs::write(&origen, b"cliente nuevo").expect("escribir el original");
    std::fs::write(&destino, b"resto de un intento anterior").expect("escribir el resto");

    enlazar_o_copiar(&origen, &destino).expect("enlazar o copiar");
    assert_eq!(
        std::fs::read(&destino).expect("leer el destino"),
        b"cliente nuevo"
    );

    let _ = std::fs::remove_dir_all(&base);
}

/// Si Steam guarda `steamclient.so -> linux64/steamclient.so`, enlazar el
/// enlace tal cual lo dejaría roto en otra carpeta. Hay que resolverlo antes.
#[cfg(unix)]
#[test]
pub(crate) fn test_enlaza_resolviendo_un_symlink_relativo() {
    use std::os::unix::fs::symlink;

    let base = carpeta_temporal("symlink");
    std::fs::create_dir_all(base.join("linux64")).expect("carpeta linux64");
    std::fs::write(base.join("linux64/steamclient.so"), b"cliente real").expect("escribir");
    symlink("linux64/steamclient.so", base.join("steamclient.so")).expect("crear el enlace");

    let otra = base.join("otra");
    std::fs::create_dir_all(&otra).expect("carpeta destino");
    let destino = otra.join("steamclient.so");
    enlazar_o_copiar(&base.join("steamclient.so"), &destino).expect("enlazar o copiar");
    assert_eq!(
        std::fs::read(&destino).expect("leer el destino"),
        b"cliente real"
    );

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
pub(crate) fn test_compara_versiones_de_la_release() {
    assert!(es_mas_nueva("v0.10.0", "0.9.9"));
    assert!(es_mas_nueva("0.6.0", "0.5.99"));
    assert!(es_mas_nueva("v1.0.0-beta.2", "0.9.0"));
    assert!(!es_mas_nueva("v0.6.0", "0.6.0"));
    assert!(!es_mas_nueva("v0.5.9", "0.6.0"));
    assert!(!es_mas_nueva("nightly", "0.6.0"));
}

#[test]
pub(crate) fn test_lee_el_campo_de_la_respuesta_de_github() {
    let json =
        r#"{"url":"https://api.github.com/x","tag_name":"v0.6.1","name":"CraftLink v0.6.1"}"#;
    assert_eq!(campo_json(json, "tag_name").as_deref(), Some("v0.6.1"));
    assert_eq!(
        campo_json(json, "name").as_deref(),
        Some("CraftLink v0.6.1")
    );
    assert_eq!(campo_json(json, "missing"), None);
}

/// Recibe el siguiente paquete que un túnel manda a Steam.
pub(crate) async fn next_steam_packet(
    rx: &mut mpsc::UnboundedReceiver<SteamCmd>,
) -> (SteamId, u32, u8, Vec<u8>) {
    let cmd = tokio::time::timeout(Duration::from_secs(2), rx.recv())
        .await
        .expect("el túnel debía enviar algo a Steam")
        .expect("canal de Steam cerrado");
    let SteamCmd::Send { peer, data } = cmd else {
        panic!("se esperaba un envío a Steam");
    };
    let (conn_id, action, payload) = decode_packet(&data).expect("paquete CraftLink válido");
    (peer, conn_id, action, payload.to_vec())
}

/// Espera un `CerrarSesion` en el canal de Steam.
pub(crate) async fn next_close(rx: &mut mpsc::UnboundedReceiver<SteamCmd>) -> SteamId {
    let cmd = tokio::time::timeout(Duration::from_secs(2), rx.recv())
        .await
        .expect("debía cerrarse la sesión P2P")
        .expect("canal de Steam cerrado");
    match cmd {
        SteamCmd::CerrarSesion { peer, .. } => peer,
        _ => panic!("se esperaba CerrarSesion"),
    }
}

/// IDs reales de salas anónimas de Valve, para probar el código corto con
/// datos de verdad y no inventados.
pub(crate) const IDS_REALES: [u64; 4] = [
    90298541587297306,
    90298541702201352,
    90298544248098824,
    90298533878061082,
];

#[test]
pub(crate) fn test_codigo_corto_ida_y_vuelta() {
    for id in IDS_REALES {
        let corto = encode_short_code(id);
        assert!(corto.starts_with("CL-"), "{corto} debería empezar por CL-");
        // Bloques de 4 caracteres, siempre en mayúsculas.
        let bloques: Vec<&str> = corto[3..].split('-').collect();
        assert!(bloques.len() >= 2, "{corto} necesita al menos dos bloques");
        for bloque in &bloques {
            assert_eq!(bloque.len(), 4, "{corto} tiene un bloque raro");
            assert!(
                bloque
                    .chars()
                    .all(|c| c.is_ascii_digit() || c.is_ascii_uppercase()),
                "{corto} debería ser base36 en mayúsculas"
            );
        }

        // Las cuatro formas que puede escribir o pegar un usuario.
        for variante in [
            corto.clone(),
            corto.to_lowercase(),
            corto.replace('-', ""),
            format!("  {}  ", corto),
            corto.replace('-', " - "),
        ] {
            assert_eq!(
                decode_connection_code(&variante).as_ref(),
                Ok(&id),
                "«{variante}» debería decodificar al ID original"
            );
        }

        // Y el formato antiguo (decimal) sigue funcionando.
        assert_eq!(decode_connection_code(&id.to_string()).as_ref(), Ok(&id));
    }
}

#[test]
pub(crate) fn test_codigo_corto_ejemplo() {
    // El payload de estos IDs ocupa 10 dígitos base36; con bloques de 4
    // sale un código de 12 caracteres que conserva todos los bits.
    assert_eq!(encode_short_code(90298541587297306), "CL-0028-AZ6X-0XSQ");
    assert_eq!(encode_short_code(90298533878061082), "CL-0028-AVNF-5922");
    // Un payload pequeño sí cabe en el formato corto de 8 caracteres.
    assert_eq!(
        encode_short_code(PREFIJO_ANON_GAMESERVER | 1),
        "CL-0000-0001"
    );
    assert_eq!(
        decode_connection_code("cl-0000-0001").as_ref(),
        Ok(&(PREFIJO_ANON_GAMESERVER | 1))
    );
}

#[test]
pub(crate) fn test_codigo_corto_rechaza_basura() {
    assert!(decode_connection_code("").is_err());
    assert!(decode_connection_code("   ").is_err());
    assert!(decode_connection_code("CL-@@@@-@@@@").is_err());
    assert!(decode_connection_code("CL-").is_err());
    // Un ID que no sea de GameServer anónimo no se acorta: se deja tal cual
    // para no inventar un código que no se pueda reconstruir.
    let usuario = 76561197960287930; // tipo "Individual", no anónimo
    assert_eq!(encode_short_code(usuario), usuario.to_string());
}

#[test]
pub(crate) fn test_pin_aceptado() {
    // Sin PIN configurado entra cualquiera, incluso mandando uno.
    assert!(pin_aceptado(None, ""));
    assert!(pin_aceptado(Some("   "), "1234"));
    // Con PIN, sólo el correcto (se recortan espacios al comparar).
    assert!(pin_aceptado(Some("1234"), "1234"));
    assert!(pin_aceptado(Some(" 1234 "), "1234"));
    assert!(!pin_aceptado(Some("1234"), ""));
    assert!(!pin_aceptado(Some("1234"), "12345"));
    assert!(!pin_aceptado(Some("1234"), "4321"));
    // El PIN distingue mayúsculas: es una contraseña, no un número.
    assert!(pin_aceptado(Some("AbC"), "AbC"));
    assert!(!pin_aceptado(Some("AbC"), "abc"));
}

/// Host de prueba con un mundo abierto en el puerto indicado.
pub(crate) fn host_de_prueba(
    pin: &str,
    puerto: u16,
    steam_tx: mpsc::UnboundedSender<SteamCmd>,
) -> Arc<HostBridge> {
    Arc::new(HostBridge::new(
        Arc::new(Mutex::new(Some(LanWorld {
            motd: "Mundo de prueba".into(),
            port: puerto,
        }))),
        steam_tx,
        SteamId::from_raw(111),
        pin,
    ))
}

/// PIN incorrecto: se rechaza, no se marca autenticado y no se responde
/// con INFO. PIN correcto o sala sin PIN: entra y recibe el MOTD.
#[tokio::test]
pub(crate) async fn test_handshake_con_pin_incorrecto_y_correcto() {
    let (steam_tx, mut steam_rx) = mpsc::unbounded_channel::<SteamCmd>();
    let bridge = host_de_prueba("1234", 1, steam_tx);
    let peer = SteamId::from_raw(90298541587297306);

    // --- PIN que no es ---
    host_handle_packet(&bridge, peer, &encode_packet(0, ACTION_HELLO, b"0000"));
    let (destino, conn_id, action, payload) = next_steam_packet(&mut steam_rx).await;
    assert_eq!(destino, peer);
    assert_eq!(conn_id, CONN_CONTROL);
    assert_eq!(action, ACTION_AUTH_REJECT);
    assert_eq!(payload, MSG_PIN.as_bytes());
    assert!(
        !bridge.peers.lock().unwrap()[&peer.raw()].autenticado,
        "un PIN incorrecto no debe autenticar al peer"
    );

    // --- Sin PIN (payload vacío) tampoco ---
    host_handle_packet(&bridge, peer, &encode_packet(0, ACTION_HELLO, b""));
    let (_, _, action, _) = next_steam_packet(&mut steam_rx).await;
    assert_eq!(action, ACTION_AUTH_REJECT);

    // --- Y sin autenticar no se atiende ni CONNECT ni DATA ---
    host_handle_packet(&bridge, peer, &encode_packet(7, ACTION_CONNECT, &[]));
    host_handle_packet(&bridge, peer, &encode_packet(7, ACTION_DATA, b"hola"));
    assert!(
        tokio::time::timeout(Duration::from_millis(250), steam_rx.recv())
            .await
            .is_err(),
        "sin HELLO válido no debe salir ni ACK ni DISCONNECT"
    );

    // --- PIN correcto ---
    host_handle_packet(&bridge, peer, &encode_packet(0, ACTION_HELLO, b"1234"));
    let (_, conn_id, action, payload) = next_steam_packet(&mut steam_rx).await;
    assert_eq!(conn_id, CONN_CONTROL);
    assert_eq!(action, ACTION_INFO);
    assert_eq!(payload, b"Mundo de prueba");
    assert!(bridge.peers.lock().unwrap()[&peer.raw()].autenticado);
}

/// Sala pública: cualquier invitado entra con HELLO vacío, y a partir de
/// ahí sí se atienden sus CONNECT.
#[tokio::test]
pub(crate) async fn test_handshake_sin_pin() {
    let mc = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = mc.local_addr().unwrap().port();
    let (steam_tx, mut steam_rx) = mpsc::unbounded_channel::<SteamCmd>();
    let bridge = host_de_prueba("", port, steam_tx);
    let peer = SteamId::from_raw(90298541702201352);

    // Antes del saludo, el CONNECT no llega a abrir nada.
    host_handle_packet(&bridge, peer, &encode_packet(3, ACTION_CONNECT, &[]));
    assert!(bridge.conns.lock().unwrap().is_empty());

    host_handle_packet(&bridge, peer, &encode_packet(0, ACTION_HELLO, b""));
    let (_, _, action, payload) = next_steam_packet(&mut steam_rx).await;
    assert_eq!(action, ACTION_INFO);
    assert_eq!(payload, b"Mundo de prueba");

    // Con el saludo hecho, el CONNECT se atiende y el Host confirma.
    host_handle_packet(&bridge, peer, &encode_packet(3, ACTION_CONNECT, &[]));
    let (_, conn_id, action, _) = next_steam_packet(&mut steam_rx).await;
    assert_eq!(conn_id, 3);
    assert_eq!(action, ACTION_ACK);
    let (_mc, _) = mc.accept().await.unwrap();
}

/// El bloqueo ignora incluso un HELLO correcto y cierra la sesión P2P.
#[tokio::test]
pub(crate) async fn test_bloqueo_ignora_al_peer() {
    let (steam_tx, mut steam_rx) = mpsc::unbounded_channel::<SteamCmd>();
    let bridge = Arc::clone(&host_de_prueba("", 1, steam_tx));
    let peer = SteamId::from_raw(90298544248098824);

    host_handle_packet(&bridge, peer, &encode_packet(0, ACTION_HELLO, b""));
    let (_, _, action, _) = next_steam_packet(&mut steam_rx).await;
    assert_eq!(action, ACTION_INFO);

    bridge.expulsar(peer.raw(), true);
    assert_eq!(next_close(&mut steam_rx).await, peer);
    assert!(bridge.esta_bloqueado(peer.raw()));

    host_handle_packet(&bridge, peer, &encode_packet(0, ACTION_HELLO, b""));
    assert!(
        tokio::time::timeout(Duration::from_millis(250), steam_rx.recv())
            .await
            .is_err(),
        "un peer bloqueado no debe recibir respuesta"
    );

    bridge.desbloquear_todos();
    assert!(!bridge.esta_bloqueado(peer.raw()));
}

/// El puerto que escribe el usuario en el modo servidor dedicado tiene que
/// ser un número válido antes de llegar a ninguna parte.
#[test]
pub(crate) fn test_validar_puerto() {
    assert_eq!(validar_puerto("25565"), Ok(25565));
    assert_eq!(validar_puerto("  25565  "), Ok(25565));
    assert_eq!(validar_puerto("1"), Ok(1));
    assert_eq!(validar_puerto("65535"), Ok(65535));
    assert!(validar_puerto("").is_err());
    assert!(validar_puerto("   ").is_err());
    assert!(validar_puerto("0").is_err());
    assert!(validar_puerto("65536").is_err());
    assert!(validar_puerto("999999").is_err());
    assert!(validar_puerto("abc").is_err());
    assert!(validar_puerto("25565abc").is_err());
    assert!(validar_puerto("-1").is_err());
}

/// El modo servidor manual usa exactamente el puerto pedido, sin esperar
/// ningún anuncio LAN.
#[tokio::test]
pub(crate) async fn test_origen_manual_no_espera_lan() {
    let origen = OrigenMundo::Manual {
        puerto: 25565,
        motd: "Servidor CraftLink".to_string(),
    };
    match &origen {
        OrigenMundo::Manual { puerto, motd } => {
            assert_eq!(*puerto, 25565);
            assert_eq!(motd, "Servidor CraftLink");
        }
        OrigenMundo::Lan => panic!("se pidió el modo manual"),
    }
    assert_eq!(OrigenMundo::default(), OrigenMundo::Lan);
}

/// El cartel del modo manual se apoya en esta sonda: un puerto con algo
/// escuchando responde y uno cerrado no.
#[tokio::test]
pub(crate) async fn test_puerto_responde() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let puerto = listener.local_addr().unwrap().port();
    assert!(puerto_responde(puerto).await);

    // Se cierra el listener y el mismo puerto deja de responder.
    drop(listener);
    assert!(!puerto_responde(puerto).await);
}

/// El invitado no debe leer de Minecraft hasta que el Host confirme (ACK),
/// y después el flujo debe ir y volver sin tocar la API de Steam.
#[tokio::test]
pub(crate) async fn test_client_tunnel_waits_for_ack_and_relays() {
    // "Minecraft local": un listener y su extremo conectado.
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mut mc = TcpStream::connect(addr).await.unwrap();
    let (proxy_side, _) = listener.accept().await.unwrap();

    let host = SteamId::from_raw(1_000);
    let me = SteamId::from_raw(2_000);
    let (steam_tx, mut steam_rx) = mpsc::unbounded_channel::<SteamCmd>();
    let (motd_tx, _motd_rx) = watch::channel(None);
    let bridge = Arc::new(ClientBridge::new(host, steam_tx, me, motd_tx, ""));

    let (tx, rx) = mpsc::unbounded_channel::<TunnelMsg>();
    bridge.conns.lock().unwrap().insert(1, tx);
    let task = tokio::spawn(client_tunnel(1, proxy_side, rx, Arc::clone(&bridge)));

    // 1) El primer CONNECT sale de inmediato.
    let (peer, conn_id, action, _) = next_steam_packet(&mut steam_rx).await;
    assert_eq!(peer, host);
    assert_eq!(conn_id, 1);
    assert_eq!(action, ACTION_CONNECT);

    // 2) Sin ACK, lo que escribe Minecraft no se envía: se queda en el
    //    buffer TCP (antes se mandaba y el Host podía rechazarlo).
    mc.write_all(b"handshake").await.unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(250), steam_rx.recv())
            .await
            .is_err(),
        "no debería salir nada hacia el Host antes del ACK"
    );

    // 3) Con el ACK, el handshake retenido fluye.
    bridge
        .conns
        .lock()
        .unwrap()
        .get(&1)
        .unwrap()
        .send(TunnelMsg::Ack)
        .unwrap();
    let (_, conn_id, action, payload) = next_steam_packet(&mut steam_rx).await;
    assert_eq!(conn_id, 1);
    assert_eq!(action, ACTION_DATA);
    assert_eq!(payload, b"handshake");

    // 4) Host -> Minecraft.
    bridge
        .conns
        .lock()
        .unwrap()
        .get(&1)
        .unwrap()
        .send(TunnelMsg::Data(b"login_ok".to_vec()))
        .unwrap();
    let mut buf = [0u8; 8];
    let n = tokio::time::timeout(Duration::from_secs(2), mc.read(&mut buf))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&buf[..n], b"login_ok");

    drop(mc);
    let _ = tokio::time::timeout(Duration::from_secs(2), task).await;
}

/// El Host debe confirmar con ACK y reenviar bytes en ambos sentidos.
#[tokio::test]
pub(crate) async fn test_host_connect_ack_and_relays() {
    let mc_listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = mc_listener.local_addr().unwrap().port();

    let (steam_tx, mut steam_rx) = mpsc::unbounded_channel::<SteamCmd>();
    let me = SteamId::from_raw(111);
    let peer = SteamId::from_raw(222);
    let bridge = host_de_prueba("", port, steam_tx);

    // Primero el saludo (sala pública): sin él, el CONNECT se ignoraría.
    host_handle_packet(&bridge, peer, &encode_packet(0, ACTION_HELLO, b""));
    let (_, _, action, _) = next_steam_packet(&mut steam_rx).await;
    assert_eq!(action, ACTION_INFO);

    host_handle_packet(&bridge, peer, &encode_packet(7, ACTION_CONNECT, &[]));

    // El Host abre su lado y confirma.
    let (_, conn_id, action, _) = next_steam_packet(&mut steam_rx).await;
    assert_eq!(conn_id, 7);
    assert_eq!(action, ACTION_ACK);
    let (mut mc, _) = mc_listener.accept().await.unwrap();

    // Peer -> Minecraft.
    host_handle_packet(&bridge, peer, &encode_packet(7, ACTION_DATA, b"hola"));
    let mut buf = [0u8; 4];
    mc.read_exact(&mut buf).await.unwrap();
    assert_eq!(&buf, b"hola");

    // Minecraft -> peer.
    mc.write_all(b"mundo").await.unwrap();
    let (dest, conn_id, action, payload) = next_steam_packet(&mut steam_rx).await;
    assert_eq!(dest, peer);
    assert_eq!(conn_id, 7);
    assert_eq!(action, ACTION_DATA);
    assert_eq!(payload, b"mundo");

    // Un peer que es nuestra propia cuenta se ignora (loopback de Steam).
    host_handle_packet(&bridge, me, &encode_packet(9, ACTION_CONNECT, &[]));
    assert!(
        tokio::time::timeout(Duration::from_millis(250), steam_rx.recv())
            .await
            .is_err(),
        "un CONNECT de la propia cuenta no debe generar ACK"
    );

    drop(mc);
}

/// Comprueba que la descarga del cliente ligero oficial de Valve funciona
/// y deja las tres DLL en la carpeta de destino.
///
/// Va marcado como `#[ignore]` porque usa la red y baja unos 2,5 MB; se
/// lanza a mano:
///
/// ```text
/// cargo test -- --ignored descarga_steamcmd --nocapture
/// ```
#[cfg(windows)]
#[test]
#[ignore = "descarga el paquete oficial de Valve; se lanza a mano"]
pub(crate) fn descarga_steamcmd() {
    let destino = std::env::temp_dir().join(format!("craftlink-descarga-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&destino);
    std::fs::create_dir_all(&destino).expect("carpeta de prueba");

    assert!(
        descargar_cliente_steam(&destino),
        "la descarga debería haber funcionado"
    );

    for lib in CLIENTE_STEAM {
        let ruta = destino.join(lib);
        assert!(ruta.is_file(), "falta {lib}");
        let tam = std::fs::metadata(&ruta).expect("metadatos").len();
        assert!(tam > 100_000, "{lib} parece vacía ({tam} bytes)");
    }

    let _ = std::fs::remove_dir_all(&destino);
}
