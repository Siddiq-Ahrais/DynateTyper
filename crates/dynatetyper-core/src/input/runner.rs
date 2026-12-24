use super::{InputError, InputSink};
use crate::{
    event::{CoreEvent, Events, Repaint},
    models::*,
    profiles::ProfileService,
};
use crossbeam_channel::Sender;
use parking_lot::{Condvar, Mutex};
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[cfg(windows)]
struct Timer;
#[cfg(windows)]
impl Drop for Timer {
    fn drop(&mut self) {
        // SAFETY: this guard is constructed only after a successful matching request.
        unsafe {
            windows_sys::Win32::Media::timeEndPeriod(1);
        }
    }
}

type Stop = Arc<(Mutex<bool>, Condvar)>;
pub struct Runner {
    input: Arc<dyn InputSink>,
    events: Events,
}
pub struct RunnerHandle {
    stop: Stop,
    active_entries: Arc<AtomicUsize>,
    threads: Vec<JoinHandle<()>>,
}
impl RunnerHandle {
    pub fn is_running(&self) -> bool {
        self.active_entries.load(Ordering::Acquire) != 0
    }
    pub fn stop(&mut self) {
        *self.stop.0.lock() = true;
        self.stop.1.notify_all();
        self.join();
    }
    pub fn join(&mut self) {
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}
impl Drop for RunnerHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Runner {
    pub fn new(
        input: Arc<dyn InputSink>,
        sender: Sender<CoreEvent>,
        repaint: Option<Repaint>,
    ) -> Self {
        Self {
            input,
            events: Events(sender, repaint),
        }
    }
    pub fn start(&self, entries: &[Entry]) -> Result<RunnerHandle, String> {
        let entries: Vec<_> = entries.iter().filter(|e| e.enabled).collect();
        if entries.is_empty() {
            let msg = "No active action to run".to_string();
            self.events.emit(CoreEvent::Warning(msg.clone()));
            return Err(msg);
        }
        for e in &entries {
            ProfileService::validate_entry(e)?;
        }
        let stop = Arc::new((Mutex::new(false), Condvar::new()));
        let active_entries = Arc::new(AtomicUsize::new(entries.len()));
        let mut handle = RunnerHandle {
            stop: stop.clone(),
            active_entries: active_entries.clone(),
            threads: Vec::new(),
        };
        // Hold the gate until all workers exist and RunStarted has been published.
        let mut gate = stop.0.lock();
        #[cfg(windows)]
        // SAFETY: the shared guard balances exactly one successful request.
        let timer = Arc::new(
            (unsafe { windows_sys::Win32::Media::timeBeginPeriod(1) } == 0).then(|| Timer),
        );
        for entry in entries {
            let entry = entry.clone();
            let input = self.input.clone();
            let events = self.events.clone();
            let signal = stop.clone();
            let active = active_entries.clone();
            #[cfg(windows)]
            let period = timer.clone();
            let worker = thread::Builder::new().spawn(move || {
                #[cfg(windows)]
                let _period = period;
                if *signal.0.lock() && active.load(Ordering::Acquire) == 0 {
                    return;
                }
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    run(&entry, input.as_ref(), &signal)
                }));
                if let Err(e) = result
                    .unwrap_or_else(|_| Err(InputError::SimulationFailed("Input panic".into())))
                {
                    events.emit(CoreEvent::Warning(e.to_string()));
                }
                events.emit(CoreEvent::EntryFinished(entry.id));
                if active.fetch_sub(1, Ordering::AcqRel) == 1 {
                    let stopped = *signal.0.lock();
                    events.emit(if stopped {
                        CoreEvent::RunStopped
                    } else {
                        CoreEvent::RunFinished
                    });
                }
            });
            match worker {
                Ok(t) => handle.threads.push(t),
                Err(e) => {
                    active_entries.store(0, Ordering::Release);
                    *gate = true;
                    drop(gate);
                    return Err(e.to_string());
                }
            }
        }
        self.events.emit(CoreEvent::RunStarted);
        drop(gate);
        Ok(handle)
    }
}

