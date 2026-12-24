use crate::position_picker::{PickOutcome, PickTarget};
use dynatetyper_core::{
    config::{ConfigLoadError, ConfigStore},
    conflict::ConflictDetector,
    crypto::KeyStore,
    event::CoreEvent,
    input::keyboard::is_modifier,
    profiles::ProfileService as Profiles,
    *,
};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Level {
    Info,
    Success,
    Warning,
    Error,
}
pub struct Toast {
    pub level: Level,
    pub text: String,
    pub until: Instant,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Confirm {
    DeleteProfile,
    DisableEncryption,
    Reset,
}
#[derive(Debug, PartialEq)]
pub enum Dialog {
    Settings,
    Create(String),
    Confirm(Confirm),
}
#[derive(Debug)]
pub enum Change {
    SaveActive,
    SetHotkey(String),
    Create(String),
    Switch(String),
    EnableEncryption,
    Confirm(Confirm),
}
#[derive(Debug)]
pub enum Command {
    Pick(PickTarget),
    RecordManualKey(String),
    Hide,
    Start,
    Stop,
    Reload,
    Change(Change),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Mouse,
    Keyboard,
}

pub fn split_interval_ms(total_ms: u64) -> (u32, u32, u32, u32) {
    let total = total_ms.clamp(MIN_INTERVAL_MS, MAX_INTERVAL_MS);
    let hours = (total / 3_600_000) as u32;
    let rem = total % 3_600_000;
    let mins = (rem / 60_000) as u32;
    let rem2 = rem % 60_000;
    let secs = (rem2 / 1000) as u32;
    let ms = (rem2 % 1000) as u32;
    (hours, mins, secs, ms)
}

pub fn join_interval_ms(hours: u32, mins: u32, secs: u32, ms: u32) -> u64 {
    let total = (hours as u64)
        .saturating_mul(3_600_000)
        .saturating_add((mins as u64).saturating_mul(60_000))
        .saturating_add((secs as u64).saturating_mul(1000))
        .saturating_add(ms as u64);
    total.clamp(MIN_INTERVAL_MS, MAX_INTERVAL_MS)
}

fn default_mouse_entry() -> Entry {
    Entry {
        id: uuid::Uuid::new_v4().to_string(),
        enabled: true,
        interval_ms: 100,
        duration_ms: 0,
        max_executions: 0,
        action: Action::Mouse {
            button: MouseButton::Left,
            clicks_per_trigger: 1,
            position_mode: PositionMode::Current,
            x: 0,
            y: 0,
        },
    }
}

fn default_keyboard_entry() -> Entry {
    Entry {
        id: uuid::Uuid::new_v4().to_string(),
        enabled: true,
        interval_ms: 100,
        duration_ms: 0,
        max_executions: 0,
        action: Action::Keyboard {
            keys: Vec::new(),
            steps: Vec::new(),
            timing_mode: KeyboardTimingMode::Fixed,
            hold_mode: KeyHoldMode::Fixed,
            hold_ms: 0,
        },
    }
}

fn normalize_keyboard_entry(entry: &mut Entry) {
    if let Action::Keyboard { keys, steps, .. } = &mut entry.action {
        if steps.is_empty() && !keys.is_empty() {
            steps.push(KeyStep::new(keys.clone()));
        }
        sync_legacy_keys(keys, steps);
    }
}

fn sync_legacy_keys(keys: &mut Vec<String>, steps: &[KeyStep]) {
    if steps.len() == 1 {
        *keys = steps[0].keys.clone();
    } else {
        keys.clear();
    }
}

fn entry_has_hotkey(entry: &Entry, hotkey: &str) -> bool {
    entry
        .action
        .keyboard_steps()
        .iter()
        .any(|step| step.keys.iter().any(|k| k.eq_ignore_ascii_case(hotkey)))
}

pub struct AppState {
    pub mode: Mode,
    pub mouse: Entry,
    pub keyboard: Entry,
    pub mouse_repeat_limited: bool,
    pub keyboard_repeat_limited: bool,
    pub mouse_repeat_count: u64,
    pub keyboard_repeat_count: u64,
    pub picking: Option<PickTarget>,
    pub tray_available: bool,
    pub config: AppConfig,
    pub read_only: Option<String>,
    pub running: bool,
    pub finished_entries: HashSet<String>,
    pub capturing: bool,
    pub held: Vec<String>,
    pub live_down: Vec<String>,
    pub capture_backup: Option<Vec<KeyStep>>,
    pub last_recorded_label: Option<String>,
    pub rebinding_hotkey: bool,
    pub dialog: Option<Dialog>,
    pub toast: Option<Toast>,
    pub pending: Option<Command>,
    pub listener_failed: bool,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            mode: Mode::default(),
            mouse: default_mouse_entry(),
            keyboard: default_keyboard_entry(),
            mouse_repeat_limited: false,
            keyboard_repeat_limited: false,
            mouse_repeat_count: 10,
            keyboard_repeat_count: 10,
            picking: None,
            tray_available: false,
            config: AppConfig::default(),
            read_only: None,
            running: false,
            finished_entries: HashSet::new(),
            capturing: false,
            held: Vec::new(),
            live_down: Vec::new(),
            capture_backup: None,
            last_recorded_label: None,
            rebinding_hotkey: false,
            dialog: None,
            toast: None,
            pending: None,
            listener_failed: false,
        }
    }
}

impl AppState {
    pub fn editable(&self) -> bool {
        self.read_only.is_none() && !self.running && self.picking.is_none()
    }

