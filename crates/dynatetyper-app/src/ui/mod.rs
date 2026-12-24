mod capture;
mod entries;
mod header;
mod modals;
mod read_only_banner;
mod security;
mod visual_keyboard;

use crate::{state::*, theme::*};
use dynatetyper_core::{input::keyboard::is_modifier, Action, Entry};
use eframe::egui::{self, Align, Layout, RichText, Ui};
use std::time::{Duration, Instant};

pub fn show(ctx: &egui::Context, s: &mut AppState) {
    let now = Instant::now();
    s.flashes.retain(|_, end| *end > now);
    if s.popup
        .as_ref()
        .is_some_and(|(_, start)| start.elapsed() >= Duration::from_millis(460))
    {
        s.popup = None;
    }
    egui::TopBottomPanel::top("header")
        .frame(
            egui::Frame::new()
                .fill(PANEL)
                .inner_margin(egui::Margin::symmetric(20, 14)),
        )
        .show(ctx, |ui| header::show(ui, s));
    egui::TopBottomPanel::bottom("security")
        .frame(
            egui::Frame::new()
                .fill(PANEL)
                .inner_margin(egui::Margin::symmetric(20, 12)),
        )
        .show(ctx, |ui| security::show(ui, s));
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(BG).inner_margin(16))
        .show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 10.;
                    read_only_banner::show(ui, s);
                    capture::show(ui, s);
                    entries::show(ui, s);
                });
        });
    modals::show(ctx, s);
    if s.popup.is_some() || !s.flashes.is_empty() {
        ctx.request_repaint_after(Duration::from_millis(16));
    } else if s.running {
        ctx.request_repaint_after(Duration::from_millis(50));
    }
}
fn badges(ui: &mut Ui, entry: &Entry) {
    match &entry.action {
        Action::Keyboard { keys } => key_badges(ui, keys),
        Action::Mouse {
            button,
            clicks_per_trigger,
            ..
        } => badge(
            ui,
            &format!("Mouse · {button:?} ×{clicks_per_trigger}"),
            GOLD,
        ),
    }
}
fn key_badges(ui: &mut Ui, keys: &[String]) {
    ui.spacing_mut().item_spacing.x = 4.;
    for (i, key) in keys.iter().enumerate() {
        if i > 0 {
            ui.colored_label(MUTED, "+");
        }
        badge(
            ui,
            key,
            if is_modifier(key) {
                egui::Color32::from_rgb(167, 153, 255)
            } else {
                BLUE
            },
        );
    }
}
fn fields(ui: &mut Ui, entry: &mut Entry) {
    ui.columns(3, |cols| {
        for (ui, (label, v, range)) in cols.iter_mut().zip([
            ("Interval (ms)", &mut entry.interval_ms, 10..=10000),
            ("Durasi (ms, 0 = ∞)", &mut entry.duration_ms, 0..=3600000),
            (
                "Maks Eksekusi (0 = ∞)",
                &mut entry.max_executions,
                0..=i64::MAX as u64,
            ),
        ]) {
            ui.colored_label(MUTED, label);
            ui.add_sized(
                [ui.available_width(), 29.],
                egui::DragValue::new(v)
                    .range(range)
                    .update_while_editing(false),
            );
        }
    });
}
fn conflict(ui: &mut Ui, e: &Entry) {
    if let Some(msg) = AppState::conflict(e) {
        egui::Frame::new()
            .fill(GOLD.gamma_multiply(0.1))
            .corner_radius(6)
            .inner_margin(8)
            .show(ui, |ui| {
                ui.colored_label(GOLD, msg);
            });
    }
}
