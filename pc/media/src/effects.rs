//! Reaction overlays drawn into the outgoing video. Scenes are pure functions of time (no
//! simulation state), drawn upright in the viewer's orientation and blended into NV12.

use std::f32::consts::PI;

use camber_core::ReactionKind;
use tiny_skia::{FillRule, LineCap, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};

use crate::h264::Nv12Frame;

pub const DURATION_SECS: f32 = 4.0;

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn fract(x: f32) -> f32 {
    x - x.floor()
}

fn noise(mut i: u32) -> f32 {
    i ^= i >> 16;
    i = i.wrapping_mul(0x7feb_352d);
    i ^= i >> 15;
    i = i.wrapping_mul(0x846c_a68b);
    i ^= i >> 16;
    (i & 0xff_ffff) as f32 / 16_777_216.0
}

fn random(i: i32) -> f32 {
    noise(i as u32 ^ 0x9e37_79b9)
}

const PALETTE: [u32; 6] = [0xff6b8a, 0x6ac4ff, 0xffd66b, 0x95e6c1, 0xb79cfa, 0xffa775];

struct Canvas<'a> {
    pixmap: &'a mut Pixmap,
    w: f32,
    h: f32,
    u: f32,
}

impl Canvas<'_> {
    fn paint(rgb: u32, opacity: f32) -> Paint<'static> {
        let mut paint = Paint::default();
        paint.set_color_rgba8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, (opacity.clamp(0.0, 1.0) * 255.0) as u8);
        paint.anti_alias = true;
        paint
    }

    fn fill(&mut self, path: &tiny_skia::Path, rgb: u32, opacity: f32, transform: Transform) {
        if opacity > 0.004 {
            self.pixmap.fill_path(path, &Self::paint(rgb, opacity), FillRule::Winding, transform, None);
        }
    }

    fn ellipse(&mut self, x: f32, y: f32, width: f32, height: f32, rgb: u32, opacity: f32) {
        if let Some(rect) = Rect::from_xywh(x - width / 2.0, y - height / 2.0, width, height)
            && let Some(path) = PathBuilder::from_oval(rect)
        {
            self.fill(&path, rgb, opacity, Transform::identity());
        }
    }

    /// A soft glow built from stacked translucent ellipses.
    fn glow(&mut self, x: f32, y: f32, width: f32, height: f32, rgb: u32, opacity: f32) {
        for layer in 0..5 {
            let scale = 1.0 - layer as f32 * 0.18;
            self.ellipse(x, y, width * scale, height * scale, rgb, opacity * 0.28);
        }
    }

    #[allow(clippy::too_many_arguments)] // geometry plus paint, kept flat for the hot drawing loop
    fn line(&mut self, x: f32, y: f32, x2: f32, y2: f32, width: f32, rgb: u32, opacity: f32) {
        if opacity <= 0.004 {
            return;
        }
        let mut builder = PathBuilder::new();
        builder.move_to(x, y);
        builder.line_to(x2, y2);
        let Some(path) = builder.finish() else { return };
        let stroke = Stroke { width: width.max(0.5), line_cap: LineCap::Round, ..Stroke::default() };
        self.pixmap.stroke_path(&path, &Self::paint(rgb, opacity), &stroke, Transform::identity(), None);
    }

    fn heart(&mut self, x: f32, y: f32, size: f32, opacity: f32) {
        let mut b = PathBuilder::new();
        b.move_to(x, y + size * 0.85);
        b.cubic_to(x - size * 1.1, y + size * 0.1, x - size * 0.65, y - size * 0.65, x, y - size * 0.15);
        b.cubic_to(x + size * 0.65, y - size * 0.65, x + size * 1.1, y + size * 0.1, x, y + size * 0.85);
        b.close();
        if let Some(path) = b.finish() {
            self.fill(&path, 0xfa557e, opacity, Transform::identity());
        }
        let mut shine = PathBuilder::new();
        shine.move_to(x - size * 0.42, y + size * 0.03);
        shine.cubic_to(x - size * 0.5, y - size * 0.17, x - size * 0.25, y - size * 0.28, x - size * 0.1, y - size * 0.16);
        if let Some(path) = shine.finish() {
            let stroke = Stroke { width: size * 0.07, line_cap: LineCap::Round, ..Stroke::default() };
            self.pixmap.stroke_path(&path, &Self::paint(0xffe0eb, opacity * 0.5), &stroke, Transform::identity(), None);
        }
    }

    fn thumb(&mut self, x: f32, y: f32, size: f32, down: bool, opacity: f32) {
        let transform = Transform::from_translate(x, y).pre_rotate(if down { 180.0 } else { 0.0 });
        if let Some(path) = PathBuilder::from_circle(3.0, 5.0, size) {
            self.fill(&path, 0x000000, opacity * 0.22, transform);
        }
        if let Some(path) = PathBuilder::from_circle(0.0, 0.0, size) {
            self.fill(&path, 0x2f7cf6, opacity, transform);
        }
        const HAND: [(f32, f32); 13] = [
            (-0.5, 0.05),
            (-0.25, 0.05),
            (-0.05, -0.38),
            (-0.04, -0.68),
            (0.12, -0.68),
            (0.23, -0.45),
            (0.18, -0.16),
            (0.55, -0.16),
            (0.68, -0.02),
            (0.48, 0.57),
            (-0.25, 0.57),
            (-0.25, 0.43),
            (-0.5, 0.43),
        ];
        let mut b = PathBuilder::new();
        b.move_to(HAND[0].0 * size, HAND[0].1 * size);
        for &(px, py) in &HAND[1..] {
            b.line_to(px * size, py * size);
        }
        b.close();
        if let Some(path) = b.finish() {
            self.fill(&path, 0xffffff, opacity, transform);
        }
    }

    #[allow(clippy::too_many_arguments)] // geometry plus paint, kept flat for the hot drawing loop
    fn rect(&mut self, x: f32, y: f32, width: f32, height: f32, degrees: f32, rgb: u32, opacity: f32) {
        if let Some(rect) = Rect::from_xywh(-width / 2.0, -height / 2.0, width, height) {
            let path = PathBuilder::from_rect(rect);
            self.fill(&path, rgb, opacity, Transform::from_translate(x, y).pre_rotate(degrees));
        }
    }
}

