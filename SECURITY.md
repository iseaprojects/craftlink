# Seguridad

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

Este repositorio es privado. Para reportar una vulnerabilidad:

1. Abre un **aviso privado de seguridad** en la pestaña *Security* →
   *Report a vulnerability*, o
2. escribe directamente al mantenedor por el canal habitual.

Incluye versión, sistema operativo, modo (Host/Invitado), modo de ruta, los
pasos y el registro. No publiques el código de sala ni el SteamID de nadie.

Se intentará responder en unos días. No hay programa de recompensas.
