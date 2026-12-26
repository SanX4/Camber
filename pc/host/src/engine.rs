//! The authoritative host: consent, pairing, phone messages, PC commands and media events.
//!
//! Message semantics follow protocol v1 exactly, so the existing Android app works unchanged.

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::time::Instant;

use anyhow::{Result, anyhow, bail};
use chrono::Utc;
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::{Notify, mpsc, watch};

use camber_core::session::messages;
use camber_core::{
    Acknowledgment, CameraFacing, Command, Configuration, Device, EnhancementMode, PROTOCOL_VERSION, PairingPayload, PairingService, PendingCommands,
    ReactionGate, ReactionKind, ReactionRequests, SessionController, SessionSnapshot, VideoControl, VideoMode, VideoStatus, VisualSettings,
};

use crate::media::{Media, MediaCommand, MediaEvent};
use crate::network;
use crate::store::Store;
use crate::tls::Identity;

pub const PHONE_TIMEOUT_MS: i64 = 6_000;

/// One connected phone. Outgoing messages are queued in order; the socket task drains them.
struct PhoneLink {
    device_id: String,
    outgoing: mpsc::Sender<String>,
    abort: Arc<Notify>,
}

pub struct HostConfig {
    pub data_dir: PathBuf,
    pub port: u16,
    pub machine_name: String,
    /// Listen only on loopback. Used by tests so no firewall prompt appears.
    pub loopback_only: bool,
}

/// A Windows event that ends sharing at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Boundary {
    /// Lock, console or remote disconnect, or sleep.
    Locked,
    /// Sign-out or shutdown.
    SigningOut,
}

impl Boundary {
    pub fn message(self) -> &'static str {
        match self {
            Boundary::Locked => "Windows locked or went to sleep. Start again on your phone.",
            Boundary::SigningOut => "Windows is signing out. Camber stopped sharing.",
        }
    }

    /// The reason code the phone receives with `stop`.
    pub fn code(self) -> &'static str {
        match self {
            Boundary::Locked => "windowsLocked",
            Boundary::SigningOut => "windowsSigningOut",
        }
    }
}

impl HostConfig {
    pub fn from_environment() -> Self {
        let port = std::env::var("CAMBER_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(camber_core::PORT);
        // CAMBER_LOOPBACK=1 keeps the listener on this PC only (development and demos).
        let loopback_only = std::env::var("CAMBER_LOOPBACK").is_ok_and(|v| v == "1");
        Self { data_dir: crate::store::default_root(), port, machine_name: machine_name(), loopback_only }
    }
}

pub fn machine_name() -> String {
    std::env::var("COMPUTERNAME").ok().filter(|n| !n.is_empty()).unwrap_or_else(|| "Windows PC".into())
}

/// Everything the interface shows, taken in one consistent read.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostStatus {
    pub state: SessionSnapshot,
    pub devices: Vec<Device>,
    pub connected_device: Option<String>,
    pub media_available: bool,
    pub media_status: String,
    pub quality: VideoStatus,
    pub visuals: VisualSettings,
    pub gesture_available: bool,
    pub last_reaction: Option<ReactionKind>,
    pub fingerprint: String,
    pub port: u16,
}

pub struct Host {
    config: HostConfig,
    store: Store,
    identity: Identity,
    pairing: PairingService,
    session: SessionController,
    visuals: Mutex<VisualSettings>,
    reactions: ReactionGate,
    reaction_requests: ReactionRequests,
    video: VideoControl,
    pending: PendingCommands,
    media: Arc<dyn Media>,
    phone: Mutex<Option<PhoneLink>>,
    gesture_available: AtomicBool,
    session_lease: AtomicBool,
    last_phone_beat: AtomicI64,
    last_reaction: Mutex<Option<ReactionKind>>,
    enhancement_signature: tokio::sync::Mutex<String>,
    visual_gate: tokio::sync::Mutex<()>,
    started: Instant,
    changes: watch::Sender<u64>,
}

