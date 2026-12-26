//! Reaction overlays drawn into the outgoing video.
//!
//! Every scene is a pure function of time. Motion comes from closed-form physics (springs, drag,
//! gravity, buoyancy), so a frame never depends on the one before it: a dropped or late frame can't
//! make an effect stutter or drift. Scenes are drawn upright in the viewer's orientation at the
//! frame's full resolution, then blended into NV12.

use std::f32::consts::{PI, TAU};
use std::sync::OnceLock;

use camber_core::ReactionKind;
use tiny_skia::{FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Rect, Stroke, Transform};

use crate::h264::Nv12Frame;

pub const DURATION_SECS: f32 = 4.0;

// ---------------------------------------------------------------------------------------------
// Timing and physics

fn clamp01(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}

fn smooth(x: f32) -> f32 {
    let x = clamp01(x);
    x * x * (3.0 - 2.0 * x)
}

fn ease_out(x: f32) -> f32 {
    1.0 - (1.0 - clamp01(x)).powi(3)
}

fn fract(x: f32) -> f32 {
    x - x.floor()
}

/// A released spring settling from 0 to 1: one soft overshoot, then rest.
fn spring(t: f32, frequency: f32, damping: f32) -> f32 {
    if t <= 0.0 { 0.0 } else { 1.0 - (-damping * t).exp() * (frequency * t).cos() }
}

/// Distance covered after `t` seconds by a body launched at `v0`, slowed by linear drag `k` and
/// pulled by a constant acceleration `g` (zero for none). Terminal speed is `g / k`.
fn ballistic(v0: f32, g: f32, k: f32, t: f32) -> f32 {
    let terminal = g / k;
    terminal * t + (v0 - terminal) * (1.0 - (-k * t).exp()) / k
}

/// A smooth bump centred on `at`, `width` seconds either side.
fn pulse(t: f32, at: f32, width: f32) -> f32 {
    smooth(1.0 - (t - at).abs() / width)
}

fn noise(mut i: u32) -> f32 {
    i ^= i >> 16;
    i = i.wrapping_mul(0x7feb_352d);
    i ^= i >> 15;
    i = i.wrapping_mul(0x846c_a68b);
    i ^= i >> 16;
    (i & 0xff_ffff) as f32 / 16_777_216.0
}

/// A stable random number in [0, 1) for particle `i`'s property `salt`.
fn rnd(i: u32, salt: u32) -> f32 {
    noise(i.wrapping_mul(0x9e37_79b9) ^ salt.wrapping_mul(0x85eb_ca6b) ^ 0x2545_f491)
}

// ---------------------------------------------------------------------------------------------
// Colour

fn channels(rgb: u32) -> [f32; 3] {
    [((rgb >> 16) & 0xff) as f32, ((rgb >> 8) & 0xff) as f32, (rgb & 0xff) as f32]
}

fn pack([r, g, b]: [f32; 3]) -> u32 {
    let c = |v: f32| v.round().clamp(0.0, 255.0) as u32;
    (c(r) << 16) | (c(g) << 8) | c(b)
}

/// Darker (k < 1) or lighter (k > 1) version of a colour.
fn shade(rgb: u32, k: f32) -> u32 {
    pack(channels(rgb).map(|v| v * k))
}

fn mix(a: u32, b: u32, t: f32) -> u32 {
    let (a, b, t) = (channels(a), channels(b), clamp01(t));
    pack([0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t))
}

const WHITE: u32 = 0xffffff;

// ---------------------------------------------------------------------------------------------
// Shapes, built once in unit space and placed with a transform

fn finish(builder: PathBuilder) -> Path {
    builder.finish().expect("a closed reaction shape")
}

/// A heart about two units wide, centred on the origin, tip down.
fn heart_shape() -> &'static Path {
    static SHAPE: OnceLock<Path> = OnceLock::new();
    SHAPE.get_or_init(|| {
        let mut b = PathBuilder::new();
        b.move_to(0.0, -0.38);
        b.cubic_to(-0.08, -0.82, -0.62, -0.98, -0.9, -0.62);
        b.cubic_to(-1.16, -0.28, -1.0, 0.16, -0.62, 0.48);
        b.cubic_to(-0.38, 0.68, -0.12, 0.84, 0.0, 0.98);
        b.cubic_to(0.12, 0.84, 0.38, 0.68, 0.62, 0.48);
        b.cubic_to(1.0, 0.16, 1.16, -0.28, 0.9, -0.62);
        b.cubic_to(0.62, -0.98, 0.08, -0.82, 0.0, -0.38);
        b.close();
        finish(b)
    })
}

/// A latex balloon of radius one, slightly taller than wide, with its knot below.
fn balloon_shape() -> &'static (Path, Path) {
    static SHAPE: OnceLock<(Path, Path)> = OnceLock::new();
    SHAPE.get_or_init(|| {
        let mut b = PathBuilder::new();
        b.move_to(0.0, -1.0);
        b.cubic_to(0.62, -1.0, 0.92, -0.52, 0.88, -0.06);
        b.cubic_to(0.84, 0.42, 0.42, 0.9, 0.06, 1.0);
        b.line_to(-0.06, 1.0);
        b.cubic_to(-0.42, 0.9, -0.84, 0.42, -0.88, -0.06);
        b.cubic_to(-0.92, -0.52, -0.62, -1.0, 0.0, -1.0);
        b.close();
        let mut knot = PathBuilder::new();
        knot.move_to(-0.11, 1.14);
        knot.quad_to(0.0, 1.06, 0.11, 1.14);
        knot.line_to(0.0, 0.96);
        knot.close();
        (finish(b), finish(knot))
    })
}

fn rounded_rect(b: &mut PathBuilder, x: f32, y: f32, w: f32, h: f32, r: f32) {
    b.move_to(x + r, y);
    b.line_to(x + w - r, y);
    b.quad_to(x + w, y, x + w, y + r);
    b.line_to(x + w, y + h - r);
    b.quad_to(x + w, y + h, x + w - r, y + h);
    b.line_to(x + r, y + h);
    b.quad_to(x, y + h, x, y + h - r);
    b.line_to(x, y + r);
    b.quad_to(x, y, x + r, y);
    b.close();
}

