use std::collections::HashMap;
use std::path::{Path, PathBuf};

use bytesize::ByteSize;
use eframe::egui;

use crate::analysis::{DirectoryStats, FileCategory, classify_entry};
use crate::config::ExplorerSortColumn;
use crate::core::events::AppCommand;
use crate::core::state::{AppState, ExplorerSortBy, ExplorerTreeIndex, NavSection};
use crate::domain::file_entry::{EntryType, FileEntry};
use crate::ui::icons::paint_entry_icon;
use crate::ui::theme::Palette;

const ROW_HEIGHT: f32 = 24.0;

/// Filter and sort indexed `FileEntry` records into a list of matching indices.
///
/// Preserved for compatibility; delegates to `filter_and_sort_entries_ex`.
pub fn filter_and_sort_entries(
    entries: &[FileEntry],
    current_dir: Option<&Path>,
    search: &str,
    category: Option<FileCategory>,
    min_bytes: Option<u64>,
    max_bytes: Option<u64>,
    sort_by: ExplorerSortBy,
) -> Vec<usize> {
    let (col, asc) = match sort_by {
        ExplorerSortBy::SizeDesc => (ExplorerSortColumn::Size, false),
        ExplorerSortBy::NameAsc => (ExplorerSortColumn::Name, true),
        ExplorerSortBy::ModifiedDesc => (ExplorerSortColumn::Modified, false),
        ExplorerSortBy::TypeAsc => (ExplorerSortColumn::Type, true),
    };
    filter_and_sort_entries_ex(
        entries,
        None,
        current_dir,
        search,
        false,
        category,
        min_bytes,
        max_bytes,
        col,
        asc,
    )
}

/// Filter and sort indexed `FileEntry` records with column, direction, and search scope support.
#[allow(clippy::too_many_arguments)]
pub fn filter_and_sort_entries_ex(
    entries: &[FileEntry],
    directories: Option<&HashMap<PathBuf, DirectoryStats>>,
    current_dir: Option<&Path>,
    search: &str,
    scope_current_dir_only: bool,
    category: Option<FileCategory>,
    min_bytes: Option<u64>,
    max_bytes: Option<u64>,
    sort_column: ExplorerSortColumn,
    ascending: bool,
) -> Vec<usize> {
    let search_lower = search.trim().to_ascii_lowercase();
    let has_search = !search_lower.is_empty();

    let mut indices: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            if (!has_search || scope_current_dir_only)
                && let Some(dir) = current_dir
            {
                if scope_current_dir_only && has_search {
                    if !e.path.starts_with(dir) || e.path == dir {
                        return false;
                    }
                } else if e.path.parent() != Some(dir) {
                    return false;
                }
            }
            if has_search {
                let path_matches = e
                    .path
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .contains(&search_lower);
                if !path_matches {
                    return false;
                }
            }

            if let Some(cat) = category
                && (e.entry_type != EntryType::RegularFile || classify_entry(e) != cat)
            {
                return false;
            }

            if let Some(min_b) = min_bytes
                && e.entry_type == EntryType::RegularFile
                && e.size_bytes < min_b
            {
                return false;
            }
            if let Some(max_b) = max_bytes
                && e.entry_type == EntryType::RegularFile
                && e.size_bytes > max_b
            {
                return false;
            }

            true
        })
        .map(|(i, _)| i)
        .collect();

    let effective_size = |e: &FileEntry| -> u64 {
        if e.entry_type == EntryType::Directory
            && let Some(dirs) = directories
            && let Some(st) = dirs.get(&e.path)
        {
            return st.recursive_bytes;
        }
        e.size_bytes
    };

    indices.sort_by(|&a, &b| {
        let ea = &entries[a];
        let eb = &entries[b];
        let ord = match sort_column {
            ExplorerSortColumn::Name => ea
                .file_name
                .to_ascii_lowercase()
                .cmp(&eb.file_name.to_ascii_lowercase())
                .then_with(|| ea.path.cmp(&eb.path)),
            ExplorerSortColumn::Type => entry_type_label(ea)
                .cmp(entry_type_label(eb))
                .then_with(|| ea.extension.cmp(&eb.extension))
                .then_with(|| {
                    ea.file_name
                        .to_ascii_lowercase()
                        .cmp(&eb.file_name.to_ascii_lowercase())
                }),
            ExplorerSortColumn::Size => {
                effective_size(ea).cmp(&effective_size(eb)).then_with(|| {
                    ea.file_name
                        .to_ascii_lowercase()
                        .cmp(&eb.file_name.to_ascii_lowercase())
                })
            }
            ExplorerSortColumn::Modified => ea
                .modified_at
                .cmp(&eb.modified_at)
                .then_with(|| effective_size(ea).cmp(&effective_size(eb))),
            ExplorerSortColumn::Created => ea
                .created_at
                .cmp(&eb.created_at)
                .then_with(|| effective_size(ea).cmp(&effective_size(eb))),
            ExplorerSortColumn::Location => {
                ea.path.parent().cmp(&eb.path.parent()).then_with(|| {
                    ea.file_name
                        .to_ascii_lowercase()
                        .cmp(&eb.file_name.to_ascii_lowercase())
                })
            }
        };
        if ascending { ord } else { ord.reverse() }
    });

    indices
}