fn draw(canvas: &mut Canvas, kind: ReactionKind, t: f32, motion: f32) {
    let (w, h, u) = (canvas.w, canvas.h, canvas.u);
    let fade = (t / 0.18).min((DURATION_SECS - t) / 0.65).clamp(0.0, 1.0);
    match kind {
        ReactionKind::ThumbsUp | ReactionKind::ThumbsDown => {
            let grow = 1.0 - (1.0 - (t / 0.4).min(1.0)).powi(3);
            canvas.thumb(w * 0.8, h * 0.35, u * 0.14 * grow, kind == ReactionKind::ThumbsDown, fade * 0.92);
        }
        ReactionKind::Hearts => {
            for i in 0..12 {
                let p = (motion * 0.24 + random(i)) % 1.2;
                let x = w * (0.08 + 0.84 * random(i + 30)) + (motion * 1.4 + i as f32).sin() * u * 0.025;
                canvas.heart(x, h * (1.14 - p), u * (0.035 + 0.045 * random(i + 50)), fade * 0.92);
            }
        }
        ReactionKind::Balloons => {
            for i in 0..8 {
                let p = motion * 0.32 - random(i) * 0.35;
                let x = w * (0.06 + 0.88 * random(i + 10)) + (motion + i as f32).sin() * u * 0.025;
                let y = h * (1.25 - p);
                let r = u * (0.055 + 0.03 * random(i + 40));
                let mut string = PathBuilder::new();
                string.move_to(x, y + r * 1.2);
                string.cubic_to(x + r * 0.4, y + r * 2.0, x - r * 0.3, y + r * 2.5, x, y + r * 3.4);
                if let Some(path) = string.finish() {
                    let stroke = Stroke { width: (u * 0.003).max(1.0), ..Stroke::default() };
                    canvas.pixmap.stroke_path(&path, &Canvas::paint(0xe7edf4, fade * 0.5), &stroke, Transform::identity(), None);
                }
                canvas.ellipse(x, y, r * 2.0, r * 2.4, PALETTE[i as usize % 6], fade * 0.92);
                canvas.ellipse(x - r * 0.32, y - r * 0.47, r * 0.32, r * 0.55, 0xffffff, fade * 0.33);
            }
        }
        ReactionKind::Confetti => {
            for i in 0..100 {
                let p = (motion * 0.31 + random(i + 30)) % 1.3;
                let x = w * random(i + 200) + (motion * 2.0 + i as f32).sin() * u * 0.06;
                let y = h * (p - 0.15);
                canvas.rect(x, y, u * 0.018, u * 0.009, motion * 100.0 + i as f32 * 37.0, PALETTE[i as usize % 6], fade * 0.95);
            }
        }
        ReactionKind::Fireworks => {
            for burst in 0..5 {
                let age = motion - burst as f32 * 0.52 - 0.2;
                if !(0.0..=1.8).contains(&age) {
                    continue;
                }
                let x = w * (0.15 + 0.7 * random(burst + 20));
                let y = h * (0.12 + 0.4 * random(burst + 80));
                let radius = u * 0.38 * (1.0 - (-age * 2.0).exp());
                let alpha = fade * (1.0 - age / 1.8);
                let color = PALETTE[burst as usize % 6];
                for i in 0..32 {
                    let angle = i as f32 * 2.0 * PI / 32.0;
                    let sx = x + angle.cos() * radius;
                    let sy = y + angle.sin() * radius + age * age * u * 0.07;
                    let tail = radius * 0.82;
                    let tx = x + angle.cos() * tail;
                    let ty = y + angle.sin() * tail + age * age * u * 0.07;
                    canvas.line(tx, ty, sx, sy, u * 0.016, color, alpha * 0.2);
                    canvas.line(tx, ty, sx, sy, (u * 0.003).max(1.0), color, alpha);
                }
            }
        }
        ReactionKind::Lasers => lasers(canvas, t, motion),
        ReactionKind::Rain => rain(canvas, t, motion),
    }
}

