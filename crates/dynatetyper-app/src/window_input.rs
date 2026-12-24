//! Direct Win32 window keyboard capture fallback for focused DynateTyper windows.
//! Runs on eframe's UI thread via `SetWindowSubclass` and shares `CaptureStateMachine`
//! deduplication with `GlobalKeyboardListener` so recording still works even if
//! Windows `WH_KEYBOARD_LL` is evicted, blocked, or misses an event.
use dynatetyper_core::input::listener::WindowKeyBridge;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::RefCell,
    io,
    sync::atomic::{AtomicBool, Ordering},
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{Shell::*, WindowsAndMessaging::*},
};

const SUBCLASS_ID: usize = 0x4455;
const VK_PROCESSKEY: u32 = 0xE5;
const VK_PACKET: u32 = 0xE7;

struct State {
    bridge: WindowKeyBridge,
    logged_fallback: AtomicBool,
}

thread_local! {
    static LOCAL: RefCell<Option<State>> = const { RefCell::new(None) };
}

pub struct WindowInput {
    hwnd: HWND,
}

impl WindowInput {
    pub fn install(cc: &eframe::CreationContext<'_>, bridge: WindowKeyBridge) -> io::Result<Self> {
        let RawWindowHandle::Win32(handle) = cc.window_handle().map_err(io::Error::other)?.as_raw()
        else {
            return Err(io::Error::other("Win32 HWND unavailable"));
        };
        let hwnd = handle.hwnd.get() as HWND;
        LOCAL.with(|local| {
            local.replace(Some(State {
                bridge,
                logged_fallback: AtomicBool::new(false),
            }))
        });
        // SAFETY: subclass is installed and removed on the eframe UI thread.
        if unsafe { SetWindowSubclass(hwnd, Some(callback), SUBCLASS_ID, 0) } == 0 {
            LOCAL.with(|local| local.replace(None));
            return Err(io::Error::last_os_error());
        }
        Ok(Self { hwnd })
    }
}

impl Drop for WindowInput {
    fn drop(&mut self) {
        LOCAL.with(|local| local.replace(None));
        // SAFETY: matching removal on the UI thread before window/app teardown.
        unsafe {
            RemoveWindowSubclass(self.hwnd, Some(callback), SUBCLASS_ID);
        }
    }
}

unsafe extern "system" fn callback(
    hwnd: HWND,
    msg: u32,
    w: usize,
    l: isize,
    _: usize,
    _: usize,
) -> isize {
    let consumed = std::panic::catch_unwind(|| {
        match msg {
            WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP | WM_CHAR | WM_SYSCHAR
            | WM_DEADCHAR | WM_SYSDEADCHAR => {}
            _ => return false,
        }
        LOCAL.with(|local| {
            let borrow = local.borrow();
            let Some(state) = borrow.as_ref() else {
                return false;
            };
            if !state.bridge.is_interactive() {
                return false;
            }
            match msg {
                WM_CHAR | WM_SYSCHAR | WM_DEADCHAR | WM_SYSDEADCHAR => true,
                WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP => {
                    let is_down = matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN);
                    let vk = w as u32;
                    if vk == 0 || vk == VK_PROCESSKEY || vk == VK_PACKET {
                        return true;
                    }
                    let l_bits = l as u32;
                    let is_repeat = is_down && (l_bits & (1 << 30)) != 0;
                    if !is_repeat {
                        let scan_code = (l_bits >> 16) & 0xff;
                        let is_extended = (l_bits & (1 << 24)) != 0;
                        let used_fallback =
                            state
                                .bridge
                                .handle_window_key(vk, scan_code, is_extended, is_down);
                        if used_fallback && !state.logged_fallback.swap(true, Ordering::Relaxed) {
                            tracing::warn!(
                                "Focused-window keyboard fallback delivered key (WH_KEYBOARD_LL missed it)"
                            );
                        }
                    }
                    true
                }
                _ => false,
            }
        })
    })
    .unwrap_or(false);
    if consumed {
        0
    } else {
        // SAFETY: forward unhandled messages to the original window procedure chain.
        unsafe { DefSubclassProc(hwnd, msg, w, l) }
    }
}