/// Apply single-click, Ctrl+click toggle, or Shift+click range selection to Explorer state.
pub fn apply_row_selection(
    state: &mut AppState,
    row_pos: usize,
    ctrl_held: bool,
    shift_held: bool,
) {
    let Some(&entry_idx) = state.explorer_cached_indices.get(row_pos) else {
        return;
    };
    let Some(entry_path) = state.indexed_entries.get(entry_idx).map(|e| e.path.clone()) else {
        return;
    };

    if shift_held && let Some(anchor) = state.explorer_selection_anchor {
        let lo = anchor.min(row_pos);
        let hi = anchor.max(row_pos);
        if !ctrl_held {
            state.explorer_selected_paths.clear();
        }
        for pos in lo..=hi {
            if let Some(&idx) = state.explorer_cached_indices.get(pos)
                && let Some(e) = state.indexed_entries.get(idx)
            {
                state.explorer_selected_paths.insert(e.path.clone());
            }
        }
        state.explorer_selected_entry = Some(entry_idx);
        state.explorer_focused_row = Some(row_pos);
        return;
    }

    if ctrl_held {
        if !state.explorer_selected_paths.remove(&entry_path) {
            state.explorer_selected_paths.insert(entry_path);
            state.explorer_selected_entry = Some(entry_idx);
        } else if state.explorer_selected_entry == Some(entry_idx) {
            state.explorer_selected_entry = None;
        }
        state.explorer_selection_anchor = Some(row_pos);
        state.explorer_focused_row = Some(row_pos);
        return;
    }

    state.explorer_selected_paths.clear();
    state.explorer_selected_paths.insert(entry_path);
    state.explorer_selected_entry = Some(entry_idx);
    state.explorer_selection_anchor = Some(row_pos);
    state.explorer_focused_row = Some(row_pos);
}

/// Handle Up/Down/Enter/Escape keyboard navigation in the Explorer file table.
pub fn handle_explorer_key(state: &mut AppState, key: egui::Key) -> Option<AppCommand> {
    let total = state.explorer_cached_indices.len();
    match key {
        egui::Key::ArrowDown if total > 0 => {
            let next = state
                .explorer_focused_row
                .map(|r| (r + 1).min(total - 1))
                .unwrap_or(0);
            apply_row_selection(state, next, false, false);
            state.explorer_pending_scroll_to_row = Some(next);
            None
        }
        egui::Key::ArrowUp if total > 0 => {
            let prev = state
                .explorer_focused_row
                .map(|r| r.saturating_sub(1))
                .unwrap_or(0);
            apply_row_selection(state, prev, false, false);
            state.explorer_pending_scroll_to_row = Some(prev);
            None
        }
        egui::Key::Enter => {
            if let Some(sel_idx) = state.explorer_selected_entry
                && let Some(entry) = state.indexed_entries.get(sel_idx)
                && entry.entry_type == EntryType::Directory
            {
                return Some(AppCommand::ExplorerNavigateTo(entry.path.clone()));
            }
            None
        }
        egui::Key::Escape => {
            state.explorer_selected_entry = None;
            state.explorer_selected_paths.clear();
            state.explorer_selection_anchor = None;
            None
        }
        _ => None,
    }
}

