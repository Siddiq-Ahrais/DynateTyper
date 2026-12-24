use crate::state::Level;
use eframe::egui::{self, Button, Color32, Frame, Response, RichText, Stroke, Ui};

pub const BG: Color32 = Color32::from_rgb(24, 24, 27);
pub const SURFACE: Color32 = Color32::from_rgb(31, 31, 35);
pub const CONTROL: Color32 = Color32::from_rgb(39, 39, 44);
pub const CONTROL_HOVER: Color32 = Color32::from_rgb(49, 49, 56);
pub const BORDER: Color32 = Color32::from_rgb(52, 52, 60);
pub const ACCENT: Color32 = Color32::from_rgb(59, 130, 246);
pub const DANGER: Color32 = Color32::from_rgb(209, 67, 67);
pub const WARNING: Color32 = Color32::from_rgb(217, 160, 56);
pub const SUCCESS: Color32 = Color32::from_rgb(52, 168, 108);
pub const TEXT: Color32 = Color32::from_rgb(241, 241, 244);
pub const MUTED: Color32 = Color32::from_rgb(154, 154, 166);

pub fn color(level: Level) -> Color32 {
    match level {
        Level::Success => SUCCESS,
        Level::Info => ACCENT,
        Level::Warning => WARNING,
        Level::Error => DANGER,
    }
}

pub fn install(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = SURFACE;
    v.extreme_bg_color = CONTROL;
    v.faint_bg_color = SURFACE;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = ACCENT.gamma_multiply(0.55);
    v.widgets.inactive.weak_bg_fill = CONTROL;
    v.widgets.inactive.bg_fill = CONTROL;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.inactive.corner_radius = egui::CornerRadius::same(4);
    v.widgets.hovered.weak_bg_fill = CONTROL_HOVER;
    v.widgets.hovered.bg_fill = CONTROL_HOVER;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.hovered.corner_radius = egui::CornerRadius::same(4);
    v.widgets.active.weak_bg_fill = CONTROL_HOVER;
    v.widgets.active.bg_fill = CONTROL_HOVER;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.active.corner_radius = egui::CornerRadius::same(4);
    v.window_stroke = Stroke::new(1.0_f32, BORDER);
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8., 6.);
        s.spacing.button_padding = egui::vec2(10., 5.);
        s.spacing.interact_size.y = 28.;
        s.spacing.window_margin = egui::Margin::same(12);
    });
}

pub fn surface_frame() -> Frame {
    Frame::new()
        .fill(SURFACE)
        .inner_margin(egui::Margin::same(12))
        .corner_radius(6)
        .stroke(Stroke::new(1.0_f32, BORDER))
}

pub fn section(ui: &mut Ui, heading: &str, body: impl FnOnce(&mut Ui)) {
    ui.label(RichText::new(heading).strong().size(11.5).color(MUTED));
    ui.add_space(3.);
    Frame::new()
        .fill(SURFACE)
        .inner_margin(egui::Margin::symmetric(12, 10))
        .corner_radius(6)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            body(ui);
        });
    ui.add_space(5.);
}

pub fn tab_button(ui: &mut Ui, selected: bool, label: &str) -> Response {
    let (fill, stroke, text_color) = if selected {
        (
            ACCENT.gamma_multiply(0.22),
            Stroke::new(1.0_f32, ACCENT),
            TEXT,
        )
    } else {
        (CONTROL, Stroke::new(1.0_f32, BORDER), MUTED)
    };
    ui.add(
        Button::new(RichText::new(label).strong().color(text_color))
            .fill(fill)
            .stroke(stroke)
            .corner_radius(6)
            .min_size(egui::vec2(78., 28.)),
    )
}

pub fn primary_button(ui: &mut Ui, label: &str) -> Response {
    ui.add(
        Button::new(RichText::new(label).strong().color(TEXT))
            .fill(ACCENT)
            .corner_radius(6)
            .min_size(egui::vec2(0., 34.)),
    )
}

pub fn danger_button(ui: &mut Ui, label: &str) -> Response {
    ui.add(
        Button::new(RichText::new(label).strong().color(TEXT))
            .fill(DANGER)
            .corner_radius(6)
            .min_size(egui::vec2(0., 34.)),
    )
}

pub fn secondary_button(ui: &mut Ui, label: &str) -> Response {
    ui.add(
        Button::new(RichText::new(label).color(TEXT))
            .fill(CONTROL)
            .stroke(Stroke::new(1.0_f32, BORDER))
            .corner_radius(6)
            .min_size(egui::vec2(0., 28.)),
    )
}
