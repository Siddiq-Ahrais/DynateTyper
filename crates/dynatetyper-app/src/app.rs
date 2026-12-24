use crate::{
    position_picker::{PickOutcome, Picker},
    state::{AppState, Change, Command, Level},
    theme,
    tray::{Event as TrayEvent, Tray},
    ui,
    window_input::WindowInput,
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
    window_input: Option<WindowInput>,
    picker: Option<Picker>,
    repaint: Repaint,
    state: AppState,
    store: ConfigStore<OsKeyStore>,
    listener: GlobalKeyboardListener,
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
        if let Some(t) = &tray {
            t.set_hotkey(&state.config.toggle_hotkey);
        }
        let (listener, listener_failed) =
            match GlobalKeyboardListener::start(tx.clone(), Some(repaint.clone())) {
                Ok(listener) => {
                    tracing::info!("Keyboard listener started (WH_KEYBOARD_LL active)");
                    (listener, false)
                }
                Err(err) => {
                    tracing::error!(
                        "Keyboard listener unavailable ({err}); using focused-window fallback"
                    );
                    (
                        GlobalKeyboardListener::start_fallback(tx.clone(), Some(repaint.clone())),
                        true,
                    )
                }
            };
        state.listener_failed = listener_failed;
        let _ = listener.set_toggle_hotkey(&state.config.toggle_hotkey);
        let window_input = WindowInput::install(cc, listener.window_bridge())
            .map_err(|err| tracing::warn!("Window keyboard fallback unavailable ({err})"))
            .ok();
        if log_failed {
            state.notify(Level::Warning, "Local log unavailable");
        }
        let runner = SystemInput::new()
            .map(|input| Runner::new(Arc::new(input), tx, Some(repaint.clone())))
            .ok();
        if runner.is_none() {
            tracing::error!("Input initialization failed");
        }
        Self {
            tray,
            window_input,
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

    fn sync_hotkey(&self) {
        if let Some(tray) = &self.tray {
            tray.set_hotkey(&self.state.config.toggle_hotkey);
        }
        let _ = self
            .listener
            .set_toggle_hotkey(&self.state.config.toggle_hotkey);
    }

    fn execute(&mut self, ctx: &egui::Context) {
        let Some(cmd) = self.state.pending.take() else {
            return;
        };
        match cmd {
            Command::Hide => {
                if self.state.tray_available
                    && !self.state.capturing
                    && !self.state.rebinding_hotkey
                    && self.picker.is_none()
                {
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
            Command::RecordManualKey(key) => {
                if self.state.capturing {
                    if let Some(event) = self.listener.record_manual_step(vec![key]) {
                        self.state.event(event);
                    }
                }
            }
            Command::Start
                if self.handle.is_none()
                    && self.state.editable()
                    && !self.state.capturing
                    && !self.state.rebinding_hotkey
                    && self.state.dialog.is_none() =>
            {
                if self.runner.is_none() {
                    self.state.notify(Level::Error, "Windows input unavailable");
                    return;
                }
                if let Err(e) = self.state.apply(&self.store, Change::SaveActive) {
                    self.state.notify(Level::Error, e);
                }
                let entry = match self.state.active_run_entry() {
                    Ok(entry) => entry,
                    Err(e) => {
                        self.state.notify(Level::Warning, e);
                        return;
                    }
                };
                let Some(runner) = &self.runner else {
                    self.state.notify(Level::Error, "Windows input unavailable");
                    return;
                };
                match runner.start(&[entry]) {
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
                    self.state.notify(Level::Success, "Config loaded");
                } else {
                    self.state.notify(Level::Warning, "Config still unreadable");
                }
                self.sync_hotkey();
            }
            Command::Change(c) => {
                if let Err(e) = self.state.apply(&self.store, c) {
                    tracing::warn!("Config change rejected or save failed");
                    self.state.notify(Level::Error, e);
                } else {
                    self.sync_hotkey();
                }
            }
        }
    }
    fn sync_running(&self) {
        if let Some(tray) = &self.tray {
            tray.set_running(self.state.running);
        }
        self.listener.set_running(self.state.running);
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
                    "Position picker failed. Enter X and Y manually.",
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
        self.window_input.take();
        self.picker.take();
        if let Some(mut handle) = self.handle.take() {
            handle.stop();
        }
        if self.listener.stop().is_err() {
            tracing::warn!("Failed to stop keyboard listener");
        }
        self.tray.take();
    }
}
impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        if self.state.capturing || self.state.rebinding_hotkey {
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
        let lost_focus = ctx.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::WindowFocused(false)))
        });
        if self.state.rebinding_hotkey && lost_focus {
            self.state.cancel_hotkey_rebind();
            self.listener.cancel_hotkey_rebind();
        }
        while let Ok(e) = self.events.try_recv() {
            if matches!(e, CoreEvent::RunFinished | CoreEvent::RunStopped) {
                self.handle.take();
            }
            if matches!(e, CoreEvent::CaptureCancelled) && self.state.capturing {
                let (ll, fb) = self.listener.capture_event_counts();
                tracing::info!(
                    "Sequence capture cancelled via Esc (ll_events={ll}, fallback_events={fb})"
                );
            }
            self.state.event(e);
            self.execute(ctx);
            self.sync_running();
        }
        self.native_events(ctx);
        let capturing = self.state.capturing;
        let rebinding = self.state.rebinding_hotkey;
        ui::show(ctx, &mut self.state);
        if !capturing && self.state.capturing {
            if let Err(e) = self.listener.start_sequence_capture() {
                self.state.cancel_capture();
                self.state.notify(Level::Error, e);
            } else {
                tracing::info!("Sequence capture started");
                ctx.request_repaint();
            }
        } else if capturing && !self.state.capturing {
            let (ll, fb) = self.listener.capture_event_counts();
            tracing::info!(
                "Sequence capture ended (steps={}, ll_events={ll}, fallback_events={fb})",
                self.state.keyboard_steps().len()
            );
            if self.listener.is_capturing() {
                self.listener.cancel_capture();
            }
            ctx.request_repaint();
        } else if !self.state.capturing && self.listener.is_capturing() {
            self.listener.cancel_capture();
        }
        if !rebinding && self.state.rebinding_hotkey {
            if let Err(e) = self.listener.start_hotkey_rebind() {
                self.state.cancel_hotkey_rebind();
                self.state.notify(Level::Error, e);
            } else {
                ctx.request_repaint();
            }
        } else if !self.state.rebinding_hotkey && self.listener.is_rebinding_hotkey() {
            self.listener.cancel_hotkey_rebind();
            ctx.request_repaint();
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
