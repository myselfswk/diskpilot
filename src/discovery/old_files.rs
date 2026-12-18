use std::path::PathBuf;

use chrono::{DateTime, Utc};

use crate::domain::file_entry::{EntryType, FileEntry};

/// Standard age presets in days.
pub const AGE_PRESETS_DAYS: [u64; 4] = [30, 90, 180, 365];

/// A regular file exceeding the configured UTC modification-age threshold.
#[derive(Debug, Clone)]
pub struct OldFileFinding {
    pub entry: FileEntry,
    pub modified_at: DateTime<Utc>,
    pub age_days: i64,
    pub calculation_basis: &'static str,
}

/// Result of old-file discovery, explicitly tracking files with missing timestamps.
#[derive(Debug, Clone)]
pub struct OldFilesReport {
    pub findings: Vec<OldFileFinding>,
    pub missing_timestamp_count: u64,
    pub reference_time: DateTime<Utc>,
}

/// Identify regular files whose UTC `modified_at` timestamp is at least `min_age_days` old.
///
/// Files missing a `modified_at` timestamp are never classified as old and are counted
/// separately in `missing_timestamp_count`.
pub fn find_old_files(
    entries: &[FileEntry],
    min_age_days: u64,
    reference_time: DateTime<Utc>,
    extension_filter: Option<&str>,
    directory_filter: Option<&PathBuf>,
    limit: usize,
) -> OldFilesReport {
    let ext_filter = extension_filter
        .map(|s| s.trim().trim_start_matches('.').to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let mut missing_timestamp_count = 0u64;
    let mut findings = Vec::new();
    let threshold_days = i64::try_from(min_age_days).unwrap_or(i64::MAX);

    for entry in entries {
        if entry.entry_type != EntryType::RegularFile {
            continue;
        }
        if let Some(ref ext) = ext_filter
            && !entry
                .extension
                .as_deref()
                .is_some_and(|actual| actual.eq_ignore_ascii_case(ext))
        {
            continue;
        }
        if let Some(dir) = directory_filter
            && !entry.path.starts_with(dir)
        {
            continue;
        }

        let Some(modified_at) = entry.modified_at else {
            missing_timestamp_count = missing_timestamp_count.saturating_add(1);
            continue;
        };

        let age_days = (reference_time - modified_at).num_days();
        if age_days >= threshold_days {
            findings.push(OldFileFinding {
                entry: entry.clone(),
                modified_at,
                age_days,
                calculation_basis: "UTC modified_at timestamp",
            });
        }
    }

    findings.sort_by(|a, b| {
        b.age_days
            .cmp(&a.age_days)
            .then_with(|| b.entry.size_bytes.cmp(&a.entry.size_bytes))
            .then_with(|| a.entry.path.cmp(&b.entry.path))
    });
    findings.truncate(limit);

    OldFilesReport {
        findings,
        missing_timestamp_count,
        reference_time,
    }
}
