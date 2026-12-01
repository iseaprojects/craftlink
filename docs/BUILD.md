# Building and packaging

CraftLink 0.6.0 is built with **stable** Rust on Windows and Linux x86-64. You
do not need to download the Steam SDK: the `steamworks-sys` crate ships the
*redistributable* libraries and its build script copies them to `OUT_DIR`.

## Requirements

### Common

- Stable Rust (the repo includes `rust-toolchain.toml`; `rustup` installs it
  automatically). The crates require 1.80 or newer and `Cargo.toml` declares
  `rust-version = "1.82"` (the code uses `Option::is_none_or`).
- Git.
- 4 GB of free RAM for LTO linking (CraftLink uses `lto = "thin"` and
  `codegen-units = 1`).

### Windows

- **Visual Studio 2022 Build Tools** with the “Desktop development with C++”
  workload (MSVC + Windows SDK). That is what links the `.exe`.
- PowerShell 7 (`pwsh`) for the packaging script; `Compress-Archive` ships with
  Windows.

### Linux

```bash
sudo apt install build-essential pkg-config libxkbcommon-dev libwayland-dev
```

To test the AppImage you need `fuse`/`libfuse2` and `squashfs-tools`; to build
it, `appimagetool` in `PATH` (or `APPIMAGETOOL=/path/to/binary`).

## Build

```bash
cargo build --release
# Windows: target\release\craftlink.exe
# Linux:   target/release/craftlink
```

On a machine with little CPU headroom (laptop, shared box):

```bash
CARGO_BUILD_JOBS=4 cargo build --release -j 4
```

On Windows, `build.rs` also compiles `packaging/windows/craftlink.ico` into the
`.exe` (through `winresource` and the resource compiler that comes with the
Build Tools), so Explorer, the taskbar and Alt+Tab show the CraftLink icon and
its version metadata. On Linux the icon is set by the window itself and shipped
in the packages.

## Quality gates

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

These are the same three checks CI runs on every *push*
(`.github/workflows/ci.yml`). The 44 tests do not touch the network; the only
one that downloads anything (`descarga_steamcmd`) is marked `#[ignore]` and is
run by hand:

```bash
cargo test -- --ignored
```

## Run locally

```bash
cargo run --release            # window
cargo run --release -- --cli   # console
cargo run --release -- --help
cargo run --release -- --version
cargo run --release -- --check-updates
```

On Windows, `steam_api64.dll` must be next to the `.exe`. The repo's `build.rs`
copies it there at build time (it takes it from the `steamworks-sys` output), so
`cargo run` works in a clean clone. On Linux, `.cargo/config.toml` adds an
`$ORIGIN` `RUNPATH`, so `libsteam_api.so` is found next to the binary without
touching `LD_LIBRARY_PATH`.

### Languages

The source strings are English and the translations live in `locales/` (see
[`locales/README.md`](../locales/README.md)). To try another language without
touching the configuration:

```bash
cargo run --release -- --lang es
craftlink --cli --lang en          # the console switches language too
```

`cargo test` includes the catalogue checks: if you add a string without
translating it in `es.tsv`, it fails and tells you which one.

## Packaging

### Windows

```powershell
pwsh -File scripts\empaquetar-windows.ps1
pwsh -File scripts\empaquetar-windows.ps1 -SkipBuild   # reuses target\release
```

Produces:

```text
dist\CraftLink\                        exe + steam_api64.dll + docs + scripts
dist\CraftLink-<version>-win64.zip     (~5 MB)
```

The ZIP does not include `steamclient64.dll`, `tier0_s64.dll` or
`vstdlib_s64.dll`: they belong to Valve, weigh ~28 MB and the program links them
(hard link, without using double the disk; it copies or downloads them if the
volume does not allow it) the first time.

### Linux

```bash
./scripts/empaquetar-linux.sh
SKIP_BUILD=1 ./scripts/empaquetar-linux.sh     # reuses target/release
```

Produces:

```text
dist/linux/CraftLink-<version>-linux-x86_64.tar.gz
dist/linux/CraftLink-<version>-x86_64.AppImage
```

- The version is read from `Cargo.toml`, as on Windows.
- The tarball also carries `craftlink.desktop` and the 256×256 icon under
  `share/icons/hicolor/`; the AppImage adds `.DirIcon` and the same hicolor
  path so the desktop environment can find the icon.
- `libsteam_api.so` is found in the Cargo registry, inside the `steamworks-sys`
  crate; there is no need to copy it by hand.
- The AppImage tries to include `steamclient.so` (~35 MB). Search order:
  `$STEAMCLIENT_SO`, `./steamclient.so`, `dist/linux/steamclient.so` and, with
  none of those, `scripts/obtener-steamclient.sh`, which downloads it from
  Valve's CDN.
- `APPIMAGETOOL` points at a specific `appimagetool`.

Useful variables: `CARGO_TARGET_DIR` (for example, to build outside the repo),
`CARGO_BUILD_JOBS`, `SKIP_BUILD`, `STEAMCLIENT_SO`, `APPIMAGETOOL`.

## CI and releases

- `ci.yml`: on every *push* to `main`, *pull request* or manual run, it runs
  `fmt`, `clippy` and `test` on Windows and Linux, and builds in release mode.
- `release.yml`: when a `v*` tag is pushed (or manually with
  `workflow_dispatch`), a `quality` job runs `fmt --check`,
  `clippy -D warnings` and the tests **before** either package is built. On a
  tag it also checks that the tag matches `Cargo.toml`; if it does not,
  packaging and publishing never start. Then it builds both packages, computes
  `SHA256SUMS.txt` and publishes a *release* with the ZIP, the tarball and the
  AppImage. The release notes come from the matching section of
  [`CHANGELOG.md`](../CHANGELOG.md).

```bash
git tag v0.6.0
git push origin v0.6.0
```

## Common problems

| Symptom | Cause and fix |
|---|---|
| `LINK : fatal error LNK1181: cannot open input file 'steam_api64.lib'` | The crate's *build script* did not run: delete `target/` and build again. |
| `error while loading shared libraries: libsteam_api.so` | You are running the binary outside its folder. Copy `libsteam_api.so` next to it or use the package. |
| `appimagetool: command not found` | Install it or pass it with `APPIMAGETOOL=`. The tarball is still produced. |
| The AppImage does not start on Ubuntu 24.04 | `libfuse2` is missing: `sudo apt install libfuse2`. |
| `cargo build` takes forever | That is LTO with `codegen-units = 1`. Lower `-j` if the machine is tight, do not remove it. |
