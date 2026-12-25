use std::collections::HashSet;

use chrono::{DateTime, Duration, Utc};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::clock::{self, SharedClock};
use crate::protocol::{SessionPhase, SessionSnapshot};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[repr(u8)]
pub enum ReactionKind {
    Hearts = 1,
    ThumbsUp,
    ThumbsDown,
    Balloons,
    Rain,
    Confetti,
    Lasers,
    Fireworks,
}

impl ReactionKind {
    pub const ALL: [Self; 8] = [
        Self::ThumbsUp,
        Self::ThumbsDown,
        Self::Hearts,
        Self::Balloons,
        Self::Confetti,
        Self::Fireworks,
        Self::Rain,
        Self::Lasers,
    ];

    /// Case-insensitive, matching the protocol's camelCase reaction names.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name().eq_ignore_ascii_case(name))
    }

    pub fn from_id(id: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| *kind as u8 == id)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Hearts => "hearts",
            Self::ThumbsUp => "thumbsUp",
            Self::ThumbsDown => "thumbsDown",
            Self::Balloons => "balloons",
            Self::Rain => "rain",
            Self::Confetti => "confetti",
            Self::Lasers => "lasers",
            Self::Fireworks => "fireworks",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Hearts => "Hearts",
            Self::ThumbsUp => "Thumbs up",
            Self::ThumbsDown => "Thumbs down",
            Self::Balloons => "Balloons",
            Self::Rain => "Rain",
            Self::Confetti => "Confetti",
            Self::Lasers => "Lasers",
            Self::Fireworks => "Fireworks",
        }
    }
}

pub const REACTION_COOLDOWN_SECS: i64 = 4;

/// Camera consent and generation fencing apply to every reaction, plus a four-second cooldown.
pub struct ReactionGate {
    clock: SharedClock,
    last: Mutex<Option<DateTime<Utc>>>,
}

impl Default for ReactionGate {
    fn default() -> Self {
        Self::new(clock::system())
    }
}

impl ReactionGate {
    pub fn new(clock: SharedClock) -> Self {
        Self { clock, last: Mutex::new(None) }
    }

    pub fn try_trigger(&self, session: &SessionSnapshot, generation: i64, enabled: bool) -> bool {
        if !enabled
            || !session.is_live()
            || generation != session.generation
            || !matches!(session.phase, SessionPhase::Ready | SessionPhase::Streaming)
        {
            return false;
        }
        let now = self.clock.now();
        let mut last = self.last.lock();
        if last.is_some_and(|previous| now - previous < Duration::seconds(REACTION_COOLDOWN_SECS)) {
            return false;
        }
        *last = Some(now);
        true
    }

    pub fn reset(&self) {
        *self.last.lock() = None;
    }
}

const MAX_REQUEST_IDS: usize = 4096;

/// Bounded, generation-scoped replay protection for phone reaction requests.
#[derive(Default)]
pub struct ReactionRequests {
    inner: Mutex<(i64, HashSet<u128>)>,
}

impl ReactionRequests {
    /// Accepts each 32-hex-digit request ID once per generation. Fails closed when full.
    pub fn accept(&self, id: Option<&str>, generation: i64) -> bool {
        let Some(parsed) = id.filter(|s| s.len() == 32).and_then(|s| u128::from_str_radix(s, 16).ok()) else {
            return false;
        };
        let mut inner = self.inner.lock();
        if inner.0 != generation {
            inner.1.clear();
            inner.0 = generation;
        }
        inner.1.len() < MAX_REQUEST_IDS && inner.1.insert(parsed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::ManualClock;
    use crate::session::{SessionController, messages};

    fn active(clock: SharedClock) -> SessionController {
        let s = SessionController::new(clock);
        s.pair("phone").unwrap();
        s.approve("phone").unwrap();
        s
    }

    fn id() -> String {
        uuid::Uuid::new_v4().simple().to_string()
    }

    #[test]
    fn reaction_requires_current_camera_consent() {
        let gate = ReactionGate::default();
        let s = active(clock::system());
        let snap = s.snapshot();
        assert!(!gate.try_trigger(&snap, snap.generation - 1, true));
        s.pause(messages::PAUSED);
        let snap = s.snapshot();
        assert!(!gate.try_trigger(&snap, snap.generation, true));
    }

    #[test]
    fn reactions_are_bounded_and_disabled_means_disabled() {
        let c = ManualClock::new();
        let gate = ReactionGate::new(c.clone());
        let s = active(c.clone());
        let snap = s.snapshot();
        assert!(!gate.try_trigger(&snap, snap.generation, false));
        assert!(ReactionKind::from_id(99).is_none());
        assert!(gate.try_trigger(&snap, snap.generation, true));
        assert!(!gate.try_trigger(&snap, snap.generation, true));
        c.advance_secs(4);
        assert!(gate.try_trigger(&snap, snap.generation, true));
    }

    #[test]
    fn reaction_ids_reject_replay_and_malformed_requests() {
        let r = ReactionRequests::default();
        let id = id();
        assert!(r.accept(Some(&id), 1));
        assert!(!r.accept(Some(&id), 1));
        assert!(!r.accept(Some("invalid"), 1));
        assert!(!r.accept(None, 1));
        assert!(r.accept(Some(&id), 2));
    }

    #[test]
    fn reaction_id_storage_is_bounded_and_fails_closed() {
        let r = ReactionRequests::default();
        for _ in 0..4096 {
            assert!(r.accept(Some(&id()), 1));
        }
        assert!(!r.accept(Some(&id()), 1));
    }

    #[test]
    fn reaction_ids_cannot_be_replayed_with_different_casing() {
        let r = ReactionRequests::default();
        let id = id();
        assert!(r.accept(Some(&id.to_lowercase()), 1));
        assert!(!r.accept(Some(&id.to_uppercase()), 1));
    }

    #[test]
    fn names_round_trip_case_insensitively() {
        for kind in ReactionKind::ALL {
            assert_eq!(ReactionKind::from_name(kind.name()), Some(kind));
            assert_eq!(ReactionKind::from_name(&kind.name().to_uppercase()), Some(kind));
            assert_eq!(ReactionKind::from_id(kind as u8), Some(kind));
        }
        assert_eq!(ReactionKind::from_name("explode"), None);
    }
}
