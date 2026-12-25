//! The in-process video engine: receive → decode → enhance → reactions → Camber Camera.
//!
//! Two threads do the work. The control thread owns COM, the virtual camera registration and
//! the WebRTC session, and applies the host's commands. The video thread decodes, processes
//! only the newest picture, and publishes it. Every gate the previous engine enforced is kept:
//! frames need consent for their exact generation, must be younger than 250 ms, and stop
//! flowing six seconds after the host's last lease.

use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver as Channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use camber_core::{EnhancementMode, Framing, ReactionKind};
use camber_host::{Media, MediaCommand, MediaEvent};
use parking_lot::Mutex;
use serde_json::json;
use tokio::sync::mpsc::UnboundedSender;

use crate::camera::{self, FrameProof, FrameSink, VirtualCamera};
use crate::effects::Reactions;
use crate::enhance::Enhancer;
use crate::h264::{Decoder, MfThread};
use crate::preview::{self, PreviewImage};
use crate::rtc::{Receiver, RtcEvent, VideoUnit};

const LEASE_LIMIT_MS: u64 = 6_000;
const MAX_FRAME_AGE: Duration = Duration::from_millis(250);
const OWNERSHIP_MESSAGE: &str =
    "Windows could not authorize this camera session. Sharing stopped. Restart Camber. If this continues, update or repair the Windows app.";

/// How the engine reaches the outside world.
pub struct EngineOptions {
    /// Register "Camber Camera" with Windows. Without it frames go nowhere (tests, previews).
    pub register_camera: bool,
    /// Name of the shared frame mapping; defaults to `Global\Camber.<SID>`.
    pub mapping_name: Option<String>,
    /// Addresses to receive video on; defaults to every local IPv4 address.
    pub addresses: Option<Vec<IpAddr>>,
    /// Largest preview the UI wants, in pixels.
    pub preview_size: (u32, u32),
}

impl Default for EngineOptions {
    fn default() -> Self {
        Self { register_camera: true, mapping_name: None, addresses: None, preview_size: (960, 960) }
    }
}

/// The newest picture Windows apps received, for the UI.
#[derive(Default)]
pub struct PreviewFeed {
    image: Mutex<Option<Arc<PreviewImage>>>,
    sequence: AtomicU64,
    camera_in_use: AtomicBool,
}

impl PreviewFeed {
    /// The newest preview and its sequence number; `None` after output stops.
    pub fn latest(&self) -> (u64, Option<Arc<PreviewImage>>) {
        (self.sequence.load(Ordering::SeqCst), self.image.lock().clone())
    }

    /// True while a Windows app is reading Camber Camera.
    pub fn camera_in_use(&self) -> bool {
        self.camera_in_use.load(Ordering::SeqCst)
    }

    fn publish(&self, image: Option<PreviewImage>) {
        let mut slot = self.image.lock();
        if slot.is_none() && image.is_none() {
            return;
        }
        *slot = image.map(Arc::new);
        self.sequence.fetch_add(1, Ordering::SeqCst);
    }
}

#[derive(Default)]
struct Controls {
    generation: i64,
    permitted: bool,
    proof: Option<Arc<FrameProof>>,
    lease: u64,
    mirror: bool,
    fill: bool,
    effects: (bool, bool),
    reaction: Option<(ReactionKind, u64)>,
    enhance: Option<(EnhancementMode, String, i64)>,
    reset: bool,
}

struct Shared {
    controls: Mutex<Controls>,
    sink: Mutex<Option<FrameSink>>,
    events: UnboundedSender<MediaEvent>,
    preview: Arc<PreviewFeed>,
    preview_size: (u32, u32),
}

impl Shared {
    fn emit(&self, event: MediaEvent) {
        let _ = self.events.send(event);
    }

    /// Cuts output at once: no frame of any generation reaches Windows until the next permit.
    fn stop(&self) {
        {
            let mut controls = self.controls.lock();
            controls.permitted = false;
            controls.proof = None;
            controls.reaction = None;
            controls.enhance = None;
            controls.reset = true;
        }
        if let Some(sink) = self.sink.lock().as_mut() {
            sink.disable();
        }
        self.preview.publish(None);
    }
}

enum Control {
    Command(MediaCommand),
    Rtc { generation: i64, event: RtcEvent },
    Keyframe { generation: i64 },
    Exit,
}

enum Work {
    Video { generation: i64, unit: VideoUnit },
    Reset,
    Exit,
}

pub struct MediaEngine {
    control: Mutex<Sender<Control>>,
    available: AtomicBool,
    status: Mutex<String>,
    preview: Arc<PreviewFeed>,
    threads: Mutex<Vec<std::thread::JoinHandle<()>>>,
}

