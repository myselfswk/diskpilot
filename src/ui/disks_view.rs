use bytesize::ByteSize;
use eframe::egui;

use crate::core::events::AppCommand;
use crate::core::state::{AppState, NavSection};
use crate::platform::VolumeDescriptor;
use crate::ui::components::{
    card_with_border, empty_state, primary_button, section_header, storage_bar,
};
use crate::ui::icons::{IconKind, paint_icon};
use crate::ui::theme::Palette;

/// Computed presentation metrics for a mounted storage volume.
#[derive(Debug, Clone, PartialEq)]
pub struct VolumePresentation {
    pub title: String,
    pub mount_label: String,
    pub fs_label: String,
    pub kind_label: String,
    pub total_bytes: Option<u64>,
    pub used_bytes: Option<u64>,
    pub available_bytes: Option<u64>,
    pub usage_fraction: Option<f32>,
}

/// Build a safe presentation model from a `VolumeDescriptor`, distinguishing unknown values from zero.
pub fn volume_presentation(vol: &VolumeDescriptor) -> VolumePresentation {
    let mount_label = vol.mount_point.display().to_string();
    let title = vol
        .display_name
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| mount_label.clone());
    let fs_label = vol
        .filesystem_type
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Unknown")
        .to_owned();

    let mut tags = Vec::new();
    match vol.is_removable {
        Some(true) => tags.push("Removable"),
        Some(false) => tags.push("Fixed"),
        None => tags.push("Unknown type"),
    }
    if vol.is_read_only == Some(true) {
        tags.push("Read-Only");
    }

    let (used_bytes, usage_fraction) = match (vol.total_bytes, vol.available_bytes) {
        (Some(total), Some(avail)) if total > 0 => {
            let used = total.saturating_sub(avail);
            let frac = (used as f64 / total as f64).clamp(0.0, 1.0) as f32;
            (Some(used), Some(frac))
        }
        _ => (None, None),
    };

    VolumePresentation {
        title,
        mount_label,
        fs_label,
        kind_label: tags.join(" • "),
        total_bytes: vol.total_bytes,
        used_bytes,
        available_bytes: vol.available_bytes,
        usage_fraction,
    }
}

/// Render a single responsive volume card.
pub fn render_volume_card(
    ui: &mut egui::Ui,
    vol: &VolumeDescriptor,
    is_selected: bool,
    is_scanning: bool,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;
    let pres = volume_presentation(vol);
    let border = if is_selected {
        palette.accent
    } else {
        palette.card_border
    };

    card_with_border(ui, palette, border, |ui| {
        ui.horizontal(|ui| {
            let (icon_rect, _) =
                ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::hover());
            paint_icon(
                ui.painter(),
                icon_rect,
                IconKind::Disks,
                if is_selected {
                    palette.accent
                } else {
                    palette.muted_text
                },
            );
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(&pres.title)
                            .size(14.5)
                            .strong()
                            .color(palette.text_primary),
                    );
                    ui.label(
                        egui::RichText::new(&pres.mount_label)
                            .monospace()
                            .small()
                            .color(palette.muted_text),
                    );
                });
                ui.label(
                    egui::RichText::new(format!("{}  •  {}", pres.fs_label, pres.kind_label))
                        .small()
                        .color(palette.muted_text),
                );
            });
        });

        ui.add_space(10.0);
        match (
            pres.total_bytes,
            pres.used_bytes,
            pres.available_bytes,
            pres.usage_fraction,
        ) {
            (Some(total), Some(used), Some(avail), Some(frac)) => {
                let bar_color = if frac >= 0.90 {
                    palette.error
                } else if frac >= 0.75 {
                    palette.warning
                } else {
                    palette.accent
                };
                let pct = (frac * 100.0).round();

                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("{pct:.0}% used"))
                            .strong()
                            .color(bar_color),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(format!("{} total", ByteSize(total)))
                                .small()
                                .color(palette.muted_text),
                        );
                    });
                });
                ui.add_space(4.0);
                storage_bar(ui, palette, frac, bar_color);
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("{} used", ByteSize(used)))
                            .small()
                            .color(palette.text_secondary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(format!("{} free", ByteSize(avail)))
                                .small()
                                .color(palette.success),
                        );
                    });
                });
            }
            _ => {
                ui.label(
                    egui::RichText::new("Capacity unavailable (disconnected or restricted)")
                        .small()
                        .color(palette.muted_text),
                );
            }
        }

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if is_selected {
                if primary_button(ui, palette, "Open in Scanner").clicked() {
                    command = Some(AppCommand::Navigate(NavSection::DiskAnalyzer));
                }
            } else if ui
                .add_enabled(!is_scanning, egui::Button::new("Select Scan Target"))
                .clicked()
            {
                command = Some(AppCommand::SetScanRoot(vol.mount_point.clone()));
            }
        });
    });

    command
}

/// Render the dedicated Disks & Volumes screen.
pub fn render_disks_view(
    ui: &mut egui::Ui,
    state: &AppState,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;
    let is_scanning = state.active_scan.is_some();

    ui.horizontal(|ui| {
        section_header(
            ui,
            palette,
            &format!("Mounted Storage Volumes ({})", state.volumes.len()),
            None,
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Refresh Volumes (F5)").clicked() {
                command = Some(AppCommand::RefreshVolumes);
            }
        });
    });
    ui.label(
        egui::RichText::new(
            "Physical capacities reported by the OS. Distinct from indexed file totals.",
        )
        .small()
        .color(palette.muted_text),
    );
    ui.add_space(12.0);

    if state.volumes.is_empty() {
        if empty_state(
            ui,
            palette,
            "No Mounted Volumes Detected",
            "Refresh volumes or select a folder directly in Scanner & Treemap.",
            Some("Refresh Volumes"),
        ) {
            command = Some(AppCommand::RefreshVolumes);
        }
        return command;
    }

    let cols = if ui.available_width() >= 820.0 { 2 } else { 1 };
    for chunk in state.volumes.chunks(cols) {
        ui.columns(cols, |ui_cols| {
            for (i, vol) in chunk.iter().enumerate() {
                let is_selected = state.selected_scan_root.as_ref() == Some(&vol.mount_point);
                if let Some(cmd) =
                    render_volume_card(&mut ui_cols[i], vol, is_selected, is_scanning, palette)
                {
                    command = Some(cmd);
                }
            }
        });
        ui.add_space(10.0);
    }

    command
}
