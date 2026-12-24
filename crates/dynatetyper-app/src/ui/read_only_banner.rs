use super::*;

pub fn show(ui: &mut Ui, s: &mut AppState) {
    if let Some(reason) = s.read_only.clone() {
        egui::Frame::new()
            .fill(SURFACE)
            .stroke(Stroke::new(1.0_f32, WARNING))
            .corner_radius(6)
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new("Read-Only Mode")
                        .strong()
                        .color(WARNING)
                        .size(15.),
                );
                ui.label(reason);
                ui.colored_label(MUTED, "Changes are locked to protect the original file.");
                ui.horizontal_wrapped(|ui| {
                    if secondary_button(ui, "Retry").clicked() {
                        s.pending = Some(Command::Reload);
                    }
                    if primary_button(ui, "Archive and Reset...").clicked() {
                        s.confirm(Confirm::Reset);
                    }
                    if secondary_button(ui, "Close").clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            });
    }
}
