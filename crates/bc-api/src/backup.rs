//! Backup API types shared between the native backend and the WASM frontend.

use serde::Deserialize;
use serde::Serialize;
use ts_rs::TS;

/// Metadata about a single backup file, for display in the UI.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct BackupInfo {
    /// The backup's file name; `delete_backup` takes it.
    pub file_name: String,
    /// Absolute path to the backup file.
    pub path: String,
    /// `"manual"`, `"pre-migration"`, `"pre-import"`, `"pre-discard"` or `"pre-restore"`.
    pub kind: String,
    /// Creation timestamp, `"YYYY-MM-DDTHH:MM:SS"`.
    pub created_at: String,
    /// File size in bytes.
    pub size_bytes: u64,
}

impl BackupInfo {
    /// Constructs a new [`BackupInfo`].
    ///
    /// A constructor is required because the struct is `#[non_exhaustive]`,
    /// which blocks struct-literal construction from other crates (e.g.
    /// `bc-service`, the only crate that builds these from `bc_core` records).
    #[inline]
    #[must_use = "constructs a `BackupInfo` record; creates no backup file"]
    pub fn new(
        file_name: String,
        path: String,
        kind: String,
        created_at: String,
        size_bytes: u64,
    ) -> Self {
        Self {
            file_name,
            path,
            kind,
            created_at,
            size_bytes,
        }
    }
}

/// Editable backup/rotation settings surface.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct BackupSettings {
    /// Backup directory override, or `None` for the default.
    pub dir: Option<String>,
    /// "Keep N newest" retention limit.
    pub retain_count: Option<u32>,
    /// "Keep newer than N days" retention limit.
    pub retain_days: Option<u32>,
    /// Whether automatic pre-migration snapshots are enabled.
    pub auto_pre_migration: bool,
}

impl BackupSettings {
    /// Constructs a new [`BackupSettings`].
    ///
    /// A constructor is required because the struct is `#[non_exhaustive]`,
    /// which blocks struct-literal construction from other crates.
    #[inline]
    #[must_use = "constructs `BackupSettings` without saving them"]
    pub fn new(
        dir: Option<String>,
        retain_count: Option<u32>,
        retain_days: Option<u32>,
        auto_pre_migration: bool,
    ) -> Self {
        Self {
            dir,
            retain_count,
            retain_days,
            auto_pre_migration,
        }
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn backup_settings_roundtrip() {
        let s = BackupSettings {
            dir: Some("/data/bk".to_owned()),
            retain_count: Some(5),
            retain_days: None,
            auto_pre_migration: true,
        };
        let json = serde_json::to_string(&s).expect("ser");
        let s2: BackupSettings = serde_json::from_str(&json).expect("de");
        assert_eq!(s, s2);
    }
}
