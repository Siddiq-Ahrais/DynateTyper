use super::*;
use crate::position_picker::PickTarget;
use dynatetyper_core::{Action, MouseButton, PositionMode};

pub fn show(ui: &mut Ui, s: &mut AppState) {
    let locked = !s.editable() || s.capturing || s.rebinding_hotkey;
    ui.add_enabled_ui(!locked, |ui| {
        section(ui, "Interval", |ui| {
            if super::interval_section(ui, &mut s.mouse) {
                s.change(Change::SaveActive);
            }
        });
        section(ui, "Click Options", |ui| {
            let mut changed = false;
            {
                let Action::Mouse {
                    button,
                    clicks_per_trigger,
                    ..
                } = &mut s.mouse.action
                else {
                    return;
                };
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [72., 20.],
                        egui::Label::new(RichText::new("Button").color(MUTED)),
                    );
                    for b in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
                        let label = match b {
                            MouseButton::Left => "Left",
                            MouseButton::Right => "Right",
                            MouseButton::Middle => "Middle",
                        };
                        if ui.selectable_value(button, b, label).changed() {
                            changed = true;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [72., 20.],
                        egui::Label::new(RichText::new("Click type").color(MUTED)),
                    );
                    if ui
                        .selectable_value(clicks_per_trigger, 1u8, "Single")
                        .changed()
                    {
                        changed = true;
                    }
                    if ui
                        .selectable_value(clicks_per_trigger, 2u8, "Double")
                        .changed()
                    {
                        changed = true;
                    }
                });
            }
            if changed {
                s.change(Change::SaveActive);
            }
        });
        section(ui, "Repeat", |ui| {
            if super::repeat_section(
                ui,
                &mut s.mouse_repeat_limited,
                &mut s.mouse_repeat_count,
                &mut s.mouse,
            ) {
                s.change(Change::SaveActive);
            }
        });
        section(ui, "Cursor Position", |ui| {
            let mut changed = false;
            let mut pick_clicked = false;
            {
                let Action::Mouse {
                    position_mode,
                    x,
                    y,
                    ..
                } = &mut s.mouse.action
                else {
                    return;
                };
                ui.horizontal(|ui| {
                    if ui
                        .radio(*position_mode == PositionMode::Current, "Current cursor")
                        .clicked()
                        && *position_mode != PositionMode::Current
                    {
                        *position_mode = PositionMode::Current;
                        changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    if ui
                        .radio(*position_mode == PositionMode::Fixed, "Fixed")
                        .clicked()
                        && *position_mode != PositionMode::Fixed
                    {
                        *position_mode = PositionMode::Fixed;
                        changed = true;
                    }
                    ui.colored_label(MUTED, "X");
                    if ui
                        .add_sized(
                            [76., 26.],
                            egui::DragValue::new(x)
                                .range(i32::MIN..=i32::MAX)
                                .update_while_editing(false),
                        )
                        .changed()
                    {
                        *position_mode = PositionMode::Fixed;
                        changed = true;
                    }
                    ui.colored_label(MUTED, "Y");
                    if ui
                        .add_sized(
                            [76., 26.],
                            egui::DragValue::new(y)
                                .range(i32::MIN..=i32::MAX)
                                .update_while_editing(false),
                        )
                        .changed()
                    {
                        *position_mode = PositionMode::Fixed;
                        changed = true;
                    }
                    let resp = secondary_button(ui, "Pick").on_hover_text(
                        "Left-click anywhere to pick coordinates. Right-click or Esc to cancel.",
                    );
                    if resp.clicked() {
                        pick_clicked = true;
                    }
                });
            }
            if changed {
                s.change(Change::SaveActive);
            }
            if pick_clicked {
                s.pending = Some(Command::Pick(PickTarget::NewMouseDraft));
            }
        });
    });
}
