"""Draws Camber's logo kit: SVG masters, PNGs, icons, web icons, the GitHub preview and Setup's pictures.

Usage: python brand/source/make_kit.py [path to msedge.exe]
Needs Python with fontTools (pip install fonttools), Node 22 or newer and Microsoft Edge, which turns
the SVGs and pages into PNGs. Writes into brand/ and installer/images/. Change the numbers here,
not the files it writes. Solid colours only: no gradients, no shadows.
"""
import json
import pathlib
import shutil
import struct
import subprocess
import sys
import tempfile

from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parents[1]
BRAND = ROOT / 'brand'
EDGE = sys.argv[1] if len(sys.argv) > 1 else r'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe'

# The palette, shared with the apps (crates/camber-app/ui/theme.slint, the Android CamberTheme.kt).
MIDNIGHT = '#0B0D12'   # dark backgrounds
TILE = '#151820'       # the app icon's tile
COBALT = '#7AA2FF'     # the mark on dark
DEEP = '#3F63C4'       # the mark on light
PAPER = '#F3F6FC'      # light backgrounds
TEXT_DARK = '#EEF1F6'  # the name on dark
TEXT_LIGHT = '#0B0D12' # the name on light
SECONDARY = '#AAB2C0'
MUTED = '#7C8597'
CORAL = '#FF7A66'      # "live": the tray's sharing dot, never part of the logo

# ------------------------------------------------------------------ the mark
# An open C and a dot, on a 256 grid: the lens and the light it lets in. The C is a 32-unit stroke on
# a radius-80 circle, open to the right from 45 to 315 degrees, with round ends; the dot sits in the
# opening. crates/camber-app/src/art.rs draws the same shape for the app and tray icons.
ARC = 'M184.57 184.57A80 80 0 1 1 184.57 71.43'
DOT = (208, 128, 18)
# The mark's visible extent on that grid: the C's outer edge, and the dot's right edge.
MARK_BOX = (32, 32, 226, 224)


def mark(color):
    x, y, r = DOT
    return (f'<path d="{ARC}" fill="none" stroke="{color}" stroke-width="32" stroke-linecap="round"/>'
            f'<circle cx="{x}" cy="{y}" r="{r}" fill="{color}"/>')


def svg(width, height, body, view=None):
    view = view or f'0 0 {width:g} {height:g}'
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{view}" width="{width:g}" height="{height:g}">'
            f'<title>Camber</title>{body}</svg>\n')


def app_icon(bleed=False):
    """The tile and the mark, as Windows and Android show it. bleed fills the square (iOS rounds it)."""
    tile = (f'<rect width="256" height="256" fill="{TILE}"/>' if bleed
            else f'<rect width="256" height="256" rx="57.6" fill="{TILE}"/>')
    return svg(256, 256, tile + f'<g transform="translate(23.04 23.04) scale(0.82)">{mark(COBALT)}</g>')


# ------------------------------------------------------------------ the name
# "Camber" in Inter Display Medium (SIL Open Font License 1.1), turned into shapes, slightly tightened.
FONT = TTFont(HERE / 'InterDisplay-Medium.ttf')
UPM = FONT['head'].unitsPerEm
CAP = FONT['OS/2'].sCapHeight
TRACKING = -0.012


def name_shapes(size, x, baseline):
    """The name's outline as one SVG path, `size` units to the em, starting at x on `baseline`.
    Returns (path, width)."""
    glyphs, cmap, hmtx = FONT.getGlyphSet(), FONT.getBestCmap(), FONT['hmtx']
    scale = size / UPM
    pen = SVGPathPen(glyphs)
    cursor = 0.0
    names = [cmap[ord(c)] for c in 'Camber']
    for i, glyph in enumerate(names):
        glyphs[glyph].draw(TransformPen(pen, (scale, 0, 0, -scale, x + cursor, baseline)))
        cursor += hmtx[glyph][0] * scale
        if i < len(names) - 1:
            cursor += TRACKING * size
    return pen.getCommands(), cursor