    fn load_active_entries(&mut self) {
        let profile = self.config.active_profile();
        self.mouse = profile
            .and_then(|p| {
                p.entries
                    .iter()
                    .find(|e| matches!(e.action, Action::Mouse { .. }))
                    .cloned()
            })
            .unwrap_or_else(default_mouse_entry);
        self.keyboard = profile
            .and_then(|p| {
                p.entries
                    .iter()
                    .find(|e| matches!(e.action, Action::Keyboard { .. }))
                    .cloned()
            })
            .unwrap_or_else(default_keyboard_entry);
        normalize_keyboard_entry(&mut self.keyboard);
        self.last_recorded_label = self
            .keyboard_steps()
            .last()
            .map(|s| format_step_keys(&s.keys));
        self.mouse_repeat_limited = self.mouse.max_executions > 0;
        self.mouse_repeat_count = if self.mouse.max_executions > 0 {
            self.mouse.max_executions
        } else {
            10
        };
        self.keyboard_repeat_limited = self.keyboard.max_executions > 0;
        self.keyboard_repeat_count = if self.keyboard.max_executions > 0 {
            self.keyboard.max_executions
        } else {
            10
        };
    }

    pub fn sync_active_to_config(&self, next: &mut AppConfig) {
        let hotkey = next.toggle_hotkey.clone();
        let Some(profile) = next.active_profile_mut() else {
            return;
        };
        if let Some(existing) = profile
            .entries
            .iter_mut()
            .find(|e| matches!(e.action, Action::Mouse { .. }))
        {
            *existing = self.mouse.clone();
        } else {
            profile.entries.push(self.mouse.clone());
        }
        let has_steps = !self.keyboard.action.keyboard_is_empty();
        let conflicts = entry_has_hotkey(&self.keyboard, &hotkey);
        if has_steps && !conflicts {
            let mut normalized = self.keyboard.clone();
            normalize_keyboard_entry(&mut normalized);
            if let Some(existing) = profile
                .entries
                .iter_mut()
                .find(|e| matches!(e.action, Action::Keyboard { .. }))
            {
                *existing = normalized;
            } else {
                profile.entries.push(normalized);
            }
        } else if let Some(pos) = profile
            .entries
            .iter()
            .position(|e| e.id == self.keyboard.id && matches!(e.action, Action::Keyboard { .. }))
        {
            profile.entries.remove(pos);
        }
    }

    pub fn keyboard_steps(&self) -> &[KeyStep] {
        match &self.keyboard.action {
            Action::Keyboard { steps, .. } => steps,
            Action::Mouse { .. } => &[],
        }
    }

    pub fn keyboard_timing_mode(&self) -> KeyboardTimingMode {
        match &self.keyboard.action {
            Action::Keyboard { timing_mode, .. } => *timing_mode,
            Action::Mouse { .. } => KeyboardTimingMode::Fixed,
        }
    }

    pub fn keyboard_route_text(&self) -> String {
        format_route(self.keyboard_steps(), self.keyboard_timing_mode())
    }

    pub fn active_run_entry(&self) -> Result<Entry, String> {
        match self.mode {
            Mode::Mouse => {
                Profiles::validate_entry_for_hotkey(&self.mouse, Some(&self.config.toggle_hotkey))?;
                let mut entry = self.mouse.clone();
                entry.enabled = true;
                Ok(entry)
            }
            Mode::Keyboard => {
                if self.keyboard.action.keyboard_is_empty() {
                    return Err("Record at least one key before starting".into());
                }
                let mut entry = self.keyboard.clone();
                normalize_keyboard_entry(&mut entry);
                Profiles::validate_entry_for_hotkey(&entry, Some(&self.config.toggle_hotkey))?;
                entry.enabled = true;
                Ok(entry)
            }
        }
    }

    pub fn begin_pick(&mut self, target: PickTarget) -> bool {
        if target != PickTarget::NewMouseDraft
            || !self.editable()
            || self.capturing
            || self.rebinding_hotkey
            || self.mode != Mode::Mouse
            || !matches!(self.mouse.action, Action::Mouse { .. })
        {
            return false;
        }
        self.picking = Some(target);
        true
    }

    pub fn finish_pick(&mut self, outcome: PickOutcome) {
        let Some(target) = self.picking.take() else {
            return;
        };
        if target != PickTarget::NewMouseDraft {
            return;
        }
        match outcome {
            PickOutcome::Cancelled => {
                self.notify(Level::Info, "Position picker cancelled");
            }
            PickOutcome::Picked(pt) => {
                if let Action::Mouse {
                    position_mode,
                    x,
                    y,
                    ..
                } = &mut self.mouse.action
                {
                    *position_mode = PositionMode::Fixed;
                    *x = pt.x;
                    *y = pt.y;
                } else {
                    return;
                }
                self.change(Change::SaveActive);
                self.notify(
                    Level::Success,
                    format!("Position set to ({}, {})", pt.x, pt.y),
                );
            }
        }
    }

    #[cfg(test)]
    pub fn entries(&self) -> &[Entry] {
        self.config
            .active_profile()
            .map_or(&[], |p| p.entries.as_slice())
    }

    pub fn notify(&mut self, level: Level, text: impl Into<String>) {
        self.toast = Some(Toast {
            level,
            text: text.into(),
            until: Instant::now() + Duration::from_millis(3500),
        });
    }

    pub fn reload<K: KeyStore>(&mut self, store: &ConfigStore<K>) {
        if self.running || self.picking.is_some() {
            return;
        }
        match store.load() {
            Ok(out) if out.config.active_profile().is_some() => {
                self.config = out.config;
                self.read_only = None;
                self.dialog = None;
                self.capturing = false;
                self.held.clear();
                self.live_down.clear();
                self.capture_backup = None;
                self.rebinding_hotkey = false;
                self.load_active_entries();
                if out.migrated_from_v1 {
                    self.notify(
                        Level::Success,
                        "Old config migrated. Original backup saved.",
                    );
                }
            }
            result => {
                let message = match result {
                    Err(ConfigLoadError::Keychain(_)) => {
                        "Key not found or Windows Credential Manager unavailable."
                    }
                    Err(ConfigLoadError::DecryptFailed(_)) => {
                        "Config could not be decrypted. Check the stored key."
                    }
                    Err(ConfigLoadError::UnsupportedSchema(_)) => "Unsupported config version.",
                    Err(ConfigLoadError::Io(_)) => "Config file could not be read or migrated.",
                    _ => "Config format or active profile is invalid.",
                };
                tracing::warn!("Config unavailable, entering read-only mode");
                self.cancel_capture();
                self.cancel_hotkey_rebind();
                self.read_only = Some(message.into());
                self.dialog = None;
            }
        }
    }

