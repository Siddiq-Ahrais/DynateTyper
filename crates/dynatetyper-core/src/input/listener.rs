use super::keyboard::is_modifier;
use crate::{
    canonical_toggle_hotkey, event::CoreEvent, DEFAULT_TOGGLE_HOTKEY, MAX_INTERVAL_MS,
    MAX_KEY_HOLD_MS, MAX_MODIFIERS, MAX_SEQUENCE_STEPS,
};
use std::{
    collections::{HashSet, VecDeque},
    time::{Duration, Instant},
};

const LL_DEDUP_WINDOW: Duration = Duration::from_millis(250);
const MAX_RECENT_LL_EVENTS: usize = 64;

#[derive(Debug, Clone)]
struct PendingModifier {
    key: String,
    pressed_at: Instant,
    used_in_combo: bool,
}

#[derive(Debug, Clone)]
struct ActivePress {
    step_index: usize,
    primary_key: String,
    pressed_at: Instant,
}

#[derive(Debug)]
pub struct CaptureStateMachine {
    capturing: bool,
    sequence_mode: bool,
    rebinding_hotkey: bool,
    running: bool,
    pressed_modifiers: Vec<String>,
    pending_modifiers: Vec<PendingModifier>,
    active_presses: Vec<ActivePress>,
    down_keys: HashSet<String>,
    step_count: usize,
    last_step_at: Option<Instant>,
    recent_ll_events: VecDeque<(String, bool, Instant)>,
    ll_capture_events: u64,
    fallback_capture_events: u64,
    toggle_hotkey: String,
    toggle_held: bool,
}
impl Default for CaptureStateMachine {
    fn default() -> Self {
        Self {
            capturing: false,
            sequence_mode: false,
            rebinding_hotkey: false,
            running: false,
            pressed_modifiers: Vec::new(),
            pending_modifiers: Vec::new(),
            active_presses: Vec::new(),
            down_keys: HashSet::new(),
            step_count: 0,
            last_step_at: None,
            recent_ll_events: VecDeque::new(),
            ll_capture_events: 0,
            fallback_capture_events: 0,
            toggle_hotkey: DEFAULT_TOGGLE_HOTKEY.to_string(),
            toggle_held: false,
        }
    }
}
impl CaptureStateMachine {
    pub fn is_capturing(&self) -> bool {
        self.capturing
    }
    pub fn is_sequence_capturing(&self) -> bool {
        self.capturing && self.sequence_mode
    }
    pub fn is_rebinding_hotkey(&self) -> bool {
        self.rebinding_hotkey
    }
    pub fn toggle_hotkey(&self) -> &str {
        &self.toggle_hotkey
    }
    pub fn set_toggle_hotkey(&mut self, key: &str) -> Result<String, String> {
        let canonical = canonical_toggle_hotkey(key).ok_or_else(|| {
            "Choose a single non-modifier key for the Start/Stop hotkey".to_string()
        })?;
        if !self.toggle_hotkey.eq_ignore_ascii_case(canonical) {
            self.toggle_hotkey = canonical.to_string();
            self.toggle_held = false;
        }
        Ok(self.toggle_hotkey.clone())
    }
    pub fn set_running(&mut self, running: bool) {
        self.running = running;
        if running {
            self.cancel_capture();
            self.cancel_hotkey_rebind();
        }
    }
    fn reset_capture_buffers(&mut self) {
        self.pressed_modifiers.clear();
        self.pending_modifiers.clear();
        self.active_presses.clear();
        self.down_keys.clear();
        self.step_count = 0;
        self.last_step_at = None;
        self.recent_ll_events.clear();
    }
    pub fn capture_event_counts(&self) -> (u64, u64) {
        (self.ll_capture_events, self.fallback_capture_events)
    }
    fn prune_recent_ll(&mut self, now: Instant) {
        while let Some((_, _, ts)) = self.recent_ll_events.front() {
            if now.saturating_duration_since(*ts) > LL_DEDUP_WINDOW {
                self.recent_ll_events.pop_front();
            } else {
                break;
            }
        }
    }
    /// Handle an event coming from Windows `WH_KEYBOARD_LL`.
    /// Ignores injected events for global hotkeys and while automation is running,
    /// but accepts them during interactive capture/rebind so virtual keyboards and
    /// key remappers still work while recording.
    pub fn handle_ll_event(
        &mut self,
        key: &str,
        is_down: bool,
        injected: bool,
        now: Instant,
    ) -> Vec<CoreEvent> {
        let interactive = (self.capturing || self.rebinding_hotkey) && !self.running;
        if injected && !interactive {
            return vec![];
        }
        if interactive {
            let is_repeat_down =
                is_down && self.capturing && self.sequence_mode && self.down_keys.contains(key);
            if !is_repeat_down {
                self.prune_recent_ll(now);
                if self.recent_ll_events.len() >= MAX_RECENT_LL_EVENTS {
                    self.recent_ll_events.pop_front();
                }
                self.recent_ll_events
                    .push_back((key.to_string(), is_down, now));
                self.ll_capture_events = self.ll_capture_events.saturating_add(1);
            }
        }
        if is_down {
            self.press_at(key, now)
        } else {
            self.release_at(key, now)
        }
    }
    /// Fallback handler for focused-window `WM_KEYDOWN`/`WM_KEYUP` events during
    /// capture or hotkey rebind. Skips any event already delivered by `WH_KEYBOARD_LL`
    /// within the deduplication window so keys are never double-recorded.
    pub fn handle_window_event(
        &mut self,
        key: &str,
        is_down: bool,
        now: Instant,
    ) -> (Vec<CoreEvent>, bool) {
        if (!self.capturing && !self.rebinding_hotkey) || self.running {
            return (vec![], false);
        }
        self.prune_recent_ll(now);
        if let Some(pos) = self
            .recent_ll_events
            .iter()
            .position(|(k, d, _)| *d == is_down && k.eq_ignore_ascii_case(key))
        {
            self.recent_ll_events.remove(pos);
            return (vec![], false);
        }
        self.fallback_capture_events = self.fallback_capture_events.saturating_add(1);
        let events = if is_down {
            self.press_at(key, now)
        } else {
            self.release_at(key, now)
        };
        (events, true)
    }
    pub fn start_capture(&mut self) -> Result<(), String> {
        if self.running {
            return Err("Cannot record keys while running".into());
        }
        self.rebinding_hotkey = false;
        self.reset_capture_buffers();
        self.ll_capture_events = 0;
        self.fallback_capture_events = 0;
        self.sequence_mode = false;
        self.capturing = true;
        Ok(())
    }
    pub fn start_sequence_capture(&mut self) -> Result<(), String> {
        if self.running {
            return Err("Cannot record keys while running".into());
        }
        self.rebinding_hotkey = false;
        self.reset_capture_buffers();
        self.ll_capture_events = 0;
        self.fallback_capture_events = 0;
        self.sequence_mode = true;
        self.capturing = true;
        Ok(())
    }
    pub fn cancel_capture(&mut self) {
        self.capturing = false;
        self.sequence_mode = false;
        self.reset_capture_buffers();
    }
    pub fn start_hotkey_rebind(&mut self) -> Result<(), String> {
        if self.running {
            return Err("Stop automation before changing the hotkey".into());
        }
        self.cancel_capture();
        self.rebinding_hotkey = true;
        Ok(())
    }
    pub fn cancel_hotkey_rebind(&mut self) {
        self.rebinding_hotkey = false;
    }
    pub fn record_manual_step(&mut self, keys: Vec<String>) -> Option<CoreEvent> {
        self.record_manual_step_at(keys, Instant::now())
    }
    pub fn record_manual_step_at(&mut self, keys: Vec<String>, now: Instant) -> Option<CoreEvent> {
        if !self.capturing || !self.sequence_mode || keys.is_empty() {
            return None;
        }
        if self.step_count >= MAX_SEQUENCE_STEPS {
            return Some(CoreEvent::Warning(format!(
                "Maximum {MAX_SEQUENCE_STEPS} keys reached"
            )));
        }
        let prev_delay_ms = self.last_step_at.map(|prev| {
            (now.saturating_duration_since(prev).as_millis() as u64).min(MAX_INTERVAL_MS)
        });
        let step_index = self.step_count;
        self.step_count += 1;
        self.last_step_at = Some(now);
        Some(CoreEvent::StepRecorded {
            step_index,
            keys,
            prev_delay_ms,
        })
    }
    pub fn press(&mut self, key: &str) -> Vec<CoreEvent> {
        self.press_at(key, Instant::now())
    }
    pub fn press_at(&mut self, key: &str, now: Instant) -> Vec<CoreEvent> {
        use CoreEvent::*;
        if self.rebinding_hotkey {
            if key.eq_ignore_ascii_case("Esc") {
                self.rebinding_hotkey = false;
                return vec![HotkeyRebindCancelled];
            }
            if is_modifier(key) {
                return vec![Warning(
                    "Use a non-modifier key for the Start/Stop hotkey".into(),
                )];
            }
            if let Some(canonical) = canonical_toggle_hotkey(key) {
                self.toggle_hotkey = canonical.to_string();
                self.toggle_held = true;
                self.rebinding_hotkey = false;
                return vec![HotkeyCaptured(self.toggle_hotkey.clone())];
            }
            return vec![Warning("Unsupported key for Start/Stop hotkey".into())];
        }
        if key.eq_ignore_ascii_case(&self.toggle_hotkey) {
            if std::mem::replace(&mut self.toggle_held, true) {
                return vec![];
            }
            return vec![if self.capturing {
                Warning(format!(
                    "{} is your Start/Stop hotkey and cannot be recorded",
                    self.toggle_hotkey
                ))
            } else if self.running {
                ShortcutStop
            } else {
                ShortcutRun
            }];
        }
        if !self.capturing {
            return vec![];
        }
        if self.sequence_mode {
            return self.press_sequence(key, now);
        }
        if key == "Esc" && self.pressed_modifiers.is_empty() {
            self.cancel_capture();
            return vec![CaptureCancelled];
        }
        if is_modifier(key) {
            if self.pressed_modifiers.len() >= MAX_MODIFIERS
                || self.pressed_modifiers.iter().any(|k| k == key)
            {
                return vec![];
            }
            self.pressed_modifiers.push(key.into());
            return vec![KeyPressed(key.into())];
        }
        let mut combo = std::mem::take(&mut self.pressed_modifiers);
        combo.push(key.into());
        self.cancel_capture();
        vec![KeyPressed(key.into()), ComboCaptured(combo)]
    }
    fn press_sequence(&mut self, key: &str, now: Instant) -> Vec<CoreEvent> {
        use CoreEvent::*;
        if !self.down_keys.insert(key.to_string()) {
            // Suppress Windows WM_KEYDOWN auto-repeat while key stays physically held.
            return vec![];
        }
        if key == "Esc" && self.pending_modifiers.is_empty() {
            self.cancel_capture();
            return vec![CaptureCancelled];
        }
        if is_modifier(key) {
            if self.pending_modifiers.len() >= MAX_MODIFIERS
                || self.pending_modifiers.iter().any(|m| m.key == key)
            {
                return vec![];
            }
            self.pending_modifiers.push(PendingModifier {
                key: key.into(),
                pressed_at: now,
                used_in_combo: false,
            });
            return vec![KeyPressed(key.into())];
        }
        if self.step_count >= MAX_SEQUENCE_STEPS {
            return vec![Warning(format!(
                "Maximum {MAX_SEQUENCE_STEPS} keys reached"
            ))];
        }
        let mut combo = Vec::with_capacity(self.pending_modifiers.len() + 1);
        for m in &mut self.pending_modifiers {
            m.used_in_combo = true;
            combo.push(m.key.clone());
        }
        combo.push(key.into());
        let prev_delay_ms = self.last_step_at.map(|prev| {
            (now.saturating_duration_since(prev).as_millis() as u64).min(MAX_INTERVAL_MS)
        });
        let step_index = self.step_count;
        self.step_count += 1;
        self.last_step_at = Some(now);
        self.active_presses.push(ActivePress {
            step_index,
            primary_key: key.into(),
            pressed_at: now,
        });
        vec![
            KeyPressed(key.into()),
            StepRecorded {
                step_index,
                keys: combo,
                prev_delay_ms,
            },
        ]
    }
    pub fn release(&mut self, key: &str) -> Vec<CoreEvent> {
        self.release_at(key, Instant::now())
    }
    pub fn release_at(&mut self, key: &str, now: Instant) -> Vec<CoreEvent> {
        if key.eq_ignore_ascii_case(&self.toggle_hotkey) {
            self.toggle_held = false;
        }
        if !self.capturing {
            return vec![];
        }
        if self.sequence_mode {
            return self.release_sequence(key, now);
        }
        self.pressed_modifiers.retain(|k| k != key);
        vec![CoreEvent::KeyReleased(key.into())]
    }
    fn release_sequence(&mut self, key: &str, now: Instant) -> Vec<CoreEvent> {
        use CoreEvent::*;
        self.down_keys.remove(key);
        if is_modifier(key) {
            let mut out = vec![KeyReleased(key.into())];
            if let Some(pos) = self.pending_modifiers.iter().position(|m| m.key == key) {
                let pm = self.pending_modifiers.remove(pos);
                if !pm.used_in_combo {
                    if self.step_count >= MAX_SEQUENCE_STEPS {
                        out.push(Warning(format!(
                            "Maximum {MAX_SEQUENCE_STEPS} keys reached"
                        )));
                    } else {
                        let prev_delay_ms = self.last_step_at.map(|prev| {
                            (pm.pressed_at.saturating_duration_since(prev).as_millis() as u64)
                                .min(MAX_INTERVAL_MS)
                        });
                        let hold_ms = (now.saturating_duration_since(pm.pressed_at).as_millis()
                            as u64)
                            .min(MAX_KEY_HOLD_MS);
                        let step_index = self.step_count;
                        self.step_count += 1;
                        self.last_step_at = Some(pm.pressed_at);
                        out.push(StepRecorded {
                            step_index,
                            keys: vec![pm.key],
                            prev_delay_ms,
                        });
                        out.push(StepHoldUpdated {
                            step_index,
                            hold_ms,
                        });
                    }
                }
            }
            return out;
        }
        let mut out = vec![KeyReleased(key.into())];
        if let Some(pos) = self
            .active_presses
            .iter()
            .position(|a| a.primary_key == key)
        {
            let active = self.active_presses.remove(pos);
            let hold_ms = (now.saturating_duration_since(active.pressed_at).as_millis() as u64)
                .min(MAX_KEY_HOLD_MS);
            out.push(StepHoldUpdated {
                step_index: active.step_index,
                hold_ms,
            });
        }
        out
    }
}

