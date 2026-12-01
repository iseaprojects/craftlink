# Seguridad

**Read this in [English](SECURITY.md).**

## Versiones soportadas

| Versión | Soportada |
|---|---|
| 0.5.x | Sí |
| 0.4.x y anteriores | No |

## Qué protege CraftLink y qué no

- **El tráfico va cifrado y autenticado por Steam** (SDR). Un tercero no puede
  leerlo ni suplantar a un peer sin su SteamID.
- **El PIN es una puerta, no criptografía.** Evita que entre quien no lo sabe,
  pero no cifra nada ni protege el mundo de alguien que ya está dentro.
- **El código de sala es la identidad de la sesión.** Quien lo tenga puede
  intentar conectarse; el PIN es la segunda barrera. No lo publiques.
- **Los bloqueos duran lo que dura el proceso del Host.** No hay lista negra
  persistente.
- **El Host abre un `TcpStream` contra `127.0.0.1:<puerto del mundo>`** por cada
  conexión que autoriza. No expone tu Minecraft a la red local ni a Internet.
- **AppID 480 («Spacewar»)** es el de pruebas de Valve. No hay cuenta, no hay
  logon y no se envía nada a Mojang.

## Alcance

CraftLink es una herramienta para jugar con gente de confianza. No está pensado
para servidores públicos ni para transportar datos sensibles: es un túnel TCP
sobre una red de terceros (Valve), con una autenticación por PIN de juguete.

## Reportar un problema

El repositorio es público. Para una vulnerabilidad, abre un **aviso privado de
seguridad** en la pestaña *Security* → *Report a vulnerability* de GitHub. No
abras un issue público con los detalles.

Incluye versión, sistema operativo, modo (Host/Invitado), modo de ruta, los
pasos y el registro. Antes de pegarlo, quita el código de sala, los SteamID y
cualquier IP pública que no quieras compartir.

Se intentará responder en unos días. No hay programa de recompensas.
