use std::{io, ptr::null};
use windows_sys::Win32::{
    Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE},
    System::Threading::CreateMutexW,
    UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW},
};
pub struct Instance(HANDLE);
impl Instance {
    pub fn acquire() -> io::Result<Option<Self>> {
        // SAFETY: wide string literals are terminated. No security attributes or ownership required.
        unsafe {
            let handle = CreateMutexW(
                null(),
                0,
                windows_sys::w!("Local\\DynateTyper_SingleInstance_v1"),
            );
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let exists = GetLastError() == ERROR_ALREADY_EXISTS;
            let guard = Self(handle);
            if exists {
                let window = FindWindowW(null(), windows_sys::w!("DynateTyper"));
                if !window.is_null() {
                    ShowWindow(window, SW_SHOW);
                    ShowWindow(window, SW_RESTORE);
                    SetForegroundWindow(window);
                }
                return Ok(None);
            }
            Ok(Some(guard))
        }
    }
}
impl Drop for Instance {
    fn drop(&mut self) {
        // SAFETY: owned handle from CreateMutexW, closed once.
        unsafe {
            CloseHandle(self.0);
        }
    }
}
