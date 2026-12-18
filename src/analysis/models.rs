use std::collections::HashMap;
use std::path::PathBuf;

use crate::analysis::treemap::TreemapTree;
use crate::domain::file_entry::FileEntry;
use crate::domain::scan::ScanSession;

/// Conservative file classification categories based on extension.
///
/// Classification is informational only and never implies safety for deletion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FileCategory {
    Documents,
    Images,
    Videos,
    Audio,
    Archives,
    Applications,
    Development,
    Databases,
    System,
    Other,
}

impl FileCategory {
    pub const ALL: [Self; 10] = [
        Self::Documents,
        Self::Images,
        Self::Videos,
        Self::Audio,
        Self::Archives,
        Self::Applications,
        Self::Development,
        Self::Databases,
        Self::System,
        Self::Other,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Documents => "Documents",
            Self::Images => "Images",
            Self::Videos => "Videos",
            Self::Audio => "Audio",
            Self::Archives => "Archives",
            Self::Applications => "Applications & Executables",
            Self::Development => "Development Files",
            Self::Databases => "Databases",
            Self::System => "System Files",
            Self::Other => "Other",
        }
    }
}

/// Aggregated size and count metrics for an indexed directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryStats {
    pub path: PathBuf,
    pub name: String,
    pub parent_path: Option<PathBuf>,
    pub direct_bytes: u64,
    pub recursive_bytes: u64,
    pub direct_files: u64,
    pub recursive_files: u64,
    pub direct_dirs: u64,
    pub recursive_dirs: u64,
    pub is_empty: bool,
    /// `true` only when the parent scan completed without errors; `false` indicates partial/incomplete data.
    pub is_complete: bool,
}

/// Aggregated storage usage for a single `FileCategory`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoryStat {
    pub category: FileCategory,
    pub file_count: u64,
    pub total_bytes: u64,
}

/// Aggregated storage usage for a file extension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionStat {
    pub extension: String,
    pub file_count: u64,
    pub total_bytes: u64,
}

/// Sort options for directory and analysis listings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AnalysisSortBy {
    #[default]
    TotalBytesDesc,
    DirectBytesDesc,
    FileCountDesc,
    NameAsc,
}

impl AnalysisSortBy {
    pub const ALL: [Self; 4] = [
        Self::TotalBytesDesc,
        Self::DirectBytesDesc,
        Self::FileCountDesc,
        Self::NameAsc,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::TotalBytesDesc => "Total Size (Desc)",
            Self::DirectBytesDesc => "Direct Size (Desc)",
            Self::FileCountDesc => "File Count (Desc)",
            Self::NameAsc => "Name (A-Z)",
        }
    }
}

/// Summary statistics computed from indexed scan entries.
///
/// Note: `total_indexed_bytes` reflects indexed regular files only and is distinct
/// from physical filesystem volume capacity.
#[derive(Debug, Clone)]
pub struct StorageStatistics {
    pub total_files: u64,
    pub total_directories: u64,
    pub total_symlinks: u64,
    pub total_other: u64,
    pub total_indexed_bytes: u64,
    pub average_file_bytes: u64,
    pub largest_file: Option<FileEntry>,
    pub largest_files: Vec<FileEntry>,
    pub largest_directories: Vec<DirectoryStats>,
    pub category_distribution: Vec<CategoryStat>,
    pub extension_distribution: Vec<ExtensionStat>,
    pub hidden_file_count: u64,
    pub hidden_file_bytes: u64,
    pub empty_directory_count: u64,
    pub scan_complete: bool,
    pub scan_error_count: u64,
}

/// Complete read-only analysis output for a single `ScanSession`.
#[derive(Debug, Clone)]
pub struct AnalysisReport {
    pub scan: ScanSession,
    pub directories: HashMap<PathBuf, DirectoryStats>,
    pub statistics: StorageStatistics,
    pub treemap: Option<TreemapTree>,
}