fn envelope(t: f32) -> f32 {
    smooth(t / 0.38) * smooth((DURATION_SECS - t) / 0.75)
}

fn lasers(c: &mut Canvas, t: f32, motion: f32) {
    let (w, h, u, fade) = (c.w, c.h, c.u, envelope(t));
    const COLORS: [u32; 5] = [0x43bbff, 0x617dff, 0x9676ff, 0xe782ff, 0x5bddff];
    for side in 0..2 {
        let x = w * if side == 1 { 0.88 } else { 0.12 };
        c.glow(x, h * 0.91, u * 0.85, u * 0.65, if side == 1 { 0xa879ff } else { 0x439cff }, fade * 0.14);
        c.glow(x, h * 0.96, u * 0.35, u * 0.19, 0x91caff, fade * 0.24);
    }
    for side in 0..2 {
        for i in 0..5 {
            let phase = i as f32 * 0.63 + side as f32 * 1.8;
            let ax = w * if side == 1 { 0.88 } else { 0.12 } + (motion * 0.65 + side as f32).sin() * u * 0.018;
            let ay = h * 0.97;
            let endpoint = |time: f32| w * (0.12 + 0.76 * i as f32 / 4.0) + (time * 0.8 + phase).sin() * w * 0.16;
            let reveal = smooth((t - 0.05 - i as f32 * 0.025) / 0.55);
            let bx = ax + (endpoint(motion) - ax) * reveal;
            let by = ay + (-h * 0.12 - ay) * reveal;
            let breath = 0.88 + 0.12 * (motion * 1.7 + phase).sin();
            let color = COLORS[(i + side) % 5];
            let previous = endpoint(motion - 0.045);
            c.line(ax, ay, ax + (previous - ax) * reveal, by, u * 0.08, color, fade * 0.09 * breath);
            c.line(ax, ay, bx, by, u * 0.07, color, fade * 0.24 * breath);
            c.line(ax, ay, bx, by, (u * 0.017).max(2.2), color, fade * 0.6 * breath);
            c.line(ax, ay, bx, by, (u * 0.006).max(1.4), 0xe4f3ff, fade * 0.88 * breath);
            for p in 0..2 {
                let travel = fract(motion * (0.26 + i as f32 * 0.018) + p as f32 * 0.5 + noise(i as u32 + side as u32 * 20));
                let light = (PI * travel).sin() * 0.48;
                c.glow(ax + (bx - ax) * travel, ay + (by - ay) * travel, u * 0.034, u * 0.034, color, fade * light);
            }
        }
    }
}

