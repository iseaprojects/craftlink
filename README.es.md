<div align="center">

<h1>CraftLink</h1>

<p><strong>Minecraft «Abrir en LAN» por Internet, a través de Steam. Sin abrir puertos, sin TUN/TAP.</strong></p>

<p>
  <a href="https://github.com/iseaprojects/craftlink/actions/workflows/ci.yml"><img src="https://github.com/iseaprojects/craftlink/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/iseaprojects/craftlink/releases"><img src="https://img.shields.io/github/v/release/iseaprojects/craftlink?color=3ddc84" alt="Última versión"></a>
  <a href="https://github.com/iseaprojects/craftlink/releases"><img src="https://img.shields.io/github/downloads/iseaprojects/craftlink/total?color=4c8dff" alt="Descargas"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/iseaprojects/craftlink?color=8a63ff" alt="Licencia"></a>
</p>

<p>
  <a href="#descarga">Descarga</a> ·
  <a href="#uso-en-tres-pasos">Empezar</a> ·
  <a href="#ruta-de-conexión">Rutas</a> ·
  <a href="#cómo-funciona">Cómo funciona</a> ·
  <a href="#problemas-frecuentes">Problemas</a> ·
  <a href="README.md">English</a>
</p>

<a href="docs/img/inicio.png"><img src="docs/img/inicio.png" width="880" alt="Ventana de CraftLink: abrir o unirse a un mundo a la izquierda, selector de ruta a la derecha y registro abajo"></a>

</div>

Juega el mundo que abres con **Esc → Abrir en LAN** contra alguien que está en
otra casa. CraftLink crea un **túnel TCP sobre la red de Steam**, que ya sabe
atravesar NAT, CGNAT y firewalls domésticos, y **finge el anuncio LAN** en el PC
del invitado para que Minecraft lo vea en *Multijugador → Mundos LAN* como un
mundo más.

Sin abrir puertos en el router. Sin drivers de red virtuales. Sin Hamachi,
ZeroTier ni Tailscale. Sin cuenta de Steam, y sin tener Steam abierto: CraftLink
entra en la red de Valve como ***game server* anónimo** (AppID 480) y Valve le da
su propia identidad.

## Descarga

