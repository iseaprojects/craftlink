# Arquitectura de CraftLink

Documento técnico de cómo está construido CraftLink 0.5.0: procesos, hilos,
protocolo, transporte, rutas y telemetría. Está pensado para quien vaya a tocar
el código, no para quien sólo quiera jugar (para eso, [`../README.md`](../README.md)).

- [1. Vista general](#1-vista-general)
- [2. Hilos y canales](#2-hilos-y-canales)
- [3. Protocolo CraftLink](#3-protocolo-craftlink)
- [4. Anuncio LAN de Minecraft](#4-anuncio-lan-de-minecraft)
- [5. Transporte SDR](#5-transporte-sdr)
- [6. Rutas y SmartRoute](#6-rutas-y-smartroute)
- [7. Host](#7-host)
- [8. Invitado](#8-invitado)
- [9. Telemetría y ventana](#9-telemetría-y-ventana)
- [10. Código corto de sala](#10-código-corto-de-sala)
- [11. Decisiones y compromisos](#11-decisiones-y-compromisos)
- [12. Idiomas](#12-idiomas)
- [13. Pruebas](#13-pruebas)

## 1. Vista general

Un solo binario hace de Host o de Invitado; el rol lo elige el usuario. El
programa se organiza en dos capas:

| Capa | Archivo | Responsabilidad |
|---|---|---|
| Aplicación | `src/main.rs` | Punto de entrada: documentación del crate, macros, cableado de módulos y `main()`. |
| Ventana | `src/gui.rs` | `eframe`/`egui`: pinta el estado y manda órdenes; no toca la red. |
| Modos | `src/host.rs`, `src/guest.rs`, `src/app.rs` | Sesiones Host/Invitado y puente con la ventana. |
| Aplicación | `src/protocol.rs`, `src/lan.rs`, `src/state.rs`, `src/config.rs` | Paquetes y códigos, anuncio LAN, estado compartido y constantes. |
| Arranque | `src/steam.rs`, `src/console.rs`, `src/cli.rs` | Cliente de Steam, consola y modo `--cli`. |
| Transporte | `src/sockets.rs` | `ISteamNetworkingSockets`: dos puertos virtuales, medición de rutas, búferes, cola de reintento y telemetría del enlace. |

La capa de aplicación **no habla con Steam directamente**: manda `SteamCmd` y
recibe `SteamEvent` por canales. Eso permite que la ventana, el proxy y el
transporte vivan en hilos distintos sin compartir estado mutable.

## 2. Hilos y canales

```text
┌──────────────────────────────┐        ┌──────────────────────────────┐
│ Hilo principal               │        │ Hilo de Steam                │
│  · eframe/egui (o consola)   │        │  · pump de callbacks (2 ms)  │
│  · tokio runtime             │◄──────►│  · sockets.rs                │
│    - proxy TCP del invitado  │ SteamCmd│  · dos vports por peer       │
│    - túneles del Host        │/SteamEvt│  · PING/PONG, SmartRoute     │
└──────────────────────────────┘        └──────────────────────────────┘
               │
               ▼
        ESTADO_UI (Mutex)  ← telemetría ya formateada para pintar
```

- **Hilo principal**: en modo ventana corre `eframe`; en modo `--cli` corre un
  bucle de lectura de órdenes. En ambos casos hay un runtime de Tokio
  multi-hilo para el proxy y los túneles, y `SALIDA_VENTANA` redirige los
  `emit!` al panel de registro o a la consola.
- **Hilo de Steam**: `steamworks::Server` no es `Send` en la práctica, así que
  vive en su propio hilo con un *pump* de callbacks cada **2 ms**
  (`STEAM_PUMP_INTERVAL`). Ese intervalo marca el retardo añadido al túnel; con
  12 ms se medían ~37 ms de más, con 2 ms ~10 ms.
- **`SteamCmd`**: `AbrirSala`, `Conectar`, `FijarModo`, `Recalibrar`, `Cerrar`,
  `Expulsar`, `Bloquear`… Órdenes puntuales desde la UI.
- **`SteamEvent`**: `Enlace` (ruta/métricas de un peer), `Log`, `Codigo`,
  `Fase`… La UI no consulta Steam: consume eventos.
- **`ESTADO_UI`**: `Mutex` con la fase, el código, las filas de peers y la
  telemetría del invitado, ya en texto. La ventana sólo lee y pinta.

## 3. Protocolo CraftLink

Cada paquete que viaja por el túnel empieza por una cabecera de **5 bytes**:

```text
[ ConnID: u32 LE ][ Acción: u8 ][ payload… ]
```

| Acción | Valor | Dirección | Payload |
|---|---|---|---|
| `CONNECT` | 0 | Invitado → Host | vacío; abre un `ConnID` nuevo |
| `DATA` | 1 | ambos | bytes de la conexión TCP |
| `DISCONNECT` | 2 | ambos | vacío |
| `ACK` | 3 | Host → Invitado | vacío; el TCP del Host ya está abierto |
| `HELLO` | 4 | Invitado → Host | PIN en UTF-8 (puede ir vacío) |
| `INFO` | 5 | Host → Invitado | MOTD del mundo en UTF-8 |
| `PING` | 6 | ambos | `u64` monotónico en ms |
| `PONG` | 7 | ambos | el mismo `u64` |
| `RECHAZO` | 8 | Host → Invitado | motivo (`MSG_PIN`) |

- **`ConnID`** identifica una conexión TCP de Minecraft. La lista de servidores
  y el juego en sí son dos conexiones distintas, así que son dos `ConnID`.
- **`CONN_CONTROL` (0)** está reservado para `HELLO`, `INFO`, `PING`, `PONG` y
  `RECHAZO`; nunca lleva datos de juego. Los `ConnID` de datos empiezan en 1.
- **`HELLO` es la autenticación**: el Host no atiende `CONNECT` ni `DATA` de un
  peer que no lo haya pasado. Si el PIN no cuadra, responde `RECHAZO` y el
  invitado deja de reintentar (`bridge.rechazado`).
- **`ACK` es un handshake, no control de flujo**: el Host confirma que su
  `TcpStream` contra `127.0.0.1:<puerto>` está abierto antes de que el invitado
  empiece a mandar datos. El control de flujo real lo ponen TCP en los extremos
  y el canal fiable de Steam en medio.
- Los datos se leen en bloques de **32 KiB** (`TCP_CHUNK_SIZE`), el tamaño que
  mejor equilibra latencia y sobrecarga en el canal fiable.

## 4. Anuncio LAN de Minecraft

Minecraft publica cada mundo abierto en LAN con un datagrama a
`224.0.2.60:4445`:

```text
[MOTD]\x00[AD]\x00[puerto]\x00[otros…]
```

- **Host**: se une al grupo multicast en la IPv4 principal (no en loopback) y
  parsea el anuncio cada **1,5 s** para conocer puerto y MOTD. Si el usuario
  elige puerto manual, se salta el anuncio y usa `127.0.0.1:<puerto>`.
- **Invitado**: emite el mismo formato cada 1,5 s desde su IPv4 LAN, con el
  nombre real del mundo y el sufijo «(Vía Steam)». Por eso Minecraft lo lista
  como un mundo LAN más. El socket escucha en `0.0.0.0` porque el cliente LAN
  deduce la IP del servidor del **origen** del datagrama: si saliera de
  `127.0.0.1`, Minecraft no podría conectar.
- En Windows, un socket atado a `127.0.0.1` no puede ni emitir multicast
  (`WSAENETUNREACH`); de ahí que el anuncio use la interfaz real.

## 5. Transporte SDR

`sockets.rs` envuelve la API nativa con `steamworks-sys` porque los *wrappers*
seguros del crate no exponen ni los flags de ruta ni `GetConnectionInfo`.

### Dos puertos virtuales

| vport | ICE | Uso |
|---|---|---|
| 0 | `P2PTransportICEEnable = 3` | Prefiere la ruta directa; si no hay, cae al relay. |
| 1 | `P2PTransportICEEnable = 0` | Sólo relay SDR. Es la referencia de SmartRoute. |

El Host abre un `CreateListenSocketP2P` por vport; el Invitado abre una conexión
por vport y decide cuál deja activa. En «Solo Directo» el vport 0 añade
`P2PTransportSDRPenalty = 100000`, de modo que Steam sólo usa relay si no existe
ninguna ruta directa posible.

### Ajustes globales

| Ajuste | Valor | Motivo |
|---|---|---|
| `IP_AllowWithoutAuth` | 1 | Dos `AnonGameServer` no tienen ticket que presentar; sin esto las conexiones se quedan en «conectando». |
| `SendBufferSize` | 8 MiB | Con 512 KiB, cargar chunks desbordaba y Steam descartaba (`k_EResultLimitExceeded`, código 25). Se calcula como ritmo/4, entre 4 y 32 MiB. |
| `RecvBufferSize` | 4 MiB | Absorbe ráfagas de bajada sin perder paquetes (ritmo/8, entre 2 y 16 MiB). |
| `SendRateMin` / `SendRateMax` | 32 MiB/s | El límite por conexión de Valve son 256 KiB/s. En este SDK los dos valores son el ritmo manual (no se estima solo): se ponen altos porque el túnel lleva TCP y la congestión real la regula TCP. `CRAFTLINK_MBPS` lo cambia (1–1024); `0` vuelve a Valve. |

Además, cada conexión usa `ReliableNoNagle`, que evita esperar a llenar el
paquete y recorta el retardo.

### Cola de reintento

`enviar_crudo` intenta `SendMessageToConnection`. Si Steam devuelve
`k_EResultLimitExceeded`, el paquete no se descarta: se apunta a una cola por
conexión (máximo **32 MiB**) y se reintenta en el siguiente ciclo. Si la cola se
llena, la conexión se cierra con un aviso en el registro: es preferible un corte
visible a una pérdida silenciosa que corrompa el mundo.

## 6. Rutas y SmartRoute

`RouteScore` resume una medición:

```text
mediana  = RTT típico de las muestras útiles (ms)
jitter   = media de |rtt[i] − rtt[i−1]|
perdidas = sondas sin respuesta
score    = mediana + 2,0 · jitter + 80,0 · perdidas
```

La sonda manda **6 PING** separados **150 ms**, descarta el primero
(calentamiento de la conexión) y espera hasta **900 ms** de margen para los
restantes.

Regla de decisión: la ruta directa gana por defecto; el relay sólo se queda si

```text
score_relay + 15,0 <= score_directa   Y
score_relay        <= score_directa · 0,88
```

Las dos condiciones evitan cambiar de ruta por ruido de medida. Si el vport 0 ya
salió por relay (red sin P2P), se ahorra la segunda medición y se usa el relay
directamente.

Estados de una sesión de invitado (`Seleccion` / `Paso`): `Conectando{vport}` →
`Midiendo{vport}` → `Comparando` → `Activa{vport}`. `FijarModo` reinicia la
selección cerrando los vports que ya no hacen falta; la sesión TCP de Minecraft
se mantiene porque vive en la capa de aplicación, no en la conexión SDR.

## 7. Host

- Abre los dos `CreateListenSocketP2P` y espera `SteamEvent::Enlace`.
- Mantiene por peer: conexiones SDR, `autenticado` (HELLO), `bloqueado`,
  `conexiones` de Minecraft (`HashMap<(peer, ConnID), mpsc::Sender<TunnelMsg>>`).
- Cada `CONNECT` crea un `TcpStream` contra `127.0.0.1:<puerto del mundo>` y una
  tarea `host_tunnel` que copia en los dos sentidos.
- `PIN` se compara en `HELLO`; `Expulsar` cierra con motivo `1001` y `Bloquear`
  con `1002`, y a partir de ahí el Host ignora todo lo de ese peer.
- El mundo puede venir del anuncio LAN o de un puerto manual; en el segundo caso
  se comprueba cada 3 s si el puerto responde para cambiar el estado de la
  ventana entre 🟢 y 🟡.

## 8. Invitado

- Levanta el proxy en `TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0))` y publica
  `127.0.0.1:<puerto>` en la ventana.
- Anuncia el mundo falso `"<MOTD> (Vía Steam)"` a `224.0.2.60:4445` cada 1,5 s.
- Cada conexión TCP entrante del proxy recibe un `ConnID`, se manda `CONNECT`,
  se espera `ACK`/`DATA` y se copia en los dos sentidos con `guest_tunnel`.
- Si el Host cierra con `RECHAZO`, el invitado marca `rechazado` y deja de
  abrir túneles nuevos; la ventana lo dice sin rodeos.
- `FijarModo` sólo se manda cuando hay sesión; el núcleo reconecta por el vport
  adecuado y el proxy sigue escuchando en el mismo puerto.

## 9. Telemetría y ventana

- El transporte mide el RTT de su propio `PING`/`PONG` cada **2 s** por conexión
  y lo publica en `SteamEvent::Enlace` junto con la ruta (`relay`, `pop`,
  `extremo`) leída de `GetConnectionInfo`.
- `MetricasCliente` (invitado) y `FilaPeer` (Host) calculan KB/s con la
  diferencia de bytes entre muestras y el tiempo transcurrido; el total es
  acumulativo desde que arranca la sesión.
- La ventana sólo lee `ESTADO_UI` una vez por repintado: no hay *locks* entre la
  UI y la red más allá de ese `Mutex` de estado ya formateado.
- Mientras un `FijarModo` está en tránsito, la tarjeta muestra
  «Cambiando a «modo»…» en lugar de la ruta vieja (que era lo que hacía parecer
  que el cambio no surtía efecto). El aviso desaparece cuando la ruta publicada
  coincide con la pedida, o a los 8 s.

## 10. Código corto de sala

El SteamID de un `AnonGameServer` tiene 12 bits fijos (universo público + tipo)
y **52 bits útiles** (`Instance` + `AccountID`). CraftLink los codifica en
**12 caracteres base36** agrupados de cuatro en cuatro:

```text
CL-0000-9C8B-7A6D   ⇄   90200000000000002
```

La lectura tolera mayúsculas, minúsculas y que se pegue sin guiones. Como el
SteamID cambia en cada ejecución, el código no se guarda ni se reutiliza.

## 11. Decisiones y compromisos

- **Sin TUN/TAP**: un driver de red virtual daría transparencia total, pero
  exige permisos de administrador, instalación y soporte por plataforma. El
  proxy TCP + anuncio falso cubre el 100 % de lo que Minecraft Java necesita.
- **Dos vports en vez de uno**: permite medir la ruta real en lugar de suponerla
  y da al usuario un botón para forzar relay cuando su red bloquea el P2P.
- **API nativa de sockets**: los *wrappers* de `steamworks` esconden
  `P2PTransportICEEnable`, `P2PTransportSDRPenalty` y `GetConnectionInfo`; sin
  ellos no hay ni modos ni telemetría real.
- **Cola de reintento en vez de búfer más grande**: un búfer mayor sólo retrasa
  el problema; la cola conserva el orden y avisa cuando ya no puede más.
- **AppID 480**: el de pruebas de Valve, sin cuenta ni Steam abierto. Es lo que
  permite que la herramienta sea «doble clic y jugar».
- **Una sola ventana y un solo binario**: el modo `--cli` reutiliza exactamente
  el mismo núcleo, así que cualquier función nueva aparece en los dos.

## 12. Idiomas

Los textos visibles —ventana, consola, registro y mensajes de error— están en
**inglés** dentro del código y pasan por `src/i18n.rs` antes de mostrarse. El
español vive en `locales/es.tsv`; añadir otro idioma es copiar ese archivo,
traducir la segunda columna y registrarlo en `IDIOMAS` (ver
[`locales/README.md`](../locales/README.md)).

- `t!("texto")` traduce un texto fijo; `tf!("texto {}", valor)` traduce y
  formatea. `emit!` y `emit_err!` traducen su plantilla solas, incluidas las
  que no llevan datos.
- El idioma activo es un índice atómico (`ACTIVO`); las tablas se cargan una
  vez (`OnceLock<Vec<HashMap<…>>>`) y una clave que falte devuelve el original,
  así que una traducción incompleta nunca deja la interfaz en blanco.
- `linea_dinamica` recupera los valores del texto ya formateado a partir de los
  trozos fijos de la plantilla y los vuelve a insertar en la traducción. Por
  eso las traducciones conservan el orden de los huecos: si no encajan, la
  línea se queda en inglés en vez de salir a medias.
- Orden de resolución al arrancar: `--lang`/`--idioma`, `CRAFTLINK_IDIOMA`,
  `idioma=` en `craftlink.cfg`, idioma del sistema (registro de Windows o
  `LC_ALL`/`LC_MESSAGES`/`LANG`) y, si no hay nada, inglés. La elección del
  usuario se guarda en `craftlink.cfg`, junto al ejecutable.
- Los motivos de cierre que viajan por la red (`TEXTO_EXPULSADO`,
  `TEXTO_BLOQUEADO`) y el PIN (`MSG_PIN`) son constantes de protocolo y se
  guardan siempre en español; `motivo_visible` los traduce al mostrarlos.

## 13. Pruebas

- `cargo test`: 39 tests de protocolo (ida y vuelta, paquetes cortos), parseo
  del anuncio LAN, códigos cortos, PIN, puertos, puntuación de rutas y el motor
  de idiomas (cobertura del catálogo, huecos, claves repetidas y cambio de
  idioma).

- `descarga_steamcmd` está marcado `#[ignore]` porque descarga ~15 MB; se lanza
  a mano con `cargo test -- --ignored`.
- `src/bin/gsprobe.rs` es una sonda de laboratorio para comprobar si dos
  `GameServer` anónimos se hablan por P2P sin cuenta ni Steam abierto.
- Pruebas de extremo a extremo (fuera del repo): dos instancias reales contra
  Steam, cubriendo PIN, LAN, relay, expulsar, bloquear, cambio de modo,
  multi-jugador, cambio de PIN, desbloqueo, carga y latencia.
