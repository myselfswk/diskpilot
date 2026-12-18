use eframe::egui;

use crate::config::ThemePreference;

/// Semantic color palette derived from the active theme.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub card_bg: egui::Color32,
    pub card_border: egui::Color32,
    pub muted_text: egui::Color32,
    pub accent: egui::Color32,
    pub success: egui::Color32,
    pub warning: egui::Color32,
    pub error: egui::Color32,
}

impl Palette {
    pub fn from_visuals(visuals: &egui::Visuals) -> Self {
        if visuals.dark_mode {
            Self {
                card_bg: egui::Color32::from_rgb(30, 34, 42),
                card_border: egui::Color32::from_rgb(52, 58, 70),
                muted_text: egui::Color32::from_rgb(156, 163, 175),
                accent: egui::Color32::from_rgb(96, 165, 250),
                success: egui::Color32::from_rgb(52, 211, 153),
                warning: egui::Color32::from_rgb(251, 191, 36),
                error: egui::Color32::from_rgb(248, 113, 113),
            }
        } else {
            Self {
                card_bg: egui::Color32::from_rgb(248, 250, 252),
                card_border: egui::Color32::from_rgb(226, 232, 240),
                muted_text: egui::Color32::from_rgb(100, 116, 139),
                accent: egui::Color32::from_rgb(37, 99, 235),
                success: egui::Color32::from_rgb(5, 150, 105),
                warning: egui::Color32::from_rgb(217, 119, 6),
                error: egui::Color32::from_rgb(220, 38, 38),
            }
        }
    }
}

/// Apply the user's `ThemePreference` to the egui context.
pub fn apply_theme(ctx: &egui::Context, preference: ThemePreference) {
    let egui_pref = match preference {
        ThemePreference::System => egui::ThemePreference::System,
        ThemePreference::Light => egui::ThemePreference::Light,
        ThemePreference::Dark => egui::ThemePreference::Dark,
    };
    ctx.set_theme(egui_pref);
}
