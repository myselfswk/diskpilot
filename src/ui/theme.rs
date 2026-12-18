use eframe::egui;

use crate::config::ThemePreference;

/// Semantic color palette derived from the active theme.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub dark_mode: bool,
    pub bg_canvas: egui::Color32,
    pub bg_sidebar: egui::Color32,
    pub card_bg: egui::Color32,
    pub bg_elevated: egui::Color32,
    pub bg_hover: egui::Color32,
    pub bg_selected: egui::Color32,
    pub card_border: egui::Color32,
    pub border_strong: egui::Color32,
    pub text_primary: egui::Color32,
    pub text_secondary: egui::Color32,
    pub muted_text: egui::Color32,
    pub accent: egui::Color32,
    pub accent_hover: egui::Color32,
    pub accent_text: egui::Color32,
    pub info: egui::Color32,
    pub success: egui::Color32,
    pub warning: egui::Color32,
    pub error: egui::Color32,
}

impl Palette {
    pub fn from_visuals(visuals: &egui::Visuals) -> Self {
        if visuals.dark_mode {
            Self {
                dark_mode: true,
                bg_canvas: egui::Color32::from_rgb(17, 20, 27),
                bg_sidebar: egui::Color32::from_rgb(21, 25, 34),
                card_bg: egui::Color32::from_rgb(26, 31, 41),
                bg_elevated: egui::Color32::from_rgb(33, 39, 52),
                bg_hover: egui::Color32::from_rgb(40, 48, 64),
                bg_selected: egui::Color32::from_rgba_unmultiplied(59, 130, 246, 42),
                card_border: egui::Color32::from_rgb(46, 54, 68),
                border_strong: egui::Color32::from_rgb(68, 79, 99),
                text_primary: egui::Color32::from_rgb(236, 240, 246),
                text_secondary: egui::Color32::from_rgb(196, 204, 217),
                muted_text: egui::Color32::from_rgb(138, 149, 168),
                accent: egui::Color32::from_rgb(79, 143, 247),
                accent_hover: egui::Color32::from_rgb(102, 160, 255),
                accent_text: egui::Color32::WHITE,
                info: egui::Color32::from_rgb(56, 189, 248),
                success: egui::Color32::from_rgb(45, 200, 145),
                warning: egui::Color32::from_rgb(245, 180, 45),
                error: egui::Color32::from_rgb(244, 102, 102),
            }
        } else {
            Self {
                dark_mode: false,
                bg_canvas: egui::Color32::from_rgb(243, 245, 249),
                bg_sidebar: egui::Color32::from_rgb(235, 239, 245),
                card_bg: egui::Color32::from_rgb(255, 255, 255),
                bg_elevated: egui::Color32::from_rgb(248, 250, 252),
                bg_hover: egui::Color32::from_rgb(226, 232, 242),
                bg_selected: egui::Color32::from_rgba_unmultiplied(37, 99, 235, 28),
                card_border: egui::Color32::from_rgb(218, 224, 234),
                border_strong: egui::Color32::from_rgb(186, 196, 212),
                text_primary: egui::Color32::from_rgb(19, 24, 34),
                text_secondary: egui::Color32::from_rgb(55, 65, 81),
                muted_text: egui::Color32::from_rgb(100, 112, 132),
                accent: egui::Color32::from_rgb(37, 99, 235),
                accent_hover: egui::Color32::from_rgb(29, 78, 216),
                accent_text: egui::Color32::WHITE,
                info: egui::Color32::from_rgb(2, 132, 199),
                success: egui::Color32::from_rgb(16, 145, 100),
                warning: egui::Color32::from_rgb(196, 116, 12),
                error: egui::Color32::from_rgb(212, 46, 46),
            }
        }
    }
}

/// Apply the user's `ThemePreference` and cohesive DiskPilot `Visuals` + spacing to `ctx`.
pub fn apply_theme(ctx: &egui::Context, preference: ThemePreference) {
    let egui_pref = match preference {
        ThemePreference::System => egui::ThemePreference::System,
        ThemePreference::Light => egui::ThemePreference::Light,
        ThemePreference::Dark => egui::ThemePreference::Dark,
    };
    ctx.set_theme(egui_pref);

    for (egui_theme, dark_mode) in [(egui::Theme::Dark, true), (egui::Theme::Light, false)] {
        ctx.style_mut_of(egui_theme, |style| {
            style.visuals = if dark_mode {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            };
            let palette = Palette::from_visuals(&style.visuals);

            style.spacing.item_spacing = egui::vec2(8.0, 6.0);
            style.spacing.button_padding = egui::vec2(10.0, 5.0);
            style.spacing.interact_size = egui::vec2(36.0, 26.0);

            style.visuals.window_fill = palette.bg_canvas;
            style.visuals.panel_fill = palette.bg_canvas;
            style.visuals.faint_bg_color = palette.bg_elevated;
            style.visuals.extreme_bg_color = palette.bg_sidebar;
            style.visuals.selection.bg_fill = palette.bg_selected;
            style.visuals.selection.stroke = egui::Stroke::new(1.0, palette.accent);

            style.visuals.widgets.noninteractive.bg_fill = palette.card_bg;
            style.visuals.widgets.noninteractive.bg_stroke =
                egui::Stroke::new(1.0, palette.card_border);
            style.visuals.widgets.noninteractive.fg_stroke =
                egui::Stroke::new(1.0, palette.text_primary);
            style.visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(6);

            style.visuals.widgets.inactive.bg_fill = palette.bg_elevated;
            style.visuals.widgets.inactive.weak_bg_fill = palette.bg_elevated;
            style.visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, palette.card_border);
            style.visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, palette.text_primary);
            style.visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(6);

            style.visuals.widgets.hovered.bg_fill = palette.bg_hover;
            style.visuals.widgets.hovered.weak_bg_fill = palette.bg_hover;
            style.visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, palette.border_strong);
            style.visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, palette.text_primary);
            style.visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(6);

            style.visuals.widgets.active.bg_fill = palette.bg_selected;
            style.visuals.widgets.active.weak_bg_fill = palette.bg_selected;
            style.visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0, palette.accent);
            style.visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0, palette.text_primary);
            style.visuals.widgets.active.corner_radius = egui::CornerRadius::same(6);
        });
    }
}
