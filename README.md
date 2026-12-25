<div align="center">

<img src="design/brand/final/camber-app-icon-256.png" alt="Camber logo" width="128" height="128">

# Camber

**Your phone. A better webcam.**

Turn any Android phone into a wireless Windows webcam for Discord, Google Meet, Teams, Zoom and OBS.
Private by design: no account, no cloud, no recording.

[![Release](https://img.shields.io/github/v/release/SanX4/Camber?include_prereleases&label=release&color=3b82f6)](https://github.com/SanX4/Camber/releases/latest)
[![Build](https://img.shields.io/github/actions/workflow/status/SanX4/Camber/build.yml?branch=main&label=build)](https://github.com/SanX4/Camber/actions/workflows/build.yml)
![Windows 11 x64](https://img.shields.io/badge/Windows-11%20x64-0b0f14)
![Android 10+](https://img.shields.io/badge/Android-10%2B-0b0f14)

[**Download**](https://github.com/SanX4/Camber/releases/latest) ·
[Connection guide](docs/CONNECTING.md) ·
[User guide](docs/USER-GUIDE.md) ·
[Privacy](docs/PRIVACY.md) ·
[Protocol](docs/PROTOCOL.md)

</div>

---

Your phone already has a better camera than almost any webcam. Camber lets you use it. Pair once by
scanning a QR code, tap **Start sharing**, and pick **Camber Camera** in any app that accepts a webcam.
Video travels directly from your phone to your PC over your own Wi-Fi, encrypted, and nowhere else.

> **Development preview.** Camber `0.9.0-dev.1` is a public prerelease for early testers. The Windows
> installer is unsigned, so Windows SmartScreen will warn before running it. Independent security review,
> production signing and the remaining certification checks are still open. See
> [project status](#project-status).

## Why Camber

| | |
| --- | --- |
| **Works with the apps you already use** | Camber registers a real Windows virtual camera called **Camber Camera**. Discord, Meet, Teams, Zoom, OBS and anything else that lists a webcam can use it. |
| **Front or rear lens, your choice** | Switch lenses from the phone. Use the rear camera for the best sensor, or the front camera for a quick call. |
| **Pair once, share in one tap** | Scan a single-use QR code the first time. After that, reconnecting needs no QR code, and sharing starts with **Start sharing** on the phone. |
| **Rotates with you** | Turn the phone and the picture follows, even with Android's screen auto-rotate off. Choose **Fit** to see the whole portrait frame or **Fill** to crop to widescreen. |
| **Adapts to your network** | Capture starts with an 8 Mbps ceiling and adapts between 2 and 12 Mbps. The target is 1080p at 30 fps, with an automatic 720p fallback when the network, phone, decoder or temperature cannot keep up. |
| **Image presets** | **Original** adds no filter. **Natural** gently reduces noise and sharpens. **Low light** denoises harder and lifts shadows. Processing runs on your PC's GPU, and Camber falls back to Original if it can't keep pace. |
| **Hand-gesture reactions** | Hold up a pose and Camber animates it into your video: thumbs up, hearts, balloons, confetti, fireworks, rain and lasers. Recognition runs entirely on the phone. |
| **Keep your own microphone** | Camber carries video only. Your existing PC microphone keeps working exactly as before. |
| **Natural by default** | Outgoing video is not mirrored, so text and signs read correctly. Mirroring the outgoing feed and mirroring only your own preview are separate switches. |

## How it works

```text
Android camera ──► H.264 over local WebRTC ──► Windows media worker
                                                    │  decode · image preset · reactions
                                                    ▼
                          protected frame handoff ──► "Camber Camera" virtual webcam ──► your meeting app

Android app ◄──── authenticated local signaling ────► Windows host ◄──► Camber desktop app
```

Everything stays on your local network. There is no relay server, no public STUN or TURN server and
no account to create.

## Get started

You need a **Windows 11 x64** PC and an **Android 10+** phone with a working camera and H.264 encoder,
both on the same trusted Wi-Fi or router.

1. **Install on Windows.** Download `Camber-Setup-0.9.0-dev.1.exe` from the
   [latest release](https://github.com/SanX4/Camber/releases/latest) and run it. Setup asks for
   administrator access once, to install the virtual camera and private-network firewall rules. You
   can choose the install folder and optional desktop and startup shortcuts. Startup only opens the tray
   and never starts sharing.
2. **Install on Android.** From the same release, download the APK for your phone. Most current
   phones use `arm64-v8a`. The larger `universal` APK works on any supported phone.
3. **Pair.** In Windows Camber open **Connect**, choose your PC's local address and create a QR code.
   In Android Camber tap **Connect a PC** and scan it. The code is single-use and expires after two minutes.
4. **Share.** Tap **Start sharing** on the phone, then select **Camber Camera** in your meeting app.

Before you install, verify the download against `SHA256SUMS.txt` on the release page. The
[connection guide](docs/CONNECTING.md) covers every step in detail, including camera selection in
Discord and Meet.

### Troubleshooting: the phone says it couldn't connect

The most common cause is the Windows network profile. Camber's firewall rules apply to **Private**
networks only, so a connection marked **Public** blocks the phone and pairing times out.

1. Open **Settings → Network & internet → Ethernet** (or **Wi-Fi**).
2. Set **Network profile type** to **Private network**. Do this only on a network you trust.
3. Create a new QR code and scan it again.

Builds after `0.9.0-dev.1` also show a warning on the Connect page when the selected adapter is Public.
Make sure you pick the PC address on the same subnet as your phone (for example `192.168.1.x`), and
avoid guest Wi-Fi or networks with client isolation. Never disable the Windows firewall or forward
ports on your router.

## Reactions

Open **Camera → Reactions** in Windows to enable effects. Hold a pose for about a second with your
hands clear of your face.

| Gesture | Reaction |
| --- | --- |
| One thumb up | Thumbs up |
| One thumb down | Thumbs down |
| One peace sign | Balloons |
| Two peace signs | Confetti |
| Two thumbs up | Fireworks |
| Two thumbs down | Rain |
| Two hands forming a heart | Hearts |
| Two horns signs | Lasers |

Effects are drawn into the virtual camera image, so everyone on the call sees them. A reduced-motion
mode keeps the effects still with a gentle fade. All artwork and animation is original. Details are in
[REACTIONS](docs/REACTIONS.md).

## Privacy and security

Camber is built so your camera is never on unless you decide it should be.

- **Consent every time.** Pairing a phone does not authorize sharing. Each session needs a fresh approval on the phone.
- **Hard privacy cutoffs.** Pause, Stop, leaving the app, locking the phone and closing Windows Camber all cut the picture off immediately. A stale heartbeat or a missing frame does the same.
- **Pinned and encrypted.** The phone pins your PC's certificate during pairing. Signaling is authenticated, and media uses WebRTC encryption.
- **Single-use pairing.** QR secrets expire after two minutes, work once and are rate limited.
- **Protected on Windows.** Frames are handed to the camera through per-user, access-restricted objects, with a separate per-approval proof. Another process or account on the same PC doesn't get your picture.
- **Nothing leaves your network.** No account, no cloud relay, no recording, no automatic crash upload. Gesture recognition and its model run on the phone, and no frame or hand landmark is uploaded or saved.

Read the [privacy notes](docs/PRIVACY.md), [protocol](docs/PROTOCOL.md),
[Windows owner proof](docs/WINDOWS-OWNER-PROOF.md) and [security review](docs/SECURITY-REVIEW.md).
If you find a security problem, please report it privately to the maintainer instead of opening a
public issue.

## Project status

Camber is at **`0.9.0-dev.1`**, a development preview for Windows 11 x64 and Android 10+ with one active
phone at a time.

- **Verified.** The hosted build runs the core policy checks, native media and camera tests, Android unit tests and package checks. Live runs on a Galaxy S24+ delivered real frames through the registered Windows camera, with privacy cutoffs measured in tens to hundreds of milliseconds.
- **Not yet certified.** Camber makes no claim of lower latency or better image quality than other apps. Sustained-frame-rate and glass-to-glass latency benchmarks, a wider device matrix, accessibility passes, two-account isolation and full installer lifecycle testing are still open.
- **Not yet signed.** The Windows installer is unsigned and the Android packages use a development signing key.
- **Later.** iPhone support is deferred. The source is preserved under `mobile/ios`.

See the [status page](docs/STATUS.md), [0.9 checklist](docs/CHECKLIST-0.9.md) and
[release notes](docs/RELEASE-NOTES-0.9.0-dev.1.md).

## Build from source

Prerequisites: the .NET SDK pinned in `global.json`, MSVC with the Windows SDK and CMake, JDK 21,
Gradle 9.3.1 and Android SDK 36 with build tools 36.0.0. Dependency versions and checksums are pinned
in the project lock files and `tools/dependencies.json`.

```powershell
./tools/bootstrap.ps1
./tools/build.ps1 -Native -Installer                 # Windows app, native camera, installer
./tools/build-android.ps1 -Gradle 'path/to/gradle.bat' -Bundle   # Android APKs and AAB
```

Use `./tools/build.ps1 -Native -LocalCompiler -Installer` to build with the portable local compiler
instead of Visual Studio. The build scripts never register the camera, install software or upload
anything. Run the checks with:

```powershell
dotnet run --project tests/Camber.Core.Tests -c Release
./tools/build-native-local.ps1
python tools/test_beta_evidence.py
```

The native and policy tests use generated video and synthetic metrics. They do not stand in for testing
with a real meeting app, phone, network or second Windows user. See
[BETA-VALIDATION](docs/BETA-VALIDATION.md) for the full procedure.

### The Rust rewrite

The Windows app is being rewritten in Rust as a single `Camber.exe` with a new Slint interface. It is
wire-compatible with the Android app and uses the same Camber Camera DLL. See [pc/README.md](pc/README.md).

```powershell
cargo test --workspace
cargo build --release -p camber-app
```

### Repository layout

| Path | Contents |
| --- | --- |
| `src/` | Windows host, desktop app (WinUI 3), tray and shared consent and quality policy |
| `pc/` | Rust rewrite of the Windows app: policy, signaling host, video engine and Slint interface |
| `native/` | C++ WebRTC receiver, image processing, reactions and the Media Foundation virtual camera |
| `mobile/android/` | Kotlin and Compose app, Camera2 capture, physical orientation and gesture recognition |
| `installer/` | Inno Setup installer, firewall rules and installer tests |
| `tools/`, `.github/workflows/` | Reproducible builds, packaging and CI |
| `docs/` | Guides, protocol and design documents. Superseded reports live in `docs/history`. |
| `design/brand/` | Logo and brand assets |

`Directory.Build.props` is the single source for the version, Android version code and installer names.
Build output goes to a git-ignored, versioned `artifacts/` folder.

## Acknowledgements

Camber builds on [WebRTC](https://webrtc.org/), [MediaPipe](https://ai.google.dev/edge/mediapipe), the
Windows Media Foundation virtual camera APIs, [DirectX Tool Kit](https://github.com/microsoft/DirectXTK)
and [QRCoder](https://github.com/codebude/QRCoder). Permitted MyCam media-source reuse keeps its original
attribution. Full notices are in [third_party/NOTICE.md](third_party/NOTICE.md).

## License

No open-source license has been selected for this repository yet, so all rights are reserved by default.
Third-party components keep their own licenses under [third_party/licenses](third_party/licenses).

<div align="center">

Made for people who would rather look good on a call than buy another webcam.

</div>
