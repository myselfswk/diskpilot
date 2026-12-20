use std::path::Path;

use bytesize::ByteSize;
use eframe::egui;

use crate::core::events::AppCommand;
use crate::core::state::{AppState, NavSection};
use crate::domain::scan::ScanSession;
use crate::platform::VolumeDescriptor;
use crate::ui::components::{card_with_border, empty_state, primary_button, storage_bar};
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

/// Find the most recent persisted scan session targeting `mount`, if any.
pub fn find_volume_scan<'a>(state: &'a AppState, mount: &Path) -> Option<&'a ScanSession> {
    state.recent_scans.iter().find(|s| s.root_path == mount)
}

/// Render a compact volume card (used on narrow viewports).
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
        ui.horizontal_wrapped(|ui| {
            let (icon_rect, _) =
                ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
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
            ui.label(
                egui::RichText::new(&pres.title)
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
            egui::RichText::new(format!("{} • {}", pres.fs_label, pres.kind_label))
                .small()
                .color(palette.muted_text),
        );

        ui.add_space(6.0);
        match (
            pres.total_bytes,
            pres.used_bytes,
            pres.available_bytes,
            pres.usage_fraction,
        ) {
            (Some(total), Some(used), Some(avail), Some(frac)) => {
                let bar_color = usage_bar_color(frac, palette);
                let pct = (frac * 100.0).round();
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("{pct:.0}% used"))
                            .small()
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
                ui.add_space(3.0);
                storage_bar(ui, palette, frac, bar_color);
                ui.add_space(3.0);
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

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if ui.selectable_label(is_selected, "Select").clicked() {
                command = Some(AppCommand::SelectVolume(vol.mount_point.clone()));
            }
            if ui
                .add_enabled(!is_scanning, egui::Button::new("Scan").small())
                .clicked()
            {
                command = Some(AppCommand::ScanVolume(vol.mount_point.clone()));
            }
            if ui.small_button("Open in Scanner").clicked() {
                command = Some(AppCommand::OpenVolumeInScanner(vol.mount_point.clone()));
            }
        });
    });

    command
}

fn usage_bar_color(frac: f32, palette: &Palette) -> egui::Color32 {
    if frac >= 0.90 {
        palette.error
    } else if frac >= 0.75 {
        palette.warning
    } else {
        palette.accent
    }
}