/// Render the three-pane indexed File Explorer view.
pub fn render_file_explorer(
    ui: &mut egui::Ui,
    state: &mut AppState,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;

    let Some(report) = state.analysis_report.clone() else {
        crate::ui::components::card_with_border(ui, palette, palette.card_border, |ui| {
            ui.label(egui::RichText::new("No Indexed Scan Loaded").strong());
            ui.label(
                egui::RichText::new(
                    "Run or select a scan in Scanner & Treemap to browse indexed files and directories.",
                )
                .color(palette.muted_text),
            );
            ui.add_space(6.0);
            if ui.button("Go to Scanner & Treemap").clicked() {
                command = Some(AppCommand::Navigate(NavSection::DiskAnalyzer));
            }
        });
        return command;
    };

    if state.explorer_current_dir.is_none() {
        state.explorer_current_dir = Some(report.scan.root_path.clone());
        state
            .explorer_tree_expanded
            .insert(report.scan.root_path.clone());
        state.explorer_cache_dirty = true;
    }

    if state.explorer_tree_dirty || state.explorer_tree_index.is_none() {
        state.explorer_tree_index = Some(ExplorerTreeIndex::build(
            report.scan.root_path.clone(),
            &state.indexed_entries,
        ));
        state
            .explorer_tree_expanded
            .insert(report.scan.root_path.clone());
        state.explorer_tree_dirty = false;
    }

    if !report.statistics.scan_complete {
        egui::Frame::new()
            .fill(palette.card_bg)
            .stroke(egui::Stroke::new(1.0, palette.warning))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "Indexed Snapshot Incomplete (status: {}, {} error(s)) — results reflect last scan, not live filesystem.",
                        report.scan.status, report.statistics.scan_error_count
                    ))
                    .small()
                    .color(palette.warning),
                );
            });
        ui.add_space(6.0);
    }

    // Compact Filter & View Bar
    render_filter_bar(ui, state, palette);
    ui.add_space(6.0);

    // Recompute filtered/sorted indices only when dirty
    if state.explorer_cache_dirty {
        let min_b = state
            .explorer_min_size_kb
            .trim()
            .parse::<u64>()
            .ok()
            .map(|k| k.saturating_mul(1024));
        let max_b = state
            .explorer_max_size_kb
            .trim()
            .parse::<u64>()
            .ok()
            .map(|k| k.saturating_mul(1024));
        state.explorer_cached_indices = filter_and_sort_entries_ex(
            &state.indexed_entries,
            Some(&report.directories),
            state.explorer_current_dir.as_deref(),
            &state.explorer_search,
            state.explorer_scope_current_dir_only,
            state.explorer_category_filter,
            min_b,
            max_b,
            state.config.workspace.explorer_sort_column,
            state.config.workspace.explorer_sort_ascending,
        );
        state.explorer_cache_dirty = false;
    }

    // Handle keyboard navigation inside table when no text field is focused
    if !ui.ctx().egui_wants_keyboard_input() {
        let pressed = ui.ctx().input(|i| {
            [
                egui::Key::ArrowDown,
                egui::Key::ArrowUp,
                egui::Key::Enter,
                egui::Key::Escape,
            ]
            .into_iter()
            .find(|&k| i.key_pressed(k))
        });
        if let Some(k) = pressed
            && let Some(cmd) = handle_explorer_key(state, k)
        {
            command = Some(cmd);
        }
    }

    // Two-column split inside main workspace: [Folder Tree | Splitter | Virtualized File Table]
    // (Right-hand Details Inspector lives in the shared shell Panel::right)
    let avail_w = ui.available_width();
    let avail_h = ui.available_height().clamp(320.0, 860.0);
    let show_tree = state.config.workspace.show_explorer_tree && avail_w >= 520.0;

    ui.horizontal_top(|ui| {
        if show_tree {
            let max_tree = (avail_w - 340.0).clamp(150.0, 360.0);
            let tree_w = state
                .config
                .workspace
                .explorer_tree_width
                .clamp(150.0, max_tree);

            ui.allocate_ui(egui::vec2(tree_w, avail_h), |ui| {
                ui.vertical(|ui| {
                    egui::Frame::new()
                        .fill(palette.card_bg)
                        .stroke(egui::Stroke::new(1.0, palette.card_border))
                        .corner_radius(4.0)
                        .inner_margin(egui::Margin::same(6))
                        .show(ui, |ui| {
                            ui.set_min_height((avail_h - 14.0).max(160.0));
                            ui.set_max_height((avail_h - 14.0).max(160.0));
                            if let Some(cmd) = render_folder_tree(ui, state, &report, palette) {
                                command = Some(cmd);
                            }
                        });
                });
            });

            // Vertical drag splitter
            let (splitter_rect, splitter_resp) =
                ui.allocate_exact_size(egui::vec2(6.0, avail_h), egui::Sense::drag());
            let splitter_color = if splitter_resp.hovered() || splitter_resp.dragged() {
                palette.accent
            } else {
                palette.card_border
            };
            ui.painter().line_segment(
                [splitter_rect.center_top(), splitter_rect.center_bottom()],
                egui::Stroke::new(1.0, splitter_color),
            );
            if splitter_resp.hovered() || splitter_resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if splitter_resp.dragged() {
                state.config.workspace.explorer_tree_width =
                    (state.config.workspace.explorer_tree_width + splitter_resp.drag_delta().x)
                        .clamp(150.0, max_tree);
            }
        }

        // Center File Table
        let table_w = ui.available_width().max(260.0);
        ui.allocate_ui(egui::vec2(table_w, avail_h), |ui| {
            ui.vertical(|ui| {
                egui::Frame::new()
                    .fill(palette.card_bg)
                    .stroke(egui::Stroke::new(1.0, palette.card_border))
                    .corner_radius(4.0)
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_min_height((avail_h - 14.0).max(160.0));
                        ui.set_max_height((avail_h - 14.0).max(160.0));
                        if let Some(cmd) = render_file_table(ui, state, &report, palette) {
                            command = Some(cmd);
                        }
                    });
            });
        });
    });

    command
}

