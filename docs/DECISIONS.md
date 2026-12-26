# Decisions

Why Camber is the way it is. Each entry says what was decided and why; a later entry can replace an
earlier one, and says so.

### 1. Local network only, no account and no server

Video goes straight from the phone to the PC over the home or office network. There is no Camber
server, no sign-in, and no STUN or TURN relay, even as a fallback. A camera app that never leaves
the room has nothing to leak and nothing to keep running. The cost: both devices must be on the
same network, and networks that keep devices apart (guest Wi-Fi, some VPNs) do not work.

### 2. Pair once with a QR code, then pin

The PC makes an RSA-3072 identity and shows a QR code with its address, the certificate's SHA-256
fingerprint and a one-time secret that lasts two minutes. The phone pins that certificate; the PC
keeps only a hash of the phone's token. Scanning is the trust step, so no password, no PIN to type
and no trust-on-first-use over the network.

### 3. Only the phone starts the camera

Pairing, reconnecting, settings, reactions and the PC's buttons never start capture. The phone's
**Start** is the consent, tied to the session's generation so a stale request cannot revive a
stopped session. The PC can pause, stop, and politely ask the phone to resume.

### 4. Camera only, never sound

Camber has no microphone permission and sends no audio. People keep their PC's microphone, which
the video app already handles well, and a camera app with no microphone is one less thing to trust.

### 5. Privacy cutoffs on both sides

Leaving the app or locking the phone pauses; locking Windows, signing out or sleeping stops.
Camber Camera shows black, not the last frame, one second after video stops arriving, so a stalled
connection never leaves a frozen face on a call.

### 6. A virtual camera, not a driver

Camber Camera is a Media Foundation virtual camera (Windows 11's `MFCreateVirtualCamera`), not a
kernel or DirectShow driver. It needs no signed driver, works in every app that uses Windows' camera
pipeline, and Windows' Frame Server shares it between apps. It is why Camber needs Windows 11.

### 7. The Windows app in Rust (replaces the C# app)

The first Windows app was C#/WinUI with a C++ WebRTC worker: four processes, the .NET runtime, the
Windows App SDK and libwebrtc. It was rewritten in Rust as one program: Slint for the
window, str0m for WebRTC, Media Foundation for decoding. It keeps the same wire protocol, so the
Android app did not change, and the same Setup identity, so it upgrades the C# build in place.

### 8. Slint under its Royalty-free licence

Slint draws the interface, with its own renderer and a software fallback for PCs without OpenGL.
Camber uses Slint's Royalty-free Desktop licence 2.0, which asks for the "About Slint" badge on the
About page.

### 9. H.264 only, decoded by Windows

Phones encode H.264 in hardware, and every Windows PC decodes it with Media Foundation. One codec
keeps the receiver small; ICE-lite fits a PC that only ever answers.

### 10. Effects on the PC, gestures on the phone

The picture presets and the reaction animations run on the PC, so they reach every app and cost
the phone nothing. The phone recognises hand poses with MediaPipe, because it already has the
frames, and sends only the reaction's name.

### 11. One version, in Cargo.toml

`Cargo.toml` holds the version and the Android version code. The camera DLL, Setup and the Android
build read them from there, so they cannot drift apart again (the Android app once said 0.9 while
Windows said 0.10).

### 12. No Visual C++ Redistributable

Camber.exe and Camber.Camera.dll link the C runtime in. Setup runs Camber.exe before it installs
anything, and Windows' Frame Server loads the camera, so neither may depend on a runtime that might
be missing.

### 13. Firewall rules for Private networks only

Setup allows Camber in only on networks Windows calls Private, and only from the local subnet. On a
Public network Camber says so and explains how to change it, instead of opening a port to a café.

### 14. Solid colours, no gradients

The interface, icons and logo use flat colours: midnight surfaces and one cobalt accent, with coral
kept for "live". (Replaces an earlier graphite-and-teal palette, and then a gold one.)

### 15. Android only for phones

An iPhone version was started and set aside, so that the work goes into one phone app done well.
Its stub was removed from the repository; it remains in the history.

### 16. All rights reserved, for now

No open-source licence has been chosen. The source is public to read; see [LICENSE](../LICENSE).
