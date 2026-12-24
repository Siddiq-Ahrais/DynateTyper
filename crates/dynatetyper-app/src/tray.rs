//! Shell notifications run on eframe's window thread. No polling or second UI loop.
use crossbeam_channel::{unbounded, Receiver, Sender};
use dynatetyper_core::event::Repaint;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::{Cell, RefCell},
    io,
    ptr::null,
    rc::Rc,
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    System::LibraryLoader::GetModuleHandleW,
    UI::{Shell::*, WindowsAndMessaging::*},
};
const CALLBACK: u32 = WM_APP + 0x457;
const ID: usize = 0x4454;
pub enum Event {
    Show,
    Run,
    Stop,
    Exit,
    Lost,
}
/// Windows may skip invalidation for hidden windows. Deliver one explicit
/// paint message for native input so F7 and picker completion cannot stall.
pub fn repaint_callback(cc: &eframe::CreationContext<'_>) -> Repaint {
    let ctx = cc.egui_ctx.clone();
    let window = cc
        .window_handle()
        .ok()
        .and_then(|handle| match handle.as_raw() {
            RawWindowHandle::Win32(win) => Some(win.hwnd),
            _ => None,
        });
    std::sync::Arc::new(move || {
        ctx.request_repaint();
        if let Some(window) = window {
            let hwnd = window.get() as HWND;
            // SAFETY: no pointers in the message. The app joins callback producers on exit.
            unsafe {
                if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
                    PostMessageW(hwnd, WM_PAINT, 0, 0);
                }
            }
        }
    })
}
struct State {
    tx: Sender<Event>,
    repaint: Repaint,
    running: Cell<bool>,
    hotkey: RefCell<String>,
    restart: u32,
    icon: NOTIFYICONDATAW,
}
thread_local! {static LOCAL:RefCell<Option<Rc<State>>>=const{RefCell::new(None)};}
pub struct Tray {
    state: Rc<State>,
    pub events: Receiver<Event>,
}

impl Tray {
    pub fn new(cc: &eframe::CreationContext<'_>, repaint: Repaint) -> io::Result<Self> {
        let RawWindowHandle::Win32(handle) = cc.window_handle().map_err(io::Error::other)?.as_raw()
        else {
            return Err(io::Error::other("HWND tidak ditemukan"));
        };
        let hwnd = handle.hwnd.get() as HWND;
        let (tx, events) = unbounded();
        // SAFETY: creation, callbacks and removal all occur on the eframe window thread.
        unsafe {
            // Resource ID 1 from winresource. LoadIconW returns a shared icon.
            let hicon = LoadIconW(GetModuleHandleW(null()), std::ptr::without_provenance(1));
            if hicon.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut tip = [0u16; 128];
            for (dst, c) in tip.iter_mut().zip("DynateTyper".encode_utf16()) {
                *dst = c;
            }
            let icon = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: ID as u32,
                uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
                uCallbackMessage: CALLBACK,
                hIcon: hicon,
                szTip: tip,
                ..Default::default()
            };
            let restart = RegisterWindowMessageW(windows_sys::w!("TaskbarCreated"));
            if SetWindowSubclass(hwnd, Some(callback), ID, 0) == 0 {
                return Err(io::Error::last_os_error());
            }
            let state = Rc::new(State {
                tx,
                repaint,
                running: Cell::new(false),
                hotkey: RefCell::new(dynatetyper_core::DEFAULT_TOGGLE_HOTKEY.to_string()),
                restart,
                icon,
            });
            let tray = Self { state, events };
            LOCAL.with(|local| local.replace(Some(tray.state.clone())));
            if Shell_NotifyIconW(NIM_ADD, &tray.state.icon) == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(tray)
        }
    }
    pub fn set_running(&self, running: bool) {
        self.state.running.set(running);
    }
    pub fn set_hotkey(&self, hotkey: &str) {
        *self.state.hotkey.borrow_mut() = hotkey.to_string();
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        LOCAL.with(|local| local.replace(None));
        // SAFETY: retire our notification and subclass before releasing state.
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &self.state.icon);
            RemoveWindowSubclass(self.state.icon.hWnd, Some(callback), ID);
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
    // Never hold a RefCell borrow across a native call that may dispatch nested messages.
    let handled = std::panic::catch_unwind(|| {
        let Some(state) = LOCAL.with(|local| local.borrow().clone()) else {
            return false;
        };
        let event = if msg == CALLBACK && w == ID {
            match l as u32 {
                WM_LBUTTONUP => Some(Event::Show),
                WM_RBUTTONUP => {
                    let hotkey = state.hotkey.borrow().clone();
                    menu(hwnd, state.running.get(), &hotkey)
                }
                _ => None,
            }
        } else if msg != 0 && msg == state.restart {
            // Explorer restarted. If re-adding fails, recover the main window immediately.
            if unsafe { Shell_NotifyIconW(NIM_ADD, &state.icon) } != 0 {
                return false;
            }
            Some(Event::Lost)
        } else {
            return false;
        };
        if let Some(event) = event {
            // Wake a hidden viewport before relying on its next egui frame.
            if matches!(event, Event::Show | Event::Lost) {
                unsafe {
                    ShowWindow(hwnd, SW_SHOW);
                    ShowWindow(hwnd, SW_RESTORE);
                    SetForegroundWindow(hwnd);
                }
            }
            if matches!(event, Event::Exit) {
                unsafe {
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                }
            }
            let _ = state.tx.send(event);
            (state.repaint)();
        }
        true
    })
    .unwrap_or(false);
    if handled {
        0
    } else {
        unsafe { DefSubclassProc(hwnd, msg, w, l) }
    }
}

fn menu(hwnd: HWND, running: bool, hotkey: &str) -> Option<Event> {
    // SAFETY: the popup is owned by this callback. TPM_RETURNCMD avoids WM_COMMAND collisions.
    unsafe {
        let popup = CreatePopupMenu();
        if popup.is_null() {
            return None;
        }
        let toggle_label = if running {
            format!("Stop ({hotkey})")
        } else {
            format!("Start ({hotkey})")
        };
        let toggle_wide: Vec<u16> = toggle_label.encode_utf16().chain([0]).collect();
        AppendMenuW(popup, MF_STRING, 1, windows_sys::w!("Show DynateTyper"));
        AppendMenuW(popup, MF_STRING, 2, toggle_wide.as_ptr());
        AppendMenuW(popup, MF_SEPARATOR, 0, null());
        AppendMenuW(popup, MF_STRING, 3, windows_sys::w!("Exit"));
        let mut pt = POINT::default();
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        let id = TrackPopupMenu(
            popup,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
            pt.x,
            pt.y,
            0,
            hwnd,
            null(),
        );
        DestroyMenu(popup);
        PostMessageW(hwnd, WM_NULL, 0, 0);
        match id {
            1 => Some(Event::Show),
            // A run can finish while this menu is open. Honor the displayed action.
            2 if running => Some(Event::Stop),
            2 => Some(Event::Run),
            3 => Some(Event::Exit),
            _ => None,
        }
    }
}
