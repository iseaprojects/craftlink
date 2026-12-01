<div align="center">

<h1>CraftLink</h1>

<p><strong>Minecraft “Open to LAN” over the Internet, through Steam. No port forwarding, no TUN/TAP.</strong></p>

<p>
  <a href="https://github.com/iseaprojects/craftlink/actions/workflows/ci.yml"><img src="https://github.com/iseaprojects/craftlink/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/iseaprojects/craftlink/releases"><img src="https://img.shields.io/github/v/release/iseaprojects/craftlink?color=3ddc84" alt="Latest release"></a>
  <a href="https://github.com/iseaprojects/craftlink/releases"><img src="https://img.shields.io/github/downloads/iseaprojects/craftlink/total?color=4c8dff" alt="Downloads"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/iseaprojects/craftlink?color=8a63ff" alt="License"></a>
</p>

<p>
  <a href="#download">Download</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#connection-routes">Routes</a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="#troubleshooting">Troubleshooting</a> ·
  <a href="README.es.md">Español</a>
</p>

<a href="docs/img/inicio.png"><img src="docs/img/inicio.png" width="880" alt="CraftLink window: open or join a world on the left, route selector on the right, log at the bottom"></a>

</div>

Play the world you opened with **Esc → Open to LAN** with someone in another
house. CraftLink builds a **TCP tunnel over Steam's network**, which already
knows how to cross NAT, CGNAT and home firewalls, and **fakes the LAN
announcement** on the guest's PC so Minecraft lists the world under
*Multiplayer → LAN Worlds* like any other.

No router ports. No virtual network drivers. No Hamachi, ZeroTier or Tailscale.
No Steam account, and Steam does not have to be running: CraftLink joins Valve's
network as an **anonymous game server** (AppID 480) and Valve gives it its own
identity.

## Download

