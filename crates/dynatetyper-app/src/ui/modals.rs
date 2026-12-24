use super::*;
use eframe::egui::{Align, Layout};
use std::time::Instant;

fn confirmation(c: &Confirm, s: &AppState) -> (&'static str, String, &'static str) {
    match c {
        Confirm::DeleteProfile => (
            "Delete Profile",
            format!(
                "All actions in profile \"{}\" will be deleted. Continue?",
                s.config.active_profile
            ),
            "Delete",
        ),
        Confirm::DisableEncryption => (
            "Disable Encryption?",
            concat!(
                "The config will be stored in plain text. Anyone with file access ",
                "can read profiles, key combos, click positions, and intervals. ",
                "The key will be removed from Windows Credential Manager. ",
                "Old encrypted backups may no longer open."
            )
            .into(),
            "Disable",
        ),
        Confirm::Reset => (
            "Archive Old Config and Start Fresh",
            concat!(
                "The old file will be moved to an archive in the config folder. ",
                "The app will create a new empty Default profile with encryption on."
            )
            .into(),
            "Archive and Reset",
        ),
    }
}

fn settings_dialog(ui: &mut Ui, s: &mut AppState) -> bool {
    let mut close = false;
    ui.label(RichText::new("Settings").strong().size(16.));
    ui.add_space(6.);
    section(ui, "Profile", |ui| {
        ui.horizontal(|ui| {
            let mut selected = s.config.active_profile.clone();
            egui::ComboBox::from_id_salt("settings-profile")
                .width(170.)
                .truncate()
                .selected_text(&selected)
                .show_ui(ui, |ui| {
                    for p in &s.config.profiles {
                        ui.selectable_value(&mut selected, p.name.clone(), &p.name);
                    }
                });
            if selected != s.config.active_profile {
                s.change(Change::Switch(selected));
            }
            if secondary_button(ui, "+")
                .on_hover_text("New profile")
                .clicked()
            {
                s.dialog = Some(Dialog::Create(String::new()));
            }
            let can_delete = s.config.profiles.len() > 1 && s.editable();
            let delete_resp = ui
                .add_enabled_ui(can_delete, |ui| secondary_button(ui, "Delete"))
                .inner;
            if delete_resp.clicked() {
                s.confirm(Confirm::DeleteProfile);
            }
        });
    });
    section(ui, "Time Limit (Optional)", |ui| {
        let mut save = false;
        {
            let entry = if s.mode == Mode::Mouse {
                &mut s.mouse
            } else {
                &mut s.keyboard
            };
            let mut secs = entry.duration_ms / 1000;
            ui.horizontal(|ui| {
                ui.label("Stop after");
                let resp = ui.add_sized(
                    [100., 28.],
                    egui::DragValue::new(&mut secs)
                        .range(0..=3600u64)
                        .update_while_editing(false),
                );
                ui.label("seconds");
                if resp.changed() {
                    entry.duration_ms = secs.saturating_mul(1000);
                    save = true;
                }
            });
        }
        if save {
            s.change(Change::SaveActive);
        }
    });
    section(ui, "Security & Logs", |ui| {
        let mut enabled = s.config.encrypt_config;
        let resp = ui.add_enabled_ui(s.editable(), |ui| {
            ui.checkbox(&mut enabled, "Encrypt saved config (AES-256-GCM)")
        });
        if resp.inner.changed() {
            if enabled {
                s.change(Change::EnableEncryption);
            } else {
                s.confirm(Confirm::DisableEncryption);
            }
        }
        if secondary_button(ui, "Open Logs Folder").clicked()
            && crate::logging::open_log_folder().is_err()
        {
            s.notify(Level::Error, "Could not open logs folder");
        }
        ui.colored_label(
            MUTED,
            RichText::new(
                "Runs without admin rights; elevated windows may ignore simulated input.",
            )
            .size(11.),
        );
    });
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if primary_button(ui, "Done").clicked() {
                close = true;
            }
        });
    });
    close
}

fn dialog(ui: &mut Ui, s: &mut AppState) -> bool {
    let mut cancel = false;
    ui.set_width(360.);
    if matches!(s.dialog, Some(Dialog::Settings)) {
        return settings_dialog(ui, s);
    }
    match &mut s.dialog {
        Some(Dialog::Settings) => unreachable!(),
        Some(Dialog::Create(name)) => {
            ui.label(RichText::new("New Profile").strong().size(16.));
            let response = ui.add(
                egui::TextEdit::singleline(name)
                    .hint_text("Profile name")
                    .char_limit(50)
                    .desired_width(f32::INFINITY),
            );
            let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if !response.has_focus() && !response.lost_focus() {
                response.request_focus();
            }
            ui.horizontal(|ui| {
                if primary_button(ui, "Create").clicked() || enter {
                    s.pending = Some(Command::Change(Change::Create(name.clone())));
                }
                cancel = secondary_button(ui, "Cancel").clicked();
            });
        }
        Some(Dialog::Confirm(c)) => {
            let action = c.clone();
            let (heading, body, label) = confirmation(&action, s);
            ui.label(RichText::new(heading).strong().size(16.));
            ui.label(body);
            ui.horizontal(|ui| {
                let clicked = if action == Confirm::Reset {
                    primary_button(ui, label).clicked()
                } else {
                    danger_button(ui, label).clicked()
                };
                if clicked {
                    s.change(Change::Confirm(action));
                }
                cancel = secondary_button(ui, "Cancel").clicked();
            });
        }
        None => {}
    }
    cancel
}

pub fn show(ctx: &egui::Context, s: &mut AppState) {
    if s.dialog.is_some() {
        let was_capturing = s.capturing;
        let response = egui::Modal::new(egui::Id::new("dialog"))
            .frame(surface_frame())
            .show(ctx, |ui| {
                if s.picking.is_some() {
                    ui.disable();
                }
                dialog(ui, s)
            });
        if s.picking.is_none()
            && (response.inner
                || response.backdrop_response.clicked()
                || (!was_capturing && response.should_close()))
        {
            if !matches!(s.dialog, Some(Dialog::Settings)) {
                s.pending = None;
            }
            s.cancel_dialog();
        }
    }
    if let Some(t) = &s.toast {
        let left = t.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            s.toast = None;
            return;
        }
        ctx.request_repaint_after(left);
        egui::Area::new("toast".into())
            .interactable(false)
            .order(egui::Order::Tooltip)
            .anchor(egui::Align2::RIGHT_BOTTOM, [-18., -64.])
            .show(ctx, |ui| {
                ui.set_max_width(380.);
                egui::Frame::new()
                    .fill(SURFACE)
                    .stroke(Stroke::new(1.0_f32, color(t.level)))
                    .corner_radius(6)
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.colored_label(color(t.level), &t.text);
                    });
            });
    }
}
