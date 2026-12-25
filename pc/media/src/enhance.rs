//! Image presets, applied to NV12 on the CPU in parallel. A port of the previous app's shader:
//! an edge-aware 3×3 smoothing filter, a little detail and contrast for Natural, and a bounded
//! brightness lift with chroma noise reduction for Low light.

use std::time::Instant;

use camber_core::EnhancementMode;
use rayon::prelude::*;

use crate::h264::Nv12Frame;

/// Three consecutive one-second windows whose 95th percentile exceeds the budget latch a fallback,
/// so a single slow frame never disables a preset.
#[derive(Debug, Clone)]
pub struct ProcessingBudget {
    samples: [f64; 30],
    count: usize,
    bad: u32,
    limit_ms: f64,
}

impl ProcessingBudget {
    pub fn new(limit_ms: f64) -> Self {
        Self { samples: [0.0; 30], count: 0, bad: 0, limit_ms }
    }

    pub fn reset(&mut self) {
        self.count = 0;
        self.bad = 0;
    }

    pub fn observe(&mut self, milliseconds: f64) -> bool {
        self.samples[self.count] = milliseconds;
        self.count += 1;
        if self.count < self.samples.len() {
            return false;
        }
        let mut sorted = self.samples;
        sorted.sort_by(f64::total_cmp);
        self.count = 0;
        self.bad = if sorted[28] > self.limit_ms { self.bad + 1 } else { 0 };
        self.bad >= 3
    }
}

pub struct Enhancer {
    requested: EnhancementMode,
    applied: EnhancementMode,
    failed: bool,
    budget: ProcessingBudget,
    milliseconds: f64,
    reason: String,
    scratch: Vec<u8>,
}

impl Default for Enhancer {
    fn default() -> Self {
        Self {
            requested: EnhancementMode::Original,
            applied: EnhancementMode::Original,
            failed: false,
            budget: ProcessingBudget::new(12.0),
            milliseconds: 0.0,
            reason: "No additional image filters.".into(),
            scratch: Vec::new(),
        }
    }
}

impl Enhancer {
    pub fn request(&mut self, mode: EnhancementMode) {
        self.requested = mode;
        self.failed = false;
        self.budget.reset();
        self.inactive();
        if mode == EnhancementMode::Original {
            self.reason = "No additional image filters.".into();
        }
    }

    pub fn new_session(&mut self) {
        self.failed = false;
        self.budget.reset();
        self.inactive();
    }

    fn inactive(&mut self) {
        self.applied = EnhancementMode::Original;
        self.milliseconds = 0.0;
        self.reason = "Selected; applies when video arrives.".into();
    }

    pub fn requested(&self) -> EnhancementMode {
        self.requested
    }

    pub fn applied(&self) -> EnhancementMode {
        self.applied
    }

    pub fn fallen_back(&self) -> bool {
        self.requested != EnhancementMode::Original && self.failed
    }

    pub fn milliseconds(&self) -> f64 {
        self.milliseconds
    }

    pub fn reason(&self) -> &str {
        &self.reason
    }

    pub fn process(&mut self, frame: &mut Nv12Frame) {
        self.applied = EnhancementMode::Original;
        self.milliseconds = 0.0;
        if self.requested == EnhancementMode::Original {
            self.reason = "No additional image filters.".into();
            return;
        }
        if self.failed || !camber_core::valid_capture_dimensions(frame.width, frame.height) {
            return;
        }
        let start = Instant::now();
        apply(frame, self.requested, &mut self.scratch);
        self.applied = self.requested;
        self.reason = "Applied locally on this PC.".into();
        self.milliseconds = start.elapsed().as_secs_f64() * 1000.0;
        if self.budget.observe(self.milliseconds) {
            self.failed = true;
            self.reason = "Processing is slow. Using Original on the next frame; select a preset again or start a new session to retry.".into();
        }
    }
}

const fn natural(mode: EnhancementMode) -> bool {
    matches!(mode, EnhancementMode::Natural)
}

