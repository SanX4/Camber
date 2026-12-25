use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: i32 = 1;
pub const MAX_MESSAGE_BYTES: usize = 65_536;
pub const PORT: u16 = 47_771;
/// Landscape and rotated buffers share the 1080p pixel budget of frame ABI 2.
pub const CAPTURE_PIXEL_BUDGET: u64 = 1920 * 1080;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SessionPhase {
    Unpaired,
    AwaitingApproval,
    Ready,
    Streaming,
    Paused,
    Reconnecting,
    Interrupted,
    Stopped,
    Error,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CameraFacing {
    #[default]
    Back,
    Front,
}

impl CameraFacing {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "back" => Some(Self::Back),
            "front" => Some(Self::Front),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Framing {
    #[default]
    Fit,
    Fill,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct VideoMode {
    pub width: i32,
    pub height: i32,
    pub fps: i32,
}

impl VideoMode {
    pub const HD: Self = Self { width: 1280, height: 720, fps: 30 };
    pub const FULL_HD: Self = Self { width: 1920, height: 1080, fps: 30 };

    pub fn is_launch_mode(&self) -> bool {
        *self == Self::HD || *self == Self::FULL_HD
    }

    pub fn for_height(height: i32) -> Option<Self> {
        match height {
            720 => Some(Self::HD),
            1080 => Some(Self::FULL_HD),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Configuration {
    pub camera: CameraFacing,
    pub capture: VideoMode,
    pub output: VideoMode,
    #[serde(default)]
    pub framing: Framing,
    #[serde(default)]
    pub rotation: i32,
    #[serde(default)]
    pub output_mirror: bool,
}

impl Default for Configuration {
    fn default() -> Self {
        Self {
            camera: CameraFacing::Back,
            capture: VideoMode::FULL_HD,
            output: VideoMode::FULL_HD,
            framing: Framing::Fit,
            rotation: 0,
            output_mirror: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSnapshot {
    pub phase: SessionPhase,
    pub device_id: Option<String>,
    pub approved: bool,
    pub privacy_blocked: bool,
    pub generation: i64,
    pub message: String,
    pub configuration: Configuration,
}

impl SessionSnapshot {
    /// Live means consent is current and no privacy boundary blocks output.
    pub fn is_live(&self) -> bool {
        self.approved && !self.privacy_blocked
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    #[serde(alias = "Id")]
    pub id: String,
    #[serde(alias = "Name")]
    pub name: String,
    #[serde(alias = "Platform")]
    pub platform: String,
    #[serde(alias = "PairedAt")]
    pub paired_at: DateTime<Utc>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingPayload {
    pub version: i32,
    pub pc_id: String,
    pub name: String,
    pub endpoint: String,
    pub fingerprint: String,
    pub secret: String,
    /// Serialized with a `Z` suffix so Android 10's `Instant.parse` accepts it.
    pub expires_at: DateTime<Utc>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Bottleneck {
    None,
    Capture,
    Encoder,
    Network,
    Decoder,
    Thermal,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Adaptation {
    pub cause: Bottleneck,
    pub mode: VideoMode,
    pub bitrate: i32,
    pub message: String,
}

/// A configuration request sent to the phone. `payload` is the requested configuration.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Command {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub generation: i64,
    pub payload: Option<Configuration>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Acknowledgment {
    pub id: String,
    pub ok: bool,
    pub generation: i64,
    #[serde(default)]
    pub applied: Option<Configuration>,
    #[serde(default)]
    pub error: Option<String>,
}

impl Acknowledgment {
    pub fn new(id: &str, ok: bool, generation: i64, applied: Option<Configuration>) -> Self {
        Self { id: id.to_owned(), ok, generation, applied, error: None }
    }
}

/// Frame ABI 2 dimension rule: even, each side at most 1920, total within the 1080p budget.
pub fn valid_capture_dimensions(width: u32, height: u32) -> bool {
    width >= 2
        && height >= 2
        && width <= 1920
        && height <= 1920
        && (width | height) & 1 == 0
        && u64::from(width) * u64::from(height) <= CAPTURE_PIXEL_BUDGET
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_serializes_like_protocol_v1() {
        let snapshot = SessionSnapshot {
            phase: SessionPhase::AwaitingApproval,
            device_id: Some("abc".into()),
            approved: false,
            privacy_blocked: false,
            generation: 3,
            message: "Tap Start".into(),
            configuration: Configuration::default(),
        };
        let json = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(json["phase"], "awaitingApproval");
        assert_eq!(json["deviceId"], "abc");
        assert_eq!(json["privacyBlocked"], false);
        assert_eq!(json["configuration"]["camera"], "back");
        assert_eq!(json["configuration"]["capture"]["width"], 1920);
        assert_eq!(json["configuration"]["framing"], "fit");
        assert_eq!(json["configuration"]["outputMirror"], false);
    }

    #[test]
    fn pairing_expiry_uses_z_suffix() {
        let payload = PairingPayload {
            version: 1,
            pc_id: "pc".into(),
            name: "PC".into(),
            endpoint: "https://192.168.1.2:47771".into(),
            fingerprint: "A".repeat(64),
            secret: "B".repeat(64),
            expires_at: DateTime::<Utc>::UNIX_EPOCH,
        };
        let json = serde_json::to_value(&payload).unwrap();
        assert!(json["expiresAt"].as_str().unwrap().ends_with('Z'));
        assert_eq!(json["pcId"], "pc");
    }

    #[test]
    fn devices_from_the_previous_windows_app_still_parse() {
        let legacy = r#"{"Id":"d1","Name":"Galaxy","Platform":"android","PairedAt":"2026-11-10T08:30:00.1234567+00:00"}"#;
        let device: Device = serde_json::from_str(legacy).unwrap();
        assert_eq!(device.name, "Galaxy");
    }

    #[test]
    fn frame_budget_accepts_rotation_but_not_larger_buffers() {
        assert!(valid_capture_dimensions(1920, 1080));
        assert!(valid_capture_dimensions(1080, 1920));
        assert!(!valid_capture_dimensions(1920, 1920));
        assert!(!valid_capture_dimensions(1919, 1080));
        assert!(!valid_capture_dimensions(0, 0));
    }
}
