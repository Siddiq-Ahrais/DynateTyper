use crate::state::Level;
use eframe::egui::{self, Button, Color32, Frame, Response, RichText, Stroke, Ui};
pub const BG: Color32 = Color32::from_rgb(13, 17, 23);
pub const PANEL: Color32 = Color32::from_rgb(22, 27, 34);
pub const CARD: Color32 = Color32::from_rgb(26, 31, 46);
pub const HOVER: Color32 = Color32::from_rgb(33, 40, 64);
pub const LINE: Color32 = Color32::from_rgb(48, 57, 77);
pub const BLUE: Color32 = Color32::from_rgb(99, 140, 255);
pub const PURPLE: Color32 = Color32::from_rgb(124, 106, 255);
pub const GREEN: Color32 = Color32::from_rgb(63, 185, 80);
pub const RED: Color32 = Color32::from_rgb(248, 81, 73);
pub const GOLD: Color32 = Color32::from_rgb(210, 153, 34);
pub const TEXT: Color32 = Color32::from_rgb(230, 237, 243);
pub const MUTED: Color32 = Color32::from_rgb(139, 148, 158);
pub fn color(level: Level) -> Color32 {
    match level {
        Level::Success => GREEN,
        Level::Info => BLUE,
        Level::Warning => GOLD,
        Level::Error => RED,
    }
}
pub fn install(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = PANEL;
    v.extreme_bg_color = BG;
    v.faint_bg_color = CARD;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = BLUE.gamma_multiply(0.5);
    v.widgets.inactive.weak_bg_fill = HOVER;
    v.widgets.inactive.bg_fill = HOVER;
    v.widgets.inactive.bg_stroke = Stroke::new(1., LINE);
    v.widgets.hovered.bg_stroke = Stroke::new(1., BLUE);
    v.widgets.hovered.weak_bg_fill = LINE;
    v.widgets.active.weak_bg_fill = BLUE;
    v.window_stroke = Stroke::new(1., LINE);
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8., 7.);
        s.spacing.button_padding = egui::vec2(10., 6.);
        s.spacing.interact_size.y = 28.;
        s.spacing.window_margin = egui::Margin::same(18);
    });
}
pub fn card() -> Frame {
    Frame::new()
        .fill(PANEL)
        .inner_margin(15)
        .corner_radius(12)
        .stroke(Stroke::new(1., LINE))
}
pub fn button(ui: &mut Ui, label: &str, fill: Color32) -> Response {
    ui.add(
        Button::new(RichText::new(label).strong().color(BG))
            .fill(fill)
            .corner_radius(7)
            .min_size(egui::vec2(0., 31.)),
    )
}
pub fn badge(ui: &mut Ui, text: &str, color: Color32) {
    Frame::new()
        .inner_margin(egui::Margin::symmetric(7, 3))
        .corner_radius(5)
        .fill(color.gamma_multiply(0.16))
        .stroke(Stroke::new(1., color.gamma_multiply(0.52)))
        .show(ui, |ui| {
            ui.label(RichText::new(text).monospace().strong().color(color));
        });
}
pub fn title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).strong().size(17.));
}
