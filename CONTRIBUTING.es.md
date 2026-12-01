# Cómo contribuir

Gracias por mirar el código. CraftLink es un proyecto pequeño y con una regla
por encima de las demás: **que siga siendo abrir, pegar un código y jugar**.

**Read this in [English](CONTRIBUTING.md).**

**Si eres un agente de IA** (o lo estás dirigiendo), lee primero
[`AGENTS.md`](AGENTS.md): son las mismas reglas escritas para una máquina, con
los comandos exactos, los invariantes del protocolo y el mapa de archivos.

## Antes de tocar nada

1. Lee [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md). El transporte y la
   aplicación están separados a propósito; casi todos los errores vienen de
   mezclarlos.
2. Comprueba que compila y que las tres puertas pasan:

   ```bash
   cargo fmt --check
   cargo clippy --all-targets -- -D warnings
   cargo test
   ```

3. Si vas a cambiar la red, prueba contra dos instancias reales: el túnel no se
   puede validar con mocks.

## Reparto del código

`src/main.rs` es sólo el punto de entrada y el cableado del crate. El resto son
módulos con una única responsabilidad:

| Archivo | Responsabilidad |
|---|---|
| `main.rs` | Documentación del crate, macros, cableado de módulos y `main()`. |
| `config.rs` | Constantes de tiempos, puertos y búferes. |
| `protocol.rs` | Formato de paquete, códigos de sala, PIN y motivos de rechazo. |
| `state.rs` | Registro, estado de la ventana, filas de peers y órdenes entre ventana y núcleo. |
| `lan.rs` | Descubrimiento LAN de Minecraft y anuncio del mundo falso. |
| `steam.rs` | Cliente de Steam embebido (localizar, enlazar, descargar) y arranque del GameServer anónimo. |
| `host.rs` | Modo Host: peers, PIN, moderación y túnel al Minecraft local. |
| `guest.rs` | Modo invitado: mundo falso, conexión al Host y bombeo TCP. |
| `console.rs` | Banner, órdenes de consola y utilidades de arranque. |
| `cli.rs` | Modo clásico `--cli`. |
| `app.rs` | Puente entre la ventana y Host/Invitado. |
| `gui.rs` | La ventana egui. Sólo pinta. |
| `sockets.rs` | Transporte SDR: dos vports, SmartRoute, búferes y cola de reintento. |
| `i18n.rs` | Motor de traducciones, detección de idioma y tests de cobertura. |
| `tests.rs` | Tests unitarios del protocolo, los códigos de sala y los dos modos. |
| `bin/gsprobe.rs` | Sonda de laboratorio: ¿hablan dos GameServer anónimos por P2P? |

Si un cambio hace que un módulo haga dos cosas sin relación, pártelo en vez de
engordar el archivo. Mantén la superficie `pub(crate)` tan pequeña como permita
el compilador.

## Estilo

- **Idioma del producto**: todo lo que ve el usuario (ventana, registro,
  consola, errores) va en **inglés** dentro del código y **siempre** por `t!`,
  `tf!`, `emit!` o `emit_err!`. Una cadena suelta en la interfaz es un error.
  El español vive en `locales/es.tsv`; ver [`locales/README.md`](locales/README.md).
- **Idioma de lo demás**: la documentación, los mensajes de commit, los pull
  requests y los issues van en **inglés**. Los comentarios del código y los
  nombres de tipos y funciones siguen en español (`ModoRuta`, `FijarModo`),
  salvo los que vienen de Steam (`SteamId`, `NetworkingConfigValue`). No
  traduzcas en masa los comentarios que ya existen: los diffs mezclados no se
  pueden revisar.
- **Comentarios**: explican *por qué*, no *qué*. Si un número es raro (un
  timeout, un búfer, un umbral), di de dónde sale.
- **Formato**: `cargo fmt`. Nada de cambios masivos de formato mezclados con un
  arreglo.
- **Dependencias**: se añaden con justificación en el PR. El árbol es
  deliberadamente corto: `tokio`, `steamworks`, `steamworks-sys`, `eframe`,
  `raw-window-handle`, `socket2`, `arboard` y `zip` (sólo Unix). El
  `Cargo.lock` se versiona.
