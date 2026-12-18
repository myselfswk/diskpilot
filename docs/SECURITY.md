# DiskPilot Security & Cleanup Safety Architecture

## Core Safety Guarantees

1. **Zero Automatic Cleanup**: DiskPilot never automatically selects, moves, or deletes files. Every cleanup action requires explicit user selection, a live-validated dry-run preview, and explicit confirmation.
2. **Symlink & Directory Protection**: Symbolic links and directories are rejected from cleanup execution in Phase 5.
3. **No Overwrites**: Both quarantine and restoration check that destination paths do not exist before moving. Restoration offers non-conflicting rename (`stem (restored N).ext`) or custom destination selection on collision.
4. **Same-Filesystem Quarantine Only**: DiskPilot quarantine uses atomic `fs::rename` into a user-approved quarantine folder on the same volume (`quarantine_roots` table). Cross-volume copy-and-delete is intentionally unsupported.
5. **Quarantine vs. OS Trash**: DiskPilot-managed quarantine supports in-app restoration. OS Trash (`trash` crate) hands files to the host operating system's Trash/Recycle Bin, and restoration is managed by the OS.
6. **Crash Recovery Journal**: Every operation persists `Validating` and `Executing` / `Restoring` states in SQLite (`cleanup_records`, Migration v8) before filesystem mutation. On startup, `recover_interrupted_operations` reconciles intermediate states idempotently without deleting or overwriting files.
7. **Permanent Deletion Deferred**: Permanent deletion is disabled in Phase 5 to eliminate accidental unrecoverable data loss.
8. **Offline & Local-First**: Zero telemetry, zero external network requests, and zero file contents stored in SQLite.
