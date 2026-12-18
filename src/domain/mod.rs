//! Core domain models for DiskPilot, independent of SQLite and UI rendering.

pub mod cleanup;
pub mod duplicate;
pub mod exclusion;
pub mod file_entry;
pub mod scan;
pub mod settings;

/// Readiness metadata for a DiskPilot subsystem displayed on the Overview page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModuleStatus {
    pub name: &'static str,
    pub phase: &'static str,
    pub ready: bool,
    pub summary: &'static str,
}

/// Current implementation status of DiskPilot subsystems.
pub const SUBSYSTEM_STATUS: [ModuleStatus; 7] = [
    ModuleStatus {
        name: "Configuration & Platform Paths",
        phase: "Phase 1",
        ready: true,
        summary: "OS-specific directories, safe config loading/saving, and theme preference",
    },
    ModuleStatus {
        name: "SQLite Local Store",
        phase: "Phase 2",
        ready: true,
        summary: "Versioned SQLite migrations, domain models, and repository persistence",
    },
    ModuleStatus {
        name: "Filesystem Scanner & Volumes",
        phase: "Phase 3",
        ready: true,
        summary: "Bounded, cancellable traversal without following symlinks and OS volume detection",
    },
    ModuleStatus {
        name: "Storage Analysis & Treemap",
        phase: "Phase 4",
        ready: true,
        summary: "Recursive directory aggregation, storage stats, and interactive treemap",
    },
    ModuleStatus {
        name: "Duplicate Finder (BLAKE3)",
        phase: "Phase 4",
        ready: true,
        summary: "Size pre-filtering, metadata verification, SQLite hash cache, and bounded BLAKE3",
    },
    ModuleStatus {
        name: "File Discovery",
        phase: "Phase 4",
        ready: true,
        summary: "Large, old, temporary, empty directory, and broken symlink detection",
    },
    ModuleStatus {
        name: "Safe Cleanup & Quarantine",
        phase: "Phase 5",
        ready: true,
        summary: "Live preview, same-volume quarantine, OS trash, crash recovery, and restoration",
    },
];
