use super::{simulation, InputError};
use crate::{MouseButton, Point};
use enigo::{Button, Coordinate, Enigo, Mouse};
pub fn to_button(b: MouseButton) -> Button {
    match b {
        MouseButton::Left => Button::Left,
        MouseButton::Right => Button::Right,
        MouseButton::Middle => Button::Middle,
    }
}

pub(super) fn move_to(input: &mut Enigo, p: Point) -> Result<(), InputError> {
    #[cfg(windows)]
    {
        // Enigo normalizes Abs against the primary display only.
        let (w, h) = input.main_display().map_err(simulation)?;
        if !(0..w).contains(&p.x) || !(0..h).contains(&p.y) {
            // SAFETY: accepts signed screen coordinates by value.
            if unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::SetPhysicalCursorPos(p.x, p.y)
            } == 0
            {
                return Err(simulation(std::io::Error::last_os_error()));
            }
            return Ok(());
        }
    }
    input
        .move_mouse(p.x, p.y, Coordinate::Abs)
        .map_err(simulation)
}
