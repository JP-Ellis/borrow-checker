//! Command handlers for backup & restore.

use std::path::PathBuf;

use bc_api::Reply;

use crate::AppState;
use crate::Handle;
use crate::pending_restore;
use crate::state::backup_policy;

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
            .await?;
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
        let list = self.backup.list()?;
        Ok(Reply::new(list.iter().map(record_to_info).collect()))
    }
}

/// Restores a backup: at the next start for a server, at once otherwise.
///
/// A server validates the backup, checks that no command has the database open
/// and writes the restore marker. Its caller then restarts it, so
/// [`crate::AppState::open`] snapshots the database and swaps the file in
/// before any connection opens. A state from
/// [`crate::AppState::open_shared`] has no restart to wait for and calls
/// [`crate::AppState::restore_in_place`].
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] if a server is given a file that is
/// not a valid backup, [`bc_api::BcError::Conflict`] if a command still has the
/// database open after a short wait, or [`bc_api::BcError::Internal`] on any
/// other failure. Without a server's lock, returns what
/// [`crate::AppState::restore_in_place`] returns.
impl Handle<bc_api::commands::RestoreDatabase> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::RestoreDatabaseArgs,
    ) -> Result<Reply<()>, bc_api::BcError> {
        let bc_api::commands::RestoreDatabaseArgs { path } = args;
        let candidate = PathBuf::from(&path);
        let Some(lock) = &self.lock else {
            return self.restore_in_place(&candidate).await;
        };
        bc_core::BackupService::validate(&candidate)
            .await
            .map_err(|e| bc_api::BcError::Validation(e.to_string()))?;
        // Held until the marker is written: a command that opens the database
        // later sees the marker and waits for the restore.
        let _swap = pending_restore::exclude_commands(lock).await?;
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
        self.backup.set_policy(backup_policy(&reloaded));
        Ok(Reply::new(()))
    }
}

/// Deletes one backup from the open ledger's pool.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] if `file_name` is not a backup's file
/// name, [`bc_api::BcError::NotFound`] if the pool holds no such backup, or
/// [`bc_api::BcError::Internal`] if the file cannot be removed.
impl Handle<bc_api::commands::DeleteBackup> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::DeleteBackupArgs,
    ) -> Result<Reply<()>, bc_api::BcError> {
        let bc_api::commands::DeleteBackupArgs { file_name } = args;
        self.backup.delete(&file_name)?;
        Ok(Reply::new(()))
    }
}

/// Converts a core [`bc_core::BackupRecord`] into the API [`bc_api::BackupInfo`].
pub(crate) fn record_to_info(rec: &bc_core::BackupRecord) -> bc_api::BackupInfo {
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
