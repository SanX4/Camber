//! Pixel art made at runtime: the app and tray icons, and pairing QR codes.

use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use tiny_skia::{FillRule, LineCap, Paint, PathBuilder, Pixmap, Stroke, Transform};

const MINT: (u8, u8, u8) = (0xd9, 0xee, 0xe5);
const TEAL: (u8, u8, u8) = (0x22, 0x69, 0x5d);
const LIVE: (u8, u8, u8) = (0x3d, 0xdc, 0x97);

fn paint((r, g, b): (u8, u8, u8)) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(r, g, b, 255);
    paint.anti_alias = true;
    paint
}

fn rounded_rect(size: f32, radius: f32) -> Option<tiny_skia::Path> {
    let (s, r) = (size, radius);
    let k = 0.552_284_8 * r;
    let mut b = PathBuilder::new();
    b.move_to(r, 0.0);
    b.line_to(s - r, 0.0);
    b.cubic_to(s - r + k, 0.0, s, r - k, s, r);
    b.line_to(s, s - r);
    b.cubic_to(s, s - r + k, s - r + k, s, s - r, s);
    b.line_to(r, s);
    b.cubic_to(r - k, s, 0.0, s - r + k, 0.0, s - r);
    b.line_to(0.0, r);
    b.cubic_to(0.0, r - k, r - k, 0.0, r, 0.0);
    b.close();
    b.finish()
}

/// Draws the Camber mark (open C and dot) on a 256-unit grid, scaled by `transform`.
fn mark(pixmap: &mut Pixmap, color: (u8, u8, u8), transform: Transform) {
    // The C is a 32-unit stroke on a radius-80 circle, open towards the right, with round ends.
    let mut b = PathBuilder::new();
    let steps = 96;
    for i in 0..=steps {
        let angle = (45.0 + 270.0 * i as f32 / steps as f32).to_radians();
        let (x, y) = (128.0 + 80.0 * angle.cos(), 128.0 + 80.0 * angle.sin());
        if i == 0 { b.move_to(x, y) } else { b.line_to(x, y) }
    }
    if let Some(path) = b.finish() {
        let stroke = Stroke { width: 32.0, line_cap: LineCap::Round, ..Stroke::default() };
        pixmap.stroke_path(&path, &paint(color), &stroke, transform, None);
    }
    if let Some(dot) = PathBuilder::from_circle(208.0, 128.0, 18.0) {
        pixmap.fill_path(&dot, &paint(color), FillRule::Winding, transform, None);
    }
}

/// The app icon: a teal mark on a mint tile. `live` adds a green status dot for the tray.
pub fn icon_rgba(size: u32, live: bool) -> Vec<u8> {
    let Some(mut pixmap) = Pixmap::new(size, size) else { return vec![0; (size * size * 4) as usize] };
    let s = size as f32;
    if let Some(tile) = rounded_rect(s, s * 0.225) {
        pixmap.fill_path(&tile, &paint(MINT), FillRule::Winding, Transform::identity(), None);
    }
    let scale = s / 256.0 * 0.82;
    let offset = (s - 256.0 * scale) / 2.0;
    mark(&mut pixmap, TEAL, Transform::from_row(scale, 0.0, 0.0, scale, offset, offset));
    if live {
        let r = s * 0.2;
        if let Some(ring) = PathBuilder::from_circle(s - r, s - r, r) {
            pixmap.fill_path(&ring, &paint(TEAL), FillRule::Winding, Transform::identity(), None);
        }
        if let Some(dot) = PathBuilder::from_circle(s - r, s - r, r * 0.68) {
            pixmap.fill_path(&dot, &paint(LIVE), FillRule::Winding, Transform::identity(), None);
        }
    }
    // tiny-skia stores premultiplied pixels; icons want straight alpha.
    pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect()
}

pub fn icon_image(size: u32) -> Image {
    let rgba = icon_rgba(size, false);
    let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&rgba, size, size);
    Image::from_rgba8(buffer)
}

/// A QR code with dark modules on white, four modules of quiet zone, `scale` pixels per module.
pub fn qr_image(text: &str, scale: u32) -> anyhow::Result<Image> {
    let code = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let modules = code.width() as u32;
    let quiet = 4;
    let side = (modules + quiet * 2) * scale;
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(side, side);
    let pixels = buffer.make_mut_slice();
    pixels.fill(Rgba8Pixel { r: 255, g: 255, b: 255, a: 255 });
    let dark = Rgba8Pixel { r: 0x0b, g: 0x1a, b: 0x17, a: 255 };
    for (index, color) in code.to_colors().iter().enumerate() {
        if *color != qrcode::Color::Dark {
            continue;
        }
        let (mx, my) = (index as u32 % modules + quiet, index as u32 / modules + quiet);
        for y in my * scale..(my + 1) * scale {
            let row = (y * side) as usize;
            pixels[row + (mx * scale) as usize..row + ((mx + 1) * scale) as usize].fill(dark);
        }
    }
    Ok(Image::from_rgba8(buffer))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_have_the_tile_and_the_mark() {
        let rgba = icon_rgba(64, false);
        assert_eq!(rgba.len(), 64 * 64 * 4);
        let at = |x: usize, y: usize| &rgba[(y * 64 + x) * 4..(y * 64 + x) * 4 + 4];
        assert_eq!(at(0, 0)[3], 0, "rounded corners are transparent");
        assert_eq!(&at(32, 4)[..3], &[MINT.0, MINT.1, MINT.2], "mint tile");
        assert_eq!(at(15, 32)[..3], [TEAL.0, TEAL.1, TEAL.2], "the left of the C is teal");
        assert_eq!(&at(32, 32)[..3], &[MINT.0, MINT.1, MINT.2], "the C is open in the middle");
        let live = icon_rgba(64, true);
        assert_eq!(&live[(51 * 64 + 51) * 4..(51 * 64 + 51) * 4 + 3], &[LIVE.0, LIVE.1, LIVE.2]);
    }

    #[test]
    fn qr_codes_render_square_with_a_quiet_zone() {
        let image = qr_image(r#"{"version":1,"endpoint":"https://192.168.1.81:47771"}"#, 6).unwrap();
        let size = image.size();
        assert_eq!(size.width, size.height);
        assert_eq!(size.width % 6, 0);
    }
}
