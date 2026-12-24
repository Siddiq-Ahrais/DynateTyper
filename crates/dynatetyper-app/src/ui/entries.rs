use super::*;
fn limit(n: u64, unit: &str) -> String {
    if n == 0 {
        "∞".into()
    } else {
        format!("{n}{unit}")
    }
}
pub fn show(ui: &mut Ui, s: &mut AppState) {
    card().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        let count = s.entries().len();
        let edit = s.editable() && !s.capturing;
        ui.horizontal(|ui| {
            title(ui, "Key & Aksi Terdaftar");
            badge(ui, &format!("{count} / 20"), BLUE);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(
                        edit && count > 0,
                        egui::Button::new(RichText::new("Clear All").color(RED)),
                    )
                    .clicked()
                {
                    s.confirm(Confirm::Clear);
                }
                if s.running {
                    let pulse = ui.input(|i| (i.time * 5.).sin() as f32);
                    if button(ui, "Stop [F7]", RED.gamma_multiply(0.90 + 0.1 * pulse)).clicked() {
                        s.pending = Some(Command::Stop);
                    }
                } else {
                    ui.add_enabled_ui(edit && count > 0, |ui| {
                        if button(ui, "Run [F6]", GREEN).clicked() {
                            s.pending = Some(Command::Start);
                        }
                    });
                }
            });
        });
        if count == 0 {
            ui.add_space(18.);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("Belum ada aksi").size(16.).strong());
                ui.colored_label(
                    MUTED,
                    "Mulai capture untuk menambahkan tombol pertama ke profil ini.",
                );
            });
            ui.add_space(18.);
        }
        for (i, e) in s.entries().to_vec().into_iter().enumerate() {
            ui.push_id(&e.id, |ui| {
                egui::Frame::new()
                    .fill(CARD)
                    .inner_margin(9)
                    .corner_radius(8)
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let mut enabled = e.enabled;
                            if ui
                                .add_enabled(edit, egui::Checkbox::without_text(&mut enabled))
                                .on_hover_text("Aktifkan aksi")
                                .changed()
                            {
                                s.change(Change::Toggle(e.id.clone()));
                            }
                            ui.label(
                                RichText::new(format!("{:02}", i + 1))
                                    .monospace()
                                    .color(MUTED),
                            );
                            ui.scope(|ui| badges(ui, &e));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add_enabled(
                                        edit,
                                        egui::Button::new(RichText::new("Hapus").color(RED)),
                                    )
                                    .clicked()
                                {
                                    s.confirm(Confirm::Delete(e.id.clone()));
                                }
                                if ui.add_enabled(edit, egui::Button::new("Edit")).clicked() {
                                    s.dialog = Some(Dialog::Edit(e.clone()));
                                }
                                if !enabled {
                                    badge(ui, "Nonaktif", MUTED);
                                } else if s.running {
                                    if s.finished_entries.contains(&e.id) {
                                        badge(ui, "Selesai", BLUE);
                                    } else {
                                        badge(ui, "Aktif", GREEN);
                                    }
                                }
                            });
                        });
                        ui.label(
                            RichText::new(format!(
                                "Interval  {} ms       Durasi  {}       Maks  {}",
                                e.interval_ms,
                                limit(e.duration_ms, " ms"),
                                limit(e.max_executions, "")
                            ))
                            .color(MUTED),
                        );
                    });
            });
        }
    });
}
