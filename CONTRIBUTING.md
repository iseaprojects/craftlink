# Contributing to CraftLink

Thanks for looking at the code. CraftLink is a small project with one rule
above all others: **it must stay as simple as open, paste a code, play**.

**Read this in [Spanish](CONTRIBUTING.es.md).**

**If you are an AI agent** (or you are driving one), read
[`AGENTS.md`](AGENTS.md) first: it is the same rules written for a machine,
with the exact commands, the invariants of the wire protocol and the file map.

## Before touching anything

1. Read [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md). The transport and the
   application are separated on purpose; almost every bug comes from mixing
   them.
2. Check that it builds and that the three gates pass:

   ```bash
   cargo fmt --check
   cargo clippy --all-targets -- -D warnings
   cargo test
   ```

3. If you are changing the network, test against two real instances: the tunnel
   cannot be validated with mocks.

## Code layout

`src/main.rs` is only the entry point and the crate wiring. Everything else is
a module with one job:

| File | Responsibility |
|---|---|
| `main.rs` | Crate docs, macros, module wiring and `main()`. |
| `config.rs` | Timing, ports and buffer constants. |
| `protocol.rs` | Packet format, room codes, PIN and rejection messages. |
| `state.rs` | Log sink, UI state, peer rows and orders between window and core. |
| `lan.rs` | Minecraft LAN discovery and the fake-world announcement. |
| `steam.rs` | Embedded Steam client (locate, link, download) and anonymous GameServer startup. |
| `host.rs` | Host mode: peers, PIN, moderation and the tunnel to local Minecraft. |
| `guest.rs` | Guest mode: fake world, connection to the Host and TCP pumping. |
| `console.rs` | Banner, console commands and startup helpers. |
| `cli.rs` | Classic `--cli` mode. |
| `app.rs` | Bridge between the window and Host/Guest. |
| `gui.rs` | The egui window. It only paints. |
| `sockets.rs` | SDR transport: two vports, SmartRoute, buffers and retry queue. |
| `i18n.rs` | Translation engine, language detection and the coverage tests. |
| `tests.rs` | Unit tests for the protocol, room codes and both modes. |
| `bin/gsprobe.rs` | Lab probe: do two anonymous GameServers talk over P2P? |

If a change makes a module do two unrelated things, split it instead of growing
the file. Keep the `pub(crate)` surface as small as the compiler allows.

## Style

- **Language of the product**: everything the user sees (window, log, console,
  errors) is **English** in the source and **always** goes through `t!`, `tf!`,
  `emit!` or `emit_err!`. A bare string in the interface is a bug. Spanish lives
  in `locales/es.tsv`; see [`locales/README.md`](locales/README.md).
- **Language of everything else**: documentation, commit messages, pull
  requests and issues are **English**. Code comments, type and function names
  stay Spanish (`ModoRuta`, `FijarModo`), except the ones that come from Steam
  (`SteamId`, `NetworkingConfigValue`). Do not mass-translate existing
  comments: mixed diffs are unreviewable.
- **Comments**: explain *why*, not *what*. If a number is strange (a timeout, a
  buffer, a threshold), say where it comes from.
- **Formatting**: `cargo fmt`. No mass reformatting mixed into a fix.
- **Dependencies**: new ones need a justification in the PR. The tree is
  deliberately short: `tokio`, `steamworks`, `steamworks-sys`, `eframe`,
  `raw-window-handle`, `socket2`, `arboard` and `zip` (Unix only). `Cargo.lock`
  is committed.
- **`unsafe`**: only for the native Steam API (`sockets.rs`, the Windows console
  setup and the clipboard fallback), always with a comment saying why the safe
  wrapper is not enough.
- **Performance**: the program is built and used on laptops while playing. No
  60 Hz polling and no threads spinning idle.

## Commits and branches

- Commits in imperative **English**: `fix relay switching with an open session`,
  `add the per-connection retry queue`. For large changes use a prefix:
  `net:`, `ui:`, `docs:`, `test:`, `build:`.
- One commit = one idea. Do not mix a reformat, a fix and a rename.
- Short branches: `fix/relay-switch`, `feat/pin-visible`, `docs/agents`.
- One *pull request* = one change that makes sense on its own. If you mix a
  redesign and a network fix, it gets reviewed badly.

## Tests

- Unit tests live in the module they test (`#[cfg(test)] mod tests`), with no
  network.
- Anything that touches Steam is tested by hand with two instances and
  documented in the PR: what you did, what the log showed and a screenshot if
  it applies.
- The scenarios that matter: correct/incorrect PIN, LAN, relay, mode change with
  an open session, kick, block, several guests and a large transfer (loading
  chunks).
- `cargo test` also runs the translation coverage tests: a new `t!`/`tf!` string
  without its line in `locales/es.tsv` fails the build.
- The one test that downloads (~15 MB) is marked `#[ignore]`; run it on purpose
  with `cargo test -- --ignored`.

## Changing the wire protocol

The Host and the Guest can be different builds during a release, so the bytes
on the wire are a compatibility surface:

- The header is `[ConnID: u32 LE][Action: u8][payload…]`; action numbers are
  frozen (`CONNECT` 0 … `RECHAZO` 8). A new action gets a new number; never
  reuse one.
- `CONN_CONTROL` (0) is reserved for `HELLO`, `INFO`, `PING`, `PONG` and
  `RECHAZO`; game data never travels there.
- The close reasons (`1001` kicked, `1002` blocked) and the PIN reason
  (`MSG_PIN`) travel as protocol constants and stay in Spanish; they are only
  translated when displayed (`motivo_visible`).
- A change that breaks an older peer has to say so in the PR and in the
  CHANGELOG.

## Documentation

- Visible changes → `CHANGELOG.md` and its Spanish mirror `CHANGELOG.es.md`
  (the release notes are published from `CHANGELOG.md`).
- Architecture changes → `docs/ARCHITECTURE.md`.
- Build, CI or packaging changes → `docs/BUILD.md`.
- New strings → `t!`/`tf!` in the code and their line in `locales/es.tsv`.
- The README exists twice (`README.md`, `README.es.md`) and so do the security
  policy and the contributing guide: change both sides in the same PR.
- `packaging/windows/LEEME.txt` and `packaging/linux/LEEME.txt` are maintained
  by hand, and so is the English `README.txt` next to each one; the Linux pair
  is the Windows pair adapted to the platform. Keep the four in sync when a
  button, a menu or a message changes.

## Pull requests

Fill in the template: what changes, how to test it and which gates pass. PRs
that touch the transport must say whether they were tested with a forced relay
and with a direct route. If an AI agent wrote part of the change, say so: it
does not disqualify the PR, but it tells the reviewer what to double-check.

## Definition of done

- [ ] `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and
      `cargo test` pass.
- [ ] New user-visible text goes through the translation macros and has its
      `locales/es.tsv` line.
- [ ] `CHANGELOG.md` and `CHANGELOG.es.md` describe the change.
- [ ] The docs that name a button, a command or a file are updated.
- [ ] Network changes are tested with two real instances; the PR says how.
