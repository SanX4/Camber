# Camber: logo kit

**Mark: an open C and a dot.** The C is a lens seen edge-on, open to the right, and the dot is the
light that comes in through the opening. It reads as a C for Camber at 16 pixels, and the dot is the
same shape the tray uses, in coral, to show that the camera is live.

See `preview/kit-board.png` for everything on one sheet.

![The logo kit: horizontal and stacked logos on dark and light, the app icon from 256 to 16 px, and the colours](preview/kit-board.png)

## Files

| Folder | Contents |
|---|---|
| `svg/` | Masters (all shapes, no live text): `symbol`, `horizontal`, `stacked` and `app-icon`. |
| `png/` | The same at fixed sizes with clear backgrounds. The app icon from 16 to 1024 px. |
| `ico/` | `camber.ico` (16 to 256 px). |
| `web/` | `favicon.ico`, `favicon.svg`, touch and manifest icons, `site.webmanifest`, `head-snippet.html`. |
| `github/` | `social-preview.png` (1280 x 640), the picture shown when the repository is linked. |
| `source/` | `make_kit.py`, which draws all of this and Setup's pictures in `installer/images`. Change the numbers there, not the SVGs by hand. |
| `concepts/` | The three first ideas, in black, and `overview.html` to compare them. A, the open C, became the mark. |

The Windows app draws its own window and tray icons from the same numbers at run time
(`crates/camber-app/src/art.rs`); its `camber.ico` is written by that file's tests. The Android
launcher icon is a vector drawable in `mobile/android/app/src/main/res/drawable`.

Each logo comes in six versions:

| Name ends in | Use |
|---|---|
| `on-dark` | The main logo, on dark backgrounds |
| `on-light` | The main logo, on light backgrounds |
| `white`, `black` | One colour, for print, stamps and engraving |
| `cobalt`, `deep-cobalt` | One flat colour, cobalt on dark and deep cobalt on light |

## Colour

| Name | HEX | RGB | Use |
|---|---|---|---|
| Cobalt | `#7AA2FF` | 122 162 255 | The mark on dark backgrounds, and the apps' accent |
| Deep Cobalt | `#3F63C4` | 63 99 196 | The mark on light backgrounds |
| Midnight | `#0B0D12` | 11 13 18 | Dark backgrounds |
| Tile | `#151820` | 21 24 32 | The app icon's tile |
| Paper | `#F3F6FC` | 243 246 252 | Light backgrounds |
| Coral | `#FF7A66` | 255 122 102 | "Live" only: the tray's sharing dot. Never part of the logo. |

Solid colours only: no gradients, glows or shadows, in the logo or in the apps.

## Usage

- **Clear space:** keep empty space around the logo at least as wide as the dot (1/10 of the symbol's width).
- **Small sizes:** the mark holds down to 16 px. Under 24 px use the app icon rather than the bare symbol.
- **Which one:** the symbol for icons and square places, the horizontal logo for headers, the stacked logo for square spaces.
- **Don't:** turn the C round, close it, move the dot, stretch or outline it, or put it on a busy picture.

## The name

"Camber" is set in Inter Display Medium, tightened slightly, and saved as shapes. Inter is by The
Inter Project Authors, under the SIL Open Font License 1.1. The two font files in `source/` carry
that licence inside them.

A trademark search has not been done. Run one (WIPO, EUIPO, USPTO, app stores and a reverse image
search) before relying on the name or mark commercially.
