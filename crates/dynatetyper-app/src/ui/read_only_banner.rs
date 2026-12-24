use super::*;
pub fn show(ui: &mut Ui, s: &mut AppState) {
    if let Some(reason) = s.read_only.clone() {
        card()
            .fill(egui::Color32::from_rgb(44, 32, 23))
            .stroke(egui::Stroke::new(1., GOLD))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.colored_label(
                    GOLD,
                    RichText::new("Safe Read-Only Mode").strong().size(16.),
                );
                ui.label(reason);
                ui.label("Perubahan dikunci untuk melindungi file asli.");
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Coba Baca Ulang Keychain").clicked() {
                        s.pending = Some(Command::Reload);
                    }
                    if button(ui, "Arsipkan Config Lama & Mulai Baru", GOLD).clicked() {
                        s.confirm(Confirm::Reset);
                    }
                    if ui.button("Tutup Aplikasi").clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            });
    }
}
