#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod app;
mod logging;
mod position_picker;
#[cfg(windows)]
mod single_instance;
mod state;
mod theme;
#[cfg(windows)]
mod tray;
mod ui;
#[cfg(windows)]
mod window_input;
use eframe::egui;
use std::time::Instant;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let started = Instant::now();
    #[cfg(windows)]
    let Some(_instance) = single_instance::Instance::acquire()?
    else {
        return Ok(());
    };
    let logs = logging::init();
    let image =
        image::load_from_memory(include_bytes!("../../../assets/icons/icon.png"))?.into_rgba8();
    let icon = egui::IconData {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("DynateTyper")
            .with_inner_size([450., 640.])
            .with_min_inner_size([410., 520.])
            .with_icon(icon),
        ..Default::default()
    };
    let log_failed = logs.is_err();
    eframe::run_native(
        "DynateTyper",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, started, log_failed)))),
    )?;
    Ok(())
}
