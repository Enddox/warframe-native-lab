use eframe::egui::{self, Color32, FontFamily, FontId, Stroke, TextStyle, ThemePreference};

pub const PANEL: Color32 = Color32::from_rgb(24, 24, 28);
pub const CARD: Color32 = Color32::from_rgb(30, 30, 36);
pub const BORDER: Color32 = Color32::from_rgb(52, 52, 62);
pub const TEXT: Color32 = Color32::from_rgb(232, 230, 227);
pub const MUTED: Color32 = Color32::from_rgb(156, 156, 168);
pub const ACCENT: Color32 = Color32::from_rgb(255, 81, 81);
pub const GOLD: Color32 = Color32::from_rgb(221, 197, 125);
pub const CYAN: Color32 = Color32::from_rgb(101, 196, 237);
pub const GREEN: Color32 = Color32::from_rgb(126, 214, 158);

pub fn install(ctx: &egui::Context) {
    ctx.set_theme(ThemePreference::Dark);
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (
                TextStyle::Heading,
                FontId::new(24.0, FontFamily::Proportional),
            ),
            (TextStyle::Body, FontId::new(14.5, FontFamily::Proportional)),
            (
                TextStyle::Button,
                FontId::new(14.5, FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(13.0, FontFamily::Monospace),
            ),
            (
                TextStyle::Small,
                FontId::new(11.5, FontFamily::Proportional),
            ),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(12.0, 6.0);
        style.spacing.window_margin = egui::Margin::same(12);
        style.animation_time = 0.12;

        let v = &mut style.visuals;
        v.dark_mode = true;
        v.override_text_color = Some(TEXT);
        v.panel_fill = PANEL;
        v.window_fill = PANEL;
        v.faint_bg_color = Color32::from_rgb(35, 35, 42);
        v.extreme_bg_color = Color32::from_rgb(15, 15, 18);
        v.code_bg_color = Color32::from_rgb(20, 20, 25);
        v.hyperlink_color = CYAN;
        v.warn_fg_color = GOLD;
        v.error_fg_color = ACCENT;
        v.selection.bg_fill = ACCENT;
        v.selection.stroke = Stroke::new(1.0, Color32::from_rgb(25, 15, 15));
        v.widgets.noninteractive.bg_fill = PANEL;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        v.widgets.inactive.bg_fill = Color32::from_rgb(38, 38, 46);
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
        v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        v.widgets.hovered.bg_fill = Color32::from_rgb(48, 48, 58);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, GOLD);
        v.widgets.active.bg_fill = ACCENT;
        v.widgets.active.bg_stroke = Stroke::new(1.0, GOLD);
        v.window_stroke = Stroke::new(1.0, BORDER);
    });
}