/// A thumbs-up hand inside a badge of radius one: the hand, its sleeve, and the finger creases.
fn thumb_shape() -> &'static (Path, Path, Path) {
    static SHAPE: OnceLock<(Path, Path, Path)> = OnceLock::new();
    SHAPE.get_or_init(|| {
        let mut hand = PathBuilder::new();
        hand.move_to(-0.22, 0.6);
        hand.line_to(-0.22, 0.02);
        hand.line_to(-0.1, -0.08);
        hand.line_to(-0.02, -0.46);
        hand.cubic_to(0.0, -0.64, 0.18, -0.64, 0.18, -0.46);
        hand.line_to(0.13, -0.1);
        hand.line_to(0.42, -0.1);
        hand.cubic_to(0.56, -0.1, 0.56, 0.1, 0.42, 0.1);
        hand.cubic_to(0.54, 0.1, 0.54, 0.28, 0.41, 0.28);
        hand.cubic_to(0.52, 0.28, 0.52, 0.45, 0.39, 0.45);
        hand.cubic_to(0.48, 0.45, 0.48, 0.6, 0.36, 0.6);
        hand.close();
        let mut sleeve = PathBuilder::new();
        rounded_rect(&mut sleeve, -0.5, -0.02, 0.22, 0.64, 0.05);
        let mut creases = PathBuilder::new();
        for (y, end) in [(0.1, 0.4), (0.28, 0.39), (0.45, 0.37)] {
            creases.move_to(0.17, y);
            creases.line_to(end, y);
        }
        (finish(hand), finish(sleeve), finish(creases))
    })
}

/// A four-pointed glint, one unit from centre to tip.
fn glint_shape() -> &'static Path {
    static SHAPE: OnceLock<Path> = OnceLock::new();
    SHAPE.get_or_init(|| {
        let mut b = PathBuilder::new();
        b.move_to(0.0, -1.0);
        b.quad_to(0.14, -0.14, 1.0, 0.0);
        b.quad_to(0.14, 0.14, 0.0, 1.0);
        b.quad_to(-0.14, 0.14, -1.0, 0.0);
        b.quad_to(-0.14, -0.14, 0.0, -1.0);
        b.close();
        finish(b)
    })
}

fn oval(rx: f32, ry: f32) -> Option<Path> {
    PathBuilder::from_oval(Rect::from_xywh(-rx, -ry, 2.0 * rx, 2.0 * ry)?)
}

// ---------------------------------------------------------------------------------------------
// Drawing

struct Canvas<'a> {
    pixmap: &'a mut Pixmap,
    w: f32,
    h: f32,
    /// The short side: sizes scale with it so effects look the same in portrait and landscape.
    u: f32,
    /// Whole-picture tints, applied straight to the video (much cheaper than an opaque overlay).
    tints: Vec<(u32, f32)>,
}

impl Canvas<'_> {
    fn paint(rgb: u32, opacity: f32) -> Paint<'static> {
        let mut paint = Paint::default();
        let [r, g, b] = channels(rgb);
        paint.set_color_rgba8(r as u8, g as u8, b as u8, (clamp01(opacity) * 255.0).round() as u8);
        paint.anti_alias = true;
        paint
    }

    fn fill(&mut self, path: &Path, rgb: u32, opacity: f32, transform: Transform) {
        if opacity > 0.003 {
            self.pixmap.fill_path(path, &Self::paint(rgb, opacity), FillRule::Winding, transform, None);
        }
    }

    /// For large, faint, already-soft shapes (glow layers, haze, beam halos), where an aliased
    /// edge can't be seen and skipping anti-aliasing saves most of the cost.
    fn fill_soft(&mut self, path: &Path, rgb: u32, opacity: f32, transform: Transform) {
        if opacity > 0.003 {
            let mut paint = Self::paint(rgb, opacity);
            paint.anti_alias = false;
            self.pixmap.fill_path(path, &paint, FillRule::Winding, transform, None);
        }
    }

    fn stroke(&mut self, path: &Path, width: f32, rgb: u32, opacity: f32, transform: Transform) {
        if opacity > 0.003 {
            let stroke = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
            self.pixmap.stroke_path(path, &Self::paint(rgb, opacity), &stroke, transform, None);
        }
    }

    fn ellipse(&mut self, x: f32, y: f32, width: f32, height: f32, rgb: u32, opacity: f32) {
        if let Some(path) = oval(width / 2.0, height / 2.0) {
            self.fill(&path, rgb, opacity, Transform::from_translate(x, y));
        }
    }

    /// A soft light: nested translucent ellipses, dense at the centre and feathered at the edge.
    fn glow(&mut self, x: f32, y: f32, width: f32, height: f32, rgb: u32, opacity: f32) {
        if opacity <= 0.003 {
            return;
        }
        for layer in 0..7 {
            let scale = 1.0 - layer as f32 * 0.135;
            if let Some(path) = oval(width * scale / 2.0, height * scale / 2.0) {
                self.fill_soft(&path, rgb, opacity * 0.2, Transform::from_translate(x, y));
            }
        }
    }

    #[allow(clippy::too_many_arguments)] // geometry plus paint, kept flat for the hot drawing loop
    fn line(&mut self, x: f32, y: f32, x2: f32, y2: f32, width: f32, rgb: u32, opacity: f32) {
        if opacity <= 0.003 {
            return;
        }
        let mut b = PathBuilder::new();
        b.move_to(x, y);
        // A zero-length line draws nothing; nudge it so round caps still leave a dot.
        b.line_to(x2 + if (x2 - x).abs() + (y2 - y).abs() < 0.01 { 0.01 } else { 0.0 }, y2);
        if let Some(path) = b.finish() {
            self.stroke(&path, width.max(0.6), rgb, opacity, Transform::identity());
        }
    }

    /// Tints the whole picture, for weather and lighting. Applied under the overlay.
    fn veil(&mut self, rgb: u32, opacity: f32) {
        if opacity > 0.003 {
            self.tints.push((rgb, clamp01(opacity)));
        }
    }

    /// A glossy heart: a darker body, a lighter face set up and left, a soft shadow and a sheen.
    #[allow(clippy::too_many_arguments)] // placement plus paint
    fn heart(&mut self, x: f32, y: f32, size: f32, degrees: f32, rgb: u32, opacity: f32) {
        let base = Transform::from_translate(x, y).pre_rotate(degrees).pre_scale(size, size);
        let path = heart_shape();
        self.fill(path, 0x000000, opacity * 0.16, base.pre_translate(0.06, 0.14).pre_scale(1.04, 1.04));
        self.fill(path, shade(rgb, 0.66), opacity, base);
        self.fill(path, rgb, opacity, base.pre_translate(-0.05, -0.07).pre_scale(0.87, 0.87));
        if let Some(sheen) = oval(0.2, 0.1) {
            self.fill(&sheen, WHITE, opacity * 0.5, base.pre_translate(-0.5, -0.5).pre_rotate(-38.0));
        }
        if let Some(dot) = oval(0.055, 0.055) {
            self.fill(&dot, WHITE, opacity * 0.6, base.pre_translate(-0.25, -0.7));
        }
    }

    #[allow(clippy::too_many_arguments)] // placement plus paint
    fn balloon(&mut self, x: f32, y: f32, radius: f32, degrees: f32, rgb: u32, opacity: f32) {
        let base = Transform::from_translate(x, y).pre_rotate(degrees).pre_scale(radius, radius);
        let (body, knot) = balloon_shape();
        self.fill(body, shade(rgb, 0.6), opacity, base);
        self.fill(body, rgb, opacity, base.pre_translate(-0.08, -0.09).pre_scale(0.85, 0.85));
        self.fill(knot, shade(rgb, 0.5), opacity, base);
        if let Some(sheen) = oval(0.16, 0.3) {
            self.fill(&sheen, WHITE, opacity * 0.5, base.pre_translate(-0.38, -0.44).pre_rotate(28.0));
        }
        if let Some(dot) = oval(0.06, 0.06) {
            self.fill(&dot, WHITE, opacity * 0.55, base.pre_translate(-0.16, -0.76));
        }
    }

    fn glint(&mut self, x: f32, y: f32, size: f32, rgb: u32, opacity: f32) {
        self.fill(glint_shape(), rgb, opacity, Transform::from_translate(x, y).pre_scale(size, size));
    }
}

