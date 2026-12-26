//! Pixel art made at runtime: the app and tray icons, and pairing QR codes.

use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use tiny_skia::{FillRule, LineCap, Paint, PathBuilder, Pixmap, Stroke, Transform};

// The theme's graphite, champagne and on-air coral (see ui/theme.slint).
const TILE: (u8, u8, u8) = (0x1c, 0x1a, 0x17);
const MARK: (u8, u8, u8) = (0xd4, 0xb4, 0x83);
const LIVE: (u8, u8, u8) = (0xff, 0x7a, 0x66);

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

/// The app icon: a champagne mark on a graphite tile. `live` adds a coral status dot for the tray.
pub fn icon_rgba(size: u32, live: bool) -> Vec<u8> {
    let Some(mut pixmap) = Pixmap::new(size, size) else { return vec![0; (size * size * 4) as usize] };
    let s = size as f32;
    if let Some(tile) = rounded_rect(s, s * 0.225) {
        pixmap.fill_path(&tile, &paint(TILE), FillRule::Winding, Transform::identity(), None);
    }
    let scale = s / 256.0 * 0.82;
    let offset = (s - 256.0 * scale) / 2.0;
    mark(&mut pixmap, MARK, Transform::from_row(scale, 0.0, 0.0, scale, offset, offset));
    if live {
        let r = s * 0.2;
        if let Some(ring) = PathBuilder::from_circle(s - r, s - r, r) {
            pixmap.fill_path(&ring, &paint(TILE), FillRule::Winding, Transform::identity(), None);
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
    let dark = Rgba8Pixel { r: 0x14, g: 0x12, b: 0x10, a: 255 };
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

/// A Windows .ico holding the app icon at each of `sizes`, as 32-bit bitmaps. Only the icon
/// generator test writes one; build.rs embeds the result.
#[cfg(test)]
pub fn windows_icon(sizes: &[u32]) -> Vec<u8> {
    let images: Vec<Vec<u8>> = sizes
        .iter()
        .map(|&size| {
            let rgba = icon_rgba(size, false);
            let mut dib = Vec::new();
            // BITMAPINFOHEADER; the height counts the colour rows and the AND mask rows.
            for value in [40u32, size, size * 2] {
                dib.extend_from_slice(&value.to_le_bytes());
            }
            dib.extend_from_slice(&1u16.to_le_bytes());
            dib.extend_from_slice(&32u16.to_le_bytes());
            dib.extend_from_slice(&[0; 24]);
            for y in (0..size).rev() {
                for x in 0..size {
                    let i = ((y * size + x) * 4) as usize;
                    dib.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
                }
            }
            // An all-clear AND mask: the alpha channel decides transparency.
            let mask_row = (size.div_ceil(32) * 4) as usize;
            dib.extend(std::iter::repeat_n(0u8, mask_row * size as usize));
            dib
        })
        .collect();
    let mut ico = Vec::new();
    ico.extend_from_slice(&[0, 0, 1, 0]);
    ico.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (&size, image) in sizes.iter().zip(&images) {
        let side = if size >= 256 { 0 } else { size as u8 };
        ico.extend_from_slice(&[side, side, 0, 0]);
        ico.extend_from_slice(&1u16.to_le_bytes());
        ico.extend_from_slice(&32u16.to_le_bytes());
        ico.extend_from_slice(&(image.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += image.len() as u32;
    }
    for image in images {
        ico.extend_from_slice(&image);
    }
    ico
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regenerates assets/camber.ico, which build.rs embeds in Camber.exe:
    /// `cargo test -p camber-app -- --ignored write_windows_icon`
    #[test]
    #[ignore]
    fn write_windows_icon() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/camber.ico");
        std::fs::create_dir_all(concat!(env!("CARGO_MANIFEST_DIR"), "/assets")).unwrap();
        std::fs::write(path, windows_icon(&[16, 20, 24, 32, 40, 48, 64, 256])).unwrap();
    }

    #[test]
    fn the_windows_icon_lists_every_size() {
        let ico = windows_icon(&[16, 256]);
        assert_eq!(&ico[..6], &[0, 0, 1, 0, 2, 0]);
        assert_eq!((ico[6], ico[22]), (16, 0), "256 is written as 0");
        let first = u32::from_le_bytes(ico[18..22].try_into().unwrap()) as usize;
        assert_eq!(first, 6 + 32);
        assert_eq!(u32::from_le_bytes(ico[first + 4..first + 8].try_into().unwrap()), 16);
    }

    #[test]
    fn icons_have_the_tile_and_the_mark() {
        let rgba = icon_rgba(64, false);
        assert_eq!(rgba.len(), 64 * 64 * 4);
        let at = |x: usize, y: usize| &rgba[(y * 64 + x) * 4..(y * 64 + x) * 4 + 4];
        assert_eq!(at(0, 0)[3], 0, "rounded corners are transparent");
        assert_eq!(&at(32, 4)[..3], &[TILE.0, TILE.1, TILE.2], "graphite tile");
        assert_eq!(at(15, 32)[..3], [MARK.0, MARK.1, MARK.2], "the left of the C is champagne");
        assert_eq!(&at(32, 32)[..3], &[TILE.0, TILE.1, TILE.2], "the C is open in the middle");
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
