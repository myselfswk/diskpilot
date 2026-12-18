//! Read-only storage analysis subsystem: directory size aggregation,
//! file-type classification, storage statistics, and treemap data modeling.

pub mod aggregation;
pub mod directory_sizes;
pub mod file_types;
pub mod models;
pub mod statistics;
pub mod treemap;

pub use aggregation::analyze_scan;
pub use directory_sizes::compute_directory_sizes;
pub use file_types::{classify_entry, classify_extension};
pub use models::{
    AnalysisReport, AnalysisSortBy, CategoryStat, DirectoryStats, ExtensionStat, FileCategory,
    StorageStatistics,
};
pub use statistics::{compute_statistics, sort_directories};
pub use treemap::{TreemapNode, TreemapRect, TreemapTree, build_treemap, layout_children};