// ---------------------------------------------------------------------------------------------
// Scenes. `t` is the reaction's age; `m` drives motion and stands still under reduced motion.

/// Fades a scene in quickly and out gently.
fn envelope(t: f32) -> f32 {
    smooth(t / 0.22) * smooth((DURATION_SECS - t) / 0.6)
}

fn draw(c: &mut Canvas, kind: ReactionKind, t: f32, m: f32) {
    let fade = envelope(t);
    match kind {
        ReactionKind::ThumbsUp => thumbs(c, t, m, false),
        ReactionKind::ThumbsDown => thumbs(c, t, m, true),
        ReactionKind::Hearts => hearts(c, m, fade),
        ReactionKind::Balloons => balloons(c, m, fade),
        ReactionKind::Confetti => confetti(c, m, fade),
        ReactionKind::Fireworks => fireworks(c, m, fade),
        ReactionKind::Rain => rain(c, m, fade),
        ReactionKind::Lasers => lasers(c, m, fade),
    }
}

/// A glossy badge springs in with a little wobble, sends out a ring and a spray of glints, floats,
/// then shrinks away. Thumbs down is the same hand turned over, in slate.
fn thumbs(c: &mut Canvas, t: f32, m: f32, down: bool) {
    let (w, h, u) = (c.w, c.h, c.u);
    let tone = if down { 0x5d6b80 } else { 0x2f6bff };
    let light = mix(tone, WHITE, 0.55);
    let leave = smooth((DURATION_SECS - t) / 0.45);
    let opacity = smooth(t / 0.1) * leave;
    let full = u * 0.12;
    let r = full * spring(m, 12.5, 7.0) * (0.8 + 0.2 * leave);
    let settled = smooth((m - 0.5) / 0.6);
    let side = if down { 1.0 } else { -1.0 };
    let x = w * 0.78;
    let y = h * 0.38 + (m * 2.1).sin() * u * 0.007 * settled + (1.0 - leave) * u * 0.05 * side;
    let tilt = side * 30.0 * (1.0 - spring(m, 10.0, 5.5)) + (m * 1.6).sin() * 3.0 * settled;

    // The burst lands with the badge: a ring and glints that rush out and slow down.
    let a = m - 0.06;
    if a > 0.0 && a < 1.1 {
        let ring = full * (1.05 + 0.8 * ease_out(a / 0.6));
        if let Some(circle) = PathBuilder::from_circle(x, y, ring) {
            c.stroke(&circle, u * 0.006 * (1.0 - clamp01(a / 0.6)) + 0.5, light, opacity * 0.6 * (1.0 - smooth(a / 0.6)), Transform::identity());
        }
        for i in 0..12u32 {
            let angle = i as f32 / 12.0 * TAU + rnd(i, 1) * 0.4 - side * 0.3;
            let reach = full * (1.15 + (0.7 + 0.6 * rnd(i, 2)) * ease_out(a / 0.85));
            let life = 1.0 - clamp01(a / (0.75 + 0.3 * rnd(i, 3)));
            let size = u * (0.009 + 0.008 * rnd(i, 4)) * life.sqrt();
            let (gx, gy) = (x + angle.cos() * reach, y + angle.sin() * reach);
            if i % 3 == 0 {
                c.ellipse(gx, gy, size * 0.9, size * 0.9, light, opacity * life);
            } else {
                c.glint(gx, gy, size, if i % 2 == 0 { WHITE } else { light }, opacity * life);
            }
        }
    }

    if r < 0.5 {
        return;
    }
    c.glow(x + r * 0.05, y + r * 0.24, r * 2.4, r * 2.2, 0x000000, opacity * 0.3);
    if let Some(disc) = PathBuilder::from_circle(0.0, 0.0, 1.0) {
        let at = Transform::from_translate(x, y).pre_scale(r, r);
        c.fill(&disc, shade(tone, 0.7), opacity, at);
        c.fill(&disc, tone, opacity, at.pre_translate(-0.03, -0.05).pre_scale(0.93, 0.93));
        c.fill(&disc, WHITE, opacity * 0.08, at.pre_translate(-0.06, -0.1).pre_scale(0.78, 0.78));
    }
    if let Some(sheen) = oval(0.62, 0.24) {
        c.fill(&sheen, WHITE, opacity * 0.13, Transform::from_translate(x, y - r * 0.55).pre_scale(r, r));
    }
    let (hand, sleeve, creases) = thumb_shape();
    let place = |dx: f32, dy: f32| {
        Transform::from_translate(x + dx, y + dy)
            .pre_rotate(tilt + if down { 180.0 } else { 0.0 })
            .pre_scale(r * 0.98, r * 0.98)
            .pre_translate(-0.025, 0.0)
    };
    let at = place(0.0, 0.0);
    c.fill(hand, 0x000000, opacity * 0.18, place(r * 0.03, r * 0.06));
    c.fill(hand, WHITE, opacity, at);
    c.fill(sleeve, 0xe6ecf7, opacity, at);
    c.stroke(creases, 0.035, shade(tone, 0.9), opacity * 0.45, at);
}