- **`unsafe`**: sólo para la API nativa de Steam (`sockets.rs`, la consola de
  Windows y el respaldo del portapapeles), siempre con un comentario que diga
  por qué no basta el wrapper seguro.
- **Rendimiento**: el programa se compila y se usa en portátiles mientras se
  juega. Nada de sondeos a 60 Hz ni de hilos que giren en vacío.

## Commits y ramas

- Commits en imperativo y en **inglés**: `fix relay switching with an open
  session`, `add the per-connection retry queue`. Si el cambio es grande, usa
  prefijos: `net:`, `ui:`, `docs:`, `test:`, `build:`.
- Un commit = una idea. No mezcles un reformateo, un arreglo y un renombrado.
- Ramas cortas: `fix/relay-switch`, `feat/pin-visible`, `docs/agents`.
- Un *pull request* = un cambio con sentido propio. Si mezclas rediseño y
  arreglo de red, se revisa mal.

## Pruebas

- Unitarias en el mismo módulo (`#[cfg(test)] mod tests`), sin red.
- Lo que toque Steam se prueba a mano con dos instancias y se documenta en el
  PR: qué se hizo, qué se vio en el registro y captura si aplica.
- Los escenarios que importan: PIN correcto/incorrecto, LAN, relay, cambio de
  modo con sesión abierta, expulsar, bloquear, varios invitados y transferencia
  grande (cargar chunks).
- `cargo test` pasa también los tests de cobertura de traducciones: un texto
  nuevo con `t!`/`tf!` sin su línea en `locales/es.tsv` rompe la compilación.
- El único test que descarga (~15 MB) está marcado `#[ignore]`; se lanza a
  propósito con `cargo test -- --ignored`.

## Cambiar el protocolo

El Host y el invitado pueden ser compilaciones distintas durante un release,
así que los bytes que viajan son una superficie de compatibilidad:

- La cabecera es `[ConnID: u32 LE][Acción: u8][payload…]`; los números de
  acción están congelados (`CONNECT` 0 … `RECHAZO` 8). Una acción nueva lleva un
  número nuevo; nunca se reutiliza uno.
- `CONN_CONTROL` (0) está reservado para `HELLO`, `INFO`, `PING`, `PONG` y
  `RECHAZO`; los datos del juego nunca viajan ahí.
- Los motivos de cierre (`1001` expulsado, `1002` bloqueado) y el motivo del PIN
  (`MSG_PIN`) viajan como constantes del protocolo y siguen en español; sólo se
  traducen al mostrarlos (`motivo_visible`).
- Un cambio que rompa a un peer antiguo tiene que decirlo en el PR y en el
  CHANGELOG.

## Documentación

- Cambios visibles → `CHANGELOG.md` y su espejo en español `CHANGELOG.es.md`
  (las notas del release se publican desde `CHANGELOG.md`).
- Cambios de arquitectura → `docs/ARCHITECTURE.md`.
- Cambios de compilación, CI o empaquetado → `docs/BUILD.md`.
- Textos nuevos → `t!`/`tf!` en el código y su línea en `locales/es.tsv`.
- El README existe dos veces (`README.md`, `README.es.md`) y también la política
  de seguridad y esta guía: cambia las dos caras en el mismo PR.
- Los textos de `packaging/windows/LEEME.txt` y `packaging/linux/LEEME.txt` se
  mantienen a mano, igual que el `README.txt` inglés que va al lado de cada
  uno; el par de Linux es el de Windows adaptado a la plataforma. Mantén los
  cuatro sincronizados cuando cambie un botón, un menú o un mensaje.

## Pull requests

Rellena la plantilla: qué cambia, cómo probarlo y qué puertas pasan. Los PR que
tocan el transporte deben indicar si se probaron con relay forzado y con ruta
directa. Si un agente de IA escribió parte del cambio, dilo: no descalifica el
PR, pero le dice al revisor qué mirar dos veces.

## Definición de terminado

- [ ] Pasan `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` y
      `cargo test`.
- [ ] El texto nuevo visible pasa por las macros de traducción y tiene su línea
      en `locales/es.tsv`.
- [ ] `CHANGELOG.md` y `CHANGELOG.es.md` describen el cambio.
- [ ] Los documentos que nombran un botón, una orden o un archivo están al día.
- [ ] Los cambios de red se han probado con dos instancias reales; el PR dice
      cómo.
