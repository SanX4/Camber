# Changelog

All notable changes to Camber are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). Before 1.0, any
release may change how things work.

## [Unreleased]

## [1.0.0] - 2027-01-01

The first version 1. The same app as 0.10.0-dev.1, now numbered 1.0.0 on
Windows and Android. Setup and the phone update a 0.9 or 0.10 installation in
place and keep your pairings.

## [0.10.0-dev.1] - 2027-01-01

The Windows app, rewritten in Rust. Phones paired with 0.9 keep working, and
Setup updates a 0.9 installation in place.

### Added

- **A portable download.** `Camber-<version>-portable.zip` runs without
  installing; two scripts set up and remove Camber Camera.
- **One program instead of four.** `Camber.exe` is the window, the tray icon,
  the signaling server and the video engine, with no .NET or Windows App SDK to
  install.
- **The phone says why sharing stopped** (paused or stopped on the PC, Windows
  locked or signing out, the pairing removed, Camber closed) and reconnects on
  its own when Camber opens again.
- **A warning on the Connect page when Windows calls the network Public**, with
  how to change it.
- **A software renderer** for PCs without an OpenGL driver, such as virtual
  machines.

### Changed

- **Reactions move like the real thing.** Balloons rise and sway, confetti
  tumbles, fireworks burst and fade, lasers sweep, all drawn at full resolution
  into the video. **Reduce motion** shows them standing still.
- **A new look on both apps:** midnight surfaces and a cobalt accent, solid
  colours only, and a new icon and logo.
- **Setup installs no Visual C++ Redistributable.** Camber.exe and Camber Camera
  link the runtime in.
- **One version for every part.** The Android app now reports the same version
  as Windows; it said 0.9.0-dev.1 before.

### Fixed

- Window contents are drawn again after Windows is unlocked or woken.
- A phone's **Remove** confirmation no longer closes while the device list
  refreshes.
- A silent uninstall no longer waits forever while Camber is running.
- Updating removes the program files the 0.9 build left behind.
- Updating works while Windows still holds the camera from a Camber that just quit,
  and removes the documents that earlier 0.10 builds copied in.

### Removed

- The C# Windows app, its C++ WebRTC worker and the iPhone stub.

## [0.9.0-dev.1] - 2026-11-10

The first development build: an Android app, a C# Windows app with a C++ media
worker, Camber Camera and Setup.

[Unreleased]: https://github.com/SanX4/Camber/compare/v1.0.0...HEAD
[1.0.0]: https://github.com/SanX4/Camber/compare/v0.10.0-dev.1...v1.0.0
[0.10.0-dev.1]: https://github.com/SanX4/Camber/compare/v0.9.0-dev.1...v0.10.0-dev.1
[0.9.0-dev.1]: https://github.com/SanX4/Camber/releases/tag/v0.9.0-dev.1
