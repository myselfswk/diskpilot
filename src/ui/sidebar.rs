use eframe::egui;

use crate::config::ThemePreference;
use crate::core::events::AppCommand;
use crate::core::state::NavSection;
use crate::ui::theme::Palette;

/// Render the left navigation sidebar and return any dispatched UI command.
pub fn render_sidebar(
    ui: &mut egui::Ui,
    active: NavSection,
    theme: ThemePreference,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;

    ui.add_space(8.0);
    ui.vertical(|ui| {
        ui.heading("DiskPilot");
        ui.label(
            egui::RichText::new("Local-First Storage Utility")
                .small()
                .color(palette.muted_text),
        );
    });

    ui.add_space(12.0);
    ui.separator();
    ui.add_space(8.0);

    for section in NavSection::ALL {
        let selected = active == section;
        let label_text = if section.is_implemented() {
            section.label().to_owned()
        } else {
            format!("{}  (Planned)", section.label())
        };

        let response = ui.selectable_label(selected, label_text);
        if response.clicked() && !selected {
            command = Some(AppCommand::Navigate(section));
        }
    }

    ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                .small()
                .color(palette.muted_text),
        );
        ui.add_space(4.0);

        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Theme:")
                    .small()
                    .color(palette.muted_text),
            );
            for pref in ThemePreference::ALL {
                let is_active = theme == pref;
                if ui.selectable_label(is_active, pref.label()).clicked() && !is_active {
                    command = Some(AppCommand::SetTheme(pref));
                }
            }
        });
        ui.separator();
    });

    command
}
