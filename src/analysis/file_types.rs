use crate::analysis::models::FileCategory;
use crate::domain::file_entry::{EntryType, FileEntry};

/// Classify a file extension conservatively into a `FileCategory`.
///
/// Unknown or missing extensions always resolve to `FileCategory::Other`.
/// Classification never implies that a file is safe to delete.
pub fn classify_extension(extension: Option<&str>) -> FileCategory {
    let Some(ext) = extension.map(|e| e.trim().to_ascii_lowercase()) else {
        return FileCategory::Other;
    };

    if ext.is_empty() {
        return FileCategory::Other;
    }

    match ext.as_str() {
        // Documents
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp"
        | "txt" | "rtf" | "md" | "markdown" | "csv" | "tsv" | "epub" | "pages" | "numbers"
        | "key" => FileCategory::Documents,

        // Images
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tiff" | "tif" | "svg" | "ico"
        | "heic" | "heif" | "avif" | "raw" | "cr2" | "nef" | "psd" => FileCategory::Images,

        // Videos
        "mp4" | "mkv" | "mov" | "avi" | "wmv" | "flv" | "webm" | "m4v" | "mpg" | "mpeg" | "3gp" => {
            FileCategory::Videos
        }

        // Audio
        "mp3" | "wav" | "flac" | "aac" | "ogg" | "opus" | "m4a" | "wma" | "aiff" | "alac" => {
            FileCategory::Audio
        }

        // Archives
        "zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "7z" | "rar" | "zst" | "iso" | "dmg" => {
            FileCategory::Archives
        }

        // Applications & executables
        "exe" | "msi" | "app" | "deb" | "rpm" | "apk" | "appimage" | "bat" | "cmd" | "ps1"
        | "sh" => FileCategory::Applications,

        // Development files
        "rs" | "py" | "js" | "jsx" | "ts" | "tsx" | "c" | "h" | "cpp" | "hpp" | "cc" | "java"
        | "kt" | "go" | "rb" | "php" | "cs" | "swift" | "html" | "css" | "scss" | "json"
        | "toml" | "yaml" | "yml" | "xml" | "lock" | "gradle" | "cmake" => {
            FileCategory::Development
        }

        // Databases
        "db" | "sqlite" | "sqlite3" | "db-wal" | "db-shm" | "mdb" | "accdb" | "duckdb"
        | "parquet" => FileCategory::Databases,

        // System-related files
        "sys" | "dll" | "so" | "dylib" | "drv" | "ini" | "cfg" | "conf" | "plist" | "reg"
        | "dat" | "lnk" => FileCategory::System,

        _ => FileCategory::Other,
    }
}

/// Classify a `FileEntry` conservatively. Non-regular entries return `FileCategory::Other`.
pub fn classify_entry(entry: &FileEntry) -> FileCategory {
    if entry.entry_type != EntryType::RegularFile {
        return FileCategory::Other;
    }
    classify_extension(entry.extension.as_deref())
}