fn wire_mode(mode: EnhancementMode) -> &'static str {
    match mode {
        EnhancementMode::Original => "original",
        EnhancementMode::Natural => "natural",
        EnhancementMode::LowLight => "lowLight",
    }
}

fn parse_mode(value: &Value) -> Option<EnhancementMode> {
    match value {
        Value::String(s) => match s.to_ascii_lowercase().as_str() {
            "original" | "0" => Some(EnhancementMode::Original),
            "natural" | "1" => Some(EnhancementMode::Natural),
            "lowlight" | "2" => Some(EnhancementMode::LowLight),
            _ => None,
        },
        Value::Number(n) => n.as_i64().and_then(EnhancementMode::from_i64),
        _ => None,
    }
}

fn parse_reaction(value: Option<&Value>) -> Option<ReactionKind> {
    match value? {
        Value::String(s) => ReactionKind::from_name(s).or_else(|| s.parse::<u8>().ok().and_then(ReactionKind::from_id)),
        Value::Number(n) => n.as_u64().and_then(|v| u8::try_from(v).ok()).and_then(ReactionKind::from_id),
        _ => None,
    }
}

fn generation(message: &Value) -> Result<i64> {
    message.get("generation").and_then(Value::as_i64).ok_or_else(|| anyhow!("generation required"))
}

fn visuals_path(dir: &std::path::Path) -> PathBuf {
    dir.join("visual-settings.json")
}

