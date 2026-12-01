# CraftLink architecture

Technical document of how CraftLink 0.6.0 is built: processes, threads,
protocol, transport, routes and telemetry. It is meant for whoever is going to
touch the code, not for whoever just wants to play (for that, see
[`../README.md`](../README.md)).

- [1. Overview](#1-overview)
- [2. Threads and channels](#2-threads-and-channels)
- [3. CraftLink protocol](#3-craftlink-protocol)
- [4. Minecraft LAN announcement](#4-minecraft-lan-announcement)
- [5. SDR transport](#5-sdr-transport)
- [6. Routes and SmartRoute](#6-routes-and-smartroute)
- [7. Host](#7-host)
- [8. Guest](#8-guest)
- [9. Telemetry and window](#9-telemetry-and-window)
- [10. Short room code](#10-short-room-code)
- [11. Decisions and trade-offs](#11-decisions-and-trade-offs)
- [12. Languages](#12-languages)
- [13. Tests](#13-tests)

## 1. Overview

A single binary is either the Host or the Guest; the user picks the role. The
program is organised in layers:

| Layer | File | Responsibility |
|---|---|---|
| Entry point | `src/main.rs` | Crate docs, macros, module wiring and `main()`. |
| Window | `src/gui.rs` | `eframe`/`egui`: paints the state and sends orders; it does not touch the network. |
| Modes | `src/host.rs`, `src/guest.rs`, `src/app.rs` | Host/Guest sessions and the bridge to the window. |
| Application | `src/protocol.rs`, `src/lan.rs`, `src/state.rs`, `src/config.rs` | Packets and codes, LAN announcement, shared state and constants. |
| Startup | `src/steam.rs`, `src/console.rs`, `src/cli.rs`, `src/update.rs` | Steam client, console, `--cli` mode and the GitHub release check. |
| Transport | `src/sockets.rs` | `ISteamNetworkingSockets`: two virtual ports, route measurement, buffers, retry queue and link telemetry. |

The application layer **does not talk to Steam directly**: it sends `SteamCmd`
and receives `SteamEvent` over channels. That lets the window, the proxy and the
transport live on different threads without sharing mutable state.

When the embedded Steam client is taken from an installed Steam, the files are
placed **hardlink → symlink → copy**. The source is canonicalised first: a
relative `steamclient.so -> linux64/steamclient.so` or a `~/.steam/steam` that
is itself a symlink would otherwise leave a dangling link in the program's
folder. A broken destination left by an earlier attempt is removed before
trying again.

## 2. Threads and channels

```text
┌──────────────────────────────┐        ┌──────────────────────────────┐
│ Main thread                  │        │ Steam thread                 │
│  · eframe/egui (or console)  │        │  · callback pump (2 ms)      │
│  · tokio runtime             │◄──────►│  · sockets.rs                │
│    - guest TCP proxy         │SteamCmd│  · two vports per peer       │
│    - Host tunnels            │/SteamEvt│  · PING/PONG, SmartRoute    │
└──────────────────────────────┘        └──────────────────────────────┘
               │
               ▼
        ESTADO_UI (Mutex)  ← telemetry already formatted for painting
```

- **Main thread**: in window mode it runs `eframe`; in `--cli` mode it runs an
  order-reading loop. In both cases there is a multi-thread Tokio runtime for
  the proxy and the tunnels, and `SALIDA_VENTANA` redirects `emit!` to the log
  panel or the console.
- **Steam thread**: `steamworks::Server` is not `Send` in practice, so it lives
  on its own thread with a callback *pump* every **2 ms**
  (`STEAM_PUMP_INTERVAL`). That interval sets the delay added to the tunnel:
  with 12 ms it measured ~37 ms extra, with 2 ms ~10 ms.
- **`SteamCmd`**: `AbrirSala`, `Conectar`, `FijarModo`, `Recalibrar`, `Cerrar`,
  `Expulsar`, `Bloquear`… One-off orders from the UI.
- **`SteamEvent`**: `Enlace` (route/metrics of a peer), `Log`, `Codigo`,
  `Fase`… The UI does not poll Steam: it consumes events.
- **Update thread**: one detached thread at startup, only in window mode. It
  asks GitHub for the latest release tag, compares it with `CARGO_PKG_VERSION`
  and, if it is newer, leaves a `Actualizacion` in a `Mutex<Option<…>>` that the
  window reads when painting. No UI code waits for it.
- **`ESTADO_UI`**: `Mutex` with the phase, the code, the peer rows and the guest
  telemetry, already as text. The window only reads and paints.

## 3. CraftLink protocol

Every packet that travels through the tunnel starts with a **5-byte** header:

```text
[ ConnID: u32 LE ][ Action: u8 ][ payload… ]
```

| Action | Value | Direction | Payload |
|---|---|---|---|
| `CONNECT` | 0 | Guest → Host | empty; opens a new `ConnID` |
| `DATA` | 1 | both | bytes of the TCP connection |
| `DISCONNECT` | 2 | both | empty |
| `ACK` | 3 | Host → Guest | empty; the Host's TCP stream is already open |
| `HELLO` | 4 | Guest → Host | PIN in UTF-8 (may be empty) |
| `INFO` | 5 | Host → Guest | world MOTD in UTF-8 |
| `PING` | 6 | both | monotonic `u64` in ms |
| `PONG` | 7 | both | the same `u64` |
| `RECHAZO` | 8 | Host → Guest | reason (`MSG_PIN`) |

- **`ConnID`** identifies a Minecraft TCP connection. The server list and the
  game itself are two different connections, so they are two `ConnID`s.
- **`CONN_CONTROL` (0)** is reserved for `HELLO`, `INFO`, `PING`, `PONG` and
  `RECHAZO`; it never carries game data. Data `ConnID`s start at 1.
- **`HELLO` is the authentication**: the Host ignores `CONNECT` and `DATA` from
  a peer that has not passed it. If the PIN does not match, it replies
  `RECHAZO` and the guest stops retrying (`bridge.rechazado`).
- **`ACK` is a handshake, not flow control**: the Host confirms that its
  `TcpStream` to `127.0.0.1:<port>` is open before the guest starts sending
  data. Real flow control is provided by TCP at both ends and by Steam's
  reliable channel in the middle.
- Data is read in **32 KiB** blocks (`TCP_CHUNK_SIZE`), the size that best
  balances latency and overhead on the reliable channel.

## 4. Minecraft LAN announcement

Minecraft publishes every world opened to LAN with a datagram to
`224.0.2.60:4445`:

```text
[MOTD]\x00[AD]\x00[port]\x00[others…]
```

- **Host**: joins the multicast group on the primary IPv4 (not loopback) and
  parses the announcement every **1.5 s** to learn the port and MOTD. If the
  user picks a manual port, the announcement is skipped and
  `127.0.0.1:<port>` is used.
- **Guest**: emits the same format every 1.5 s from its LAN IPv4, with the real
  world name and the “(via Steam)” suffix. That is why Minecraft lists it as
  just another LAN world. The socket listens on `0.0.0.0` because the LAN
  client derives the server IP from the datagram's **source**: if it came from
  `127.0.0.1`, Minecraft would not be able to connect.
- On Windows, a socket bound to `127.0.0.1` cannot even emit multicast
  (`WSAENETUNREACH`); hence the announcement uses the real interface.

## 5. SDR transport

`sockets.rs` wraps the native API with `steamworks-sys` because the crate's
safe wrappers expose neither the route flags nor `GetConnectionInfo`.

### Two virtual ports

| vport | ICE | Use |
|---|---|---|
| 0 | `P2PTransportICEEnable = 3` | Prefers the direct route; falls back to relay if there is none. |
| 1 | `P2PTransportICEEnable = 0` | SDR relay only. It is SmartRoute's reference. |

The Host opens one `CreateListenSocketP2P` per vport; the Guest opens one
connection per vport and decides which one to keep active. In “Direct only”,
vport 0 adds `P2PTransportSDRPenalty = 100000`, so Steam only uses relay when
there is no possible direct route.

### Global settings

| Setting | Value | Why |
|---|---|---|
| `IP_AllowWithoutAuth` | 1 | Two `AnonGameServer`s have no ticket to present; without this, connections stay in “connecting”. |
| `SendBufferSize` | 8 MiB | With 512 KiB, loading chunks overflowed and Steam dropped data (`k_EResultLimitExceeded`, code 25). Computed as rate/4, between 4 and 32 MiB. |
| `RecvBufferSize` | 4 MiB | Absorbs downstream bursts without losing packets (rate/8, between 2 and 16 MiB). |
| `SendRateMin` / `SendRateMax` | 32 MiB/s | Valve's per-connection limit is 256 KiB/s. In this SDK both values are the manual rate (it is not estimated automatically): they are set high because the tunnel carries TCP and real congestion is regulated by TCP. `CRAFTLINK_MBPS` changes it (1–1024); `0` goes back to Valve. |

In addition, every connection uses `ReliableNoNagle`, which avoids waiting to
fill the packet and cuts the delay.

### Retry queue

`enviar_crudo` tries `SendMessageToConnection`. If Steam returns
`k_EResultLimitExceeded`, the packet is not dropped: it is appended to a
per-connection queue (maximum **32 MiB**) and retried on the next cycle. If the
queue fills up, the connection is closed with a warning in the log: a visible
cut is preferable to silent loss that corrupts the world.

## 6. Routes and SmartRoute

`RouteScore` summarises a measurement:

```text
median   = typical RTT of the useful samples (ms)
jitter   = mean of |rtt[i] − rtt[i−1]|
loss     = probes without a response
score    = median + 2.0 · jitter + 80.0 · loss
```

The probe sends **6 PINGs** **150 ms** apart, discards the first one
(connection warm-up) and allows up to **900 ms** of margin for the rest.

Decision rule: the direct route wins by default; relay only stays if

```text
score_relay + 15.0 <= score_direct   AND
score_relay        <= score_direct · 0.88
```

Both conditions prevent switching routes because of measurement noise. If vport
0 already came out through relay (a network without P2P), the second
measurement is skipped and relay is used directly.

States of a guest session (`Seleccion` / `Paso`): `Conectando{vport}` →
`Midiendo{vport}` → `Comparando` → `Activa{vport}`. `FijarModo` restarts the
selection by closing the vports that are no longer needed; the Minecraft TCP
session is kept because it lives in the application layer, not in the SDR
connection.

## 7. Host

- Opens both `CreateListenSocketP2P`s and waits for `SteamEvent::Enlace`.
- Keeps per peer: SDR connections, `autenticado` (HELLO), `bloqueado`,
  Minecraft `conexiones` (`HashMap<(peer, ConnID), mpsc::Sender<TunnelMsg>>`).
- Every `CONNECT` creates a `TcpStream` to `127.0.0.1:<world port>` and a
  `host_tunnel` task that copies in both directions.
- `PIN` is compared in `HELLO`; `Expulsar` closes with reason `1001` and
  `Bloquear` with `1002`, and from then on the Host ignores everything from that
  peer.
- The world can come from the LAN announcement or from a manual port; in the
  second case the port is checked every 3 s to switch the window state between
  🟢 and 🟡.

## 8. Guest

- Brings up the proxy on `TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0))` and
  publishes `127.0.0.1:<port>` in the window.
- Announces the fake world `"<MOTD> (via Steam)"` to `224.0.2.60:4445` every
  1.5 s.
- Every incoming TCP connection on the proxy gets a `ConnID`, sends `CONNECT`,
  waits for `ACK`/`DATA` and copies in both directions with `guest_tunnel`.
- If the Host closes with `RECHAZO`, the guest sets `rechazado` and stops
  opening new tunnels; the window says so plainly.
- `FijarModo` is only sent when there is a session; the core reconnects on the
  right vport and the proxy keeps listening on the same port.

## 9. Telemetry and window

- The transport measures the RTT of its own `PING`/`PONG` every **2 s** per
  connection and publishes it in `SteamEvent::Enlace` together with the route
  (`relay`, `pop`, `extremo`) read from `GetConnectionInfo`.
- `MetricasCliente` (guest) and `FilaPeer` (Host) compute KB/s from the byte
  difference between samples and the elapsed time; the total is cumulative from
  the moment the session starts.
- The window reads `ESTADO_UI` once per repaint: there are no locks between the
  UI and the network beyond that already-formatted state `Mutex`.
- While a `FijarModo` is in transit, the card shows “Switching to «mode»…”
  instead of the old route (which made the change look ineffective). The notice
  disappears when the published route matches the requested one, or after 8 s.

### Update check

- `src/update.rs` performs one `curl` request to
  `api.github.com/repos/iseaprojects/craftlink/releases/latest`: public
  endpoint, no token, 8 s timeout. If `curl` is missing or the network is down,
  the result is `SinConexion` and nothing is shown.
- At most once every 24 h: the timestamp is stored as
  `actualizacion_comprobada=` in `craftlink.cfg`. `CRAFTLINK_NO_UPDATE=1`
  disables it; `--check-updates` forces one check synchronously and exits.
- Only the `tag_name` field is read. Semantic triples are compared numerically
  and pre-release suffixes are ignored. The banner links to
  `.../releases/tag/<tag>` and opens it with egui's `open_url`.
- Nothing is downloaded or replaced automatically: self-replacement of a running
  binary is what breaks antivirus heuristics, permissions and half-written
  executables, so the feature stays a notification.

## 10. Short room code

An `AnonGameServer` SteamID has 12 fixed bits (public universe + type) and
**52 useful bits** (`Instance` + `AccountID`). CraftLink encodes them as
**12 base36 characters** grouped in fours:

```text
CL-0000-9C8B-7A6D   ⇄   90200000000000002
```

Parsing tolerates upper case, lower case and no dashes. Since the SteamID
changes on every run, the code is neither saved nor reused.

## 11. Decisions and trade-offs

- **No TUN/TAP**: a virtual network driver would give full transparency, but it
  requires administrator rights, installation and per-platform support. The TCP
  proxy + fake announcement covers 100 % of what Minecraft Java needs.
- **Two vports instead of one**: it allows measuring the real route instead of
  assuming it, and gives the user a button to force relay when their network
  blocks P2P.
- **Native sockets API**: `steamworks` wrappers hide `P2PTransportICEEnable`,
  `P2PTransportSDRPenalty` and `GetConnectionInfo`; without them there are
  neither modes nor real telemetry.
- **Retry queue instead of a bigger buffer**: a bigger buffer only delays the
  problem; the queue keeps order and warns when it can no longer cope.
- **AppID 480**: Valve's test app, with no account and no Steam running. That is
  what makes the tool “double-click and play”.
- **One window and one binary**: `--cli` mode reuses exactly the same core, so
  any new feature shows up in both.
- **Notify, don't self-replace**: an updater that overwrites the running `.exe`
  needs to rename a locked file on Windows, asks for permissions on Linux and
  can leave a half-copied binary if the download dies. The check is one HTTPS
  request a day and the download stays a human decision in the browser.

## 12. Languages

User-visible text — window, console, log and error messages — is **English** in
the code and goes through `src/i18n.rs` before being shown. Spanish lives in
`locales/es.tsv`; adding another language means copying that file, translating
the second column and registering it in `IDIOMAS` (see
[`locales/README.md`](../locales/README.md)).

- `t!("text")` translates a fixed string; `tf!("text {}", value)` translates and
  formats. `emit!` and `emit_err!` translate their template on their own,
  including the ones with no data.
- The active language is an atomic index (`ACTIVO`); the tables are loaded once
  (`OnceLock<Vec<HashMap<…>>>`) and a missing key returns the original, so an
  incomplete translation never leaves the interface blank.
- `linea_dinamica` recovers the values from the already-formatted text using the
  fixed chunks of the template and inserts them again into the translation.
  That is why translations keep the order of the placeholders: if they do not
  fit, the line stays in English instead of coming out half-done.
- Resolution order at startup: `--lang`/`--idioma`, `CRAFTLINK_IDIOMA`,
  `idioma=` in `craftlink.cfg`, system language (Windows registry or
  `LC_ALL`/`LC_MESSAGES`/`LANG`) and, with none of those, English. The user's
  choice is saved to `craftlink.cfg`, next to the executable.
- The close reasons that travel over the network (`TEXTO_EXPULSADO`,
  `TEXTO_BLOQUEADO`) and the PIN (`MSG_PIN`) are protocol constants and are
  always stored in Spanish; `motivo_visible` translates them when displaying
  them.

## 13. Tests

- `cargo test`: 44 tests for the protocol (round trip, short packets), LAN
  announcement parsing, short codes, PIN, ports, route scoring, Steam file
  linking, version comparison and the language engine (catalogue coverage,
  placeholders, duplicate keys and language switching).

- `descarga_steamcmd` is marked `#[ignore]` because it downloads ~15 MB; run it
  by hand with `cargo test -- --ignored`.
- `src/bin/gsprobe.rs` is a lab probe to check whether two anonymous
  `GameServer`s talk over P2P without an account or Steam running.
- End-to-end tests (outside the repo): two real instances against Steam,
  covering PIN, LAN, relay, kick, block, mode change, multiplayer, PIN change,
  unblock, loading and latency.
