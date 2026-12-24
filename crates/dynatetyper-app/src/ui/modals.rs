use super::*;

fn confirmation(c: &Confirm, s: &AppState) -> (&'static str, String, &'static str) {
    match c {
        Confirm::DeleteProfile => (
            "Hapus Profile",
            format!(
                "Semua aksi dalam profil “{}” akan ikut dihapus. Lanjutkan?",
                s.config.active_profile
            ),
            "Hapus",
        ),
        Confirm::Delete(_) => (
            "Hapus Aksi",
            "Hapus aksi ini dari profil aktif?".into(),
            "Hapus",
        ),
        Confirm::Clear => (
            "Clear All",
            "Semua aksi dalam profil aktif akan dihapus. Lanjutkan?".into(),
            "Hapus Semua",
        ),
        Confirm::DisableEncryption => (
            "Nonaktifkan Enkripsi?",
            concat!(
                "Config akan disimpan sebagai teks biasa. Siapa pun yang dapat mengakses file ",
                "dapat membaca profil, kombinasi tombol, posisi klik, dan interval. ",
                "Kunci akan dihapus dari Windows Credential Manager. ",
                "Cadangan terenkripsi lama mungkin tidak dapat dibuka lagi."
            )
            .into(),
            "Nonaktifkan",
        ),
        Confirm::Reset => (
            "Arsipkan Config Lama & Mulai Baru",
            concat!(
                "File lama akan dipindahkan ke arsip di folder config. ",
                "Aplikasi akan membuat profil Default kosong dengan enkripsi aktif."
            )
            .into(),
            "Arsipkan & Mulai Baru",
        ),
    }
}

fn dialog(ui: &mut Ui, s: &mut AppState) -> bool {
    let mut cancel = false;
    let edit = matches!(s.dialog, Some(Dialog::Edit(_)));
    let width = (ui.ctx().content_rect().width() - 78.).min(740.);
    ui.set_width(if edit { width } else { 420. });
    if edit {
        title(ui, "Edit Entry");
        if matches!(&s.dialog,Some(Dialog::Edit(e)) if matches!(e.action,Action::Keyboard{..})) {
            capture::controls(ui, s, true);
        }
    }
    match &mut s.dialog {
        Some(Dialog::Edit(e)) => {
            if matches!(e.action, Action::Mouse { .. }) {
                mouse::editor(
                    ui,
                    e,
                    crate::position_picker::PickTarget::EditDialog,
                    &mut s.pending,
                );
            } else {
                ui.horizontal_wrapped(|ui| badges(ui, e));
            }
            conflict(ui, e);
            ui.add_enabled_ui(!s.capturing, |ui| fields(ui, e));
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!s.capturing, |ui| {
                    if button(ui, "Simpan", BLUE).clicked() {
                        s.pending = Some(Command::Change(Change::Edit(e.clone())));
                    }
                });
                cancel = ui.button("Batal").clicked();
            });
        }
        Some(Dialog::Create(name)) => {
            title(ui, "Buat Profile");
            let response = ui.add(
                egui::TextEdit::singleline(name)
                    .hint_text("Nama profile")
                    .char_limit(50)
                    .desired_width(f32::INFINITY),
            );
            let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if !response.has_focus() && !response.lost_focus() {
                response.request_focus();
            }
            ui.horizontal(|ui| {
                if button(ui, "Buat", BLUE).clicked() || enter {
                    s.pending = Some(Command::Change(Change::Create(name.clone())));
                }
                cancel = ui.button("Batal").clicked();
            });
        }
        Some(Dialog::Confirm(c)) => {
            let action = c.clone();
            let (heading, body, label) = confirmation(&action, s);
            title(ui, heading);
            ui.label(body);
            ui.horizontal(|ui| {
                let fill = if action == Confirm::Reset { BLUE } else { RED };
                if button(ui, label, fill).clicked() {
                    s.change(Change::Confirm(action));
                }
                cancel = ui.button("Batal").clicked();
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
            .frame(card())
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
            s.pending = None;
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
            .anchor(egui::Align2::RIGHT_BOTTOM, [-18., -86.])
            .show(ctx, |ui| {
                ui.set_max_width(400.);
                card()
                    .stroke(egui::Stroke::new(1., color(t.level)))
                    .show(ui, |ui| {
                        ui.colored_label(color(t.level), &t.text);
                    });
            });
    }
}