fn rain(c: &mut Canvas, t: f32, motion: f32) {
    let (w, h, u, fade) = (c.w, c.h, c.u, envelope(t));
    for i in 0..12u32 {
        let depth = noise(i + 500);
        c.glow(
            w * (-0.08 + 1.16 * i as f32 / 11.0) + (motion * 0.22 + i as f32).sin() * u * 0.025,
            -h * 0.015 + u * 0.028 * (i as f32 * 1.7).sin(),
            u * (0.43 + depth * 0.3),
            u * (0.2 + depth * 0.12),
            if i % 2 == 1 { 0x52677f } else { 0x9baec3 },
            fade * (0.2 + depth * 0.12),
        );
    }
    let wind = -0.105 + 0.028 * (motion * 0.8).sin();
    for layer in 0..3u32 {
        let count = [64, 48, 24][layer as usize];
        for i in 0..count {
            let id = i + layer * 170;
            let depth = (layer as f32 + noise(id + 71)) / 3.0;
            let speed = 0.48 + depth * 0.72 + noise(id + 290) * 0.18;
            let y = h * (-0.14 + 1.3 * fract(noise(id + 130) + motion * speed));
            let x = w * (-0.18 + 1.36 * noise(id + 20)) + wind * y + u * 0.015 * (motion * 0.8 + noise(id + 42) * std::f32::consts::TAU).sin();
            let length = u * (0.015 + depth * 0.055);
            let width = (u * (0.003 + depth * 0.006)).max(1.0);
            let a = 0.18 + depth * 0.43;
            c.line(x - wind * length, y - length, x, y, width * 2.6, 0x8cbbdd, fade * a * 0.18);
            c.line(x - wind * length, y - length, x, y, width, if layer == 2 { 0xd1e9fa } else { 0x91b7d5 }, fade * a);
        }
    }
}

/// Plays one reaction at a time over the outgoing video.
pub struct Reactions {
    active: Option<(ReactionKind, u64)>,
    enabled: bool,
    reduced_motion: bool,
    canvas: Option<Pixmap>,
}

impl Default for Reactions {
    fn default() -> Self {
        Self { active: None, enabled: true, reduced_motion: false, canvas: None }
    }
}

impl Reactions {
    pub fn settings(&mut self, enabled: bool, reduced_motion: bool) {
        self.enabled = enabled;
        self.reduced_motion = reduced_motion;
        if !enabled {
            self.active = None;
        }
    }

    pub fn clear(&mut self) {
        self.active = None;
    }

    pub fn trigger(&mut self, kind: ReactionKind, now_ms: u64) -> bool {
        if !self.enabled {
            return false;
        }
        self.active = Some((kind, now_ms));
        true
    }

    pub fn is_active(&self, now_ms: u64) -> bool {
        self.active.is_some_and(|(_, start)| (now_ms.saturating_sub(start) as f32) / 1000.0 < DURATION_SECS)
    }

    /// Draws the active reaction into `frame`. `rotation` (clockwise) and `mirror` describe how
    /// the camera presents the frame, so effects stay upright for the people watching.
    pub fn render(&mut self, frame: &mut Nv12Frame, rotation: u32, mirror: bool, now_ms: u64) {
        let Some((kind, start)) = self.active else { return };
        let t = now_ms.saturating_sub(start) as f32 / 1000.0;
        if t >= DURATION_SECS {
            self.active = None;
            return;
        }
        let (w, h) = (frame.width, frame.height);
        let (dw, dh) = if rotation % 180 == 90 { (h, w) } else { (w, h) };
        let (cw, ch) = (dw / 2, dh / 2);
        let pixmap = match &mut self.canvas {
            Some(p) if p.width() == cw && p.height() == ch => p,
            slot => slot.insert(match Pixmap::new(cw, ch) {
                Some(p) => p,
                None => return,
            }),
        };
        pixmap.fill(tiny_skia::Color::TRANSPARENT);
        // Reduced motion freezes the scene at a calm moment and only fades it in and out.
        let motion = if self.reduced_motion { 1.1 } else { t };
        let mut canvas = Canvas { w: cw as f32, h: ch as f32, u: cw.min(ch) as f32, pixmap };
        draw(&mut canvas, kind, t, motion);
        composite(pixmap, frame, rotation, mirror);
    }
}

/// BT.601 limited-range conversion of a premultiplied overlay pixel.
fn yuv(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    (16.0 + 0.2568 * r + 0.5041 * g + 0.0979 * b, 128.0 - 0.1482 * r - 0.2910 * g + 0.4392 * b, 128.0 + 0.4392 * r - 0.3678 * g - 0.0714 * b)
}