    pub fn change(&mut self, change: Change) {
        self.pending = Some(Command::Change(change));
    }

    pub fn confirm(&mut self, c: Confirm) {
        self.dialog = Some(Dialog::Confirm(c));
    }

    pub fn cancel_dialog(&mut self) {
        self.cancel_capture();
        self.rebinding_hotkey = false;
        self.dialog = None;
    }

    pub fn apply<K: KeyStore>(
        &mut self,
        store: &ConfigStore<K>,
        change: Change,
    ) -> Result<(), String> {
        if self.running || self.picking.is_some() {
            return Err("Config is locked".into());
        }
        if let Change::Confirm(c) = &change {
            if !matches!(&self.dialog, Some(Dialog::Confirm(open)) if open == c) {
                return Err("Confirmation required".into());
            }
        }
        if matches!(change, Change::Confirm(Confirm::Reset)) && self.read_only.is_some() {
            let (_, config) = store.archive_corrupt_and_reset()?;
            let listener_failed = self.listener_failed;
            let tray_available = self.tray_available;
            *self = Self {
                config,
                listener_failed,
                tray_available,
                ..Self::default()
            };
            self.load_active_entries();
            self.notify(Level::Success, "Old config archived and new config created");
            return Ok(());
        }
        if !self.editable() || self.capturing || self.rebinding_hotkey {
            return Err("Config is locked".into());
        }
        let keep_dialog = matches!(
            change,
            Change::SaveActive | Change::Switch(_) | Change::EnableEncryption
        );
        let mut next = self.config.clone();
        let mut needs_load = false;
        let mut security = false;
        let mut pending_toast: Option<(Level, String)> = None;
        match &change {
            Change::SaveActive => {
                self.sync_active_to_config(&mut next);
            }
            Change::SetHotkey(key) => {
                let canonical = Profiles::set_toggle_hotkey(&mut next, key)?;
                let cleared_conflict = entry_has_hotkey(&self.keyboard, &canonical);
                if cleared_conflict {
                    if let Action::Keyboard { keys, steps, .. } = &mut self.keyboard.action {
                        keys.clear();
                        steps.clear();
                    }
                    self.last_recorded_label = None;
                }
                self.sync_active_to_config(&mut next);
                pending_toast = Some((
                    Level::Success,
                    if cleared_conflict {
                        format!(
                            "Start/Stop hotkey set to {canonical} (conflicting key sequence cleared)"
                        )
                    } else {
                        format!("Start/Stop hotkey set to {canonical}")
                    },
                ));
            }
            Change::Create(name) => {
                if name.chars().count() > 50 {
                    return Err("Profile name must be 50 characters or less".into());
                }
                self.sync_active_to_config(&mut next);
                Profiles::create_profile(&mut next, name)?;
                Profiles::switch_profile(&mut next, name.trim())?;
                needs_load = true;
                pending_toast = Some((Level::Success, "Profile created".into()));
            }
            Change::Switch(name) => {
                self.sync_active_to_config(&mut next);
                Profiles::switch_profile(&mut next, name)?;
                needs_load = true;
            }
            Change::EnableEncryption => {
                self.sync_active_to_config(&mut next);
                security = true;
            }
            Change::Confirm(Confirm::DeleteProfile) => {
                let active = self.config.active_profile.clone();
                Profiles::delete_profile(&mut next, &active)?;
                needs_load = true;
                pending_toast = Some((Level::Success, "Profile deleted".into()));
            }
            Change::Confirm(Confirm::DisableEncryption) => {
                self.sync_active_to_config(&mut next);
                security = true;
            }
            Change::Confirm(Confirm::Reset) => {
                return Err("Config is readable".into());
            }
        }
        if security {
            let enable = matches!(change, Change::EnableEncryption);
            match store.set_encryption(&mut next, enable) {
                Ok(msg) => pending_toast = Some((Level::Success, msg)),
                Err(e) => return Err(e),
            }
        } else {
            store.save(&next)?;
        }
        self.config = next;
        if needs_load {
            self.load_active_entries();
        }
        if !keep_dialog {
            self.dialog = None;
        }
        if let Some((level, text)) = pending_toast {
            self.notify(level, text);
        }
        Ok(())
    }

    pub fn begin_capture(&mut self) {
        if self.editable() && !self.rebinding_hotkey {
            self.held.clear();
            self.live_down.clear();
            self.capture_backup = Some(self.keyboard_steps().to_vec());
            if let Action::Keyboard { keys, steps, .. } = &mut self.keyboard.action {
                keys.clear();
                steps.clear();
            }
            self.last_recorded_label = None;
            self.capturing = true;
        }
    }

    pub fn finish_capture(&mut self) {
        if !self.capturing {
            return;
        }
        self.capturing = false;
        self.held.clear();
        self.live_down.clear();
        let count = self.keyboard_steps().len();
        if count == 0 {
            if let Some(backup) = self.capture_backup.take() {
                self.set_keyboard_steps(backup);
            }
            self.notify(Level::Info, "Recording stopped (no keys recorded)");
            return;
        }
        self.capture_backup = None;
        normalize_keyboard_entry(&mut self.keyboard);
        self.change(Change::SaveActive);
        self.notify(
            Level::Success,
            format!(
                "Recorded {count} {}",
                if count == 1 { "key" } else { "keys" }
            ),
        );
    }

    pub fn cancel_capture(&mut self) {
        self.capturing = false;
        self.held.clear();
        self.live_down.clear();
        if let Some(backup) = self.capture_backup.take() {
            self.set_keyboard_steps(backup);
        }
    }

