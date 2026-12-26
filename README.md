<p align="center">
  <img src="brand/png/camber-app-icon-256.png" width="128" height="128" alt="Camber icon: a cobalt open C with a dot, on a midnight tile">
</p>

<h1 align="center">Camber</h1>

<p align="center">
  <b>Your phone. A better camera.</b><br>
  Your Android phone as the webcam on your Windows PC, over your own Wi-Fi. No account, no cloud, no cable.
</p>

<p align="center">
  <img alt="Written in Rust and Kotlin" src="https://img.shields.io/badge/written%20in-Rust%20%C2%B7%20Kotlin-b7410e?style=flat-square&logo=rust">
  <img alt="Windows 11, 64-bit" src="https://img.shields.io/badge/Windows%2011-x64-2f7bf5?style=flat-square">
  <img alt="Android 10 and later" src="https://img.shields.io/badge/Android-10%2B-3ddc84?style=flat-square&logo=android&logoColor=white">
  <img alt="License: all rights reserved" src="https://img.shields.io/badge/license-all%20rights%20reserved-3a3a3a?style=flat-square">
  <img alt="Status: early release" src="https://img.shields.io/badge/status-early%20release-d69e2e?style=flat-square">
  <br>
  <a href="https://github.com/SanX4/Camber/releases"><img alt="Latest release" src="https://img.shields.io/github/v/release/SanX4/Camber?include_prereleases&style=flat-square&label=release&color=3f63c4"></a>
  <a href="https://github.com/SanX4/Camber/releases"><img alt="Downloads" src="https://img.shields.io/github/downloads/SanX4/Camber/total?style=flat-square&color=3f63c4"></a>
  <a href="https://github.com/SanX4/Camber/actions/workflows/checks.yml"><img alt="Checks" src="https://img.shields.io/github/actions/workflow/status/SanX4/Camber/checks.yml?style=flat-square&label=checks"></a>
</p>

<p align="center">
  <a href="https://github.com/SanX4/Camber/releases"><b>⬇ Download for Windows and Android</b></a> ·
  <a href="#features">Features</a> ·
  <a href="#everything-in-the-box">Everything in the box</a> ·
  <a href="#careful-with-your-camera">Your privacy</a> ·
  <a href="#under-the-hood">Under the hood</a> ·
  <a href="#build-from-source">Build</a>
</p>

<br>

<p align="center">
  <img src="docs/images/camera.png" alt="The Camber window on its Camera page: the sidebar with six pages, the video area and the session's details" width="100%">
  <br>
  <sub>The Camera page, waiting for the phone.<br>
  Every screenshot here is the real app.</sub>
</p>

<br>

<table>
  <tr>
    <td width="25%" valign="top">
      <h3>📱 The camera you own</h3>
      Your phone's camera is better than most laptop webcams. Camber puts it in every app that can choose a camera.
    </td>
    <td width="25%" valign="top">
      <h3>🔒 Stays in the room</h3>
      Video goes straight from phone to PC over your own network, encrypted. No account, no server, nothing recorded.
    </td>
    <td width="25%" valign="top">
      <h3>✋ Your phone decides</h3>
      Only the Start button on the phone turns the camera on. Lock Windows or leave the app and it stops.
    </td>
    <td width="25%" valign="top">
      <h3>🎉 A little fun</h3>
      Thumbs up, hearts, confetti, fireworks: click one, or just make the gesture, and everyone in the call sees it.
    </td>
  </tr>
</table>

<br>

