//! Turns the host's status into the words and states the window shows.

use camber_core::{CameraFacing, EnhancementMode, SessionPhase};
use camber_host::HostStatus;
use camber_host::network::{AdapterKind, LocalAddress, NetworkProfile};

#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub headline: String,
    pub detail: String,
    pub badge: &'static str,
    /// 0 neutral, 1 live, 2 warning, 3 danger
    pub tone: i32,
    pub live: bool,
    pub streaming: bool,
    pub paused: bool,
}

pub fn summarize(status: &HostStatus, server_error: Option<&str>) -> Summary {
    let state = &status.state;
    let connected = status.connected_device.is_some();
    let live = state.is_live();
    let summary = |headline: &str, detail: &str, badge, tone| Summary {
        headline: headline.into(),
        detail: detail.into(),
        badge,
        tone,
        live,
        streaming: live && state.phase == SessionPhase::Streaming,
        paused: state.phase == SessionPhase::Paused,
    };
    if let Some(error) = server_error {
        return summary("Camber can't accept phones right now.", error, "ATTENTION", 3);
    }
    if !status.media_available {
        return summary("Camber Camera needs attention.", &status.media_status, "ATTENTION", 3);
    }
    match state.phase {
        SessionPhase::Streaming if live => {
            summary("Your camera is live.", "Choose Camber Camera in Meet, Teams, Zoom, Discord or any app with a camera setting.", "SHARING", 1)
        }
        SessionPhase::Paused => summary("Your camera is paused.", "Nothing is being shared. Resume on your phone when you're ready.", "PAUSED", 2),
        _ if live => summary("Connecting video…", "Your phone approved sharing. The picture appears in a moment.", "CONNECTING", 2),
        // Say why sharing ended (Windows locked, stopped on the phone, ...) until the phone starts again.
        SessionPhase::Stopped | SessionPhase::Interrupted | SessionPhase::Error if connected && !state.message.is_empty() => {
            summary("Sharing stopped.", &state.message, "READY", 4)
        }
        _ if connected => summary("Your phone is ready.", "Tap Start sharing in Camber on your phone. Keep the app open.", "READY", 4),
        SessionPhase::Stopped | SessionPhase::Interrupted | SessionPhase::Error if !state.message.is_empty() => {
            summary("Your camera stays yours.", &state.message, "CAMERA OFF", 0)
        }
        _ if status.devices.is_empty() => {
            summary("A better view starts here.", "Connect your phone, then choose Camber Camera in your meeting app.", "CAMERA OFF", 0)
        }
        _ => summary("Ready when you are.", "Open Camber on your phone. It connects over your local network.", "CAMERA OFF", 0),
    }
}

pub fn enhancement_index(mode: EnhancementMode) -> i32 {
    match mode {
        EnhancementMode::Original => 0,
        EnhancementMode::Natural => 1,
        EnhancementMode::LowLight => 2,
    }
}

pub fn enhancement_mode(index: i32) -> EnhancementMode {
    match index {
        1 => EnhancementMode::Natural,
        2 => EnhancementMode::LowLight,
        _ => EnhancementMode::Original,
    }
}

pub fn enhancement_note(status: &HostStatus, live: bool) -> String {
    let e = &status.quality.enhancement;
    if status.visuals.enhancement == EnhancementMode::Original {
        return "No additional image filters.".into();
    }
    if !live {
        return format!("{} applies when you start sharing.", status.visuals.enhancement.label());
    }
    if e.has_fallback {
        return e.reason.clone();
    }
    if e.applied == status.visuals.enhancement {
        return match e.processing_ms {
            Some(ms) => format!("Applied on this PC · {ms:.1} ms per frame."),
            None => "Applied on this PC.".into(),
        };
    }
    if e.reason.is_empty() { "Waiting for video…".into() } else { e.reason.clone() }
}

pub fn lens_index(facing: CameraFacing) -> i32 {
    if facing == CameraFacing::Front { 1 } else { 0 }
}

pub fn quality_index(height: i32) -> i32 {
    if height >= 1000 { 0 } else { 1 }
}

pub struct Readout {
    pub resolution: String,
    pub framerate: String,
    pub bitrate: String,
    pub processing: String,
}

pub fn readout(status: &HostStatus, streaming: bool) -> Readout {
    if !streaming {
        return Readout { resolution: "—".into(), framerate: "—".into(), bitrate: "—".into(), processing: "—".into() };
    }
    let q = &status.quality;
    let (w, h) = match (q.orientation.decoded_width, q.orientation.decoded_height) {
        (Some(w), Some(h)) => (Some(w), Some(h)),
        _ => (q.actual.encoded_width.or(q.actual.width), q.actual.encoded_height.or(q.actual.height)),
    };
    let resolution = match (w, h) {
        (Some(w), Some(h)) => format!("{}p", w.min(h)),
        _ => "—".into(),
    };
    let fps = q.sample.encoded_fps.or(q.sample.capture_fps).or(q.actual.capture_fps);
    let framerate = fps.map_or("—".into(), |f| format!("{f:.0} fps"));
    let bitrate = q
        .sample
        .bitrate_bps
        .map_or("—".into(), |b| if b >= 1_000_000.0 { format!("{:.1} Mbps", b / 1_000_000.0) } else { format!("{:.0} kbps", b / 1000.0) });
    let processing = q.sample.decode_ms.map_or("—".into(), |d| format!("{d:.1} ms"));
    Readout { resolution, framerate, bitrate, processing }
}

