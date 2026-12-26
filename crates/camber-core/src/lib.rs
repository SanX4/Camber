//! Camber's authoritative policy: consent and session generations, single-use pairing,
//! configuration acknowledgments, reaction gating and adaptive video quality.
//!
//! Everything here is pure, deterministic and free of I/O so it can be tested exhaustively.
//! The wire types serialize exactly like protocol v1 (camelCase fields, camelCase enum names),
//! which keeps the existing Android app compatible.

pub mod clock;
pub mod latest;
pub mod pairing;
pub mod pending;
pub mod protocol;
pub mod quality;
pub mod reactions;
pub mod session;
pub mod settings;
pub mod video_control;

pub use clock::{Clock, ManualClock, SharedClock, SystemClock};
pub use latest::LatestFrame;
pub use pairing::PairingService;
pub use pending::PendingCommands;
pub use protocol::*;
pub use quality::{AdaptiveQuality, QualitySample, StageMetrics};
pub use reactions::{ReactionGate, ReactionKind, ReactionRequests};
pub use session::{SessionController, SessionError};
pub use settings::{EnhancementMode, VisualSettings};
pub use video_control::{AppliedVideoQuality, EnhancementState, QualityRequest, VideoControl, VideoStatus};