/// Applies a preset in place. `scratch` is reused between frames to avoid allocations.
pub fn apply(frame: &mut Nv12Frame, mode: EnhancementMode, scratch: &mut Vec<u8>) {
    if mode == EnhancementMode::Original {
        return;
    }
    let (w, h) = (frame.width as usize, frame.height as usize);
    scratch.clear();
    scratch.extend_from_slice(&frame.data);
    let (source_y, source_uv) = scratch.split_at(w * h);
    let (target_y, target_uv) = frame.data.split_at_mut(w * h);

    let threshold = if natural(mode) { 0.045 } else { 0.085 };
    let mut weight = [0f32; 256];
    for (d, slot) in weight.iter_mut().enumerate() {
        *slot = (1.0 - (d as f32 / 255.0) / threshold).max(0.001);
    }
    let mix = if natural(mode) { 0.22 } else { 0.58 };
    let low = 16.0 / 255.0;
    let high = 235.0 / 255.0;
    let range = 219.0 / 255.0;

    target_y.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let rows = [y.saturating_sub(1), y, (y + 1).min(h - 1)];
        for x in 0..w {
            let cols = [x.saturating_sub(1), x, (x + 1).min(w - 1)];
            let center = source_y[y * w + x];
            let (mut sum, mut total) = (0f32, 0f32);
            for (j, &ry) in rows.iter().enumerate() {
                let line = &source_y[ry * w..ry * w + w];
                for (i, &cx) in cols.iter().enumerate() {
                    let n = line[cx];
                    let spatial = if i == 1 { 2.0 } else { 1.0 } * if j == 1 { 2.0 } else { 1.0 };
                    let wgt = spatial * weight[usize::from(n.abs_diff(center))];
                    sum += f32::from(n) * wgt;
                    total += wgt;
                }
            }
            let c = f32::from(center) / 255.0;
            let blur = sum / total / 255.0;
            let mut value = c + (blur - c) * mix;
            if natural(mode) {
                value += ((c - blur) * 0.12).clamp(-4.0 / 255.0, 4.0 / 255.0);
                if (low..=high).contains(&value) {
                    let l = (value - low) / range;
                    value += (l * std::f32::consts::TAU).sin() * -0.0015;
                }
            } else if value > low && value < high {
                let l = (value - low) / range;
                let bright = l.powf(0.90) * range + low;
                value = bright.min(value + 12.0 / 255.0);
            }
            row[x] = (value.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }
    });

    if natural(mode) {
        return;
    }
    let (cw, ch) = (w / 2, h / 2);
    target_uv.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let rows = [y.saturating_sub(1), y, (y + 1).min(ch - 1)];
        for x in 0..cw {
            let cols = [x.saturating_sub(1), x, (x + 1).min(cw - 1)];
            let cu = f32::from(source_uv[y * w + 2 * x]);
            let cv = f32::from(source_uv[y * w + 2 * x + 1]);
            let (mut su, mut sv, mut total) = (0f32, 0f32, 0f32);
            for (j, &ry) in rows.iter().enumerate() {
                for (i, &cx) in cols.iter().enumerate() {
                    let nu = f32::from(source_uv[ry * w + 2 * cx]);
                    let nv = f32::from(source_uv[ry * w + 2 * cx + 1]);
                    let distance = ((nu - cu).powi(2) + (nv - cv).powi(2)).sqrt() / 255.0;
                    let spatial = if i == 1 { 2.0 } else { 1.0 } * if j == 1 { 2.0 } else { 1.0 };
                    let wgt = spatial * (1.0 - distance / threshold).max(0.001);
                    su += nu * wgt;
                    sv += nv * wgt;
                    total += wgt;
                }
            }
            row[2 * x] = (cu + (su / total - cu) * 0.45 + 0.5) as u8;
            row[2 * x + 1] = (cv + (sv / total - cv) * 0.45 + 0.5) as u8;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noisy(width: u32, height: u32, base: u8) -> Nv12Frame {
        let mut frame = Nv12Frame::new(width, height);
        let mut seed = 7u32;
        for value in frame.data.iter_mut() {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let noise = ((seed >> 16) % 9) as i16 - 4;
            *value = (i16::from(base) + noise).clamp(0, 255) as u8;
        }
        frame
    }

    fn mean(values: &[u8]) -> f64 {
        values.iter().map(|&v| f64::from(v)).sum::<f64>() / values.len() as f64
    }

    #[test]
    fn original_is_byte_identical() {
        let mut frame = noisy(64, 32, 90);
        let before = frame.data.clone();
        apply(&mut frame, EnhancementMode::Original, &mut Vec::new());
        assert_eq!(frame.data, before);
    }

    #[test]
    fn low_light_brightens_dark_scenes_and_smooths_noise() {
        let mut frame = noisy(128, 64, 40);
        let luma = (128 * 64) as usize;
        let before_mean = mean(&frame.data[..luma]);
        let before_spread = frame.data[..luma].iter().map(|&v| (f64::from(v) - before_mean).abs()).sum::<f64>();
        apply(&mut frame, EnhancementMode::LowLight, &mut Vec::new());
        let after_mean = mean(&frame.data[..luma]);
        let after_spread = frame.data[..luma].iter().map(|&v| (f64::from(v) - after_mean).abs()).sum::<f64>();
        assert!(after_mean > before_mean + 2.0, "brighter: {before_mean} -> {after_mean}");
        assert!(after_mean < before_mean + 13.0, "lift is bounded");
        assert!(after_spread < before_spread, "noise is reduced");
    }

    #[test]
    fn natural_keeps_brightness_and_colour() {
        let mut frame = noisy(128, 64, 120);
        let luma = (128 * 64) as usize;
        let uv_before = frame.data[luma..].to_vec();
        let before = mean(&frame.data[..luma]);
        apply(&mut frame, EnhancementMode::Natural, &mut Vec::new());
        assert!((mean(&frame.data[..luma]) - before).abs() < 2.0);
        assert_eq!(&frame.data[luma..], uv_before.as_slice(), "Natural never alters colour");
    }

    #[test]
    fn edges_survive_smoothing() {
        let mut frame = Nv12Frame::new(64, 64);
        for y in 0..64 {
            for x in 0..64 {
                frame.data[y * 64 + x] = if x < 32 { 30 } else { 220 };
            }
        }
        apply(&mut frame, EnhancementMode::LowLight, &mut Vec::new());
        assert!(frame.data[10 * 64 + 31] < 60 && frame.data[10 * 64 + 32] > 200, "a hard edge stays hard");
    }

    #[test]
    fn budget_needs_three_slow_windows() {
        let mut budget = ProcessingBudget::new(4.0);
        for _ in 0..60 {
            assert!(!budget.observe(10.0));
        }
        let mut fell_back = false;
        for _ in 0..30 {
            fell_back |= budget.observe(10.0);
        }
        assert!(fell_back);
        budget.reset();
        for _ in 0..29 {
            budget.observe(10.0);
        }
        assert!(!budget.observe(1.0), "a window with a healthy 95th percentile clears the streak");
    }

    #[test]
    fn enhancer_reports_its_state() {
        let mut enhancer = Enhancer::default();
        let mut frame = noisy(64, 64, 50);
        enhancer.process(&mut frame);
        assert_eq!(enhancer.applied(), EnhancementMode::Original);
        enhancer.request(EnhancementMode::LowLight);
        assert_eq!(enhancer.reason(), "Selected; applies when video arrives.");
        enhancer.process(&mut frame);
        assert_eq!(enhancer.applied(), EnhancementMode::LowLight);
        assert_eq!(enhancer.reason(), "Applied locally on this PC.");
        assert!(!enhancer.fallen_back());
    }

    #[test]
    fn full_hd_low_light_fits_the_frame_budget_in_release() {
        let mut frame = noisy(1920, 1080, 60);
        let mut scratch = Vec::new();
        apply(&mut frame, EnhancementMode::LowLight, &mut scratch);
        let start = Instant::now();
        for _ in 0..5 {
            apply(&mut frame, EnhancementMode::LowLight, &mut scratch);
        }
        let per_frame = start.elapsed().as_secs_f64() * 1000.0 / 5.0;
        println!("1080p low light: {per_frame:.2} ms");
        if !cfg!(debug_assertions) {
            assert!(per_frame < 20.0, "{per_frame:.2} ms per 1080p frame");
        }
    }
}