#[cfg(windows)]
pub use windows::{GlobalKeyboardListener, WindowKeyBridge};
#[cfg(windows)]
mod windows {
    use super::*;
    use crate::{
        event::{Events, Repaint},
        input::keyboard::vk_to_key_name,
    };
    use crossbeam_channel::{bounded, Sender};
    use parking_lot::Mutex;
    use std::{
        cell::RefCell,
        io,
        ptr::null_mut,
        sync::Arc,
        thread::{self, JoinHandle},
    };
    use windows_sys::Win32::{
        System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
        UI::WindowsAndMessaging::*,
    };

    type Shared = Arc<Mutex<CaptureStateMachine>>;
    // Low-level keyboard hooks execute on the installing thread.
    thread_local! {static LOCAL:RefCell<Option<(Shared,Events)>>=const{RefCell::new(None)};}

    unsafe extern "system" fn hook(code: i32, w: usize, l: isize) -> isize {
        if code == HC_ACTION as i32 && l != 0 {
            // SAFETY: HC_ACTION supplies a live KBDLLHOOKSTRUCT for the callback duration.
            let kb = unsafe { &*(l as *const KBDLLHOOKSTRUCT) };
            let is_down = match w as u32 {
                WM_KEYDOWN | WM_SYSKEYDOWN => Some(true),
                WM_KEYUP | WM_SYSKEYUP => Some(false),
                _ => None,
            };
            if let Some(is_down) = is_down {
                let injected = (kb.flags & (LLKHF_INJECTED | LLKHF_LOWER_IL_INJECTED)) != 0;
                let _ = std::panic::catch_unwind(|| {
                    LOCAL.with(|local| {
                        if let Some((state, events)) = local.borrow().as_ref() {
                            let key = vk_to_key_name(
                                kb.vkCode,
                                kb.scanCode,
                                kb.flags & LLKHF_EXTENDED != 0,
                            );
                            let output = state.lock().handle_ll_event(
                                &key,
                                is_down,
                                injected,
                                Instant::now(),
                            );
                            for e in output {
                                events.emit(e);
                            }
                        }
                    })
                });
            }
        }
        // SAFETY: forward original hook parameters unchanged.
        unsafe { CallNextHookEx(null_mut(), code, w, l) }
    }

