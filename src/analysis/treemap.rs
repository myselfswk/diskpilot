use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::analysis::models::DirectoryStats;
use crate::domain::file_entry::{EntryType, FileEntry};

/// A single node inside an arena-backed hierarchical treemap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreemapNode {
    pub id: usize,
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub total_bytes: u64,
    pub direct_bytes: u64,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub file_count: u64,
}

/// Arena-backed treemap hierarchy derived from actual indexed scan metadata.
#[derive(Debug, Clone)]
pub struct TreemapTree {
    pub nodes: Vec<TreemapNode>,
    pub root: usize,
}

impl TreemapTree {
    /// Return the root node.
    pub fn root_node(&self) -> &TreemapNode {
        &self.nodes[self.root]
    }

    /// Return a node by its stable arena ID.
    pub fn get(&self, id: usize) -> Option<&TreemapNode> {
        self.nodes.get(id)
    }

    /// Return non-zero-size child IDs for visual area layout, preserving deterministic order.
    pub fn visual_children(&self, node_id: usize) -> Vec<usize> {
        self.nodes
            .get(node_id)
            .map(|node| {
                node.children
                    .iter()
                    .copied()
                    .filter(|&cid| self.nodes[cid].total_bytes > 0)
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// Build an arena-backed `TreemapTree` from indexed directory stats and file entries.
///
/// Children are ordered deterministically by `(total_bytes DESC, name ASC)`.
/// Zero-size entries are preserved in the tree with `total_bytes == 0` and excluded
/// only from visual area calculations via `TreemapTree::visual_children` / `layout_treemap`.
pub fn build_treemap(
    root_path: &Path,
    dir_stats: &HashMap<PathBuf, DirectoryStats>,
    entries: &[FileEntry],
) -> Option<TreemapTree> {
    let root_stats = dir_stats.get(root_path)?;
    let mut nodes: Vec<TreemapNode> = Vec::with_capacity(dir_stats.len() + entries.len());
    let mut path_to_id: HashMap<PathBuf, usize> = HashMap::with_capacity(dir_stats.len());

    // Sort directories by depth ascending so parents are allocated before children.
    let mut dir_list: Vec<&DirectoryStats> = dir_stats.values().collect();
    dir_list.sort_by(|a, b| {
        a.path
            .components()
            .count()
            .cmp(&b.path.components().count())
            .then_with(|| a.path.cmp(&b.path))
    });

    // Allocate root first at index 0.
    let root_id = 0usize;
    nodes.push(TreemapNode {
        id: root_id,
        path: root_stats.path.clone(),
        name: root_stats.name.clone(),
        is_dir: true,
        total_bytes: root_stats.recursive_bytes,
        direct_bytes: root_stats.direct_bytes,
        parent: None,
        children: Vec::new(),
        file_count: root_stats.recursive_files,
    });
    path_to_id.insert(root_stats.path.clone(), root_id);

    for dir in dir_list {
        if dir.path == root_path {
            continue;
        }
        let parent_id = dir
            .parent_path
            .as_ref()
            .and_then(|p| path_to_id.get(p).copied());
        let id = nodes.len();
        nodes.push(TreemapNode {
            id,
            path: dir.path.clone(),
            name: dir.name.clone(),
            is_dir: true,
            total_bytes: dir.recursive_bytes,
            direct_bytes: dir.direct_bytes,
            parent: parent_id,
            children: Vec::new(),
            file_count: dir.recursive_files,
        });
        path_to_id.insert(dir.path.clone(), id);
        if let Some(pid) = parent_id {
            nodes[pid].children.push(id);
        }
    }

    // Attach regular files to their parent directory node.
    for entry in entries {
        if entry.entry_type != EntryType::RegularFile {
            continue;
        }
        let Some(parent_path) = entry.path.parent() else {
            continue;
        };
        let Some(&pid) = path_to_id.get(parent_path) else {
            continue;
        };
        let id = nodes.len();
        nodes.push(TreemapNode {
            id,
            path: entry.path.clone(),
            name: entry.file_name.clone(),
            is_dir: false,
            total_bytes: entry.size_bytes,
            direct_bytes: entry.size_bytes,
            parent: Some(pid),
            children: Vec::new(),
            file_count: 1,
        });
        nodes[pid].children.push(id);
    }

    // Deterministic child ordering: largest first, then name ascending.
    for i in 0..nodes.len() {
        let mut children = std::mem::take(&mut nodes[i].children);
        children.sort_by(|&a, &b| {
            nodes[b]
                .total_bytes
                .cmp(&nodes[a].total_bytes)
                .then_with(|| nodes[a].name.cmp(&nodes[b].name))
                .then_with(|| nodes[a].path.cmp(&nodes[b].path))
        });
        nodes[i].children = children;
    }

    Some(TreemapTree {
        nodes,
        root: root_id,
    })
}

/// A positioned rectangle `[x, y, width, height]` for a `TreemapNode`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TreemapRect {
    pub node_id: usize,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Compute a slice-and-dice / strip treemap layout for the non-zero children of `node_id`
/// inside `[x, y, width, height]`.
///
/// Zero-size children are excluded from visual area calculations.
pub fn layout_children(
    tree: &TreemapTree,
    node_id: usize,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) -> Vec<TreemapRect> {
    if width <= 0.0 || height <= 0.0 {
        return Vec::new();
    }

    let child_ids = tree.visual_children(node_id);
    if child_ids.is_empty() {
        return Vec::new();
    }

    let total: u64 = child_ids.iter().map(|&id| tree.nodes[id].total_bytes).sum();
    if total == 0 {
        return Vec::new();
    }

    let mut rects = Vec::with_capacity(child_ids.len());
    layout_recursive(tree, &child_ids, total, x, y, width, height, &mut rects);
    rects
}

#[allow(clippy::too_many_arguments)]
fn layout_recursive(
    tree: &TreemapTree,
    ids: &[usize],
    total: u64,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    out: &mut Vec<TreemapRect>,
) {
    if ids.is_empty() || total == 0 || w <= 0.0 || h <= 0.0 {
        return;
    }
    if ids.len() == 1 {
        out.push(TreemapRect {
            node_id: ids[0],
            x,
            y,
            width: w,
            height: h,
        });
        return;
    }

    // Binary split balanced by byte weight for readable aspect ratios.
    let half = total / 2;
    let mut acc = 0u64;
    let mut split = 1usize;
    for (idx, &id) in ids.iter().enumerate() {
        acc = acc.saturating_add(tree.nodes[id].total_bytes);
        if acc >= half && idx + 1 < ids.len() {
            split = idx + 1;
            break;
        }
    }

    let left_ids = &ids[..split];
    let right_ids = &ids[split..];
    let left_sum: u64 = left_ids.iter().map(|&id| tree.nodes[id].total_bytes).sum();
    let right_sum = total.saturating_sub(left_sum);
    let ratio = (left_sum as f64 / total as f64) as f32;

    if w >= h {
        let left_w = w * ratio;
        layout_recursive(tree, left_ids, left_sum, x, y, left_w, h, out);
        layout_recursive(
            tree,
            right_ids,
            right_sum,
            x + left_w,
            y,
            (w - left_w).max(0.0),
            h,
            out,
        );
    } else {
        let top_h = h * ratio;
        layout_recursive(tree, left_ids, left_sum, x, y, w, top_h, out);
        layout_recursive(
            tree,
            right_ids,
            right_sum,
            x,
            y + top_h,
            w,
            (h - top_h).max(0.0),
            out,
        );
    }
}