    fn set_keyboard_steps(&mut self, new_steps: Vec<KeyStep>) {
        if let Action::Keyboard { keys, steps, .. } = &mut self.keyboard.action {
            *steps = new_steps;
            sync_legacy_keys(keys, steps);
        }
        self.last_recorded_label = self
            .keyboard_steps()
            .last()
            .map(|s| format_step_keys(&s.keys));
    }

    pub fn append_recorded_step(&mut self, keys: Vec<String>, prev_delay_ms: Option<u64>) {
        if keys.is_empty() {
            return;
        }
        let label = format_step_keys(&keys);
        if let Action::Keyboard {
            keys: legacy_keys,
            steps,
            ..
        } = &mut self.keyboard.action
        {
            if steps.len() >= MAX_SEQUENCE_STEPS {
                self.notify(
                    Level::Warning,
                    format!("Maximum {MAX_SEQUENCE_STEPS} keys per sequence"),
                );
                return;
            }
            if let Some(delay) = prev_delay_ms {
                if let Some(prev) = steps.last_mut() {
                    prev.delay_after_ms = delay.min(MAX_INTERVAL_MS);
                }
            }
            steps.push(KeyStep::new(keys));
            sync_legacy_keys(legacy_keys, steps);
        }
        self.last_recorded_label = Some(match prev_delay_ms {
            Some(ms) => format!("{label} (+{ms} ms)"),
            None => label,
        });
    }

    pub fn update_step_hold(&mut self, step_index: usize, hold_ms: u64) {
        if let Action::Keyboard { steps, .. } = &mut self.keyboard.action {
            if let Some(step) = steps.get_mut(step_index) {
                step.hold_ms = hold_ms.min(MAX_KEY_HOLD_MS);
            }
        }
    }

    pub fn undo_last_step(&mut self) {
        if !self.editable() || self.rebinding_hotkey || self.capturing {
            return;
        }
        let removed = if let Action::Keyboard { keys, steps, .. } = &mut self.keyboard.action {
            let popped = steps.pop();
            if let Some(last) = steps.last_mut() {
                last.delay_after_ms = 0;
            }
            sync_legacy_keys(keys, steps);
            popped
        } else {
            None
        };
        if removed.is_some() {
            self.last_recorded_label = self
                .keyboard_steps()
                .last()
                .map(|s| format_step_keys(&s.keys));
            self.change(Change::SaveActive);
        }
    }

    pub fn clear_keyboard_steps(&mut self) {
        if !self.editable() || self.rebinding_hotkey {
            return;
        }
        self.cancel_capture();
        self.set_keyboard_steps(Vec::new());
        self.change(Change::SaveActive);
    }

    pub fn begin_hotkey_rebind(&mut self) {
        if self.editable() && !self.capturing {
            self.rebinding_hotkey = true;
        }
    }

    pub fn cancel_hotkey_rebind(&mut self) {
        self.rebinding_hotkey = false;
    }

    pub fn select(&mut self, keys: Vec<String>) {
        if !self.editable() || self.rebinding_hotkey || keys.is_empty() {
            return;
        }
        let label = format_step_keys(&keys);
        self.capture_backup = None;
        self.set_keyboard_steps(vec![KeyStep::new(keys)]);
        self.held.clear();
        self.live_down.clear();
        self.capturing = false;
        self.change(Change::SaveActive);
        self.notify(Level::Success, format!("Key set to {label}"));
    }

    pub fn special_esc(&mut self) {
        if !self.editable() || self.rebinding_hotkey {
            return;
        }
        if self.capturing {
            self.pending = Some(Command::RecordManualKey("Esc".into()));
        } else {
            self.append_recorded_step(vec!["Esc".into()], None);
            self.change(Change::SaveActive);
            self.notify(Level::Success, "Added Esc to route");
        }
    }

    pub fn conflict(entry: &Entry) -> Option<String> {
        let steps = entry.action.keyboard_steps();
        ConflictDetector::check_steps_conflict(&steps)
    }