# The lockups. The name's capitals are 62 % as tall as the mark, and centred on it.
MARK_H = MARK_BOX[3] - MARK_BOX[1]
NAME_SIZE = MARK_H * 0.62 * UPM / CAP
GAP = 46


def horizontal(mark_color, name_color):
    path, width = name_shapes(NAME_SIZE, MARK_BOX[2] + GAP, 128 + CAP * NAME_SIZE / UPM / 2)
    right = MARK_BOX[2] + GAP + width
    w, h = right - MARK_BOX[0], MARK_H
    body = mark(mark_color) + f'<path d="{path}" fill="{name_color}"/>'
    return svg(w, h, body, view=f'{MARK_BOX[0]} {MARK_BOX[1]} {w:.2f} {h}'), w / h


def stacked(mark_color, name_color):
    size = NAME_SIZE * 0.9
    cap = CAP * size / UPM
    _, width = name_shapes(size, 0, 0)
    mark_w = MARK_BOX[2] - MARK_BOX[0]
    w = max(width, mark_w)
    # The mark centred above the name, which starts 40 units below it.
    mark_x = (w - mark_w) / 2 - MARK_BOX[0]
    top = MARK_H + 40
    path, _ = name_shapes(size, (w - width) / 2, top + cap)
    h = top + cap
    body = (f'<g transform="translate({mark_x:.2f} {-MARK_BOX[1]})">{mark(mark_color)}</g>'
            f'<path d="{path}" fill="{name_color}"/>')
    return svg(w, h, body, view=f'0 0 {w:.2f} {h:.2f}'), w / h


VERSIONS = {  # name ending: (mark colour, name colour)
    'on-dark': (COBALT, TEXT_DARK),
    'on-light': (DEEP, TEXT_LIGHT),
    'white': ('#FFFFFF', '#FFFFFF'),
    'black': ('#000000', '#000000'),
    'cobalt': (COBALT, COBALT),
    'deep-cobalt': (DEEP, DEEP),
}
ICON_SIZES = [16, 24, 32, 48, 64, 128, 256, 512, 1024]
# Inno Setup picks the picture closest to the screen's scaling (100 % to 250 %).
SIDE_SIZES = [(202, 386), (269, 515), (336, 643), (430, 824), (534, 1022)]
SMALL_SIZES = [58, 77, 97, 124, 159]


def write(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding='utf-8', newline='\n')


def ico(pngs, path):
    """A Windows icon holding the given PNG images (Windows Vista and later read PNG entries)."""
    data = [p.read_bytes() for p in pngs]
    header = struct.pack('<HHH', 0, 1, len(data))
    offset = 6 + 16 * len(data)
    entries = b''
    for blob in data:
        w, h = struct.unpack('>II', blob[16:24])
        entries += struct.pack('<BBBBHHII', w % 256, h % 256, 0, 0, 1, 32, len(blob), offset)
        offset += len(blob)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(header + entries + b''.join(data))


FONT_FACE = ("@font-face{font-family:Inter;src:url('%s') format('truetype');font-weight:500}"
             "@font-face{font-family:InterDisplay;src:url('%s') format('truetype');font-weight:500}"
             % ((HERE / 'Inter-Medium.ttf').as_uri(), (HERE / 'InterDisplay-Medium.ttf').as_uri()))


def page(width, height, body, background='transparent', style=''):
    return (f'<!doctype html><meta charset="utf-8"><style>{FONT_FACE}'
            f'html,body{{margin:0;width:{width}px;height:{height}px;overflow:hidden;background:{background}}}'
            f'body{{font-family:Inter,sans-serif;-webkit-font-smoothing:antialiased}}{style}</style>{body}')


