use super::*;
use eframe::egui::{Align, Layout};

pub fn show(ui: &mut Ui, s: &mut AppState) {
    ui.horizontal(|ui| {
        let locked = s.running || s.capturing || s.rebinding_hotkey || s.picking.is_some();
        ui.add_enabled_ui(!locked, |ui| {
            if tab_button(ui, s.mode == Mode::Mouse, "Mouse").clicked() {
                s.mode = Mode::Mouse;
            }
            if tab_button(ui, s.mode == Mode::Keyboard, "Keyboard").clicked() {
                s.mode = Mode::Keyboard;
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let settings_enabled =
                !s.running && !s.capturing && !s.rebinding_hotkey && s.picking.is_none();
            let settings_resp = ui
                .add_enabled_ui(settings_enabled, |ui| secondary_button(ui, "Settings"))
                .inner;
            if settings_resp.clicked() {
                s.dialog = Some(Dialog::Settings);
            }
            let tray_enabled =
                s.tray_available && !s.capturing && !s.rebinding_hotkey && s.picking.is_none();
            let tray_resp = ui
                .add_enabled_ui(tray_enabled, |ui| secondary_button(ui, "Tray"))
                .inner;
            let tray_resp = tray_resp
                .on_hover_text("Hide to tray")
                .on_disabled_hover_text("Tray unavailable");
            if tray_resp.clicked() {
                s.pending = Some(Command::Hide);
            }
            if s.running {
                ui.colored_label(SUCCESS, "Running");
                let (rect, _) = ui.allocate_exact_size(egui::vec2(8., 8.), egui::Sense::hover());
                ui.painter().circle_filled(rect.center(), 3.5, SUCCESS);
            }
        });
    });
}
