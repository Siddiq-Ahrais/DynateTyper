use super::*;
use dynatetyper_core::{Action, KeyHoldMode, KeyboardTimingMode, MAX_KEY_HOLD_MS};
use eframe::egui::scroll_area::ScrollBarVisibility;

fn status_dot(ui: &mut Ui, color: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(8., 8.), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, color);
}

pub fn show(ui: &mut Ui, s: &mut AppState) {
    let locked = !s.editable() || s.rebinding_hotkey;
    ui.add_enabled_ui(!locked, |ui| {
        section(ui, "Key Sequence", |ui| {
            let step_count = s.keyboard_steps().len();
            ui.horizontal(|ui| {
                if s.capturing {
                    let stop_resp = ui.add(
                        egui::Button::new(RichText::new("Stop Record").strong().color(TEXT))
                            .fill(DANGER)
                            .corner_radius(6)
                            .min_size(egui::vec2(118., 30.)),
                    );
                    if stop_resp.clicked() {
                        s.finish_capture();
                    }
                    if secondary_button(ui, "Cancel")
                        .on_hover_text("Discard this recording (Esc)")
                        .clicked()
                    {
                        s.cancel_capture();
                        s.notify(Level::Info, "Recording cancelled");
                    }
                    if secondary_button(ui, "+ Esc")
                        .on_hover_text("Append Esc into the recording")
                        .clicked()
                    {
                        s.special_esc();
                    }
                } else {
                    let start_resp = ui.add(
                        egui::Button::new(RichText::new("Start Record").strong().color(TEXT))
                            .fill(ACCENT)
                            .corner_radius(6)
                            .min_size(egui::vec2(118., 30.)),
                    );
                    if start_resp.clicked() {
                        s.begin_capture();
                    }
                    if secondary_button(ui, "+ Esc")
                        .on_hover_text("Add Esc key to route")
                        .clicked()
                    {
                        s.special_esc();
                    }
                    let has_steps = step_count > 0;
                    if ui
                        .add_enabled_ui(has_steps, |ui| secondary_button(ui, "Undo"))
                        .inner
                        .on_hover_text("Remove last key")
                        .clicked()
                    {
                        s.undo_last_step();
                    }
                    if ui
                        .add_enabled_ui(has_steps, |ui| secondary_button(ui, "Clear"))
                        .inner
                        .on_hover_text("Clear recorded route")
                        .clicked()
                    {
                        s.clear_keyboard_steps();
                    }
                }
            });

            ui.add_space(4.);

            // Live pressed / recorded indicator above the route log.
            ui.horizontal(|ui| {
                if s.capturing {
                    status_dot(ui, DANGER);
                    ui.colored_label(TEXT, RichText::new("Recording").strong().size(12.));
                    if !s.live_down.is_empty() {
                        ui.colored_label(MUTED, "·");
                        ui.colored_label(
                            ACCENT,
                            RichText::new(format!("Pressed: {}", s.live_down.join(" + ")))
                                .monospace()
                                .strong()
                                .size(12.),
                        );
                    } else if let Some(last) = &s.last_recorded_label {
                        ui.colored_label(MUTED, "·");
                        ui.colored_label(
                            SUCCESS,
                            RichText::new(format!("Last: {last}")).monospace().size(12.),
                        );
                        ui.colored_label(MUTED, format!("({step_count})"));
                    } else {
                        let hint = if s.listener_failed {
                            "Type keys in this window, then click Stop Record"
                        } else {
                            "Type keys (here or any app), then click Stop Record"
                        };
                        ui.colored_label(MUTED, RichText::new(hint).size(11.5));
                    }
                } else if step_count > 0 {
                    status_dot(ui, SUCCESS);
                    let noun = if step_count == 1 { "key" } else { "keys" };
                    ui.colored_label(
                        TEXT,
                        RichText::new(format!("Recorded {step_count} {noun}"))
                            .strong()
                            .size(12.),
                    );
                    if let Some(last) = &s.last_recorded_label {
                        ui.colored_label(MUTED, "·");
                        ui.colored_label(
                            MUTED,
                            RichText::new(format!("Last: {last}")).monospace().size(12.),
                        );
                    }
                } else {
                    status_dot(ui, MUTED);
                    ui.colored_label(
                        MUTED,
                        RichText::new("No keys recorded — click Start Record").size(12.),
                    );
                }
            });

            ui.add_space(2.);

            // Single-line horizontally scrollable route history log.
            let log_stroke = if s.capturing { ACCENT } else { BORDER };
            let route = s.keyboard_route_text();
            egui::Frame::new()
                .fill(CONTROL)
                .stroke(Stroke::new(1.0_f32, log_stroke))
                .corner_radius(4)
                .inner_margin(egui::Margin::symmetric(8, 6))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    egui::ScrollArea::horizontal()
                        .id_salt("keyboard_route_log")
                        .auto_shrink([false, true])
                        .stick_to_right(s.capturing)
                        .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)
                        .show(ui, |ui| {
                            let (display, color) = if route.is_empty() {
                                if s.capturing {
                                    ("Waiting for key presses...", MUTED)
                                } else {
                                    ("Route log (e.g. A-A-B-B-D-D-C-C or A900-A1500-C)", MUTED)
                                }
                            } else {
                                (route.as_str(), TEXT)
                            };
                            ui.add(
                                egui::Label::new(
                                    RichText::new(display).monospace().size(13.).color(color),
                                )
                                .extend(),
                            );
                        });
                });

            if s.listener_failed {
                ui.colored_label(
                    WARNING,
                    "Global keyboard hook unavailable; hotkeys disabled, recording works while this window is focused.",
                );
            }
            if let Some(msg) = AppState::conflict(&s.keyboard) {
                ui.colored_label(WARNING, msg);
            }
        });

        ui.add_enabled_ui(!s.capturing, |ui| {
            section(ui, "Timing & Key Hold", |ui| {
                let mut changed = false;
                if let Action::Keyboard {
                    timing_mode,
                    hold_mode,
                    hold_ms,
                    ..
                } = &mut s.keyboard.action
                {
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [68., 22.],
                            egui::Label::new(RichText::new("Step delay").color(MUTED)),
                        );
                        if ui
                            .radio(*timing_mode == KeyboardTimingMode::Fixed, "Fixed interval")
                            .clicked()
                            && *timing_mode != KeyboardTimingMode::Fixed
                        {
                            *timing_mode = KeyboardTimingMode::Fixed;
                            changed = true;
                        }
                        if ui
                            .radio(
                                *timing_mode == KeyboardTimingMode::Recorded,
                                "Recorded timing",
                            )
                            .clicked()
                            && *timing_mode != KeyboardTimingMode::Recorded
                        {
                            *timing_mode = KeyboardTimingMode::Recorded;
                            changed = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [68., 22.],
                            egui::Label::new(RichText::new("Key hold").color(MUTED)),
                        );
                        if ui
                            .radio(*hold_mode == KeyHoldMode::Fixed, "Fixed")
                            .clicked()
                            && *hold_mode != KeyHoldMode::Fixed
                        {
                            *hold_mode = KeyHoldMode::Fixed;
                            changed = true;
                        }
                        let resp = ui.add_sized(
                            [68., 24.],
                            egui::DragValue::new(hold_ms)
                                .range(0..=MAX_KEY_HOLD_MS)
                                .update_while_editing(false),
                        );
                        if resp.changed() {
                            *hold_ms = (*hold_ms).min(MAX_KEY_HOLD_MS);
                            *hold_mode = KeyHoldMode::Fixed;
                            changed = true;
                        }
                        ui.colored_label(MUTED, "ms");
                        if ui
                            .radio(*hold_mode == KeyHoldMode::Recorded, "Recorded")
                            .clicked()
                            && *hold_mode != KeyHoldMode::Recorded
                        {
                            *hold_mode = KeyHoldMode::Recorded;
                            changed = true;
                        }
                    });
                }
                if changed {
                    s.change(Change::SaveActive);
                }
            });

            let interval_title = if s.keyboard_timing_mode() == KeyboardTimingMode::Recorded {
                "Loop Delay (before 1st key)"
            } else {
                "Interval"
            };
            section(ui, interval_title, |ui| {
                if super::interval_section(ui, &mut s.keyboard) {
                    s.change(Change::SaveActive);
                }
            });
            section(ui, "Repeat", |ui| {
                if super::repeat_section(
                    ui,
                    &mut s.keyboard_repeat_limited,
                    &mut s.keyboard_repeat_count,
                    &mut s.keyboard,
                ) {
                    s.change(Change::SaveActive);
                }
            });
        });
    });
}
