use eframe::egui;

use crate::core::events::AppCommand;
use crate::core::state::NavSection;
use crate::ui::icons::{IconKind, paint_icon};
use crate::ui::theme::Palette;

const NAV_GROUPS: [(&str, &[NavSection]); 4] = [
    ("OVERVIEW", &[NavSection::Dashboard, NavSection::Disks]),
    (
        "ANALYSIS",
        &[
            NavSection::DiskAnalyzer,
            NavSection::FileExplorer,
            NavSection::DuplicateFinder,
            NavSection::FileDiscovery,
        ],
    ),
    (
        "MANAGEMENT",
        &[NavSection::CleanupCenter, NavSection::QuarantineHistory],
    ),
    ("PREFERENCES", &[NavSection::Settings]),
];

/// Render the grouped left navigation sidebar with vector icons and active indicator.
pub fn render_sidebar(
    ui: &mut egui::Ui,
    active: NavSection,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;

    ui.add_space(6.0);
    // Brand header
    ui.horizontal(|ui| {
        let (logo_rect, _) = ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::hover());
        paint_icon(ui.painter(), logo_rect, IconKind::Brand, palette.accent);
        ui.vertical(|ui| {
            ui.label(
                egui::RichText::new("DiskPilot")
                    .size(16.0)
                    .strong()
                    .color(palette.text_primary),
            );
            ui.label(
                egui::RichText::new("Storage Manager")
                    .small()
                    .color(palette.muted_text),
            );
        });
    });

    ui.add_space(10.0);
    ui.separator();
    ui.add_space(8.0);

    let mut shortcut_num = 1usize;
    for (group_label, sections) in NAV_GROUPS {
        ui.label(
            egui::RichText::new(group_label)
                .size(10.5)
                .strong()
                .color(palette.muted_text),
        );
        ui.add_space(3.0);

        for &section in sections {
            let selected = active == section;
            let row_w = ui.available_width();
            let (rect, resp) =
                ui.allocate_exact_size(egui::vec2(row_w, 25.0), egui::Sense::click());

            if selected {
                ui.painter().rect_filled(rect, 4.0, palette.bg_selected);
                let bar = egui::Rect::from_min_size(
                    rect.min + egui::vec2(0.0, 4.0),
                    egui::vec2(3.0, rect.height() - 8.0),
                );
                ui.painter().rect_filled(bar, 1.5, palette.accent);
            } else if resp.hovered() {
                ui.painter().rect_filled(rect, 4.0, palette.bg_hover);
            }

            let fg = if selected {
                palette.text_primary
            } else {
                palette.text_secondary
            };
            let icon_color = if selected {
                palette.accent
            } else {
                palette.muted_text
            };

            let icon_rect =
                egui::Rect::from_min_size(rect.min + egui::vec2(10.0, 7.0), egui::vec2(16.0, 16.0));
            paint_icon(ui.painter(), icon_rect, IconKind::from(section), icon_color);

            ui.painter().text(
                egui::pos2(icon_rect.right() + 9.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                section.label(),
                egui::FontId::proportional(13.5),
                fg,
            );

            let resp = resp.on_hover_text(format!("{} (Ctrl+{shortcut_num})", section.subtitle()));
            if resp.clicked() && !selected {
                command = Some(AppCommand::Navigate(section));
            }
            shortcut_num += 1;
        }
        ui.add_space(6.0);
    }

    ui.add_space(4.0);
    ui.separator();
    ui.add_space(4.0);
    ui.label(
        egui::RichText::new(format!(
            "v{}  •  Offline & Local",
            env!("CARGO_PKG_VERSION")
        ))
        .small()
        .color(palette.muted_text),
    );
    ui.add_space(4.0);

    command
}
