use bytesize::ByteSize;
use eframe::egui;

use crate::analysis::{
    AnalysisSortBy, FileCategory, TreemapTree, classify_extension, layout_children,
    sort_directories,
};
use crate::core::events::AppCommand;
use crate::core::state::AppState;
use crate::ui::components::{empty_state, storage_bar};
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

/// Build breadcrumb `(node_id, label)` chain from `tree.root` down to `focus_id`.
pub fn treemap_breadcrumbs(tree: &TreemapTree, focus_id: usize) -> Vec<(usize, String)> {
    let mut chain = Vec::new();
    let mut cur = Some(focus_id);
    while let Some(id) = cur {
        if let Some(node) = tree.get(id) {
            chain.push((id, node.name.clone()));
            cur = node.parent;
        } else {
            break;
        }
    }
    chain.reverse();
    chain
}

/// Render desktop-oriented Storage Analysis, Compact Summary Strip, Interactive Treemap,
/// Category/Extension Breakdown, Largest Items, and Cached Directory Sizes Table.
pub fn render_analysis_results(
    ui: &mut egui::Ui,
    state: &mut AppState,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;

    // Header / scan selector bar
    egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(egui::Stroke::new(1.0, palette.card_border))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("Analysis & Treemap")
                        .size(14.0)
                        .strong()
                        .color(palette.text_primary),
                );
                if state.active_analysis.is_some() {
                    ui.spinner();
                    ui.label(
                        egui::RichText::new("Analyzing...")
                            .small()
                            .color(palette.accent),
                    );
                }
                if !state.recent_scans.is_empty() {
                    let current_label = state
                        .selected_scan_id
                        .and_then(|id| state.recent_scans.iter().find(|s| s.id == id))
                        .map(|s| format!("{} ({})", s.root_path.display(), s.status))
                        .unwrap_or_else(|| "Select a scan".to_owned());

                    egui::ComboBox::from_id_salt("analysis_scan_picker")
                        .selected_text(current_label)
                        .width(240.0)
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
                if let Some(scan_id) = state.selected_scan_id {
                    if ui
                        .add_enabled(
                            state.active_analysis.is_none(),
                            egui::Button::new("Re-analyze").small(),
                        )
                        .clicked()
                    {
                        command = Some(AppCommand::RunAnalysis(scan_id));
                    }
                    if ui.small_button("Open in Explorer").clicked() {
                        command = Some(AppCommand::OpenScanInExplorer(scan_id));
                    }
                }
            });

            let Some(report) = &state.analysis_report else {
                ui.add_space(6.0);
                let _ = empty_state(
                    ui,
                    palette,
                    "No Scan Analysis Available",
                    "Choose a folder or volume above and click Start Scan to generate directory sizes and treemap visualization.",
                    None,
                );
                return;
            };

            let stats = &report.statistics;
            ui.add_space(6.0);
            ui.separator();
            ui.add_space(4.0);

            if !stats.scan_complete {
                ui.label(
                    egui::RichText::new(format!(
                        "Partial / incomplete snapshot (status: {}, {} error(s)) — sizes reflect indexed entries only.",
                        report.scan.status, stats.scan_error_count
                    ))
                    .small()
                    .color(palette.warning),
                );
                ui.add_space(4.0);
            }

            // Compact indexed summary strip (distinct from physical volume capacity)
            ui.horizontal_wrapped(|ui| {
                let items = [
                    ("Indexed Files", stats.total_files.to_string(), palette.accent),
                    (
                        "Directories",
                        format!(
                            "{} ({} empty)",
                            stats.total_directories, stats.empty_directory_count
                        ),
                        palette.info,
                    ),
                    (
                        "Indexed Bytes",
                        ByteSize(stats.total_indexed_bytes).to_string(),
                        palette.success,
                    ),
                    (
                        "Avg File",
                        ByteSize(stats.average_file_bytes).to_string(),
                        palette.text_primary,
                    ),
                    (
                        "Hidden",
                        format!(
                            "{} ({})",
                            stats.hidden_file_count,
                            ByteSize(stats.hidden_file_bytes)
                        ),
                        palette.warning,
                    ),
                ];
                for (label, val, color) in items {
                    ui.label(
                        egui::RichText::new(format!("{label}:"))
                            .small()
                            .color(palette.muted_text),
                    );
                    ui.label(egui::RichText::new(val).small().strong().color(color));
                    ui.separator();
                }
                ui.label(
                    egui::RichText::new(if stats.scan_complete {
                        "Complete"
                    } else {
                        "Incomplete"
                    })
                    .small()
                    .strong()
                    .color(if stats.scan_complete {
                        palette.success
                    } else {
                        palette.warning
                    }),
                );
            });
        });

    let Some(report) = state.analysis_report.clone() else {
        return command;
    };

    ui.add_space(8.0);

    // Interactive Nested Treemap
    if let Some(tree) = &report.treemap {
        egui::Frame::new()
            .fill(palette.card_bg)
            .stroke(egui::Stroke::new(1.0, palette.card_border))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                let focus_id = state
                    .treemap_focus_node
                    .filter(|&id| tree.get(id).is_some())
                    .unwrap_or(tree.root);
                let focus_node = &tree.nodes[focus_id];
                let crumbs = treemap_breadcrumbs(tree, focus_id);

                // Treemap navigation toolbar & breadcrumbs
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new("Treemap")
                            .small()
                            .strong()
                            .color(palette.text_primary),
                    );
                    if let Some(parent_id) = focus_node.parent
                        && ui.small_button("Up").clicked()
                    {
                        state.treemap_focus_node = Some(parent_id);
                        command = Some(AppCommand::SelectTreemapNode(parent_id));
                    }
                    if focus_id != tree.root && ui.small_button("Root").clicked() {
                        state.treemap_focus_node = Some(tree.root);
                        command = Some(AppCommand::SelectTreemapNode(tree.root));
                    }
                    ui.separator();
                    let start_idx = crumbs.len().saturating_sub(5);
                    if start_idx > 0 {
                        ui.label(egui::RichText::new("…/").small().color(palette.muted_text));
                    }
                    for (i, (id, name)) in crumbs.iter().enumerate().skip(start_idx) {
                        if i > start_idx {
                            ui.label(egui::RichText::new("/").small().color(palette.muted_text));
                        }
                        let is_cur = *id == focus_id;
                        if ui
                            .selectable_label(is_cur, egui::RichText::new(name).small())
                            .clicked()
                            && !is_cur
                        {
                            state.treemap_focus_node = Some(*id);
                            command = Some(AppCommand::SelectTreemapNode(*id));
                        }
                    }
                    ui.separator();
                    ui.label(
                        egui::RichText::new(format!(
                            "{} • {} files",
                            ByteSize(focus_node.total_bytes),
                            focus_node.file_count
                        ))
                        .small()
                        .color(palette.muted_text),
                    );
                });
                ui.add_space(6.0);

                let map_h = if ui.available_width() >= 760.0 {
                    340.0
                } else {
                    260.0
                };
                let desired = egui::vec2(ui.available_width().max(240.0), map_h);
                let (rect, response) = ui.allocate_exact_size(desired, egui::Sense::click());
                let painter = ui.painter_at(rect);
                painter.rect_filled(rect, 4.0, palette.bg_elevated);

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
                    let double_clicked = response.double_clicked();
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
                        let is_selected = state.treemap_selected_node == Some(tr.node_id);
                        let fill = if is_hovered {
                            base.gamma_multiply(0.95)
                        } else {
                            base.gamma_multiply(0.78)
                        };

                        painter.rect_filled(item_rect, 2.5, fill);
                        painter.rect_stroke(
                            item_rect,
                            2.5,
                            egui::Stroke::new(
                                if is_selected { 2.0 } else { 1.0 },
                                if is_selected {
                                    egui::Color32::WHITE
                                } else {
                                    palette.card_bg
                                },
                            ),
                            egui::StrokeKind::Inside,
                        );

                        if node.is_dir && item_rect.width() > 90.0 && item_rect.height() > 60.0 {
                            let inner_rect = egui::Rect::from_min_max(
                                item_rect.left_top() + egui::vec2(4.0, 20.0),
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
                                painter.rect_filled(s_rect, 1.5, sub_color);
                                painter.rect_stroke(
                                    s_rect,
                                    1.5,
                                    egui::Stroke::new(0.5, palette.card_bg),
                                    egui::StrokeKind::Inside,
                                );
                            }
                        }

                        if item_rect.width() > 64.0 && item_rect.height() > 22.0 {
                            let label = format!("{} ({})", node.name, ByteSize(node.total_bytes));
                            painter.text(
                                item_rect.left_top() + egui::vec2(5.0, 3.0),
                                egui::Align2::LEFT_TOP,
                                label,
                                egui::FontId::proportional(11.0),
                                egui::Color32::WHITE,
                            );
                        }

                        if is_hovered {
                            hovered_info = Some(format!(
                                "{} • Total: {} • Direct: {} • {} file(s){}",
                                node.path.display(),
                                ByteSize(node.total_bytes),
                                ByteSize(node.direct_bytes),
                                node.file_count,
                                if node.is_dir {
                                    " • Click to inspect, double-click to drill in"
                                } else {
                                    " • Click to inspect"
                                }
                            ));
                            if double_clicked && node.is_dir {
                                state.treemap_focus_node = Some(node.id);
                                command = Some(AppCommand::SelectTreemapNode(node.id));
                            } else if clicked {
                                command = Some(AppCommand::SelectTreemapNode(node.id));
                            }
                        }
                    }

                    ui.add_space(4.0);
                    let info_text = hovered_info.unwrap_or_else(|| {
                        "Hover for details • Click any item to inspect • Double-click a folder to drill in"
                            .to_owned()
                    });
                    ui.label(
                        egui::RichText::new(info_text)
                            .small()
                            .color(palette.muted_text),
                    );
                }
            });

        ui.add_space(8.0);
    }

    // Responsive 2-column Breakdown: File Types/Extensions | Largest Dirs & Files
    let render_dist = |ui: &mut egui::Ui| {
        egui::Frame::new()
            .fill(palette.card_bg)
            .stroke(egui::Stroke::new(1.0, palette.card_border))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new("File Type & Extension Distribution")
                        .small()
                        .strong()
                        .color(palette.text_primary),
                );
                ui.add_space(6.0);
                let total_bytes = report.statistics.total_indexed_bytes.max(1);
                for cat in &report.statistics.category_distribution {
                    let frac = (cat.total_bytes as f64 / total_bytes as f64).clamp(0.0, 1.0) as f32;
                    ui.horizontal(|ui| {
                        let (dot, _) =
                            ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                        ui.painter()
                            .circle_filled(dot.center(), 3.5, category_color(cat.category));
                        ui.label(egui::RichText::new(cat.category.label()).small());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} ({})",
                                    ByteSize(cat.total_bytes),
                                    cat.file_count
                                ))
                                .small()
                                .color(palette.muted_text),
                            );
                            ui.allocate_ui(egui::vec2(48.0, 6.0), |ui| {
                                storage_bar(ui, palette, frac, category_color(cat.category));
                            });
                        });
                    });
                }
                if !report.statistics.extension_distribution.is_empty() {
                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new("Top Extensions").small().strong());
                    for ext in report.statistics.extension_distribution.iter().take(6) {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(&ext.extension).small().monospace());
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{} ({} files)",
                                            ByteSize(ext.total_bytes),
                                            ext.file_count
                                        ))
                                        .small()
                                        .color(palette.muted_text),
                                    );
                                },
                            );
                        });
                    }
                }
            });
    };

    let render_largest = |ui: &mut egui::Ui| {
        egui::Frame::new()
            .fill(palette.card_bg)
            .stroke(egui::Stroke::new(1.0, palette.card_border))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new("Largest Directories")
                        .small()
                        .strong()
                        .color(palette.text_primary),
                );
                ui.add_space(4.0);
                for dir in report.statistics.largest_directories.iter().take(5) {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(dir.path.display().to_string())
                                    .small()
                                    .monospace(),
                            )
                            .truncate(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new(ByteSize(dir.recursive_bytes).to_string())
                                    .small()
                                    .strong(),
                            );
                        });
                    });
                }
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new("Largest File")
                        .small()
                        .strong()
                        .color(palette.text_primary),
                );
                if let Some(lf) = &report.statistics.largest_file {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(lf.path.display().to_string())
                                    .small()
                                    .monospace(),
                            )
                            .truncate(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new(ByteSize(lf.size_bytes).to_string())
                                    .small()
                                    .strong(),
                            );
                        });
                    });
                } else {
                    ui.label(
                        egui::RichText::new("No regular files indexed")
                            .small()
                            .color(palette.muted_text),
                    );
                }
            });
    };

    if ui.available_width() >= 680.0 {
        ui.columns(2, |cols| {
            render_dist(&mut cols[0]);
            render_largest(&mut cols[1]);
        });
    } else {
        render_dist(ui);
        ui.add_space(8.0);
        render_largest(ui);
    }

    ui.add_space(8.0);

    // Cached Directory Sizes Table
    egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(egui::Stroke::new(1.0, palette.card_border))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("Directory Hierarchy & Sizes")
                        .small()
                        .strong()
                        .color(palette.text_primary),
                );
                ui.separator();
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut state.dir_filter_text)
                            .desired_width(180.0)
                            .hint_text("Filter directory path..."),
                    )
                    .changed()
                {
                    state.dir_table_dirty = true;
                }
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
            });
            ui.add_space(6.0);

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

            egui::ScrollArea::horizontal()
                .id_salt("dir_sizes_hscroll")
                .show(ui, |ui| {
                    egui::Grid::new("dir_sizes_grid")
                        .num_columns(5)
                        .spacing([14.0, 4.0])
                        .striped(true)
                        .show(ui, |ui| {
                            for h in [
                                "Directory",
                                "Total Size",
                                "Direct Size",
                                "Files (Rec / Dir)",
                                "Status",
                            ] {
                                ui.label(
                                    egui::RichText::new(h)
                                        .small()
                                        .strong()
                                        .color(palette.muted_text),
                                );
                            }
                            ui.end_row();

                            for dir in state.dir_table_cached.iter().take(100) {
                                ui.label(
                                    egui::RichText::new(dir.path.display().to_string())
                                        .small()
                                        .monospace(),
                                );
                                ui.label(
                                    egui::RichText::new(ByteSize(dir.recursive_bytes).to_string())
                                        .small(),
                                );
                                ui.label(
                                    egui::RichText::new(ByteSize(dir.direct_bytes).to_string())
                                        .small(),
                                );
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} / {}",
                                        dir.recursive_files, dir.direct_files
                                    ))
                                    .small(),
                                );
                                ui.label(
                                    egui::RichText::new(if dir.is_empty {
                                        "Empty"
                                    } else if dir.is_complete {
                                        "Complete"
                                    } else {
                                        "Partial"
                                    })
                                    .small()
                                    .color(
                                        if dir.is_complete {
                                            palette.muted_text
                                        } else {
                                            palette.warning
                                        },
                                    ),
                                );
                                ui.end_row();
                            }
                        });
                });
        });

    command
}
