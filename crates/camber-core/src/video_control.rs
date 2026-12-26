use parking_lot::Mutex;
use serde::Serialize;
use serde_json::Value;

use crate::protocol::{CAPTURE_PIXEL_BUDGET, SessionSnapshot, VideoMode};
use crate::quality::{AdaptiveQuality, QualitySample};
use crate::settings::EnhancementMode;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TelemetryError {
    #[error("Invalid video statistics.")]
    InvalidNumber,
    #[error("Invalid frame orientation.")]
    InvalidRotation,
    #[error("Video dimensions exceed the frame budget.")]
    OverBudget,
}

/// What the phone reports it is actually sending.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AppliedVideoQuality {
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub capture_fps: Option<f64>,
    pub max_bitrate_bps: Option<i32>,
    pub reason: String,
    pub encoded_width: Option<i32>,
    pub encoded_height: Option<i32>,
}

impl Default for AppliedVideoQuality {
    fn default() -> Self {
        Self {
            width: None,
            height: None,
            capture_fps: None,
            max_bitrate_bps: None,
            reason: "Starting camera…".into(),
            encoded_width: None,
            encoded_height: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct EnhancementState {
    pub requested: EnhancementMode,
    pub applied: EnhancementMode,
    pub reason: String,
    pub processing_ms: Option<f64>,
    pub generation: i64,
    pub has_fallback: bool,
}

impl Default for EnhancementState {
    fn default() -> Self {
        Self::waiting(EnhancementMode::Original, "No additional image filters.", 0)
    }
}

impl EnhancementState {
    fn waiting(requested: EnhancementMode, reason: &str, generation: i64) -> Self {
        Self { requested, applied: EnhancementMode::Original, reason: reason.into(), processing_ms: None, generation, has_fallback: false }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct QualityRequest {
    pub id: String,
    pub generation: i64,
    pub max_bitrate_bps: i32,
    pub capture: VideoMode,
    pub issued_tick: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Orientation {
    pub source_rotation: Option<i32>,
    pub capture_rotation: Option<i32>,
    pub decoded_width: Option<i32>,
    pub decoded_height: Option<i32>,
    pub decoded_rotation: Option<i32>,
}

/// A session-scoped view of the video pipeline for the interface.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct VideoStatus {
    pub actual: AppliedVideoQuality,
    pub sample: QualitySample,
    pub enhancement: EnhancementState,
    pub orientation: Orientation,
}

struct Inner {
    policy: AdaptiveQuality,
    pending: Option<QualityRequest>,
    generation: i64,
    last_sample: i64,
    preferred_height: i32,
    offered_quality: bool,
    rejected_quality: bool,
    actual: AppliedVideoQuality,
    sample: QualitySample,
    enhancement: EnhancementState,
    decode_ms: Option<f64>,
    confirmed_capture: Option<VideoMode>,
    policy_height: i32,
    enhancement_id: String,
    enhancement_generation: i64,
    orientation: Orientation,
    enhancement_controls: bool,
}

impl Default for Inner {
    fn default() -> Self {
        Self {
            policy: AdaptiveQuality::default(),
            pending: None,
            generation: -1,
            last_sample: 0,
            preferred_height: 1080,
            offered_quality: false,
            rejected_quality: false,
            actual: AppliedVideoQuality::default(),
            sample: QualitySample::default(),
            enhancement: EnhancementState::default(),
            decode_ms: None,
            confirmed_capture: None,
            policy_height: 1080,
            enhancement_id: String::new(),
            enhancement_generation: -1,
            orientation: Orientation::default(),
            enhancement_controls: false,
        }
    }
}

/// Authoritative requested and applied video state. Telemetry is optional and bounded:
/// malformed numbers are rejected, and stale generations never change anything.
#[derive(Default)]
pub struct VideoControl {
    inner: Mutex<Inner>,
}

fn number(data: &Value, key: &str, max: f64) -> Result<Option<f64>, TelemetryError> {
    match data.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => match v.as_f64() {
            Some(x) if x.is_finite() && (0.0..=max).contains(&x) => Ok(Some(x)),
            _ => Err(TelemetryError::InvalidNumber),
        },
    }
}

fn rotation(data: &Value, key: &str) -> Result<Option<i32>, TelemetryError> {
    match number(data, key, 270.0)? {
        None => Ok(None),
        Some(v) if [0.0, 90.0, 180.0, 270.0].contains(&v) => Ok(Some(v as i32)),
        Some(_) => Err(TelemetryError::InvalidRotation),
    }
}

fn generation_of(data: &Value) -> Option<i64> {
    data.get("generation").and_then(Value::as_i64)
}

impl VideoControl {
    pub fn enhancement_controls(&self) -> bool {
        self.inner.lock().enhancement_controls
    }

    pub fn actual(&self) -> AppliedVideoQuality {
        self.inner.lock().actual.clone()
    }

    pub fn enhancement(&self) -> EnhancementState {
        self.inner.lock().enhancement.clone()
    }

    pub fn status_for(&self, session: &SessionSnapshot, requested: EnhancementMode) -> VideoStatus {
        let inner = self.inner.lock();
        let live = session.is_live();
        let current = live && inner.generation == session.generation;
        let confirmed = live && inner.enhancement.generation == session.generation && inner.enhancement.requested == requested;
        VideoStatus {
            actual: if current { inner.actual.clone() } else { AppliedVideoQuality::default() },
            sample: if current { inner.sample } else { QualitySample::default() },
            enhancement: if confirmed {
                inner.enhancement.clone()
            } else {
                let reason = if live { "Waiting for the video engine to confirm." } else { "Selected; applies when sharing." };
                EnhancementState::waiting(requested, reason, session.generation)
            },
            orientation: if current { inner.orientation.clone() } else { Orientation::default() },
        }
    }

    pub fn expect_enhancement(&self, id: &str, generation: i64, requested: EnhancementMode) {
        let mut inner = self.inner.lock();
        inner.enhancement_id = id.to_owned();
        inner.enhancement_generation = generation;
        inner.enhancement = EnhancementState::waiting(requested, "Waiting for the video engine to confirm.", generation);
    }

    pub fn capabilities(&self, data: &Value) {
        let mut inner = self.inner.lock();
        inner.offered_quality = data.get("videoQuality") == Some(&Value::Bool(true));
        inner.enhancement_controls = data.get("enhancementControls") == Some(&Value::Bool(true));
    }

    pub fn reset(&self) {
        *self.inner.lock() = Inner::default();
    }

    /// Observes one `videoStats` message. Returns a codec request for the phone when the policy
    /// wants a different bitrate or capture size. `now` is a monotonic millisecond tick.
    pub fn observe(
        &self,
        data: &Value,
        session: &SessionSnapshot,
        now: i64,
        controls_blocked: bool,
    ) -> Result<Option<QualityRequest>, TelemetryError> {
        if !session.is_live() || generation_of(data) != Some(session.generation) {
            return Ok(None);
        }
        let mut guard = self.inner.lock();
        let inner = &mut *guard;
        if inner.generation != session.generation || inner.preferred_height != session.configuration.capture.height {
            inner.generation = session.generation;
            inner.last_sample = 0;
            inner.policy = AdaptiveQuality::default();
            inner.pending = None;
            inner.rejected_quality = false;
            inner.preferred_height = session.configuration.capture.height;
            inner.policy.prefer(session.configuration.capture);
            inner.confirmed_capture = None;
            inner.policy_height = inner.preferred_height;
        }
        if inner.last_sample != 0 && now - inner.last_sample < 800 {
            return Ok(None);
        }
        inner.last_sample = now;
        let width = number(data, "width", 1920.0)?.map(|v| v as i32);
        let height = number(data, "height", 1920.0)?.map(|v| v as i32);
        let (Some(w), Some(h)) = (width, height) else { return Ok(None) };
        if w < 2 || h < 2 || (w | h) & 1 != 0 {
            return Ok(None);
        }
        if (w as u64) * (h as u64) > CAPTURE_PIXEL_BUDGET {
            return Err(TelemetryError::OverBudget);
        }
        let fps = number(data, "captureFps", 240.0)?;
        inner.orientation.source_rotation = rotation(data, "sourceRotation")?;
        inner.orientation.capture_rotation = rotation(data, "rotation")?;
        inner.sample = QualitySample {
            capture_fps: fps,
            encode_ms: number(data, "encodeMs", 10_000.0)?,
            network_rtt_ms: number(data, "networkRttMs", 60_000.0)?,
            decode_ms: inner.decode_ms,
            loss_ratio: number(data, "lossRatio", 1.0)?,
            bitrate_bps: number(data, "bitrateBps", 1e9)?,
            encoded_fps: number(data, "encodedFps", 240.0)?,
            thermal_limited: data.get("thermalLimited") == Some(&Value::Bool(true)),
        };
        let limit = number(data, "maxBitrateBps", 12_000_000.0)?.map(|v| v as i32).filter(|v| *v >= 2_000_000);
        inner.actual.width = width;
        inner.actual.height = height;
        inner.actual.capture_fps = fps;
        inner.actual.max_bitrate_bps = limit;
        inner.actual.encoded_width = number(data, "encodedWidth", 1920.0)?.map(|v| v as i32);
        inner.actual.encoded_height = number(data, "encodedHeight", 1920.0)?.map(|v| v as i32);
        if fps.is_none() && inner.sample.encoded_fps.is_none() {
            return Ok(None);
        }
        let adaptation = inner.policy.observe(inner.sample).map_err(|_| TelemetryError::InvalidNumber)?;
        if inner.policy_height != adaptation.mode.height {
            inner.policy_height = adaptation.mode.height;
            inner.confirmed_capture = None;
        }
        let mode = adaptation.mode;
        let capture_matches = (w == mode.width && h == mode.height) || (h == mode.width && w == mode.height);
        inner.actual.reason =
            if inner.rejected_quality { "Automatic codec controls are unavailable on this phone.".into() } else { adaptation.message.clone() };
        if !inner.offered_quality || inner.rejected_quality || controls_blocked {
            return Ok(None);
        }
        if inner.pending.as_ref().is_some_and(|p| now - p.issued_tick < 4000) {
            return Ok(None);
        }
        if limit == Some(adaptation.bitrate) && (capture_matches || inner.confirmed_capture == Some(mode)) {
            if !capture_matches {
                inner.actual.reason = "The phone provides a different capture size. Your requested maximum is preserved.".into();
            }
            inner.pending = None;
            return Ok(None);
        }
        let request = QualityRequest {
            id: uuid::Uuid::new_v4().simple().to_string(),
            generation: inner.generation,
            max_bitrate_bps: adaptation.bitrate,
            capture: mode,
            issued_tick: now,
        };
        inner.pending = Some(request.clone());
        Ok(Some(request))
    }

    pub fn acknowledge(&self, data: &Value, session: &SessionSnapshot) {
        let mut inner = self.inner.lock();
        let Some(command) = inner.pending.clone() else { return };
        if !session.is_live()
            || command.generation != session.generation
            || generation_of(data) != Some(command.generation)
            || data.get("id").and_then(Value::as_str) != Some(command.id.as_str())
        {
            return;
        }
        if data.get("ok") == Some(&Value::Bool(true)) {
            inner.confirmed_capture = Some(command.capture);
        } else {
            inner.rejected_quality = true;
        }
        inner.pending = None;
    }

    pub fn decoder_statistics(&self, data: &Value, session: &SessionSnapshot) -> Result<(), TelemetryError> {
        if generation_of(data) != Some(session.generation) {
            return Ok(());
        }
        let decode_ms = number(data, "decodeMs", 10_000.0)?;
        let width = number(data, "width", 1920.0)?.map(|v| v as i32);
        let height = number(data, "height", 1920.0)?.map(|v| v as i32);
        let rot = rotation(data, "rotation")?;
        let mut inner = self.inner.lock();
        inner.decode_ms = decode_ms;
        inner.orientation.decoded_width = width;
        inner.orientation.decoded_height = height;
        inner.orientation.decoded_rotation = rot;
        Ok(())
    }

    /// Accepts a processing confirmation only when it matches the outstanding request's ID and generation.
    pub fn applied_enhancement(&self, data: &Value, session: &SessionSnapshot, requested: EnhancementMode) -> bool {
        if generation_of(data) != Some(session.generation) {
            return false;
        }
        let mut inner = self.inner.lock();
        if inner.enhancement_generation != session.generation || data.get("id").and_then(Value::as_str) != Some(inner.enhancement_id.as_str()) {
            return false;
        }
        let Some(mode) = data.get("applied").and_then(Value::as_i64).and_then(EnhancementMode::from_i64) else { return false };
        if data.get("requested").and_then(Value::as_i64) != Some(requested as i64) {
            return false;
        }
        let reason = data.get("reason").and_then(Value::as_str).unwrap_or_default();
        if reason.chars().count() > 256 {
            return false;
        }
        let Ok(processing_ms) = number(data, "processingMs", 60_000.0) else { return false };
        inner.enhancement = EnhancementState {
            requested,
            applied: if session.is_live() { mode } else { EnhancementMode::Original },
            reason: reason.to_owned(),
            processing_ms,
            generation: session.generation,
            has_fallback: data.get("fallback") == Some(&Value::Bool(true)),
        };
        true
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::session::{SessionController, messages};

    fn active() -> SessionController {
        let s = SessionController::default();
        s.pair("phone").unwrap();
        s.approve("phone").unwrap();
        s
    }

    #[test]
    fn enhancement_confirmation_matches_request_id_and_generation() {
        let v = VideoControl::default();
        let session = active();
        let g = session.generation();
        v.expect_enhancement("new", g, EnhancementMode::Natural);
        let old = json!({"generation": g, "id": "old", "requested": 1, "applied": 1, "reason": "Applied", "processingMs": 1.0});
        assert!(!v.applied_enhancement(&old, &session.snapshot(), EnhancementMode::Natural));
        let current = json!({"generation": g, "id": "new", "requested": 1, "applied": 1, "reason": "Applied", "processingMs": 1.0});
        assert!(v.applied_enhancement(&current, &session.snapshot(), EnhancementMode::Natural));
        session.pause(messages::PAUSED);
        assert!(!v.applied_enhancement(&current, &session.snapshot(), EnhancementMode::Natural));
    }

    #[test]
    fn phone_quality_commands_require_advertised_capability_and_consent() {
        let v = VideoControl::default();
        let session = active();
        let g = session.generation();
        let data = json!({"generation": g, "width": 1920, "height": 1080, "captureFps": 30, "maxBitrateBps": 8_000_000, "networkRttMs": 150});
        for i in 1..=3 {
            assert!(v.observe(&data, &session.snapshot(), i * 1000, false).unwrap().is_none());
        }
        v.capabilities(&json!({"videoQuality": true}));
        assert!(v.observe(&data, &session.snapshot(), 4000, false).unwrap().is_some());
        session.pause(messages::PAUSED);
        assert!(v.observe(&data, &session.snapshot(), 5000, false).unwrap().is_none());
    }

    #[test]
    fn malformed_and_excessive_quality_telemetry_is_rejected() {
        let v = VideoControl::default();
        let session = active();
        let data = json!({"generation": session.generation(), "width": 1920, "height": 1080, "captureFps": 30, "lossRatio": 2});
        assert_eq!(v.observe(&data, &session.snapshot(), 1000, false), Err(TelemetryError::InvalidNumber));
    }

    #[test]
    fn portrait_capture_keeps_dimensions_within_the_existing_pixel_budget() {
        let v = VideoControl::default();
        let session = active();
        v.capabilities(&json!({"videoQuality": true}));
        let data = json!({"generation": session.generation(), "width": 1080, "height": 1920, "captureFps": 30, "maxBitrateBps": 8_000_000});
        assert!(v.observe(&data, &session.snapshot(), 1000, false).unwrap().is_none());
        assert_eq!((v.actual().width, v.actual().height), (Some(1080), Some(1920)));
        let large = json!({"generation": session.generation(), "width": 1920, "height": 1920, "captureFps": 30});
        assert_eq!(v.observe(&large, &session.snapshot(), 2000, false), Err(TelemetryError::OverBudget));
    }

    #[test]
    fn acknowledged_closest_capture_size_does_not_restart_capture_repeatedly() {
        let v = VideoControl::default();
        let session = active();
        v.capabilities(&json!({"videoQuality": true}));
        let data = json!({"generation": session.generation(), "width": 1280, "height": 720, "captureFps": 30, "maxBitrateBps": 8_000_000});
        let request = v.observe(&data, &session.snapshot(), 1000, false).unwrap().expect("request");
        v.acknowledge(&json!({"generation": session.generation(), "id": request.id, "ok": true}), &session.snapshot());
        assert!(v.observe(&data, &session.snapshot(), 6000, false).unwrap().is_none());
        assert_eq!(session.snapshot().configuration.capture, VideoMode::FULL_HD);
    }

    #[test]
    fn new_session_status_cannot_display_old_processing_confirmation() {
        let v = VideoControl::default();
        let session = active();
        let g = session.generation();
        v.expect_enhancement("a", g, EnhancementMode::Natural);
        v.applied_enhancement(
            &json!({"generation": g, "id": "a", "requested": 1, "applied": 1, "reason": "Applied", "processingMs": 1.0}),
            &session.snapshot(),
            EnhancementMode::Natural,
        );
        session.pause(messages::PAUSED);
        session.resume_from_phone("phone").unwrap();
        let status = v.status_for(&session.snapshot(), EnhancementMode::Natural);
        assert_eq!(status.enhancement.applied, EnhancementMode::Original);
        assert_eq!(status.sample.capture_fps, None);
    }

    #[test]
    fn rejected_codec_controls_stop_further_requests() {
        let v = VideoControl::default();
        let session = active();
        v.capabilities(&json!({"videoQuality": true}));
        let data = json!({"generation": session.generation(), "width": 1280, "height": 720, "captureFps": 30, "maxBitrateBps": 8_000_000});
        let request = v.observe(&data, &session.snapshot(), 1000, false).unwrap().expect("request");
        v.acknowledge(&json!({"generation": session.generation(), "id": request.id, "ok": false}), &session.snapshot());
        assert!(v.observe(&data, &session.snapshot(), 6000, false).unwrap().is_none());
        assert!(v.actual().reason.contains("unavailable"));
    }
}
