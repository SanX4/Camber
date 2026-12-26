use serde::Serialize;

use crate::protocol::{Adaptation, Bottleneck, VideoMode};

/// Only measured, local stage metrics. Missing values stay unknown; they are never filled with zeroes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct QualitySample {
    pub capture_fps: Option<f64>,
    pub encode_ms: Option<f64>,
    pub network_rtt_ms: Option<f64>,
    pub decode_ms: Option<f64>,
    pub loss_ratio: Option<f64>,
    pub bitrate_bps: Option<f64>,
    pub encoded_fps: Option<f64>,
    pub thermal_limited: bool,
}

/// Legacy complete stage metrics, kept for the stage-policy checks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StageMetrics {
    pub capture_ms: f64,
    pub encode_ms: f64,
    pub network_rtt_ms: f64,
    pub decode_ms: f64,
    pub loss_ratio: f64,
    pub unique_fps: f64,
    pub thermal_limited: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("Invalid metrics.")]
pub struct InvalidMetrics;

pub const MIN_BITRATE: i32 = 2_000_000;
pub const START_BITRATE: i32 = 8_000_000;
pub const MAX_BITRATE: i32 = 12_000_000;

/// Hysteresis-based quality policy: three poor samples to degrade, thirty healthy ones to recover.
/// Network trouble lowers bitrate; every other bottleneck lowers resolution.
#[derive(Debug, Clone)]
pub struct AdaptiveQuality {
    bad_samples: u32,
    good_samples: u32,
    recovery_cause: Bottleneck,
    preferred: VideoMode,
    mode: VideoMode,
    bitrate: i32,
}

impl Default for AdaptiveQuality {
    fn default() -> Self {
        Self {
            bad_samples: 0,
            good_samples: 0,
            recovery_cause: Bottleneck::None,
            preferred: VideoMode::FULL_HD,
            mode: VideoMode::FULL_HD,
            bitrate: START_BITRATE,
        }
    }
}

impl AdaptiveQuality {
    pub fn mode(&self) -> VideoMode {
        self.mode
    }

    pub fn bitrate(&self) -> i32 {
        self.bitrate
    }

    pub fn prefer(&mut self, maximum: VideoMode) {
        self.preferred = maximum;
        if self.mode.height > maximum.height {
            self.mode = maximum;
        }
    }

    pub fn observe_stages(&mut self, m: StageMetrics) -> Result<Adaptation, InvalidMetrics> {
        let values = [m.capture_ms, m.encode_ms, m.network_rtt_ms, m.decode_ms, m.loss_ratio, m.unique_fps];
        if values.iter().any(|v| !v.is_finite() || *v < 0.0) || m.loss_ratio > 1.0 {
            return Err(InvalidMetrics);
        }
        self.observe(QualitySample {
            capture_fps: Some(if m.capture_ms > 65.0 { 15.0 } else { 30.0 }),
            encode_ms: Some(m.encode_ms),
            network_rtt_ms: Some(m.network_rtt_ms),
            decode_ms: Some(m.decode_ms),
            loss_ratio: Some(m.loss_ratio),
            bitrate_bps: None,
            encoded_fps: Some(m.unique_fps),
            thermal_limited: m.thermal_limited,
        })
    }

