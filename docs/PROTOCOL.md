# Local session protocol v1

How the Android app and Camber.exe talk. The Rust app speaks exactly the protocol the C# app did, so
phones paired with either keep working. Types live in `crates/camber-core/src/protocol.rs`, the
server in `crates/camber-host/src/server.rs`, and the phone's side in
`mobile/android/app/src/main/java/camera/camber/`.

Signaling: TLS on TCP 47771, JSON UTF-8, maximum 65,536 bytes per message.
Media: local WebRTC DTLS-SRTP, empty ICE server lists. No public STUN/TURN.
PC certificate: self-signed RSA-3072, SHA-256 pin obtained through QR.

## Enrollment

The Connect page shows a QR code whose payload contains `version`,
`pcId`, `name`, `endpoint`, `fingerprint`, `secret`, and `expiresAt`.
`secret` is 32 random bytes encoded as 64 hexadecimal characters. Only its
SHA-256 digest remains in the pairing service. Generating another code replaces
the previous code. Attempts are rate limited to five failures per minute.

`POST /pair`: `version`, `secret`, `name` (1-80 characters), `platform`
(`android` or `ios`). Success returns a generated `device`, 256-bit `token`, and
protocol `version`. Only a hash of that token is saved on Windows; the protected
phone store retains the token. Pairing does not grant camera-sharing consent.

## Session

Open `wss://<pc>:47771/session` with `X-Camber-Device` and
`Authorization: Bearer <token>`. There is one active phone socket at a time.
Credentials are headers, never query strings. A remembered phone receives
`state`, containing a state snapshot and current `generation`.

Phone messages:

| Type | Payload | Effect |
|---|---|---|
| `approve` | `generation` | Explicit user consent tied to the latest received state. Stale requests are rejected. |
| `offer` | `sdp`, `generation` | Offer from the approved native phone. |
| `candidate` | `candidate`, `sdpMid`, `sdpMLineIndex`, `generation` | Trickle ICE. |
| `ack` | `ack` | Configuration result, including request ID, generation, actual applied configuration. |
| `pause` | none | Stop local capture and disable native output. |
| `stop` | none | End consent; future frames cannot revive the session. |
| `ping` | none | Receive `pong` and current session state. |

Host messages: `state`, `approved`, `answer`, `candidate`, `configure`, `pause`,
`stop`, `resumeRequested`, `pong`, `error`. A resume request cannot itself start
a phone camera. Only a new phone Start action sends approval.

Host `pause` and `stop` carry a `reason` code so the phone can say why sharing
ended: `pausedOnPc`, `pausedOnPhone`, `outOfFocus`, `stoppedOnPc`,
`stoppedOnPhone`, `windowsLocked`, `windowsSigningOut`, `connectionExpired`,
`pairingRemoved`, `pcClosed` or `pcError` (the state's `message` holds the
detail). Phones treat a missing or unknown code as a general PC stop.

Phones reconnect on their own while Camber is in front, backing off from 1 s to
15 s between attempts. They stop retrying when the PC answers 401 (the pairing
was removed), 409 (another phone is connected) or presents a different
certificate, until the user reconnects or pairs again.

The generation increments across privacy boundaries. An old generation's
frames, candidates, and configuration acknowledgments cannot update the active
session. Reconnection must preserve the selected device and a valid consent
window; Stop and Windows lock always invalidate consent.

## Inside the PC

Camber.exe is one process: the signaling server, the media engine and the window share memory, so
there is no local pipe or worker protocol. The status the Camera page shows (stage, resolution,
frame rate, decode and processing time) is measured; a value that is not known is shown as such.

### Optional reaction extension

The phone may send `capabilities` with `gestureReactions: true`. Until that
handshake, automatic gestures are unavailable. The PC sends `effects` with
`enabled` and the current `generation`; this starts/stops phone analysis only.
The phone sends `reaction` with a camelCase reaction name and the generation of
the analyzed frame. No images or landmarks are included. The host validates the
reaction name, current consent, generation, the reaction and gesture switches and a
four-second rate limit before the media engine draws it; the engine again requires
the current generation and live consent. Stop clears active animations. Older phone
apps may ignore `effects`; reactions started on the PC remain available.

### Handoff to Camber Camera (frame ABI 2)

The camera source validates its owner/mapping attributes during discovery, then
creates `Global\Camber.<SID>` and a companion mutex when the Frame Server requests
samples. Discovery never requires the client's Global-object privilege. ACLs are
for the owning SID, SYSTEM and LOCAL SERVICE. Explicit owner/mapping attributes
are passed during virtual-camera registration. The reader rejects absent or
mismatched attributes. Mapping dimensions and format are bounded before copies.
Output is neutral when disabled or when the last frame is older than one second.

## Compatibility limits

v1 rejects unsupported pairing versions. Current application builds use v1.
Local discovery verification, a full device-mode capability envelope and future
protocol-version negotiation remain release work. The negotiated video extension
below is implemented without changing signaling version 1.

## Optional video-quality extension

`capabilities` adds boolean `videoQuality`, `enhancementControls` and
`automaticOrientation`. Missing flags disable that phone's optional control flow.
Old clients may ignore the extension. Neither capability exchange nor settings
selection grants camera consent. New Android clients always use physical orientation;
there is no rotation lock, switch or manual angle preference.

| Direction/type | Fields | Meaning |
|---|---|---|
| Phone `videoStats` | generation; optional bounded numeric captureFps, encodedFps, encodeMs, bitrateBps, lossRatio, networkRttMs, encodedWidth/Height, width/height, sourceRotation, rotation, maxBitrateBps; thermalLimited | One sample per second. Counters use deltas; unavailable metrics stay unknown. Raw RTC reports, IDs, addresses and credentials are excluded. |
| Host `quality` | id, generation, maxBitrateBps, capture | Requested encoder ceiling 2–12 Mbps and 720p30/1080p30 capture demand. WebRTC may transmit below the ceiling. |
| Phone `qualityResult` | id, generation, ok, maxBitrateBps | Confirms sender configuration. Subsequent frames/statistics establish actual dimensions; no invented measured resolution. |
| Phone `selectQuality` | generation, height (720 or 1080) | Requests a new maximum through the existing configure/ack path. One configuration change is pending at a time across both interfaces. |
| Phone `setEnhancement` | generation, mode (original/natural/lowLight) | Requests a persisted PC-owned preference. Does not start capture. |
| Host `videoSettings` | generation, requested, applied, reason, requestedHeight, captureInfo | Synchronizes requested/applied processing and actual capture/encoded dimensions. |

`approve` may include the explicitly selected camera (`front`/`back`) so a lens
chosen before Start is honored atomically with fresh consent. Omission retains
legacy behavior. Stale approval cannot change the lens or grant capture.

Inside Camber.exe, preset changes carry a request id and generation; the media
engine reports the requested and applied mode, a short reason and the processing
time, and stale or mismatched reports are ignored. Settings reach the engine as
latest-value handoffs, so a change or a Stop never waits behind a frame. Turning
output off and revoking the owner proof always happen before pending work is dropped.

The per-session private owner proof and **frame ABI 2** remain mandatory. Frame
layout and mapped byte capacity are unchanged. Landscape and portrait buffers
must be even, have each dimension at most 1920 and total pixels at most 1920×1080.
This accepts rotated storage without allowing a larger allocation. Rotation is
validated cardinal frame metadata, used once for effects and final framing.

Status snapshots drop measurements from earlier sessions, and decoded dimensions stay unknown until a
valid frame arrives. A preset that fell back is flagged so the interface can say so.
