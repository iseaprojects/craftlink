# CraftLink — rules for AI agents

This file is for automated contributors (and the humans driving them). It is
the machine-readable version of [`CONTRIBUTING.md`](CONTRIBUTING.md): same
rules, exact commands, and the invariants that must not be broken.

CraftLink tunnels a Minecraft **Java Edition** "Open to LAN" world between two
PCs over Steam's P2P/relay network, as an anonymous game server (AppID 480). One
binary is either Host or Guest. Rust + `egui`. No TUN/TAP, no port forwarding,
no Steam account.

## The one rule

**Open, paste a code, play.** Any change that adds a step to that path for the
normal user is wrong, even if it is technically better.

## Invariants — do not break these

1. **No account, no logon.** Startup is an anonymous `GameServer` on AppID
   `480` ("Spacewar"). Do not add Steam logins, tickets, API keys or a real
   AppID.
2. **No virtual network driver.** The product is a TCP proxy plus a fake LAN
   announcement. Do not introduce TUN/TAP, WinTun or a packet filter.
3. **Wire format is frozen.** `[ConnID: u32 LE][Action: u8][payload…]`.
   Action numbers: `CONNECT` 0, `DATA` 1, `DISCONNECT` 2, `ACK` 3, `HELLO` 4,
   `INFO` 5, `PING` 6, `PONG` 7, `RECHAZO` 8. New actions get new numbers.
   `CONN_CONTROL` (0) never carries game data.
4. **Protocol constants stay Spanish.** `TEXTO_EXPULSADO` (1001),
   `TEXTO_BLOQUEADO` (1002) and `MSG_PIN` travel on the wire; they are
   translated only for display. Do not "clean them up" to English.
5. **User-visible text is English in the source and goes through
   `t!` / `tf!` / `emit!` / `emit_err!`.** Every new key needs its line in
   `locales/es.tsv`; `cargo test` fails otherwise. Never hardcode a message in
   `gui.rs`, `host.rs`, `guest.rs`, `console.rs` or `cli.rs`.
6. **`gui.rs` only paints.** It reads `ESTADO_UI` and sends orders; no sockets,
   no Steam, no blocking work on the UI thread.