/// A stream of glossy hearts rising from the lower right, each popping in, swaying as it climbs
/// and tilting into its sway.
fn hearts(c: &mut Canvas, m: f32, fade: f32) {
    const COLORS: [u32; 4] = [0xff3d6e, 0xff5f8f, 0xe92a57, 0xff7ea6];
    let (w, h, u) = (c.w, c.h, c.u);
    for i in 0..26u32 {
        let birth = i as f32 * 0.1 + rnd(i, 1) * 0.06;
        let life = 2.0 + rnd(i, 2) * 0.6;
        let a = m - birth;
        if a <= 0.0 || a >= life {
            continue;
        }
        let q = a / life;
        let size = u * (0.03 + 0.03 * rnd(i, 3)) * spring(a, 15.0, 8.0);
        let frequency = 2.0 + rnd(i, 5) * 1.3;
        let phase = rnd(i, 6) * TAU;
        let x = w * (0.66 + 0.25 * rnd(i, 4)) + (a * frequency + phase).sin() * u * 0.045 * (0.3 + q);
        let y = h * 0.95 - h * (0.8 + 0.18 * rnd(i, 7)) * (1.0 - (1.0 - q).powf(1.7));
        let tilt = -(a * frequency + phase).cos() * 14.0;
        let opacity = smooth(a / 0.12) * smooth((1.0 - q) / 0.35) * fade;
        c.heart(x, y, size, tilt, COLORS[i as usize % COLORS.len()], opacity);
    }
}

/// Balloons float up from below: they ease into a steady climb, drift side to side, lean into the
/// drift, and trail strings that lag behind. Nearer balloons are bigger, faster and drawn last.
fn balloons(c: &mut Canvas, m: f32, fade: f32) {
    const COLORS: [u32; 7] = [0xe5384f, 0x2f6ae0, 0xf5b43a, 0x8b5cf6, 0xff7b54, 0xf06bb2, 0x34b3f0];
    let (w, h, u) = (c.w, c.h, c.u);
    let mut order: Vec<u32> = (0..16).collect();
    order.sort_by(|a, b| rnd(*a, 3).total_cmp(&rnd(*b, 3)));
    for i in order {
        let depth = rnd(i, 3);
        let radius = u * (0.042 + 0.042 * depth);
        let a = (m - rnd(i, 1) * 0.7).max(0.0);
        let climb = h * (0.3 + 0.2 * depth + 0.08 * rnd(i, 2));
        let y = h + radius * (0.9 + 0.8 * rnd(i, 7)) - ballistic(climb * 0.9, climb * 1.6, 1.6, a);
        if y < -radius * 5.0 {
            continue;
        }
        let frequency = 1.2 + 0.7 * rnd(i, 5);
        let phase = rnd(i, 6) * TAU;
        let amplitude = u * 0.028 * (0.6 + 0.6 * depth);
        let x = w * (0.05 + 0.9 * rnd(i, 4)) + (a * frequency + phase).sin() * amplitude;
        let drift = (a * frequency + phase).cos() * amplitude * frequency;
        let lean = -drift / u * 160.0;
        let opacity = fade * (0.82 + 0.18 * depth);

        let (sin, cos) = lean.to_radians().sin_cos();
        let (kx, ky) = (x - sin * radius * 1.12, y + cos * radius * 1.12);
        let length = radius * 3.2;
        let lag = -drift * 0.4;
        let mut string = PathBuilder::new();
        string.move_to(kx, ky);
        string.cubic_to(
            kx + lag * 0.2 + radius * 0.18,
            ky + length * 0.33,
            kx + lag * 0.7 - radius * 0.18,
            ky + length * 0.66,
            kx + lag,
            ky + length,
        );
        if let Some(path) = string.finish() {
            c.stroke(&path, (u * 0.0022).max(1.0), 0xf3efe8, opacity * 0.55, Transform::identity());
        }
        c.balloon(x, y, radius, lean, COLORS[i as usize % COLORS.len()], opacity);
    }
}

