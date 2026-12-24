mod capture;
mod header;
mod modals;
mod mouse;
mod read_only_banner;

use crate::{state::*, theme::*};
use dynatetyper_core::Entry;
use eframe::egui::{self, RichText, Stroke, Ui};
use std::time::Duration;

pub fn show(ctx: &egui::Context, s: &mut AppState) {
    egui::TopBottomPanel::top("header")
        .frame(
            egui::Frame::new()
                .fill(BG)
                .inner_margin(egui::Margin::symmetric(12, 8)),
        )
        .show(ctx, |ui| header::show(ui, s));
    egui::TopBottomPanel::bottom("actions")
        .frame(
            egui::Frame::new()
                .fill(BG)
                .inner_margin(egui::Margin::symmetric(12, 10)),
        )
        .show(ctx, |ui| bottom_bar(ui, s));
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(BG).inner_margin(12))
        .show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.;
                    if s.read_only.is_some() {
                        read_only_banner::show(ui, s);
                    }
                    match s.mode {
                        Mode::Mouse => mouse::show(ui, s),
                        Mode::Keyboard => capture::show(ui, s),
                    }
                });
        });
    modals::show(ctx, s);
    if s.running || s.capturing {
        ctx.request_repaint_after(Duration::from_millis(50));
    }
}

fn bottom_bar(ui: &mut Ui, s: &mut AppState) {
    ui.horizontal(|ui| {
        let spacing = ui.spacing().item_spacing.x;
        let hotkey_w = 128.;
        let primary_w = (ui.available_width() - hotkey_w - spacing).max(80.);
        if s.running {
            let label = format!("Stop ({})", s.config.toggle_hotkey);
            let resp = ui.add_sized(
                [primary_w, 34.],
                egui::Button::new(RichText::new(label).strong().color(TEXT))
                    .fill(DANGER)
                    .corner_radius(6),
            );
            if resp.clicked() {
                s.pending = Some(Command::Stop);
            }
        } else {
            let keys_empty = s.mode == Mode::Keyboard && s.keyboard.action.keyboard_is_empty();
            let enabled = s.editable()
                && !s.capturing
                && !s.rebinding_hotkey
                && s.dialog.is_none()
                && !keys_empty;
            bottom_start_button(ui, s, primary_w, enabled, keys_empty);
        }
        let stroke_color = if s.rebinding_hotkey { ACCENT } else { BORDER };
        bottom_hotkey_button(ui, s, hotkey_w, stroke_color);
    });
}

fn bottom_start_button(ui: &mut Ui, s: &mut AppState, width: f32, enabled: bool, keys_empty: bool) {
    let label = format!("Start ({})", s.config.toggle_hotkey);
    let resp = ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(label).strong().color(TEXT))
            .fill(ACCENT)
            .corner_radius(6)
            .min_size(egui::vec2(width, 34.)),
    );
    let resp = if keys_empty {
        resp.on_disabled_hover_text("Set a key first")
    } else {
        resp
    };
    if resp.clicked() {
        s.pending = Some(Command::Start);
    }
}

fn bottom_hotkey_button(ui: &mut Ui, s: &mut AppState, width: f32, stroke_color: egui::Color32) {
    let label = if s.rebinding_hotkey {
        "Press key...".to_string()
    } else {
        format!("Hotkey: {}", s.config.toggle_hotkey)
    };
    let enabled = s.rebinding_hotkey || (!s.running && s.editable() && !s.capturing);
    let resp = ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(label).color(TEXT))
            .fill(CONTROL)
            .stroke(Stroke::new(1.0_f32, stroke_color))
            .corner_radius(6)
            .min_size(egui::vec2(width, 34.)),
    );
    if resp.clicked() {
        if s.rebinding_hotkey {
            s.cancel_hotkey_rebind();
        } else {
            s.begin_hotkey_rebind();
        }
    }
}

fn interval_section(ui: &mut Ui, entry: &mut Entry) -> bool {
    let (mut h, mut m, mut sec, mut ms) = split_interval_ms(entry.interval_ms);
    let mut changed = false;
    ui.columns(4, |cols| {
        let specs: [(&str, &mut u32, u32, u32); 4] = [
            ("Hours", &mut h, 0, 24),
            ("Mins", &mut m, 0, 59),
            ("Secs", &mut sec, 0, 59),
            ("Ms", &mut ms, 0, 999),
        ];
        for (col, (label, value, min, max)) in cols.iter_mut().zip(specs) {
            col.colored_label(MUTED, label);
            let resp = col.add_sized(
                [col.available_width(), 28.],
                egui::DragValue::new(value)
                    .range(min..=max)
                    .update_while_editing(false),
            );
            if resp.changed() {
                changed = true;
            }
        }
    });
    if changed {
        entry.interval_ms = join_interval_ms(h, m, sec, ms);
    }
    changed
}

fn repeat_section(ui: &mut Ui, limited: &mut bool, count: &mut u64, entry: &mut Entry) -> bool {
    let is_sequence = matches!(&entry.action, dynatetyper_core::Action::Keyboard { .. })
        && entry.action.keyboard_steps().len() > 1;
    let mut changed = false;
    ui.horizontal(|ui| {
        if ui.radio(!*limited, "Until stopped").clicked() && *limited {
            *limited = false;
            entry.max_executions = 0;
            changed = true;
        }
    });
    ui.horizontal(|ui| {
        if ui.radio(*limited, "Repeat").clicked() && !*limited {
            *limited = true;
            entry.max_executions = (*count).max(1);
            changed = true;
        }
        let resp = ui.add_sized(
            [96., 26.],
            egui::DragValue::new(count)
                .range(1..=1_000_000u64)
                .update_while_editing(false),
        );
        if resp.changed() {
            *count = (*count).clamp(1, 1_000_000);
            *limited = true;
            entry.max_executions = *count;
            changed = true;
        }
        ui.colored_label(
            MUTED,
            if is_sequence {
                "loops (from 1st key)"
            } else {
                "times"
            },
        );
    });
    changed
}
