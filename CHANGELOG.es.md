# Changelog

Todos los cambios relevantes de CraftLink. El formato sigue
[Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/) y el proyecto usa
[versionado semántico](https://semver.org/lang/es/).

**Read this in [English](CHANGELOG.md).**

## [0.6.0] - 2026-12-01

### Añadido

- `--help` (`-h`, `--ayuda`) y `--version` (`-V`): el binario explica sus
  opciones y variables de entorno sin tocar Steam ni abrir la ventana.
- `--check-updates`: una petición a la API pública de GitHub, sin cuenta ni
  token, que dice si hay una versión más nueva.
- Comprobación automática de actualizaciones: como mucho una vez al día, en un
  hilo aparte, la ventana lee la etiqueta de la última release y muestra un
  aviso discreto con un botón **Descargar** que abre la página de la release.
  `CRAFTLINK_NO_UPDATE=1` la desactiva.
- El `.exe` lleva el icono de CraftLink y los datos de versión, así que el
  Explorador, la barra de tareas y Alt+Tab dejan de enseñar un binario genérico.
- Los paquetes de Linux incluyen el `.desktop` y el icono de 256×256; el
  AppImage también lo instala en `usr/share/icons/hicolor`.

### Cambiado

- El flujo de release exige `fmt --check`, `clippy -D warnings` y las pruebas
  antes de empaquetar, y la etiqueta tiene que coincidir con `Cargo.toml` o no
  se publica nada.
- Al reutilizar el cliente de Steam se resuelve primero el origen, así que un
  `steamclient.so -> linux64/steamclient.so` relativo (o una carpeta de Steam
  que sea un enlace) se enlaza bien. Un enlace roto de un intento anterior se
  reemplaza en vez de bloquear la instalación. El orden
  enlace duro → enlace simbólico → copia no cambia.

## [0.5.2] - 2026-12-01

### Añadido

- `AGENTS.md`: las reglas de contribución escritas para agentes de IA — los
  invariantes del protocolo, las constantes que no se tocan a ojo, el mapa de
  archivos, los comandos exactos y una definición de terminado.
- La plantilla de pull request pregunta ahora si un agente de IA escribió parte
  del cambio y si se actualizó el CHANGELOG.

### Cambiado

- Los mensajes de commit van en imperativo y en **inglés**, con prefijos
  opcionales (`net:`, `ui:`, `docs:`, `test:`, `build:`), para que humanos y
  agentes sigan la misma convención.
- `CONTRIBUTING.md` detalla las reglas de compatibilidad del protocolo, las
  constantes que siguen en español y lo que hay que actualizar en el mismo PR
  (pareja de CHANGELOG, documentos, pareja de README, manuales de los paquetes).

## [0.5.1] - 2026-12-01

### Cambiado

- Toda la documentación del proyecto está en inglés: `README.md`,
  `CHANGELOG.md`, `SECURITY.md`, `docs/ARCHITECTURE.md`, `docs/BUILD.md`,
  `locales/README.md` y el manual que viaja en los paquetes. Las versiones en
  español viven al lado (`README.es.md`, `CHANGELOG.es.md`, `SECURITY.es.md`,
  `LEEME.txt`), con enlace cruzado en cada archivo.
- Las notas del release de GitHub salen ahora del `CHANGELOG.md` inglés, y los
  pasos y nombres de job de los workflows también están en inglés.
- `README.md` reorganizado por lo que necesita primero quien llega nuevo
  (descarga, inicio rápido, rutas, problemas frecuentes) y las tripas después;
  los badges apuntan a la última release en vez de a una versión fija.
- Los documentos se renombran al inglés: `docs/ARQUITECTURA.md` pasa a
  `docs/ARCHITECTURE.md` y `docs/COMPILAR.md` a `docs/BUILD.md`.
- El `README.txt` de los paquetes es un manual completo en inglés, no un
  inicio rápido que remite al `LEEME.txt` español.

## [0.5.0] - 2026-11-30

### Añadido

- Documentación para contribuir en inglés ([`CONTRIBUTING.md`](CONTRIBUTING.md),
  con versión en español en [`CONTRIBUTING.es.md`](CONTRIBUTING.es.md)) y
  plantillas de issue y de pull request traducidas al inglés.
- `CRAFTLINK_MBPS` para ajustar el ritmo del túnel (1–1024 MiB/s; `0` deja el
  valor de Valve).

### Cambiado

- `main.rs` pasa de 5.849 líneas a un punto de entrada de ~240 y módulos por
  responsabilidad: `config`, `protocol`, `state`, `lan`, `steam`, `host`,
  `guest`, `console`, `cli`, `app`, `gui` y `tests`. Sin cambios de
  comportamiento.
- El techo de subida por conexión pasa de 4 a 32 MiB/s, con búferes
  proporcionales (8 MiB de envío, 4 MiB de recepción) y el ritmo elegido en el
  registro. El túnel lleva TCP: regular el ritmo de verdad es cosa de TCP, y
  Steam sólo pone el techo.

## [0.4.2] - 2026-11-30

### Cambiado

- Las DLL del cliente de Steam se enlazan junto al ejecutable (enlace duro)
  en vez de copiarse: hasta ~28 MB menos por instalación y siguen funcionando
  si Steam se desinstala. Si el volumen no admite enlaces se copian, como
  antes.

## [0.4.1] - 2026-11-30

### Arreglado

- El aviso verde de la ventana ya no enseña el código de sala al arrancar: el
  código sólo aparece cuando de verdad hay una sala abierta (o se pega uno).

## [0.4.0] - 2026-11-30

### Añadido

- Interfaz, registro y consola en **dos idiomas** (inglés y español),
  cambiables en caliente desde el menú del globo de la cabecera o con
  `idioma <código>` / `language <code>` en la consola. No hace falta reiniciar
  ni perder la sesión de Minecraft.
- Elección de idioma al arrancar: `--lang xx` / `--idioma xx`, la variable
  `CRAFTLINK_IDIOMA`, la línea `idioma=` de `craftlink.cfg` o, si no hay nada,
  el idioma del sistema (inglés cuando no se reconoce). La elección hecha en la
  ventana o en la consola se guarda en `craftlink.cfg`.
- `locales/README.md` con el formato del catálogo y los pasos para añadir un
  idioma nuevo.
- Comandos de consola en inglés (`kick`, `block`, `unblock`, `mode`,
  `recalibrate`, `language`) además de los españoles.
- README en inglés por defecto y [`README.es.md`](README.es.md) en español, con
  enlace cruzado.

### Cambiado

- Los textos visibles del código pasan a **inglés** como idioma de origen; el
  español vive en `locales/es.tsv`. Una traducción que falte cae al texto
  original: nunca deja la interfaz a medias.
- Las plantillas de `emit!`/`emit_err!` sin huecos también se traducen (antes
  sólo se traducían las que llevaban datos).
- Los dos motivos que viajan por la red (`TEXTO_EXPULSADO` y
  `TEXTO_BLOQUEADO`) siguen en español, porque forman parte del protocolo, y se
  traducen sólo al mostrarlos.
- `Cargo.toml` pasa a describir el proyecto en inglés, como el README.

## [0.3.1] - 2026-11-29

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

## [0.3.0] - 2026-11-29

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

## [0.2.0] - 2026-11-29

### Añadido

- Código de sala corto (`CL-XXXX-XXXX-XXXX`) que se puede dictar; el SteamID
  largo sigue valiendo.
- PIN opcional por sala, cambiable en caliente.
- Panel de jugadores en el Host con ruta, ping, velocidad y conexiones.
- Botones `[Expulsar]`, `[Bloquear]` y `[Desbloquear todos]`.
- Tarjeta «Tu enlace con el Host» para el invitado.
- Botón `[Pegar y conectar]`.

## [0.1.0] - 2026-11-29

### Añadido

- Primera versión: túnel TCP de Minecraft sobre Steam P2P (`ISteamNetworking`),
  anuncio LAN falso en el invitado y detección del «Abrir en LAN» en el Host.
- Modo ventana y modo consola (`--cli`).
- Arranque como *game server anónimo*: sin cuenta de Steam ni Steam abierto.
