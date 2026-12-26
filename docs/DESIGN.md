# Design

How Camber looks and moves, on Windows and Android. The logo and its colours are in
[brand/](../brand/README.md).

## Principles

- **Calm.** Camber sits next to a meeting. It never competes with the call: no badges, no sounds,
  nothing that moves unless something changed.
- **Say what is true.** The preview shows the real picture or nothing. Numbers on the Camera page are
  measured, and a preset that fell back says so.
- **One accent.** Cobalt marks what you can act on and what is on. Coral means only one thing: the
  camera is live.
- **Solid colours.** No gradients, glows or glass, in the apps or the logo.

## Colour

| Role | Windows (`ui/theme.slint`) | Android (`CamberTheme.kt`) |
| --- | --- | --- |
| Background | `#0B0D12` | `#0B0D12` |
| Sidebar | `#0E1016` | |
| Surface, raised, highest | `#13161D`, `#191D26`, `#222733` | the same |
| Border, strong border | `#20242E`, `#2F3542` | the same |
| Text, secondary, muted | `#EEF1F6`, `#AAB2C0`, `#7C8597` | the same |
| Accent (cobalt), hover, pressed | `#7AA2FF`, `#93B4FF`, `#6890EF` | `#7AA2FF` |
| Accent fill, line | `#141C2E`, `#2A3D66` | the same |
| Text on accent | `#08101F` | `#08101F` |
| Live (coral) | `#FF7A66` | `#FF7A66` |
| Video background | `#07080B` | |

Muted text is for labels and hints, not for sentences you must read.

## Type

Segoe UI Variable on Windows and the system font on Android, so text matches the rest of the PC and
the phone and follows the user's text size. On Windows: page titles 28 px bold, section labels 11 px
in capitals, body 13 to 14 px.

## Layout

The window has a sidebar with six pages (Camera, Connect, Devices, Reactions, Settings, About) and
a content area with 36 px margins and an 880 px column. The Camera page puts the preview first,
16:9 on a video background, with the session's facts and controls below it. Settings are grouped in cards with a
label above each, and every switch has one sentence that says what it does.

The phone app is one screen: the camera picture, the connection state above it, the Start button
below, and a bottom sheet for connection options. There is no page to find your way back from.

## Motion

Short and quiet. On Windows, hovers and presses take 140 ms, switches and page changes 220 ms with
a gentle ease-out, and slower fades 380 ms; **Reduce motion** turns them all off and makes reactions
stand still. On Android, buttons and selectors move on springs, and the live state fades and scales in.

## Reactions

Reactions are drawn into the video, so they must read at 720p on a phone-sized tile in a gallery
view. They follow light physics written in closed form, so every frame is exact at any frame rate:
balloons rise and sway, confetti falls with spin and drag, fireworks burst and fade, lasers sweep.
Thumbs and hearts use the cobalt palette; nothing uses a gradient.