/// Two confetti cannons fire from the bottom corners. Paper flies up against drag, slows, and
/// flutters down, flipping over so each piece flashes its lighter and darker side.
fn confetti(c: &mut Canvas, m: f32, fade: f32) {
    const COLORS: [u32; 7] = [0xff4d6d, 0xffc94a, 0x4c9bff, 0xb47cff, 0xff8f4c, 0xfafafa, 0x4fd1c5];
    let (w, h, u) = (c.w, c.h, c.u);
    let gravity = h * 1.0;
    for i in 0..170u32 {
        let a = m - rnd(i, 1) * 0.3;
        if a <= 0.0 {
            continue;
        }
        let toward = if i % 2 == 0 { 1.0 } else { -1.0 };
        let speed = h * (1.2 + 1.8 * rnd(i, 2).sqrt());
        let angle = (4.0 + 52.0 * rnd(i, 3)).to_radians();
        let drag = 1.6 + 1.3 * rnd(i, 4);
        let flutter = (a * (5.0 + 4.0 * rnd(i, 5)) + rnd(i, 6) * TAU).sin() * u * 0.022 * smooth((a - 0.45) / 0.6);
        let x = if toward > 0.0 { -w * 0.01 } else { w * 1.01 } + toward * ballistic(speed * angle.sin(), 0.0, drag, a) + flutter;
        let y = h * 1.02 + ballistic(-speed * angle.cos(), gravity, drag, a);
        if y > h * 1.08 && a > 0.4 {
            continue;
        }
        let color = COLORS[i as usize % COLORS.len()];
        let flip = (a * (5.0 + 7.0 * rnd(i, 7)) + rnd(i, 8) * TAU).cos();
        let face = if flip >= 0.0 { color } else { shade(color, 0.62) };
        let opacity = fade * smooth(a / 0.05);
        if i % 9 == 0 {
            let d = u * 0.011;
            c.ellipse(x, y, d, d * flip.abs().max(0.25), face, opacity);
            continue;
        }
        let roll = a * (90.0 + 260.0 * rnd(i, 9)) * toward + rnd(i, 10) * 360.0;
        let (pw, ph) = (u * 0.02 * (0.8 + 0.5 * rnd(i, 11)), u * 0.011);
        if let Some(rect) = Rect::from_xywh(-pw / 2.0, -ph / 2.0, pw, ph) {
            let at = Transform::from_translate(x, y).pre_rotate(roll).pre_scale(1.0, flip.abs().max(0.12));
            c.fill(&PathBuilder::from_rect(rect), face, opacity, at);
        }
    }
}

/// Shells climb on a slowing trail, flash at the top and burst into sparks that coast on drag,
/// droop under gravity, cool from white to their colour, and twinkle out.
fn fireworks(c: &mut Canvas, m: f32, fade: f32) {
    const COLORS: [u32; 6] = [0xff5470, 0xffc94a, 0x5ea8ff, 0xc084fc, 0xff8a4c, 0xf1f5f9];
    let (w, h, u) = (c.w, c.h, c.u);
    let rise = 0.6;
    for shell in 0..6u32 {
        let a = m - shell as f32 * 0.42 - rnd(shell, 1) * 0.15;
        if a <= 0.0 {
            continue;
        }
        let x = w * (0.14 + 0.72 * rnd(shell, 2));
        let apex = h * (0.16 + 0.26 * rnd(shell, 3));
        let color = COLORS[shell as usize % COLORS.len()];
        if a < rise {
            let height = |s: f32| h * 1.02 + (apex - h * 1.02) * (1.0 - (1.0 - clamp01(s / rise)).powi(2));
            let (head, tail) = (height(a), height((a - 0.12).max(0.0)));
            let sway = (a * 9.0 + shell as f32).sin() * u * 0.003;
            c.line(x, tail, x + sway, head, u * 0.004, 0xffd9a0, fade * 0.45);
            c.glow(x + sway, head, u * 0.03, u * 0.03, 0xffe6c0, fade * 0.8);
            continue;
        }
        let b = a - rise;
        let life = 1.7;
        if b > life {
            continue;
        }
        if b < 0.35 {
            let bloom = u * 0.32 * (0.5 + b);
            c.glow(x, apex, bloom, bloom, mix(color, WHITE, 0.7), fade * 0.42 * (1.0 - b / 0.35).powi(2));
        }
        let ring = shell % 3 == 2;
        let sparks = 72u32;
        for i in 0..sparks {
            let id = shell * 1000 + i;
            let angle = i as f32 / sparks as f32 * TAU + rnd(id, 4) * 0.12;
            let power = if ring { 0.95 + 0.05 * rnd(id, 5) } else { 0.4 + 0.6 * rnd(id, 5).sqrt() };
            let speed = u * 1.25 * power;
            let (dx, dy) = (angle.cos() * speed, angle.sin() * speed);
            let at = |s: f32| (x + ballistic(dx, 0.0, 2.4, s), apex + ballistic(dy, u * 0.5, 2.4, s));
            let age = b / life;
            let mut opacity = (1.0 - age).powf(1.4) * fade;
            if age > 0.55 {
                opacity *= 0.3 + 0.7 * noise(id ^ ((b * 22.0) as u32).wrapping_mul(0x5bd1_e995));
            }
            let hue = mix(WHITE, color, smooth(b / 0.25));
            // The trail thins and fades behind a bright head.
            let core = (u * 0.0045).max(1.2);
            let (hx, hy) = at(b);
            let (mx, my) = at((b - 0.045).max(0.0));
            let (tx, ty) = at((b - 0.13).max(0.0));
            c.line(tx, ty, hx, hy, u * 0.013, hue, opacity * 0.13);
            c.line(tx, ty, mx, my, core * 0.55, hue, opacity * 0.55);
            c.line(mx, my, hx, hy, core, hue, opacity);
            c.ellipse(hx, hy, core * 1.8, core * 1.8, mix(hue, WHITE, 0.5), opacity);
        }
    }
}