    #[derive(Clone)]
    pub struct WindowKeyBridge {
        state: Shared,
        events: Events,
    }
    impl WindowKeyBridge {
        pub fn is_interactive(&self) -> bool {
            let s = self.state.lock();
            (s.is_capturing() || s.is_rebinding_hotkey()) && !s.running
        }
        pub fn handle_window_key(
            &self,
            vk: u32,
            scan_code: u32,
            is_extended: bool,
            is_down: bool,
        ) -> bool {
            let key = vk_to_key_name(vk, scan_code, is_extended);
            let (output, used_fallback) =
                self.state
                    .lock()
                    .handle_window_event(&key, is_down, Instant::now());
            for e in output {
                self.events.emit(e);
            }
            used_fallback
        }
    }

    pub struct GlobalKeyboardListener {
        state: Shared,
        events: Events,
        id: u32,
        thread: Option<JoinHandle<()>>,
    }
    impl GlobalKeyboardListener {
        pub fn start(sender: Sender<CoreEvent>, repaint: Option<Repaint>) -> Result<Self, String> {
            let state = Shared::default();
            let events = Events(sender, repaint);
            let shared = state.clone();
            let thread_events = events.clone();
            let (tx, rx) = bounded(1);
            let thread = thread::Builder::new()
                .name("dynatetyper-hook".into())
                .spawn(move || {
                    LOCAL.with(|local| local.replace(Some((shared, thread_events))));
                    // SAFETY: queue and hook are owned by this thread. The callback lives until unhook.
                    unsafe {
                        let mut msg = MSG::default();
                        PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
                        let mut handle = SetWindowsHookExW(
                            WH_KEYBOARD_LL,
                            Some(hook),
                            GetModuleHandleW(std::ptr::null()),
                            0,
                        );
                        if handle.is_null() {
                            handle = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), null_mut(), 0);
                        }
                        if handle.is_null() {
                            let _ = tx.send(Err(io::Error::last_os_error().to_string()));
                            return;
                        }
                        if tx.send(Ok(GetCurrentThreadId())).is_ok() {
                            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                                TranslateMessage(&msg);
                                DispatchMessageW(&msg);
                            }
                        }
                        UnhookWindowsHookEx(handle);
                    }
                })
                .map_err(|e| e.to_string())?;
            let id = rx.recv().map_err(|e| e.to_string())??;
            Ok(Self {
                state,
                events,
                id,
                thread: Some(thread),
            })
        }
        /// Creates a hookless state bridge so focused-window recording still works
        /// even when `WH_KEYBOARD_LL` installation is unavailable.
        pub fn start_fallback(sender: Sender<CoreEvent>, repaint: Option<Repaint>) -> Self {
            Self {
                state: Shared::default(),
                events: Events(sender, repaint),
                id: 0,
                thread: None,
            }
        }
        pub fn window_bridge(&self) -> WindowKeyBridge {
            WindowKeyBridge {
                state: self.state.clone(),
                events: self.events.clone(),
            }
        }
        pub fn capture_event_counts(&self) -> (u64, u64) {
            self.state.lock().capture_event_counts()
        }
        pub fn start_capture(&self) -> Result<(), String> {
            self.state.lock().start_capture()
        }
        pub fn start_sequence_capture(&self) -> Result<(), String> {
            self.state.lock().start_sequence_capture()
        }
        pub fn record_manual_step(&self, keys: Vec<String>) -> Option<CoreEvent> {
            self.state.lock().record_manual_step(keys)
        }
        pub fn cancel_capture(&self) {
            self.state.lock().cancel_capture()
        }
        pub fn is_capturing(&self) -> bool {
            self.state.lock().is_capturing()
        }
        pub fn start_hotkey_rebind(&self) -> Result<(), String> {
            self.state.lock().start_hotkey_rebind()
        }
        pub fn cancel_hotkey_rebind(&self) {
            self.state.lock().cancel_hotkey_rebind()
        }
        pub fn is_rebinding_hotkey(&self) -> bool {
            self.state.lock().is_rebinding_hotkey()
        }
        pub fn set_toggle_hotkey(&self, key: &str) -> Result<String, String> {
            self.state.lock().set_toggle_hotkey(key)
        }
        pub fn set_running(&self, running: bool) {
            self.state.lock().set_running(running)
        }
        pub fn stop(&mut self) -> Result<(), String> {
            if let Some(thread) = self.thread.as_ref() {
                // SAFETY: queue creation is confirmed before start returns.
                if self.id != 0
                    && !thread.is_finished()
                    && unsafe { PostThreadMessageW(self.id, WM_QUIT, 0, 0) } == 0
                {
                    return Err(io::Error::last_os_error().to_string());
                }
            }
            if let Some(thread) = self.thread.take() {
                thread.join().map_err(|_| "Listener panic")?
            }
            Ok(())
        }
    }
    impl Drop for GlobalKeyboardListener {
        fn drop(&mut self) {
            let _ = self.stop();
        }
    }
}
