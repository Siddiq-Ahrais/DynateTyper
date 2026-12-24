use super::*;
pub fn show(ui: &mut Ui, s: &mut AppState) {
    ui.horizontal(|ui| {
        let mut enabled = s.config.encrypt_config;
        if ui
            .add_enabled(
                s.editable() && !s.capturing,
                egui::Checkbox::new(&mut enabled, "Enkripsi Config (AES-256-GCM)"),
            )
            .changed()
        {
            if enabled {
                s.change(Change::EnableEncryption)
            } else {
                s.confirm(Confirm::DisableEncryption)
            }
        }
        if s.read_only.is_some() {
            badge(ui, "Tidak diketahui", GOLD);
        } else if s.config.encrypt_config {
            badge(ui, "Aktif", GREEN);
        } else {
            badge(ui, "Nonaktif", GOLD);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button("Buka Folder Log").clicked() && crate::logging::open_log_folder().is_err()
            {
                s.notify(Level::Error, "Folder log tidak dapat dibuka");
            }
            if let Some((level, msg)) = &s.feedback {
                ui.colored_label(color(*level), msg);
            }
        });
    });
    ui.label(RichText::new("Windows UIPI · Tanpa hak admin, input tidak terkirim ke jendela dengan hak lebih tinggi seperti Task Manager.").small().color(MUTED));
}