    pub fn observe(&mut self, m: QualitySample) -> Result<Adaptation, InvalidMetrics> {
        let values = [m.capture_fps, m.encode_ms, m.network_rtt_ms, m.decode_ms, m.loss_ratio, m.bitrate_bps, m.encoded_fps];
        if values.iter().flatten().any(|v| !v.is_finite() || *v < 0.0) || m.loss_ratio.is_some_and(|l| l > 1.0) {
            return Err(InvalidMetrics);
        }
        let known = values.iter().any(Option::is_some);
        let above = |v: Option<f64>, limit: f64| v.is_some_and(|x| x > limit);
        let cause = if m.thermal_limited {
            Bottleneck::Thermal
        } else if above(m.decode_ms, 28.0) {
            Bottleneck::Decoder
        } else if above(m.encode_ms, 28.0) {
            Bottleneck::Encoder
        } else if m.capture_fps.is_some_and(|f| f < 27.0) {
            Bottleneck::Capture
        } else if above(m.loss_ratio, 0.03) || above(m.network_rtt_ms, 80.0) {
            Bottleneck::Network
        } else {
            Bottleneck::None
        };
        if !known && !m.thermal_limited {
            return Ok(self.adaptation(Bottleneck::None, "Waiting for measured video statistics."));
        }
        if cause != Bottleneck::None {
            self.recovery_cause = cause;
            self.good_samples = 0;
            self.bad_samples += 1;
            if self.bad_samples >= 3 {
                if cause == Bottleneck::Network {
                    self.bitrate = MIN_BITRATE.max((f64::from(self.bitrate) * 0.8) as i32);
                } else {
                    self.mode = VideoMode::HD;
                }
                if cause == Bottleneck::Network && self.bitrate <= 4_000_000 {
                    self.mode = VideoMode::HD;
                }
                self.bad_samples = 0;
            }
        } else {
            self.bad_samples = 0;
            let recovery_known = match self.recovery_cause {
                Bottleneck::Network => m.network_rtt_ms.is_some() && m.loss_ratio.is_some(),
                Bottleneck::Capture => m.capture_fps.is_some(),
                Bottleneck::Encoder => m.encode_ms.is_some(),
                Bottleneck::Decoder => m.decode_ms.is_some(),
                _ => true,
            };
            if !recovery_known {
                self.good_samples = 0;
                return Ok(self.adaptation(Bottleneck::None, "Waiting for recovery measurements. Keeping the current capture quality."));
            }
            self.good_samples += 1;
            if self.good_samples >= 30 {
                self.mode = self.preferred;
                self.bitrate = MAX_BITRATE.min(self.bitrate + 1_000_000);
                self.good_samples = 0;
            }
        }
        let message = match cause {
            Bottleneck::Capture => "Phone camera capture is slow.",
            Bottleneck::Encoder => "Phone video processing is slow.",
            Bottleneck::Decoder => "PC video processing is slow.",
            Bottleneck::Network => "Wi-Fi is congested.",
            Bottleneck::Thermal => "Phone is overheating. Using less demanding video.",
            Bottleneck::None if self.mode.height < self.preferred.height => "Using 720p while measured conditions stabilize.",
            Bottleneck::None => "Connection is healthy.",
        };
        Ok(self.adaptation(cause, message))
    }

