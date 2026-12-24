pub mod keyboard;
pub mod listener;
pub mod mouse;
pub mod runner;
use crate::{MouseButton, Point};
use enigo::{Direction, Enigo, Key, Keyboard, Mouse};
use parking_lot::Mutex;
use std::time::Instant;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum InputError {
    #[error("Key tidak didukung: {0}")]
    UnsupportedKey(String),
    #[error("Simulasi gagal: {0}")]
    SimulationFailed(String),
}
fn simulation(e: impl ToString) -> InputError {
    InputError::SimulationFailed(e.to_string())
}

pub trait InputSink: Send + Sync {
    fn key_combo(&self, keys: &[String]) -> Result<(), InputError>;
    fn press_keys(&self, keys: &[String]) -> Result<(), InputError>;
    fn mouse_click(
        &self,
        button: MouseButton,
        position: Option<Point>,
        clicks: u8,
    ) -> Result<(), InputError>;
    fn release_keys(&self, keys: &[String]) -> Result<(), InputError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputCall {
    KeyCombo(Vec<String>),
    PressKeys(Vec<String>),
    MouseClick(MouseButton, Option<Point>, u8),
    ReleaseKeys(Vec<String>),
}
#[derive(Default)]
pub struct MockInput {
    calls: Mutex<Vec<(Instant, InputCall)>>,
    next_key_error: Mutex<Option<InputError>>,
}
impl MockInput {
    pub fn fail_next_combo(&self, error: InputError) {
        *self.next_key_error.lock() = Some(error);
    }
    pub fn calls(&self) -> Vec<(Instant, InputCall)> {
        self.calls.lock().clone()
    }
    fn record(&self, call: InputCall) {
        self.calls.lock().push((Instant::now(), call));
    }
}
impl InputSink for MockInput {
    fn key_combo(&self, keys: &[String]) -> Result<(), InputError> {
        self.record(InputCall::KeyCombo(keys.to_vec()));
        self.next_key_error.lock().take().map_or(Ok(()), Err)
    }
    fn press_keys(&self, keys: &[String]) -> Result<(), InputError> {
        self.record(InputCall::PressKeys(keys.to_vec()));
        self.next_key_error.lock().take().map_or(Ok(()), Err)
    }
    fn mouse_click(&self, b: MouseButton, p: Option<Point>, n: u8) -> Result<(), InputError> {
        self.record(InputCall::MouseClick(b, p, n));
        Ok(())
    }
    fn release_keys(&self, keys: &[String]) -> Result<(), InputError> {
        self.record(InputCall::ReleaseKeys(keys.to_vec()));
        Ok(())
    }
}

pub struct SystemInput(Mutex<Enigo>);
impl SystemInput {
    pub fn new() -> Result<Self, InputError> {
        Ok(Self(Mutex::new(
            Enigo::new(&Default::default()).map_err(simulation)?,
        )))
    }
}

#[derive(Clone, Copy)]
struct Stroke {
    key: Key,
    #[cfg(windows)]
    keypad_enter: bool,
}
impl Stroke {
    fn from_name(s: &str) -> Result<Self, InputError> {
        Ok(Self {
            key: keyboard::to_key(s)?,
            #[cfg(windows)]
            keypad_enter: s.eq_ignore_ascii_case("NumEnter"),
        })
    }
    fn send(self, io: &mut Enigo, direction: Direction) -> Result<(), InputError> {
        #[cfg(windows)]
        if self.keypad_enter {
            // Enigo's VK_RETURN lacks the extended flag required by keypad Enter.
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
            let flags = KEYEVENTF_EXTENDEDKEY
                | if direction == Direction::Release {
                    KEYEVENTF_KEYUP
                } else {
                    0
                };
            let input = INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_RETURN,
                        wScan: 28,
                        dwFlags: flags,
                        ..Default::default()
                    },
                },
            };
            // SAFETY: input points to one initialized keyboard record.
            return if unsafe { SendInput(1, &input, std::mem::size_of::<INPUT>() as i32) } == 1 {
                Ok(())
            } else {
                Err(simulation(std::io::Error::last_os_error()))
            };
        }
        io.key(self.key, direction).map_err(simulation)
    }
}
struct Held<'a> {
    io: &'a mut Enigo,
    keys: Vec<Stroke>,
}
impl Held<'_> {
    fn release(&mut self) -> Result<(), InputError> {
        let mut result = Ok(());
        while let Some(key) = self.keys.pop() {
            result = result.and(key.send(self.io, Direction::Release));
        }
        result
    }
}
impl Drop for Held<'_> {
    fn drop(&mut self) {
        let _ = self.release();
    }
}

impl InputSink for SystemInput {
    fn key_combo(&self, keys: &[String]) -> Result<(), InputError> {
        let mut ordered = keys.iter().collect::<Vec<_>>();
        ordered.sort_by_key(|k| !keyboard::is_modifier(k));
        let strokes = ordered
            .into_iter()
            .map(|name| Stroke::from_name(name))
            .collect::<Result<Vec<_>, _>>()?;
        let mut io = self.0.lock();
        let mut held = Held {
            io: &mut io,
            keys: Vec::with_capacity(keys.len()),
        };
        for key in strokes {
            held.keys.push(key);
            key.send(held.io, Direction::Press)?;
        }
        held.release()
    }
    fn press_keys(&self, keys: &[String]) -> Result<(), InputError> {
        let mut ordered = keys.iter().collect::<Vec<_>>();
        ordered.sort_by_key(|k| !keyboard::is_modifier(k));
        let strokes = ordered
            .into_iter()
            .map(|name| Stroke::from_name(name))
            .collect::<Result<Vec<_>, _>>()?;
        let mut io = self.0.lock();
        let mut pressed: Vec<Stroke> = Vec::with_capacity(strokes.len());
        for key in strokes {
            if let Err(err) = key.send(&mut io, Direction::Press) {
                while let Some(prev) = pressed.pop() {
                    let _ = prev.send(&mut io, Direction::Release);
                }
                return Err(err);
            }
            pressed.push(key);
        }
        Ok(())
    }
    fn mouse_click(&self, b: MouseButton, p: Option<Point>, n: u8) -> Result<(), InputError> {
        let mut io = self.0.lock();
        if let Some(p) = p {
            mouse::move_to(&mut io, p)?
        }
        for _ in 0..n {
            io.button(mouse::to_button(b), Direction::Click)
                .map_err(simulation)?
        }
        Ok(())
    }
    fn release_keys(&self, keys: &[String]) -> Result<(), InputError> {
        let mut ordered = keys.iter().collect::<Vec<_>>();
        ordered.sort_by_key(|k| !keyboard::is_modifier(k));
        let mut io = self.0.lock();
        let mut result = Ok(());
        for name in ordered.into_iter().rev() {
            result = result
                .and(Stroke::from_name(name).and_then(|k| k.send(&mut io, Direction::Release)))
        }
        result
    }
}