pub fn address_title(address: &LocalAddress) -> String {
    let kind = match address.kind {
        AdapterKind::WiFi => "Wi-Fi",
        AdapterKind::Ethernet => "Ethernet",
        AdapterKind::Virtual => "Virtual adapter",
        AdapterKind::Other => "Network",
    };
    format!("{kind} · {}", address.address)
}

pub fn address_detail(address: &LocalAddress) -> String {
    let profile = match address.profile {
        NetworkProfile::Private => "Private network",
        NetworkProfile::Domain => "Work network",
        NetworkProfile::Public => "Public network · phones may be blocked",
        NetworkProfile::Unknown => "Network profile unknown",
    };
    format!("{} · {profile}", address.adapter)
}

/// `AB12 CD34 EF56 …` — enough of the certificate fingerprint to compare by eye.
pub fn short_fingerprint(fingerprint: &str) -> String {
    let groups: Vec<_> = fingerprint.as_bytes().chunks(4).take(8).map(|c| String::from_utf8_lossy(c).into_owned()).collect();
    format!("Certificate {} …", groups.join(" "))
}

pub fn expiry_label(seconds: i64) -> String {
    if seconds <= 0 { "Expired".into() } else { format!("Expires in {}:{:02}", seconds / 60, seconds % 60) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use camber_core::{EnhancementMode, SessionController, VideoControl, VisualSettings};

    fn status(phase: SessionPhase, approved: bool, connected: bool) -> HostStatus {
        let mut state = SessionController::default().snapshot();
        state.phase = phase;
        state.approved = approved;
        state.privacy_blocked = false;
        HostStatus {
            quality: VideoControl::default().status_for(&state, EnhancementMode::Original),
            state,
            devices: Vec::new(),
            connected_device: connected.then(|| "phone".into()),
            media_available: true,
            media_status: String::new(),
            visuals: VisualSettings::default(),
            gesture_available: false,
            last_reaction: None,
            fingerprint: String::new(),
            port: 47771,
        }
    }

    #[test]
    fn every_session_phase_has_clear_words() {
        assert_eq!(summarize(&status(SessionPhase::Unpaired, false, false), None).headline, "A better view starts here.");
        assert_eq!(summarize(&status(SessionPhase::Ready, false, true), None).badge, "READY");
        let connecting = summarize(&status(SessionPhase::Ready, true, true), None);
        assert_eq!((connecting.badge, connecting.live, connecting.streaming), ("CONNECTING", true, false));
        let live = summarize(&status(SessionPhase::Streaming, true, true), None);
        assert_eq!((live.badge, live.tone, live.streaming), ("SHARING", 1, true));
        assert!(summarize(&status(SessionPhase::Paused, true, true), None).paused);
        let mut broken = status(SessionPhase::Streaming, true, true);
        broken.media_available = false;
        broken.media_status = "Camber Camera is not installed.".into();
        let summary = summarize(&broken, None);
        assert_eq!((summary.tone, summary.detail.as_str()), (3, "Camber Camera is not installed."));
        assert_eq!(summarize(&status(SessionPhase::Ready, false, false), Some("Port 47771 is in use.")).tone, 3);
    }

    #[test]
    fn a_connected_phone_hears_why_sharing_stopped() {
        let mut stopped = status(SessionPhase::Stopped, false, true);
        stopped.state.message = camber_host::Boundary::Locked.message().into();
        let summary = summarize(&stopped, None);
        assert_eq!((summary.headline.as_str(), summary.detail.as_str(), summary.live), ("Sharing stopped.", stopped.state.message.as_str(), false));
        let mut waiting = status(SessionPhase::AwaitingApproval, false, true);
        waiting.state.message = "Tap Start on your phone to approve camera sharing.".into();
        assert_eq!(summarize(&waiting, None).headline, "Your phone is ready.");
    }

    #[test]
    fn labels() {
        assert_eq!(expiry_label(272), "Expires in 4:32");
        assert_eq!(expiry_label(0), "Expired");
        assert_eq!(short_fingerprint("0123456789ABCDEF0123456789ABCDEF0123"), "Certificate 0123 4567 89AB CDEF 0123 4567 89AB CDEF …");
        for i in 0..3 {
            assert_eq!(enhancement_index(enhancement_mode(i)), i);
        }
        assert_eq!(quality_index(1080), 0);
        assert_eq!(quality_index(720), 1);
    }
}
