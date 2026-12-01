# Compilar y empaquetar

CraftLink 0.3.1 se compila con Rust **stable** en Windows y Linux x86-64. No hace
falta descargar el SDK de Steam: el crate `steamworks-sys` trae las bibliotecas
del *redistributable* y su *build script* las copia a `OUT_DIR`.

## Requisitos

### Común

- Rust stable (el repo incluye `rust-toolchain.toml`; `rustup` lo instala solo).
  `steamworks-sys` exige 1.80 o superior.
- Git.
- 4 GB de RAM libres para el enlace con LTO (CraftLink usa `lto = "thin"` y
  `codegen-units = 1`).

### Windows

- **Visual Studio 2022 Build Tools** con la carga «Desarrollo para el escritorio
  con C++» (MSVC + Windows SDK). Es lo que enlaza el `.exe`.
- PowerShell 7 (`pwsh`) para el script de empaquetado; `Compress-Archive` viene
  con Windows.

### Linux

```bash
sudo apt install build-essential pkg-config libxkbcommon-dev libwayland-dev
```

Para probar el AppImage hacen falta `fuse`/`libfuse2` y `squashfs-tools`; para
construirlo, `appimagetool` en el `PATH` (o `APPIMAGETOOL=/ruta/al/binario`).

## Compilar

```bash
cargo build --release
# Windows: target\release\craftlink.exe
# Linux:   target/release/craftlink
```

Con poco margen de CPU (portátil, máquina compartida):

```bash
CARGO_BUILD_JOBS=4 cargo build --release -j 4
```

## Calidad

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Son las mismas tres comprobaciones que corre la CI en cada *push*
(`.github/workflows/ci.yml`). Los 29 tests no tocan la red; el único que
descarga algo (`descarga_steamcmd`) está marcado `#[ignore]` y se lanza a mano:

```bash
cargo test -- --ignored
```

## Ejecutar en local

```bash
cargo run --release            # ventana
cargo run --release -- --cli   # consola
```

En Windows, `steam_api64.dll` tiene que estar junto al `.exe`. El `build.rs` del
repo la copia ahí al compilar (la saca de la salida de `steamworks-sys`), así
que `cargo run` funciona en un clon limpio. En Linux, el `.cargo/config.toml`
añade un `RUNPATH` de `$ORIGIN`, así que `libsteam_api.so` se busca junto al
binario sin tocar `LD_LIBRARY_PATH`.

### Idiomas

Los textos de origen están en inglés y las traducciones viven en `locales/`
(ver [`locales/README.md`](../locales/README.md)). Para probar otra lengua sin
tocar la configuración:

```bash
cargo run --release -- --lang es
craftlink --cli --lang en          # la consola también cambia de idioma
```

`cargo test` incluye las pruebas del catálogo: si añades un texto sin
traducirlo a `es.tsv`, falla y dice cuál.


## Empaquetar

### Windows

```powershell
pwsh -File scripts\empaquetar-windows.ps1
pwsh -File scripts\empaquetar-windows.ps1 -SkipBuild   # reutiliza target\release
```

Genera:

```text
dist\CraftLink\                        exe + steam_api64.dll + textos + scripts
dist\CraftLink-<versión>-win64.zip     (~5 MB)
```

El ZIP no lleva `steamclient64.dll`, `tier0_s64.dll` ni `vstdlib_s64.dll`: son
de Valve, pesan ~28 MB y el programa los enlaza (enlace duro, sin gastar disco
dos veces; los copia o los descarga si el volumen no lo permite) la primera vez.

### Linux

```bash
./scripts/empaquetar-linux.sh
SKIP_BUILD=1 ./scripts/empaquetar-linux.sh     # reutiliza target/release
```

Genera:

```text
dist/linux/CraftLink-<versión>-linux-x86_64.tar.gz
dist/linux/CraftLink-<versión>-x86_64.AppImage
```

- La versión se lee de `Cargo.toml`, igual que en Windows.
- `libsteam_api.so` se localiza en el registro de Cargo, dentro del crate
  `steamworks-sys`; no hay que copiarlo a mano.
- El AppImage intenta incluir `steamclient.so` (~35 MB). Orden de búsqueda:
  `$STEAMCLIENT_SO`, `./steamclient.so`, `dist/linux/steamclient.so` y, si no
  hay ninguno, `scripts/obtener-steamclient.sh`, que lo baja del CDN de Valve.
- `APPIMAGETOOL` permite apuntar a un `appimagetool` concreto.

Variables útiles: `CARGO_TARGET_DIR` (por ejemplo, para compilar fuera del
repo), `CARGO_BUILD_JOBS`, `SKIP_BUILD`, `STEAMCLIENT_SO`, `APPIMAGETOOL`.

## CI y releases

- `ci.yml`: en cada *push* a `main`, *pull request* o ejecución manual, corre
  `fmt`, `clippy` y `test` en Windows y Linux, y compila en release.
- `release.yml`: al empujar una etiqueta `v*` (o a mano con `workflow_dispatch`)
  compila los dos paquetes, calcula `SHA256SUMS.txt` y publica un *release* con
  el ZIP, el tarball y el AppImage.

```bash
git tag v0.3.1
git push origin v0.3.1
```

## Problemas típicos

| Síntoma | Causa y solución |
|---|---|
| `LINK : fatal error LNK1181: no se puede abrir el archivo de entrada 'steam_api64.lib'` | Falta el *build script* del crate: borra `target/` y vuelve a compilar. |
| `error while loading shared libraries: libsteam_api.so` | Estás ejecutando el binario fuera de su carpeta. Copia `libsteam_api.so` al lado o usa el paquete. |
| `appimagetool: command not found` | Instálalo o pásalo con `APPIMAGETOOL=`. El tarball se genera igualmente. |
| El AppImage no arranca en Ubuntu 24.04 | Falta `libfuse2`: `sudo apt install libfuse2`. |
| `cargo build` tarda muchísimo | Es el LTO con `codegen-units = 1`. Baja `-j` si la máquina va justa, no lo quites. |
