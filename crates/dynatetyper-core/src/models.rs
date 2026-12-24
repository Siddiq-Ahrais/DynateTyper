use serde::{Deserialize, Serialize};

pub const SCHEMA_VERSION: u32 = 2;
pub const DEFAULT_TOGGLE_HOTKEY: &str = "F6";
pub const MAX_ENTRIES_PER_PROFILE: usize = 20;
pub const MAX_MODIFIERS: usize = 3;
pub const MAX_SEQUENCE_STEPS: usize = 500;
pub const MIN_INTERVAL_MS: u64 = 10;
pub const MAX_INTERVAL_MS: u64 = 86_400_000;
pub const MAX_DURATION_MS: u64 = 3_600_000;
pub const MAX_KEY_HOLD_MS: u64 = 60_000;

fn default_clicks_per_trigger() -> u8 {
    1
}
fn default_enabled() -> bool {
    true
}
fn default_schema_version() -> u32 {
    SCHEMA_VERSION
}
fn default_encrypt() -> bool {
    true
}
pub fn default_toggle_hotkey() -> String {
    DEFAULT_TOGGLE_HOTKEY.to_string()
}

pub fn canonical_toggle_hotkey(key: &str) -> Option<&'static str> {
    let trimmed = key.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("Esc")
        || trimmed.eq_ignore_ascii_case("Fn")
        || crate::input::keyboard::is_modifier(trimmed)
    {
        return None;
    }
    crate::input::keyboard::canonical_keys().find(|k| k.eq_ignore_ascii_case(trimmed))
}

