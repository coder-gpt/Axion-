//! App settings.

use eframe::egui;

/// How wide the app lays itself out.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum AppSize {
    /// The phone's own size.
    #[default]
    Mobile,
    /// Never narrower than 720 dp, so the desktop layout is used on a phone.
    Desktop,
}

/// The desktop layout is made for at least this many dp across.
pub const DESKTOP_WIDTH: f32 = 720.0;

impl AppSize {
    pub const ALL: [AppSize; 2] = [AppSize::Mobile, AppSize::Desktop];

    pub fn name(self) -> &'static str {
        match self {
            AppSize::Mobile => "Mobile",
            AppSize::Desktop => "Desktop",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            AppSize::Mobile => "mobile",
            AppSize::Desktop => "desktop",
        }
    }

    pub fn from_code(code: &str) -> AppSize {
        if code.trim() == "desktop" { AppSize::Desktop } else { AppSize::Mobile }
    }

    /// The scale that makes `width_px` pixels at least `DESKTOP_WIDTH` dp wide, or `native`.
    pub fn scale(self, width_px: f32, native: f32) -> f32 {
        match self {
            AppSize::Mobile => native,
            AppSize::Desktop if width_px / native < DESKTOP_WIDTH => (width_px / DESKTOP_WIDTH).max(0.3),
            AppSize::Desktop => native,
        }
    }

    /// Call every frame. Changes the zoom only when it needs to.
    pub fn apply(self, ctx: &egui::Context) {
        let native = ctx.input(|i| i.viewport().native_pixels_per_point).unwrap_or(1.0).max(0.5);
        // Width in pixels doesn't change with the zoom, so this doesn't feed back on itself.
        let width_px = ctx.content_rect().width() * ctx.pixels_per_point();
        let want = self.scale(width_px, native);
        if (ctx.pixels_per_point() - want).abs() > 0.01 {
            ctx.set_pixels_per_point(want);
        }
    }
}