Packages are published under [**Releases**](https://github.com/iseaprojects/craftlink/releases).
Pick one:

| Platform | File | How to run |
|---|---|---|
| **Windows 10/11 x64** | `CraftLink-<version>-win64.zip` | Unzip anywhere and run `craftlink.exe`. |
| **Linux x86-64** | `CraftLink-<version>-x86_64.AppImage` | `chmod +x` and double-click. Ships the Steam client inside: it downloads nothing. |
| **Linux x86-64** | `CraftLink-<version>-linux-x86_64.tar.gz` | `./craftlink`. The first run downloads `steamclient.so` if Steam is not installed. |

Each release also includes `SHA256SUMS.txt` so you can verify the downloads.

**Requirements:** Windows 10/11 or Linux x86-64, Minecraft **Java Edition** on
the same PC, and an Internet connection that allows UDP. Nothing else — no
account, no open ports, no admin rights.

> **Windows firewall:** if the prompt comes up greyed out, run
> `autorizar-firewall.ps1` from the ZIP as administrator. The tunnel works
> without that rule; what needs it is UDP multicast 4445, used to detect
> “Open to LAN”.

## Quick start

### Host — the one opening the world

1. Open CraftLink and pick where the world comes from: **📡 Open to LAN**
   (automatic) or **🖥️ Fixed port** (dedicated server or manual port).
2. Type a PIN if you want the room closed, then press **Be Host**.
3. In Minecraft, open your world → **Esc → Open to LAN**. CraftLink detects the
   port and shows a room code. Send it to your friend.

### Guest — the one joining

1. Open CraftLink, paste the code (`CL-…` or the long number) and the PIN if
   there is one.
2. Press **Connect** (or **Paste and connect**).
3. Within 2–3 seconds the world appears in **Multiplayer → LAN Worlds**, with
   its real name and the “(via Steam)” suffix. Join it.

> The room code changes on every run: it is that session's anonymous identity
> and it is never saved. Both people can be Host or Guest; there is only one
> binary.

## What it does

| Feature | What you get |
|---|---|
| **Transparent TCP tunnel** | Every Minecraft connection travels as an independent stream over Steam, with ACK, flow control and retries. Minecraft never notices. |
| **Fake LAN announcement** | The guest sees the world in the multiplayer list with its real name and the “(via Steam)” suffix. The `127.0.0.1:<port>` address is also shown for “Direct Connection”. |
| **Four route modes** | Smart (measures and picks), Steam Automatic, Direct Only and Force Relay, switchable while the session is open. |
| **SmartRoute** | A PING burst over both routes, median + jitter + loss scoring, and it keeps whichever really performs better. The breakdown goes to the log. |
| **Room PIN** | Optional. The Host changes it live; players already inside stay in. |
| **Moderation** | Per player: route, ping, KB/s and open connections, with **Kick** and **Block**. The guest is told why. |
| **Real metrics** | Round-trip ping every 2 s, last-second down/up rate and total traffic, measured on the tunnel itself. |
| **Two ways to open the world** | By detecting “Open to LAN” (automatic) or by pointing at a dedicated server / manual port (`127.0.0.1:25565`). |
| **Window and console** | An egui/eframe GUI or the classic `--cli` mode, with the same features. |
| **Update check** | One anonymous request a day to GitHub; when there is a newer release, a discreet banner links to it. |
| **English and Spanish** | Interface, log and console translated on the fly, switchable without restarting the session. |

## Connection routes

CraftLink opens **two virtual ports** towards the Host on Steam's modern API
(`ISteamNetworkingSockets`): port `0` prefers the direct route (ICE enabled) and
port `1` only allows relay (ICE disabled). Depending on the mode, the guest uses
one, the other, or measures both and decides.

| Mode | What it does |
|---|---|
| 🧠 **Smart** *(default)* | Measures both routes and keeps the better one. |
| ⚡ **Automatic** | Lets Steam negotiate, preferring direct. No measurement. |
| 🟢 **Direct only** | Penalises relay (`P2PTransportSDRPenalty = 100000`): relay is only used when there is no way to go direct. |
| 🔵 **Force relay** | All traffic goes through Valve SDR. Useful when your network blocks P2P. |

The route can be changed while the session is open: CraftLink reconnects on the
other port and the Minecraft session carries on where it was.

### How SmartRoute decides

The guest sends 6 PINGs 150 ms apart over the direct route (the first one is
discarded as warm-up) and computes from the remaining 5:

```text
median = typical RTT (ms)
jitter = mean of |rtt[i] − rtt[i−1]|
score  = median + 2.0 · jitter + 80.0 · loss
```

Then it repeats over the relay. Direct wins by default; relay only stays if it
is **really** better:

```text
score_relay + 15.0 <= score_direct   AND
score_relay        <= score_direct · 0.88
```

If the route that should have been direct already came out through relay (a
network without P2P), the second measurement is skipped. The whole breakdown is
written to the log, and **Recalibrate route** repeats the measurement without
touching Minecraft.

## PIN, kick and block

- **PIN**: if the Host sets one, the guest sends it in `HELLO`. Without the
  right PIN there is no `INFO` and no game data, and after a few attempts
  CraftLink stops retrying.
- **Kick**: closes that player's session; they can come back.
- **Block**: kicks them and ignores them for the rest of the session, even if
  they come back with the right PIN. **Unblock** forgives them.
- The close carries a reason (`1001` kicked, `1002` blocked), so the guest sees
  “You were kicked from the room” or “The Host blocked you” and stops insisting.
- Blocks last as long as the Host process does.

## The window

Two columns and a fixed log at the bottom:

- **Left**: the action card. Before connecting, two tabs (🏠 *Open my world* /
  🎮 *Join a world*); with a session, “Your room” (Host) or “Your link to the
  Host” (Guest).
- **Right**: the route selector in four chips plus the help text, or the player
  list when you are the Host.
- **Bottom**: the log, always visible and resizable by dragging its top edge.
- If you narrow the window below 820 px, the columns stack.
- Dark/light theme and system scaling.

With the session open, the guest's card shows the real route (`🟢 Direct P2P` or
`🔵 SDR relay` with its POP), the IP:port Steam sees, the ping and the rate
measured on the tunnel.

## Console mode

`craftlink.exe --cli` (or `CraftLink.cmd`, or `./craftlink --cli`) opens the
classic terminal mode. With the room open it accepts commands:

```text
kick <code>        removes that player (they can come back)
block <code>       removes and blocks them
unblock            clears every block
pin <text>         changes the PIN (empty = no PIN)
mode <1-4>         changes the guest route
recalibrate        measures the route again
language <code>    switches the language (es, en)
help               prints this list
```

## Command line

```text
craftlink                  opens the window
craftlink --cli            console mode
craftlink --help           flags, environment variables and update check
craftlink --version        prints the version
craftlink --check-updates  asks GitHub for the latest release and exits
```

