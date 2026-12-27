//! Command handlers for backup & restore.

use std::path::PathBuf;

use bc_api::Reply;

use crate::AppState;
use crate::Handle;
use crate::pending_restore;

/// Snapshots the database to the managed backup directory.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Internal`] if the snapshot fails.
impl Handle<bc_api::commands::BackupDatabase> for AppState {
    async fn handle(
        &self,
        _args: bc_api::commands::NoArgs,
    ) -> Result<Reply<bc_api::BackupInfo>, bc_api::BcError> {
        let rec = self
            .backup
            .backup(bc_core::BackupKind::Manual, None)
            .await
            .map_err(|e| bc_api::BcError::Internal(e.to_string()))?;
        Ok(Reply::new(record_to_info(&rec)))
    }
}

/// Lists existing backups, newest-first.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Internal`] if the directory cannot be read.
impl Handle<bc_api::commands::ListBackups> for AppState {
    async fn handle(
        &self,
        _args: bc_api::commands::NoArgs,
    ) -> Result<Reply<Vec<bc_api::BackupInfo>>, bc_api::BcError> {
        let list = self
            .backup
            .list()
            .map_err(|e| bc_api::BcError::Internal(e.to_string()))?;
        Ok(Reply::new(list.iter().map(record_to_info).collect()))
    }
}

/// Validates a backup, snapshots the current DB and writes the restore marker.
///
/// The caller restarts the server after success, so [`crate::AppState::open`]
/// swaps the file in before any connection opens.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] if the file is not a valid backup, or
/// [`bc_api::BcError::Internal`] on any other failure.
impl Handle<bc_api::commands::RestoreDatabase> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::RestoreDatabaseArgs,
    ) -> Result<Reply<()>, bc_api::BcError> {
        let bc_api::commands::RestoreDatabaseArgs { path } = args;
        let candidate = PathBuf::from(&path);
        bc_core::BackupService::validate(&candidate)
            .await
            .map_err(|e| bc_api::BcError::Validation(e.to_string()))?;
        self.backup
            .pre_restore_snapshot()
            .await
            .map_err(|e| bc_api::BcError::Internal(e.to_string()))?;
        let marker = pending_restore::marker_path(&self.db_path);
        std::fs::write(&marker, path.as_bytes())
            .map_err(|e| bc_api::BcError::Internal(e.to_string()))?;
        Ok(Reply::new(()))
    }
}

/// Reads the current backup settings from config.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Internal`] if the config cannot be loaded.
impl Handle<bc_api::commands::GetBackupSettings> for AppState {
    async fn handle(
        &self,
        _args: bc_api::commands::NoArgs,
    ) -> Result<Reply<bc_api::BackupSettings>, bc_api::BcError> {
        let settings =
            bc_config::Settings::load().map_err(|e| bc_api::BcError::Internal(e.to_string()))?;
        let b = settings.backup();
        Ok(Reply::new(bc_api::BackupSettings::new(
            b.dir().map(|p| p.display().to_string()),
            b.retain_count(),
            b.retain_days(),
            b.auto_pre_migration(),
        )))
    }
}

/// Persists updated backup settings to the config file and hot-reloads the
/// in-memory backup policy so rotation/backup calls use the new values
/// immediately (no restart required).
///
/// # Errors
///
/// Returns [`bc_api::BcError::Internal`] if the config cannot be written or
/// reloaded.
impl Handle<bc_api::commands::UpdateBackupSettings> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::UpdateBackupSettingsArgs,
    ) -> Result<Reply<()>, bc_api::BcError> {
        let bc_api::commands::UpdateBackupSettingsArgs { settings } = args;
        bc_config::persist_backup_section(
            settings.dir.as_deref(),
            settings.retain_count,
            settings.retain_days,
            settings.auto_pre_migration,
        )
        .map_err(|e| bc_api::BcError::Internal(e.to_string()))?;

        // Rebuild the runtime policy from the just-saved settings and swap it into
        // the live service, so `backup_database`/rotation stop using the stale
        // startup policy.
        let reloaded =
            bc_config::Settings::load().map_err(|e| bc_api::BcError::Internal(e.to_string()))?;
        let b = reloaded.backup();
        let policy = bc_core::BackupPolicy::new(
            b.resolved_dir(),
            b.retain_count(),
            b.retain_days(),
            b.auto_pre_migration(),
        );
        self.backup.set_policy(policy);
        Ok(Reply::new(()))
    }
}

/// Deletes one backup from the open ledger's pool.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] if the name is not a backup in the
/// pool, or [`bc_api::BcError::Internal`] if the file cannot be removed.
impl Handle<bc_api::commands::DeleteBackup> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::DeleteBackupArgs,
    ) -> Result<Reply<()>, bc_api::BcError> {
        let bc_api::commands::DeleteBackupArgs { file_name } = args;
        self.backup
            .delete(&file_name)
            .map_err(|e| {
                if matches!(
                    e,
                    bc_core::BcError::InvalidInput(_) | bc_core::BcError::NotFound(_)
                ) {
                    bc_api::BcError::Validation(e.to_string())
                } else {
                    bc_api::BcError::Internal(e.to_string())
                }
            })
            .map(Reply::new)
    }
}

/// Converts a core [`bc_core::BackupRecord`] into the API [`bc_api::BackupInfo`].
fn record_to_info(rec: &bc_core::BackupRecord) -> bc_api::BackupInfo {
    bc_api::BackupInfo::new(
        rec.path
            .file_name()
            .map_or_default(|n| n.to_string_lossy().into_owned()),
        rec.path.display().to_string(),
        rec.kind.suffix().to_owned(),
        rec.created_at.to_string(),
        rec.size_bytes,
    )
}