impl MediaEngine {
    /// Starts the engine. Failures are reported through `available()`/`status()`; the host then
    /// fails closed instead of sharing video.
    pub fn start(options: EngineOptions, events: UnboundedSender<MediaEvent>) -> Arc<Self> {
        let preview = Arc::new(PreviewFeed::default());
        let (control_tx, control_rx) = mpsc::channel();
        let engine = Arc::new(Self {
            control: Mutex::new(control_tx.clone()),
            available: AtomicBool::new(false),
            status: Mutex::new("Starting the video engine…".into()),
            preview: preview.clone(),
            threads: Mutex::new(Vec::new()),
        });

        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
        let shared = Arc::new(Shared {
            controls: Mutex::new(Controls { effects: (true, false), ..Controls::default() }),
            sink: Mutex::new(None),
            events,
            preview,
            preview_size: options.preview_size,
        });
        let (video_tx, video_rx) = mpsc::channel::<Work>();
        let video_shared = shared.clone();
        let video_control = control_tx.clone();
        let video = std::thread::Builder::new()
            .name("camber-video".into())
            .spawn(move || video_loop(video_shared, video_rx, video_control))
            .expect("video thread");
        let control = std::thread::Builder::new()
            .name("camber-media".into())
            .spawn(move || control_loop(options, shared, control_rx, control_tx, video_tx, ready_tx))
            .expect("media thread");
        engine.threads.lock().extend([control, video]);

        match ready_rx.recv_timeout(Duration::from_secs(20)) {
            Ok(Ok(())) => {
                engine.available.store(true, Ordering::SeqCst);
                *engine.status.lock() = "Camber Camera is ready.".into();
            }
            Ok(Err(message)) => *engine.status.lock() = message,
            Err(_) => *engine.status.lock() = "The video engine did not start in time. Restart Camber.".into(),
        }
        engine
    }

    pub fn preview(&self) -> Arc<PreviewFeed> {
        self.preview.clone()
    }

    pub fn shutdown(&self) {
        let _ = self.control.lock().send(Control::Exit);
        for thread in self.threads.lock().drain(..) {
            let _ = thread.join();
        }
    }
}

impl Media for MediaEngine {
    fn available(&self) -> bool {
        self.available.load(Ordering::SeqCst)
    }

    fn status(&self) -> String {
        self.status.lock().clone()
    }

    fn send(&self, command: MediaCommand) {
        let _ = self.control.lock().send(Control::Command(command));
    }
}

fn default_addresses() -> Vec<IpAddr> {
    camber_host::network::local_addresses().into_iter().map(|a| IpAddr::V4(a.address)).collect()
}

