# Cómo contribuir

Gracias por mirar el código. CraftLink es un proyecto pequeño y con una regla
por encima de las demás: **que siga siendo abrir, pegar un código y jugar**.

## Antes de tocar nada

1. Lee [`docs/ARQUITECTURA.md`](docs/ARQUITECTURA.md). El transporte y la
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

## Estilo

- **Idioma**: los textos visibles (interfaz, registro, consola) van en inglés
  dentro del código y **siempre** por `t!`, `tf!`, `emit!` o `emit_err!`; nada
  de cadenas sueltas en la interfaz. La traducción al español vive en
  `locales/es.tsv` (ver [`locales/README.md`](locales/README.md)). Comentarios,
  documentos, nombres de tipos y funciones siguen en español (`ModoRuta`,
  `FijarModo`), salvo los que vienen de Steam (`SteamId`,
  `NetworkingConfigValue`). Los commits también van en español.
- **Comentarios**: explican *por qué*, no *qué*. Si un número es raro (un
  timeout, un búfer, un umbral), di de dónde sale.
- **Formato**: `cargo fmt`. Nada de cambios masivos de formato mezclados con un
  arreglo.
- **Dependencias**: se añaden con justificación. El árbol actual es deliberadamente
  corto: `tokio`, `steamworks`, `eframe`, `socket2`, `arboard` y `zip`.
- **Rendimiento**: el programa se compila y se usa en portátiles mientras se
  juega. Nada de sondeos a 60 Hz ni de hilos que giren en vacío.

## Commits y ramas

- Commits en imperativo y en español: `arregla el relay al cambiar de modo`,
  `añade la cola de reintento`. Si el cambio es grande, usa prefijos
  (`red:`, `ui:`, `docs:`, `test:`).
- Ramas cortas: `fix/relay-cambio`, `feat/pin-visible`.
- Un *pull request* = un cambio con sentido propio. Si mezclas rediseño y
  arreglo de red, se revisa mal.

## Pruebas

- Unitarias en el mismo archivo (`#[cfg(test)] mod tests`), sin red.
- Lo que toque Steam se prueba a mano con dos instancias y se documenta en el
  PR: qué se hizo, qué se vio en el registro y captura si aplica.
- Los escenarios que importan: PIN correcto/incorrecto, LAN, relay, cambio de
  modo con sesión abierta, expulsar, bloquear, varios invitados y transferencia
  grande (cargar chunks).

## Documentación

- Cambios visibles → `CHANGELOG.md` (sección «No publicado») y, si afectan al
  uso, el LEEME de `packaging/`.
- Cambios de arquitectura → `docs/ARQUITECTURA.md`.
- Textos nuevos → `t!`/`tf!` en el código y su línea en `locales/es.tsv`;
  `cargo test` avisa si falta.
- Los textos de `packaging/windows/LEEME.txt` y `packaging/linux/LEEME.txt` se
  mantienen a mano; el de Linux es el de Windows adaptado a la plataforma. Los
  `README.txt` de ambos paquetes son la versión corta en inglés.

## Pull requests

Rellena la plantilla: qué cambia, cómo probarlo y qué puertas pasan. Los PR que
tocan el transporte deben indicar si se probaron con relay forzado y con ruta
directa.
