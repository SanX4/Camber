//! A small RGBA rendition of exactly what Windows apps receive, for the PC preview.

use rayon::prelude::*;

use crate::h264::Nv12Frame;

#[derive(Clone, Debug)]
pub struct PreviewImage {
    pub width: u32,
    pub height: u32,
    /// Straight RGBA, 4 bytes per pixel.
    pub rgba: Vec<u8>,
}

/// Rotates clockwise by `rotation`, mirrors when asked, and scales to fit `max_width`×`max_height`.
pub fn render(frame: &Nv12Frame, rotation: u32, mirror: bool, max_width: u32, max_height: u32) -> PreviewImage {
    let (w, h) = (frame.width as usize, frame.height as usize);
    let (dw, dh) = if rotation % 180 == 90 { (h, w) } else { (w, h) };
    let scale = (max_width as f32 / dw as f32).min(max_height as f32 / dh as f32).min(1.0);
    let (pw, ph) = (((dw as f32 * scale) as usize).max(2), ((dh as f32 * scale) as usize).max(2));
    let mut rgba = vec![255u8; pw * ph * 4];
    let (luma, chroma) = frame.data.split_at(w * h);
    rgba.par_chunks_mut(pw * 4).enumerate().for_each(|(py, row)| {
        let dy = (py * dh / ph).min(dh - 1);
        for px in 0..pw {
            let mut dx = (px * dw / pw).min(dw - 1);
            if mirror {
                dx = dw - 1 - dx;
            }
            let (sx, sy) = match rotation {
                90 => (dy, h - 1 - dx),
                180 => (w - 1 - dx, h - 1 - dy),
                270 => (w - 1 - dy, dx),
                _ => (dx, dy),
            };
            let y = f32::from(luma[sy * w + sx]) - 16.0;
            let c = (sy / 2) * w + (sx & !1);
            let u = f32::from(chroma[c]) - 128.0;
            let v = f32::from(chroma[c + 1]) - 128.0;
            let r = 1.164 * y + 1.596 * v;
            let g = 1.164 * y - 0.392 * u - 0.813 * v;
            let b = 1.164 * y + 2.017 * u;
            let out = &mut row[px * 4..px * 4 + 4];
            out[0] = r.clamp(0.0, 255.0) as u8;
            out[1] = g.clamp(0.0, 255.0) as u8;
            out[2] = b.clamp(0.0, 255.0) as u8;
        }
    });
    PreviewImage { width: pw as u32, height: ph as u32, rgba }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_scale_and_orientation() {
        let mut frame = Nv12Frame::new(64, 32);
        frame.data[..64 * 32].fill(235);
        let white = render(&frame, 0, false, 32, 32);
        assert_eq!((white.width, white.height), (32, 16));
        assert!(white.rgba[..3].iter().all(|&c| c >= 250), "limited-range white is white");

        frame.data[..64 * 32].fill(16);
        let black = render(&frame, 0, false, 64, 64);
        assert!(black.rgba[..3].iter().all(|&c| c <= 2));
        assert_eq!(black.rgba[3], 255);

        let portrait = render(&frame, 90, false, 1000, 1000);
        assert_eq!((portrait.width, portrait.height), (32, 64), "rotation swaps the shape");
    }

    #[test]
    fn mirror_flips_horizontally() {
        let mut frame = Nv12Frame::new(4, 2);
        frame.data[0] = 235;
        frame.data[4] = 235;
        let plain = render(&frame, 0, false, 4, 2);
        let mirrored = render(&frame, 0, true, 4, 2);
        assert!(plain.rgba[0] > 200 && mirrored.rgba[0] < 50);
        assert!(mirrored.rgba[3 * 4] > 200);
    }
}
