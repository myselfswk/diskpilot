use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use crate::domain::file_entry::{EntryType, FileEntry};

/// Resolution status of a symbolic link inspected without recursive traversal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkStatus {
    BrokenTargetNotFound,
    InaccessibleTarget(String),
    LoopOrUnresolvable(String),
}

impl LinkStatus {
    pub fn label(&self) -> String {
        match self {
            Self::BrokenTargetNotFound => "Broken (target not found)".to_owned(),
            Self::InaccessibleTarget(reason) => format!("Inaccessible target ({reason})"),
            Self::LoopOrUnresolvable(reason) => format!("Unresolvable / loop ({reason})"),
        }
    }
}

/// A symbolic link whose target could not be resolved.
#[derive(Debug, Clone)]
pub struct BrokenLinkFinding {
    pub link_path: PathBuf,
    pub target_path: Option<PathBuf>,
    pub status: LinkStatus,
}

/// Inspect indexed symbolic links without following directory trees.
///
/// Uses `fs::read_link` for the raw target and a single `fs::metadata` check
/// to distinguish missing targets from permission-denied or loop errors.
pub fn find_broken_links(entries: &[FileEntry]) -> Vec<BrokenLinkFinding> {
    let mut findings = Vec::new();

    for entry in entries {
        if !entry.is_symlink && entry.entry_type != EntryType::SymbolicLink {
            continue;
        }

        let target_path = fs::read_link(&entry.path).ok();

        if let Err(err) = fs::metadata(&entry.path) {
            let status = match err.kind() {
                ErrorKind::NotFound => LinkStatus::BrokenTargetNotFound,
                ErrorKind::PermissionDenied => LinkStatus::InaccessibleTarget(err.to_string()),
                _ => {
                    let msg = err.to_string();
                    if msg.to_ascii_lowercase().contains("loop")
                        || msg
                            .to_ascii_lowercase()
                            .contains("levels of symbolic links")
                    {
                        LinkStatus::LoopOrUnresolvable(msg)
                    } else {
                        LinkStatus::InaccessibleTarget(msg)
                    }
                }
            };

            findings.push(BrokenLinkFinding {
                link_path: entry.path.clone(),
                target_path,
                status,
            });
        }
    }

    findings.sort_by(|a, b| a.link_path.cmp(&b.link_path));
    findings
}
