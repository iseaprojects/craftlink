# Changelog

All notable changes to CraftLink. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[semantic versioning](https://semver.org/).

**Read this in [Spanish](CHANGELOG.es.md).**

## [0.6.0] - 2026-12-01

### Added

- `--help` (`-h`, `--ayuda`) and `--version` (`-V`): the binary explains its
  flags and environment variables without touching Steam or opening the
  window.
- `--check-updates`: one request to GitHub's public API, no account and no
  token, that tells whether there is a newer release.
- Automatic update check: at most once a day, in a background thread, the
  window reads the latest release tag and shows a discreet banner with a
  **Download** button that opens the release page. `CRAFTLINK_NO_UPDATE=1`
  turns it off.
- The `.exe` carries the CraftLink icon and version metadata, so Explorer, the
  taskbar and Alt+Tab no longer show a generic binary.
- Linux packages ship the `.desktop` file and the 256×256 icon; the AppImage
  also installs it under `usr/share/icons/hicolor`.

### Changed

- The release workflow now gates packaging on `fmt --check`,
  `clippy -D warnings` and the tests, and the tag must match `Cargo.toml` or
  nothing is published.
- Reusing the Steam client resolves the source first, so a relative
  `steamclient.so -> linux64/steamclient.so` (or a Steam folder that is itself
  a symlink) is linked correctly. A broken link left by an earlier attempt is
  replaced instead of blocking the install. The
  hardlink → symlink → copy order is unchanged.

## [0.5.2] - 2026-12-01

### Added

- `AGENTS.md`: the contribution rules written for AI agents — the invariants
  of the wire protocol, the constants that must not be tuned by feel, the file
  map, the exact commands and a definition of done.
- The pull request template now asks whether an AI agent wrote part of the
  change, and whether the CHANGELOG was updated.

### Changed

- Commit messages are in imperative **English** with optional prefixes
  (`net:`, `ui:`, `docs:`, `test:`, `build:`), so human and automated
  contributors follow the same convention.
- `CONTRIBUTING.md` now spells out the wire-compatibility rules, the protocol
  constants that stay in Spanish, and what has to be updated in the same PR
  (CHANGELOG pair, docs, README pair, packaging manuals).

## [0.5.1] - 2026-12-01

### Changed

- The whole project documentation is in English: `README.md`, `CHANGELOG.md`,
  `SECURITY.md`, `docs/ARCHITECTURE.md`, `docs/BUILD.md`,
  `locales/README.md` and the manual shipped in the packages. The Spanish
  versions live next to them (`README.es.md`, `CHANGELOG.es.md`,
  `SECURITY.es.md`, `LEEME.txt`), with a cross-link in every file.
- GitHub release notes now come from the English `CHANGELOG.md`, and the
  workflow steps and job names are in English too.
- `README.md` reorganised around what a newcomer needs first (download, quick
  start, routes, troubleshooting) and the internals afterwards; the badges
  point at the latest release instead of a hard-coded version.
- The documentation files are renamed to English: `docs/ARQUITECTURA.md` is
  now `docs/ARCHITECTURE.md` and `docs/COMPILAR.md` is now `docs/BUILD.md`.
- `README.txt` in the packages is a full manual in English, not a quick start
  pointing at the Spanish `LEEME.txt`.

## [0.5.0] - 2026-11-30

### Added

- Contributing documentation in English ([`CONTRIBUTING.md`](CONTRIBUTING.md),
  with a Spanish version in [`CONTRIBUTING.es.md`](CONTRIBUTING.es.md)) and the
  issue and pull request templates translated.
- `CRAFTLINK_MBPS` to tune the tunnel rate (1–1024 MiB/s; `0` leaves Valve's
  default).

### Changed

- `main.rs` goes from 5,849 lines to a ~240-line entry point plus modules with
  one responsibility each: `config`, `protocol`, `state`, `lan`, `steam`,
  `host`, `guest`, `console`, `cli`, `app`, `gui` and `tests`. No behaviour
  changes.
- The per-connection upload ceiling goes from 4 to 32 MiB/s, with proportional
  buffers (8 MiB send, 4 MiB receive) and the chosen rate printed in the log.
  The tunnel carries TCP: TCP is what really paces it, and Steam only sets the
  ceiling.

## [0.4.2] - 2026-11-30

### Changed

- The Steam client DLLs are hard-linked next to the executable instead of
  copied: up to ~28 MB less per install, and they keep working if Steam is
  uninstalled. If the volume does not support links they are copied, as before.

## [0.4.1] - 2026-11-30

### Fixed

- The green notice in the window no longer shows the room code at startup: the
  code only appears when there really is an open room (or one is pasted).

## [0.4.0] - 2026-11-30

### Added

- Interface, log and console in **two languages** (English and Spanish),
  switchable on the fly from the globe menu in the header or with
  `language <code>` / `idioma <código>` in the console. No restart and no
  losing the Minecraft session.
- Language choice at startup: `--lang xx` / `--idioma xx`, the
  `CRAFTLINK_IDIOMA` environment variable, the `idioma=` line in
  `craftlink.cfg` or, with none of those, the system language (English when it
  is not recognised). The choice made in the window or the console is saved to
  `craftlink.cfg`.
- `locales/README.md` with the catalogue format and the steps to add a new
  language.
- Console commands in English (`kick`, `block`, `unblock`, `mode`,
  `recalibrate`, `language`) as well as the Spanish ones.
- English README by default and [`README.es.md`](README.es.md) in Spanish, with
  a cross-link.

### Changed

- User-visible strings in the code move to **English** as the source language;
  Spanish lives in `locales/es.tsv`. A missing translation falls back to the
  original text: the interface is never left half-done.
- `emit!`/`emit_err!` templates with no placeholders are translated too (before,
  only the ones carrying data were).
- The two reasons that travel over the network (`TEXTO_EXPULSADO` and
  `TEXTO_BLOQUEADO`) stay in Spanish, because they are part of the protocol,
  and are translated only when displayed.
- `Cargo.toml` now describes the project in English, like the README.

## [0.3.1] - 2026-11-29

### Added

- Window redesigned into two columns: what you do on the left, the route and
  the help (or the players, if you are the Host) on the right.
- “Open my world” and “Join a world” as tabs of the same card.
- Route selector in four chips (2×2) with the name and explanation of the
  chosen mode underneath.
- The log becomes a fixed panel at the bottom, always visible and resizable.
- The window starts at 960×800 and stacks the columns below 820 px.
- “Switching to «mode»…” notice while Steam confirms the route change, with an
  8 s cap.

### Fixed

- The route change was applied, but the card kept showing the previous route
  until Steam published the new one (up to ~2 s of lag).
- The tunnel lost packets in bursts when loading chunks: if the Steam buffer
  filled up, they were dropped. There is now a per-connection retry queue.
- Per-connection upload ceiling: from Valve's 256 KiB/s default to 4 MiB/s.
- Delay added by the tunnel: from ~37 ms to ~10 ms (callback pump interval from
  12 ms to 2 ms, `ReliableNoNagle`).
- The code field used a real code as a *placeholder* and looked pre-filled.

## [0.3.0] - 2026-11-29

### Added

- Transport migrated to `ISteamNetworkingSockets` (SDR) with two virtual ports:
  one that prefers the direct route and one that only allows relay.
- “Connection route” selector with four modes: Smart, Automatic, Direct Only
  and Force Relay, switchable with the session open.
- SmartRoute: measurement of both routes with median, jitter and loss, and a
  reasoned choice of the best one. `[Recalibrate route]` button.
- “Open your world” accepts a dedicated server or a manual port, without
  waiting for the Minecraft announcement.
- The guest sees its local address for “Direct Connection”.
- When kicked or blocked, the guest sees the reason and stops retrying.

### Changed

- The real route (direct or relay, with its POP and endpoint) is read from
  Steam and shown in the panel and in the guest's card.

## [0.2.0] - 2026-11-29

### Added

- Short room code (`CL-XXXX-XXXX-XXXX`) that can be dictated; the long SteamID
  still works.
- Optional per-room PIN, changeable on the fly.
- Player panel on the Host with route, ping, speed and connections.
- `[Kick]`, `[Block]` and `[Unblock all]` buttons.
- “Your link to the Host” card for the guest.
- `[Paste and connect]` button.

## [0.1.0] - 2026-11-29

### Added

- First version: Minecraft TCP tunnel over Steam P2P
  (`ISteamNetworking`), fake LAN announcement on the guest and “Open to LAN”
  detection on the Host.
- Window mode and console mode (`--cli`).
- Startup as an *anonymous game server*: no Steam account and no Steam running.