    pub fn event(&mut self, event: CoreEvent) {
        use CoreEvent::*;
        match event {
            RunStarted => {
                self.running = true;
                self.finished_entries.clear();
                self.cancel_capture();
                self.rebinding_hotkey = false;
            }
            EntryFinished(id) => {
                self.finished_entries.insert(id);
            }
            RunFinished | RunStopped => {
                let finished = matches!(event, RunFinished);
                self.running = false;
                self.notify(
                    Level::Info,
                    if finished {
                        "Run finished"
                    } else {
                        "Run stopped"
                    },
                );
            }
            KeyPressed(k) if self.capturing => {
                if !self.live_down.contains(&k) {
                    self.live_down.push(k.clone());
                }
                if is_modifier(&k) {
                    if self.held.len() == MAX_MODIFIERS && !self.held.contains(&k) {
                        self.notify(Level::Warning, "Maximum 3 modifiers");
                        return;
                    }
                    if !self.held.contains(&k) {
                        self.held.push(k);
                    }
                }
            }
            KeyReleased(k) if self.capturing => {
                self.live_down.retain(|m| m != &k);
                self.held.retain(|m| m != &k);
            }
            StepRecorded {
                keys,
                prev_delay_ms,
                ..
            } if self.capturing => {
                self.append_recorded_step(keys, prev_delay_ms);
            }
            StepHoldUpdated {
                step_index,
                hold_ms,
            } if self.capturing => {
                self.update_step_hold(step_index, hold_ms);
            }
            ComboCaptured(keys) if self.capturing => self.select(keys),
            CaptureCancelled => {
                let was_capturing = self.capturing;
                self.cancel_capture();
                if was_capturing {
                    self.notify(Level::Info, "Recording cancelled");
                }
            }
            HotkeyCaptured(key) => {
                self.rebinding_hotkey = false;
                self.pending = Some(Command::Change(Change::SetHotkey(key)));
            }
            HotkeyRebindCancelled => {
                self.rebinding_hotkey = false;
                self.notify(Level::Info, "Hotkey change cancelled");
            }
            Warning(msg) => self.notify(Level::Warning, msg),
            ConfigError(msg) | KeychainError(msg) => self.notify(Level::Error, msg),
            ShortcutRun
                if self.editable()
                    && !self.capturing
                    && !self.rebinding_hotkey
                    && self.dialog.is_none() =>
            {
                self.pending = Some(Command::Start)
            }
            ShortcutStop if self.running => self.pending = Some(Command::Stop),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dynatetyper_core::{
        crypto::{is_encrypted, KeyStoreError, MemoryKeyStore},
        input::{runner::Runner, MockInput},
    };
    use std::{fs, sync::Arc};
    use tempfile::TempDir;
    use CoreEvent::*;

    struct Fixture {
        _dir: TempDir,
        store: ConfigStore<MemoryKeyStore>,
        input: Arc<MockInput>,
        state: AppState,
    }
    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("config.toml"), MemoryKeyStore::default());
        let mut state = AppState::default();
        state.reload(&store);
        Fixture {
            _dir: dir,
            store,
            input: Arc::new(MockInput::default()),
            state,
        }
    }
    fn combo(keys: &[&str]) -> Action {
        Action::keyboard_single(keys.iter().map(|v| v.to_string()).collect())
    }
    fn apply_pending_change(s: &mut AppState, store: &ConfigStore<MemoryKeyStore>) {
        match s.pending.take() {
            Some(Command::Change(c)) => s.apply(store, c).unwrap(),
            other => panic!("expected pending Change, got {other:?}"),
        }
    }
    fn assert_keys(entry: &Entry, expected: &[&str]) {
        let actual: Vec<&str> = key_names(entry).iter().map(|k| k.as_str()).collect();
        assert_eq!(actual, expected.to_vec());
    }
    fn key_names(entry: &Entry) -> &[String] {
        match &entry.action {
            Action::Keyboard { steps, keys, .. } => steps
                .first()
                .map(|s| s.keys.as_slice())
                .unwrap_or(keys.as_slice()),
            Action::Mouse { .. } => &[],
        }
    }

    #[test]
    fn interval_split_and_join_bounds() {
        assert_eq!(split_interval_ms(0), (0, 0, 0, 10));
        assert_eq!(join_interval_ms(0, 0, 0, 0), 10);
        assert_eq!(split_interval_ms(100), (0, 0, 0, 100));
        assert_eq!(join_interval_ms(0, 0, 0, 100), 100);
        assert_eq!(split_interval_ms(3_723_045), (1, 2, 3, 45));
        assert_eq!(join_interval_ms(1, 2, 3, 45), 3_723_045);
        assert_eq!(join_interval_ms(25, 0, 0, 0), MAX_INTERVAL_MS);
        assert_eq!(join_interval_ms(24, 0, 0, 1), MAX_INTERVAL_MS);
        assert_eq!(split_interval_ms(MAX_INTERVAL_MS), (24, 0, 0, 0));
        assert_eq!(split_interval_ms(90_000_000), (24, 0, 0, 0));
        assert_eq!(
            join_interval_ms(u32::MAX, u32::MAX, u32::MAX, u32::MAX),
            MAX_INTERVAL_MS
        );
        for total in [10u64, 999, 60_000, 3_600_000, 86_400_000] {
            let (h, m, s, ms) = split_interval_ms(total);
            assert_eq!(join_interval_ms(h, m, s, ms), total);
        }
    }