struct ReleaseGuard<'a> {
    input: &'a dyn InputSink,
    keys: &'a [String],
    armed: bool,
}
impl Drop for ReleaseGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            let _ = self.input.release_keys(self.keys);
        }
    }
}

fn wait_until_or_stop(stop: &Stop, deadline: Instant, end: Option<Instant>) -> bool {
    let target = end.map_or(deadline, |end| end.min(deadline));
    let mut stopped = stop.0.lock();
    while !*stopped && Instant::now() < target {
        stop.1.wait_until(&mut stopped, target);
    }
    *stopped || end.is_some_and(|end| Instant::now() >= end)
}

fn execute_keyboard_step(
    input: &dyn InputSink,
    keys: &[String],
    hold_ms: u64,
    stop: &Stop,
    end: Option<Instant>,
) -> Result<bool, super::InputError> {
    if hold_ms == 0 {
        if let Err(err) = input.key_combo(keys) {
            if !matches!(err, InputError::UnsupportedKey(_)) {
                let _ = input.release_keys(keys);
            }
            return Err(err);
        }
        return Ok(false);
    }
    input.press_keys(keys)?;
    let mut guard = ReleaseGuard {
        input,
        keys,
        armed: true,
    };
    let interrupted =
        wait_until_or_stop(stop, Instant::now() + Duration::from_millis(hold_ms), end);
    guard.armed = false;
    input.release_keys(keys)?;
    Ok(interrupted)
}

fn run(e: &Entry, input: &dyn InputSink, stop: &Stop) -> Result<(), super::InputError> {
    let interval = Duration::from_millis(e.interval_ms);
    let started = Instant::now();
    let end = (e.duration_ms > 0).then(|| started + Duration::from_millis(e.duration_ms));
    match &e.action {
        Action::Mouse {
            button,
            position_mode,
            x,
            y,
            clicks_per_trigger,
        } => {
            let mut tick = started;
            let mut count = 0u64;
            loop {
                if wait_until_or_stop(stop, tick, end) {
                    break;
                }
                let p = (*position_mode == PositionMode::Fixed).then_some(Point { x: *x, y: *y });
                input.mouse_click(*button, p, *clicks_per_trigger)?;
                count += 1;
                if e.max_executions != 0 && count >= e.max_executions {
                    break;
                }
                tick += interval;
            }
        }
        Action::Keyboard {
            timing_mode,
            hold_mode,
            hold_ms: fixed_hold_ms,
            ..
        } => {
            let steps = e.action.keyboard_steps();
            if steps.is_empty() {
                return Ok(());
            }
            let mut next_tick = started;
            let mut cycles = 0u64;
            'cycles: loop {
                for (idx, step) in steps.iter().enumerate() {
                    if wait_until_or_stop(stop, next_tick, end) {
                        break 'cycles;
                    }
                    let step_started = Instant::now();
                    let hold_ms = match hold_mode {
                        KeyHoldMode::Fixed => *fixed_hold_ms,
                        KeyHoldMode::Recorded => step.hold_ms,
                    };
                    if execute_keyboard_step(input, &step.keys, hold_ms, stop, end)? {
                        break 'cycles;
                    }
                    if idx + 1 < steps.len() {
                        next_tick = match timing_mode {
                            KeyboardTimingMode::Fixed => {
                                if hold_ms == 0 {
                                    step_started + interval
                                } else {
                                    Instant::now() + interval
                                }
                            }
                            KeyboardTimingMode::Recorded => {
                                step_started + Duration::from_millis(step.delay_after_ms)
                            }
                        };
                    } else {
                        cycles += 1;
                        if e.max_executions != 0 && cycles >= e.max_executions {
                            break 'cycles;
                        }
                        next_tick = if hold_ms == 0 && steps.len() == 1 {
                            next_tick + interval
                        } else {
                            Instant::now() + interval
                        };
                    }
                }
            }
        }
    }
    Ok(())
}
