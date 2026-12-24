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
    collections::{HashMap, HashSet},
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
    Clear,
    Delete(String),
    DisableEncryption,
    Reset,
}
#[derive(Debug, PartialEq)]
pub enum Dialog {
    Create(String),
    Edit(Entry),
    Confirm(Confirm),
}
pub enum Change {
    Create(String),
    Switch(String),
    Add(Entry),
    Edit(Entry),
    Toggle(String),
    EnableEncryption,
    Confirm(Confirm),
}
pub enum Command {
    Pick(PickTarget),
    Hide,
    Start,
    Stop,
    Reload,
    Change(Change),
}

#[derive(Default, PartialEq, Clone, Copy)]
pub enum Mode {
    #[default]
    Keyboard,
    Mouse,
}

pub struct MouseDraft(pub Entry);
impl Default for MouseDraft {
    fn default() -> Self {
        Self(Entry {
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
        })
    }
}

#[derive(Default)]
pub struct AppState {
    pub mode: Mode,
    pub mouse: MouseDraft,
    pub picking: Option<PickTarget>,
    pub tray_available: bool,
    pub config: AppConfig,
    pub read_only: Option<String>,
    pub running: bool,
    pub finished_entries: HashSet<String>,
    pub capturing: bool,
    pub held: Vec<String>,
    pub flashes: HashMap<String, Instant>,
    pub popup: Option<(String, Instant)>,
    pub draft: Option<Entry>,
    pub dialog: Option<Dialog>,
    pub toast: Option<Toast>,
    pub feedback: Option<(Level, String)>,
    pub pending: Option<Command>,
    pub listener_failed: bool,
}
impl AppState {
    pub fn editable(&self) -> bool {
        self.read_only.is_none() && !self.running && self.picking.is_none()
    }
    fn pick_entry(&mut self, target: PickTarget) -> Option<&mut Entry> {
        match (target, &mut self.dialog) {
            (PickTarget::NewMouseDraft, None) if self.mode == Mode::Mouse => {
                Some(&mut self.mouse.0)
            }
            (PickTarget::EditDialog, Some(Dialog::Edit(e))) => Some(e),
            _ => None,
        }
    }
    pub fn begin_pick(&mut self, target: PickTarget) -> bool {
        if !self.editable()
            || self.capturing
            || !self
                .pick_entry(target)
                .is_some_and(|e| matches!(e.action, Action::Mouse { .. }))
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
        match outcome {
            PickOutcome::Cancelled => self.notify(Level::Info, "Pemilihan posisi dibatalkan"),
            PickOutcome::Picked(pt) => {
                if let Some(Entry {
                    action:
                        Action::Mouse {
                            position_mode,
                            x,
                            y,
                            ..
                        },
                    ..
                }) = self.pick_entry(target)
                {
                    *position_mode = PositionMode::Fixed;
                    *x = pt.x;
                    *y = pt.y;
                    self.notify(
                        Level::Success,
                        format!("Posisi dipilih ({}, {})", pt.x, pt.y),
                    );
                }
            }
        }
    }
    pub fn entries(&self) -> &[Entry] {
        self.config
            .active_profile()
            .map_or(&[], |p| p.entries.as_slice())
    }
    pub fn notify(&mut self, level: Level, text: impl Into<String>) {
        self.toast = Some(Toast {
            level,
            text: text.into(),
            until: Instant::now() + Duration::from_secs(4),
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
                self.draft = None;
                self.feedback = None;
                if out.migrated_from_v1 {
                    self.notify(
                        Level::Success,
                        "Config lama berhasil dimigrasikan. Salinan asli tersimpan.",
                    )
                }
            }
            result => {
                let message = match result {
                    Err(ConfigLoadError::Keychain(_)) => {
                        "Kunci tidak ditemukan atau Windows Credential Manager tidak tersedia."
                    }
                    Err(ConfigLoadError::DecryptFailed(_)) => {
                        "Config tidak dapat didekripsi. Periksa kunci yang tersimpan."
                    }
                    Err(ConfigLoadError::UnsupportedSchema(_)) => "Versi config belum didukung.",
                    Err(ConfigLoadError::Io(_)) => {
                        "File config tidak dapat dibaca atau dimigrasikan."
                    }
                    _ => "Format config atau profil aktif tidak valid.",
                };
                tracing::warn!("Config unavailable, entering read-only mode");
                self.cancel_capture();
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
        // The toggle is always derived from committed config, including on cancellation.
        if matches!(
            self.dialog,
            Some(Dialog::Confirm(Confirm::DisableEncryption))
        ) {
            self.feedback = Some((Level::Info, "Enkripsi tetap aktif".into()));
        }
        self.dialog = None;
    }
    pub fn apply<K: KeyStore>(
        &mut self,
        store: &ConfigStore<K>,
        change: Change,
    ) -> Result<(), String> {
        if self.running || self.picking.is_some() {
            return Err("Config terkunci".into());
        }
        if let Change::Confirm(c) = &change {
            if !matches!(&self.dialog,Some(Dialog::Confirm(open)) if open==c) {
                return Err("Konfirmasi diperlukan".into());
            }
        }
        if matches!(change, Change::Confirm(Confirm::Reset)) && self.read_only.is_some() {
            let (_, config) = store.archive_corrupt_and_reset()?;
            *self = Self {
                config,
                listener_failed: self.listener_failed,
                tray_available: self.tray_available,
                ..Self::default()
            };
            self.notify(
                Level::Success,
                "Config lama diarsipkan dan config baru dibuat",
            );
            return Ok(());
        }
        if !self.editable() || self.capturing {
            return Err("Config terkunci".into());
        }
        let mut next = self.config.clone();
        let mut clear_draft = false;
        let reset_mouse = matches!(
            &change,
            Change::Create(_)
                | Change::Switch(_)
                | Change::Confirm(Confirm::DeleteProfile)
                | Change::Add(Entry {
                    action: Action::Mouse { .. },
                    ..
                })
        );
        let mut security = false;
        match change {
            Change::Create(name) => {
                if name.chars().count() > 50 {
                    return Err("Nama profil maksimal 50 karakter".into());
                }
                Profiles::create_profile(&mut next, &name)?;
                Profiles::switch_profile(&mut next, name.trim())?;
                clear_draft = true;
            }
            Change::Switch(name) => {
                Profiles::switch_profile(&mut next, &name)?;
                clear_draft = true;
            }
            Change::Add(e) => {
                clear_draft = matches!(e.action, Action::Keyboard { .. });
                Profiles::add_entry(&mut next, e)?;
            }
            Change::Edit(e) => Profiles::edit_entry(&mut next, e)?,
            Change::Toggle(id) => {
                Profiles::toggle_entry_enabled(&mut next, &id)?;
            }
            Change::Confirm(Confirm::Clear) => Profiles::clear_entries(&mut next)?,
            Change::Confirm(Confirm::Delete(id)) => Profiles::delete_entry(&mut next, &id)?,
            Change::Confirm(Confirm::DeleteProfile) => {
                Profiles::delete_profile(&mut next, &self.config.active_profile)?;
                clear_draft = true;
            }
            Change::Confirm(Confirm::Reset) => return Err("Config dapat dibaca".into()),
            Change::EnableEncryption | Change::Confirm(Confirm::DisableEncryption) => {
                let enable = matches!(change, Change::EnableEncryption);
                security = true;
                match store.set_encryption(&mut next, enable) {
                    Ok(msg) => self.feedback = Some((Level::Success, msg)),
                    Err(e) => {
                        self.feedback = Some((Level::Error, "Gagal mengubah enkripsi".into()));
                        return Err(e);
                    }
                }
            }
        }
        if !security {
            store.save(&next)?;
        }
        self.config = next;
        if reset_mouse {
            self.mouse = MouseDraft::default();
        }
        if clear_draft {
            self.draft = None;
        }
        self.dialog = None;
        self.notify(Level::Success, "Perubahan disimpan");
        Ok(())
    }
    pub fn begin_capture(&mut self) {
        if self.editable() {
            self.held.clear();
            self.flashes.clear();
            self.popup = None;
            self.capturing = true;
            if self.dialog.is_none() {
                self.draft = None;
            }
        }
    }
    pub fn cancel_capture(&mut self) {
        self.capturing = false;
        self.held.clear();
        self.flashes.clear();
        self.popup = None;
    }
    pub fn visual_press(&mut self, key: &str) {
        if !self.capturing {
            return;
        }
        if matches!(key, "F6" | "F7") {
            self.notify(
                Level::Warning,
                "F6/F7 adalah hotkey global dan tidak dapat direkam",
            );
            return;
        }
        if is_modifier(key) && self.held.iter().any(|k| k == key) {
            self.event(CoreEvent::KeyReleased(key.into()));
            return;
        }
        self.event(CoreEvent::KeyPressed(key.into()));
        if !is_modifier(key) {
            self.select(vec![key.into()]);
        }
    }
    pub fn select(&mut self, mut keys: Vec<String>) {
        if !self.editable() || keys.is_empty() {
            return;
        }
        for key in self.held.iter().rev() {
            if !keys.contains(key) && keys.len() <= MAX_MODIFIERS {
                keys.insert(0, key.clone());
            }
        }
        if self.capturing {
            for key in &keys {
                self.flash(key);
            }
        }
        self.held.clear();
        self.capturing = false;
        let action = Action::Keyboard { keys };
        if let Some(Dialog::Edit(e)) = &mut self.dialog {
            e.action = action;
        } else {
            self.draft = Some(Entry {
                id: uuid::Uuid::new_v4().to_string(),
                enabled: true,
                interval_ms: 100,
                duration_ms: 0,
                max_executions: 0,
                action,
            });
        }
    }
    pub fn special_esc(&mut self) {
        self.held.clear();
        self.select(vec!["Esc".into()]);
    }
    fn flash(&mut self, key: &str) {
        self.flashes
            .insert(key.into(), Instant::now() + Duration::from_millis(150));
    }
    pub fn conflict(entry: &Entry) -> Option<String> {
        match &entry.action {
            Action::Keyboard { keys } => ConflictDetector::check_conflict(keys),
            _ => None,
        }
    }
    pub fn event(&mut self, event: CoreEvent) {
        use CoreEvent::*;
        match event {
            RunStarted => {
                self.running = true;
                self.finished_entries.clear();
                self.cancel_capture();
            }
            EntryFinished(id) => {
                self.finished_entries.insert(id);
            }
            RunFinished | RunStopped => {
                self.running = false;
                self.notify(
                    Level::Info,
                    if matches!(event, RunFinished) {
                        "Eksekusi selesai"
                    } else {
                        "Eksekusi dihentikan"
                    },
                );
            }
            KeyPressed(k) if self.capturing => {
                if is_modifier(&k) && !self.held.contains(&k) {
                    if self.held.len() == MAX_MODIFIERS {
                        self.notify(Level::Warning, "Maksimal 3 modifier");
                        return;
                    }
                    self.held.push(k.clone());
                }
                self.flash(&k);
                self.popup = Some((k, Instant::now()));
            }
            KeyReleased(k) if self.capturing => {
                self.held.retain(|m| m != &k);
                self.flash(&k);
            }
            ComboCaptured(keys) if self.capturing => self.select(keys),
            CaptureCancelled => self.cancel_capture(),
            Warning(msg) => self.notify(Level::Warning, msg),
            ConfigError(msg) | KeychainError(msg) => self.notify(Level::Error, msg),
            ShortcutRun if self.editable() && !self.capturing && self.dialog.is_none() => {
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
        Action::Keyboard {
            keys: keys.iter().map(|v| v.to_string()).collect(),
        }
    }
    #[test]
    fn run_events_and_shortcuts() {
        let mut f = fixture();
        let s = &mut f.state;
        s.special_esc();
        let mut e = s.draft.take().unwrap();
        e.max_executions = 1;
        s.apply(&f.store, Change::Add(e.clone())).unwrap();
        s.event(ShortcutRun);
        assert!(matches!(s.pending.take(), Some(Command::Start)));
        let (tx, rx) = crossbeam_channel::unbounded();
        let mut h = Runner::new(f.input.clone(), tx, None)
            .start(s.entries())
            .unwrap();
        h.join();
        for event in rx.try_iter() {
            s.event(event);
        }
        assert_eq!(f.input.calls().len(), 1);
        assert!(!s.running && s.finished_entries.contains(&e.id));
        s.event(RunStarted);
        assert!(s.running && s.finished_entries.is_empty());
        s.event(EntryFinished(e.id.clone()));
        assert!(s.running && s.finished_entries.contains(&e.id));
        assert!(s.apply(&f.store, Change::Toggle(e.id.clone())).is_err());
        s.event(ShortcutStop);
        assert!(matches!(s.pending.take(), Some(Command::Stop)));
        s.event(RunStopped);
        assert!(!s.running && s.finished_entries.contains(&e.id));
    }
    #[test]
    fn capture_warning_cancellation_and_conflict() {
        let mut s = fixture().state;
        s.begin_capture();
        s.event(KeyPressed("Ctrl".into()));
        s.event(KeyReleased("Ctrl".into()));
        assert!(s.held.is_empty() && s.flashes.contains_key("Ctrl"));
        s.event(Warning("reserved".into()));
        assert_eq!(s.toast.unwrap().level, Level::Warning);
        s.toast = None;
        s.event(CaptureCancelled);
        s.event(ComboCaptured(vec!["Z".into()]));
        assert!(s.draft.is_none() && !s.capturing);
        s.begin_capture();
        s.event(ComboCaptured(vec!["Alt".into(), "F4".into()]));
        let e = s.draft.as_ref().unwrap();
        assert_eq!(e.action, combo(&["Alt", "F4"]));
        assert!(AppState::conflict(e).is_some());
        assert_eq!(
            (e.interval_ms, e.duration_ms, e.max_executions),
            (100, 0, 0)
        );
    }
    #[test]
    fn visual_keyboard_and_edit_recapture() {
        let mut f = fixture();
        let s = &mut f.state;
        s.begin_capture();
        for key in ["Ctrl", "Ctrl", "Shift", "Alt", "Win", "Ctrl", "F6", "F7"] {
            s.visual_press(key);
        }
        assert!(s.capturing && s.draft.is_none());
        assert_eq!(s.held, ["Shift", "Alt", "Win"]);
        s.visual_press("A");
        let e = s.draft.take().unwrap();
        assert_eq!(e.action, combo(&["Shift", "Alt", "Win", "A"]));
        s.apply(&f.store, Change::Add(e.clone())).unwrap();
        s.dialog = Some(Dialog::Edit(e.clone()));
        s.begin_capture();
        s.visual_press("Ctrl");
        s.event(ComboCaptured(vec!["K".into()]));
        assert!(matches!(&s.dialog,Some(Dialog::Edit(edit)) if edit.action==combo(&["Ctrl","K"])));
        s.special_esc();
        let Some(Dialog::Edit(edit)) = s.dialog.take() else {
            panic!()
        };
        assert_eq!(edit.id, e.id);
        assert_eq!(edit.action, combo(&["Esc"]));
        assert_eq!(s.entries()[0], e);
        s.apply(&f.store, Change::Edit(edit)).unwrap();
        assert_eq!(s.entries()[0].action, combo(&["Esc"]));
    }
    #[test]
    fn readonly_only_unlocks_after_successful_reload() {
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
        assert!(s.pending.is_none() && !s.capturing);
        for c in [
            Change::EnableEncryption,
            Change::Create("A".into()),
            Change::Switch("Default".into()),
        ] {
            assert!(s.apply(&f.store, c).is_err());
        }
        s.confirm(Confirm::DisableEncryption);
        assert!(s
            .apply(&f.store, Change::Confirm(Confirm::DisableEncryption))
            .is_err());
        s.confirm(Confirm::Reset);
        assert!(s.apply(&f.store, Change::Confirm(Confirm::Reset)).is_err());
        s.reload(&f.store);
        assert!(!s.editable());
        assert_eq!(fs::read(f.store.path()).unwrap(), original);
        f.store.key_store.set_read_failure(None);
        s.reload(&f.store);
        assert!(s.editable());
        s.apply(&f.store, Change::Create(" Work ".into())).unwrap();
        assert_eq!(s.config.active_profile, "Work");
    }
    #[test]
    fn archive_requires_confirmation() {
        let mut f = fixture();
        let s = &mut f.state;
        fs::write(f.store.path(), "[broken").unwrap();
        s.reload(&f.store);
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
    }
    #[test]
    fn failed_save_keeps_previous_state() {
        let mut f = fixture();
        let s = &mut f.state;
        f.store
            .key_store
            .set_read_failure(Some(KeyStoreError::PlatformFailure("offline".into())));
        assert!(s.apply(&f.store, Change::Create("Test".into())).is_err());
        assert_eq!(s.config, AppConfig::default());
        assert!(!f.store.path().exists());
    }
    #[test]
    fn add_edit_and_persist_mouse() {
        let mut f = fixture();
        let s = &mut f.state;
        s.mode = Mode::Mouse;
        for (index, button) in [MouseButton::Left, MouseButton::Right, MouseButton::Middle]
            .into_iter()
            .enumerate()
        {
            let mut entry = s.mouse.0.clone();
            assert_eq!(
                (entry.interval_ms, entry.duration_ms, entry.max_executions),
                (100, 0, 0)
            );
            assert!(matches!(
                entry.action,
                Action::Mouse {
                    button: MouseButton::Left,
                    position_mode: PositionMode::Current,
                    clicks_per_trigger: 1,
                    ..
                }
            ));
            entry.action = Action::Mouse {
                button,
                clicks_per_trigger: 1,
                position_mode: PositionMode::Current,
                x: 0,
                y: 0,
            };
            s.apply(&f.store, Change::Add(entry.clone())).unwrap();
            assert_eq!(s.entries()[index], entry);
            assert_ne!(s.mouse.0.id, entry.id);
            entry.action = Action::Mouse {
                button,
                clicks_per_trigger: 2,
                position_mode: PositionMode::Fixed,
                x: -420,
                y: 310,
            };
            entry.duration_ms = 3200;
            entry.max_executions = 23;
            s.apply(&f.store, Change::Edit(entry.clone())).unwrap();
            assert_eq!(s.entries()[index], entry);
        }
        assert_eq!(f.store.load().unwrap().config, s.config);
    }
    #[test]
    fn picker_targets_and_cancellation() {
        let mut f = fixture();
        let s = &mut f.state;
        s.mode = Mode::Mouse;
        let point = Point { x: -420, y: 310 };
        let expected = Action::Mouse {
            button: MouseButton::Left,
            clicks_per_trigger: 1,
            position_mode: PositionMode::Fixed,
            x: -420,
            y: 310,
        };
        assert!(s.begin_pick(PickTarget::NewMouseDraft));
        assert!(!s.begin_pick(PickTarget::NewMouseDraft));
        assert!(!s.editable());
        s.event(ShortcutRun);
        assert!(s.pending.is_none());
        assert!(s.apply(&f.store, Change::Add(s.mouse.0.clone())).is_err());
        s.finish_pick(PickOutcome::Picked(point));
        assert_eq!(s.mouse.0.action, expected);
        assert!(s.begin_pick(PickTarget::NewMouseDraft));
        s.finish_pick(PickOutcome::Cancelled);
        assert_eq!(s.mouse.0.action, expected);
        assert_eq!(
            s.toast.as_ref().unwrap().text,
            "Pemilihan posisi dibatalkan"
        );
        let edit = MouseDraft::default().0;
        s.dialog = Some(Dialog::Edit(edit.clone()));
        assert!(!s.begin_pick(PickTarget::NewMouseDraft));
        assert!(s.begin_pick(PickTarget::EditDialog));
        s.finish_pick(PickOutcome::Cancelled);
        assert_eq!(s.dialog, Some(Dialog::Edit(edit)));
        assert!(s.begin_pick(PickTarget::EditDialog));
        s.finish_pick(PickOutcome::Picked(point));
        assert!(matches!(&s.dialog,Some(Dialog::Edit(e)) if e.action==expected));
        assert!(s.editable() && !f.store.path().exists());
    }
    #[test]
    fn picker_requires_unlocked_mouse_editor() {
        let mut s = fixture().state;
        let target = PickTarget::NewMouseDraft;
        assert!(!s.begin_pick(target));
        s.mode = Mode::Mouse;
        s.event(RunStarted);
        assert!(!s.begin_pick(target));
        s.event(RunStopped);
        s.read_only = Some("offline".into());
        assert!(!s.begin_pick(target));
        s.read_only = None;
        s.begin_capture();
        assert!(!s.begin_pick(target));
        s.cancel_capture();
        assert!(s.begin_pick(target));
        s.begin_capture();
        assert!(!s.capturing);
    }
    #[test]
    fn shortcut_stop_interrupts_keyboard_and_mouse() {
        use dynatetyper_core::input::InputCall;
        let mut f = fixture();
        let s = &mut f.state;
        s.special_esc();
        let mut key = s.draft.take().unwrap();
        key.interval_ms = 10000;
        let mut mouse = s.mouse.0.clone();
        mouse.interval_ms = 10000;
        s.apply(&f.store, Change::Add(key)).unwrap();
        s.apply(&f.store, Change::Add(mouse)).unwrap();
        let (tx, rx) = crossbeam_channel::unbounded();
        let mut handle = Runner::new(f.input.clone(), tx, None)
            .start(s.entries())
            .unwrap();
        s.event(rx.recv_timeout(Duration::from_secs(2)).unwrap());
        assert!(s.running);
        let start = Instant::now();
        while f.input.calls().len() < 2 {
            assert!(start.elapsed() < Duration::from_secs(2));
            std::thread::yield_now();
        }
        s.event(ShortcutStop);
        assert!(matches!(s.pending.take(), Some(Command::Stop)));
        handle.stop();
        for event in rx.try_iter() {
            s.event(event);
        }
        assert!(!s.running && !handle.is_running());
        assert_eq!(s.finished_entries.len(), 2);
        let calls = f.input.calls();
        assert_eq!(calls.len(), 2);
        assert!(calls
            .iter()
            .any(|(_, a)| matches!(a, InputCall::KeyCombo(_))));
        assert!(calls
            .iter()
            .any(|(_, a)| matches!(a, InputCall::MouseClick(MouseButton::Left, None, 1))));
    }
    #[test]
    fn headless_layout_and_idle_repaint() {
        use eframe::egui;
        for size in [[720., 560.], [860., 700.]] {
            // Isolate viewport animations and scroll memory between independent layouts.
            let mut f = fixture();
            let ctx = egui::Context::default();
            crate::theme::install(&ctx);
            let s = &mut f.state;
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size.into());
            let frame = |s: &mut AppState| {
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ctx| crate::ui::show(ctx, s),
                )
            };
            for _ in 0..5 {
                frame(s);
            }
            let idle = frame(s);
            assert_eq!(
                idle.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
                Duration::MAX
            );
            s.begin_capture();
            let capture = frame(s);
            let mut keys = 0;
            for shape in &capture.shapes {
                if let egui::Shape::Text(t) = &shape.shape {
                    let text = t.galley.text();
                    if matches!(
                        text,
                        "Esc" | "F12" | "Pau" | "PU" | "PD" | "Enter" | "Space" | "→"
                    ) {
                        keys += 1;
                    }
                    assert!(
                        t.pos.x >= 0. && t.pos.x + t.galley.size().x <= size[0] + 1.,
                        "{text} outside viewport at {:?}",
                        t.pos
                    );
                }
            }
            assert_eq!(keys, 8);
            s.visual_press("Alt");
            s.visual_press("F4");
            frame(s);
            let entry = s.draft.take().unwrap();
            s.dialog = Some(Dialog::Edit(entry));
            s.begin_capture();
            for _ in 0..3 {
                frame(s);
            }
            let modal = frame(s);
            let save = modal
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.text() == "Simpan" => Some(t),
                    _ => None,
                })
                .expect("Edit button must be visible");
            assert!(
                save.pos.y + save.galley.size().y <= size[1],
                "Edit modal overflows at {:?}",
                save.pos
            );
            s.cancel_dialog();
            s.read_only = Some("Config terkunci".into());
            frame(s);
            s.read_only = None;
            s.mode = Mode::Mouse;
            s.tray_available = true;
            s.mouse.0.action = Action::Mouse {
                button: MouseButton::Middle,
                clicks_per_trigger: 2,
                position_mode: PositionMode::Fixed,
                x: -420,
                y: 310,
            };
            for edit in [false, true] {
                if edit {
                    s.dialog = Some(Dialog::Edit(s.mouse.0.clone()));
                }
                for _ in 0..8 {
                    frame(s);
                }
                let out = frame(s);
                assert_eq!(
                    out.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
                    Duration::MAX
                );
                let mut labels = Vec::new();
                for shape in &out.shapes {
                    if let egui::Shape::Text(t) = &shape.shape {
                        let text = t.galley.text();
                        labels.push(text);
                        assert!(
                            t.pos.x >= 0. && t.pos.x + t.galley.size().x <= size[0] + 1.,
                            "{text} overflows at {:?}",
                            t.pos
                        );
                        if matches!(text, "Simpan" | "Tambah Aksi Mouse" | "Ambil Posisi") {
                            assert!(
                                t.pos.y >= 0. && t.pos.y + t.galley.size().y <= size[1],
                                "{text} out of view at {:?}",
                                t.pos
                            );
                        }
                    }
                }
                for label in [
                    "Mouse",
                    "Kiri",
                    "Tengah",
                    "Kanan",
                    "Double Click (2x)",
                    "Ambil Posisi",
                    if edit { "Simpan" } else { "Tambah Aksi Mouse" },
                ] {
                    assert!(labels.contains(&label), "Missing {label}: {labels:?}");
                }
                assert_eq!(
                    labels.iter().filter(|&&l| l == "Ambil Posisi").count(),
                    if edit { 2 } else { 1 }
                );
            }
        }
    }
}