def main():
    work = pathlib.Path(tempfile.mkdtemp(prefix='camber-kit-'))
    jobs = []

    def render(name, width, height, html, out):
        src = work / f'{name}.html'
        src.write_text(html, encoding='utf-8')
        out.parent.mkdir(parents=True, exist_ok=True)
        jobs.append({'src': src.as_uri(), 'w': width, 'h': height, 'out': str(out)})

    def render_svg(svg_path, width, height, out):
        img = f'<img src="{svg_path.as_uri()}" style="display:block;width:{width}px;height:{height}px">'
        render(out.stem + f'-{width}', width, height, page(width, height, img), out)

    # SVG masters.
    svg_dir = BRAND / 'svg'
    if svg_dir.exists():
        shutil.rmtree(svg_dir)
    write(svg_dir / 'camber-app-icon.svg', app_icon())
    ratios = {}
    for version, (mark_color, name_color) in VERSIONS.items():
        box = MARK_BOX
        write(svg_dir / f'camber-symbol-{version}.svg',
              svg(box[2] - box[0], box[3] - box[1], mark(mark_color),
                  view=f'{box[0]} {box[1]} {box[2] - box[0]} {box[3] - box[1]}'))
        for kind, draw in (('horizontal', horizontal), ('stacked', stacked)):
            text, ratio = draw(mark_color, name_color)
            ratios[kind] = ratio
            write(svg_dir / f'camber-{kind}-{version}.svg', text)

    # PNGs at fixed sizes, with clear backgrounds.
    png = BRAND / 'png'
    if png.exists():
        shutil.rmtree(png)
    for size in ICON_SIZES:
        render_svg(svg_dir / 'camber-app-icon.svg', size, size, png / f'camber-app-icon-{size}.png')
    symbol_ratio = (MARK_BOX[2] - MARK_BOX[0]) / (MARK_BOX[3] - MARK_BOX[1])
    for version in VERSIONS:
        render_svg(svg_dir / f'camber-symbol-{version}.svg', round(512 * symbol_ratio), 512,
                   png / f'camber-symbol-{version}-512.png')
        render_svg(svg_dir / f'camber-horizontal-{version}.svg', 1600, round(1600 / ratios['horizontal']),
                   png / f'camber-horizontal-{version}-1600.png')
        render_svg(svg_dir / f'camber-stacked-{version}.svg', 720, round(720 / ratios['stacked']),
                   png / f'camber-stacked-{version}-720.png')

    # The web icons.
    web = BRAND / 'web'
    write(web / 'favicon.svg', app_icon())
    write(web / 'camber-app-icon-bleed.svg', app_icon(bleed=True))
    render_svg(web / 'camber-app-icon-bleed.svg', 180, 180, web / 'apple-touch-icon.png')
    for size in (192, 512):
        render_svg(svg_dir / 'camber-app-icon.svg', size, size, web / f'icon-{size}.png')
    for size in (16, 32, 48):
        render_svg(svg_dir / 'camber-app-icon.svg', size, size, work / f'favicon-{size}.png')
    write(web / 'site.webmanifest', json.dumps({
        'name': 'Camber', 'short_name': 'Camber',
        'icons': [{'src': f'icon-{s}.png', 'sizes': f'{s}x{s}', 'type': 'image/png'} for s in (192, 512)],
        'theme_color': MIDNIGHT, 'background_color': MIDNIGHT}, indent=2) + '\n')
    write(web / 'head-snippet.html', '\n'.join([
        '<link rel="icon" href="/favicon.ico" sizes="any">',
        '<link rel="icon" href="/favicon.svg" type="image/svg+xml">',
        '<link rel="apple-touch-icon" href="/apple-touch-icon.png">',
        '<link rel="manifest" href="/site.webmanifest">',
        f'<meta name="theme-color" content="{MIDNIGHT}">', '']))

    # The picture GitHub shows when the repository is linked.
    icon = (svg_dir / 'camber-app-icon.svg').as_uri()
    render('social', 1280, 640, page(1280, 640, f'''
<div class="card"><img src="{icon}" width="168" height="168">
<div><h1>Camber</h1><p class="tag">Your phone. A better camera.</p>
<p class="what">Your Android phone as the webcam on your Windows PC.<br>Over your own Wi-Fi. No account, no cloud.</p></div></div>''',
        MIDNIGHT, '''.card{position:absolute;inset:0;display:flex;align-items:center;gap:64px;padding:0 112px}
h1{margin:0;font-family:InterDisplay;font-weight:500;font-size:112px;letter-spacing:-0.012em;color:%s;line-height:1}
.tag{margin:18px 0 0;font-size:40px;color:%s}.what{margin:34px 0 0;font-size:25px;line-height:1.5;color:%s}'''
        % (TEXT_DARK, COBALT, SECONDARY)), BRAND / 'github/social-preview.png')

    # Setup's pictures: the side panel of the first and last pages, and the corner icon.
    images = ROOT / 'installer/images'
    if images.exists():
        shutil.rmtree(images)
    stacked_svg = (svg_dir / 'camber-stacked-on-dark.svg').as_uri()
    for w, h in SIDE_SIZES:
        mark_w = w * 0.56
        render(f'side-{w}', w, h, page(w, h, f'''
<img src="{stacked_svg}" style="position:absolute;left:{(w - mark_w) / 2:.1f}px;top:{h * 0.34:.1f}px;width:{mark_w:.1f}px">
<p style="position:absolute;left:0;right:0;bottom:{h * 0.07:.1f}px;margin:0;text-align:center;font-size:{w * 0.058:.1f}px;color:{MUTED}">Your phone. A better camera.</p>''',
            MIDNIGHT), images / f'wizard-{w}.png')
    for size in SMALL_SIZES:
        render_svg(svg_dir / 'camber-app-icon.svg', size, size, images / f'wizard-small-{size}.png')

    # One sheet with everything, for the kit's README.
    def lockup(name, height):
        return f'<img src="{(svg_dir / name).as_uri()}" style="height:{height}px">'
    sizes = ''.join(f'<img src="{icon}" width="{s}" height="{s}">' for s in (256, 128, 64, 48, 32, 24, 16))
    swatch = ''.join(f'<div class="sw"><i style="background:{c}"></i><b>{n}</b><span>{c}</span></div>'
                     for n, c in (('Cobalt', COBALT), ('Deep cobalt', DEEP), ('Midnight', MIDNIGHT),
                                  ('Tile', TILE), ('Paper', PAPER), ('Coral (live only)', CORAL)))
    render('board', 1600, 1336, page(1600, 1336, f'''
<div class="half dark">{lockup('camber-horizontal-on-dark.svg', 120)}{lockup('camber-stacked-on-dark.svg', 190)}</div>
<div class="half light">{lockup('camber-horizontal-on-light.svg', 120)}{lockup('camber-stacked-on-light.svg', 190)}</div>
<div class="row sizes">{sizes}</div><div class="row">{swatch}</div>''', '#FFFFFF', f'''
.half{{display:flex;align-items:center;justify-content:space-around;height:400px}}
.dark{{background:{MIDNIGHT}}}.light{{background:{PAPER}}}
.row{{display:flex;align-items:flex-end;justify-content:center;gap:40px;padding:36px 0;background:#E9EDF5}}
.sizes{{background:{MIDNIGHT}}}
.sw{{display:flex;flex-direction:column;gap:6px;font-size:18px;color:#1A1E27;width:190px}}
.sw i{{display:block;height:64px;border-radius:12px;border:1px solid #0001}}.sw span{{color:#5B6474;font-size:16px}}'''),
        BRAND / 'preview/kit-board.png')

    jobs_file = work / 'jobs.json'
    jobs_file.write_text(json.dumps(jobs), encoding='utf-8')
    subprocess.run(['node', str(HERE / 'render.mjs'), str(jobs_file), EDGE], check=True)

    ico([work / f'favicon-{s}.png' for s in (16, 32, 48)], web / 'favicon.ico')
    ico([png / f'camber-app-icon-{s}.png' for s in (16, 24, 32, 48, 64, 128, 256)], BRAND / 'ico/camber.ico')
    shutil.rmtree(work, ignore_errors=True)
    print(f'Wrote {len(jobs)} pictures, the SVG masters and two icons.')


if __name__ == '__main__':
    main()
