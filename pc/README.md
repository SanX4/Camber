# Camber for Windows, in Rust

This folder holds the Rust rewrite of the Windows side of Camber. One process, `Camber.exe`,
replaces the earlier desktop app, tray, signaling host and media process. It stays
wire-compatible with the existing Android app and keeps using the installed Camber Camera DLL.

| Crate | What it does |
| --- | --- |
| `core` | Protocol v1 types, pairing, the session and consent state machine, adaptive quality, reaction limits and visual settings. No I/O. |
| `host` | The local TLS signaling server (port 47771), the DPAPI-protected device store, network address discovery and the `Host` API the app drives. |
| `media` | WebRTC receive (ICE-lite, H.264 only), Media Foundation decode, the Natural and Low light presets, reactions, the preview feed and the ABI 2 shared-memory handoff to the Camber Camera DLL. |
| `app` | The Slint desktop window, tray icon, single-instance and privacy-boundary handling (lock, sign-out, suspend). |

## Build and run

Rust 1.100.1 is pinned in `rust-toolchain.toml`; `rustup` installs it on first use.

```powershell
cargo build --release -p camber-app
./target/release/Camber.exe
```

Pass `--background` to start in the tray. Closing the window keeps Camber ready in the tray; **Quit
Camber** in the tray menu stops sharing and exits.

### Environment switches for development

| Variable | Effect |
| --- | --- |
| `CAMBER_PORT` | Listen on another port instead of 47771. |
| `CAMBER_DATA_DIR` | Keep pairings and settings in another folder instead of `%LOCALAPPDATA%\Camber`. |
| `CAMBER_VIRTUAL_CAMERA=0` | Do not start the Windows virtual camera. |
| `CAMBER_LOOPBACK=1` | Listen on this PC only. Phones cannot connect, and Windows shows no firewall prompt. |

To try the interface next to an installed copy of Camber without touching it:

```powershell
$env:CAMBER_PORT = '47790'; $env:CAMBER_LOOPBACK = '1'; $env:CAMBER_VIRTUAL_CAMERA = '0'
$env:CAMBER_DATA_DIR = "$env:TEMP\camber-dev"
./target/release/Camber.exe
```

## Checks

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The tests cover the protocol and policy rules, the real TLS server, Media Foundation encode and
decode, the presets' time budget, reactions, the camera handoff's ownership proof and access rules,
and an end-to-end run in which a software phone pairs, streams H.264 over WebRTC and is stopped.

## Status

- **Done and tested on this PC:** everything above, plus the desktop interface (Camera, Connect,
  Devices, Reactions, Settings and About pages, tray icon, Public-network warning).
- **Still to test with a real phone:** pairing by QR, live video into a meeting app, lens and
  quality switching, reactions and gestures, and the lock and sign-out cutoffs.
- **Not yet packaged:** `installer/Camber.iss` still ships the earlier C# build. The Rust build
  needs an installer that registers the camera DLL and adds the firewall rules for `Camber.exe`
  (TCP 47771 and UDP, Private networks, local subnet only).
- While an installed copy of Camber is running, it owns port 47771 and the virtual camera. Quit it
  before testing this build with a phone.