`--lang es` (or `--idioma es`) forces the language for that run.

## Updates

CraftLink asks GitHub for the latest published release at most once a day: one
HTTPS request, no account and no token. When there is something newer, the
window shows a small banner with a **Download** button that opens the release
page; nothing is installed or replaced behind your back. `--check-updates` does
the same from a terminal, and `CRAFTLINK_NO_UPDATE=1` turns the automatic check
off. Without `curl` or a connection, the program just starts as usual.

## Languages

The interface, the log and the console are translated at runtime. The source
strings are English; `locales/es.tsv` holds the Spanish translation and
[`locales/README.md`](locales/README.md) explains how to add another language.

- In the window: the globe menu in the header.
- In the console: `language <code>`.
- At startup: `--lang es`, the `CRAFTLINK_IDIOMA` environment variable or the
  `idioma=` line in `craftlink.cfg`.
- With none of those, CraftLink follows the system language and falls back to
  English.

## Tuning the tunnel

Steam caps each connection at 256 KiB/s by default. CraftLink raises it to
**32 MiB/s** per connection, with buffers scaled to the rate (8 MiB send, 4 MiB
receive), because the tunnel carries TCP: the game and TCP already decide how
fast to go, and Steam only needs to not be the bottleneck. If your link is slow,
lower it:

```bash
CRAFTLINK_MBPS=8 craftlink        # 8 MiB/s per connection
CRAFTLINK_MBPS=0 craftlink        # Valve's default (256 KiB/s)
```

```powershell
$env:CRAFTLINK_MBPS = 8; .\craftlink.exe    # same, from PowerShell
```

The chosen rate appears in the log as `[Steam] Send rate: … MiB/s per
connection.`

## How it works

```text
 HOST                                           GUEST
 ┌──────────────────┐                        ┌──────────────────────┐
 │ Minecraft server │                        │ Minecraft client     │
 └──────────────────┘                        └──────────────────────┘
         │ TCP 127.0.0.1:55432                        │ TCP <LAN-ip>:60123
 ┌──────────────────┐   Steam P2P (Reliable)  ┌──────────────────────┐
 │  CraftLink Host  │◄───────────────────────►│  CraftLink Guest     │
 └──────────────────┘                        └──────────────────────┘
       │ UDP 224.0.2.60:4445                        │ UDP 224.0.2.60:4445
       ▼ real Minecraft announcement                ▼ "fake" announcement
```

- The **Host** listens for the LAN announcement (or a fixed port) and waits for
  peers on both Steam virtual ports.
- The **Guest** brings up a TCP proxy on `0.0.0.0:0`, announces a fake world
  from its LAN IPv4 and maps every Minecraft connection to a tunnel `ConnID`.
- Every tunnel packet carries `[ConnID: u32][Action: u8][payload]`; the actions
  are `CONNECT`, `DATA`, `DISCONNECT`, `ACK`, `HELLO`, `INFO`, `PING`, `PONG`
  and `REJECT`.
- The transport uses Steam's *ReliableNoNagle* lane with a 32 MiB/s rate per
  connection, 8 MiB send buffer, 4 MiB receive buffer and a 32 MiB retry queue:
  if Steam fills up, packets wait their turn instead of being lost.

The full detail — threads, protocol, timers, SmartRoute maths, design decisions
— is in [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md).

## Troubleshooting

| Symptom | What to check |
|---|---|
| The world does not appear in **LAN Worlds** | Wait 2–3 s and reopen the multiplayer screen. Make sure the Host pressed **Be Host** and both are on the version shown in the window. Allow UDP multicast 4445 in the Windows firewall (`autorizar-firewall.ps1`). Disable VPNs or “LAN-only” firewall profiles. |
| **Wrong or missing PIN** | The Host set a PIN (or changed it). Ask for it, or clear the field in the Host's card so anyone with the code can enter. |
| It connects, but the world loads forever | The direct route is blocked. Set **Force relay** on the guest, or **Recalibrate route**. Check that the Host's Minecraft is open and the port is right. |
| **Steam did not assign an anonymous GameServer** | Outbound UDP is blocked. Try another network, allow `craftlink.exe` in the firewall, or check that the UDP query port is not filtered. |
| Windows SmartScreen blocks the executable | The build is not code-signed. *More info → Run anyway*. |
| Guest is kicked immediately | The Host blocked that SteamID, or the PIN changed. **Unblock** on the Host, then retry. |

