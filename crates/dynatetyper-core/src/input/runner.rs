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
            let msg = "Tidak ada entry aktif untuk dijalankan".to_string();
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
                    if let Action::Keyboard { keys } = &entry.action {
                        if !matches!(e, InputError::UnsupportedKey(_)) {
                            let _ = input.release_keys(keys);
                        }
                    }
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

fn run(e: &Entry, input: &dyn InputSink, stop: &Stop) -> Result<(), super::InputError> {
    let mut tick = Instant::now();
    let interval = Duration::from_millis(e.interval_ms);
    let end = (e.duration_ms > 0).then(|| tick + Duration::from_millis(e.duration_ms));
    let mut count = 0;
    loop {
        let mut stopped = stop.0.lock();
        let deadline = end.map_or(tick, |end| end.min(tick));
        while !*stopped && Instant::now() < deadline {
            stop.1.wait_until(&mut stopped, deadline);
        }
        if *stopped || end.is_some_and(|end| Instant::now() >= end) {
            break;
        }
        drop(stopped);
        match &e.action {
            Action::Keyboard { keys } => input.key_combo(keys)?,
            Action::Mouse {
                button,
                position_mode,
                x,
                y,
                clicks_per_trigger,
            } => {
                let p = (*position_mode == PositionMode::Fixed).then_some(Point { x: *x, y: *y });
                input.mouse_click(*button, p, *clicks_per_trigger)?
            }
        }
        count += 1;
        if e.max_executions != 0 && count >= e.max_executions {
            break;
        }
        tick += interval;
    }
    Ok(())
}
