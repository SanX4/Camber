use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum EnhancementMode {
    #[default]
    Original = 0,
    Natural = 1,
    LowLight = 2,
}

impl EnhancementMode {
    pub const ALL: [Self; 3] = [Self::Original, Self::Natural, Self::LowLight];

    pub fn from_i64(value: i64) -> Option<Self> {
        match value {
            0 => Some(Self::Original),
            1 => Some(Self::Natural),
            2 => Some(Self::LowLight),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Original => "Original",
            Self::Natural => "Natural",
            Self::LowLight => "Low light",
        }
    }
}

/// The wire and settings file both carry enhancement as an integer (0, 1 or 2).
impl Serialize for EnhancementMode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(*self as u8)
    }
}

impl<'de> Deserialize<'de> for EnhancementMode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // Unknown values fall back to Original rather than failing the whole settings file.
        let value = i64::deserialize(deserializer)?;
        Ok(Self::from_i64(value).unwrap_or_default())
    }
}

/// Persisted PC-side preferences. The field names match the previous Windows app's
/// `visual-settings.json`, so existing settings carry over.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct VisualSettings {
    pub output_mirror: bool,
    pub preview_mirror: bool,
    pub reactions_enabled: bool,
    pub gestures_enabled: bool,
    pub reduced_motion: bool,
    pub enhancement: EnhancementMode,
}

impl Default for VisualSettings {
    fn default() -> Self {
        Self {
            output_mirror: false,
            preview_mirror: false,
            reactions_enabled: true,
            gestures_enabled: true,
            reduced_motion: false,
            enhancement: EnhancementMode::Original,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_natural_view_and_original_image() {
        let v = VisualSettings::default();
        assert!(!v.preview_mirror && !v.output_mirror);
        assert!(v.reactions_enabled && v.gestures_enabled);
        assert_eq!(v.enhancement, EnhancementMode::Original);
    }

    #[test]
    fn previous_settings_file_loads() {
        let json =
            r#"{"OutputMirror":true,"PreviewMirror":false,"ReactionsEnabled":false,"GesturesEnabled":true,"ReducedMotion":true,"Enhancement":2}"#;
        let v: VisualSettings = serde_json::from_str(json).unwrap();
        assert!(v.output_mirror && !v.reactions_enabled && v.reduced_motion);
        assert_eq!(v.enhancement, EnhancementMode::LowLight);
    }

    #[test]
    fn unknown_enhancement_falls_back_to_original() {
        let v: VisualSettings = serde_json::from_str(r#"{"Enhancement":9}"#).unwrap();
        assert_eq!(v.enhancement, EnhancementMode::Original);
        assert!(v.reactions_enabled, "missing fields take defaults");
    }
}