pub fn is_valid_toggle_hotkey(key: &str) -> bool {
    canonical_toggle_hotkey(key).is_some()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PositionMode {
    Current,
    Fixed,
}
/// Physical pixels in the virtual desktop, including negative coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyboardTimingMode {
    #[default]
    Fixed,
    Recorded,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyHoldMode {
    #[default]
    Fixed,
    Recorded,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyStep {
    pub keys: Vec<String>,
    /// Delay in ms after this step's key-down before the next step (used in `Recorded` timing mode).
    #[serde(default)]
    pub delay_after_ms: u64,
    /// Recorded physical press-to-release duration in ms (used in `Recorded` hold mode).
    #[serde(default)]
    pub hold_ms: u64,
}
impl KeyStep {
    pub fn new(keys: Vec<String>) -> Self {
        Self {
            keys,
            delay_after_ms: 0,
            hold_ms: 0,
        }
    }
}

pub fn format_step_keys(keys: &[String]) -> String {
    if keys.len() <= 1 {
        keys.first().cloned().unwrap_or_default()
    } else {
        keys.join("+")
    }
}

pub fn format_route(steps: &[KeyStep], timing_mode: KeyboardTimingMode) -> String {
    if steps.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for (idx, step) in steps.iter().enumerate() {
        if idx > 0 {
            out.push('-');
        }
        let label = format_step_keys(&step.keys);
        out.push_str(&label);
        if timing_mode == KeyboardTimingMode::Recorded && idx + 1 < steps.len() {
            let delay = step.delay_after_ms;
            if label.ends_with(|c: char| c.is_ascii_digit()) {
                out.push_str(&format!("({delay})"));
            } else {
                out.push_str(&delay.to_string());
            }
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    Keyboard {
        #[serde(default)]
        keys: Vec<String>,
        #[serde(default)]
        steps: Vec<KeyStep>,
        #[serde(default)]
        timing_mode: KeyboardTimingMode,
        #[serde(default)]
        hold_mode: KeyHoldMode,
        #[serde(default)]
        hold_ms: u64,
    },
    Mouse {
        button: MouseButton,
        #[serde(default = "default_clicks_per_trigger")]
        clicks_per_trigger: u8,
        position_mode: PositionMode,
        #[serde(default)]
        x: i32,
        #[serde(default)]
        y: i32,
    },
}

impl Action {
    pub fn keyboard_single(keys: Vec<String>) -> Self {
        let steps = if keys.is_empty() {
            Vec::new()
        } else {
            vec![KeyStep::new(keys.clone())]
        };
        Self::Keyboard {
            keys,
            steps,
            timing_mode: KeyboardTimingMode::Fixed,
            hold_mode: KeyHoldMode::Fixed,
            hold_ms: 0,
        }
    }

    pub fn keyboard_steps(&self) -> Vec<KeyStep> {
        match self {
            Self::Keyboard { keys, steps, .. } => {
                if !steps.is_empty() {
                    steps.clone()
                } else if !keys.is_empty() {
                    vec![KeyStep::new(keys.clone())]
                } else {
                    Vec::new()
                }
            }
            Self::Mouse { .. } => Vec::new(),
        }
    }

    pub fn keyboard_is_empty(&self) -> bool {
        match self {
            Self::Keyboard { keys, steps, .. } => steps.is_empty() && keys.is_empty(),
            Self::Mouse { .. } => true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    pub interval_ms: u64,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub max_executions: u64,
    #[serde(flatten)]
    pub action: Action,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    #[serde(default)]
    pub entries: Vec<Entry>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub active_profile: String,
    #[serde(default = "default_encrypt")]
    pub encrypt_config: bool,
    #[serde(default = "default_toggle_hotkey")]
    pub toggle_hotkey: String,
    pub profiles: Vec<Profile>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ConfigParseError {
    #[error("Versi skema tidak didukung: {0}")]
    UnsupportedSchema(u32),
    #[error("TOML tidak valid: {0}")]
    InvalidToml(String),
}
#[derive(Deserialize)]
struct LegacyConfig {
    active_profile: String,
    #[serde(default = "default_encrypt")]
    encrypt_config: bool,
    profiles: Vec<LegacyProfile>,
}
#[derive(Deserialize)]
struct LegacyProfile {
    name: String,
    entries: Vec<KeyEntry>,
}
#[derive(Deserialize)]
struct KeyEntry {
    id: String,
    keys: Vec<String>,
    interval_ms: u64,
    duration_ms: u64,
}

pub fn parse_config_toml(raw: &str) -> Result<(AppConfig, bool), ConfigParseError> {
    use ConfigParseError::*;
    let invalid = |e: toml::de::Error| InvalidToml(e.to_string());
    let table: toml::Table = toml::from_str(raw).map_err(invalid)?;
    let version = match table.get("schema_version") {
        None => 1,
        Some(v) => v
            .as_integer()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| InvalidToml("schema_version harus u32".into()))?,
    };
    match version {
        SCHEMA_VERSION => {
            let mut cfg: AppConfig = toml::from_str(raw).map_err(invalid)?;
            cfg.toggle_hotkey = canonical_toggle_hotkey(&cfg.toggle_hotkey)
                .unwrap_or(DEFAULT_TOGGLE_HOTKEY)
                .to_string();
            Ok((cfg, false))
        }
        1 => {
            let legacy: LegacyConfig = toml::from_str(raw).map_err(invalid)?;
            let profiles = legacy
                .profiles
                .into_iter()
                .map(|p| Profile {
                    name: p.name,
                    entries: p
                        .entries
                        .into_iter()
                        .map(|e| Entry {
                            id: e.id,
                            enabled: true,
                            interval_ms: e.interval_ms,
                            duration_ms: e.duration_ms,
                            max_executions: 0,
                            action: Action::Keyboard {
                                keys: e.keys,
                                steps: Vec::new(),
                                timing_mode: KeyboardTimingMode::Fixed,
                                hold_mode: KeyHoldMode::Fixed,
                                hold_ms: 0,
                            },
                        })
                        .collect(),
                })
                .collect();
            Ok((
                AppConfig {
                    schema_version: SCHEMA_VERSION,
                    active_profile: legacy.active_profile,
                    encrypt_config: legacy.encrypt_config,
                    toggle_hotkey: default_toggle_hotkey(),
                    profiles,
                },
                true,
            ))
        }
        v => Err(UnsupportedSchema(v)),
    }
}
impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            active_profile: "Default".to_string(),
            encrypt_config: true,
            toggle_hotkey: default_toggle_hotkey(),
            profiles: vec![Profile {
                name: "Default".to_string(),
                entries: Vec::new(),
            }],
        }
    }
}

impl AppConfig {
    /// Cari profile berdasarkan nama (mutable reference)
    pub fn get_profile_mut(&mut self, name: &str) -> Option<&mut Profile> {
        self.profiles.iter_mut().find(|p| p.name == name)
    }

    /// Cari profile berdasarkan nama (immutable reference)
    pub fn get_profile(&self, name: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.name == name)
    }

    /// Get active profile (mutable)
    pub fn active_profile_mut(&mut self) -> Option<&mut Profile> {
        let name = self.active_profile.clone();
        self.get_profile_mut(&name)
    }

    /// Get active profile (immutable)
    pub fn active_profile(&self) -> Option<&Profile> {
        self.get_profile(&self.active_profile)
    }
}
