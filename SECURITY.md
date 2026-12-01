# Security

**Read this in [Spanish](SECURITY.es.md).**

## Supported versions

| Version | Supported |
|---|---|
| 0.5.x | Yes |
| 0.4.x and earlier | No |

## What CraftLink protects and what it does not

- **Traffic is encrypted and authenticated by Steam** (SDR). A third party
  cannot read it or impersonate a peer without its SteamID.
- **The PIN is a door, not cryptography.** It keeps out people who do not know
  it, but it encrypts nothing and does not protect the world from someone who is
  already inside.
- **The room code is the session's identity.** Anyone who has it can try to
  connect; the PIN is the second barrier. Do not publish it.
- **Blocks last as long as the Host process does.** There is no persistent
  blocklist.
- **The Host opens a `TcpStream` to `127.0.0.1:<world port>`** for every
  connection it authorises. It does not expose your Minecraft to the local
  network or to the Internet.
- **AppID 480 (“Spacewar”)** is Valve's test app. There is no account, no logon
  and nothing is sent to Mojang.

## Scope

CraftLink is a tool for playing with people you trust. It is not meant for
public servers or for carrying sensitive data: it is a TCP tunnel over a
third-party network (Valve), with a toy PIN for authentication.

## Reporting a problem

The repository is public. For a vulnerability, open a **private security
advisory** in GitHub's *Security* → *Report a vulnerability* tab. Do not open a
public issue with the details.

Include the version, operating system, mode (Host/Guest), route mode, the steps
and the log. Before pasting it, remove the room code, the SteamIDs and any
public IP you do not want to share.

We will try to answer within a few days. There is no bounty programme.
