use dynatetyper_core::Point;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickTarget {
    NewMouseDraft,
    EditDialog,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickOutcome {
    Picked(Point),
    Cancelled,
}

#[cfg(windows)]
pub use native::Picker;
#[cfg(windows)]
mod native {
    use super::*;
    use crossbeam_channel::{bounded, Receiver};
    use dynatetyper_core::event::Repaint;
    use std::{
        cell::Cell,
        io,
        os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
        ptr::{null, null_mut},
        sync::Arc,
        thread::{self, JoinHandle},
    };
    use windows_sys::Win32::{
        Foundation::{HWND, POINT, RECT, WAIT_FAILED, WAIT_OBJECT_0},
        Graphics::Gdi::*,
        System::{
            LibraryLoader::GetModuleHandleW,
            Threading::{CreateEventW, SetEvent, INFINITE},
        },
        UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::VK_ESCAPE, WindowsAndMessaging::*},
    };

    pub struct Picker {
        stop: Arc<OwnedHandle>,
        worker: Option<JoinHandle<()>>,
        pub result: Receiver<io::Result<PickOutcome>>,
    }
    impl Picker {
        pub fn start(repaint: Repaint) -> io::Result<Self> {
            // SAFETY: anonymous manual-reset event. Ownership is shared until the worker exits.
            let event = unsafe { CreateEventW(null(), 1, 0, null()) };
            if event.is_null() {
                return Err(io::Error::last_os_error());
            }
            let stop = Arc::new(unsafe { OwnedHandle::from_raw_handle(event) });
            let signal = stop.clone();
            let (tx, result) = bounded(1);
            let worker = thread::Builder::new()
                .name("dynatetyper-picker".into())
                .spawn(move || {
                    // The hooks and tooltip are already gone when the UI receives the result.
                    let outcome = std::panic::catch_unwind(|| run(&signal))
                        .unwrap_or_else(|_| Err(io::Error::other("Picker gagal")));
                    let _ = tx.send(outcome);
                    repaint();
                })?;
            Ok(Self {
                stop,
                worker: Some(worker),
                result,
            })
        }
    }
    impl Drop for Picker {
        fn drop(&mut self) {
            // SAFETY: the event remains valid even if shutdown precedes hook installation.
            unsafe {
                SetEvent(self.stop.as_raw_handle());
            }
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
        }
    }

    struct Hook(HHOOK);
    impl Hook {
        fn install(kind: WINDOWS_HOOK_ID, proc: HOOKPROC) -> io::Result<Self> {
            // SAFETY: both callbacks are static and execute on this thread.
            let hook = unsafe { SetWindowsHookExW(kind, proc, GetModuleHandleW(null()), 0) };
            if hook.is_null() {
                Err(io::Error::last_os_error())
            } else {
                Ok(Self(hook))
            }
        }
    }
    impl Drop for Hook {
        fn drop(&mut self) {
            // SAFETY: one successful installation per guard.
            unsafe {
                UnhookWindowsHookEx(self.0);
            }
        }
    }

    const MOVE: u32 = WM_APP + 1;
    thread_local! {
        static RESULT:Cell<Option<PickOutcome>>=const{Cell::new(None)};
        static LATEST:Cell<Option<POINT>>=const{Cell::new(None)};
    }
    fn finish(outcome: PickOutcome) -> isize {
        RESULT.set(Some(outcome));
        // SAFETY: targets only the private picker thread's message queue.
        unsafe {
            PostQuitMessage(0);
        }
        1
    }
    unsafe extern "system" fn mouse(code: i32, w: usize, l: isize) -> isize {
        if code == HC_ACTION as i32 && l != 0 && RESULT.get().is_none() {
            // SAFETY: WH_MOUSE_LL provides a valid MSLLHOOKSTRUCT for HC_ACTION.
            let event = unsafe { &*(l as *const MSLLHOOKSTRUCT) };
            if event.flags & LLMHF_INJECTED == 0 {
                let pt = event.pt;
                match w as u32 {
                    // Coalesce moves. Formatting, monitor lookup and painting stay outside the hook.
                    WM_MOUSEMOVE
                        if LATEST.replace(Some(pt)).is_none()
                            && unsafe { PostMessageW(null_mut(), MOVE, 0, 0) } == 0 =>
                    {
                        LATEST.set(None);
                    }
                    WM_LBUTTONDOWN => {
                        return finish(PickOutcome::Picked(Point { x: pt.x, y: pt.y }))
                    }
                    WM_RBUTTONDOWN => return finish(PickOutcome::Cancelled),
                    _ => {}
                }
            }
        }
        unsafe { CallNextHookEx(null_mut(), code, w, l) }
    }
    unsafe extern "system" fn keyboard(code: i32, w: usize, l: isize) -> isize {
        if code == HC_ACTION as i32
            && l != 0
            && matches!(w as u32, WM_KEYDOWN | WM_SYSKEYDOWN)
            && RESULT.get().is_none()
        {
            // SAFETY: WH_KEYBOARD_LL provides a valid KBDLLHOOKSTRUCT for HC_ACTION.
            let event = unsafe { &*(l as *const KBDLLHOOKSTRUCT) };
            if event.flags & LLKHF_INJECTED == 0 && event.vkCode == u32::from(VK_ESCAPE) {
                return finish(PickOutcome::Cancelled);
            }
        }
        unsafe { CallNextHookEx(null_mut(), code, w, l) }
    }

    struct Tooltip {
        hwnd: HWND,
        monitors: Vec<HMONITOR>,
    }
    impl Drop for Tooltip {
        fn drop(&mut self) {
            // SAFETY: the picker thread owns this window.
            unsafe {
                DestroyWindow(self.hwnd);
            }
        }
    }
    unsafe extern "system" fn collect_monitor(
        m: HMONITOR,
        _: HDC,
        _: *mut RECT,
        data: isize,
    ) -> i32 {
        // SAFETY: EnumDisplayMonitors invokes callbacks synchronously with our Vec pointer.
        unsafe {
            (*(data as *mut Vec<HMONITOR>)).push(m);
        }
        1
    }
    impl Tooltip {
        fn new() -> io::Result<Self> {
            // SAFETY: standard STATIC control, no owner or activation, current thread only.
            unsafe {
                const SS_CENTER: u32 = 1;
                const SS_CENTERIMAGE: u32 = 0x200;
                let hwnd = CreateWindowExW(
                    WS_EX_TOOLWINDOW
                        | WS_EX_TOPMOST
                        | WS_EX_NOACTIVATE
                        | WS_EX_TRANSPARENT
                        | WS_EX_LAYERED,
                    windows_sys::w!("STATIC"),
                    null(),
                    WS_POPUP | WS_BORDER | SS_CENTER | SS_CENTERIMAGE,
                    0,
                    0,
                    0,
                    0,
                    null_mut(),
                    null_mut(),
                    GetModuleHandleW(null()),
                    null(),
                );
                if hwnd.is_null() {
                    return Err(io::Error::last_os_error());
                }
                let mut tip = Self {
                    hwnd,
                    monitors: Vec::new(),
                };
                if SetLayeredWindowAttributes(hwnd, 0, 245, LWA_ALPHA) == 0 {
                    return Err(io::Error::last_os_error());
                }
                SendMessageW(
                    hwnd,
                    WM_SETFONT,
                    GetStockObject(DEFAULT_GUI_FONT) as usize,
                    0,
                );
                if EnumDisplayMonitors(
                    null_mut(),
                    null(),
                    Some(collect_monitor),
                    std::ptr::addr_of_mut!(tip.monitors) as isize,
                ) == 0
                {
                    return Err(io::Error::last_os_error());
                }
                Ok(tip)
            }
        }
        fn update(&self, pt: POINT) -> io::Result<()> {
            // SAFETY: all coordinates are physical screen pixels under PerMonitorV2.
            unsafe {
                let monitor = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
                let index = self
                    .monitors
                    .iter()
                    .position(|&m| m == monitor)
                    .unwrap_or(0)
                    + 1;
                let mut info = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetMonitorInfoW(monitor, &mut info) == 0 {
                    return Err(io::Error::last_os_error());
                }
                let r = info.rcMonitor;
                let dpi = GetDpiForWindow(self.hwnd).max(96) as i32;
                let width = (510 * dpi / 96).min(r.right - r.left);
                let height = 32 * dpi / 96;
                let x = (pt.x + 16).clamp(r.left, r.right - width);
                let y = if pt.y + height + 22 > r.bottom {
                    pt.y - height - 16
                } else {
                    pt.y + 22
                };
                let text = format!(
                    "X: {}, Y: {} | Monitor {} — Klik Kiri pilih, Klik Kanan/Esc batal",
                    pt.x, pt.y, index
                );
                let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
                if SetWindowTextW(self.hwnd, wide.as_ptr()) == 0
                    || SetWindowPos(
                        self.hwnd,
                        HWND_TOPMOST,
                        x,
                        y,
                        width,
                        height,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    ) == 0
                {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            }
        }
    }

    fn run(stop: &OwnedHandle) -> io::Result<PickOutcome> {
        let tip = Tooltip::new()?;
        let _keyboard = Hook::install(WH_KEYBOARD_LL, Some(keyboard))?;
        let _mouse = Hook::install(WH_MOUSE_LL, Some(mouse))?;
        let mut pt = POINT::default();
        // SAFETY: stack buffers and the shutdown event outlive all synchronous calls.
        unsafe {
            if GetPhysicalCursorPos(&mut pt) == 0 {
                return Err(io::Error::last_os_error());
            }
            tip.update(pt)?;
            let mut msg = MSG::default();
            loop {
                match MsgWaitForMultipleObjectsEx(
                    1,
                    &stop.as_raw_handle(),
                    INFINITE,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                ) {
                    WAIT_OBJECT_0 => return Ok(PickOutcome::Cancelled),
                    WAIT_FAILED => return Err(io::Error::last_os_error()),
                    _ => {}
                }
                if PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    match msg.message {
                        WM_QUIT => return Ok(RESULT.get().unwrap_or(PickOutcome::Cancelled)),
                        MOVE => {
                            if let Some(pt) = LATEST.take() {
                                tip.update(pt)?;
                            }
                        }
                        _ => {
                            TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                    }
                }
            }
        }
    }
}
