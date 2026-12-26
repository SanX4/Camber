# How Camber is built

Camber has three programs: **Camber for Android**, which films and sends; **Camber.exe** on Windows,
which receives, improves and shows; and **Camber Camera**, a small Media Foundation source that hands
Camber.exe's picture to any app that asks Windows for a camera.

```
Android phone                         Windows PC
┌──────────────────────┐  TLS 47771   ┌───────────────────────────────┐   shared memory   ┌───────────────┐
│ Camber (Kotlin)      │─────────────▶│ Camber.exe (Rust)             │──────────────────▶│ Camber Camera │──▶ Teams, Zoom, Meet,
│ Camera2 ▸ H.264      │  WebRTC/SRTP │ host ▸ media ▸ app            │  frame ABI 2      │ (C++ DLL)     │    Discord, OBS, …
│ MediaPipe gestures   │─────────────▶│ signaling, decode, effects, UI│                   │ Frame Server  │
└──────────────────────┘   local LAN  └───────────────────────────────┘                   └───────────────┘
```

Nothing leaves your network: no account, no server, no STUN or TURN relay.

## The Windows app: four crates

| Crate | What it does |
| --- | --- |
| `crates/camber-core` | The rules, with no I/O: protocol v1 messages, pairing codes, the session and consent state machine, adaptive quality, reaction limits, visual settings. |
| `crates/camber-host` | The TLS signaling server on port 47771, the device store protected with DPAPI, network address discovery, and the `Host` API the window drives. |
| `crates/camber-media` | WebRTC receive (ICE-lite, H.264 only, on [str0m](https://github.com/algesten/str0m)), Media Foundation decode, the Natural and Low light presets, the reaction animations, the preview feed and the handoff to Camber Camera. |
| `crates/camber-app` | The [Slint](https://slint.dev) window and tray icon, a single running copy, and the privacy cutoffs when Windows locks, signs out or sleeps. Builds `Camber.exe`. |

One process does everything. The earlier C# build needed four: desktop, tray, host and a C++ media
worker.

### A frame's path

1. The phone captures with Camera2, encodes H.264 in hardware and sends it over WebRTC (DTLS-SRTP).
2. `camber-media` receives it (`rtc.rs`), decodes it with Media Foundation (`h264.rs`) into NV12.
3. If a preset is on, `enhance.rs` reduces noise and sharpens (Natural) or also lifts dark tones
   (Low light), inside a fixed time budget; if a frame would take too long, the preset steps down.
4. `effects.rs` draws any reaction on top: physics in closed form, drawn with tiny-skia once at full
   resolution and blended into the NV12 frame.
5. `camera.rs` writes the frame into a per-user shared memory section with a per-session owner proof;
   `preview.rs` gives the window a small copy.
6. Camber Camera (`native/virtual-camera`) reads the section when the Frame Server asks, checks the
   proof, the size limits and the age (a frame older than one second is replaced by a neutral one),
   and delivers NV12 to the meeting app.

## Camber Camera (`native/`)

A Media Foundation virtual camera, registered by Setup with `regsvr32` and created per user by
Camber.exe with `MFCreateVirtualCamera` (Windows 11). Its source derives from
[MyCam](https://github.com/whoissaaif/mycam) (MIT); Camber adds a separate COM class, a fixed list of
modes, per-user frame sections with access limited to the owner, SYSTEM and LOCAL SERVICE, the owner
proof and the one-second cutoff. The C++ runtime is linked in. `native/build.ps1` builds it and runs
its tests.

## The Android app (`mobile/android`)

Kotlin and Jetpack Compose, one activity. The camera feeds both the WebRTC encoder and, when reactions
are on, MediaPipe's gesture recogniser; only the reaction's name is sent, never images or hand
points. The phone pins the PC's certificate from the QR code and keeps its pairing encrypted with a key in
the Android Keystore. Android 10 or later.

## Settings and data

| What | Where |
| --- | --- |
| The PC's identity (RSA-3072 certificate), paired phones, settings | `%LOCALAPPDATA%\Camber`, encrypted with DPAPI for the Windows user |
| The phone's pairing | The app's private storage, encrypted with a key in the Android Keystore |
| Video, pictures, recordings | Nowhere. Frames live in memory only. |

## Command line

| Switch | Effect |
| --- | --- |
| `--background` | Start in the tray. Setup's "start at sign-in" shortcut uses it. |
| `--shutdown` | Ask this user's Camber to quit. It declines while sharing. |
| `--check-running` | Exit 20 if Camber runs on any Windows account. Setup uses it. |
| `--remove-camera` | Remove this user's Camber Camera device. The uninstaller uses it. |

### Environment switches for development

| Variable | Effect |
| --- | --- |
| `CAMBER_PORT` | Listen on another port instead of 47771. |
| `CAMBER_DATA_DIR` | Keep pairings and settings in another folder. |
| `CAMBER_VIRTUAL_CAMERA=0` | Do not start Camber Camera. |
| `CAMBER_LOOPBACK=1` | Listen on this PC only. Phones cannot connect, and Windows shows no firewall prompt. |

To try a build next to an installed copy without touching it:

```powershell
$env:CAMBER_PORT = '47790'; $env:CAMBER_LOOPBACK = '1'; $env:CAMBER_VIRTUAL_CAMERA = '0'
$env:CAMBER_DATA_DIR = "$env:TEMP\camber-dev"
cargo run -p camber-app
```

## One version for everything

`Cargo.toml` holds the version (`[workspace.package] version`) and the Android version code
(`[workspace.metadata.camber] android-version-code`). Camber.exe, Camber.Camera.dll, Setup and the
Android app all read them from there.

## Tests

`cargo test --workspace` covers the protocol and policy rules, a real TLS server, Media Foundation
encode and decode, the presets' time budget, every reaction, the camera handoff's proof and access
rules, and an end-to-end run in which a software phone pairs, streams H.264 over WebRTC and is
stopped. `native/build.ps1` runs Camber Camera's tests; Gradle runs the Android unit tests. The wire
protocol is in [PROTOCOL.md](PROTOCOL.md).