Los paquetes se publican en [**Releases**](https://github.com/iseaprojects/craftlink/releases).
Elige uno:

| Plataforma | Archivo | Cómo se usa |
|---|---|---|
| **Windows 10/11 x64** | `CraftLink-<versión>-win64.zip` | Descomprime donde quieras y ejecuta `craftlink.exe`. |
| **Linux x86-64** | `CraftLink-<versión>-x86_64.AppImage` | `chmod +x` y doble clic. Lleva el cliente de Steam dentro: no descarga nada. |
| **Linux x86-64** | `CraftLink-<versión>-linux-x86_64.tar.gz` | `./craftlink`. La primera vez descarga `steamclient.so` si no hay Steam instalado. |

Cada release incluye además `SHA256SUMS.txt` para comprobar las descargas.

**Requisitos:** Windows 10/11 o Linux x86-64, Minecraft **Java Edition** en el
mismo PC y conexión a Internet que permita UDP. Nada más: ni cuenta, ni puertos,
ni permisos de administrador.

> **Firewall de Windows:** si el aviso sale gris, ejecuta
> `autorizar-firewall.ps1` del ZIP como administrador. El túnel funciona sin esa
> regla; lo que la necesita es el multicast UDP 4445, que se usa para detectar
> el «Abrir en LAN».

## Uso en tres pasos

### Host — el que abre el mundo

1. Abre CraftLink y elige de dónde sale el mundo: **📡 Abrir en LAN**
   (automático) o **🖥️ Puerto fijo** (servidor dedicado o puerto manual).
2. Escribe un PIN si quieres la sala cerrada y pulsa **Ser Host**.
3. En Minecraft, abre tu mundo → **Esc → Abrir en LAN**. CraftLink detecta el
   puerto y te da el código. Pásaselo a la otra persona.

### Invitado — el que se une

1. Abre CraftLink, pega el código (`CL-…` o el número largo) y el PIN si lo hay.
2. Pulsa **Conectar** (o **Pegar y conectar**).
3. En 2–3 segundos el mundo aparece en **Multijugador → Mundos LAN**, con su
   nombre real y el sufijo «(Vía Steam)». Entra y ya está.

> El código cambia en cada ejecución: es la identidad anónima de esa sesión y no
> se guarda. Cualquiera de los dos puede ser Host o Invitado; el programa es el
> mismo.

## Qué hace

| Función | Qué te llevas |
|---|---|
| **Túnel TCP transparente** | Cada conexión de Minecraft viaja como un flujo independiente sobre Steam, con ACK, control de flujo y reintentos. Minecraft no se entera de nada. |
| **Anuncio LAN falso** | El invitado ve el mundo en la lista de multijugador con su nombre real y el sufijo «(Vía Steam)». También se muestra `127.0.0.1:<puerto>` para «Conexión directa». |
| **Cuatro modos de ruta** | Inteligente (mide y elige), Automático de Steam, Solo Directo y Forzar Relay, cambiables con la sesión abierta. |
| **SmartRoute** | Ráfaga de PING a las dos rutas, puntuación con mediana, jitter y pérdidas, y se queda con la que de verdad va mejor. El desglose sale en el registro. |
| **PIN de sala** | Opcional. El Host lo cambia en caliente; los que ya entraron siguen dentro. |
| **Moderación** | Por jugador: ruta, ping, KB/s y conexiones abiertas, con **Expulsar** y **Bloquear**. El invitado recibe el motivo. |
| **Métricas reales** | Ping de ida y vuelta cada 2 s, bajada/subida del último segundo y tráfico acumulado, medidos sobre el túnel. |
| **Dos formas de abrir el mundo** | Detectando «Abrir en LAN» (automático) o apuntando a un servidor dedicado / puerto manual (`127.0.0.1:25565`). |
| **Ventana y consola** | Interfaz gráfica en egui/eframe o el modo clásico `--cli`, con las mismas funciones. |
| **Aviso de versión** | Una petición anónima al día a GitHub; si hay una release más nueva, un aviso discreto enlaza a ella. |
| **Inglés y español** | Interfaz, registro y consola traducidos en caliente, sin reiniciar la sesión. |

## Ruta de conexión

CraftLink abre **dos puertos virtuales** contra el Host en la API moderna de
Steam (`ISteamNetworkingSockets`): el `0` prefiere la ruta directa (ICE
habilitado) y el `1` sólo admite relay (ICE deshabilitado). Según el modo, el
invitado usa uno, el otro, o mide los dos y decide.

| Modo | Qué hace |
|---|---|
| 🧠 **Inteligente** *(por defecto)* | Mide las dos rutas y se queda con la mejor. |
| ⚡ **Automático** | Deja que Steam negocie, con preferencia por la directa. Sin medición. |
| 🟢 **Solo directo** | Penaliza el relay (`P2PTransportSDRPenalty = 100000`): sólo se usa si no hay ninguna forma de ir directo. |
| 🔵 **Forzar relay** | Todo el tráfico pasa por Valve SDR. Útil si tu red bloquea el P2P. |

La ruta se puede cambiar con la sesión abierta: CraftLink reconecta por el otro
puerto y la sesión de Minecraft sigue donde estaba.

### Cómo decide SmartRoute

El invitado manda 6 PING separados 150 ms por la ruta directa (el primero se
descarta: es el calentamiento) y con los 5 restantes calcula:

```text
mediana = RTT típico (ms)
jitter  = media de |rtt[i] − rtt[i−1]|
score   = mediana + 2,0 · jitter + 80,0 · perdidas
```

Después repite con el relay. La directa gana por defecto; el relay sólo se queda
si mejora **de verdad**:

```text
score_relay + 15,0 <= score_directa   Y
score_relay        <= score_directa · 0,88
```

Si la ruta que debía ser directa ya salió por relay (red sin P2P), se ahorra la
segunda medición. Todo el desglose se escribe en el registro y **Recalibrar
ruta** repite la medición sin tocar Minecraft.

## PIN, expulsar y bloquear

- **PIN**: si el Host lo pone, el invitado lo escribe en `HELLO`. Sin PIN
  correcto no hay `INFO` ni datos del juego, y tras unos intentos CraftLink deja
  de reintentar.
- **Expulsar**: cierra la sesión de ese jugador; puede volver.
- **Bloquear**: lo echa y lo ignora durante el resto de la sesión, aunque vuelva
  con el PIN correcto. **Desbloquear** lo perdona.
- El cierre viaja con motivo (`1001` expulsado, `1002` bloqueado), así que el
  invitado ve «Te expulsaron de la sala» o «El Host te bloqueó» y deja de
  insistir.
- Los bloqueos duran lo que dura el proceso del Host.

## La ventana

Dos columnas y un registro fijo abajo:

- **Izquierda**: la tarjeta de acción. Antes de conectar, dos pestañas
  (🏠 *Abrir mi mundo* / 🎮 *Unirme a un mundo*); con sesión, «Tu sala» (Host) o
  «Tu enlace con el Host» (Invitado).
- **Derecha**: el selector de ruta en cuatro chips y la ayuda, o la lista de
  jugadores si eres Host.
- **Abajo**: el registro, siempre visible y redimensionable arrastrando el borde
  superior.
- Si estrechas la ventana por debajo de 820 px, las columnas se apilan.
- Tema oscuro/claro y escalado del sistema.

Con la sesión abierta, la tarjeta del invitado muestra la ruta real
(`🟢 Directa P2P` o `🔵 Relay SDR` con su POP), la IP:puerto que ve Steam, el
ping y la velocidad medidos sobre el túnel.

## Modo consola

`craftlink.exe --cli` (o `CraftLink.cmd`, o `./craftlink --cli`) abre el modo
clásico de terminal. Con la sala abierta acepta órdenes (en español o en
inglés):

```text
expulsar <código>     echa a ese jugador (puede volver)
bloquear <código>     lo echa y lo bloquea
desbloquear           quita todos los bloqueos
pin <texto>           cambia el PIN (vacío = sin PIN)
modo <1-4>            cambia la ruta del invitado
recalibrar            vuelve a medir la ruta
idioma <código>       cambia el idioma (es, en)
ayuda                 recuerda esta lista
```

## Línea de órdenes

```text
craftlink                  abre la ventana
craftlink --cli            modo consola
craftlink --help           opciones, variables de entorno y aviso de versión
craftlink --version        muestra la versión
craftlink --check-updates  pregunta a GitHub por la última release y sale
```

`--lang es` (o `--idioma es`) fuerza el idioma de esa ejecución.

## Actualizaciones

CraftLink pregunta a GitHub por la última release publicada como mucho una vez
al día: una petición HTTPS, sin cuenta ni token. Si hay algo más nuevo, la
ventana enseña un aviso pequeño con un botón **Descargar** que abre la página de
la release; no se instala ni se reemplaza nada por detrás. `--check-updates`
hace lo mismo desde una terminal y `CRAFTLINK_NO_UPDATE=1` desactiva la
comprobación automática. Sin `curl` o sin conexión, el programa arranca igual.

## Idiomas

La interfaz, el registro y la consola se traducen en caliente. Los textos de
origen están en inglés; `locales/es.tsv` guarda la traducción al español y
[`locales/README.md`](locales/README.md) explica cómo añadir otro idioma.

- En la ventana: el menú del globo en la cabecera.
- En la consola: `idioma <código>` (o `language <código>`).
- Al arrancar: `--lang es`, la variable `CRAFTLINK_IDIOMA` o la línea `idioma=`
  de `craftlink.cfg`.
- Sin nada de eso, CraftLink sigue el idioma del sistema y, si no lo conoce, usa
  el inglés.

## Ajustar el túnel

Steam limita cada conexión a 256 KiB/s por defecto. CraftLink lo sube a
**32 MiB/s** por conexión, con búferes a escala (8 MiB de envío, 4 MiB de
recepción), porque el túnel transporta TCP: el juego y TCP ya deciden a qué
ritmo ir, y Steam sólo tiene que no ser el cuello de botella. Si tu enlace va
justo, bájalo:

```bash
CRAFTLINK_MBPS=8 craftlink        # 8 MiB/s por conexión
CRAFTLINK_MBPS=0 craftlink        # el valor de Valve (256 KiB/s)
```

```powershell
$env:CRAFTLINK_MBPS = 8; .\craftlink.exe    # lo mismo, desde PowerShell
```

El ritmo elegido aparece en el registro como `[Steam] Send rate: … MiB/s per
connection.`

## Cómo funciona

```text
 HOST                                           INVITADO
 ┌──────────────────┐                        ┌──────────────────────┐
 │ Minecraft server │                        │ Minecraft cliente    │
 └──────────────────┘                        └──────────────────────┘
         │ TCP 127.0.0.1:55432                        │ TCP <IP-LAN>:60123
 ┌──────────────────┐   Steam P2P (Reliable)  ┌──────────────────────┐
 │  CraftLink Host  │◄───────────────────────►│  CraftLink Invitado  │
 └──────────────────┘                        └──────────────────────┘
       │ UDP 224.0.2.60:4445                        │ UDP 224.0.2.60:4445
       ▼ anuncio real de Minecraft                ▼ anuncio "falso"
```

- El **Host** escucha el anuncio LAN (o un puerto fijo) y espera peers en los
  dos puertos virtuales de Steam.
- El **Invitado** levanta un proxy TCP en `0.0.0.0:0`, anuncia un mundo falso
  desde su IPv4 LAN y traduce cada conexión de Minecraft a un `ConnID` del
  túnel.
- Cada paquete del túnel lleva `[ConnID: u32][Acción: u8][payload]`; las
  acciones son `CONNECT`, `DATA`, `DISCONNECT`, `ACK`, `HELLO`, `INFO`, `PING`,
  `PONG` y `RECHAZO`.
- El transporte usa el canal *ReliableNoNagle* de Steam con un ritmo de
  32 MiB/s por conexión, búfer de envío de 8 MiB, recepción de 4 MiB y una cola
  de reintento de 32 MiB: si Steam se llena, los paquetes esperan turno en vez
  de perderse.

El detalle completo —hilos, protocolo, temporizadores, matemática de SmartRoute,
decisiones de diseño— está en [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md)
(en inglés).

## Problemas frecuentes

| Síntoma | Qué mirar |
|---|---|
| El mundo no aparece en **Mundos LAN** | Espera 2–3 s y vuelve a abrir la pantalla de multijugador. Comprueba que el Host pulsó **Ser Host** y que los dos usan la versión que sale en la ventana. Permite el multicast UDP 4445 en el firewall de Windows (`autorizar-firewall.ps1`). Desactiva VPN o perfiles de firewall «sólo LAN». |
| **PIN incorrecto o requerido** | El Host puso un PIN (o lo cambió). Pídeselo, o vacía el campo en la tarjeta del Host para que entre quien tenga el código. |
| Conecta, pero el mundo carga para siempre | La ruta directa está bloqueada. Pon **Forzar relay** en el invitado, o **Recalibrar ruta**. Comprueba que el Minecraft del Host está abierto y el puerto es el correcto. |
| **Steam no asignó un GameServer anónimo** | La salida UDP está bloqueada. Prueba otra red, permite `craftlink.exe` en el firewall o revisa que el puerto UDP de consulta no esté filtrado. |
| SmartScreen bloquea el ejecutable | La compilación no está firmada. *Más información → Ejecutar de todos modos*. |
| El invitado entra y lo expulsan al momento | El Host bloqueó ese SteamID, o el PIN cambió. **Desbloquear** en el Host y reintenta. |

## Compilar y empaquetar

Requisitos: Rust stable (el repo incluye `rust-toolchain.toml`), Visual Studio
Build Tools en Windows o `build-essential` en Linux.

```bash
cargo build --release          # target/release/craftlink
cargo test                     # protocolo, códigos, anuncios, i18n
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

Paquetes:

```powershell
# Windows: dist\CraftLink + dist\CraftLink-<versión>-win64.zip
pwsh -File scripts\empaquetar-windows.ps1
```

```bash
# Linux: dist/linux/*.tar.gz y *.AppImage (necesita appimagetool en PATH)
./scripts/empaquetar-linux.sh
```

Los dos scripts leen la versión de `Cargo.toml` y no tocan nada fuera de
`dist/`. Dependencias, detalles del empaquetado y pasos del release están en
[`docs/BUILD.md`](docs/BUILD.md) (en inglés).

## Estructura del proyecto

```text
src/
  main.rs        Punto de entrada, documentación del crate, macros y cableado
  config.rs      Constantes de tiempos, puertos y búferes
  protocol.rs    Formato de paquete, códigos de sala, PIN y motivos de rechazo
  state.rs       Registro, estado de la ventana, filas de peers y órdenes
  lan.rs         Descubrimiento LAN de Minecraft y anuncio del mundo falso
  steam.rs       Cliente de Steam embebido y arranque del GameServer anónimo
  host.rs        Modo Host: peers, PIN, moderación y túnel a Minecraft
  guest.rs       Modo invitado: mundo falso, conexión y bombeo TCP
  console.rs     Banner, órdenes de consola y utilidades de arranque
  cli.rs         Modo clásico `--cli`
  app.rs         Puente entre la ventana y Host/Invitado
  gui.rs         Ventana egui (sólo pinta)
  sockets.rs     Transporte SDR: dos vports, SmartRoute, búferes y cola de reintento
  i18n.rs        Motor de traducciones, detección de idioma y cambio en caliente
  update.rs      Última release de GitHub (una petición al día, en segundo plano)
  bin/gsprobe.rs Sonda de laboratorio: ¿hablan dos GameServer anónimos por P2P?
locales/
  es.tsv         Traducción al español (los textos de origen son ingleses)
build.rs         Copia la biblioteca de Steam y compila el icono de Windows
AGENTS.md        Reglas para agentes de IA: invariantes, comandos y mapa
docs/
  ARCHITECTURE.md  Hilos, protocolo, rutas, métricas y decisiones
  BUILD.md         Compilación, dependencias del sistema y empaquetado
packaging/
  windows/       Manuales en inglés y español, lanzador y script de firewall
  linux/         Manuales en inglés y español, AppRun, .desktop e icono
scripts/         Empaquetado para Windows y Linux
.github/         CI, release y plantillas de issues/PR
```

## Estado y limitaciones

- Versión **0.6.0**, en desarrollo activo. Ver
  [`CHANGELOG.es.md`](CHANGELOG.es.md).
- Windows x64 y Linux x86-64. macOS no está soportado (Steam SDR sí existe,
  pero no se prueba).
- Sólo Minecraft **Java Edition**. Bedrock usa UDP/RakNet, que el túnel no
  transporta.
- AppID **480** («Spacewar»), el de pruebas de Valve: por eso no hace falta
  cuenta ni tener Steam abierto. Es el mismo que usan muchas herramientas de
  este tipo.
- El PIN no es criptografía: evita que entre quien no lo sabe, no protege el
  contenido. El cifrado y la autenticación del tráfico los pone Steam.
- El túnel mueve TCP; Minecraft no usa UDP para el juego, así que no hay nada
  más que traducir.

## Seguridad

El tráfico va cifrado y autenticado por Steam: un tercero no puede leerlo ni
suplantar a un peer sin su SteamID. Aun así, CraftLink es una herramienta para
jugar con gente de confianza: el Host acepta conexiones de cualquiera que tenga
el código, y el PIN es sólo una puerta. Para reportar un problema, mira
[`SECURITY.es.md`](SECURITY.es.md).

## Contribuir

CraftLink tiene licencia MIT y acepta parches. Los errores y las ideas van a
[Issues](https://github.com/iseaprojects/craftlink/issues); las reglas están en
[`CONTRIBUTING.es.md`](CONTRIBUTING.es.md) (con
[versión en inglés](CONTRIBUTING.md)). Si contribuyes con un agente de IA,
dále [`AGENTS.md`](AGENTS.md): comandos, invariantes del protocolo y mapa de
archivos en una página. Para un problema de seguridad, no abras un issue
público: sigue [`SECURITY.es.md`](SECURITY.es.md).

## Licencia

[MIT](LICENSE) © 2026 ISEA Projects.

CraftLink no está afiliado a Mojang, Microsoft ni Valve. Minecraft es una marca
de Mojang Studios; Steam es una marca de Valve Corporation.