fn control_loop(
    options: EngineOptions,
    shared: Arc<Shared>,
    commands: Channel<Control>,
    control: Sender<Control>,
    video: Sender<Work>,
    ready: Sender<Result<(), String>>,
) {
    let _mf = match MfThread::enter() {
        Ok(mf) => mf,
        Err(error) => {
            let _ = ready.send(Err(format!("Windows media components are unavailable: {error}")));
            let _ = video.send(Work::Exit);
            return;
        }
    };
    let camera = (|| -> Result<Option<VirtualCamera>, String> {
        let sid = camera::current_user_sid().map_err(|e| format!("Could not identify the Windows user: {e}"))?;
        let mapping = options.mapping_name.clone().unwrap_or_else(|| camera::mapping_name(&sid));
        *shared.sink.lock() = Some(FrameSink::new(mapping.clone(), sid.clone()));
        if !options.register_camera {
            return Ok(None);
        }
        VirtualCamera::start(&mapping, &sid).map(Some).map_err(|e| format!("{e:#}"))
    })();
    let camera = match camera {
        Ok(camera) => {
            let _ = ready.send(Ok(()));
            camera
        }
        Err(message) => {
            let _ = ready.send(Err(message));
            None
        }
    };
    let addresses = options.addresses.clone();
    let mut receiver: Option<(i64, Receiver)> = None;
    let mut last_in_use_check = Instant::now();

    loop {
        let message = match commands.recv_timeout(Duration::from_millis(500)) {
            Ok(message) => message,
            Err(RecvTimeoutError::Timeout) => {
                if last_in_use_check.elapsed() >= Duration::from_millis(500) {
                    last_in_use_check = Instant::now();
                    let active = shared.sink.lock().as_mut().is_some_and(FrameSink::consumer_active);
                    shared.preview.camera_in_use.store(active, Ordering::SeqCst);
                }
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => break,
        };
        match message {
            Control::Exit => break,
            Control::Keyframe { generation } => {
                if let Some((g, session)) = &receiver {
                    if *g == generation {
                        session.request_keyframe();
                    }
                }
            }
            Control::Rtc { generation, event } => match event {
                RtcEvent::Video(_) => {}
                RtcEvent::Connected => {}
                RtcEvent::Closed(reason) => {
                    if receiver.as_ref().is_some_and(|(g, _)| *g == generation) && reason != "Stopped" {
                        receiver = None;
                        tracing::info!("video session {generation} closed: {reason}");
                    }
                }
            },
            Control::Command(command) => match command {
                MediaCommand::Permit { generation } => {
                    if generation <= shared.controls.lock().generation {
                        continue;
                    }
                    receiver = None;
                    shared.stop();
                    let proof = Arc::new(FrameProof::new());
                    {
                        let mut controls = shared.controls.lock();
                        controls.generation = generation;
                        controls.permitted = true;
                        controls.proof = Some(proof.clone());
                        controls.lease = camera::tick();
                    }
                    let _ = video.send(Work::Reset);
                    authorize(&shared, camera.as_ref(), &proof, generation);
                }
                MediaCommand::Stop { generation } => {
                    receiver = None;
                    shared.stop();
                    let mut controls = shared.controls.lock();
                    controls.generation = controls.generation.max(generation);
                    drop(controls);
                    let _ = video.send(Work::Reset);
                }
                MediaCommand::Lease => {
                    let (proof, generation) = {
                        let mut controls = shared.controls.lock();
                        controls.lease = camera::tick();
                        (controls.proof.clone(), controls.generation)
                    };
                    if let Some(proof) = proof {
                        authorize(&shared, camera.as_ref(), &proof, generation);
                    }
                }
                MediaCommand::Offer { sdp, generation } => {
                    {
                        let controls = shared.controls.lock();
                        if !controls.permitted || controls.generation != generation {
                            continue;
                        }
                    }
                    receiver = None;
                    let addresses = addresses.clone().unwrap_or_else(default_addresses);
                    let video = video.clone();
                    let control = control.clone();
                    let result = Receiver::answer(&sdp, &addresses, move |event| match event {
                        RtcEvent::Video(unit) => {
                            let _ = video.send(Work::Video { generation, unit });
                        }
                        other => {
                            let _ = control.send(Control::Rtc { generation, event: other });
                        }
                    });
                    match result {
                        Ok((answer, session)) => {
                            receiver = Some((generation, session));
                            shared.emit(MediaEvent::Answer { sdp: answer, generation });
                        }
                        Err(error) => shared.emit(MediaEvent::Error { message: format!("{error:#}") }),
                    }
                }
                MediaCommand::Candidate { candidate, generation, .. } => {
                    if let Some((g, session)) = &receiver {
                        if *g == generation {
                            session.add_candidate(&candidate);
                        }
                    }
                }
                MediaCommand::Configure(configuration) => {
                    let mut controls = shared.controls.lock();
                    controls.mirror = configuration.output_mirror;
                    controls.fill = configuration.framing == Framing::Fill;
                }
                MediaCommand::Effects { enabled, reduced_motion } => {
                    shared.controls.lock().effects = (enabled, reduced_motion);
                }
                MediaCommand::Reaction { kind, generation } => {
                    let mut controls = shared.controls.lock();
                    if controls.permitted && controls.generation == generation {
                        controls.reaction = Some((kind, camera::tick()));
                    }
                }
                MediaCommand::Enhance { mode, id, generation } => {
                    {
                        let mut controls = shared.controls.lock();
                        if generation < controls.generation || id.len() > 64 {
                            continue;
                        }
                        controls.enhance = Some((mode, id.clone(), generation));
                    }
                    shared.emit(MediaEvent::EnhancementState(json!({
                        "requested": mode as u8, "applied": 0, "reason": "Selected; awaiting a fresh video frame.",
                        "processingMs": 0, "generation": generation, "id": id
                    })));
                }
            },
        }
    }
    drop(receiver);
    shared.stop();
    let _ = video.send(Work::Exit);
    drop(camera);
}

fn authorize(shared: &Shared, camera: Option<&VirtualCamera>, proof: &FrameProof, generation: i64) {
    let Some(camera) = camera else { return };
    if camera.authorize(proof).is_err() {
        shared.stop();
        shared.emit(MediaEvent::OwnershipError { generation, message: OWNERSHIP_MESSAGE.into() });
    }
}

struct Statistics {
    started: Instant,
    frames: u32,
    decode_ms: f64,
}

fn video_loop(shared: Arc<Shared>, work: Channel<Work>, control: Sender<Control>) {
    let _mf = match MfThread::enter() {
        Ok(mf) => mf,
        Err(_) => {
            shared.emit(MediaEvent::Stopped);
            return;
        }
    };
    let mut decoder: Option<(i64, Decoder)> = None;
    let mut enhancer = Enhancer::default();
    let mut enhancement_id = String::new();
    let mut enhancement_report = Instant::now();
    let mut reactions = Reactions::default();
    let mut statistics = Statistics { started: Instant::now(), frames: 0, decode_ms: 0.0 };
    let mut waiting_for_keyframe = true;

    while let Ok(item) = work.recv() {
        let (generation, unit) = match item {
            Work::Exit => break,
            Work::Reset => {
                decoder = None;
                reactions.clear();
                enhancer.new_session();
                waiting_for_keyframe = true;
                continue;
            }
            Work::Video { generation, unit } => (generation, unit),
        };
        let current = shared.controls.lock().generation;
        if generation != current {
            continue;
        }
        if waiting_for_keyframe && !unit.keyframe {
            let _ = control.send(Control::Keyframe { generation });
            continue;
        }
        waiting_for_keyframe = false;
        if decoder.as_ref().is_none_or(|(g, _)| *g != generation) {
            match Decoder::new() {
                Ok(d) => decoder = Some((generation, d)),
                Err(_) => {
                    shared.emit(MediaEvent::Error { message: "The Windows H.264 decoder is unavailable.".into() });
                    continue;
                }
            }
        }
        let Some((_, active)) = decoder.as_mut() else { continue };
        let started = Instant::now();
        let pictures = match active.decode(&unit.data) {
            Ok(pictures) => pictures,
            Err(_) => {
                decoder = None;
                waiting_for_keyframe = true;
                let _ = control.send(Control::Keyframe { generation });
                continue;
            }
        };
        let decode_ms = started.elapsed().as_secs_f64() * 1000.0;
        let Some(mut frame) = pictures.into_iter().last() else { continue };
        statistics.frames += 1;
        statistics.decode_ms += decode_ms;
        if statistics.started.elapsed() >= Duration::from_secs(1) {
            let average = statistics.decode_ms / f64::from(statistics.frames.max(1));
            shared.emit(MediaEvent::DecoderStats(json!({
                "generation": generation, "width": frame.width, "height": frame.height,
                "rotation": unit.rotation, "decodeMs": (average * 100.0).round() / 100.0
            })));
            statistics = Statistics { started: Instant::now(), frames: 0, decode_ms: 0.0 };
        }

        // Only the newest picture is worth processing; older ones were decoded to keep the
        // reference chain intact.
        if unit.received.elapsed() > MAX_FRAME_AGE {
            continue;
        }

        let (permitted, proof, lease, mirror, fill, effects, reaction, enhance) = {
            let mut c = shared.controls.lock();
            if std::mem::take(&mut c.reset) {
                reactions.clear();
            }
            (c.permitted && c.generation == generation, c.proof.clone(), c.lease, c.mirror, c.fill, c.effects, c.reaction.take(), c.enhance.take())
        };
        if !permitted {
            continue;
        }
        if let Some((mode, id, _)) = enhance {
            enhancer.request(mode);
            enhancement_id = id;
            enhancement_report = Instant::now() - Duration::from_secs(5);
        }
        reactions.settings(effects.0, effects.1);
        if let Some((kind, at)) = reaction {
            reactions.trigger(kind, at);
        }

        let was_fallen_back = enhancer.fallen_back();
        enhancer.process(&mut frame);
        if !enhancement_id.is_empty() && (enhancement_report.elapsed() >= Duration::from_secs(1) || enhancer.fallen_back() != was_fallen_back) {
            enhancement_report = Instant::now();
            shared.emit(MediaEvent::EnhancementState(json!({
                "requested": enhancer.requested() as u8, "applied": enhancer.applied() as u8, "reason": enhancer.reason(),
                "processingMs": (enhancer.milliseconds() * 100.0).round() / 100.0, "fallback": enhancer.fallen_back(),
                "generation": generation, "id": enhancement_id
            })));
        }
        let now = camera::tick();
        reactions.render(&mut frame, unit.rotation, mirror, now);

        let tick = camera::tick();
        if tick.saturating_sub(lease) > LEASE_LIMIT_MS || unit.received.elapsed() > MAX_FRAME_AGE {
            continue;
        }
        let Some(proof) = proof else { continue };
        // Re-check consent under the sink lock so a concurrent stop always wins.
        {
            let mut sink = shared.sink.lock();
            let controls = shared.controls.lock();
            if !controls.permitted || controls.generation != generation {
                continue;
            }
            drop(controls);
            if let Some(sink) = sink.as_mut() {
                sink.publish(&frame, unit.rotation, mirror, fill, &proof, tick);
            }
        }
        let (width, height) = shared.preview_size;
        shared.preview.publish(Some(preview::render(&frame, unit.rotation, mirror, width, height)));
        shared.emit(MediaEvent::Frame { generation });
    }
    shared.preview.publish(None);
}
