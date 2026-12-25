//! The WebRTC receiver. The phone offers one H.264 video track; this side answers as an ICE-lite
//! peer with a host candidate on every usable local address, receives over DTLS-SRTP, and hands
//! complete Annex-B access units to the decoder. Loss triggers a picture-loss request so the
//! phone sends a fresh keyframe; transport-wide congestion feedback lets the phone's encoder
//! find the best bitrate the network allows.

use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use str0m::change::SdpOffer;
use str0m::media::{KeyframeRequestKind, Mid};
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, IceConnectionState, Input, Output, Rtc, RtcConfig};

/// One complete coded picture from the phone.
#[derive(Debug)]
pub struct VideoUnit {
    pub data: Vec<u8>,
    /// Clockwise degrees the picture must be turned to stand upright (0, 90, 180 or 270).
    pub rotation: u32,
    pub keyframe: bool,
    pub received: Instant,
}

#[derive(Debug)]
pub enum RtcEvent {
    Connected,
    Video(VideoUnit),
    /// The connection ended; no further events follow.
    Closed(String),
}

enum Inbound {
    Packet { local: SocketAddr, source: SocketAddr, data: Vec<u8>, at: Instant },
    Candidate(String),
    Keyframe,
    Stop,
}

pub fn install_crypto() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| str0m::crypto::from_feature_flags().install_process_default());
}

fn configure(ice_lite: bool) -> RtcConfig {
    RtcConfig::new()
        .set_ice_lite(ice_lite)
        .clear_codecs()
        .enable_h264(true)
        .set_reordering_size_video(60)
        .set_stats_interval(None)
}

