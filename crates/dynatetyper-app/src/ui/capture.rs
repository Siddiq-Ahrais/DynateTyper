use super::*;
pub fn controls(ui: &mut Ui, s: &mut AppState, edit: bool) {
    ui.horizontal_wrapped(|ui| {
        let (text, fill) = if s.capturing {
            ("Stop Capture", RED)
        } else if edit {
            ("Re-capture Key", BLUE)
        } else {
            ("Mulai Capture", BLUE)
        };
        if button(ui, text, fill).clicked() {
            if s.capturing {
                s.cancel_capture();
            } else {
                s.begin_capture();
            }
        }
        if ui.button("Pilih Tombol Khusus (Esc)").clicked() {
            s.special_esc();
        }
        if s.capturing {
            if s.held.is_empty() {
                ui.colored_label(MUTED, "Menunggu tombol…");
            } else {
                key_badges(ui, &s.held);
            }
        }
    });
    if s.listener_failed {
        ui.colored_label(
            GOLD,
            "Hook Windows gagal. Gunakan keyboard visual dan tombol Run / Stop.",
        );
    }
    if s.capturing || s.popup.is_some() || !s.flashes.is_empty() {
        visual_keyboard::show(ui, s);
    }
}
pub fn show(ui: &mut Ui, s: &mut AppState) {
    card().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        let unlocked = s.editable() && s.dialog.is_none();
        ui.horizontal(|ui| {
            title(ui, "Tambah Aksi");
            ui.add_enabled_ui(unlocked && !s.capturing, |ui| {
                ui.selectable_value(&mut s.mode, Mode::Keyboard, "Keyboard");
                ui.selectable_value(&mut s.mode, Mode::Mouse, "Mouse");
            });
        });
        if s.mode == Mode::Mouse {
            ui.add_enabled_ui(unlocked, |ui| mouse::add(ui, s));
            return;
        }
        ui.colored_label(
            MUTED,
            "Tekan tombol fisik atau klik keyboard visual. Maksimal 3 modifier dan 1 tombol biasa.",
        );
        ui.add_enabled_ui(s.editable() && s.dialog.is_none(), |ui| {
            if !matches!(s.dialog, Some(Dialog::Edit(_))) {
                controls(ui, s, false);
            }
            if let Some(entry) = &mut s.draft {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Key Tertangkap");
                    badges(ui, entry);
                });
                conflict(ui, entry);
                fields(ui, entry);
                let cancel = ui
                    .horizontal(|ui| {
                        if button(ui, "Tambah Key", BLUE).clicked() {
                            s.pending = Some(Command::Change(Change::Add(entry.clone())));
                        }
                        ui.button("Batal").clicked()
                    })
                    .inner;
                if cancel {
                    s.draft = None;
                }
            }
        });
    });
}
