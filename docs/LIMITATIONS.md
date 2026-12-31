# Limitations

What Camber does not do yet, or does not do well. If something here matters to you, say so in an
[issue](https://github.com/SanX4/Camber/issues).

## Devices

- **Windows 11 only, 64-bit Intel or AMD.** Camber Camera uses Windows 11's virtual camera API.
  There is no Windows on Arm build.
- **Android only.** Android 10 or later, with a working camera and H.264 encoder. There is no iPhone
  app.
- **One phone at a time** per PC. Two phones as two cameras is not possible yet.

## Network

- Both devices must be on the same local network, and Windows must call it **Private**.
- Guest Wi-Fi, networks with client isolation, and some VPNs keep the phone from reaching the PC.
- There is no USB cable mode.

## Picture and sound

- **No sound.** By design: use your PC's microphone.
- **At most 1080p at 30 frames a second.** Camber lowers it by itself when the network, the phone
  or its temperature cannot keep up.
- **The phone must stay in Camber.** Android does not let a background app keep the camera; leaving
  the app pauses the video.
- No zoom, focus, exposure or torch controls yet.

## Reactions

- Hand gestures need a phone that runs Google MediaPipe; on others, use the buttons on the PC.
- One reaction at a time, at most one every four seconds.

## Release

- **Downloads are not signed yet.** Windows SmartScreen warns the first time you run Setup, and the
  Android app is signed with a development key, so it is not on Google Play and cannot be updated
  from there.
- **Not yet tested:** two Windows accounts sharing at the same time, and screen readers on every
  page.
- Camber has been tried on few phones and PCs so far. Keep your old webcam for important calls.