    #[test]
    fn mouse_direct_edit_persist_and_run() {
        use dynatetyper_core::input::InputCall;
        let mut f = fixture();
        let s = &mut f.state;
        assert_eq!(s.mode, Mode::Mouse);
        // Extra unrelated entry must survive SaveActive sync.
        let extra = Entry {
            id: "extra-keyboard".into(),
            enabled: true,
            interval_ms: 100,
            duration_ms: 0,
            max_executions: 0,
            action: combo(&["Q"]),
        };
        s.config
            .active_profile_mut()
            .unwrap()
            .entries
            .push(extra.clone());
        s.mouse.action = Action::Mouse {
            button: MouseButton::Right,
            clicks_per_trigger: 2,
            position_mode: PositionMode::Fixed,
            x: -10,
            y: 20,
        };
        s.mouse.interval_ms = 250;
        s.mouse.duration_ms = 5000;
        s.mouse.max_executions = 1;
        s.apply(&f.store, Change::SaveActive).unwrap();
        assert!(s.toast.is_none(), "SaveActive must stay silent on success");
        assert!(s.entries().iter().any(|e| e.id == "extra-keyboard"));
        let saved_mouse = s
            .entries()
            .iter()
            .find(|e| matches!(e.action, Action::Mouse { .. }))
            .cloned()
            .unwrap();
        assert_eq!(saved_mouse.interval_ms, 250);
        assert_eq!(saved_mouse.duration_ms, 5000);
        assert_eq!(saved_mouse.max_executions, 1);

        let mut reloaded = AppState::default();
        reloaded.reload(&f.store);
        assert_eq!(reloaded.mouse, s.mouse);

        let entry = s.active_run_entry().unwrap();
        assert!(entry.enabled);
        assert_eq!(entry.action, s.mouse.action);
        let (tx, rx) = crossbeam_channel::unbounded();
        let mut handle = Runner::new(f.input.clone(), tx, None)
            .start(&[entry])
            .unwrap();
        handle.join();
        for event in rx.try_iter() {
            s.event(event);
        }
        let calls = f.input.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls.iter().any(|(_, a)| matches!(
            a,
            InputCall::MouseClick(MouseButton::Right, Some(Point { x: -10, y: 20 }), 2)
        )));
    }

    #[test]
    fn keyboard_capture_conflict_and_run() {
        use dynatetyper_core::input::InputCall;
        let mut f = fixture();
        let s = &mut f.state;
        s.mode = Mode::Keyboard;
        assert!(s.keyboard_steps().is_empty());
        assert_eq!(
            s.active_run_entry().unwrap_err(),
            "Record at least one key before starting"
        );

        s.begin_capture();
        assert!(s.capturing);
        s.event(KeyPressed("Ctrl".into()));
        assert_eq!(s.held, ["Ctrl".to_string()]);
        assert_eq!(s.live_down, ["Ctrl".to_string()]);
        s.event(KeyReleased("Ctrl".into()));
        assert!(s.held.is_empty());
        assert!(s.live_down.is_empty());
        s.event(ComboCaptured(vec!["Ctrl".into(), "A".into()]));
        assert!(!s.capturing);
        apply_pending_change(s, &f.store);
        assert_keys(&s.keyboard, &["Ctrl", "A"]);
        assert!(s
            .entries()
            .iter()
            .any(|e| e.action == combo(&["Ctrl", "A"])));

        s.begin_capture();
        s.event(CaptureCancelled);
        assert!(!s.capturing);
        assert_keys(&s.keyboard, &["Ctrl", "A"]);

        s.clear_keyboard_steps();
        apply_pending_change(s, &f.store);
        s.special_esc();
        apply_pending_change(s, &f.store);
        assert_keys(&s.keyboard, &["Esc"]);

        s.begin_capture();
        s.event(ComboCaptured(vec!["Alt".into(), "F4".into()]));
        apply_pending_change(s, &f.store);
        let conflict = AppState::conflict(&s.keyboard).expect("system conflict expected");
        assert!(conflict.contains("Close active window"), "{conflict}");

        let mut run = s.keyboard.clone();
        run.action = combo(&["A"]);
        run.interval_ms = 100;
        run.max_executions = 1;
        s.keyboard = run;
        s.apply(&f.store, Change::SaveActive).unwrap();
        let entry = s.active_run_entry().unwrap();
        assert!(entry.enabled);
        let (tx, rx) = crossbeam_channel::unbounded();
        let mut handle = Runner::new(f.input.clone(), tx, None)
            .start(&[entry])
            .unwrap();
        handle.join();
        for event in rx.try_iter() {
            s.event(event);
        }
        let calls = f.input.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls.iter().any(
            |(_, a)| matches!(a, InputCall::KeyCombo(keys) if keys == &vec!["A".to_string()])
        ));
    }

    #[test]
    fn keyboard_sequence_recording_route_log_undo_cancel_and_loop() {
        use dynatetyper_core::input::InputCall;
        let mut f = fixture();
        let s = &mut f.state;
        s.mode = Mode::Keyboard;

        // Record A-A-B-B-D-D-C-C in Fixed mode.
        s.begin_capture();
        for (idx, k) in ["A", "A", "B", "B", "D", "D", "C", "C"].iter().enumerate() {
            s.event(StepRecorded {
                step_index: idx,
                keys: vec![(*k).into()],
                prev_delay_ms: (idx > 0).then_some(if idx == 1 { 900 } else { 1500 }),
            });
            s.event(StepHoldUpdated {
                step_index: idx,
                hold_ms: 40,
            });
        }
        assert_eq!(s.keyboard_route_text(), "A-A-B-B-D-D-C-C");
        assert_eq!(s.last_recorded_label.as_deref(), Some("C (+1500 ms)"));
        s.finish_capture();
        assert!(!s.capturing);
        apply_pending_change(s, &f.store);
        assert_eq!(s.toast.as_ref().unwrap().text, "Recorded 8 keys");

        // Starting a new capture and cancelling restores the previous 8-key route.
        s.begin_capture();
        s.event(StepRecorded {
            step_index: 0,
            keys: vec!["X".into()],
            prev_delay_ms: None,
        });
        assert_eq!(s.keyboard_route_text(), "X");
        s.event(CaptureCancelled);
        assert!(!s.capturing);
        assert_eq!(s.keyboard_route_text(), "A-A-B-B-D-D-C-C");

        // Record A900-A1500-C and verify Recorded timing route format.
        s.begin_capture();
        s.event(StepRecorded {
            step_index: 0,
            keys: vec!["A".into()],
            prev_delay_ms: None,
        });
        s.event(StepRecorded {
            step_index: 1,
            keys: vec!["A".into()],
            prev_delay_ms: Some(900),
        });
        s.event(StepRecorded {
            step_index: 2,
            keys: vec!["C".into()],
            prev_delay_ms: Some(1500),
        });
        s.finish_capture();
        apply_pending_change(s, &f.store);
        if let Action::Keyboard { timing_mode, .. } = &mut s.keyboard.action {
            *timing_mode = KeyboardTimingMode::Recorded;
        }
        assert_eq!(s.keyboard_route_text(), "A900-A1500-C");

        // Undo removes C and zeroes delay on second A.
        s.undo_last_step();
        apply_pending_change(s, &f.store);
        assert_eq!(s.keyboard_route_text(), "A900-A");

        // Repeat 2 cycles starts from the first A each cycle.
        s.keyboard.interval_ms = 10;
        s.keyboard.max_executions = 2;
        if let Action::Keyboard { timing_mode, .. } = &mut s.keyboard.action {
            *timing_mode = KeyboardTimingMode::Fixed;
        }
        s.apply(&f.store, Change::SaveActive).unwrap();
        let entry = s.active_run_entry().unwrap();
        let (tx, rx) = crossbeam_channel::unbounded();
        let mut handle = Runner::new(f.input.clone(), tx, None)
            .start(&[entry])
            .unwrap();
        handle.join();
        for event in rx.try_iter() {
            s.event(event);
        }
        let calls: Vec<InputCall> = f.input.calls().into_iter().map(|(_, c)| c).collect();
        assert_eq!(
            calls,
            vec![
                InputCall::KeyCombo(vec!["A".into()]),
                InputCall::KeyCombo(vec!["A".into()]),
                InputCall::KeyCombo(vec!["A".into()]),
                InputCall::KeyCombo(vec!["A".into()]),
            ]
        );
    }

    #[test]
    fn toggle_hotkey_rebind_and_start_stop() {
        let mut f = fixture();
        let s = &mut f.state;
        assert_eq!(s.config.toggle_hotkey, "F6");
        s.event(ShortcutRun);
        assert!(matches!(s.pending.take(), Some(Command::Start)));
        s.event(RunStarted);
        assert!(s.running);
        s.event(ShortcutStop);
        assert!(matches!(s.pending.take(), Some(Command::Stop)));
        s.event(RunStopped);
        assert!(!s.running);

        s.begin_capture();
        s.begin_hotkey_rebind();
        assert!(
            !s.rebinding_hotkey,
            "rebind must be blocked while capturing"
        );
        s.cancel_capture();

        s.begin_hotkey_rebind();
        assert!(s.rebinding_hotkey);
        s.event(ShortcutRun);
        assert!(
            s.pending.is_none(),
            "ShortcutRun must be blocked while rebinding"
        );
        s.event(HotkeyCaptured("F8".into()));
        assert!(!s.rebinding_hotkey);
        apply_pending_change(s, &f.store);
        assert_eq!(s.config.toggle_hotkey, "F8");
        let toast = s.toast.as_ref().unwrap();
        assert_eq!(toast.level, Level::Success);
        assert_eq!(toast.text, "Start/Stop hotkey set to F8");

        s.begin_hotkey_rebind();
        s.event(HotkeyRebindCancelled);
        assert!(!s.rebinding_hotkey);
        let toast = s.toast.as_ref().unwrap();
        assert_eq!(toast.level, Level::Info);
        assert_eq!(toast.text, "Hotkey change cancelled");
        assert_eq!(s.config.toggle_hotkey, "F8");

        s.mode = Mode::Keyboard;
        s.begin_capture();
        s.event(ComboCaptured(vec!["F6".into()]));
        apply_pending_change(s, &f.store);
        assert_keys(&s.keyboard, &["F6"]);
        assert!(s.active_run_entry().is_ok());
    }

    #[test]
    fn picker_updates_mouse_and_respects_locks() {
        let mut f = fixture();
        let s = &mut f.state;
        s.mode = Mode::Mouse;
        let point = Point { x: -420, y: 310 };
        assert!(s.begin_pick(PickTarget::NewMouseDraft));
        assert!(!s.editable());
        assert!(!s.begin_pick(PickTarget::NewMouseDraft));
        s.event(ShortcutRun);
        assert!(s.pending.is_none());
        assert!(s.apply(&f.store, Change::SaveActive).is_err());
        s.finish_pick(PickOutcome::Picked(point));
        assert_eq!(
            s.mouse.action,
            Action::Mouse {
                button: MouseButton::Left,
                clicks_per_trigger: 1,
                position_mode: PositionMode::Fixed,
                x: -420,
                y: 310,
            }
        );
        let toast = s.toast.as_ref().unwrap();
        assert_eq!(toast.level, Level::Success);
        assert_eq!(toast.text, "Position set to (-420, 310)");
        apply_pending_change(s, &f.store);
        assert!(s.entries().iter().any(|e| matches!(
            e.action,
            Action::Mouse {
                position_mode: PositionMode::Fixed,
                x: -420,
                y: 310,
                ..
            }
        )));

        assert!(s.begin_pick(PickTarget::NewMouseDraft));
        s.finish_pick(PickOutcome::Cancelled);
        let toast = s.toast.as_ref().unwrap();
        assert_eq!(toast.level, Level::Info);
        assert_eq!(toast.text, "Position picker cancelled");

        s.event(RunStarted);
        assert!(!s.begin_pick(PickTarget::NewMouseDraft));
        s.event(RunStopped);
        s.read_only = Some("offline".into());
        assert!(!s.begin_pick(PickTarget::NewMouseDraft));
        s.read_only = None;
        s.begin_capture();
        assert!(!s.begin_pick(PickTarget::NewMouseDraft));
        s.cancel_capture();
        s.begin_hotkey_rebind();
        assert!(!s.begin_pick(PickTarget::NewMouseDraft));
        s.cancel_hotkey_rebind();
        assert!(s.begin_pick(PickTarget::NewMouseDraft));
        s.finish_pick(PickOutcome::Cancelled);
    }

    #[test]
    fn readonly_reload_and_archive_reset() {
        let mut f = fixture();
        let s = &mut f.state;
        f.store.save(&s.config).unwrap();
        let original = fs::read(f.store.path()).unwrap();
        f.store
            .key_store
            .set_read_failure(Some(KeyStoreError::PlatformFailure("offline".into())));
        s.reload(&f.store);
        assert!(s.read_only.is_some());
        s.event(ShortcutRun);
        s.begin_capture();
        s.begin_hotkey_rebind();
        assert!(s.pending.is_none() && !s.capturing && !s.rebinding_hotkey);
        assert!(!s.begin_pick(PickTarget::NewMouseDraft));
        for c in [
            Change::SaveActive,
            Change::EnableEncryption,
            Change::Create("A".into()),
            Change::Switch("Default".into()),
            Change::SetHotkey("F8".into()),
        ] {
            assert!(s.apply(&f.store, c).is_err());
        }
        s.confirm(Confirm::DisableEncryption);
        assert!(s
            .apply(&f.store, Change::Confirm(Confirm::DisableEncryption))
            .is_err());
        s.confirm(Confirm::Reset);
        assert!(s.apply(&f.store, Change::Confirm(Confirm::Reset)).is_err());
        assert_eq!(fs::read(f.store.path()).unwrap(), original);

        f.store.key_store.set_read_failure(None);
        s.reload(&f.store);
        assert!(s.editable());

        fs::write(f.store.path(), "[broken").unwrap();
        s.reload(&f.store);
        assert!(!s.editable());
        assert!(s.apply(&f.store, Change::Confirm(Confirm::Reset)).is_err());
        assert!(!s.editable());
        s.confirm(Confirm::Reset);
        s.apply(&f.store, Change::Confirm(Confirm::Reset)).unwrap();
        assert!(s.editable());
        assert_eq!(f.store.load().unwrap().config, AppConfig::default());
        assert!(fs::read_dir(f._dir.path())
            .unwrap()
            .flatten()
            .any(|p| fs::read(p.path()).unwrap() == b"[broken"));
    }

    #[test]
    fn cancel_disable_encryption_never_writes() {
        let mut f = fixture();
        let s = &mut f.state;
        f.store.save(&s.config).unwrap();
        let original = fs::read(f.store.path()).unwrap();
        s.confirm(Confirm::DisableEncryption);
        s.cancel_dialog();
        assert!(s.config.encrypt_config);
        assert!(s
            .apply(&f.store, Change::Confirm(Confirm::DisableEncryption))
            .is_err());
        assert_eq!(fs::read(f.store.path()).unwrap(), original);
        s.confirm(Confirm::DisableEncryption);
        s.apply(&f.store, Change::Confirm(Confirm::DisableEncryption))
            .unwrap();
        assert!(!s.config.encrypt_config);
        assert!(!is_encrypted(&fs::read_to_string(f.store.path()).unwrap()));
        s.apply(&f.store, Change::EnableEncryption).unwrap();
        assert!(s.config.encrypt_config);
        assert!(is_encrypted(&fs::read_to_string(f.store.path()).unwrap()));
    }

    #[test]
    fn profile_create_switch_delete() {
        let mut f = fixture();
        let s = &mut f.state;
        s.apply(&f.store, Change::Create(" Work ".into())).unwrap();
        assert_eq!(s.config.active_profile, "Work");
        assert_eq!(s.mouse.interval_ms, 100);
        assert!(key_names(&s.keyboard).is_empty());

        s.mouse.interval_ms = 222;
        s.apply(&f.store, Change::SaveActive).unwrap();
        assert_eq!(s.mouse.interval_ms, 222);

        s.apply(&f.store, Change::Switch("Default".into())).unwrap();
        assert_eq!(s.config.active_profile, "Default");
        assert_eq!(s.mouse.interval_ms, 100);

        s.apply(&f.store, Change::Switch("Work".into())).unwrap();
        assert_eq!(s.config.active_profile, "Work");
        assert_eq!(s.mouse.interval_ms, 222);

        s.confirm(Confirm::DeleteProfile);
        s.apply(&f.store, Change::Confirm(Confirm::DeleteProfile))
            .unwrap();
        assert_eq!(s.config.profiles.len(), 1);
        assert_eq!(s.config.active_profile, "Default");
        assert_eq!(s.mouse.interval_ms, 100);

        s.confirm(Confirm::DeleteProfile);
        assert!(s
            .apply(&f.store, Change::Confirm(Confirm::DeleteProfile))
            .is_err());
        s.cancel_dialog();
        assert_eq!(s.config.active_profile, "Default");
    }

    #[test]
    fn headless_render_all_views() {
        use eframe::egui;
        let mut f = fixture();
        let s = &mut f.state;
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(440., 510.));
        let frame = |s: &mut AppState| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| crate::ui::show(ctx, s),
            )
        };
        let texts = |out: &egui::FullOutput| -> Vec<String> {
            let mut labels = Vec::new();
            for shape in &out.shapes {
                if let egui::Shape::Text(t) = &shape.shape {
                    labels.push(t.galley.text().to_string());
                }
            }
            labels
        };

        s.mode = Mode::Mouse;
        for _ in 0..3 {
            frame(s);
        }
        let out = frame(s);
        let labels = texts(&out);
        assert!(labels.iter().any(|t| t == "Interval"), "{labels:?}");
        assert!(labels.iter().any(|t| t == "Start (F6)"), "{labels:?}");
        assert!(labels.iter().any(|t| t == "Hotkey: F6"), "{labels:?}");

        s.mode = Mode::Keyboard;
        for _ in 0..3 {
            frame(s);
        }
        let out = frame(s);
        let labels = texts(&out);
        assert!(labels.iter().any(|t| t == "Key Sequence"), "{labels:?}");
        assert!(labels.iter().any(|t| t == "Start Record"), "{labels:?}");
        assert!(
            labels.iter().any(|t| t == "Timing & Key Hold"),
            "{labels:?}"
        );

        s.begin_capture();
        s.event(StepRecorded {
            step_index: 0,
            keys: vec!["A".into()],
            prev_delay_ms: None,
        });
        s.event(StepRecorded {
            step_index: 1,
            keys: vec!["A".into()],
            prev_delay_ms: Some(900),
        });
        s.event(StepRecorded {
            step_index: 2,
            keys: vec!["C".into()],
            prev_delay_ms: Some(1500),
        });
        if let Action::Keyboard { timing_mode, .. } = &mut s.keyboard.action {
            *timing_mode = KeyboardTimingMode::Recorded;
        }
        for _ in 0..2 {
            frame(s);
        }
        let rec_out = frame(s);
        let rec_labels = texts(&rec_out);
        assert!(
            rec_labels.iter().any(|t| t == "Stop Record"),
            "{rec_labels:?}"
        );
        assert!(
            rec_labels.iter().any(|t| t == "A900-A1500-C"),
            "{rec_labels:?}"
        );
        s.cancel_capture();

        s.dialog = Some(Dialog::Settings);
        for _ in 0..3 {
            frame(s);
        }
        let out = frame(s);
        let labels = texts(&out);
        assert!(labels.iter().any(|t| t == "Profile"), "{labels:?}");
        s.dialog = None;

        s.read_only = Some("Config is locked".into());
        for _ in 0..2 {
            frame(s);
        }
        let out = frame(s);
        let labels = texts(&out);
        assert!(labels.iter().any(|t| t == "Read-Only Mode"), "{labels:?}");
        s.read_only = None;
    }
}