/// Blends a half-resolution, display-oriented overlay into the source-oriented NV12 frame.
pub fn composite(overlay: &Pixmap, frame: &mut Nv12Frame, rotation: u32, mirror: bool) {
    let (w, h) = (frame.width as usize, frame.height as usize);
    let (cw, ch) = (overlay.width() as usize, overlay.height() as usize);
    let (sw, sh) = (w / 2, h / 2);
    let (luma, chroma) = frame.data.split_at_mut(w * h);
    for (index, pixel) in overlay.pixels().iter().enumerate() {
        let a = pixel.alpha();
        if a == 0 {
            continue;
        }
        let (mut ox, oy) = (index % cw, index / cw);
        if mirror {
            ox = cw - 1 - ox;
        }
        let (sx, sy) = match rotation {
            90 => (oy, sh.wrapping_sub(1).wrapping_sub(ox)),
            180 => (sw.wrapping_sub(1).wrapping_sub(ox), sh.wrapping_sub(1).wrapping_sub(oy)),
            270 => (sw.wrapping_sub(1).wrapping_sub(oy), ox),
            _ => (ox, oy),
        };
        if sx >= sw || sy >= sh {
            continue;
        }
        let alpha = f32::from(a) / 255.0;
        let (r, g, b) = (f32::from(pixel.red()) / alpha, f32::from(pixel.green()) / alpha, f32::from(pixel.blue()) / alpha);
        let (y, u, v) = yuv(r, g, b);
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let i = (2 * sy + dy) * w + 2 * sx + dx;
            luma[i] = (f32::from(luma[i]) * (1.0 - alpha) + y * alpha + 0.5) as u8;
        }
        let c = sy * w + 2 * sx;
        chroma[c] = (f32::from(chroma[c]) * (1.0 - alpha) + u * alpha + 0.5) as u8;
        chroma[c + 1] = (f32::from(chroma[c + 1]) * (1.0 - alpha) + v * alpha + 0.5) as u8;
    }
    let _ = ch;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changed(a: &Nv12Frame, b: &Nv12Frame) -> usize {
        a.data.iter().zip(&b.data).filter(|(x, y)| x != y).count()
    }

    #[test]
    fn every_reaction_draws_something_and_then_ends() {
        for kind in ReactionKind::ALL {
            let mut reactions = Reactions::default();
            let blank = Nv12Frame::new(640, 360);
            let mut frame = blank.clone();
            assert!(reactions.trigger(kind, 1_000));
            reactions.render(&mut frame, 0, false, 2_200);
            assert!(changed(&blank, &frame) > 200, "{kind:?} is visible mid-animation");
            let mut later = blank.clone();
            reactions.render(&mut later, 0, false, 5_100);
            assert_eq!(changed(&blank, &later), 0, "{kind:?} ends after four seconds");
            assert!(!reactions.is_active(5_100));
        }
    }

    #[test]
    fn disabled_reactions_never_start() {
        let mut reactions = Reactions::default();
        reactions.settings(false, false);
        assert!(!reactions.trigger(ReactionKind::Hearts, 0));
        let blank = Nv12Frame::new(320, 180);
        let mut frame = blank.clone();
        reactions.render(&mut frame, 0, false, 1_000);
        assert_eq!(changed(&blank, &frame), 0);
    }

    #[test]
    fn overlay_follows_rotation_and_mirroring() {
        // A dot in the overlay's top-left corner must land where the camera's transform puts it.
        let mut overlay = Pixmap::new(8, 4).unwrap();
        overlay.pixels_mut()[0] = tiny_skia::ColorU8::from_rgba(255, 255, 255, 255).premultiply();
        let at = |rotation: u32, mirror: bool, w: u32, h: u32| {
            let mut frame = Nv12Frame::new(w, h);
            composite(&overlay, &mut frame, rotation, mirror);
            let i = frame.data[..(w * h) as usize].iter().position(|&v| v > 200).unwrap() as u32;
            (i % w, i / w)
        };
        assert_eq!(at(0, false, 16, 8), (0, 0));
        assert_eq!(at(0, true, 16, 8), (14, 0));
        assert_eq!(at(180, false, 16, 8), (14, 6));
        // Rotated sources are portrait-in-landscape: a 8x16 source shows as 16x8.
        assert_eq!(at(90, false, 8, 16), (0, 14));
        assert_eq!(at(270, false, 8, 16), (6, 0));
    }

    #[test]
    fn reduced_motion_holds_still() {
        let mut reactions = Reactions::default();
        reactions.settings(true, true);
        reactions.trigger(ReactionKind::Confetti, 0);
        let mut a = Nv12Frame::new(320, 180);
        let mut b = Nv12Frame::new(320, 180);
        reactions.render(&mut a, 0, false, 1_500);
        reactions.render(&mut b, 0, false, 2_500);
        assert_eq!(changed(&a, &b), 0, "no movement between frames, only the fade");
    }
}
