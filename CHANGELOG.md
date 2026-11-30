# Changelog

Todos los cambios relevantes de CraftLink. El formato sigue
[Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/) y el proyecto usa
[versionado semántico](https://semver.org/lang/es/).

## [No publicado]

- Nada por ahora.

## [0.3.1] — 2026-11-29

### Añadido

- Ventana rediseñada en dos columnas: a la izquierda lo que haces, a la derecha
  la ruta y la ayuda (o los jugadores, si eres Host).
- «Abrir mi mundo» y «Unirme a un mundo» como pestañas de la misma tarjeta.
- Selector de ruta en cuatro chips (2×2) con el nombre y la explicación del
  modo elegido debajo.
- El registro pasa a un panel fijo abajo, siempre visible y redimensionable.
- La ventana arranca a 960×800 y apila las columnas por debajo de 820 px.
- Aviso «Cambiando a «modo»…» mientras Steam confirma el cambio de ruta, con
  tope de 8 s.

### Corregido

- El cambio de ruta se aplicaba, pero la tarjeta seguía enseñando la ruta
  anterior hasta que Steam publicaba la nueva (hasta ~2 s de desfase).
- El túnel perdía paquetes en ráfagas al cargar chunks: si el búfer de Steam se
  llenaba, se descartaban. Ahora hay cola de reintento por conexión.
- Techo de subida por conexión: de los 256 KiB/s por defecto de Valve a 4 MiB/s.
- Retardo añadido por el túnel: de ~37 ms a ~10 ms (intervalo del *pump* de
  callbacks de 12 ms a 2 ms, `ReliableNoNagle`).
- El campo del código usaba un código real como *placeholder* y parecía relleno.

## [0.3.0] — 2026-11-29

### Añadido

- Transporte migrado a `ISteamNetworkingSockets` (SDR) con dos puertos virtuales:
  uno que prefiere la ruta directa y otro que sólo admite relay.
- Selector «Ruta de conexión» con cuatro modos: Inteligente, Automático, Solo
  Directo y Forzar Relay, cambiables con la sesión abierta.
- SmartRoute: medición de las dos rutas con mediana, jitter y pérdidas, y
  elección razonada de la mejor. Botón `[Recalibrar ruta]`.
- «Abrir tu mundo» admite servidor dedicado o puerto manual, sin esperar el
  anuncio de Minecraft.
- El invitado ve su dirección local para «Conexión directa».
- Al expulsar o bloquear, el invitado ve el motivo y deja de reintentar.

### Cambiado

- La ruta real (directa o relay, con su POP y su extremo) se lee de Steam y se
  muestra en el panel y en la tarjeta del invitado.

## [0.2.0] — 2026-11-29

### Añadido

- Código de sala corto (`CL-XXXX-XXXX-XXXX`) que se puede dictar; el SteamID
  largo sigue valiendo.
- PIN opcional por sala, cambiable en caliente.
- Panel de jugadores en el Host con ruta, ping, velocidad y conexiones.
- Botones `[Expulsar]`, `[Bloquear]` y `[Desbloquear todos]`.
- Tarjeta «Tu enlace con el Host» para el invitado.
- Botón `[Pegar y conectar]`.

## [0.1.0] — 2026-11-29

### Añadido

- Primera versión: túnel TCP de Minecraft sobre Steam P2P (`ISteamNetworking`),
  anuncio LAN falso en el invitado y detección del «Abrir en LAN» en el Host.
- Modo ventana y modo consola (`--cli`).
- Arranque como *game server anónimo*: sin cuenta de Steam ni Steam abierto.
