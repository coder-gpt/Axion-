//! Axion's look: deep blue-black surfaces, rounded controls and a rust-orange accent.

use eframe::egui::{self, Color32, CornerRadius, Stroke, Vec2};

pub const BG: Color32 = Color32::from_rgb(18, 18, 24);
pub const SURFACE: Color32 = Color32::from_rgb(27, 27, 36);
pub const RAISED: Color32 = Color32::from_rgb(42, 42, 57);
pub const HOVER: Color32 = Color32::from_rgb(58, 58, 78);
pub const RUST: Color32 = Color32::from_rgb(255, 85, 0);

pub const TEXT: Color32 = Color32::from_rgb(244, 244, 248);
pub const DIM: Color32 = Color32::from_rgb(161, 161, 181);

/// Finger-sized controls with soft corners.
pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        s.spacing.button_padding = Vec2::new(12.0, 8.0);
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
        s.spacing.interact_size = Vec2::new(40.0, 36.0);
        let v = &mut s.visuals;
        v.panel_fill = SURFACE;
        v.window_fill = Color32::from_rgb(31, 31, 42);
        v.extreme_bg_color = Color32::from_rgb(14, 14, 19);
        v.window_corner_radius = CornerRadius::same(16);
        v.menu_corner_radius = CornerRadius::same(12);
        v.window_stroke = Stroke::new(1.0_f32, Color32::from_white_alpha(28));
        v.selection.bg_fill = RUST;
        v.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
        v.hyperlink_color = Color32::from_rgb(0, 212, 255);
        v.widgets.noninteractive.fg_stroke.color = Color32::from_gray(205);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, Color32::from_white_alpha(22));
        for (w, fill) in [
            (&mut v.widgets.inactive, RAISED),
            (&mut v.widgets.hovered, HOVER),
            (&mut v.widgets.active, Color32::from_rgb(214, 70, 0)),
            (&mut v.widgets.open, RAISED),
        ] {
            w.weak_bg_fill = fill;
            w.bg_fill = fill;
            w.bg_stroke = Stroke::NONE;
            w.corner_radius = CornerRadius::same(10);
            w.fg_stroke.color = TEXT;
        }
    });
}