7. **Comments and identifiers are Spanish** (the codebase's language), except
   names that come from Steam. Documentation, commits, PRs and issues are
   **English**. Do not mass-translate existing comments: the diff becomes
   unreviewable.
8. **Release profile stays as is**: `lto = "thin"`, `codegen-units = 1`,
   `panic = "abort"`, `strip = "symbols"`. The program is built and played on
   laptops.
9. **Dependencies stay short.** `tokio`, `steamworks`, `steamworks-sys`
   (pinned `=0.13.0`), `eframe`, `raw-window-handle`, `socket2`, `arboard`,
   `zip` (Unix only). `winresource` is build-only: it compiles the `.ico` into
   the Windows `.exe` and never enters the binary. Adding one needs a
   justification in the PR.
10. **`Cargo.lock` is committed.** `rust-toolchain.toml` pins stable;
    `steamworks-sys` needs Rust 1.80+.

## Numbers that matter (and where they live)

| Constant | Value | File |
|---|---|---|
| Steam callback pump | 2 ms (`STEAM_PUMP_INTERVAL`) | `config.rs` |
| TCP read chunk | 32 KiB (`TCP_CHUNK_SIZE`) | `config.rs` |
| Per-connection rate | 32 MiB/s default (`RITMO_ENVIO`) | `sockets.rs` |
| `CRAFTLINK_MBPS` | 1–1024; `0` = Valve's 256 KiB/s | `sockets.rs` |
| Send buffer | rate/4, clamped 4–32 MiB | `sockets.rs` |
| Receive buffer | rate/8, clamped 2–16 MiB | `sockets.rs` |
| Retry queue | 32 MiB per connection (`MAX_EN_ESPERA`) | `sockets.rs` |
| Ping / telemetry | every 2 s per connection | `sockets.rs` |
| LAN announce | 224.0.2.60:4445, every 1.5 s | `lan.rs` |
| Virtual ports | vport 0 (ICE on), vport 1 (relay only) | `sockets.rs` |

Do not tune these by feel. If you change one, say what you measured and update
`docs/ARCHITECTURE.md` and the README table.

## Repository map

```text
src/main.rs        entry point, crate docs, macros, module wiring
src/config.rs      timing/port/buffer constants
src/protocol.rs    packets, room codes, PIN, rejection reasons
src/state.rs       log sink, UI snapshot, peer rows, window→core orders
src/lan.rs         Minecraft LAN discovery + fake announcement
src/steam.rs       embedded Steam client + anonymous GameServer
src/host.rs        Host: peers, PIN, moderation, tunnels to Minecraft
src/guest.rs       Guest: fake world, tunnel to Host, TCP pumping
src/sockets.rs     SDR transport: vports, SmartRoute, buffers, retry queue
src/app.rs         bridge window ↔ Host/Guest
src/gui.rs         egui window (paint only)
src/console.rs     banner + console commands
src/cli.rs         --cli mode
src/i18n.rs        translation engine + coverage tests
src/update.rs      latest GitHub release check (one curl request a day)
src/tests.rs       unit tests for protocol and both modes
src/bin/gsprobe.rs lab probe, not shipped logic
locales/es.tsv     Spanish catalogue (English is the source)
docs/              ARCHITECTURE.md, BUILD.md
packaging/         manuals (README.txt English, LEEME.txt Spanish) + scripts
```

Read `docs/ARCHITECTURE.md` before changing `sockets.rs`, `host.rs` or
`guest.rs`. Read `docs/BUILD.md` before touching CI, packaging or `build.rs`.

## Commands

```bash
# Build (debug is enough for development)
cargo build

# The three gates; CI runs exactly these on Windows and Linux
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test

# Single test / the ignored download test
cargo test <name>
cargo test -- --ignored

# Run it (flags: --cli, --lang/--idioma, --help, --version, --check-updates)
cargo run -- --cli              # console mode
cargo run -- --lang es          # force a language
cargo run -- --help             # flags and environment variables
cargo run -- --version
cargo run -- --check-updates    # one GitHub request, then exit

# Packaging (reads the version from Cargo.toml, writes only to dist/)
pwsh -File scripts/empaquetar-windows.ps1
./scripts/empaquetar-linux.sh
```

Do not build the release packages locally to "check"; CI does it on the
runners. Debug builds locally are fine.

## Workflow for a change

1. Read the module you are about to touch and `docs/ARCHITECTURE.md`.
2. Make the smallest change that solves the problem. Keep `pub(crate)` minimal.
3. `cargo fmt` (not just `--check`) before running the gates.
4. `cargo clippy --all-targets -- -D warnings` and `cargo test`.
5. If the user can see it, add `CHANGELOG.md` **and** `CHANGELOG.es.md`.
6. Update every document that names what you changed: `README.md` +
   `README.es.md`, `docs/*.md`, and the four packaging manuals when a button,
   menu or message changed.
7. Commit in imperative English, one idea per commit, with a prefix if it
   helps: `net:`, `ui:`, `docs:`, `test:`, `build:`.
8. Open a PR with the template filled in. If the change touches the network,
   say which route modes you tried with two real instances.

## Definition of done

- [ ] Gates green: `fmt --check`, `clippy -D warnings`, `cargo test`.
- [ ] No user-visible string outside the translation macros.
- [ ] `locales/es.tsv` updated (tests prove it).
- [ ] `CHANGELOG.md` and `CHANGELOG.es.md` updated.
- [ ] Docs and manuals that mention the changed behaviour updated.
- [ ] Wire format unchanged, or the change is justified and documented.
- [ ] No secrets, logs, `target/`, `dist/` or generated files in the diff.

## Things that will get the change rejected

- Adding a Steam account/login, a real AppID, telemetry, analytics or a
  "sign in" flow.
- Adding a dependency for something the standard library or the current tree
  already does.
- Putting network code in `gui.rs` or blocking the UI thread.
- Renumbering protocol actions, translating protocol constants, or changing
  the packet header.
- Bulk reformatting or bulk translating files you did not need to touch.
- Hardcoding Spanish or English text in the interface.
- Removing the retry queue, the buffered rate or the two-vport design "because
  it is simpler".

## Where the truth lives

- Behaviour and design: `docs/ARCHITECTURE.md`.
- Build, CI, packaging and release steps: `docs/BUILD.md`.
- Translation format and coverage tests: `locales/README.md`.
- Security model and scope: `SECURITY.md`.
- User-facing story: `README.md`.

If two of those disagree with the code, the code wins in the PR but the docs
must be fixed in the same change.
