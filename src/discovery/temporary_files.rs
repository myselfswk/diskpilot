use std::path::Path;

use crate::discovery::classification::TempConfidence;
use crate::domain::file_entry::{EntryType, FileEntry};

/// A conservatively classified temporary file with explicit reasoning.
///
/// Classification is informational only and never implies deletion permission.
#[derive(Debug, Clone)]
pub struct TemporaryFileFinding {
    pub entry: FileEntry,
    pub confidence: TempConfidence,
    pub reason: String,
}

/// Conservatively classify temporary files from indexed `FileEntry` records.
pub fn find_temporary_files(
    entries: &[FileEntry],
    custom_patterns: &[String],
    limit: usize,
) -> Vec<TemporaryFileFinding> {
    let mut findings = Vec::new();

    for entry in entries {
        if entry.entry_type != EntryType::RegularFile {
            continue;
        }
        if is_protected_system_path(&entry.path) {
            continue;
        }

        if let Some((confidence, reason)) = classify_temporary(entry, custom_patterns) {
            findings.push(TemporaryFileFinding {
                entry: entry.clone(),
                confidence,
                reason,
            });
        }
    }

    findings.sort_by(|a, b| {
        a.confidence
            .cmp(&b.confidence)
            .then_with(|| b.entry.size_bytes.cmp(&a.entry.size_bytes))
            .then_with(|| a.entry.path.cmp(&b.entry.path))
    });
    findings.truncate(limit);
    findings
}

fn classify_temporary(
    entry: &FileEntry,
    custom_patterns: &[String],
) -> Option<(TempConfidence, String)> {
    let name_lower = entry.file_name.to_ascii_lowercase();
    let ext_lower = entry
        .extension
        .as_deref()
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();

    // 1. User-defined rules take explicit precedence.
    for pattern in custom_patterns {
        let pat = pattern.trim();
        if pat.is_empty() {
            continue;
        }
        if matches_simple_pattern(&name_lower, &pat.to_ascii_lowercase()) {
            return Some((
                TempConfidence::UserDefined,
                format!("Matches user-defined temporary rule '{pat}'"),
            ));
        }
    }

    // 2. Strong filename/extension conventions.
    if name_lower.starts_with("~$") {
        return Some((
            TempConfidence::Strong,
            "Office lock/temporary filename prefix (~$) "
                .trim()
                .to_owned(),
        ));
    }
    if matches!(
        name_lower.as_str(),
        ".ds_store" | "thumbs.db" | "desktop.ini"
    ) {
        return Some((
            TempConfidence::Strong,
            format!("OS metadata cache file ({})", entry.file_name),
        ));
    }
    if matches!(
        ext_lower.as_str(),
        "tmp" | "temp" | "bak" | "swp" | "swo" | "part" | "crdownload" | "download"
    ) {
        return Some((
            TempConfidence::Strong,
            format!("Recognized temporary extension (.{ext_lower})"),
        ));
    }

    // 3. Recognized temporary/cache directory locations.
    let path_norm = entry
        .path
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    if path_norm.contains("/appdata/local/temp/")
        || path_norm.contains("/var/tmp/")
        || path_norm.starts_with("/tmp/")
        || path_norm.contains("/.cache/")
    {
        return Some((
            TempConfidence::Strong,
            "Located inside a recognized temporary or cache directory".to_owned(),
        ));
    }

    // 4. Possible temporary indicators.
    if matches!(ext_lower.as_str(), "log" | "cache" | "old" | "orig" | "dmp") {
        return Some((
            TempConfidence::Possible,
            format!("Possible temporary/diagnostic extension (.{ext_lower})"),
        ));
    }

    None
}

fn is_protected_system_path(path: &Path) -> bool {
    let norm = path
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();

    norm.contains("/windows/system32/")
        || norm.contains("/windows/syswow64/")
        || norm.contains("/windows/winsxs/")
        || norm.starts_with("/system/")
        || norm.starts_with("/usr/bin/")
        || norm.starts_with("/usr/lib/")
        || norm.starts_with("/bin/")
        || norm.starts_with("/sbin/")
}

fn matches_simple_pattern(name: &str, pattern: &str) -> bool {
    if let Some(suffix) = pattern.strip_prefix('*') {
        name.ends_with(suffix)
    } else if let Some(prefix) = pattern.strip_suffix('*') {
        name.starts_with(prefix)
    } else {
        name == pattern
    }
}