## Build and package

Requirements: stable Rust (`rust-toolchain.toml` is included), Visual Studio
Build Tools on Windows or `build-essential` on Linux.

```bash
cargo build --release          # target/release/craftlink
cargo test                     # protocol, codes, announcements, i18n
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

Packages:

```powershell
# Windows: dist\CraftLink + dist\CraftLink-<version>-win64.zip
pwsh -File scripts\empaquetar-windows.ps1
```

```bash
# Linux: dist/linux/*.tar.gz and *.AppImage (needs appimagetool in PATH)
./scripts/empaquetar-linux.sh
```

Both scripts read the version from `Cargo.toml` and touch nothing outside
`dist/`. See [`docs/BUILD.md`](docs/BUILD.md) for dependencies, packaging
details and release steps.

## Project layout

```text
src/
  main.rs        Entry point, crate docs, macros and module wiring
  config.rs      Timing, port and buffer constants
  protocol.rs    Packet format, room codes, PIN and rejection messages
  state.rs       Log sink, UI state, peer rows and window ↔ core orders
  lan.rs         Minecraft LAN discovery and fake-world announcement
  steam.rs       Embedded Steam client and anonymous GameServer startup
  host.rs        Host mode: peers, PIN, moderation and tunnel to Minecraft
  guest.rs       Guest mode: fake world, connection and TCP pumping
  console.rs     Banner, console commands and startup helpers
  cli.rs         Classic `--cli` mode
  app.rs         Bridge between the window and Host/Guest
  gui.rs         egui window (it only paints)
  sockets.rs     SDR transport: two vports, SmartRoute, buffers and retry queue
  i18n.rs        Translation engine, language detection and CLI/GUI switching
  update.rs      Latest GitHub release check (one request a day, background thread)
  bin/gsprobe.rs Lab probe: do two anonymous GameServers talk over P2P?
locales/
  es.tsv         Spanish translation (the source strings are English)
build.rs         Copies the Steam library and compiles the Windows icon
AGENTS.md        Rules for AI agents: invariants, commands and file map
docs/
  ARCHITECTURE.md  Threads, protocol, routes, metrics and decisions
  BUILD.md         Build, system dependencies and packaging
packaging/
  windows/       English and Spanish manuals, launcher and firewall script
  linux/         English and Spanish manuals, AppRun, .desktop and icon
scripts/         Windows and Linux packaging
.github/         CI, release and issue/PR templates
```

## Status and limitations

- Version **0.6.0**, under active development. See [`CHANGELOG.md`](CHANGELOG.md).
- Windows x64 and Linux x86-64. macOS is not supported (Steam SDR exists there,
  but it is untested).
- Minecraft **Java Edition** only. Bedrock uses UDP/RakNet, which the tunnel
  does not carry.
- AppID **480** (“Spacewar”), Valve's test app: that is why no account is needed
  and Steam doesn't have to be running. Many tools of this kind use the same
  one.
- The PIN is not cryptography: it keeps out people who don't know it, it does
  not protect the content. Encryption and authentication of the traffic are
  Steam's job.
- The tunnel moves TCP; Minecraft doesn't use UDP for gameplay, so there is
  nothing else to translate.

## Security

Traffic is encrypted and authenticated by Steam: a third party cannot read it or
impersonate a peer without its SteamID. Even so, CraftLink is a tool for playing
with people you trust: the Host accepts connections from anyone holding the
code, and the PIN is only a door. To report a problem, see
[`SECURITY.md`](SECURITY.md).

## Contributing

CraftLink is MIT-licensed and open to patches. Bugs and ideas go to
[Issues](https://github.com/iseaprojects/craftlink/issues); the rules are in
[`CONTRIBUTING.md`](CONTRIBUTING.md) (with a
[Spanish version](CONTRIBUTING.es.md)). If you contribute with an AI agent,
point it at [`AGENTS.md`](AGENTS.md): commands, protocol invariants and the
file map in one page. For a security problem, do not open a public issue:
follow [`SECURITY.md`](SECURITY.md).

## License

[MIT](LICENSE) © 2026 ISEA Projects.

CraftLink is not affiliated with Mojang, Microsoft or Valve. Minecraft is a
trademark of Mojang Studios; Steam is a trademark of Valve Corporation.
