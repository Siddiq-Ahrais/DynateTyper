use crate::{
    position_picker::{PickOutcome, Picker},
    state::{AppState, Command, Level},
    theme,
    tray::{Event as TrayEvent, Tray},
    ui,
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
    tray: Option<Tray>,
    picker: Option<Picker>,
    repaint: Repaint,
    state: AppState,
    store: ConfigStore<OsKeyStore>,
    listener: Option<GlobalKeyboardListener>,
    runner: Option<Runner>,
    handle: Option<RunnerHandle>,
    events: Receiver<CoreEvent>,
    first_paint: Option<Instant>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, started: Instant, log_failed: bool) -> Self {
        let ctx = &cc.egui_ctx;
        theme::install(ctx);
        let mut state = AppState::default();
        let store = ConfigStore::new(default_config_path(), OsKeyStore);
        state.reload(&store);
        let (tx, events) = unbounded();
        let repaint = crate::tray::repaint_callback(cc);
        let tray = Tray::new(cc, repaint.clone())
            .map_err(|_| tracing::warn!("Tray initialization failed"))
            .ok();
        state.tray_available = tray.is_some();
        let listener = GlobalKeyboardListener::start(tx.clone(), Some(repaint.clone())).ok();
        state.listener_failed = listener.is_none();
        if state.listener_failed {
            tracing::error!("Keyboard listener unavailable");
        }
        if log_failed {
            state.notify(Level::Warning, "Log lokal tidak tersedia");
        }
        let runner = SystemInput::new()
            .map(|input| Runner::new(Arc::new(input), tx, Some(repaint.clone())))
            .ok();
        if runner.is_none() {
            tracing::error!("Input initialization failed");
        }
        Self {
            tray,
            picker: None,
            repaint,
            state,
            store,
            listener,
            runner,
            handle: None,
            events,
            first_paint: Some(started),
        }
    }

    fn execute(&mut self, ctx: &egui::Context) {
        let Some(cmd) = self.state.pending.take() else {
            return;
        };
        match cmd {
            Command::Hide => {
                if self.state.tray_available && !self.state.capturing && self.picker.is_none() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                }
            }
            Command::Pick(target) => {
                if self.state.begin_pick(target) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    match Picker::start(self.repaint.clone()) {
                        Ok(p) => self.picker = Some(p),
                        Err(e) => self.picked(ctx, Err(e)),
                    }
                }
            }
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
        if let Some(tray) = &self.tray {
            tray.set_running(self.state.running);
        }
        if let Some(l) = &self.listener {
            l.set_running(self.state.running);
        }
    }
    fn restore(ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }
    fn picked(&mut self, ctx: &egui::Context, result: std::io::Result<PickOutcome>) {
        self.picker.take();
        Self::restore(ctx);
        match result {
            Ok(outcome) => self.state.finish_pick(outcome),
            Err(_) => {
                tracing::warn!("Position picker failed");
                self.state.finish_pick(PickOutcome::Cancelled);
                self.state.notify(
                    Level::Error,
                    "Pemilih posisi gagal. Masukkan X dan Y secara manual.",
                );
            }
        }
    }
    fn native_events(&mut self, ctx: &egui::Context) {
        while let Some(event) = self.tray.as_ref().and_then(|t| t.events.try_recv().ok()) {
            match event {
                TrayEvent::Show | TrayEvent::Lost => {
                    if matches!(event, TrayEvent::Lost) {
                        tracing::warn!("Tray icon lost");
                        self.state.tray_available = false;
                        self.tray.take();
                    }
                    if self.picker.is_some() {
                        self.picked(ctx, Ok(PickOutcome::Cancelled));
                    } else {
                        Self::restore(ctx);
                    }
                }
                TrayEvent::Run | TrayEvent::Stop => {
                    self.state.event(if matches!(event, TrayEvent::Stop) {
                        CoreEvent::ShortcutStop
                    } else {
                        CoreEvent::ShortcutRun
                    });
                    self.execute(ctx);
                }
                TrayEvent::Exit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            }
        }
        if let Some(result) = self.picker.as_ref().and_then(|p| p.result.try_recv().ok()) {
            self.picked(ctx, result);
        }
    }
    fn shutdown(&mut self) {
        self.picker.take();
        if let Some(mut handle) = self.handle.take() {
            handle.stop();
        }
        if let Some(mut l) = self.listener.take() {
            if l.stop().is_err() {
                tracing::warn!("Failed to stop keyboard listener");
            }
        }
        self.tray.take();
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
            self.execute(ctx);
            self.sync_running();
        }
        self.native_events(ctx);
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
            self.execute(ctx);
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