fn render_filter_bar(ui: &mut egui::Ui, state: &mut AppState, palette: &Palette) {
    egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(egui::Stroke::new(1.0, palette.card_border))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new("Filter:").small().color(palette.muted_text));
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut state.explorer_search)
                            .desired_width(170.0)
                            .hint_text("Search paths or names..."),
                    )
                    .changed()
                {
                    state.explorer_page = 0;
                    state.explorer_cache_dirty = true;
                }

                let scope_label = if state.explorer_scope_current_dir_only {
                    "Scope: Folder"
                } else {
                    "Scope: Scan"
                };
                if ui
                    .small_button(scope_label)
                    .on_hover_text("Toggle whether search filters current folder subtree or entire indexed scan")
                    .clicked()
                {
                    state.explorer_scope_current_dir_only = !state.explorer_scope_current_dir_only;
                    state.explorer_cache_dirty = true;
                }

                let cat_label = state
                    .explorer_category_filter
                    .map(|c| c.label())
                    .unwrap_or("All Types");
                egui::ComboBox::from_id_salt("explorer_cat_filter")
                    .selected_text(cat_label)
                    .width(120.0)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(state.explorer_category_filter.is_none(), "All Types")
                            .clicked()
                        {
                            state.explorer_category_filter = None;
                            state.explorer_cache_dirty = true;
                        }
                        for cat in FileCategory::ALL {
                            if ui
                                .selectable_label(
                                    state.explorer_category_filter == Some(cat),
                                    cat.label(),
                                )
                                .clicked()
                            {
                                state.explorer_category_filter = Some(cat);
                                state.explorer_cache_dirty = true;
                            }
                        }
                    });

                ui.label(egui::RichText::new("Min KiB:").small().color(palette.muted_text));
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut state.explorer_min_size_kb)
                            .desired_width(50.0),
                    )
                    .changed()
                {
                    state.explorer_cache_dirty = true;
                }

                ui.label(egui::RichText::new("Max KiB:").small().color(palette.muted_text));
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut state.explorer_max_size_kb)
                            .desired_width(50.0),
                    )
                    .changed()
                {
                    state.explorer_cache_dirty = true;
                }

                let has_filters = !state.explorer_search.is_empty()
                    || state.explorer_category_filter.is_some()
                    || !state.explorer_min_size_kb.is_empty()
                    || !state.explorer_max_size_kb.is_empty();
                if has_filters && ui.small_button("Clear").clicked() {
                    state.explorer_search.clear();
                    state.explorer_category_filter = None;
                    state.explorer_min_size_kb.clear();
                    state.explorer_max_size_kb.clear();
                    state.explorer_cache_dirty = true;
                }

                ui.separator();
                let sel_count = state.explorer_selected_paths.len();
                let total = state.explorer_cached_indices.len();
                let summary = if sel_count > 0 {
                    format!("{total} items • {sel_count} selected")
                } else {
                    format!("{total} items")
                };
                ui.label(egui::RichText::new(summary).small().color(palette.muted_text));
            });
        });
}

