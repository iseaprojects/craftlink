#!/usr/bin/env bash
# Descarga steamclient.so del CDN oficial de Valve y lo deja en DESTINO.
#
#   ./scripts/obtener-steamclient.sh dist/linux
#
# Imprime en stdout la ruta del archivo resultante. El AppImage lo lleva dentro
# para no descargar nada en el primer arranque; el tarball no lo necesita (el
# programa lo pide solo si el equipo no tiene Steam).

set -euo pipefail

DESTINO="${1:-$PWD}"
MANIFIESTO="https://steamcdn-a.akamaihd.net/client/steam_client_ubuntu12"
CDN="https://steamcdn-a.akamaihd.net/client"

mkdir -p "$DESTINO"
TRABAJO="$(mktemp -d)"
trap 'rm -rf "$TRABAJO"' EXIT

curl -L -sS --fail --max-time 120 -o "$TRABAJO/manifiesto" "$MANIFIESTO"

PAQUETE="$(python3 - "$TRABAJO/manifiesto" <<'PY'
import sys

dentro = False
for linea in open(sys.argv[1], encoding="utf-8", errors="replace"):
    texto = linea.strip()
    comillas = texto.count('"')
    if comillas == 2:
        dentro = texto.strip('"') == "bins_sdk_ubuntu12"
    elif comillas == 4 and dentro and texto.startswith('"file"'):
        print(texto.rsplit('"', 2)[1])
        break
PY
)"

if [[ -z "$PAQUETE" ]]; then
    echo "El manifiesto de Valve no trae bins_sdk_ubuntu12" >&2
    exit 1
fi

curl -L -sS --fail --max-time 600 -o "$TRABAJO/cliente.zip" "$CDN/$PAQUETE"

python3 - "$TRABAJO/cliente.zip" "$DESTINO/steamclient.so" <<'PY'
import shutil
import sys
import zipfile

with zipfile.ZipFile(sys.argv[1]) as paquete:
    with paquete.open("linux64/steamclient.so") as origen:
        with open(sys.argv[2], "wb") as destino:
            shutil.copyfileobj(origen, destino)
PY

chmod 644 "$DESTINO/steamclient.so"
echo "$DESTINO/steamclient.so"