## Features

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/connect.png" alt="The Connect page with a pairing QR code, the network to use and three steps" width="100%">
      <br>
      <sub>Pairing with a code that works once, for two minutes.</sub>
      <h3>Pair once</h3>
      Open <b>Connect</b> on the PC and scan the code with the phone. From then on they find each other by themselves whenever Camber is open on both.
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/phone.png" alt="The Camber phone app, connected to the PC, with the Start button" width="100%">
      <br>
      <sub>The phone app, connected and ready.</sub>
      <h3>Start on the phone</h3>
      Pick the front or rear camera and tap <b>Start</b>. Then choose <b>Camber Camera</b> in Teams, Zoom, Google Meet, Discord, OBS or any other app.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/reactions.png" alt="The Reactions page with eight reaction tiles and switches for animated reactions, hand gestures and reduced motion" width="100%">
      <br>
      <sub>Eight reactions, by click or by gesture.</sub>
      <h3>React with your hands</h3>
      Hold up a thumb, a peace sign or a heart and the reaction plays in the video, in every app at once. The phone recognises the pose itself; no picture of your hands leaves it.
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/settings.png" alt="The Settings page with the image presets, mirroring, privacy and connection" width="100%">
      <br>
      <sub>Picture, mirroring and connection settings.</sub>
      <h3>A better picture</h3>
      <b>Natural</b> cleans up noise and sharpens detail; <b>Low light</b> also lifts dark rooms. Up to 1080p, lowered by itself when the Wi-Fi or the phone cannot keep up.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/devices.png" alt="The Devices page listing the phones allowed to connect" width="100%">
      <br>
      <sub>The phones allowed to connect.</sub>
      <h3>You choose who connects</h3>
      Every paired phone is listed, and <b>Remove</b> signs one out at once. One phone shares at a time.
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/about.png" alt="The About page with the Camber logo, version and what it is built with" width="100%">
      <br>
      <sub>The About page. Close the window and Camber keeps running in the tray.</sub>
      <h3>Out of the way</h3>
      Close the window and Camber waits in the tray, so your phone can connect. A coral dot on the icon means the camera is live.
    </td>
  </tr>
</table>

<br>

## Everything in the box

<table>
  <tr>
    <td width="33%" valign="top">
      <h4>🎥 Video</h4>
      Up to 1080p at 30 fps · H.264 from the phone's hardware encoder · adapts to the network · picture turns itself with the phone · front or rear camera · Original, Natural and Low light
    </td>
    <td width="33%" valign="top">
      <h4>🖥️ Windows</h4>
      A real Windows 11 camera, in every app · preview with live figures · tray icon · starts at sign-in if you like · mirror for you, for them, or both · one small program
    </td>
    <td width="33%" valign="top">
      <h4>🔐 Privacy</h4>
      Local network only · encrypted signaling and video · pinned certificates · camera only, never sound · stops on lock, sign-out and sleep · black, never frozen, when video stops
    </td>
  </tr>
  <tr>
    <td width="33%" valign="top">
      <h4>🎉 Reactions</h4>
      Thumbs up and down · balloons · confetti · fireworks · rain · hearts · lasers · by click or hand pose · reduce motion
    </td>
    <td width="33%" valign="top">
      <h4>📶 Connection</h4>
      Pair once with a QR code · reconnects on its own · tells you why it stopped · warns about Public networks · lets you pick the network on PCs with several
    </td>
    <td width="33%" valign="top">
      <h4>📦 Setup</h4>
      One installer · upgrades in place · optional shortcuts · no extra runtimes · uninstall removes the camera and firewall rules
    </td>
  </tr>
</table>

<a id="how-to-use-it"></a>

## How to use it

1. Install Camber on the PC with Setup, and the Android app on your phone.
2. Put both on the same Wi-Fi. Windows must call that network **Private**.
3. On the PC, open **Connect**; on the phone, tap **Add a PC** and scan the code.
4. Tap **Start** on the phone, then choose **Camber Camera** in your video app. Keep your usual microphone.

The [guide](docs/GUIDE.md) covers the network, the picture settings, reactions, the tray and what to
do when something is wrong.

<a id="careful-with-your-camera"></a>

## Careful with your camera

A camera in your room should do exactly what you expect, and nothing more.

- **Only the phone starts it.** Pairing, reconnecting, the PC's buttons and settings never turn the camera on.
- **Nothing goes online.** No account, no server, no analytics, no relay: the phone and PC talk only to each other.
- **Encrypted, and pinned.** Signaling is TLS; video is WebRTC with DTLS-SRTP. The phone trusts only the PC whose certificate was in the code it scanned.
- **It stops when you step away.** Leaving the app or locking the phone pauses; locking Windows, signing out or sleeping stops.
- **No frozen faces.** One second after video stops arriving, Camber Camera shows black instead of the last frame.
- **No sound, no recordings.** Camber never asks for the microphone, and frames exist only in memory.

## Download