/// The picture dims under a storm: clouds gather at the top, rain falls in three depths slanted
/// by a gusting wind, drops splash at the bottom, and lightning flickers once.
fn rain(c: &mut Canvas, m: f32, fade: f32) {
    let (w, h, u) = (c.w, c.h, c.u);
    c.veil(0x0a1220, 0.24 * fade);
    let flash = pulse(m, 1.62, 0.07).max(0.6 * pulse(m, 1.8, 0.06));
    if flash > 0.01 {
        c.veil(0xdfe8ff, 0.2 * flash * fade);
        let mut bolt = PathBuilder::new();
        let (mut bx, mut by) = (w * 0.24, -h * 0.02);
        bolt.move_to(bx, by);
        for step in 0..9u32 {
            bx += (rnd(step, 40) - 0.45) * u * 0.08;
            by += h * 0.042;
            bolt.line_to(bx, by);
        }
        if let Some(path) = bolt.finish() {
            c.stroke(&path, u * 0.022, 0xb8c8ff, 0.18 * flash * fade, Transform::identity());
            c.stroke(&path, (u * 0.005).max(1.2), 0xf4f7ff, 0.9 * flash * fade, Transform::identity());
        }
    }
    for i in 0..12u32 {
        let depth = rnd(i, 50);
        c.glow(
            w * (-0.08 + 1.16 * i as f32 / 11.0) + (m * 0.22 + i as f32).sin() * u * 0.025,
            -h * 0.02 + u * 0.03 * (i as f32 * 1.7).sin(),
            u * (0.5 + depth * 0.3),
            u * (0.22 + depth * 0.12),
            if i % 2 == 1 { 0x2f3a4a } else { 0x4b5869 },
            fade * (0.3 + depth * 0.15),
        );
    }
    let wind = -0.1 + 0.03 * (m * 0.8).sin();
    for layer in 0..3u32 {
        let count = [70, 50, 28][layer as usize];
        for i in 0..count {
            let id = i + layer * 200;
            let depth = (layer as f32 + rnd(id, 51)) / 3.0;
            let speed = 0.55 + depth * 0.8 + rnd(id, 52) * 0.18;
            let y = h * (-0.14 + 1.3 * fract(rnd(id, 53) + m * speed));
            let x = w * (-0.18 + 1.36 * rnd(id, 54)) + wind * y;
            let length = u * (0.02 + depth * 0.065);
            let width = (u * (0.0025 + depth * 0.005)).max(0.8);
            let opacity = fade * (0.16 + depth * 0.42);
            c.line(x - wind * length, y - length, x, y, width * 2.8, 0x9cc3e4, opacity * 0.16);
            c.line(x - wind * length, y - length, x, y, width, if layer == 2 { 0xdcedfb } else { 0xa4c2dc }, opacity);
        }
    }
    for i in 0..26u32 {
        let period = 0.5 + 0.35 * rnd(i, 60);
        let s = fract(m / period + rnd(i, 61));
        let depth = rnd(i, 62);
        let (x, y) = (w * rnd(i, 63), h * (0.86 + 0.12 * depth));
        let radius = u * 0.03 * (0.5 + depth) * ease_out(s);
        if let Some(ring) = oval(radius.max(0.5), (radius * 0.28).max(0.3)) {
            c.stroke(&ring, (u * 0.002).max(0.8), 0xcfe3f5, fade * 0.5 * (1.0 - s).powi(2), Transform::from_translate(x, y));
        }
        for side in [-1.0, 1.0] {
            let hop = (PI * s).sin() * u * 0.018 * (0.5 + depth);
            c.ellipse(x + side * radius * 0.7, y - hop, u * 0.004, u * 0.004, 0xdcedfb, fade * 0.6 * (1.0 - s));
        }
    }
}

/// A light show in haze: three emitters fan beams that sweep, breathe and slowly change colour,
/// with dust drifting through the light.
fn lasers(c: &mut Canvas, m: f32, fade: f32) {
    const COLORS: [u32; 5] = [0x4f8cff, 0x8a5cff, 0xd56bff, 0x3fc8ff, 0xff5fa8];
    let (w, h, u) = (c.w, c.h, c.u);
    c.veil(0x05060c, 0.3 * fade);
    for i in 0..36u32 {
        let x = w * fract(rnd(i, 70) + m * 0.012 * (rnd(i, 71) - 0.5));
        let y = h * fract(rnd(i, 72) - m * 0.02 * (0.5 + rnd(i, 73)));
        let twinkle = 0.5 + 0.5 * (m * (1.0 + rnd(i, 74) * 2.0) + rnd(i, 75) * TAU).sin();
        c.ellipse(x, y, u * 0.004, u * 0.004, 0xc9d6ff, fade * 0.25 * twinkle);
    }
    for emitter in 0..3u32 {
        let ex = w * [0.1, 0.5, 0.9][emitter as usize];
        let ey = h * 1.01;
        let lean = [0.42, 0.0, -0.42][emitter as usize];
        let sweep = (m * 0.85 + emitter as f32 * 2.1).sin() * 0.42;
        let spread = 0.15 + 0.05 * (m * 1.3 + emitter as f32).sin();
        c.glow(ex, ey, u * 0.32, u * 0.2, COLORS[emitter as usize * 2 % 5], fade * 0.35);
        for beam in 0..5u32 {
            let angle = lean + sweep + (beam as f32 - 2.0) * spread;
            let reveal = smooth((m - 0.05 - beam as f32 * 0.05) / 0.45);
            let reach = u * 2.0 * reveal;
            let (dx, dy) = (angle.sin(), -angle.cos());
            let (fx, fy) = (ex + dx * reach, ey + dy * reach);
            let cue = m * 0.3 + (emitter * 5 + beam) as f32 * 0.17;
            let color = mix(COLORS[(cue as usize) % 5], COLORS[(cue as usize + 1) % 5], smooth(fract(cue)));
            let breath = 0.82 + 0.18 * (m * 1.7 + beam as f32).sin();
            for (near, far, opacity) in [(u * 0.014, u * 0.09, 0.03), (u * 0.009, u * 0.05, 0.045), (u * 0.004, u * 0.022, 0.09)] {
                let mut wedge = PathBuilder::new();
                wedge.move_to(ex - dy * near, ey + dx * near);
                wedge.line_to(fx - dy * far, fy + dx * far);
                wedge.line_to(fx + dy * far, fy - dx * far);
                wedge.line_to(ex + dy * near, ey - dx * near);
                wedge.close();
                if let Some(path) = wedge.finish() {
                    c.fill_soft(&path, color, fade * opacity * breath, Transform::identity());
                }
            }
            c.line(ex, ey, fx, fy, (u * 0.004).max(1.3), mix(color, WHITE, 0.55), fade * 0.8 * breath);
        }
    }
}

// ---------------------------------------------------------------------------------------------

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
        let pixmap = match &mut self.canvas {
            Some(p) if p.width() == dw && p.height() == dh => p,
            slot => slot.insert(match Pixmap::new(dw, dh) {
                Some(p) => p,
                None => return,
            }),
        };
        pixmap.fill(tiny_skia::Color::TRANSPARENT);
        // Reduced motion freezes the scene at a calm moment and only fades it in and out.
        let motion = if self.reduced_motion { 1.1 } else { t };
        let mut canvas = Canvas { w: dw as f32, h: dh as f32, u: dw.min(dh) as f32, pixmap, tints: Vec::new() };
        draw(&mut canvas, kind, t, motion);
        for (rgb, opacity) in std::mem::take(&mut canvas.tints) {
            tint(frame, rgb, opacity);
        }
        composite(pixmap, frame, rotation, mirror);
    }
}

