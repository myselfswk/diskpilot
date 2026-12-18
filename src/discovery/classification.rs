use std::path::PathBuf;

/// Confidence level for conservative temporary-file classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TempConfidence {
    Strong,
    Possible,
    UserDefined,
}

impl TempConfidence {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Strong => "Strong indicator",
            Self::Possible => "Possible temporary",
            Self::UserDefined => "User-defined rule",
        }
    }
}

/// Configuration thresholds for read-only file discovery.
#[derive(Debug, Clone)]
pub struct DiscoveryConfig {
    /// Minimum size in bytes for Large Files discovery (default: 50 MiB).
    pub large_file_min_bytes: u64,
    /// Minimum age in days for Old Files discovery (default: 180 days).
    pub old_file_min_age_days: u64,
    /// Optional user-defined filename/pattern rules for temporary files.
    pub custom_temp_patterns: Vec<String>,
    /// Maximum number of items returned per discovery category.
    pub max_results: usize,
    /// Optional extension filter (lowercase, without leading dot) for Large/Old files.
    pub extension_filter: Option<String>,
    /// Optional directory prefix filter for Large/Old files.
    pub directory_filter: Option<PathBuf>,
}

impl Default for DiscoveryConfig {
    fn default() -> Self {
        Self {
            large_file_min_bytes: 50 * 1024 * 1024,
            old_file_min_age_days: 180,
            custom_temp_patterns: Vec::new(),
            max_results: 500,
            extension_filter: None,
            directory_filter: None,
        }
    }
}
