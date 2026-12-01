//! Constantes de afinado: tiempos, puertos y tamaños de trozo.

use std::net::Ipv4Addr;
use std::time::Duration;

/// AppID de "Spacewar": el AppID público de pruebas de Steam. Cualquier cuenta
/// puede usarlo, y su red P2P/Relay funciona sin publicar nada en la tienda.
pub(crate) const APP_ID: u32 = 480;

/// Grupo multicast que usa Minecraft para el descubrimiento de mundos LAN.
pub(crate) const MC_MULTICAST_ADDR: Ipv4Addr = Ipv4Addr::new(224, 0, 2, 60);
/// Puerto multicast fijo de Minecraft (no se puede cambiar).
pub(crate) const MC_MULTICAST_PORT: u16 = 4445;

/// Sufijo que añadimos al MOTD en el anuncio falso del invitado. Sirve además
/// para que el Host ignore anuncios generados por CraftLink (y no confunda el
/// proxy de un invitado con un mundo real si ambos corren en la misma máquina).
pub(crate) const LAN_SUFFIX: &str = " (Vía Steam)";

/// Frecuencia con la que el hilo de Steam ejecuta callbacks y vacía colas.
///
/// 12 ms parecían inofensivos, pero cada paquete del túnel cruza dos veces
/// este hilo (ida y vuelta entre invitado y Host): con 12 ms el retardo añadido
/// medido era de ~37 ms por vuelta. A 2 ms baja a ~10 ms, que para un juego de
/// bloques es la diferencia entre «se nota» y «no se nota». El coste es un hilo
/// que despierta 500 veces por segundo haciendo dos consultas a Steam.
pub(crate) const STEAM_PUMP_INTERVAL: Duration = Duration::from_millis(2);

/// Tiempo máximo que esperamos a que Valve nos asigne la cuenta anónima.
pub(crate) const LOGON_TIMEOUT: Duration = Duration::from_secs(40);

/// Trozo máximo de flujo TCP que metemos en un paquete P2P. Muy por debajo del
/// límite de Steam y del MTU del relay, para que la latencia sea buena.
pub(crate) const TCP_CHUNK_SIZE: usize = 32 * 1024;

/// Cada cuánto re-anunciamos el mundo falso al Minecraft del invitado.
pub(crate) const ANNOUNCE_INTERVAL: Duration = Duration::from_millis(1500);

/// Cada cuánto reintenta el invitado su CONNECT mientras el Host no confirma.
pub(crate) const CONNECT_RETRY: Duration = Duration::from_millis(700);

/// Cuánto espera el invitado la confirmación del Host antes de rendirse.
pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
