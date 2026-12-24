use super::*;
pub fn show(ui: &mut Ui, s: &mut AppState) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(42., 42.), egui::Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, 11, BLUE);
        for row in 0..2 {
            for col in 0..4 {
                p.rect_filled(
                    egui::Rect::from_min_size(
                        rect.min + egui::vec2(8. + col as f32 * 7., 11. + row as f32 * 7.),
                        egui::vec2(5., 5.),
                    ),
                    1,
                    BG,
                );
            }
        }
        p.rect_filled(
            egui::Rect::from_min_size(rect.min + egui::vec2(12., 26.), egui::vec2(18., 4.)),
            1,
            BG,
        );
        ui.allocate_ui_with_layout(egui::vec2(195., 42.), Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 1.;
            ui.label(RichText::new("DynateTyper").size(23.).strong());
            ui.colored_label(MUTED, "Keyboard & Mouse Automation");
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add_enabled(
                    s.tray_available && !s.capturing && s.picking.is_none(),
                    egui::Button::new("Tray"),
                )
                .on_hover_text("Sembunyikan ke system tray")
                .on_disabled_hover_text("Tray tidak tersedia saat ini")
                .clicked()
            {
                s.pending = Some(Command::Hide);
            }
            ui.add_enabled_ui(s.editable() && !s.capturing, |ui| {
                if ui
                    .add_enabled(
                        s.config.profiles.len() > 1,
                        egui::Button::new(RichText::new("Hapus").color(RED)),
                    )
                    .on_hover_text("Hapus Profile")
                    .clicked()
                {
                    s.confirm(Confirm::DeleteProfile);
                }
                if ui
                    .button(RichText::new("+").size(16.))
                    .on_hover_text("Buat Profile")
                    .clicked()
                {
                    s.dialog = Some(Dialog::Create(String::new()));
                }
                let mut selected = s.config.active_profile.clone();
                egui::ComboBox::from_id_salt("profile")
                    .width(140.)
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
                ui.colored_label(MUTED, "Profile");
            });
        });
    });
}
