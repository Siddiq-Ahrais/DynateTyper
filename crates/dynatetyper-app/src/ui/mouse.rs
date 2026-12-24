use super::*;
use crate::position_picker::PickTarget;
use dynatetyper_core::{MouseButton, PositionMode};

fn name(button: MouseButton) -> &'static str {
    match button {
        MouseButton::Left => "Kiri",
        MouseButton::Right => "Kanan",
        MouseButton::Middle => "Tengah",
    }
}

pub fn summary(ui: &mut Ui, action: &Action) {
    if let Action::Mouse {
        button,
        clicks_per_trigger,
        position_mode,
        x,
        y,
    } = action
    {
        badge(ui, &format!("Mouse {}", name(*button)), BLUE);
        badge(ui, &format!("{clicks_per_trigger}x"), GOLD);
        let position = match position_mode {
            PositionMode::Current => "Posisi Saat Ini".to_owned(),
            PositionMode::Fixed => format!("Titik ({x}, {y})"),
        };
        badge(ui, &position, TEXT);
    }
}

pub fn editor(ui: &mut Ui, entry: &mut Entry, target: PickTarget, pending: &mut Option<Command>) {
    let Action::Mouse {
        button: which,
        clicks_per_trigger,
        position_mode,
        x,
        y,
    } = &mut entry.action
    else {
        return;
    };
    ui.columns(2, |cols| {
        cols[0].colored_label(MUTED, "Tombol Mouse");
        cols[0].horizontal(|ui| {
            for b in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
                ui.selectable_value(which, b, name(b));
            }
        });
        cols[1].colored_label(MUTED, "Tipe Klik");
        cols[1].horizontal(|ui| {
            ui.selectable_value(clicks_per_trigger, 1, "Single Click (1x)");
            ui.selectable_value(clicks_per_trigger, 2, "Double Click (2x)");
        });
    });
    ui.horizontal(|ui| {
        ui.colored_label(MUTED, "Mode Posisi");
        ui.selectable_value(position_mode, PositionMode::Current, "Posisi Saat Ini");
        ui.selectable_value(position_mode, PositionMode::Fixed, "Titik Tetap");
    });
    if *position_mode == PositionMode::Fixed {
        ui.horizontal(|ui| {
            for (label, value) in [("X", x), ("Y", y)] {
                ui.colored_label(MUTED, label);
                ui.add_sized(
                    [105., 28.],
                    egui::DragValue::new(value)
                        .range(i32::MIN..=i32::MAX)
                        .update_while_editing(false),
                );
            }
            if ui
                .button("Ambil Posisi")
                .on_hover_text("Klik kiri untuk memilih. Klik kanan atau Esc untuk membatalkan.")
                .clicked()
            {
                *pending = Some(Command::Pick(target));
            }
        });
    }
}

pub fn add(ui: &mut Ui, s: &mut AppState) {
    editor(
        ui,
        &mut s.mouse.0,
        PickTarget::NewMouseDraft,
        &mut s.pending,
    );
    fields(ui, &mut s.mouse.0);
    ui.horizontal(|ui| {
        if button(ui, "Tambah Aksi Mouse", BLUE).clicked() {
            s.change(Change::Add(s.mouse.0.clone()));
        }
        if ui.button("Reset").clicked() {
            s.mouse = MouseDraft::default();
        }
    });
}