/// Render the desktop-native Disks & Volumes screen.
pub fn render_disks_view(
    ui: &mut egui::Ui,
    state: &AppState,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;
    let is_scanning = state.active_scan.is_some();

    // Compact header bar
    ui.horizontal_wrapped(|ui| {
        ui.label(
            egui::RichText::new(format!("Disks & Volumes ({})", state.volumes.len()))
                .size(16.0)
                .strong()
                .color(palette.text_primary),
        );
        ui.separator();
        ui.label(
            egui::RichText::new("OS-reported physical storage (distinct from indexed totals)")
                .small()
                .color(palette.muted_text),
        );
    });
    ui.add_space(6.0);

    // Volume detection error state
    if let Some(err) = &state.volume_error {
        egui::Frame::new()
            .fill(palette.card_bg)
            .stroke(egui::Stroke::new(1.0, palette.error))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new(err).small().color(palette.error));
                    if ui.small_button("Retry").clicked() {
                        command = Some(AppCommand::RefreshVolumes);
                    }
                });
            });
        ui.add_space(6.0);
    }

    if state.volumes.is_empty() {
        if empty_state(
            ui,
            palette,
            "No Mounted Volumes Detected",
            "Refresh volumes or choose a specific folder directly in Scanner & Treemap.",
            Some("Refresh Volumes"),
        ) {
            command = Some(AppCommand::RefreshVolumes);
        }
        return command;
    }

    // Aggregate physical capacity strip
    let mut total_cap = 0u64;
    let mut total_avail = 0u64;
    let mut known_vols = 0usize;
    for vol in &state.volumes {
        if let (Some(t), Some(a)) = (vol.total_bytes, vol.available_bytes) {
            total_cap = total_cap.saturating_add(t);
            total_avail = total_avail.saturating_add(a);
            known_vols += 1;
        }
    }
    let total_used = total_cap.saturating_sub(total_avail);

    egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(egui::Stroke::new(1.0, palette.card_border))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let cap_s = if known_vols > 0 {
                    ByteSize(total_cap).to_string()
                } else {
                    "Unavailable".to_owned()
                };
                let used_s = if known_vols > 0 {
                    ByteSize(total_used).to_string()
                } else {
                    "Unavailable".to_owned()
                };
                let free_s = if known_vols > 0 {
                    ByteSize(total_avail).to_string()
                } else {
                    "Unavailable".to_owned()
                };
                for (label, val, color) in [
                    ("Total Capacity", cap_s.as_str(), palette.accent),
                    ("Used", used_s.as_str(), palette.warning),
                    ("Free", free_s.as_str(), palette.success),
                ] {
                    ui.label(
                        egui::RichText::new(format!("{label}:"))
                            .small()
                            .color(palette.muted_text),
                    );
                    ui.label(egui::RichText::new(val).small().strong().color(color));
                    ui.separator();
                }
                ui.label(
                    egui::RichText::new(format!(
                        "{known_vols}/{} reporting capacity",
                        state.volumes.len()
                    ))
                    .small()
                    .color(palette.muted_text),
                );
            });
        });

    ui.add_space(8.0);

    // Selected volume contextual action strip
    let active_vol = state
        .selected_volume
        .as_ref()
        .and_then(|sel| state.volumes.iter().find(|v| &v.mount_point == sel));
    if let Some(vol) = active_vol {
        let pres = volume_presentation(vol);
        let scan = find_volume_scan(state, &vol.mount_point);
        egui::Frame::new()
            .fill(palette.card_bg)
            .stroke(egui::Stroke::new(1.0, palette.accent))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "Selected: {} ({})",
                            pres.title, pres.mount_label
                        ))
                        .small()
                        .strong()
                        .color(palette.text_primary),
                    );
                    ui.separator();
                    if primary_button(ui, palette, "Open in Scanner").clicked() {
                        command = Some(AppCommand::OpenVolumeInScanner(vol.mount_point.clone()));
                    }
                    if ui
                        .add_enabled(!is_scanning, egui::Button::new("Scan Volume").small())
                        .clicked()
                    {
                        command = Some(AppCommand::ScanVolume(vol.mount_point.clone()));
                    }
                    let has_scan = scan.is_some();
                    if ui
                        .add_enabled(has_scan, egui::Button::new("Open in Explorer").small())
                        .on_hover_text(if has_scan {
                            "Browse indexed files from the latest scan of this volume"
                        } else {
                            "No indexed scan for this volume yet"
                        })
                        .clicked()
                    {
                        command = Some(AppCommand::OpenVolumeInExplorer(vol.mount_point.clone()));
                    }
                    if ui.small_button("Copy Mount Path").clicked() {
                        ui.ctx().copy_text(pres.mount_label.clone());
                    }
                });
            });
        ui.add_space(8.0);
    }

    // Structured desktop table on wide widths, compact cards on narrow widths
    if ui.available_width() >= 660.0 {
        egui::Frame::new()
            .fill(palette.card_bg)
            .stroke(egui::Stroke::new(1.0, palette.card_border))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                egui::ScrollArea::horizontal()
                    .id_salt("disks_table_hscroll")
                    .show(ui, |ui| {
                        egui::Grid::new("disks_desktop_table")
                            .num_columns(7)
                            .striped(true)
                            .spacing([14.0, 8.0])
                            .show(ui, |ui| {
                                for h in [
                                    "Volume",
                                    "FS / Type",
                                    "Used",
                                    "Free",
                                    "Total",
                                    "Usage",
                                    "Scan Status",
                                ] {
                                    ui.label(
                                        egui::RichText::new(h)
                                            .small()
                                            .strong()
                                            .color(palette.muted_text),
                                    );
                                }
                                ui.end_row();

                                for vol in &state.volumes {
                                    let pres = volume_presentation(vol);
                                    let is_selected =
                                        state.selected_volume.as_ref() == Some(&vol.mount_point);
                                    let scan = find_volume_scan(state, &vol.mount_point);

                                    let vol_resp = ui.horizontal(|ui| {
                                        let (icon_rect, _) = ui.allocate_exact_size(
                                            egui::vec2(15.0, 15.0),
                                            egui::Sense::hover(),
                                        );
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
                                        ui.selectable_label(
                                            is_selected,
                                            egui::RichText::new(format!(
                                                "{} ({})",
                                                pres.title, pres.mount_label
                                            ))
                                            .small()
                                            .strong(),
                                        )
                                        .on_hover_text(&pres.mount_label)
                                    });
                                    if vol_resp.inner.clicked() {
                                        command =
                                            Some(AppCommand::SelectVolume(vol.mount_point.clone()));
                                    }

                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{} • {}",
                                            pres.fs_label, pres.kind_label
                                        ))
                                        .small()
                                        .color(palette.muted_text),
                                    );

                                    ui.label(
                                        egui::RichText::new(
                                            pres.used_bytes
                                                .map(|b| ByteSize(b).to_string())
                                                .unwrap_or_else(|| "—".to_owned()),
                                        )
                                        .small(),
                                    );
                                    ui.label(
                                        egui::RichText::new(
                                            pres.available_bytes
                                                .map(|b| ByteSize(b).to_string())
                                                .unwrap_or_else(|| "—".to_owned()),
                                        )
                                        .small()
                                        .color(palette.success),
                                    );
                                    ui.label(
                                        egui::RichText::new(
                                            pres.total_bytes
                                                .map(|b| ByteSize(b).to_string())
                                                .unwrap_or_else(|| "Unavailable".to_owned()),
                                        )
                                        .small()
                                        .color(palette.muted_text),
                                    );

                                    if let Some(frac) = pres.usage_fraction {
                                        let bar_color = usage_bar_color(frac, palette);
                                        ui.horizontal(|ui| {
                                            ui.allocate_ui(egui::vec2(72.0, 10.0), |ui| {
                                                storage_bar(ui, palette, frac, bar_color);
                                            });
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "{:.0}%",
                                                    frac * 100.0
                                                ))
                                                .small()
                                                .color(bar_color),
                                            );
                                        });
                                    } else {
                                        ui.label(
                                            egui::RichText::new("Unavailable")
                                                .small()
                                                .color(palette.muted_text),
                                        );
                                    }

                                    if let Some(s) = scan {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{} ({} files)",
                                                s.status, s.files_processed
                                            ))
                                            .small()
                                            .color(palette.text_secondary),
                                        );
                                    } else {
                                        ui.label(
                                            egui::RichText::new("Not scanned")
                                                .small()
                                                .color(palette.muted_text),
                                        );
                                    }
                                    ui.end_row();
                                }
                            });
                    });
            });
    } else {
        for vol in &state.volumes {
            let is_selected = state.selected_volume.as_ref() == Some(&vol.mount_point);
            if let Some(cmd) = render_volume_card(ui, vol, is_selected, is_scanning, palette) {
                command = Some(cmd);
            }
            ui.add_space(6.0);
        }
    }

    let _ = NavSection::Disks;
    command
}