fn render_folder_tree(
    ui: &mut egui::Ui,
    state: &mut AppState,
    report: &crate::analysis::AnalysisReport,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;

    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("Folders")
                .small()
                .strong()
                .color(palette.text_primary),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                egui::RichText::new(format!("{} dirs", report.directories.len()))
                    .small()
                    .color(palette.muted_text),
            );
        });
    });
    ui.add_space(4.0);
    ui.add(
        egui::TextEdit::singleline(&mut state.explorer_tree_filter)
            .desired_width(ui.available_width())
            .hint_text("Filter folder names..."),
    );
    ui.add_space(4.0);

    let Some(tree_index) = state.explorer_tree_index.clone() else {
        ui.label(
            egui::RichText::new("Building folder tree...")
                .small()
                .color(palette.muted_text),
        );
        return None;
    };

    let filter_lower = state.explorer_tree_filter.trim().to_ascii_lowercase();
    let cur_dir = state.explorer_current_dir.clone();

    egui::ScrollArea::vertical()
        .id_salt("explorer_tree_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let root = tree_index.root.clone();
            render_tree_node(
                ui,
                state,
                &tree_index,
                &root,
                0,
                &filter_lower,
                cur_dir.as_deref(),
                palette,
                &mut command,
            );
        });

    command
}

#[allow(clippy::too_many_arguments)]
fn render_tree_node(
    ui: &mut egui::Ui,
    state: &mut AppState,
    tree: &ExplorerTreeIndex,
    path: &Path,
    depth: usize,
    filter_lower: &str,
    cur_dir: Option<&Path>,
    palette: &Palette,
    command: &mut Option<AppCommand>,
) {
    let children = tree.children_by_parent.get(path);
    let has_children = children.is_some_and(|c| !c.is_empty());
    let is_expanded = state.explorer_tree_expanded.contains(path) || !filter_lower.is_empty();
    let is_current = cur_dir == Some(path);

    let display_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| path.display().to_string());

    let matches_filter =
        filter_lower.is_empty() || display_name.to_ascii_lowercase().contains(filter_lower);

    if matches_filter || depth == 0 {
        let indent = (depth as f32 * 12.0).min(120.0);
        let row_resp = ui.horizontal(|ui| {
            ui.add_space(indent);
            if has_children {
                let arrow = if is_expanded { "▾" } else { "▸" };
                if ui
                    .add(egui::Button::new(egui::RichText::new(arrow).small()).frame(false))
                    .clicked()
                {
                    if state.explorer_tree_expanded.contains(path) {
                        state.explorer_tree_expanded.remove(path);
                    } else {
                        state.explorer_tree_expanded.insert(path.to_path_buf());
                    }
                }
            } else {
                ui.add_space(14.0);
            }

            let (icon_rect, _) =
                ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
            let icon_color = if is_current {
                palette.accent
            } else {
                palette.muted_text
            };
            paint_entry_icon(ui.painter(), icon_rect, EntryType::Directory, icon_color);

            ui.selectable_label(is_current, egui::RichText::new(&display_name).small())
                .on_hover_text(path.display().to_string())
        });

        let label_resp = row_resp.inner;
        if label_resp.clicked() {
            *command = Some(AppCommand::ExplorerNavigateTo(path.to_path_buf()));
        }
        label_resp.context_menu(|ui| {
            if ui.button("Open Folder").clicked() {
                *command = Some(AppCommand::ExplorerNavigateTo(path.to_path_buf()));
                ui.close();
            }
            if ui.button("Copy Path").clicked() {
                ui.ctx().copy_text(path.display().to_string());
                ui.close();
            }
            if ui.button("Reveal in File Manager").clicked() {
                *command = Some(AppCommand::RevealInFileManager(path.to_path_buf()));
                ui.close();
            }
        });
    }

    if is_expanded && let Some(child_indices) = children {
        for &idx in child_indices {
            let Some(child_path) = state.indexed_entries.get(idx).map(|e| e.path.clone()) else {
                continue;
            };
            render_tree_node(
                ui,
                state,
                tree,
                &child_path,
                depth + 1,
                filter_lower,
                cur_dir,
                palette,
                command,
            );
        }
    }
}