fn load_visuals(dir: &std::path::Path) -> VisualSettings {
    std::fs::read(visuals_path(dir)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

fn save_visuals(dir: &std::path::Path, settings: &VisualSettings) -> Result<()> {
    let path = visuals_path(dir);
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, serde_json::to_vec(settings)?)?;
    std::fs::rename(temp, path)?;
    Ok(())
}

impl Host {
    pub fn new(config: HostConfig, media: Arc<dyn Media>) -> Result<Arc<Self>> {
        let store = Store::open(&config.data_dir)?;
        let identity = Identity::load_or_create(&store)?;
        let visuals = load_visuals(&config.data_dir);
        let session = SessionController::default();
        session.set_output_mirror(visuals.output_mirror);
        let (changes, _) = watch::channel(0);
        Ok(Arc::new(Self {
            config,
            store,
            identity,
            pairing: PairingService::default(),
            session,
            visuals: Mutex::new(visuals),
            reactions: ReactionGate::default(),
            reaction_requests: ReactionRequests::default(),
            video: VideoControl::default(),
            pending: PendingCommands::default(),
            media,
            phone: Mutex::new(None),
            gesture_available: AtomicBool::new(false),
            session_lease: AtomicBool::new(false),
            last_phone_beat: AtomicI64::new(0),
            last_reaction: Mutex::new(None),
            enhancement_signature: tokio::sync::Mutex::new(String::new()),
            visual_gate: tokio::sync::Mutex::new(()),
            started: Instant::now(),
            changes,
        }))
    }

    pub fn identity(&self) -> &Identity {
        &self.identity
    }

    pub fn port(&self) -> u16 {
        self.config.port
    }

    pub fn loopback_only(&self) -> bool {
        self.config.loopback_only
    }

    pub fn snapshot(&self) -> SessionSnapshot {
        self.session.snapshot()
    }

    /// Resolves whenever something the interface shows may have changed.
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }

    fn changed(&self) {
        self.changes.send_modify(|v| *v = v.wrapping_add(1));
    }

    fn now_ms(&self) -> i64 {
        self.started.elapsed().as_millis() as i64
    }

    pub fn status(&self) -> HostStatus {
        let state = self.session.snapshot();
        let visuals = *self.visuals.lock();
        HostStatus {
            quality: self.video.status_for(&state, visuals.enhancement),
            state,
            devices: self.store.devices(),
            connected_device: self.phone.lock().as_ref().map(|p| p.device_id.clone()),
            media_available: self.media.available(),
            media_status: self.media.status(),
            visuals,
            gesture_available: self.gesture_available.load(Ordering::Relaxed),
            last_reaction: *self.last_reaction.lock(),
            fingerprint: self.identity.fingerprint.clone(),
            port: self.config.port,
        }
    }

    // ---------------------------------------------------------------- phone link

    fn send_phone(&self, message: Value) {
        let phone = self.phone.lock();
        if let Some(link) = phone.as_ref()
            && link.outgoing.try_send(message.to_string()).is_err()
        {
            // A phone that cannot keep up with control messages is disconnected, never buffered without bound.
            link.abort.notify_one();
        }
    }

    fn abort_phone(&self) {
        if let Some(link) = self.phone.lock().as_ref() {
            link.abort.notify_one();
        }
    }

    /// Registers a newly authenticated phone socket and sends its initial state.
    pub(crate) fn phone_connected(&self, device_id: &str, outgoing: mpsc::Sender<String>, abort: Arc<Notify>) -> Result<()> {
        *self.phone.lock() = Some(PhoneLink { device_id: device_id.to_owned(), outgoing, abort });
        self.video.reset();
        self.gesture_available.store(false, Ordering::Relaxed);
        self.session_lease.store(false, Ordering::Relaxed);
        self.last_phone_beat.store(self.now_ms(), Ordering::Relaxed);
        let snapshot = self.session.snapshot();
        if snapshot.device_id.as_deref() != Some(device_id) || !snapshot.approved {
            self.session.pair(device_id)?;
        }
        self.send_phone(json!({"type": "state", "state": self.session.snapshot()}));
        self.send_effects();
        self.changed();
        Ok(())
    }

    pub(crate) fn phone_disconnected(&self) {
        let state = self.session.disconnect();
        self.media.send(MediaCommand::Stop { generation: state.generation });
        *self.phone.lock() = None;
        self.gesture_available.store(false, Ordering::Relaxed);
        self.changed();
    }

    pub fn authenticate(&self, device_id: &str, token: &str) -> bool {
        self.store.authenticate(device_id, token)
    }

    pub fn pair_phone(&self, secret: &str, version: i32, name: &str, platform: &str) -> Result<Option<(Device, String)>> {
        if !self.pairing.consume(secret, version) {
            return Ok(None);
        }
        let enrolled = self.store.add(name, platform)?;
        self.changed();
        Ok(Some(enrolled))
    }

    // ---------------------------------------------------------------- shared actions

    /// Ends consent. `code` tells the phone why, so it can word the stop from its own side;
    /// phones that predate it ignore the field.
    fn privacy_stop(&self, reason: &str, code: &str) {
        let state = self.session.stop(reason);
        self.reactions.reset();
        *self.last_reaction.lock() = None;
        self.pending.clear();
        self.media.send(MediaCommand::Stop { generation: state.generation });
        self.send_phone(json!({"type": "stop", "state": state, "reason": code}));
        self.send_video_settings();
        self.changed();
    }

    fn send_effects(&self) {
        let visuals = *self.visuals.lock();
        let enabled = visuals.reactions_enabled && visuals.gestures_enabled && self.gesture_available.load(Ordering::Relaxed);
        self.send_phone(json!({
            "type": "effects", "enabled": enabled, "generation": self.session.generation(), "reactionResults": true
        }));
    }

    async fn configure_enhancement(&self, force: bool) {
        let mut signature = self.enhancement_signature.lock().await;
        let snapshot = self.session.snapshot();
        let requested = self.visuals.lock().enhancement;
        let next = format!("{}:{}", snapshot.generation, requested as u8);
        if !self.media.available() || (!force && *signature == next) {
            return;
        }
        let id = uuid::Uuid::new_v4().simple().to_string();
        self.video.expect_enhancement(&id, snapshot.generation, requested);
        self.media.send(MediaCommand::Enhance { mode: requested, id, generation: snapshot.generation });
        *signature = next;
    }

    fn send_video_settings(&self) {
        if !self.video.enhancement_controls() {
            return;
        }
        let snapshot = self.session.snapshot();
        let requested = self.visuals.lock().enhancement;
        let enhancement = self.video.enhancement();
        let live = snapshot.is_live();
        let confirmed = enhancement.generation == snapshot.generation && enhancement.requested == requested;
        let actual = self.video.actual();
        let encoded = match (live, actual.encoded_width, actual.encoded_height) {
            (true, Some(w), Some(h)) => format!("Encoded video: {w} × {h}. "),
            _ => String::new(),
        };
        let height = snapshot.configuration.capture.height;
        let capture_info = match (live, actual.width, actual.height) {
            (true, Some(w), Some(h)) => {
                format!("Requested maximum: {height}p at 30 fps. Actual capture: {w} × {h}. {encoded}{}", actual.reason)
            }
            _ => format!("Requested maximum: {height}p at 30 fps. Starts only when you share."),
        };
        let applied = if live && confirmed { enhancement.applied } else { EnhancementMode::Original };
        let reason = if !live {
            "Selected; applies when sharing.".to_owned()
        } else if confirmed {
            enhancement.reason
        } else {
            "Waiting for the video engine to confirm.".to_owned()
        };
        self.send_phone(json!({
            "type": "videoSettings", "generation": snapshot.generation, "requested": wire_mode(requested),
            "applied": wire_mode(applied), "reason": reason, "captureInfo": capture_info, "requestedHeight": height
        }));
    }

    async fn apply_visuals(&self) {
        let visuals = *self.visuals.lock();
        self.session.set_output_mirror(visuals.output_mirror);
        if self.media.available() {
            self.media.send(MediaCommand::Configure(self.session.snapshot().configuration));
            self.media.send(MediaCommand::Effects { enabled: visuals.reactions_enabled, reduced_motion: visuals.reduced_motion });
            self.configure_enhancement(false).await;
        }
        self.send_effects();
    }

    async fn store_enhancement(&self, mode: EnhancementMode) -> Result<()> {
        {
            let _gate = self.visual_gate.lock().await;
            let settings = VisualSettings { enhancement: mode, ..*self.visuals.lock() };
            save_visuals(&self.config.data_dir, &settings)?;
            *self.visuals.lock() = settings;
            self.configure_enhancement(true).await;
        }
        self.send_video_settings();
        self.changed();
        Ok(())
    }

    fn trigger_reaction(&self, kind: Option<ReactionKind>, generation: i64, gesture: bool) -> bool {
        let Some(kind) = kind else { return false };
        let visuals = *self.visuals.lock();
        let allowed = visuals.reactions_enabled && (!gesture || (visuals.gestures_enabled && self.gesture_available.load(Ordering::Relaxed)));
        if !self.reactions.try_trigger(&self.session.snapshot(), generation, allowed) {
            return false;
        }
        self.media.send(MediaCommand::Reaction { kind, generation });
        *self.last_reaction.lock() = Some(kind);
        self.changed();
        true
    }

    // ---------------------------------------------------------------- phone messages

    /// Handles one phone message. An error closes the socket, as the previous host did.
    pub(crate) async fn handle_phone(&self, device_id: &str, message: Value) -> Result<()> {
        self.last_phone_beat.store(self.now_ms(), Ordering::Relaxed);
        let kind = message.get("type").and_then(Value::as_str).ok_or_else(|| anyhow!("type required"))?.to_owned();
        let result = self.dispatch_phone(device_id, &kind, &message).await;
        self.changed();
        result
    }

    async fn dispatch_phone(&self, device_id: &str, kind: &str, message: &Value) -> Result<()> {
        match kind {
            "videoStats" => {
                let blocked = self.pending.is_pending(Utc::now());
                if let Some(request) = self.video.observe(message, &self.session.snapshot(), self.now_ms(), blocked)? {
                    self.send_phone(json!({
                        "type": "quality", "id": request.id, "generation": request.generation,
                        "maxBitrateBps": request.max_bitrate_bps, "capture": request.capture
                    }));
                }
                self.send_video_settings();
            }
            "qualityResult" => self.video.acknowledge(message, &self.session.snapshot()),
            "setEnhancement" => {
                if generation(message)? == self.session.generation()
                    && let Some(mode) = message.get("mode").and_then(parse_mode)
                {
                    self.store_enhancement(mode).await?;
                }
            }
            "capabilities" => {
                self.video.capabilities(message);
                if let Some(lease) = message.get("sessionLease") {
                    self.session_lease.store(lease == &Value::Bool(true), Ordering::Relaxed);
                }
                self.gesture_available.store(message.get("gestureReactions") == Some(&Value::Bool(true)), Ordering::Relaxed);
                self.send_effects();
                self.send_video_settings();
            }
            "reaction" => {
                let reaction_generation = generation(message)?;
                let request_id = message.get("id");
                let rid = request_id.and_then(Value::as_str);
                let current = reaction_generation == self.session.generation();
                let fresh = current && (request_id.is_none() || self.reaction_requests.accept(rid, reaction_generation));
                let accepted = fresh && self.trigger_reaction(parse_reaction(message.get("reaction")), reaction_generation, true);
                if request_id.is_some() {
                    let text =
                        if accepted { "Reaction accepted." } else { "Reaction not started. Check sharing, cooldown and hand-reaction settings." };
                    self.send_phone(json!({
                        "type": "reactionResult", "id": rid, "generation": reaction_generation, "accepted": accepted, "message": text
                    }));
                }
            }
            "approve" => self.approve(device_id, message).await?,
            "offer" | "candidate" => {
                let snapshot = self.session.snapshot();
                if !snapshot.is_live() || generation(message)? != snapshot.generation {
                    return Ok(());
                }
                let g = snapshot.generation;
                if kind == "offer" {
                    let sdp = message.get("sdp").and_then(Value::as_str).ok_or_else(|| anyhow!("sdp required"))?;
                    self.media.send(MediaCommand::Offer { sdp: sdp.to_owned(), generation: g });
                } else {
                    let candidate = message.get("candidate").and_then(Value::as_str).ok_or_else(|| anyhow!("candidate required"))?;
                    self.media.send(MediaCommand::Candidate {
                        candidate: candidate.to_owned(),
                        sdp_mid: message.get("sdpMid").and_then(Value::as_str).map(str::to_owned),
                        sdp_mline_index: message.get("sdpMLineIndex").and_then(Value::as_u64).and_then(|v| u32::try_from(v).ok()),
                        generation: g,
                    });
                }
            }
            "pause" => {
                let out_of_focus = message.get("reason").and_then(Value::as_str) == Some("outOfFocus");
                let (reason, code) =
                    if out_of_focus { ("Out of focus. Camera paused on your phone.", "outOfFocus") } else { (messages::PAUSED, "pausedOnPhone") };
                let state = self.session.pause(reason);
                self.media.send(MediaCommand::Stop { generation: state.generation });
                self.send_phone(json!({"type": "pause", "state": state, "reason": code}));
                self.send_video_settings();
            }
            "stop" => self.privacy_stop("Stopped on your phone. Start again to share.", "stoppedOnPhone"),
            "selectCamera" | "selectQuality" => {
                let snapshot = self.session.snapshot();
                if !snapshot.is_live() || generation(message)? != snapshot.generation {
                    return Ok(());
                }
                let mut selection = snapshot.configuration;
                if kind == "selectCamera" {
                    let Some(camera) = message.get("camera").and_then(Value::as_str).and_then(CameraFacing::parse) else {
                        return Ok(());
                    };
                    selection.camera = camera;
                } else {
                    let height = message.get("height").and_then(Value::as_i64).ok_or_else(|| anyhow!("height required"))?;
                    let Some(mode) = i32::try_from(height).ok().and_then(VideoMode::for_height) else { return Ok(()) };
                    selection.capture = mode;
                }
                self.send_configure(selection, &snapshot);
            }
            "ack" => {
                let ack: Acknowledgment = serde_json::from_value(message.get("ack").cloned().ok_or_else(|| anyhow!("ack required"))?)?;
                if self.pending.consume(&ack, Utc::now()) {
                    let mirror = self.visuals.lock().output_mirror;
                    let ack = Acknowledgment { applied: ack.applied.map(|c| Configuration { output_mirror: mirror, ..c }), ..ack };
                    let applied = self.session.apply_acknowledgment(&ack)?;
                    if ack.ok && ack.generation == applied.generation && !applied.privacy_blocked {
                        self.media.send(MediaCommand::Configure(applied.configuration));
                    }
                    self.send_video_settings();
                }
            }
            "ping" => self.send_phone(json!({"type": "pong", "state": self.session.snapshot()})),
            _ => self.send_phone(json!({"type": "error", "message": "Unsupported command. Update both Camber apps."})),
        }
        Ok(())
    }

    /// Sends a configuration request. While another change is outstanding the request is dropped
    /// rather than ending the session; the phone or PC can simply ask again.
    fn send_configure(&self, selection: Configuration, snapshot: &SessionSnapshot) -> bool {
        let id = uuid::Uuid::new_v4().simple().to_string();
        if self.pending.add_exclusive(&id, snapshot.generation, Utc::now()).is_err() {
            return false;
        }
        let command = Command { id, kind: "configure".into(), generation: snapshot.generation, payload: Some(selection) };
        self.send_phone(json!({"type": "configure", "command": command}));
        true
    }

    async fn approve(&self, device_id: &str, message: &Value) -> Result<()> {
        let requested_generation = message.get("generation").and_then(Value::as_i64);
        if requested_generation != Some(self.session.generation()) {
            self.send_phone(json!({
                "type": "error", "message": "The session changed. Tap Start again on your phone.", "state": self.session.snapshot()
            }));
            return Ok(());
        }
        if !self.session_lease.load(Ordering::Relaxed) {
            self.send_phone(json!({"type": "error", "message": "Update the phone app for secure session monitoring."}));
            return Ok(());
        }
        if !self.media.available() {
            self.send_phone(json!({"type": "error", "message": self.media.status()}));
            return Ok(());
        }
        let camera = match message.get("camera") {
            None => None,
            Some(value) => Some(value.as_str().and_then(CameraFacing::parse).ok_or_else(|| anyhow!("Unknown camera."))?),
        };
        let state = match self.session.approve_request(device_id, requested_generation.unwrap_or_default(), camera) {
            Ok(state) => state,
            Err(_) => {
                self.send_phone(json!({
                    "type": "error", "message": "The session changed. Tap Start again.", "state": self.session.snapshot()
                }));
                return Ok(());
            }
        };
        self.media.send(MediaCommand::Permit { generation: state.generation });
        self.apply_visuals().await;
        self.send_phone(json!({"type": "approved", "state": state}));
        Ok(())
    }

    // ---------------------------------------------------------------- media events

    pub async fn handle_media(&self, event: MediaEvent) {
        match event {
            MediaEvent::Frame { generation } => {
                let was_streaming = self.session.snapshot().phase == camber_core::SessionPhase::Streaming;
                if self.session.accept_frame(generation) && !was_streaming {
                    self.changed();
                }
                return;
            }
            MediaEvent::DecoderStats(data) => {
                let _ = self.video.decoder_statistics(&data, &self.session.snapshot());
            }
            MediaEvent::EnhancementState(data) => {
                let requested = self.visuals.lock().enhancement;
                if self.video.applied_enhancement(&data, &self.session.snapshot(), requested) {
                    self.send_video_settings();
                }
            }
            MediaEvent::OwnershipError { generation, message } => {
                if generation == self.session.generation() {
                    self.privacy_stop(&message, "pcError");
                }
            }
            MediaEvent::Answer { sdp, generation } => {
                self.send_phone(json!({"type": "answer", "sdp": sdp, "generation": generation}));
            }
            MediaEvent::Candidate { candidate, sdp_mid, sdp_mline_index, generation } => {
                self.send_phone(json!({
                    "type": "candidate", "candidate": candidate, "sdpMid": sdp_mid, "sdpMLineIndex": sdp_mline_index, "generation": generation
                }));
            }
            MediaEvent::Error { message } => self.send_phone(json!({"type": "error", "message": message})),
            MediaEvent::Stopped => self.privacy_stop("Media engine stopped. Restart Camber.", "pcError"),
        }
        self.changed();
    }

    /// Once a second: expire silent phones and renew the media lease.
    pub fn tick(&self) {
        let connected = self.phone.lock().is_some();
        if connected && self.now_ms() - self.last_phone_beat.load(Ordering::Relaxed) > PHONE_TIMEOUT_MS {
            self.privacy_stop("Phone connection expired. Sharing stopped.", "connectionExpired");
            self.abort_phone();
        }
        if self.media.available() {
            self.media.send(MediaCommand::Lease);
        }
    }

    // ---------------------------------------------------------------- PC commands

    pub fn create_pairing(&self, address: Ipv4Addr) -> Result<PairingPayload> {
        if address.is_loopback() || !network::is_local_address(address.into()) {
            bail!("Select a local network address.");
        }
        let endpoint = format!("https://{address}:{}", self.config.port);
        Ok(self.pairing.create(self.store.pc_id(), &self.config.machine_name, &endpoint, &self.identity.fingerprint)?)
    }

    pub async fn set_enhancement(&self, mode: EnhancementMode) -> Result<()> {
        self.store_enhancement(mode).await
    }

    /// Updates every visual preference except the image preset, which has its own command so the
    /// phone and the PC can never overwrite each other's choice.
    pub async fn set_visuals(&self, settings: VisualSettings) -> Result<()> {
        {
            let _gate = self.visual_gate.lock().await;
            let settings = VisualSettings { enhancement: self.visuals.lock().enhancement, ..settings };
            save_visuals(&self.config.data_dir, &settings)?;
            *self.visuals.lock() = settings;
            self.apply_visuals().await;
        }
        self.changed();
        Ok(())
    }

    pub fn react(&self, kind: ReactionKind) -> Result<(), &'static str> {
        if self.trigger_reaction(Some(kind), self.session.generation(), false) {
            Ok(())
        } else {
            Err("Start sharing first, enable reactions, and allow four seconds between reactions.")
        }
    }

    pub fn pause(&self) {
        let state = self.session.pause(messages::PAUSED);
        self.media.send(MediaCommand::Stop { generation: state.generation });
        self.send_phone(json!({"type": "pause", "state": state, "reason": "pausedOnPc"}));
        self.send_video_settings();
        self.changed();
    }

    pub fn request_resume(&self) {
        self.send_phone(json!({"type": "resumeRequested"}));
    }

    pub fn stop(&self) {
        self.privacy_stop("Stopped on this PC. Start again on your phone.", "stoppedOnPc");
    }

    pub fn privacy_boundary(&self, boundary: Boundary) {
        self.privacy_stop(boundary.message(), boundary.code());
    }

    pub fn revoke(&self, device_id: &str) -> Result<()> {
        self.store.revoke(device_id)?;
        let active = self.phone.lock().as_ref().is_some_and(|p| p.device_id == device_id);
        if active {
            self.privacy_stop("Pairing was removed on this PC.", "pairingRemoved");
            self.abort_phone();
        }
        self.changed();
        Ok(())
    }

    /// Asks the phone to switch lens or capture quality. Applies only after the phone confirms.
    pub fn request_configuration(&self, camera: Option<CameraFacing>, height: Option<i32>) -> Result<()> {
        let snapshot = self.session.snapshot();
        if !snapshot.is_live() {
            bail!("Start the camera on your phone first.");
        }
        let mut config = snapshot.configuration;
        if let Some(camera) = camera {
            config.camera = camera;
        }
        if let Some(height) = height {
            config.capture = VideoMode::for_height(height).ok_or_else(|| anyhow!("Unsupported quality."))?;
        }
        if !self.send_configure(config, &snapshot) {
            bail!("Wait for your phone to apply the previous change.");
        }
        Ok(())
    }

    pub fn shutdown(&self) {
        self.privacy_stop("Camber closed.", "pcClosed");
        self.abort_phone();
    }

    pub fn protocol_version(&self) -> i32 {
        PROTOCOL_VERSION
    }
}