/// A running receive session. Dropping it closes the connection.
pub struct Receiver {
    inbound: Sender<Inbound>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Receiver {
    /// Accepts `offer`, binds a UDP socket on each address and returns the answer SDP.
    pub fn answer(offer: &str, addresses: &[IpAddr], events: impl FnMut(RtcEvent) + Send + 'static) -> Result<(String, Self)> {
        install_crypto();
        let offer = SdpOffer::from_sdp_string(offer).context("The phone sent an unreadable video offer")?;
        let mut rtc = configure(true).build(Instant::now());
        let mut sockets = Vec::new();
        for &address in addresses {
            let Ok(socket) = UdpSocket::bind(SocketAddr::new(address, 0)) else { continue };
            let local = socket.local_addr()?;
            if let Ok(candidate) = Candidate::host(local, "udp") {
                if rtc.add_local_candidate(candidate).is_some() {
                    sockets.push(socket);
                }
            }
        }
        if sockets.is_empty() {
            bail!("No local network address is available for video");
        }
        let answer = rtc.sdp_api().accept_offer(offer).context("The video offer is not compatible (H.264 is required)")?;
        let (inbound, receiver) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        for socket in &sockets {
            spawn_reader(socket.try_clone()?, inbound.clone(), stop.clone())?;
        }
        let worker_stop = stop.clone();
        let thread = std::thread::Builder::new()
            .name("camber-rtc".into())
            .spawn(move || {
                let reason = run(rtc, sockets, receiver, events_ref(events));
                worker_stop.store(true, Ordering::SeqCst);
                drop(reason);
            })
            .context("start video receiver")?;
        Ok((answer.to_sdp_string(), Self { inbound, stop, thread: Some(thread) }))
    }

    pub fn add_candidate(&self, candidate: &str) {
        let _ = self.inbound.send(Inbound::Candidate(candidate.to_owned()));
    }

    pub fn request_keyframe(&self) {
        let _ = self.inbound.send(Inbound::Keyframe);
    }
}

impl Drop for Receiver {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.inbound.send(Inbound::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

type Events = Box<dyn FnMut(RtcEvent) + Send>;

fn events_ref(events: impl FnMut(RtcEvent) + Send + 'static) -> Events {
    Box::new(events)
}

fn spawn_reader(socket: UdpSocket, inbound: Sender<Inbound>, stop: Arc<AtomicBool>) -> Result<()> {
    let local = socket.local_addr()?;
    socket.set_read_timeout(Some(Duration::from_millis(200)))?;
    std::thread::Builder::new().name("camber-udp".into()).spawn(move || {
        let mut buffer = vec![0u8; 2048];
        while !stop.load(Ordering::SeqCst) {
            match socket.recv_from(&mut buffer) {
                Ok((size, source)) => {
                    let packet = Inbound::Packet { local, source, data: buffer[..size].to_vec(), at: Instant::now() };
                    if inbound.send(packet).is_err() {
                        return;
                    }
                }
                Err(error) => match error.kind() {
                    // Windows reports ICMP "port unreachable" from an earlier send as a reset.
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::ConnectionReset => {}
                    _ => return,
                },
            }
        }
    })?;
    Ok(())
}

/// Clockwise display rotation from the RTP coordination-of-video-orientation extension.
fn rotation(orientation: Option<str0m::rtp::VideoOrientation>) -> u32 {
    orientation.map_or(0, |o| (o as u32) * 90)
}

fn request_keyframe(rtc: &mut Rtc, mid: Option<Mid>) {
    if let Some(mid) = mid {
        if let Some(mut writer) = rtc.writer(mid) {
            let _ = writer.request_keyframe(None, KeyframeRequestKind::Pli);
        }
    }
}

fn run(mut rtc: Rtc, sockets: Vec<UdpSocket>, inbound: mpsc::Receiver<Inbound>, mut events: Events) -> String {
    let mut mid = None;
    let mut last_keyframe_request = Instant::now() - Duration::from_secs(10);
    loop {
        let deadline = loop {
            match rtc.poll_output() {
                Ok(Output::Timeout(at)) => break at,
                Ok(Output::Transmit(packet)) => {
                    if let Some(socket) = sockets.iter().find(|s| s.local_addr().ok() == Some(packet.source)) {
                        let _ = socket.send_to(&packet.contents, packet.destination);
                    }
                }
                Ok(Output::Event(event)) => match event {
                    Event::Connected => events(RtcEvent::Connected),
                    Event::IceConnectionStateChange(IceConnectionState::Disconnected) => {
                        let reason = "Video connection lost".to_owned();
                        events(RtcEvent::Closed(reason.clone()));
                        return reason;
                    }
                    Event::MediaAdded(added) => {
                        mid = Some(added.mid);
                        request_keyframe(&mut rtc, mid);
                    }
                    Event::MediaData(data) => {
                        mid = Some(data.mid);
                        let keyframe = data.is_keyframe();
                        if !data.contiguous && !keyframe && last_keyframe_request.elapsed() > Duration::from_millis(300) {
                            last_keyframe_request = Instant::now();
                            request_keyframe(&mut rtc, mid);
                        }
                        events(RtcEvent::Video(VideoUnit {
                            data: data.data.to_vec(),
                            rotation: rotation(data.ext_vals.video_orientation),
                            keyframe,
                            received: data.network_time,
                        }));
                    }
                    _ => {}
                },
                Err(error) => {
                    let reason = format!("Video connection failed: {error}");
                    events(RtcEvent::Closed(reason.clone()));
                    return reason;
                }
            }
        };
        let wait = deadline.saturating_duration_since(Instant::now()).min(Duration::from_millis(100));
        let input = match inbound.recv_timeout(wait) {
            Ok(Inbound::Packet { local, source, data, at }) => {
                let Ok(contents) = data.as_slice().try_into() else { continue };
                let input = Input::Receive(at, Receive { proto: Protocol::Udp, source, destination: local, contents });
                if rtc.accepts(&input) {
                    let _ = rtc.handle_input(input);
                }
                continue;
            }
            Ok(Inbound::Candidate(text)) => {
                let text = text.trim().trim_start_matches("a=");
                if let Ok(candidate) = Candidate::from_sdp_string(text) {
                    rtc.add_remote_candidate(candidate);
                }
                continue;
            }
            Ok(Inbound::Keyframe) => {
                if last_keyframe_request.elapsed() > Duration::from_millis(300) {
                    last_keyframe_request = Instant::now();
                    request_keyframe(&mut rtc, mid);
                }
                continue;
            }
            Ok(Inbound::Stop) | Err(RecvTimeoutError::Disconnected) => {
                rtc.disconnect();
                return "Stopped".into();
            }
            Err(RecvTimeoutError::Timeout) => Input::Timeout(Instant::now()),
        };
        if rtc.handle_input(input).is_err() || !rtc.is_alive() {
            let reason = "Video connection closed".to_owned();
            events(RtcEvent::Closed(reason.clone()));
            return reason;
        }
    }
}

/// A software stand-in for the phone: offers H.264 and sends encoded pictures. Used by tests.
pub mod phone {
    use super::*;
    use str0m::change::{SdpAnswer, SdpPendingOffer};
    use str0m::format::Codec;
    use str0m::media::{Direction, MediaKind, MediaTime};
    use str0m::rtp::VideoOrientation;

    pub struct FakePhone {
        rtc: Rtc,
        socket: UdpSocket,
        pending: Option<SdpPendingOffer>,
        mid: Mid,
        connected: bool,
        started: Instant,
    }

    impl FakePhone {
        pub fn new(address: IpAddr) -> Result<(Self, String)> {
            install_crypto();
            let mut rtc = configure(false).build(Instant::now());
            let socket = UdpSocket::bind(SocketAddr::new(address, 0))?;
            socket.set_nonblocking(true)?;
            rtc.add_local_candidate(Candidate::host(socket.local_addr()?, "udp")?);
            let mut change = rtc.sdp_api();
            let mid = change.add_media(MediaKind::Video, Direction::SendOnly, None, None, None);
            let (offer, pending) = change.apply().context("offer")?;
            Ok((Self { rtc, socket, pending: Some(pending), mid, connected: false, started: Instant::now() }, offer.to_sdp_string()))
        }

        pub fn accept(&mut self, answer: &str) -> Result<()> {
            let answer = SdpAnswer::from_sdp_string(answer)?;
            let pending = self.pending.take().context("no pending offer")?;
            self.rtc.sdp_api().accept_answer(pending, answer)?;
            Ok(())
        }

        pub fn connected(&self) -> bool {
            self.connected
        }

        /// Runs the network for up to `budget`; returns how many keyframe requests arrived.
        pub fn pump(&mut self, budget: Duration) -> Result<usize> {
            let end = Instant::now() + budget;
            let mut requests = 0;
            let mut buffer = vec![0u8; 2048];
            loop {
                match self.rtc.poll_output()? {
                    Output::Transmit(packet) => {
                        let _ = self.socket.send_to(&packet.contents, packet.destination);
                        continue;
                    }
                    Output::Event(Event::Connected) => self.connected = true,
                    Output::Event(Event::KeyframeRequest(_)) => requests += 1,
                    Output::Event(_) => {}
                    Output::Timeout(_) => {}
                }
                match self.socket.recv_from(&mut buffer) {
                    Ok((size, source)) => {
                        let input = Input::Receive(
                            Instant::now(),
                            Receive { proto: Protocol::Udp, source, destination: self.socket.local_addr()?, contents: buffer[..size].try_into()? },
                        );
                        self.rtc.handle_input(input)?;
                    }
                    Err(_) => {
                        if Instant::now() >= end {
                            return Ok(requests);
                        }
                        std::thread::sleep(Duration::from_millis(1));
                        self.rtc.handle_input(Input::Timeout(Instant::now()))?;
                    }
                }
            }
        }

        pub fn send(&mut self, access_unit: &[u8], orientation: VideoOrientation) -> Result<()> {
            let mut writer = self.rtc.writer(self.mid).context("not connected")?;
            let pt = writer.payload_params().find(|p| p.spec().codec == Codec::H264).context("no H.264")?.pt();
            let ticks = (self.started.elapsed().as_secs_f64() * 90_000.0) as u64;
            writer = writer.video_orientation(orientation);
            writer.write(pt, Instant::now(), MediaTime::from_90khz(ticks), access_unit.to_vec())?;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::phone::FakePhone;
    use super::*;
    use crate::h264::{Decoder, Encoder, MfThread, Nv12Frame};
    use std::net::Ipv4Addr;
    use str0m::rtp::VideoOrientation;

    fn card(index: u32) -> Nv12Frame {
        let mut frame = Nv12Frame::new(640, 480);
        for y in 100..200 {
            for x in 0..640 {
                frame.data[y * 640 + x] = if (x as u32 + index * 8) % 64 < 32 { 220 } else { 40 };
            }
        }
        frame
    }

    #[test]
    fn a_phone_offer_is_answered_and_video_arrives_decodable() {
        let _mf = MfThread::enter().unwrap();
        let loopback = IpAddr::V4(Ipv4Addr::LOCALHOST);
        let (mut phone, offer) = FakePhone::new(loopback).unwrap();
        assert!(offer.contains("H264"), "the phone offers H.264");
        let (tx, rx) = mpsc::channel();
        let (answer, receiver) = Receiver::answer(&offer, &[loopback], move |event| {
            let _ = tx.send(event);
        })
        .unwrap();
        assert!(answer.contains("a=ice-lite"), "this side is ICE-lite");
        assert!(answer.contains("typ host"), "the answer carries host candidates");
        assert!(!answer.contains("VP8") && !answer.contains("VP9"));
        phone.accept(&answer).unwrap();

        let start = Instant::now();
        while !phone.connected() && start.elapsed() < Duration::from_secs(10) {
            phone.pump(Duration::from_millis(20)).unwrap();
        }
        assert!(phone.connected(), "ICE and DTLS complete");

        let mut encoder = Encoder::new(640, 480, 30, 1_500_000).unwrap();
        let mut decoder = Decoder::new().unwrap();
        let mut pictures = Vec::new();
        let mut rotations = Vec::new();
        let mut connected = false;
        for i in 0..40 {
            for unit in encoder.encode(&card(i)).unwrap() {
                phone.send(&unit, VideoOrientation::Deg270).unwrap();
            }
            phone.pump(Duration::from_millis(15)).unwrap();
            while let Ok(event) = rx.try_recv() {
                match event {
                    RtcEvent::Connected => connected = true,
                    RtcEvent::Video(unit) => {
                        rotations.push(unit.rotation);
                        pictures.extend(decoder.decode(&unit.data).unwrap());
                    }
                    RtcEvent::Closed(reason) => panic!("closed: {reason}"),
                }
            }
        }
        phone.pump(Duration::from_millis(200)).unwrap();
        while let Ok(RtcEvent::Video(unit)) = rx.try_recv() {
            pictures.extend(decoder.decode(&unit.data).unwrap());
        }
        assert!(connected);
        assert!(pictures.len() >= 20, "decoded {} pictures", pictures.len());
        assert_eq!((pictures[0].width, pictures[0].height), (640, 480));
        assert!(rotations.iter().all(|&r| r == 90), "the phone's orientation is carried: {rotations:?}");

        receiver.request_keyframe();
        let requests = phone.pump(Duration::from_millis(300)).unwrap();
        assert!(requests >= 1, "a keyframe request reaches the phone");
        drop(receiver);
    }

    #[test]
    fn unreadable_or_videoless_offers_are_refused() {
        let loopback = IpAddr::V4(Ipv4Addr::LOCALHOST);
        assert!(Receiver::answer("not sdp", &[loopback], |_| {}).is_err());
        assert!(Receiver::answer("v=0\r\n", &[], |_| {}).is_err());
    }

    #[test]
    fn rotation_follows_the_orientation_extension() {
        assert_eq!(rotation(None), 0);
        assert_eq!(rotation(Some(VideoOrientation::Deg0)), 0);
        assert_eq!(rotation(Some(VideoOrientation::Deg270)), 90);
        assert_eq!(rotation(Some(VideoOrientation::Deg180)), 180);
        assert_eq!(rotation(Some(VideoOrientation::Deg90)), 270);
    }
}
