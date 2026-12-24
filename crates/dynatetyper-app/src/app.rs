use crate::{
    state::{AppState, Command, Level},
    theme, ui,
};
use crossbeam_channel::{unbounded, Receiver};
use dynatetyper_core::{
    config::{default_config_path, ConfigStore},
    crypto::OsKeyStore,
    event::{CoreEvent, Repaint},
    input::{
        listener::GlobalKeyboardListener,
        runner::{Runner, RunnerHandle},
        SystemInput,
    },
};
use eframe::egui;
use std::{sync::Arc, time::Instant};

pub struct App {
    state: AppState,
    store: ConfigStore<OsKeyStore>,
    listener: Option<GlobalKeyboardListener>,
    runner: Option<Runner>,
    handle: Option<RunnerHandle>,
    events: Receiver<CoreEvent>,
    first_paint: Option<Instant>,
}

impl App {
    pub fn new(ctx: &egui::Context, started: Instant, log_failed: bool) -> Self {
        theme::install(ctx);
        let mut state = AppState::default();
        let store = ConfigStore::new(default_config_path(), OsKeyStore);
        state.reload(&store);
        let (tx, events) = unbounded();
        let ctx = ctx.clone();
        let repaint: Repaint = Arc::new(move || ctx.request_repaint());
        let listener = GlobalKeyboardListener::start(tx.clone(), Some(repaint.clone())).ok();
        state.listener_failed = listener.is_none();
        if state.listener_failed {
            tracing::error!("Keyboard listener unavailable");
        }
        if log_failed {
            state.notify(Level::Warning, "Log lokal tidak tersedia");
        }
        let runner = SystemInput::new()
            .map(|input| Runner::new(Arc::new(input), tx, Some(repaint)))
            .ok();
        if runner.is_none() {
            tracing::error!("Input initialization failed");
        }
        Self {
            state,
            store,
            listener,
            runner,
            handle: None,
            events,
            first_paint: Some(started),
        }
    }

    fn execute(&mut self) {
        let Some(cmd) = self.state.pending.take() else {
            return;
        };
        match cmd {
            Command::Start
                if self.handle.is_none()
                    && self.state.editable()
                    && !self.state.capturing
                    && self.state.dialog.is_none() =>
            {
                let Some(runner) = &self.runner else {
                    self.state
                        .notify(Level::Error, "Input Windows tidak tersedia");
                    return;
                };
                match runner.start(self.state.entries()) {
                    Ok(handle) => {
                        self.handle = Some(handle);
                        self.state.event(CoreEvent::RunStarted);
                        self.sync_running();
                    }
                    Err(e) => self.state.notify(Level::Warning, e),
                }
            }
            Command::Start => {}
            Command::Stop => {
                if let Some(h) = &mut self.handle {
                    h.stop();
                }
            }
            Command::Reload => {
                self.state.reload(&self.store);
                if self.state.read_only.is_none() {
                    self.state.notify(Level::Success, "Config berhasil dimuat");
                } else {
                    self.state
                        .notify(Level::Warning, "Config masih belum dapat dibaca");
                }
            }
            Command::Change(c) => {
                if let Err(e) = self.state.apply(&self.store, c) {
                    tracing::warn!("Config change rejected or save failed");
                    self.state.notify(Level::Error, e);
                }
            }
        }
    }
    fn sync_running(&self) {
        if let Some(l) = &self.listener {
            l.set_running(self.state.running);
        }
    }
    fn shutdown(&mut self) {
        if let Some(mut handle) = self.handle.take() {
            handle.stop();
        }
        if let Some(mut l) = self.listener.take() {
            if l.stop().is_err() {
                tracing::warn!("Failed to stop keyboard listener");
            }
        }
    }
}
impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        if self.state.capturing && !self.state.listener_failed {
            input.events.retain(|e| {
                !matches!(
                    e,
                    egui::Event::Key { .. }
                        | egui::Event::Text(_)
                        | egui::Event::Paste(_)
                        | egui::Event::Cut
                        | egui::Event::Copy
                )
            });
        }
    }
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.state.capturing && !ctx.input(|i| i.focused) {
            self.state.cancel_capture();
            if let Some(l) = &self.listener {
                l.cancel_capture();
            }
        }
        while let Ok(e) = self.events.try_recv() {
            if matches!(e, CoreEvent::RunFinished | CoreEvent::RunStopped) {
                self.handle.take();
            }
            self.state.event(e);
            self.execute();
            self.sync_running();
        }
        let capturing = self.state.capturing;
        ui::show(ctx, &mut self.state);
        if let Some(listener) = &self.listener {
            if !capturing && self.state.capturing {
                if let Err(e) = listener.start_capture() {
                    self.state.cancel_capture();
                    self.state.notify(Level::Error, e);
                }
            } else if !self.state.capturing && listener.is_capturing() {
                listener.cancel_capture();
            }
        }
        if self.state.pending.is_some() {
            self.execute();
            ctx.request_repaint();
        }
        if let Some(start) = self.first_paint {
            if !ctx.will_discard() {
                self.first_paint = None;
                ctx.debug_painter().add(egui::PaintCallback {
                    rect: ctx.content_rect(),
                    callback: Arc::new(eframe::egui_glow::CallbackFn::new(move |_, _| {
                        tracing::info!("First frame painted in {} ms", start.elapsed().as_millis());
                    })),
                });
            }
        }
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.shutdown();
    }
}
impl Drop for App {
    fn drop(&mut self) {
        self.shutdown();
    }
}
