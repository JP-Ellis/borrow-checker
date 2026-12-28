//! Operations on the ledger's files that only a local caller can ask for.
//!
//! None has a command in [`bc_api::commands`]: each takes a path on this
//! machine, or needs the database to itself.

use std::path::Path;

use bc_api::BcError;
use bc_api::Reply;

use crate::AppState;
use crate::commands::backup::record_to_info;
use crate::pending_restore;

/// The ledger IDs before and after [`AppState::rekey`].
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[non_exhaustive]
pub struct Rekeyed {
    /// The ID the ledger had, which still names its old backup pool.
    pub old: String,
    /// The ledger's new ID.
    pub new: String,
}

impl AppState {
    /// Snapshots the database to `path`, outside the ledger's backup pool.
    ///
    /// # Arguments
    ///
    /// * `path` - The file to write.
    ///
    /// # Returns
    ///
    /// The snapshot written.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Internal`] if the snapshot fails.
    pub async fn backup_to(&self, path: &Path) -> Result<Reply<bc_api::BackupInfo>, BcError> {
        let record = self
            .backup
            .backup(bc_core::BackupKind::Manual, Some(path))
            .await?;
        Ok(Reply::new(record_to_info(&record)))
    }

    /// Gives the database a fresh ledger ID, which starts a new backup pool.
    ///
    /// # Returns
    ///
    /// The old and new IDs.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Internal`] if another process holds the database
    /// lock, since a server would keep writing to the old pool, or if the
    /// write fails.
    pub async fn rekey(&self) -> Result<Reply<Rekeyed>, BcError> {
        let _lock = bc_core::DbLock::acquire(&self.db_path)?;
        let (old, new) = self.backup.rekey().await?;
        Ok(Reply::new(Rekeyed {
            old: old.to_string(),
            new: new.to_string(),
        }))
    }

    /// Replaces the database with the backup at `candidate`, for a state from
    /// [`Self::open_shared`].
    ///
    /// Snapshots the current database first. The connection pool closes before
    /// the swap, so no connection can write stale frames over the restored
    /// file, and this state runs no further command.
    ///
    /// # Arguments
    ///
    /// * `candidate` - The backup file to restore.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Internal`] if another process holds the database
    /// lock, or the snapshot or the swap fails. Returns
    /// [`BcError::Validation`] or [`BcError::Internal`] if `candidate` is not a
    /// readable ledger. The database is unchanged in all of these cases.
    ///
    /// Also returns [`BcError::Internal`] if the restore succeeded but a
    /// pending one could not be removed; the message says what to delete.
    pub async fn restore_in_place(&self, candidate: &Path) -> Result<Reply<()>, BcError> {
        // Before the lock, whose file would outlive a refusal.
        bc_core::BackupService::validate(candidate).await?;
        let _lock = bc_core::DbLock::acquire(&self.db_path)?;
        self.backup.pre_restore_snapshot().await?;
        self.close().await;
        bc_core::BackupService::swap_in(candidate, &self.db_path).await?;
        // A server that exited since this state opened can have left a restore,
        // which would replace this one at the next start.
        pending_restore::cancel(&self.db_path)?;
        Ok(Reply::new(()))
    }
}
