use chrono::{DateTime, Duration, Utc};
use parking_lot::Mutex;

use crate::clock::{self, SharedClock};
use crate::protocol::{Acknowledgment, CameraFacing, Configuration, SessionPhase, SessionSnapshot};

pub mod messages {
    pub const CONNECT: &str = "Connect your phone to get started.";
    pub const TAP_START: &str = "Tap Start on your phone to approve camera sharing.";
    pub const APPROVED: &str = "Phone approved. Connecting video…";
    pub const SHARING: &str = "Camera is sharing with this PC.";
    pub const PAUSED: &str = "Camera paused. No live video is being shared.";
    pub const RESUMING: &str = "Resuming camera…";
    pub const STOPPED: &str = "Camera stopped. Start again on your phone.";
    pub const CONNECTION_CLOSED: &str = "Connection closed. Start again on your phone.";
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SessionError {
    #[error("This phone is not selected.")]
    WrongDevice,
    #[error("{0}")]
    InvalidState(&'static str),
    #[error("{0}")]
    Invalid(&'static str),
}

struct Inner {
    state: SessionSnapshot,
    idle_at: Option<DateTime<Utc>>,
}

/// Serialized, authoritative consent state. Every privacy boundary increments the generation,
/// so frames, candidates and acknowledgments from an older generation can never update the session.
pub struct SessionController {
    clock: SharedClock,
    inner: Mutex<Inner>,
}

impl Default for SessionController {
    fn default() -> Self {
        Self::new(clock::system())
    }
}

impl SessionController {
    pub fn new(clock: SharedClock) -> Self {
        Self {
            clock,
            inner: Mutex::new(Inner {
                state: SessionSnapshot {
                    phase: SessionPhase::Unpaired,
                    device_id: None,
                    approved: false,
                    privacy_blocked: false,
                    generation: 0,
                    message: messages::CONNECT.into(),
                    configuration: Configuration::default(),
                },
                idle_at: None,
            }),
        }
    }

    pub fn snapshot(&self) -> SessionSnapshot {
        self.inner.lock().state.clone()
    }

    pub fn generation(&self) -> i64 {
        self.inner.lock().state.generation
    }

    pub fn pair(&self, device_id: &str) -> Result<SessionSnapshot, SessionError> {
        let mut inner = self.inner.lock();
        Self::pair_locked(&mut inner, device_id)?;
        Ok(inner.state.clone())
    }

    fn pair_locked(inner: &mut Inner, device_id: &str) -> Result<(), SessionError> {
        let s = &mut inner.state;
        if s.device_id.as_deref().is_some_and(|d| d != device_id) && s.approved {
            return Err(SessionError::InvalidState("Stop the active phone before selecting another."));
        }
        s.device_id = Some(device_id.to_owned());
        s.phase = SessionPhase::AwaitingApproval;
        s.approved = false;
        s.privacy_blocked = false;
        s.generation += 1;
        s.message = messages::TAP_START.into();
        inner.idle_at = None;
        Ok(())
    }

    pub fn approve(&self, device_id: &str) -> Result<SessionSnapshot, SessionError> {
        let mut inner = self.inner.lock();
        Self::approve_locked(&mut inner, device_id)?;
        Ok(inner.state.clone())
    }

    fn approve_locked(inner: &mut Inner, device_id: &str) -> Result<(), SessionError> {
        Self::require_device(&inner.state, device_id)?;
        let s = &mut inner.state;
        if s.privacy_blocked || s.phase != SessionPhase::AwaitingApproval {
            return Err(SessionError::InvalidState("Request a new session before approving."));
        }
        s.phase = SessionPhase::Ready;
        s.approved = true;
        s.message = messages::APPROVED.into();
        Ok(())
    }

    /// A phone Start request. It must name the generation the phone last saw, so a Start
    /// issued before a Stop can never authorize capture after it.
    pub fn approve_request(
        &self,
        device_id: &str,
        expected_generation: i64,
        requested_camera: Option<CameraFacing>,
    ) -> Result<SessionSnapshot, SessionError> {
        let mut inner = self.inner.lock();
        Self::require_device(&inner.state, device_id)?;
        if inner.state.generation != expected_generation {
            return Err(SessionError::InvalidState("This Start request expired. Tap Start again."));
        }
        if inner.state.phase == SessionPhase::Paused {
            Self::resume_locked(&mut inner, device_id)?;
        } else {
            if matches!(inner.state.phase, SessionPhase::Stopped | SessionPhase::Interrupted) {
                Self::pair_locked(&mut inner, device_id)?;
            }
            Self::approve_locked(&mut inner, device_id)?;
        }
        if let Some(camera) = requested_camera {
            inner.state.configuration.camera = camera;
        }
        Ok(inner.state.clone())
    }

    pub fn accept_frame(&self, generation: i64) -> bool {
        let mut inner = self.inner.lock();
        let s = &mut inner.state;
        if !s.approved
            || s.privacy_blocked
            || generation != s.generation
            || !matches!(s.phase, SessionPhase::Ready | SessionPhase::Streaming | SessionPhase::Reconnecting)
        {
            return false;
        }
        s.phase = SessionPhase::Streaming;
        s.message = messages::SHARING.into();
        true
    }

    pub fn pause(&self, reason: &str) -> SessionSnapshot {
        let mut inner = self.inner.lock();
        let s = &mut inner.state;
        if s.approved {
            s.phase = SessionPhase::Paused;
            s.privacy_blocked = true;
            s.generation += 1;
            s.message = reason.to_owned();
        }
        s.clone()
    }

    pub fn resume_from_phone(&self, device_id: &str) -> Result<SessionSnapshot, SessionError> {
        let mut inner = self.inner.lock();
        Self::resume_locked(&mut inner, device_id)?;
        Ok(inner.state.clone())
    }

    fn resume_locked(inner: &mut Inner, device_id: &str) -> Result<(), SessionError> {
        Self::require_device(&inner.state, device_id)?;
        let s = &mut inner.state;
        if s.phase != SessionPhase::Paused {
            return Err(SessionError::InvalidState("Start a new session on your phone."));
        }
        s.phase = SessionPhase::Ready;
        s.approved = true;
        s.privacy_blocked = false;
        s.generation += 1;
        s.message = messages::RESUMING.into();
        Ok(())
    }

    pub fn stop(&self, reason: &str) -> SessionSnapshot {
        let mut inner = self.inner.lock();
        Self::stop_locked(&mut inner, reason);
        inner.state.clone()
    }

    fn stop_locked(inner: &mut Inner, reason: &str) {
        let s = &mut inner.state;
        s.phase = SessionPhase::Stopped;
        s.approved = false;
        s.privacy_blocked = true;
        s.generation += 1;
        s.message = reason.to_owned();
        inner.idle_at = None;
    }

    /// A closed connection revokes live consent, but never overrides an explicit pause.
    pub fn disconnect(&self) -> SessionSnapshot {
        let mut inner = self.inner.lock();
        if inner.state.is_live() {
            Self::stop_locked(&mut inner, messages::CONNECTION_CLOSED);
        }
        inner.state.clone()
    }

    /// Releases the camera when nobody is watching: no external consumer and no visible preview.
    pub fn tick(&self, external_consumer: bool, preview_visible: bool) -> SessionSnapshot {
        let now = self.clock.now();
        let mut inner = self.inner.lock();
        if !external_consumer && !preview_visible && inner.state.is_live() {
            let idle_at = *inner.idle_at.get_or_insert(now);
            if now - idle_at >= Duration::seconds(5) {
                let s = &mut inner.state;
                s.phase = SessionPhase::Paused;
                s.privacy_blocked = true;
                s.generation += 1;
                s.message = messages::PAUSED.into();
            }
        } else {
            inner.idle_at = None;
        }
        inner.state.clone()
    }

    pub fn apply_acknowledgment(&self, ack: &Acknowledgment) -> Result<SessionSnapshot, SessionError> {
        let mut inner = self.inner.lock();
        let s = &mut inner.state;
        let Some(config) = ack.applied.filter(|_| ack.ok && ack.generation == s.generation && !s.privacy_blocked) else {
            return Ok(s.clone());
        };
        if !config.capture.is_launch_mode()
            || config.output != s.configuration.output
            || !matches!(config.rotation, 0 | 90 | 180 | 270)
        {
            return Err(SessionError::Invalid("Invalid applied configuration."));
        }
        s.configuration = config;
        Ok(s.clone())
    }

    pub fn set_output_mirror(&self, mirror: bool) {
        self.inner.lock().state.configuration.output_mirror = mirror;
    }

    fn require_device(state: &SessionSnapshot, device_id: &str) -> Result<(), SessionError> {
        if state.device_id.as_deref() == Some(device_id) { Ok(()) } else { Err(SessionError::WrongDevice) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::ManualClock;
    use crate::protocol::VideoMode;

    fn active() -> SessionController {
        let s = SessionController::default();
        s.pair("phone").unwrap();
        s.approve("phone").unwrap();
        s
    }

    #[test]
    fn pairing_alone_cannot_authorize_frames() {
        let s = SessionController::default();
        s.pair("phone").unwrap();
        assert!(!s.accept_frame(s.generation()));
    }

    #[test]
    fn only_selected_phone_can_approve() {
        let s = SessionController::default();
        s.pair("phone").unwrap();
        assert_eq!(s.approve("other"), Err(SessionError::WrongDevice));
    }

    #[test]
    fn pause_fences_already_queued_frames() {
        let s = active();
        let g = s.generation();
        assert!(s.accept_frame(g));
        s.pause(messages::PAUSED);
        assert!(!s.accept_frame(g));
        assert!(!s.accept_frame(s.generation()));
    }

    #[test]
    fn disconnect_never_overrides_pause() {
        let s = active();
        s.pause(messages::PAUSED);
        s.disconnect();
        assert_eq!(s.snapshot().phase, SessionPhase::Paused);
    }

    #[test]
    fn stop_requires_new_phone_consent() {
        let s = active();
        s.stop(messages::STOPPED);
        assert!(matches!(s.approve("phone"), Err(SessionError::InvalidState(_))));
        assert!(matches!(s.resume_from_phone("phone"), Err(SessionError::InvalidState(_))));
    }

    #[test]
    fn stale_configuration_ack_is_ignored() {
        let s = active();
        let g = s.generation();
        s.pause(messages::PAUSED);
        let applied = Configuration { camera: CameraFacing::Front, capture: VideoMode::HD, ..Configuration::default() };
        s.apply_acknowledgment(&Acknowledgment::new("1", true, g, Some(applied))).unwrap();
        assert_eq!(s.snapshot().configuration.camera, CameraFacing::Back);
    }

    #[test]
    fn active_phone_cannot_be_replaced() {
        let s = active();
        assert!(matches!(s.pair("other"), Err(SessionError::InvalidState(_))));
    }

    #[test]
    fn disconnect_revokes_current_consent_immediately() {
        let s = active();
        let g = s.generation();
        s.disconnect();
        assert!(!s.accept_frame(g) && s.snapshot().privacy_blocked);
        s.stop(messages::STOPPED);
        assert!(!s.accept_frame(g));
    }

    #[test]
    fn idle_timeout_releases_capture() {
        let c = ManualClock::new();
        let s = SessionController::new(c.clone());
        s.pair("phone").unwrap();
        s.approve("phone").unwrap();
        s.tick(false, false);
        c.advance_secs(5);
        assert_eq!(s.tick(false, false).phase, SessionPhase::Paused);
    }

    #[test]
    fn visible_preview_prevents_idle_pause() {
        let c = ManualClock::new();
        let s = SessionController::new(c.clone());
        s.pair("phone").unwrap();
        s.approve("phone").unwrap();
        s.tick(false, true);
        c.advance_secs(10);
        assert!(s.tick(false, true).approved);
    }

    #[test]
    fn reconnect_approval_expires() {
        let c = ManualClock::new();
        let s = SessionController::new(c.clone());
        s.pair("phone").unwrap();
        s.approve("phone").unwrap();
        s.disconnect();
        c.advance_secs(30);
        assert!(!s.tick(false, true).approved);
    }

    #[test]
    fn late_start_cannot_cross_stop_boundary() {
        let s = SessionController::default();
        s.pair("phone").unwrap();
        let old = s.generation();
        s.stop(messages::STOPPED);
        assert!(s.approve_request("phone", old, None).is_err());
        assert!(!s.snapshot().approved);
    }

    #[test]
    fn fresh_start_can_authorize_a_stopped_session() {
        let s = SessionController::default();
        s.pair("phone").unwrap();
        s.stop(messages::STOPPED);
        let state = s.approve_request("phone", s.generation(), None).unwrap();
        assert!(state.approved && !state.privacy_blocked);
    }

    #[test]
    fn natural_outgoing_view_is_default_and_mirroring_is_explicit() {
        let s = active();
        assert!(!s.snapshot().configuration.output_mirror);
        s.set_output_mirror(true);
        assert!(s.snapshot().configuration.output_mirror);
        s.set_output_mirror(false);
        assert!(!s.snapshot().configuration.output_mirror);
    }

    #[test]
    fn lens_selected_before_start_is_applied_only_with_fresh_consent() {
        let s = SessionController::default();
        s.pair("phone").unwrap();
        let g = s.generation();
        let result = s.approve_request("phone", g, Some(CameraFacing::Front)).unwrap();
        assert!(result.approved && result.configuration.camera == CameraFacing::Front);
        s.stop(messages::STOPPED);
        assert!(s.approve_request("phone", g, Some(CameraFacing::Back)).is_err());
        assert_eq!(s.snapshot().configuration.camera, CameraFacing::Front);
    }

    #[test]
    fn paused_session_resumes_with_a_new_generation() {
        let s = active();
        s.pause(messages::PAUSED);
        let paused = s.generation();
        let resumed = s.approve_request("phone", paused, None).unwrap();
        assert!(resumed.is_live());
        assert!(resumed.generation > paused);
    }

    #[test]
    fn invalid_applied_configuration_is_rejected() {
        let s = active();
        let bad = Configuration { rotation: 45, ..Configuration::default() };
        assert!(s.apply_acknowledgment(&Acknowledgment::new("x", true, s.generation(), Some(bad))).is_err());
    }
}
