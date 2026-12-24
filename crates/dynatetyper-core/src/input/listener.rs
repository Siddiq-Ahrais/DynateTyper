use super::keyboard::is_modifier;
use crate::{event::CoreEvent, MAX_MODIFIERS};

#[derive(Default, Debug)]
pub struct CaptureStateMachine {
    capturing: bool,
    running: bool,
    pressed_modifiers: Vec<String>,
    f6_held: bool,
    f7_held: bool,
}
impl CaptureStateMachine {
    pub fn is_capturing(&self) -> bool {
        self.capturing
    }
    pub fn set_running(&mut self, running: bool) {
        self.running = running;
        if running {
            self.cancel_capture();
        }
    }
    pub fn start_capture(&mut self) -> Result<(), String> {
        if self.running {
            return Err("Tidak dapat merekam saat berjalan".into());
        }
        self.pressed_modifiers.clear();
        self.capturing = true;
        Ok(())
    }
    pub fn cancel_capture(&mut self) {
        self.capturing = false;
        self.pressed_modifiers.clear();
    }
    pub fn press(&mut self, key: &str) -> Vec<CoreEvent> {
        use CoreEvent::*;
        if matches!(key, "F6" | "F7") {
            let held = if key == "F6" {
                &mut self.f6_held
            } else {
                &mut self.f7_held
            };
            if std::mem::replace(held, true) {
                return vec![];
            }
            return vec![if self.capturing {
                Warning("F6/F7 adalah hotkey global dan tidak dapat direkam".into())
            } else if key == "F6" {
                ShortcutRun
            } else {
                ShortcutStop
            }];
        }
        if !self.capturing {
            return vec![];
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
    pub fn release(&mut self, key: &str) -> Vec<CoreEvent> {
        match key {
            "F6" => self.f6_held = false,
            "F7" => self.f7_held = false,
            _ => {}
        }
        if !self.capturing {
            return vec![];
        }
        self.pressed_modifiers.retain(|k| k != key);
        vec![CoreEvent::KeyReleased(key.into())]
    }
}

#[cfg(windows)]
pub use windows::GlobalKeyboardListener;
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
            if kb.flags & LLKHF_INJECTED == 0 {
                let _ = std::panic::catch_unwind(|| {
                    LOCAL.with(|local| {
                        if let Some((state, events)) = local.borrow().as_ref() {
                            let key = vk_to_key_name(
                                kb.vkCode,
                                kb.scanCode,
                                kb.flags & LLKHF_EXTENDED != 0,
                            );
                            let output = match w as u32 {
                                WM_KEYDOWN | WM_SYSKEYDOWN => state.lock().press(&key),
                                WM_KEYUP | WM_SYSKEYUP => state.lock().release(&key),
                                _ => vec![],
                            };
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

    pub struct GlobalKeyboardListener {
        state: Shared,
        id: u32,
        thread: Option<JoinHandle<()>>,
    }
    impl GlobalKeyboardListener {
        pub fn start(sender: Sender<CoreEvent>, repaint: Option<Repaint>) -> Result<Self, String> {
            let state = Shared::default();
            let shared = state.clone();
            let (tx, rx) = bounded(1);
            let thread = thread::Builder::new()
                .name("dynatetyper-hook".into())
                .spawn(move || {
                    LOCAL.with(|local| local.replace(Some((shared, Events(sender, repaint)))));
                    // SAFETY: queue and hook are owned by this thread. The callback lives until unhook.
                    unsafe {
                        let mut msg = MSG::default();
                        PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
                        let handle = SetWindowsHookExW(
                            WH_KEYBOARD_LL,
                            Some(hook),
                            GetModuleHandleW(std::ptr::null()),
                            0,
                        );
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
                id,
                thread: Some(thread),
            })
        }
        pub fn start_capture(&self) -> Result<(), String> {
            self.state.lock().start_capture()
        }
        pub fn cancel_capture(&self) {
            self.state.lock().cancel_capture()
        }
        pub fn is_capturing(&self) -> bool {
            self.state.lock().is_capturing()
        }
        pub fn set_running(&self, running: bool) {
            self.state.lock().set_running(running)
        }
        pub fn stop(&mut self) -> Result<(), String> {
            if let Some(thread) = self.thread.as_ref() {
                // SAFETY: queue creation is confirmed before start returns.
                if !thread.is_finished()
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
