//! The boundary between the signaling engine and the video pipeline.
//!
//! The engine only ever talks to media through [`Media`], so the pipeline can run in-process,
//! be replaced in tests, or be missing entirely (the engine then fails closed).

use camber_core::{Configuration, EnhancementMode, ReactionKind};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub enum MediaCommand {
    /// Consent for `generation` was granted: video for it may reach the Windows camera.
    Permit {
        generation: i64,
    },
    /// Revoke output immediately. Frames of `generation` and older are discarded.
    Stop {
        generation: i64,
    },
    Offer {
        sdp: String,
        generation: i64,
    },
    Candidate {
        candidate: String,
        sdp_mid: Option<String>,
        sdp_mline_index: Option<u32>,
        generation: i64,
    },
    Configure(Configuration),
    Effects {
        enabled: bool,
        reduced_motion: bool,
    },
    Reaction {
        kind: ReactionKind,
        generation: i64,
    },
    Enhance {
        mode: EnhancementMode,
        id: String,
        generation: i64,
    },
    /// Proof that the controlling engine is alive. Media stops publishing without it.
    Lease,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MediaEvent {
    Answer {
        sdp: String,
        generation: i64,
    },
    Candidate {
        candidate: String,
        sdp_mid: String,
        sdp_mline_index: u32,
        generation: i64,
    },
    Error {
        message: String,
    },
    /// A frame of `generation` reached the Windows camera.
    Frame {
        generation: i64,
    },
    DecoderStats(Value),
    EnhancementState(Value),
    OwnershipError {
        generation: i64,
        message: String,
    },
    /// The pipeline ended and cannot recover without a restart.
    Stopped,
}

pub trait Media: Send + Sync + 'static {
    fn available(&self) -> bool;
    /// A short, user-facing explanation when media is unavailable or degraded.
    fn status(&self) -> String;
    fn send(&self, command: MediaCommand);
}

/// Media for machines where the video engine could not start. Every Start fails closed.
pub struct Unavailable(pub String);

impl Media for Unavailable {
    fn available(&self) -> bool {
        false
    }

    fn status(&self) -> String {
        self.0.clone()
    }

    fn send(&self, _: MediaCommand) {}
}
