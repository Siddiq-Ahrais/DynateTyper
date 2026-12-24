use super::*;
const ROWS: [&str; 6] = [
    "Esc _ F1 F2 F3 F4 _ F5 F6 F7 F8 _ F9 F10 F11 F12 _ PrintScreen ScrollLock Pause",
    "` 1 2 3 4 5 6 7 8 9 0 - = Backspace _ Insert Home PageUp",
    "Tab Q W E R T Y U I O P [ ] \\ _ Delete End PageDown",
    "CapsLock A S D F G H J K L ; ' Enter",
    "Shift Z X C V B N M , . / Shift _ _ _ Up",
    "Ctrl Win Alt Space AltGr Fn Ctrl _ Left Down Right",
];
fn label(key: &str) -> &str {
    match key {
        "PrintScreen" => "Prt",
        "ScrollLock" => "Scr",
        "Pause" => "Pau",
        "Backspace" => "Back",
        "Insert" => "Ins",
        "Home" => "Hm",
        "PageUp" => "PU",
        "Delete" => "Del",
        "PageDown" => "PD",
        "CapsLock" => "Caps",
        "Up" => "↑",
        "Left" => "←",
        "Down" => "↓",
        "Right" => "→",
        _ => key,
    }
}
fn width(key: &str) -> f32 {
    match key {
        "_" => 0.36,
        "Backspace" => 2.,
        "Tab" => 1.5,
        "\\" => 1.5,
        "CapsLock" => 1.8,
        "Enter" => 2.2,
        "Shift" => 2.5,
        "Ctrl" | "Alt" | "Win" | "AltGr" | "Fn" => 1.4,
        "Space" => 6.6,
        _ => 1.,
    }
}
pub fn show(ui: &mut Ui, s: &mut AppState) {
    let unit = ui.available_width() / 18.5;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(0., 3.);
        ui.spacing_mut().button_padding = egui::vec2(1., 1.);
        let top = ui.cursor().top();
        ui.add_space(17.);
        for (row, line) in ROWS.iter().enumerate() {
            ui.horizontal(|ui| {
                for key in line.split_whitespace() {
                    let w = match (row, key) {
                        (0, "_") => 0.6,
                        (4, "_") => 1.36 / 3.,
                        _ => width(key),
                    } * unit;
                    if key == "_" {
                        ui.add_space(w);
                        continue;
                    }
                    let active = s.held.iter().any(|m| m == key) || s.flashes.contains_key(key);
                    let fill = if !active {
                        CARD
                    } else if is_modifier(key) {
                        PURPLE
                    } else {
                        BLUE
                    };
                    let color = if active {
                        egui::Color32::WHITE
                    } else if matches!(key, "F6" | "F7") {
                        GOLD
                    } else {
                        TEXT
                    };
                    let b = egui::Button::new(RichText::new(label(key)).size(11.5).color(color))
                        .fill(fill)
                        .stroke(egui::Stroke::new(1., LINE))
                        .corner_radius(5);
                    let r = ui.add_sized([w - 3., 26.], b);
                    if r.clicked() {
                        s.visual_press(key);
                    }
                    ui.add_space(3.);
                }
            });
        }
        if let Some((key, start)) = &s.popup {
            let t = (start.elapsed().as_secs_f32() / 0.46).min(1.);
            ui.painter().text(
                egui::pos2(ui.max_rect().center().x, top + 14. - t * 11.),
                egui::Align2::CENTER_CENTER,
                key,
                egui::FontId::monospace(15.),
                BLUE.gamma_multiply(1. - t),
            );
        }
    });
}