/// Washes the whole frame towards one colour.
fn tint(frame: &mut Nv12Frame, rgb: u32, opacity: f32) {
    let [r, g, b] = channels(rgb);
    let y = 16.0 + 0.2568 * r + 0.5041 * g + 0.0979 * b;
    let (u, v) = (128.0 - 0.1482 * r - 0.2910 * g + 0.4392 * b, 128.0 + 0.4392 * r - 0.3678 * g - 0.0714 * b);
    let keep = 1.0 - opacity;
    let split = (frame.width * frame.height) as usize;
    let (luma, chroma) = frame.data.split_at_mut(split);
    for value in luma {
        *value = (f32::from(*value) * keep + y * opacity + 0.5) as u8;
    }
    for pair in chroma.as_chunks_mut::<2>().0 {
        pair[0] = (f32::from(pair[0]) * keep + u * opacity + 0.5) as u8;
        pair[1] = (f32::from(pair[1]) * keep + v * opacity + 0.5) as u8;
    }
}

/// Blends a full-resolution, display-oriented overlay into the source-oriented NV12 frame. Each
/// 2×2 block blends its four luma samples one by one and its shared chroma sample with the
/// block's average, so coloured edges stay clean.
pub fn composite(overlay: &Pixmap, frame: &mut Nv12Frame, rotation: u32, mirror: bool) {
    let (w, h) = (frame.width as usize, frame.height as usize);
    let (ow, oh) = (overlay.width() as usize, overlay.height() as usize);
    let (dw, dh) = if rotation % 180 == 90 { (h, w) } else { (w, h) };
    if (ow, oh) != (dw, dh) || w < 2 || h < 2 {
        return;
    }
    let pixels = overlay.pixels();
    // Where a source pixel shows on screen: the inverse of the camera's rotation, then mirroring.
    // It is affine in (sx, sy), so the walk below just adds two fixed steps.
    let place = |sx: isize, sy: isize| -> isize {
        let (w, h, ow) = (w as isize, h as isize, ow as isize);
        let (ox, oy) = match rotation {
            90 => (h - 1 - sy, sx),
            180 => (w - 1 - sx, h - 1 - sy),
            270 => (sy, w - 1 - sx),
            _ => (sx, sy),
        };
        oy * ow + if mirror { ow - 1 - ox } else { ox }
    };
    let origin = place(0, 0);
    let (step_x, step_y) = (place(1, 0) - origin, place(0, 1) - origin);
    let (luma, chroma) = frame.data.split_at_mut(w * h);
    for by in 0..h / 2 {
        for bx in 0..w / 2 {
            let mut sum = [0.0f32; 4];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (sx, sy) = (2 * bx + dx, 2 * by + dy);
                let pixel = pixels[(origin + sx as isize * step_x + sy as isize * step_y) as usize];
                if pixel.alpha() == 0 {
                    continue;
                }
                let alpha = f32::from(pixel.alpha()) / 255.0;
                let (r, g, b) = (f32::from(pixel.red()), f32::from(pixel.green()), f32::from(pixel.blue()));
                // Premultiplied BT.601 limited range: Y·(1−α) + (16α + coefficients · premultiplied RGB).
                let i = sy * w + sx;
                luma[i] = (f32::from(luma[i]) * (1.0 - alpha) + 16.0 * alpha + 0.2568 * r + 0.5041 * g + 0.0979 * b + 0.5) as u8;
                sum[0] += r;
                sum[1] += g;
                sum[2] += b;
                sum[3] += alpha;
            }
            if sum[3] == 0.0 {
                continue;
            }
            let [r, g, b, alpha] = sum.map(|v| v / 4.0);
            let c = by * w + 2 * bx;
            chroma[c] = (f32::from(chroma[c]) * (1.0 - alpha) + 128.0 * alpha - 0.1482 * r - 0.2910 * g + 0.4392 * b + 0.5).clamp(0.0, 255.0) as u8;
            chroma[c + 1] =
                (f32::from(chroma[c + 1]) * (1.0 - alpha) + 128.0 * alpha + 0.4392 * r - 0.3678 * g - 0.0714 * b + 0.5).clamp(0.0, 255.0) as u8;
        }
    }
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
    fn every_reaction_is_on_screen_from_its_first_moments() {
        for kind in ReactionKind::ALL {
            let mut reactions = Reactions::default();
            let blank = Nv12Frame::new(640, 360);
            let mut frame = blank.clone();
            reactions.trigger(kind, 0);
            reactions.render(&mut frame, 0, false, 350);
            assert!(changed(&blank, &frame) > 50, "{kind:?} shows something within 350 ms");
        }
    }

    #[test]
    fn motion_is_continuous_from_frame_to_frame() {
        // Neighbouring frames 1/60 s apart differ far less than frames half a second apart.
        for kind in ReactionKind::ALL {
            let at = |ms: u64| {
                let mut reactions = Reactions::default();
                reactions.trigger(kind, 0);
                let mut frame = Nv12Frame::new(320, 180);
                reactions.render(&mut frame, 0, false, ms);
                frame
            };
            let (a, b, far) = (at(1_500), at(1_517), at(2_000));
            assert!(changed(&a, &b) < changed(&a, &far), "{kind:?} moves smoothly");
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
        let mut overlay = Pixmap::new(16, 8).unwrap();
        overlay.pixels_mut()[0] = tiny_skia::ColorU8::from_rgba(255, 255, 255, 255).premultiply();
        let at = |rotation: u32, mirror: bool, w: u32, h: u32| {
            let mut frame = Nv12Frame::new(w, h);
            composite(&overlay, &mut frame, rotation, mirror);
            let i = frame.data[..(w * h) as usize].iter().position(|&v| v > 200).unwrap() as u32;
            (i % w, i / w)
        };
        assert_eq!(at(0, false, 16, 8), (0, 0));
        assert_eq!(at(0, true, 16, 8), (15, 0));
        assert_eq!(at(180, false, 16, 8), (15, 7));
        // Rotated sources are portrait-in-landscape: an 8x16 source shows as 16x8.
        assert_eq!(at(90, false, 8, 16), (0, 15));
        assert_eq!(at(270, false, 8, 16), (7, 0));
    }

    #[test]
    fn opaque_colour_keeps_its_chroma() {
        // A solid red overlay must turn the picture red, not a washed-out pink.
        let mut overlay = Pixmap::new(4, 4).unwrap();
        overlay.fill(tiny_skia::Color::from_rgba8(255, 0, 0, 255));
        let mut frame = Nv12Frame::new(4, 4);
        composite(&overlay, &mut frame, 0, false);
        let (y, u, v) = yuv(255.0, 0.0, 0.0);
        assert!((f32::from(frame.data[0]) - y).abs() <= 1.0);
        assert!((f32::from(frame.data[16]) - u).abs() <= 1.0);
        assert!((f32::from(frame.data[17]) - v).abs() <= 1.0);
    }

    fn yuv(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
        (16.0 + 0.2568 * r + 0.5041 * g + 0.0979 * b, 128.0 - 0.1482 * r - 0.2910 * g + 0.4392 * b, 128.0 + 0.4392 * r - 0.3678 * g - 0.0714 * b)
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

    /// Renders contact sheets of every reaction over a stand-in picture, and times a 720p frame.
    /// `cargo test -p camber-media --release -- --ignored reaction_sheets --nocapture`
    #[test]
    #[ignore]
    fn reaction_sheets() {
        let out = std::env::var("CAMBER_SHEETS").map(std::path::PathBuf::from).unwrap_or_else(|_| std::env::temp_dir().join("camber-reactions"));
        std::fs::create_dir_all(&out).unwrap();
        let times = [0.1, 0.25, 0.5, 0.9, 1.4, 2.0, 2.8, 3.6];
        let (fw, fh) = (480u32, 270u32);
        for kind in ReactionKind::ALL {
            let mut sheet = Pixmap::new(fw * 4, fh * 2).unwrap();
            for (n, &t) in times.iter().enumerate() {
                let mut frame = Pixmap::new(fw, fh).unwrap();
                frame.fill(tiny_skia::Color::from_rgba8(0x4a, 0x4f, 0x57, 255));
                if let Some(person) =
                    Rect::from_xywh(fw as f32 * 0.32, fh as f32 * 0.25, fw as f32 * 0.36, fh as f32).and_then(PathBuilder::from_oval).as_ref()
                {
                    let mut paint = Paint::default();
                    paint.set_color_rgba8(0x7a, 0x68, 0x5a, 255);
                    frame.fill_path(person, &paint, FillRule::Winding, Transform::identity(), None);
                }
                let mut canvas = Canvas { w: fw as f32, h: fh as f32, u: fh as f32, pixmap: &mut frame, tints: Vec::new() };
                draw(&mut canvas, kind, t, t);
                // Tints go under the overlay in the real pipeline; over it is close enough here.
                for (rgb, opacity) in std::mem::take(&mut canvas.tints) {
                    let rect = PathBuilder::from_rect(Rect::from_xywh(0.0, 0.0, fw as f32, fh as f32).unwrap());
                    frame.fill_path(&rect, &Canvas::paint(rgb, opacity), FillRule::Winding, Transform::identity(), None);
                }
                let (x, y) = ((n as u32 % 4 * fw) as i32, (n as u32 / 4 * fh) as i32);
                sheet.draw_pixmap(x, y, frame.as_ref(), &tiny_skia::PixmapPaint::default(), Transform::identity(), None);
            }
            write_png(&out.join(format!("{}.png", kind.name())), &sheet);

            let mut reactions = Reactions::default();
            reactions.trigger(kind, 0);
            let mut frame = Nv12Frame::new(1280, 720);
            let started = std::time::Instant::now();
            for i in 0..60u64 {
                reactions.render(&mut frame, 0, false, i * 60);
            }
            println!("{:>10}: {:.2} ms per 720p frame", kind.name(), started.elapsed().as_secs_f64() * 1000.0 / 60.0);
        }
        println!("sheets in {}", out.display());
    }

    /// A minimal PNG writer (stored deflate blocks) so the sheets need no extra dependency.
    fn write_png(path: &std::path::Path, pixmap: &Pixmap) {
        fn crc(data: &[u8]) -> u32 {
            let mut c = 0xffff_ffffu32;
            for &byte in data {
                c ^= u32::from(byte);
                for _ in 0..8 {
                    c = if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
                }
            }
            !c
        }
        fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            let mut body = kind.to_vec();
            body.extend_from_slice(data);
            out.extend_from_slice(&body);
            out.extend_from_slice(&crc(&body).to_be_bytes());
        }
        let (w, h) = (pixmap.width(), pixmap.height());
        let mut raw = Vec::with_capacity(((w * 4 + 1) * h) as usize);
        for row in pixmap.data().chunks(w as usize * 4) {
            raw.push(0);
            raw.extend_from_slice(row);
        }
        let mut zlib = vec![0x78, 0x01];
        let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
        for (i, block) in blocks.iter().enumerate() {
            zlib.push(u8::from(i + 1 == blocks.len()));
            let len = block.len() as u16;
            zlib.extend_from_slice(&len.to_le_bytes());
            zlib.extend_from_slice(&(!len).to_le_bytes());
            zlib.extend_from_slice(block);
        }
        let (mut a, mut b) = (1u32, 0u32);
        for &byte in &raw {
            a = (a + u32::from(byte)) % 65_521;
            b = (b + a) % 65_521;
        }
        zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut header = Vec::new();
        header.extend_from_slice(&w.to_be_bytes());
        header.extend_from_slice(&h.to_be_bytes());
        header.extend_from_slice(&[8, 6, 0, 0, 0]);
        chunk(&mut png, b"IHDR", &header);
        chunk(&mut png, b"IDAT", &zlib);
        chunk(&mut png, b"IEND", &[]);
        std::fs::write(path, png).unwrap();
    }
}