fn render_file_table(
    ui: &mut egui::Ui,
    state: &mut AppState,
    report: &crate::analysis::AnalysisReport,
    palette: &Palette,
) -> Option<AppCommand> {
    let mut command = None;
    let total_matches = state.explorer_cached_indices.len();
    let avail_w = ui.available_width();
    let show_location = !state.explorer_search.trim().is_empty() || avail_w >= 760.0;
    let show_created = avail_w >= 620.0;

    // Column widths
    let size_w = 82.0;
    let type_w = 96.0;
    let mod_w = 118.0;
    let created_w = if show_created { 118.0 } else { 0.0 };
    let loc_w = if show_location { 160.0 } else { 0.0 };
    let fixed_w = size_w + type_w + mod_w + created_w + loc_w + 24.0;
    let name_w = (avail_w - fixed_w).max(150.0);

    // Sortable Column Headers
    let sort_col = state.config.workspace.explorer_sort_column;
    let sort_asc = state.config.workspace.explorer_sort_ascending;

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if sort_header_btn(
            ui,
            "Name",
            ExplorerSortColumn::Name,
            sort_col,
            sort_asc,
            name_w,
            palette,
        )
        .clicked()
        {
            command = Some(AppCommand::ExplorerSetSort(ExplorerSortColumn::Name));
        }
        if sort_header_btn(
            ui,
            "Type",
            ExplorerSortColumn::Type,
            sort_col,
            sort_asc,
            type_w,
            palette,
        )
        .clicked()
        {
            command = Some(AppCommand::ExplorerSetSort(ExplorerSortColumn::Type));
        }
        if sort_header_btn(
            ui,
            "Size",
            ExplorerSortColumn::Size,
            sort_col,
            sort_asc,
            size_w,
            palette,
        )
        .clicked()
        {
            command = Some(AppCommand::ExplorerSetSort(ExplorerSortColumn::Size));
        }
        if sort_header_btn(
            ui,
            "Modified",
            ExplorerSortColumn::Modified,
            sort_col,
            sort_asc,
            mod_w,
            palette,
        )
        .clicked()
        {
            command = Some(AppCommand::ExplorerSetSort(ExplorerSortColumn::Modified));
        }
        if show_created
            && sort_header_btn(
                ui,
                "Created",
                ExplorerSortColumn::Created,
                sort_col,
                sort_asc,
                created_w,
                palette,
            )
            .clicked()
        {
            command = Some(AppCommand::ExplorerSetSort(ExplorerSortColumn::Created));
        }
        if show_location
            && sort_header_btn(
                ui,
                "Location",
                ExplorerSortColumn::Location,
                sort_col,
                sort_asc,
                loc_w,
                palette,
            )
            .clicked()
        {
            command = Some(AppCommand::ExplorerSetSort(ExplorerSortColumn::Location));
        }
    });
    ui.separator();

    if total_matches == 0 {
        ui.add_space(16.0);
        ui.vertical_centered(|ui| {
            ui.label(
                egui::RichText::new("No indexed entries match the current directory or filters.")
                    .color(palette.muted_text),
            );
        });
        return command;
    }

    // Virtualized row rendering
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt("explorer_table_vscroll")
        .auto_shrink([false, false]);

    if let Some(target_row) = state.explorer_pending_scroll_to_row.take() {
        let offset_y = (target_row as f32) * ROW_HEIGHT;
        scroll = scroll.vertical_scroll_offset(offset_y);
    }

    scroll.show_rows(ui, ROW_HEIGHT, total_matches, |ui, row_range| {
        for row_pos in row_range {
            let idx = state.explorer_cached_indices[row_pos];
            let entry = state.indexed_entries[idx].clone();
            let is_selected = state.explorer_selected_paths.contains(&entry.path);

            let (row_rect, row_resp) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), ROW_HEIGHT),
                egui::Sense::click(),
            );

            if is_selected {
                ui.painter()
                    .rect_filled(row_rect, 2.0, palette.accent.gamma_multiply(0.22));
            } else if row_resp.hovered() {
                ui.painter()
                    .rect_filled(row_rect, 2.0, palette.text_primary.gamma_multiply(0.06));
            } else if row_pos % 2 == 1 {
                ui.painter()
                    .rect_filled(row_rect, 0.0, palette.text_primary.gamma_multiply(0.02));
            }

            // Paint row cells inside `row_rect` at exact header column offsets
            let col_gap = 6.0;
            let mut x = row_rect.left();
            let mut place_cell = |w: f32, draw: &mut dyn FnMut(&mut egui::Ui)| {
                let rect = egui::Rect::from_min_size(
                    egui::pos2(x, row_rect.top()),
                    egui::vec2(w, ROW_HEIGHT),
                );
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(rect)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                child.set_clip_rect(rect.intersect(ui.clip_rect()));
                draw(&mut child);
                x += w + col_gap;
            };

            place_cell(name_w, &mut |ui| {
                let (icon_r, _) =
                    ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                let icon_col = match entry.entry_type {
                    EntryType::Directory => palette.accent,
                    EntryType::SymbolicLink => palette.warning,
                    _ => palette.muted_text,
                };
                paint_entry_icon(ui.painter(), icon_r, entry.entry_type, icon_col);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&entry.file_name)
                            .small()
                            .color(palette.text_primary),
                    )
                    .truncate(),
                );
            });

            place_cell(type_w, &mut |ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(entry_type_label(&entry))
                            .small()
                            .color(palette.muted_text),
                    )
                    .truncate(),
                );
            });

            let size_text = if entry.entry_type == EntryType::Directory {
                report
                    .directories
                    .get(&entry.path)
                    .map(|d| ByteSize(d.recursive_bytes).to_string())
                    .unwrap_or_else(|| "—".to_owned())
            } else {
                ByteSize(entry.size_bytes).to_string()
            };
            place_cell(size_w, &mut |ui| {
                ui.label(egui::RichText::new(&size_text).small());
            });

            let mod_text = entry
                .modified_at
                .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
                .unwrap_or_else(|| "—".to_owned());
            place_cell(mod_w, &mut |ui| {
                ui.label(
                    egui::RichText::new(&mod_text)
                        .small()
                        .color(palette.muted_text),
                );
            });

            if show_created {
                let cre_text = entry
                    .created_at
                    .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
                    .unwrap_or_else(|| "—".to_owned());
                place_cell(created_w, &mut |ui| {
                    ui.label(
                        egui::RichText::new(&cre_text)
                            .small()
                            .color(palette.muted_text),
                    );
                });
            }

            if show_location {
                let loc = entry
                    .path
                    .parent()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                place_cell(loc_w, &mut |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&loc)
                                .small()
                                .monospace()
                                .color(palette.muted_text),
                        )
                        .truncate(),
                    );
                });
            }

            if row_resp.double_clicked() && entry.entry_type == EntryType::Directory {
                command = Some(AppCommand::ExplorerNavigateTo(entry.path.clone()));
            } else if row_resp.clicked() {
                let (ctrl, shift) = ui
                    .ctx()
                    .input(|i| (i.modifiers.ctrl || i.modifiers.mac_cmd, i.modifiers.shift));
                apply_row_selection(state, row_pos, ctrl, shift);
            }

            let hover_path = entry.path.display().to_string();
            row_resp.clone().on_hover_text(hover_path);

            row_resp.context_menu(|ui| {
                let multi_sel = state.explorer_selected_paths.len() > 1
                    && state.explorer_selected_paths.contains(&entry.path);
                if multi_sel {
                    let count = state.explorer_selected_paths.len();
                    ui.label(
                        egui::RichText::new(format!("{count} items selected"))
                            .small()
                            .strong(),
                    );
                    ui.separator();
                    if ui.button("Copy Selected Paths").clicked() {
                        let mut paths: Vec<String> = state
                            .explorer_selected_paths
                            .iter()
                            .map(|p| p.display().to_string())
                            .collect();
                        paths.sort();
                        ui.ctx().copy_text(paths.join("\n"));
                        ui.close();
                    }
                    let eligible_files: Vec<PathBuf> = state
                        .indexed_entries
                        .iter()
                        .filter(|e| {
                            e.entry_type == EntryType::RegularFile
                                && state.explorer_selected_paths.contains(&e.path)
                        })
                        .map(|e| e.path.clone())
                        .collect();
                    if !eligible_files.is_empty()
                        && ui
                            .button(format!(
                                "Review {} File(s) in Cleanup",
                                eligible_files.len()
                            ))
                            .clicked()
                    {
                        command = Some(AppCommand::QueueCleanupPaths(eligible_files));
                        ui.close();
                    }
                    if ui.button("Clear Selection").clicked() {
                        state.explorer_selected_entry = None;
                        state.explorer_selected_paths.clear();
                        state.explorer_selection_anchor = None;
                        ui.close();
                    }
                } else {
                    if entry.entry_type == EntryType::Directory
                        && ui.button("Open Folder").clicked()
                    {
                        command = Some(AppCommand::ExplorerNavigateTo(entry.path.clone()));
                        ui.close();
                    }
                    if ui.button("Copy Path").clicked() {
                        ui.ctx().copy_text(entry.path.display().to_string());
                        ui.close();
                    }
                    if ui.button("Copy Filename").clicked() {
                        ui.ctx().copy_text(entry.file_name.clone());
                        ui.close();
                    }
                    if ui.button("Reveal in File Manager").clicked() {
                        command = Some(AppCommand::RevealInFileManager(entry.path.clone()));
                        ui.close();
                    }
                    if ui.button("Inspect Details").clicked() {
                        apply_row_selection(state, row_pos, false, false);
                        if !state.config.workspace.show_inspector {
                            command = Some(AppCommand::ToggleInspector);
                        }
                        ui.close();
                    }
                    if entry.entry_type == EntryType::RegularFile {
                        ui.separator();
                        let queued = state.cleanup_selected_paths.contains(&entry.path);
                        let label = if queued {
                            "Remove from Cleanup Review"
                        } else {
                            "Review in Cleanup"
                        };
                        if ui.button(label).clicked() {
                            command = Some(AppCommand::ToggleCleanupSelection(entry.path.clone()));
                            ui.close();
                        }
                    }
                }
            });
        }
    });

    command
}

fn sort_header_btn(
    ui: &mut egui::Ui,
    label: &str,
    col: ExplorerSortColumn,
    active_col: ExplorerSortColumn,
    ascending: bool,
    width: f32,
    palette: &Palette,
) -> egui::Response {
    let text = if col == active_col {
        let arrow = if ascending { "▲" } else { "▼" };
        format!("{label} {arrow}")
    } else {
        label.to_owned()
    };
    let color = if col == active_col {
        palette.accent
    } else {
        palette.muted_text
    };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 20.0), egui::Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, 2.0, palette.text_primary.gamma_multiply(0.06));
    }
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    child.label(egui::RichText::new(text).small().strong().color(color));
    resp
}

fn entry_type_label(entry: &FileEntry) -> &'static str {
    match entry.entry_type {
        EntryType::Directory => "Folder",
        EntryType::SymbolicLink => "Symlink",
        EntryType::Other => "Other",
        EntryType::RegularFile => classify_entry(entry).label(),
    }
}
