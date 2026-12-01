CraftLink 0.6.0 - Minecraft LAN over the Internet (Steam P2P, no TUN/TAP)
=========================================================================

WHAT IT IS
----------
Play a Minecraft world you opened with "Open to LAN" against someone in
another house, over Steam's P2P/relay network. No router ports, no virtual
network drivers (no TUN/TAP), no Hamachi/ZeroTier.

You do NOT need a Steam account and Steam does NOT have to be running:
CraftLink starts as an "anonymous game server" and Valve gives it its own
identity.

The Spanish manual is LEEME.txt, in this same folder.

WHAT'S NEW IN 0.6.0
-------------------
* The packages ship the .desktop file and the 256x256 icon; the AppImage also
  installs it under usr/share/icons/hicolor.
* The window checks GitHub at most once a day for a newer release and, if
  there is one, shows a small banner with a [Download] button. Nothing is
  installed behind your back.
* New command-line flags: --help, --version and --check-updates.

WHAT'S NEW IN 0.5.2
-------------------
* The contributing guide is in English, and there is an AGENTS.md with the
  rules, the commands and the protocol invariants for the AI agents that
  contribute to the project.

WHAT'S NEW IN 0.5.1
-------------------
* All project documentation is in English now: README, CHANGELOG, SECURITY,
  the architecture and build docs, the translation guide and this manual.
  The Spanish versions live next to them (README.es.md, CHANGELOG.es.md,
  SECURITY.es.md, LEEME.txt), and the release notes are in English too.
* README reorganised around what you need first: download, quick start,
  routes, troubleshooting, then the internals.

WHAT'S NEW IN 0.5.0
-------------------
* The code is split into modules with one responsibility each (host, guest,
  window, protocol, LAN, Steam...) instead of a single `main.rs` of almost
  6,000 lines. Behaviour is the same and it is far easier to read and patch.
