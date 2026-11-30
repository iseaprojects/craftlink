CraftLink 0.4.1 - Minecraft LAN over the Internet (Steam P2P, no TUN/TAP)
========================================================================

WHAT IT IS
----------
Play a Minecraft world you opened with "Open to LAN" against someone in
another house, over Steam's P2P/relay network. No router ports, no virtual
network drivers (no TUN/TAP), no Hamachi/ZeroTier.

You do NOT need a Steam account and Steam does NOT have to be running:
CraftLink starts as an "anonymous game server" and Valve gives it its own
identity.

The full manual is LEEME.txt (in Spanish). This file is the quick start.


QUICK START
-----------
Host (the one opening the world)
  1. Run ./craftlink (or the AppImage) and pick where the world comes from:
     "Open to LAN" (automatic) or "Fixed port".
  2. Type a room PIN if you want it closed, then press "Be Host".
  3. In Minecraft: open your world -> Esc -> "Open to LAN". CraftLink finds
     the port and shows a room code. Send it to your friend.
  4. Press "Copy" and keep CraftLink open while you play.

Guest (the friend)
  1. Run CraftLink, paste the host code (CL-XXXX-XXXX-XXXX or the long
     number), type the PIN if there is one and press "Connect".
  2. In 2-3 seconds the world appears in Minecraft -> Multiplayer ->
     "LAN Worlds", with the real world name and the " (via Steam)" suffix.
  3. Join it. That's it.


LANGUAGE
--------
CraftLink speaks English and Spanish, and switches on the fly:

  Window    the globe button in the top right corner, next to "Light mode".
  Console   language es   or   language en   (also "idioma").
  Startup   ./craftlink --lang es
            or the CRAFTLINK_IDIOMA=es environment variable
            or the idioma=es line in craftlink.cfg next to the executable.

With none of those, CraftLink follows the system language and falls back to
English. The choice is saved in craftlink.cfg and remembered next time.


FILES
-----
craftlink              The program. Double-click = window; --cli = console.
steam_api64.dll /      Steam SDK and client. The AppImage carries them inside;
libsteam_api.so        the .tar.gz fetches steamclient.so on first run if
                       Steam is not installed.
LEEME.txt              Full manual (Spanish).
README.txt             This file.

Nothing outside the program folder is touched; the appcache, config, logs and
userdata folders it creates belong to the embedded Steam client.


IF SOMETHING FAILS
------------------
* "could not install the embedded Steam client": no Internet, a proxy or the
  antivirus blocking curl/steamcmd. Check the connection. The AppImage already
  ships the libraries, so this only affects the .tar.gz.
* "Steam did not complete the anonymous logon": no UDP to the Internet, or a
  firewall blocking it. The full log is in the window's log panel.
* The guest does not see the world: wait 3 s (the announcement repeats every
  1.5 s) and check that the code is right and the host window is still open.
* The AppImage does nothing: chmod +x CraftLink-0.4.1-x86_64.AppImage first.

CraftLink is not affiliated with Mojang, Microsoft or Valve. MIT license.