Get Camber from the [releases page](https://github.com/SanX4/Camber/releases). It needs
64-bit Windows 11 and Android 10 or later, on the same local network.

| File | What it is |
|---|---|
| `Camber-Setup-<version>.exe` | Installs Camber for all users of the PC (Windows asks for administrator rights once, for the camera and the firewall rules). Adds a Start menu entry and an uninstaller. Pairings and settings are in `%LOCALAPPDATA%\Camber`. |
| `Camber-<version>-android.apk` | The phone app. Open it on the phone to install. |
| `SHA256SUMS.txt` | Checksums of the files above. |

> [!NOTE]
> **The Rust version described here is not released yet.** The download today is 0.9.0-dev.1, the
> earlier Windows app (with its Android app as `Camber-0.9.0-dev.1-<abi>-internal.apk`). To try this
> version now, [build it from source](#build-from-source). It will be released as 0.10.0-dev.1.

What changed in each version is in the [changelog](CHANGELOG.md). Setup updates an installed copy in
place and keeps your pairings.

> [!NOTE]
> The downloads are not code-signed yet, so Windows SmartScreen may warn the first time you run Setup
> ("More info", then "Run anyway"), and Android asks you to allow installing the app. To check a file
> against `SHA256SUMS.txt`, run `Get-FileHash` on it in PowerShell.

> [!IMPORTANT]
> **This is an early release**, still before version 1.0. Camber has been tried on Windows 11 with a
> Galaxy S24+. Keep your old webcam for calls that matter, and please
> [report what breaks](https://github.com/SanX4/Camber/issues).

<a id="what-it-cannot-do-yet"></a>

### Known gaps

- Windows 11 on Intel or AMD only, and Android only: no iPhone app yet.
- Both devices must be on the same network; guest Wi-Fi and some VPNs keep them apart. No USB mode.
- One phone at a time, at most 1080p at 30 fps, and the phone must stay in the Camber app.
- No code signing, and the Android app is not on Google Play yet.

The [full list](docs/LIMITATIONS.md) says exactly where the edges are.

## Under the hood

- **One small native program:** `Camber.exe` is written in Rust, with a [Slint](https://slint.dev) interface. It is the window, the tray, the signaling server and the video engine at once; no .NET, no browser engine.
- **WebRTC without the weight:** [str0m](https://github.com/algesten/str0m) receives the video, Windows' Media Foundation decodes it, and the presets and reactions are drawn straight into the frame.
- **A real Windows camera:** Camber Camera is a Media Foundation virtual camera, so every app that uses Windows' camera pipeline sees it, with no driver to install.
- **A native phone app:** Kotlin and Jetpack Compose, hardware H.264, and Google's MediaPipe for hand poses.
- **Tested without a phone:** the protocol and privacy rules, a real TLS server, Media Foundation encode and decode, every reaction, the camera handoff's access rules, and a software phone that pairs, streams and is stopped.

[`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) describes the layout, [`docs/PROTOCOL.md`](docs/PROTOCOL.md) what the phone and PC say to each other, [`docs/DESIGN.md`](docs/DESIGN.md) the look, [`docs/DECISIONS.md`](docs/DECISIONS.md) the choices behind them, and [`ROADMAP.md`](ROADMAP.md) what comes next.

## Build from source

You need Rust (the version is pinned in `rust-toolchain.toml`; `rustup` installs it), and for Camber
Camera the MSVC build tools with a Windows 11 SDK, CMake and Ninja.

```powershell
cargo run --release -p camber-app
```

Camber Camera, built and tested into `native\build`:

```powershell
powershell -ExecutionPolicy Bypass -File native\build.ps1
```

The Android app, with JDK 21 and Gradle 9.3, from `mobile\android`:

```powershell
gradle :app:assembleInternal
```

To make the setup program and `SHA256SUMS.txt` in `target\dist\release`, with
[Inno Setup](https://jrsoftware.org/isinfo.php) 6.6 or later and Python:

```powershell
powershell -ExecutionPolicy Bypass -File installer\package.ps1
```

Run the tests with `cargo test --workspace`. See [CONTRIBUTING.md](CONTRIBUTING.md).

## Security

Please report vulnerabilities privately; see [SECURITY.md](SECURITY.md).

## License and credits

Copyright © 2026 SanX4. All rights reserved: the source is published to read and review, and no
open-source licence has been chosen yet. See [LICENSE](LICENSE).

Camber stands on [Slint](https://slint.dev), [str0m](https://github.com/algesten/str0m),
[rustls](https://github.com/rustls/rustls), [WebRTC](https://webrtc.org),
[MediaPipe](https://github.com/google-ai-edge/mediapipe) and the start of
[MyCam](https://github.com/whoissaaif/mycam)'s virtual camera. See [ATTRIBUTION.md](ATTRIBUTION.md).
The full licences of everything built in are in [`THIRD-PARTY-LICENSES.txt`](THIRD-PARTY-LICENSES.txt),
which comes with each download.

Teams, Zoom, Google Meet, Discord and OBS are named only to say where Camber Camera can be used. None
of their makers is connected with Camber or has endorsed it.