* The per-connection upload ceiling goes from 4 to 32 MiB/s and the buffers
  scale with it: loading chunks runs at LAN speed. The `CRAFTLINK_MBPS`
  environment variable changes it (1-1024 MiB/s; `0` leaves Valve's default).
* Contributing documentation in English (`CONTRIBUTING.md`) and Spanish
  (`CONTRIBUTING.es.md`), with the issue and pull request templates
  translated to English.

WHAT'S NEW IN 0.4.2
-------------------
* The Steam client libraries are linked next to the executable instead of
  being copied: they take no space twice and keep working if Steam is
  uninstalled. They are only copied when the volume does not allow links
  (another drive, FAT32, a network share).

WHAT'S NEW IN 0.4.1
-------------------
* The room code no longer shows up in the green notice at startup: until you
  press [Be Host] (or paste a code), CraftLink only says it is ready.

WHAT'S NEW IN 0.4.0
-------------------
* CraftLink speaks two languages, English and Spanish, and switches on the
  fly: from the globe menu in the header or with "language en" / "language es"
  in the console. No restart and no losing the Minecraft session.
* It picks the language at startup: --lang es, the CRAFTLINK_IDIOMA variable,
  what you chose last time (saved in craftlink.cfg) or the system language.
  If it recognises none, it starts in English.
* The console accepts commands in both languages: "kick" or "expulsar",
  "mode" or "modo", "language" or "idioma"... and "help" or "ayuda" for the
  list.

WHAT'S NEW IN 0.3.1
-------------------
* Window redesigned into two columns, so not everything falls into one
  vertical list: what you do on the left, the route and the help (or the
  player list, when you are the Host) on the right.
* "Open my world" and "Join a world" are now two tabs of the same card: you
  only see the form you are using.
* The connection route is a four-chip selector in two rows, with the name and
  the explanation of the chosen mode right below.
* The log is no longer a card at the end of the scroll: it becomes a fixed
  panel at the bottom, always visible and resizable by dragging its edge.
* The window starts at 960x800 and, if you narrow it, the two columns stack.
* The tunnel no longer drops packets when a burst arrives (loading chunks):
  if the Steam buffer fills up, packets wait their turn instead of being
  discarded. The per-connection upload ceiling also goes from Valve's default
  256 KiB/s to 4 MiB/s, so the world loads at LAN speed instead of dial-up
  speed. The delay the tunnel adds drops from ~37 ms to ~10 ms.

WHAT'S NEW IN 0.3.0
-------------------
* The Steam P2P connection moved to the sockets API
  (ISteamNetworkingSockets), the one that really negotiates routes: CraftLink
  now knows whether the data goes directly between the two PCs or through a
  Valve relay (and which one).
* "Connection route" selector with four modes: Smart (measures both and
  picks), Steam Automatic, Direct Only (no relay) and Force Relay. It can be
  changed with the session already open.
* SmartRoute: the guest sends a burst of PINGs to each route, computes median,
  jitter and loss, and keeps the best one. The breakdown goes to the log.
* [Recalibrate route] button to repeat the measurement when the network
  changes.
* "Open your world" accepts a dedicated server or a manual port: CraftLink
  connects to 127.0.0.1:<port> without waiting for the Minecraft
  announcement.
* The guest sees its local address for "Direct Connection":
  127.0.0.1:<proxy port>.
* When kicked or blocked, the guest sees it plainly ("You were kicked from
  the room") and stops retrying.

TWO MODES: WINDOW AND CONSOLE
-----------------------------
* ./craftlink            -> opens the window (the usual thing).
* ./craftlink --cli      -> classic console mode, to watch the log in a
                           terminal or launch it from a script.
* ./craftlink --help     -> flags and environment variables.
* ./craftlink --version  -> prints the version.
* ./craftlink --check-updates -> asks GitHub for the latest release.

The window and the console do exactly the same; pick whichever you find
comfortable.

UPDATES
-------
When the window opens, CraftLink asks GitHub for the latest published release
at most once a day: one request, no account and no token. If there is
something newer it shows a small banner with a [Download] button that opens
the release page in your browser; nothing is installed or replaced
automatically. From a terminal, ./craftlink --check-updates does the same.
Set CRAFTLINK_NO_UPDATE=1 to skip the automatic check. Without curl or a
connection, the program starts as usual and says nothing.

LANGUAGES
---------
CraftLink is in English and Spanish; English is the source language and
Spanish lives in locales/es.tsv. You can switch in three ways:

  Window    the globe button, top right, next to [Light mode].
  Console   language es   or   language en   (also "idioma <code>").
  Startup   ./craftlink --lang es
            CRAFTLINK_IDIOMA=es
            or the idioma=es line in craftlink.cfg, next to the executable.

The choice is saved in craftlink.cfg and remembered next time. If another
language is added later, it appears by itself in the menu and in
"language".

REQUIREMENTS
------------
* Linux x86-64 with a Wayland or X11 graphical session.
* A graphics card with Vulkan or, failing that, OpenGL (the graphics engine
  falls back to software when there is nothing better: slower but usable).
* Minecraft Java Edition on the same PC where you run CraftLink.
* Outbound Internet over UDP (Steam negotiates a relay if a direct
  connection is not possible).
* If you have Steam installed, CraftLink uses its libraries (it links them
  next to the executable the first time; if the volume does not allow it, it
  copies them) and downloads nothing.
* If you do not have it, `steamclient.so` (~35 MB) is downloaded from Valve's
  official CDN the first time, and it is never asked for again. It installs
  nothing on the system: it only leaves that file next to the executable.
* The AppImage is the exception: it already carries `steamclient.so` inside,
  so it works without Steam and without downloading anything.

HOW TO LAUNCH IT
----------------
There are two formats; the AppImage is the convenient one:

* AppImage:
      chmod +x CraftLink-0.5.1-x86_64.AppImage
      ./CraftLink-0.5.1-x86_64.AppImage

  It is mounted and run without being installed on the system. It needs FUSE,
  which ships with any desktop; if you do not have it, launch it with
      ./CraftLink-0.5.1-x86_64.AppImage --appimage-extract-and-run

  Its data (appcache, logs and steam_appid.txt) is saved in
  ~/.local/share/craftlink.

* Tarball:
      tar -xzf CraftLink-0.5.1-linux-x86_64.tar.gz
      cd CraftLink-0.5.1-linux-x86_64
      ./craftlink

There is nothing else to install: the Steam SDK (`libsteam_api.so`) travels
inside both formats. If the file lost its execute permission when you moved
it (with a file manager, for example):
      chmod +x craftlink

THE WINDOW, IN 30 SECONDS
-------------------------
The window has three areas:

  Top       the header (title, version and [Light mode]) and a status band:
            green when everything is fine, red if something fails. On the
            right of that band the short notices appear ("Code copied",
            "Connecting...").

  Middle    two columns. On the left, what you do: the "Play" card or, with
            the session open, "Your room" or "Your link". On the right, the
            connection route and the help (or the players, if you are the
            Host). If you narrow the window, the columns stack.

  Bottom    the log, always visible and with a draggable top edge to make it
            taller or shorter. It is the same output the console would show,
            useful when something fails. [Copy log] and [Clear] do what they
            say.

Before opening a session, the left card has two tabs:

  🏠 Open my world     [Be Host] opens your world. Next to it there is a
                       field for the room PIN (optional; empty = public
                       room). Right above it you choose where the world comes
                       from, with two chips: 📡 Open to LAN or 🖥️ Fixed port
                       (see "WHERE THE WORLD COMES FROM"). Below, the room
                       code appears as soon as the room is open.

  🎮 Join a world      paste the code (Ctrl+V) and press [Connect]; Enter
                       works too, or [Paste and connect], which reads the
                       clipboard and connects in one go. If the Host set a
                       PIN, type it in the field next to it.

The "Connection route" card, on the right, is a four-chip selector in two
rows (Smart, Automatic, Direct only, Force relay). Below it the chosen mode
is explained; with the session open the change applies immediately and
[Recalibrate route] appears.

With the session open the left column changes:

  Host       "Your room is open": the big code, the PIN editable live and
             where the world comes from. On the right, "Players (N)": one row
             per player with their route, ping, speed and connections, plus
             [Kick] and [Block].

  Guest      "Your link to the Host": the local address for "Direct
             Connection", the real route (🟢 Direct P2P or 🔵 SDR relay) and
             the metrics. On the right, the route and [Recalibrate route].

The window starts in dark theme. The [Light mode] button in the top right
corner switches it to light, and from there the same button ([Dark mode])
switches it back. It can be resized and it follows the screen scaling.

While a session is running, the open/join card is replaced by the session
card: to finish, close the window.

WHERE THE WORLD COMES FROM: LAN OR MANUAL PORT
----------------------------------------------
When opening the room, CraftLink asks where the data comes from:

* 📡 "Detect Open to LAN (Automatic)": the usual thing. You open the world in
  Minecraft with Esc -> "Open to LAN" and CraftLink listens to the multicast
  announcement (UDP 4445) to learn the port and the world name.

* 🖥️ "Dedicated server / Manual port": for a server that is already running,
  a vanilla `server.jar` or anything listening on a fixed port. You type:
      Local TCP port              (25565 by default)
      Server name (MOTD)          ("CraftLink Server" by default)
  CraftLink connects to 127.0.0.1:<port> and waits for no announcement.
  The log confirms it:
      [Host] Manual server: "CraftLink Server" -> 127.0.0.1:25565
             (without waiting for the LAN announcement).
  Every 3 seconds it checks whether the port answers, and the status at the
  top switches between:
      🟢 Server up on port 25565 - waiting for players
      🟡 Port 25565 configured (make sure the server is running)
  The MOTD you type there is the name the guest sees in the Multiplayer list.
  The guest does not have to configure anything: it is always automatic.

ROOM CODE
---------
The Host sees two forms of the same code:

    CL-0000-9C8B-7A6D           (short, to dictate it)
    90200000000000002           (the full SteamID)

Either one works. The short one ignores upper and lower case and tolerates
being pasted without dashes (CL0028B2J090RE). The long number is the Host's
anonymous SteamID.

In both cases the code changes EVERY time CraftLink is opened, so it is
passed to the guest on the spot; it is not saved or reused.

ROOM PIN (OPTIONAL)
-------------------
If you type a PIN when opening the room, the guest has to type it to get in:

* Correct PIN: the guest gets in and receives the world name.
* Empty or different PIN: the Host rejects it and the guest's log says
  "🔒 Access denied: the Host requires a valid PIN". CraftLink stops retrying
  after a few attempts: check the PIN and connect again.
* The Host sees "tried to join with a wrong PIN" in its log; that peer
  receives neither the world name nor game data.

The PIN can be changed with the room already open: type another one in the
field and it applies at once. Those already inside stay inside; newcomers
need the new PIN.

FIREWALL
--------
On Linux there is no firewall prompt like on Windows, but if you have `ufw`
or `firewalld` active you have to allow UDP 4445, which is where the "Open to
LAN" announcements are detected:

    sudo ufw allow 4445/udp

The TCP tunnel needs no permissions: it uses loopback. Without that rule, the
Host stays on "Listening for Minecraft announcements...". In manual port mode
it is not needed: CraftLink goes straight to 127.0.0.1.

HOST MODE (the one opening the world)
-------------------------------------
1. Run ./craftlink.
2. Choose where the world comes from: "Open to LAN" (automatic) or
   "Dedicated server / Manual port" with its port and its MOTD.
3. Type a PIN if you want the room closed (optional) and press [Be Host].
4. In automatic mode: in Minecraft, a world -> Esc -> "Open to LAN".
   CraftLink detects the world and gives you the room code.
5. Press [Copy] and pass it to your friend however you like.
6. Keep CraftLink open while you play.

(In the console: ./craftlink --cli, choose [1] Be Host, type the PIN or Enter
and answer where the world comes from: [1] LAN or [2] manual port.)

GUEST MODE (the friend)
-----------------------
1. Open ./craftlink.
2. Paste the Host code in "Join a world" (or press [Paste and connect]), type
   the PIN if there is one and press [Connect].
3. Wait 2-3 seconds: the world appears by itself in Minecraft ->
   Multiplayer -> "LAN Worlds", with the real world name + " (via Steam)".
   CraftLink asks the Host for the name when connecting.
4. Join it. The traffic goes: your Minecraft -> your CraftLink -> Steam ->
   Host -> the Host's Minecraft.

If you prefer "Direct Connection" instead of the LAN list, the "Your link to
the Host" card shows the local proxy address:

    Local address: 127.0.0.1:24015  ·  "Direct Connection" in Minecraft

(In the console: ./craftlink --cli, choose [2], paste the code, the PIN and
the route mode.)

KICK AND BLOCK
--------------
In the Host's player panel, every row has two buttons:

* [Kick]: closes that player's session. They can come back in.
* [Block]: kicks them and, on top of that, ignores everything they send
  during this session: even if they connect again, they receive neither the
  world name nor game data. They stay counted in the "N blocked" counter.

[BLOCK] does not forgive even with the correct PIN. If you made a mistake,
press [Unblock (N)] and that player can try again.

The guest finds out: the close carries the reason, so its log says "You were
kicked from the room" (or "The Host blocked you") and it stops retrying the
Minecraft tunnels.

Blocks last as long as the session does: closing CraftLink clears them.

CONNECTION ROUTE: DIRECT OR RELAY
---------------------------------
Steam can carry the data in two ways:

* 🟢 Direct P2P: Steam only acted as a matchmaker (identity and handshake);
  the game bytes go from PC to PC over UDP. This is the good case: lower
  latency and more speed.
* 🔵 SDR relay: the routers do not allow the direct connection (symmetric
  NAT, CGNAT, a very closed firewall) and Steam forwards the data through one
  of its servers (a "POP": iad, lta, mad...). It always works, but latency
  goes up.

CraftLink opens TWO virtual ports towards the Host: port 0 prefers the direct
route and port 1 only allows relay. Depending on the chosen mode, the guest
uses one, the other, or measures both and decides.

  🧠 Smart (Direct vs Relay Benchmark)   [default]
      Measures both routes and keeps the better one.
  ⚡ Steam Automatic (Prefer Direct)
      Lets Steam choose, preferring direct (what 0.2.0 did). No measurement:
      it connects and that's it.
  🟢 Direct Only (No Relay)
      Forbids the relay. If the direct connection is not possible, it fails
      instead of taking a detour through Valve. Useful to find out whether
      your network really allows P2P.
  🔵 Force Relay (Valve SDR)
      All traffic goes through Valve. Useful when your network blocks P2P,
      or to compare latencies.

The route can be changed with the session open: CraftLink reconnects on the
other port and carries on where it was. Minecraft does not notice.

HOW "SMART" MEASURES (SmartRoute)
---------------------------------
The guest opens the direct route, sends it 6 PINGs 150 ms apart (the first is
discarded: it is the connection warm-up) and with the remaining 5 it computes:

    median   = typical RTT, in ms
    jitter   = mean of |rtt[i] - rtt[i-1]|
    score    = median + 2.0 * jitter + 80.0 * loss

Then it opens the other virtual port and does the same. Direct wins by
default: relay only stays if it is genuinely better, that is, if

    score_relay + 15.0 <= score_direct     AND
    score_relay        <= score_direct * 0.88

If the route that should have been direct already came out through relay (a
network without P2P), CraftLink skips the second measurement. The log tells
the whole story:

    [Route] Connecting with CL-0000-1A2B-3C4D on vport 0 (direct route).
    [SmartRoute] Measuring the vport 0 route...
    [SmartRoute] Vport 0: median 12 ms, jitter 0.0 ms, score 12.0.
                 Opening vport 1 to compare...
    [SmartRoute] Measuring the vport 1 route...
    [SmartRoute] Direct (median 12 ms, jitter 0.0 ms, score 12.0) vs
                 SDR relay (median 158 ms, jitter 3.8 ms, score 165.5)
                 -> Winner: Direct
    [Route] Vport 0 route active: SmartRoute chose the direct route

When something changes (or you press [Recalibrate route]), the measurement is
repeated without touching the Minecraft session.

In the panel and in the guest card, every link shows its real route:

    P2P with 90200000000000001 established: 🟢 Direct P2P ·
    192.168.1.50:52733 · vport 0 · 12 ms

    P2P with 90200000000000001 established: 🔵 SDR relay (POP: lta) ·
    vport 1 · 158 ms

In both cases the traffic is encrypted and authenticated by Steam: a third
party cannot read it or impersonate the peer without the correct SteamID.

WHAT YOU SEE PER PLAYER
-----------------------
Every row in the Host's panel (and the guest card) shows this:

    CL-0000-5E6F-7A8B   🟢 Direct P2P   192.168.1.50:52733
    Ping: 45 ms  |  ↓ 12.4 KB/s · ↑ 3.1 KB/s  |  2 MC conn.
    Total traffic: 0.42 MB

* The peer's short code (so you know whom you are kicking).
* 🟢 Direct P2P or 🔵 SDR relay (with Valve's POP), and the IP:port Steam
  sees when the route is direct.
* Ping: round trip of CraftLink's own PING/PONG, measured every 2 seconds. It
  is the tunnel latency, not Minecraft's.
* ↓ / ↑: download and upload KB/s in the last second.
* "N MC conn.": Minecraft TCP connections open right now (the server list and
  the game are different connections).
* "Total traffic: X MB": accumulated since the session started.

If a player shows up but the ping reads "- ms", it has not answered the first
PING yet; the value appears in a couple of seconds.

CONSOLE: COMMANDS WITH THE ROOM OPEN
------------------------------------
In --cli mode, while the session is open you can type:

    kick <code>           removes that player (they can come back)
    block <code>          removes and blocks them (like [Block])
    unblock               clears every block
    pin <text>            changes the room PIN (empty = no PIN)
    mode <1-4>            changes the guest route
                          1 Smart · 2 Automatic · 3 Direct Only ·
                          4 Force Relay
    recalibrate           measures the route again
    language <code>       switches the language (en, es)
    help                  prints this list

The code is the short one (CL-...) or the long number.

TRYING IT ON ONE PC
-------------------
Open TWO CraftLink instances on the same PC (two windows, or one window and
one console): in one press [Be Host] and in the other paste the code and press
[Connect]. Each process has its own anonymous identity, so they do not clash.

Careful: Minecraft on the same PC will also see the real world in the LAN
list, apart from the "via Steam" one. Join the one with " (via Steam)" to test
the tunnel.

TROUBLESHOOTING
---------------
* "WARNING: could not install the embedded Steam client": CraftLink did not
  find `steamclient.so`, there is no Steam to copy it from and the download
  failed. That is usually no Internet, a proxy, or a missing `curl`. The
  previous message says which step failed; check the connection and launch it
  again.
* "Steam did not assign an anonymous GameServer within 40 s": no outbound UDP
  to the Internet, or a firewall is blocking it. Try without a VPN.
* "Steam rejected the connection with <number> on vport N": the code does not
  match any open instance, or the other PC just closed CraftLink. Check the
  code and that the Host is still open.
* "The vport N connection did not answer within 12 s": Steam could not open
  that route. With "Direct Only" that is expected if your network does not
  allow P2P; switch to "Smart" or "Force Relay".
* "that code is not from a CraftLink room" or "not from an anonymous
  GameServer": you pasted something else, or the code is incomplete. The
  short one looks like this: CL-XXXX-XXXX-XXXX (four groups). The long one is
  only digits.
* "🔒 Access denied: the Host requires a valid PIN": the PIN is not the one
  the Host set. Ask for it and connect again; CraftLink stops retrying by
  itself after a few attempts.
* "You were kicked from the room" / "The Host blocked you": the Host pressed
  [Kick] or [Block]. If it was [Kick], reopen and connect again; if it was
  [Block], they have to release you with [Unblock].
* The Host stays on "🟡 Port 25565 configured": the server is not listening on
  that port. Open it (or fix the number) and the status turns 🟢 by itself,
  without restarting CraftLink.
* The Host stays on "Listening for Minecraft announcements...": the world is
  not open to LAN, or the firewall blocks UDP 4445 (see the FIREWALL section),
  or use manual port mode.
* The guest does not see the world: wait 3 s (the announcement repeats every
  1.5 s). If it still does not show up, check that you pasted the right code
  and that the Host is still open.
* The world loads slowly: look at the route first. If it says 🔵 SDR relay,
  the data takes a detour through Valve; in "Smart" CraftLink would already
  have chosen direct if it were enough better.
* VPN (WireGuard, Tailscale, ProtonVPN...): CraftLink pins the multicast
  interface to your main IPv4, but if the world does not appear, disconnect
  the VPN and try again. Full-tunnel VPNs break local multicast and often P2P
  too (you will be left with relay).
* The window looks blurry or does not open: Vulkan is missing. On
  Debian/Ubuntu:
      sudo apt install mesa-vulkan-drivers
  Without it, the graphics engine tries OpenGL and, if that is missing too,
  software (slow but usable).
* Wayland: the window works, but some compositors do not let the icon be
  pinned. It does not affect the game.
* CraftLink creates the appcache, config, logs and userdata folders next to
  the executable: they belong to the embedded Steam client, no need to touch
  them.

FILES
-----
AppImage               All in one: double-click it or run it from a terminal.
craftlink              (tarball only) The program. --cli = console.
libsteam_api.so        (tarball only) Steam SDK for Linux.
LEEME.txt              Full manual in Spanish.
README.txt             This file.

`steamclient.so` does not ship in the tarball: CraftLink links it (or copies
it) from your Steam install if you have one, or downloads it from Valve's CDN
the first time, and leaves it in this same folder. In the AppImage it is
inside, in usr/bin.

On Windows the same program is called craftlink.exe and the libraries are
steam_api64.dll, steamclient64.dll, tier0_s64.dll and vstdlib_s64.dll.

CraftLink is not affiliated with Mojang, Microsoft or Valve. MIT license.
