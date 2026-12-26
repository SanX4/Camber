# Security policy

## Reporting a vulnerability

Please do not open a public issue. Use GitHub's private reporting instead:
[Report a vulnerability](https://github.com/SanX4/Camber/security/advisories/new).

Say what an attacker can do, how to reproduce it and which version you tried. This is a small
project, so there is no promised response time.

## Supported versions

Only the latest release gets fixes.

## Good to know

- **Nothing goes online.** Camber has no server, account, analytics or update check. The phone and
  the PC talk only to each other, on the local network.
- **The pairing code is the key.** Anyone who scans it within its two minutes can pair. It works
  once; the phone then pins the PC's certificate, and the PC keeps only a hash of the phone's token.
- **Signaling** is TLS to port 47771; **video** is WebRTC with DTLS-SRTP. There is no STUN or TURN.
- **Only the phone starts the camera**, and Camber Camera shows black one second after video stops,
  never the last frame. Locking Windows or signing out stops sharing.
- **On the PC,** pairings are encrypted with DPAPI for your Windows account, and the frame handed to
  Camber Camera is readable only by your account, SYSTEM and the camera service, with a per-session
  proof the camera checks.
- **The firewall rules** Setup adds allow Camber in only on Private networks and only from the
  local subnet.
- Encryption does not protect a phone or PC that is already compromised.
- Releases are not code-signed yet. Check downloads against `SHA256SUMS.txt` from the release.
