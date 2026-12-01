# Contributing to CraftLink

Thanks for looking at the code. CraftLink is a small project with one rule
above all others: **it must stay as simple as open, paste a code, play**.

**Read this in [Spanish](CONTRIBUTING.es.md).**

## Before touching anything

1. Read [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md). The transport
   and the application are separated on purpose; almost every bug comes from
   mixing them.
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
| `tests.rs` | Unit tests for the protocol, room codes and both modes. |

If a change makes a module do two unrelated things, split it instead of growing
the file. Keep the public(crate) surface as small as the compiler allows.

## Style

- **Language**: user-visible text (window, log, console) is English in the
  source and **always** goes through `t!`, `tf!`, `emit!` or `emit_err!`; never
  leave a bare string in the interface. The Spanish translation lives in
  `locales/es.tsv` (see [`locales/README.md`](locales/README.md)). Comments,
  docs, type and function names are Spanish (`ModoRuta`, `FijarModo`), except
  names that come from Steam (`SteamId`, `NetworkingConfigValue`). Commits are
  Spanish too.
- **Comments**: explain *why*, not *what*. If a number is strange (a timeout, a
  buffer, a threshold), say where it comes from.
- **Formatting**: `cargo fmt`. No mass reformatting mixed into a fix.
- **Dependencies**: new ones need a justification. The current tree is
  deliberately short: `tokio`, `steamworks`, `eframe`, `socket2`, `arboard` and
  `zip`.
- **Performance**: the program is built and used on laptops while playing. No
  60 Hz polling and no threads spinning idle.

## Commits and branches

- Commits in imperative Spanish: `arregla el relay al cambiar de modo`,
  `añade la cola de reintento`. If the change is large, use prefixes (`red:`,
  `ui:`, `docs:`, `test:`).
- Short branches: `fix/relay-cambio`, `feat/pin-visible`.
- One *pull request* = one change that makes sense on its own. If you mix a
  redesign and a network fix, it gets reviewed badly.

## Tests

- Unit tests live in the module they test (`#[cfg(test)] mod tests`), with no
  network.
- Anything that touches Steam is tested by hand with two instances and
  documented in the PR: what you did, what the log showed and a screenshot if
  it applies.
- The scenarios that matter: correct/incorrect PIN, LAN, relay, mode change
  with an open session, kick, block, several guests and a large transfer
  (loading chunks).

## Documentation

- Visible changes → `CHANGELOG.md` and its Spanish mirror `CHANGELOG.es.md`
  (the release notes are taken from `CHANGELOG.md`).
- Architecture changes → `docs/ARCHITECTURE.md`.
- New strings → `t!`/`tf!` in the code and their line in `locales/es.tsv`;
  `cargo test` warns if one is missing.
- `packaging/windows/LEEME.txt` and `packaging/linux/LEEME.txt` are maintained
  by hand, and so is the English `README.txt` next to each one; the Linux pair
  is the Windows pair adapted to the platform. Keep the four in sync when a
  button, a menu or a message changes.

## Pull requests

Fill in the template: what changes, how to test it and which gates pass. PRs
that touch the transport must say whether they were tested with a forced relay
and with a direct route.