    fn adaptation(&self, cause: Bottleneck, message: &str) -> Adaptation {
        Adaptation { cause, mode: self.mode, bitrate: self.bitrate, message: message.to_owned() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stages(capture: f64, encode: f64, rtt: f64, decode: f64, loss: f64, fps: f64) -> StageMetrics {
        StageMetrics {
            capture_ms: capture,
            encode_ms: encode,
            network_rtt_ms: rtt,
            decode_ms: decode,
            loss_ratio: loss,
            unique_fps: fps,
            thermal_limited: false,
        }
    }

    fn sample() -> QualitySample {
        QualitySample::default()
    }

    #[test]
    fn slow_decoder_does_not_cut_network_bitrate() {
        let mut a = AdaptiveQuality::default();
        for _ in 0..3 {
            a.observe_stages(stages(20.0, 10.0, 5.0, 62.0, 0.0, 15.0)).unwrap();
        }
        assert_eq!(a.mode(), VideoMode::HD);
        assert_eq!(a.bitrate(), 8_000_000);
    }

    #[test]
    fn network_congestion_lowers_bitrate() {
        let mut a = AdaptiveQuality::default();
        for _ in 0..3 {
            a.observe_stages(stages(20.0, 10.0, 120.0, 5.0, 0.1, 25.0)).unwrap();
        }
        assert!(a.bitrate() < 8_000_000);
    }

    #[test]
    fn adaptation_rejects_invalid_metrics() {
        assert_eq!(AdaptiveQuality::default().observe_stages(stages(f64::NAN, 0.0, 0.0, 0.0, 0.0, 0.0)), Err(InvalidMetrics));
    }

    #[test]
    fn recovery_has_hysteresis() {
        let mut a = AdaptiveQuality::default();
        for _ in 0..3 {
            a.observe_stages(stages(20.0, 50.0, 5.0, 5.0, 0.0, 15.0)).unwrap();
        }
        for _ in 0..29 {
            a.observe_stages(stages(20.0, 5.0, 5.0, 5.0, 0.0, 30.0)).unwrap();
        }
        assert_eq!(a.mode(), VideoMode::HD);
        a.observe_stages(stages(20.0, 5.0, 5.0, 5.0, 0.0, 30.0)).unwrap();
        assert_eq!(a.mode(), VideoMode::FULL_HD);
    }

    #[test]
    fn unknown_telemetry_cannot_restore_downgraded_capture() {
        let mut p = AdaptiveQuality::default();
        for _ in 0..3 {
            p.observe(QualitySample { encode_ms: Some(50.0), ..sample() }).unwrap();
        }
        for _ in 0..60 {
            p.observe(sample()).unwrap();
        }
        assert_eq!(p.mode(), VideoMode::HD);
    }

    #[test]
    fn requested_720p_maximum_survives_healthy_recovery() {
        let mut p = AdaptiveQuality::default();
        p.prefer(VideoMode::HD);
        for _ in 0..90 {
            p.observe(QualitySample { capture_fps: Some(30.0), ..sample() }).unwrap();
        }
        assert_eq!(p.mode(), VideoMode::HD);
        assert_eq!(p.bitrate(), 11_000_000);
    }

    #[test]
    fn codec_limits_remain_within_the_measured_envelope() {
        let mut p = AdaptiveQuality::default();
        for _ in 0..90 {
            p.observe(QualitySample { network_rtt_ms: Some(150.0), ..sample() }).unwrap();
        }
        assert_eq!(p.bitrate(), 2_000_000);
        assert_eq!(p.mode(), VideoMode::HD);
        for _ in 0..600 {
            p.observe(QualitySample { capture_fps: Some(30.0), network_rtt_ms: Some(20.0), loss_ratio: Some(0.0), ..sample() }).unwrap();
        }
        assert_eq!(p.bitrate(), 12_000_000);
    }

    #[test]
    fn two_poor_samples_do_not_cause_a_downgrade() {
        let mut p = AdaptiveQuality::default();
        for _ in 0..2 {
            p.observe(QualitySample { encode_ms: Some(50.0), ..sample() }).unwrap();
        }
        assert_eq!(p.mode(), VideoMode::FULL_HD);
        p.observe(QualitySample { encode_ms: Some(50.0), ..sample() }).unwrap();
        assert_eq!(p.mode(), VideoMode::HD);
    }

    #[test]
    fn invalid_optional_measurements_are_rejected() {
        assert!(AdaptiveQuality::default().observe(QualitySample { network_rtt_ms: Some(f64::NAN), ..sample() }).is_err());
        assert!(AdaptiveQuality::default().observe(QualitySample { loss_ratio: Some(1.1), ..sample() }).is_err());
    }

    #[test]
    fn missing_network_measurements_cannot_imply_network_recovery() {
        let mut p = AdaptiveQuality::default();
        for _ in 0..3 {
            p.observe(QualitySample { network_rtt_ms: Some(150.0), loss_ratio: Some(0.1), ..sample() }).unwrap();
        }
        let lower = p.bitrate();
        for _ in 0..60 {
            p.observe(QualitySample { capture_fps: Some(30.0), ..sample() }).unwrap();
        }
        assert_eq!(p.bitrate(), lower);
        for _ in 0..30 {
            p.observe(QualitySample { network_rtt_ms: Some(20.0), loss_ratio: Some(0.0), ..sample() }).unwrap();
        }
        assert!(p.bitrate() > lower);
    }
}
