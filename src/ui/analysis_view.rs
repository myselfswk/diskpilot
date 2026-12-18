use bytesize::ByteSize;
use eframe::egui;

use crate::analysis::{
    AnalysisSortBy, FileCategory, TreemapTree, classify_extension, layout_children,
    sort_directories,
};
use crate::core::events::AppCommand;
use crate::core::state::AppState;
use crate::ui::components::{
    card, card_with_border, empty_state, metric_card, primary_button, section_header,
};
use crate::ui::theme::Palette;

fn category_color(cat: FileCategory) -> egui::Color32 {
    match cat {
        FileCategory::Documents => egui::Color32::from_rgb(59, 130, 246),
        FileCategory::Images => egui::Color32::from_rgb(16, 185, 129),
        FileCategory::Videos => egui::Color32::from_rgb(236, 72, 153),
        FileCategory::Audio => egui::Color32::from_rgb(168, 85, 247),
        FileCategory::Archives => egui::Color32::from_rgb(245, 158, 11),
        FileCategory::Applications => egui::Color32::from_rgb(239, 68, 68),
        FileCategory::Development => egui::Color32::from_rgb(20, 184, 166),
        FileCategory::Databases => egui::Color32::from_rgb(99, 102, 241),
        FileCategory::System => egui::Color32::from_rgb(100, 116, 139),
        FileCategory::Other => egui::Color32::from_rgb(71, 85, 105),
    }
}

fn node_color(tree: &TreemapTree, node_id: usize) -> egui::Color32 {
    let node = &tree.nodes[node_id];
    if node.is_dir {
        egui::Color32::from_rgb(47, 111, 228)
    } else {
        let ext = node.path.extension().and_then(|e| e.to_str());
        category_color(classify_extension(ext))
    }
}

