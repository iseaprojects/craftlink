#!/usr/bin/env bash
# Empaqueta CraftLink para Linux x86-64: tarball y AppImage.
#
#   ./scripts/empaquetar-linux.sh              # compila y empaqueta
#   SKIP_BUILD=1 ./scripts/empaquetar-linux.sh # usa target/release ya compilado
#
# Deja en dist/linux/:
#   CraftLink-<versión>-linux-x86_64.tar.gz
#   CraftLink-<versión>-x86_64.AppImage
#
# La versión se lee de Cargo.toml.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
if [[ -z "$VERSION" ]]; then
    echo "No pude leer la versión de Cargo.toml" >&2
    exit 1
fi

echo "CraftLink $VERSION — empaquetando para Linux x86-64"

TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
BIN="$TARGET_DIR/release/craftlink"

if [[ "${SKIP_BUILD:-0}" != "1" ]]; then
    cargo build --release -j "${CARGO_BUILD_JOBS:-4}"
fi
if [[ ! -x "$BIN" ]]; then
    echo "Falta $BIN. Compila antes con 'cargo build --release'." >&2
    exit 1
fi

DIST="$ROOT/dist/linux"
mkdir -p "$DIST"

# steam_api se enlaza en tiempo de ejecución: debe ir junto al binario.
SO="$(find "${CARGO_HOME:-$HOME/.cargo}/registry/src" \
    -path '*steamworks-sys-*/lib/steam/redistributable_bin/linux64/libsteam_api.so' \
    -print -quit)"
if [[ -z "$SO" ]]; then
    echo "No encuentro libsteam_api.so en el registro de Cargo." >&2
    exit 1
fi

# ---------------------------------------------------------------------------
# 1. Tarball
# ---------------------------------------------------------------------------
STAGE="$DIST/CraftLink-$VERSION-linux-x86_64"
rm -rf "$STAGE"
mkdir -p "$STAGE"
install -m 755 "$BIN" "$STAGE/craftlink"
install -m 644 "$SO" "$STAGE/libsteam_api.so"
install -m 644 "$ROOT/packaging/linux/LEEME.txt" "$STAGE/LEEME.txt"
install -m 644 "$ROOT/packaging/linux/README.txt" "$STAGE/README.txt"
# Icono y lanzador para quien quiera integrarlo en el escritorio; el binario
# ya lleva el icono de la ventana dibujado por dentro.
install -D -m 644 "$ROOT/packaging/linux/craftlink.png" \
    "$STAGE/share/icons/hicolor/256x256/apps/craftlink.png"
sed "s/^X-AppImage-Version=.*/X-AppImage-Version=$VERSION/" \
    "$ROOT/packaging/linux/craftlink.desktop" > "$STAGE/craftlink.desktop"

TAR="$DIST/CraftLink-$VERSION-linux-x86_64.tar.gz"
rm -f "$TAR"
tar -C "$DIST" -czf "$TAR" "CraftLink-$VERSION-linux-x86_64"

# ---------------------------------------------------------------------------
# 2. AppImage
# ---------------------------------------------------------------------------
APPDIR="$DIST/CraftLink.AppDir"
rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin"

install -m 755 "$BIN" "$APPDIR/usr/bin/craftlink"
install -m 644 "$SO" "$APPDIR/usr/bin/libsteam_api.so"
install -m 755 "$ROOT/packaging/linux/AppRun" "$APPDIR/AppRun"
install -m 644 "$ROOT/packaging/linux/craftlink.png" "$APPDIR/craftlink.png"
cp "$APPDIR/craftlink.png" "$APPDIR/.DirIcon"
install -D -m 644 "$ROOT/packaging/linux/craftlink.png" \
    "$APPDIR/usr/share/icons/hicolor/256x256/apps/craftlink.png"
install -m 644 "$ROOT/packaging/linux/LEEME.txt" "$APPDIR/LEEME.txt"
    install -m 644 "$ROOT/packaging/linux/README.txt" "$APPDIR/README.txt"
sed "s/^X-AppImage-Version=.*/X-AppImage-Version=$VERSION/" \
    "$ROOT/packaging/linux/craftlink.desktop" > "$APPDIR/craftlink.desktop"

# El AppImage lleva dentro el cliente de Steam para no descargar nada al
# arrancar. Si no está a mano, se pide al CDN de Valve.
STEAMCLIENT="${STEAMCLIENT_SO:-}"
if [[ -z "$STEAMCLIENT" ]]; then
    for candidato in "$ROOT/steamclient.so" "$DIST/steamclient.so"; do
        if [[ -f "$candidato" ]]; then
            STEAMCLIENT="$candidato"
            break
        fi
    done
fi
if [[ -z "$STEAMCLIENT" ]]; then
    if STEAMCLIENT="$("$ROOT/scripts/obtener-steamclient.sh" "$DIST" 2>/dev/null)"; then
        :
    else
        STEAMCLIENT=""
        echo "Aviso: sin steamclient.so; el AppImage lo descargará al primer arranque." >&2
    fi
fi
if [[ -n "$STEAMCLIENT" && -f "$STEAMCLIENT" ]]; then
    install -m 644 "$STEAMCLIENT" "$APPDIR/usr/bin/steamclient.so"
fi

APPIMAGE_TOOL="${APPIMAGETOOL:-appimagetool}"
if ! command -v "$APPIMAGE_TOOL" >/dev/null 2>&1; then
    echo "No encuentro appimagetool. Instálalo o define APPIMAGETOOL=/ruta/appimagetool." >&2
    echo "El tarball ya está hecho: $TAR"
    exit 1
fi

OUT="$DIST/CraftLink-$VERSION-x86_64.AppImage"
rm -f "$OUT"
ARCH=x86_64 "$APPIMAGE_TOOL" --no-appstream "$APPDIR" "$OUT" >/dev/null

echo "Listo:"
ls -lh "$TAR" "$OUT" | awk '{print "  " $9 " (" $5 ")"}'