/// Render Phase 4/6 Storage Analysis, KPI Strip, Signature Nested Treemap, and Directory Table.
pub fn render_analysis_results(
    ui: &mut egui::Ui,
    state: &mut AppState,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;

    card(ui, palette, |ui| {
        ui.horizontal(|ui| {
            section_header(ui, palette, "Storage Analysis & Treemap", None);
            if state.active_analysis.is_some() {
                ui.spinner();
                ui.label(
                    egui::RichText::new("Analyzing...")
                        .small()
                        .color(palette.accent),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(scan_id) = state.selected_scan_id
                    && ui
                        .add_enabled(
                            state.active_analysis.is_none(),
                            egui::Button::new("Re-analyze"),
                        )
                        .clicked()
                {
                    command = Some(AppCommand::RunAnalysis(scan_id));
                }
                if !state.recent_scans.is_empty() {
                    let current_label = state
                        .selected_scan_id
                        .and_then(|id| state.recent_scans.iter().find(|s| s.id == id))
                        .map(|s| format!("{} ({})", s.root_path.display(), s.status))
                        .unwrap_or_else(|| "Select a scan".to_owned());

                    egui::ComboBox::from_id_salt("analysis_scan_picker")
                        .selected_text(current_label)
                        .width(300.0)
                        .show_ui(ui, |ui| {
                            for scan in &state.recent_scans {
                                let label = format!(
                                    "{} — {} ({} files)",
                                    scan.root_path.display(),
                                    scan.status,
                                    scan.files_processed
                                );
                                let selected = state.selected_scan_id == Some(scan.id);
                                if ui.selectable_label(selected, label).clicked() {
                                    command = Some(AppCommand::SelectScan(scan.id));
                                }
                            }
                        });
                }
            });
        });

        let Some(report) = &state.analysis_report else {
            ui.add_space(6.0);
            let _ = empty_state(
                ui,
                palette,
                "No Scan Analysis Available",
                "Choose a folder or drive above and click Start Scan to generate directory sizes and treemap visualization.",
                None,
            );
            return;
        };

        let stats = &report.statistics;
        if !stats.scan_complete {
            ui.add_space(6.0);
            card_with_border(ui, palette, palette.warning, |ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "[WARN] Incomplete scan estimate (status: {}, {} error(s))",
                        report.scan.status, stats.scan_error_count
                    ))
                    .small()
                    .color(palette.warning),
                );
            });
        }

        ui.add_space(10.0);
        ui.columns(4, |cols| {
            metric_card(
                &mut cols[0],
                palette,
                "Indexed Files",
                &stats.total_files.to_string(),
                &format!("Avg {}", ByteSize(stats.average_file_bytes)),
                palette.accent,
            );
            metric_card(
                &mut cols[1],
                palette,
                "Directories",
                &stats.total_directories.to_string(),
                &format!("{} empty", stats.empty_directory_count),
                palette.info,
            );
            metric_card(
                &mut cols[2],
                palette,
                "Indexed Bytes",
                &ByteSize(stats.total_indexed_bytes).to_string(),
                "Regular files only",
                palette.success,
            );
            metric_card(
                &mut cols[3],
                palette,
                "Hidden Files",
                &stats.hidden_file_count.to_string(),
                &ByteSize(stats.hidden_file_bytes).to_string(),
                palette.warning,
            );
        });
    });

    let Some(report) = state.analysis_report.clone() else {
        return command;
    };

    ui.add_space(12.0);

    // Signature Interactive Nested Treemap + Category Breakdown
    if let Some(tree) = &report.treemap {
        let wide = ui.available_width() >= 1040.0;
        let render_treemap_card = |ui: &mut egui::Ui, state: &mut AppState| {
            card(ui, palette, |ui| {
                let focus_id = state
                    .treemap_focus_node
                    .filter(|&id| tree.get(id).is_some())
                    .unwrap_or(tree.root);
                let focus_node = &tree.nodes[focus_id];

                ui.horizontal(|ui| {
                    section_header(ui, palette, "Storage Treemap", None);
                    if let Some(parent_id) = focus_node.parent
                        && ui.small_button("Up").clicked()
                    {
                        state.treemap_focus_node = Some(parent_id);
                    }
                    if focus_id != tree.root && ui.small_button("Root").clicked() {
                        state.treemap_focus_node = Some(tree.root);
                    }
                    ui.label(
                        egui::RichText::new(format!(
                            "{}  •  {}  •  {} files",
                            focus_node.path.display(),
                            ByteSize(focus_node.total_bytes),
                            focus_node.file_count
                        ))
                        .small()
                        .color(palette.muted_text),
                    );
                });
                ui.add_space(8.0);

                let desired = egui::vec2(ui.available_width(), 340.0);
                let (rect, response) = ui.allocate_exact_size(desired, egui::Sense::click());
                let painter = ui.painter_at(rect);
                painter.rect_filled(rect, 6.0, palette.bg_elevated);

                let rects = layout_children(
                    tree,
                    focus_id,
                    rect.left(),
                    rect.top(),
                    rect.width(),
                    rect.height(),
                );

                if rects.is_empty() {
                    painter.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "No non-zero entries under this directory",
                        egui::FontId::proportional(13.0),
                        palette.muted_text,
                    );
                } else {
                    let pointer_pos = ui.input(|i| i.pointer.hover_pos());
                    let clicked = response.clicked();
                    let mut hovered_info: Option<String> = None;

                    for tr in &rects {
                        let item_rect = egui::Rect::from_min_size(
                            egui::pos2(tr.x, tr.y),
                            egui::vec2(tr.width, tr.height),
                        )
                        .shrink(1.5);
                        if item_rect.width() < 4.0 || item_rect.height() < 4.0 {
                            continue;
                        }

                        let node = &tree.nodes[tr.node_id];
                        let base = node_color(tree, tr.node_id);
                        let is_hovered = pointer_pos.is_some_and(|p| item_rect.contains(p));
                        let fill = if is_hovered {
                            base.gamma_multiply(0.95)
                        } else {
                            base.gamma_multiply(0.78)
                        };

                        painter.rect_filled(item_rect, 3.0, fill);
                        painter.rect_stroke(
                            item_rect,
                            3.0,
                            egui::Stroke::new(1.0, palette.card_bg),
                            egui::StrokeKind::Inside,
                        );

                        if node.is_dir && item_rect.width() > 90.0 && item_rect.height() > 65.0 {
                            let inner_rect = egui::Rect::from_min_max(
                                item_rect.left_top() + egui::vec2(4.0, 22.0),
                                item_rect.right_bottom() - egui::vec2(4.0, 4.0),
                            );
                            let sub_rects = layout_children(
                                tree,
                                node.id,
                                inner_rect.left(),
                                inner_rect.top(),
                                inner_rect.width(),
                                inner_rect.height(),
                            );
                            for sr in sub_rects.iter().take(24) {
                                let s_rect = egui::Rect::from_min_size(
                                    egui::pos2(sr.x, sr.y),
                                    egui::vec2(sr.width, sr.height),
                                )
                                .shrink(1.0);
                                if s_rect.width() < 4.0 || s_rect.height() < 4.0 {
                                    continue;
                                }
                                let sub_color = node_color(tree, sr.node_id).gamma_multiply(0.68);
                                painter.rect_filled(s_rect, 2.0, sub_color);
                                painter.rect_stroke(
                                    s_rect,
                                    2.0,
                                    egui::Stroke::new(0.5, palette.card_bg),
                                    egui::StrokeKind::Inside,
                                );
                            }
                        }

                        if item_rect.width() > 68.0 && item_rect.height() > 24.0 {
                            let label = format!("{} ({})", node.name, ByteSize(node.total_bytes));
                            painter.text(
                                item_rect.left_top() + egui::vec2(6.0, 4.0),
                                egui::Align2::LEFT_TOP,
                                label,
                                egui::FontId::proportional(11.5),
                                egui::Color32::WHITE,
                            );
                        }

                        if is_hovered {
                            hovered_info = Some(format!(
                                "{}  •  Total: {}  •  Direct: {}  •  {} file(s){}",
                                node.path.display(),
                                ByteSize(node.total_bytes),
                                ByteSize(node.direct_bytes),
                                node.file_count,
                                if node.is_dir {
                                    "  •  Click to drill in"
                                } else {
                                    ""
                                }
                            ));
                            if clicked && node.is_dir {
                                state.treemap_focus_node = Some(node.id);
                            }
                        }
                    }

                    ui.add_space(6.0);
                    let info_text = hovered_info.unwrap_or_else(|| {
                        "Hover a rectangle for details • Click any folder to drill down".to_owned()
                    });
                    ui.label(
                        egui::RichText::new(info_text)
                            .small()
                            .color(palette.muted_text),
                    );
                }
            });
        };

        let render_dist_card = |ui: &mut egui::Ui| {
            card(ui, palette, |ui| {
                section_header(ui, palette, "File Type & Extension Breakdown", None);
                ui.add_space(8.0);
                for cat in &report.statistics.category_distribution {
                    ui.horizontal(|ui| {
                        let (dot, _) =
                            ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                        ui.painter()
                            .circle_filled(dot.center(), 4.5, category_color(cat.category));
                        ui.label(cat.category.label());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} ({} files)",
                                    ByteSize(cat.total_bytes),
                                    cat.file_count
                                ))
                                .small()
                                .color(palette.text_secondary),
                            );
                        });
                    });
                }
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Top Extensions").small().strong());
                ui.add_space(4.0);
                for ext in report.statistics.extension_distribution.iter().take(6) {
                    ui.horizontal(|ui| {
                        ui.monospace(&ext.extension);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} ({} files)",
                                    ByteSize(ext.total_bytes),
                                    ext.file_count
                                ))
                                .small()
                                .color(palette.muted_text),
                            );
                        });
                    });
                }
            });
        };

        if wide {
            ui.columns(3, |cols| {
                // Use 2/3 width for treemap via nested layout? egui::columns is equal width;
                // render treemap full-width above and distributions below or 2-col 50/50.
                let _ = cols;
            });
            render_treemap_card(ui, state);
            ui.add_space(12.0);
            render_dist_card(ui);
        } else {
            render_treemap_card(ui, state);
            ui.add_space(12.0);
            render_dist_card(ui);
        }
        ui.add_space(12.0);
    }

    // Cached Directory Sizes Table
    card(ui, palette, |ui| {
        ui.horizontal(|ui| {
            section_header(ui, palette, "Directory Hierarchy & Sizes", None);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                egui::ComboBox::from_id_salt("dir_sort_combo")
                    .selected_text(state.analysis_sort.label())
                    .show_ui(ui, |ui| {
                        for sort in AnalysisSortBy::ALL {
                            if ui
                                .selectable_value(&mut state.analysis_sort, sort, sort.label())
                                .changed()
                            {
                                state.dir_table_dirty = true;
                            }
                        }
                    });
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut state.dir_filter_text)
                            .desired_width(220.0)
                            .hint_text("Filter directory path..."),
                    )
                    .changed()
                {
                    state.dir_table_dirty = true;
                }
            });
        });
        ui.add_space(8.0);

        if state.dir_table_dirty {
            let filter_lower = state.dir_filter_text.trim().to_ascii_lowercase();
            let mut dirs: Vec<_> = report
                .directories
                .values()
                .filter(|d| {
                    filter_lower.is_empty()
                        || d.path
                            .to_string_lossy()
                            .to_ascii_lowercase()
                            .contains(&filter_lower)
                })
                .cloned()
                .collect();
            sort_directories(&mut dirs, state.analysis_sort);
            state.dir_table_cached = dirs;
            state.dir_table_dirty = false;
        }

        let _ = primary_button;
        egui::Grid::new("dir_sizes_grid")
            .num_columns(5)
            .spacing([16.0, 6.0])
            .striped(true)
            .show(ui, |ui| {
                ui.label(egui::RichText::new("Directory").small().strong());
                ui.label(egui::RichText::new("Total Size").small().strong());
                ui.label(egui::RichText::new("Direct Size").small().strong());
                ui.label(egui::RichText::new("Files (Rec / Dir)").small().strong());
                ui.label(egui::RichText::new("Status").small().strong());
                ui.end_row();

                for dir in state.dir_table_cached.iter().take(100) {
                    ui.monospace(dir.path.display().to_string());
                    ui.label(ByteSize(dir.recursive_bytes).to_string());
                    ui.label(ByteSize(dir.direct_bytes).to_string());
                    ui.label(format!("{} / {}", dir.recursive_files, dir.direct_files));
                    ui.label(if dir.is_empty {
                        "Empty"
                    } else if dir.is_complete {
                        "Complete"
                    } else {
                        "Partial"
                    });
                    ui.end_row();
                }
            });
    });

    command
}
