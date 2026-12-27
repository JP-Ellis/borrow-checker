//! The restore a server leaves for the next process that opens the database.

use std::path::Path;
use std::path::PathBuf;

use bc_api::BcError;

use crate::state::acquire_lock;

/// Returns the path of the pending-restore marker for a given database file.
///
/// The marker sits beside the database and holds the path of a validated backup
/// to swap in before the database is next opened.
///
/// # Arguments
///
/// * `db_path` - Path of the database file.
///
/// # Returns
///
/// The marker's path, whether or not the marker exists.
#[must_use = "returns the marker path without creating the marker"]
pub(crate) fn marker_path(db_path: &Path) -> PathBuf {
    let mut name = db_path.file_name().unwrap_or_default().to_os_string();
    name.push(".restore-pending");
    db_path.with_file_name(name)
}

/// Swaps in the backup a pending-restore marker names, if there is a marker.
///
/// The caller holds the database lock and has no connection open.
///
/// The marker goes whether or not the swap succeeds. One left in place would
/// replace the database at some later start, losing everything written since.
///
/// # Arguments
///
/// * `db_path` - Path of the live database file to swap the backup in over.
///
/// # Errors
///
/// Returns [`BcError::Internal`] if the marker cannot be read or removed, or
/// the swap fails. A failed swap leaves the database as it was.
pub(crate) async fn apply(db_path: &Path) -> Result<(), BcError> {
    let marker = marker_path(db_path);
    let swapped = match std::fs::read_to_string(&marker) {
        Ok(backup) => bc_core::BackupService::swap_in(Path::new(backup.trim()), db_path)
            .await
            .map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => Err(e.to_string()),
    };
    cancel(db_path)?;
    swapped.map_err(|why| {
        BcError::Internal(format!(
            "the pending restore failed and was cancelled; the database is unchanged: {why}"
        ))
    })
}

/// Removes the pending-restore marker, if there is one.
///
/// The caller holds the database lock.
///
/// # Arguments
///
/// * `db_path` - Path of the database file.
///
/// # Errors
///
/// Returns [`BcError::Internal`] if the marker cannot be removed.
pub(crate) fn cancel(db_path: &Path) -> Result<(), BcError> {
    let marker = marker_path(db_path);
    match std::fs::remove_file(&marker) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(BcError::Internal(format!(
            "could not remove {}: {e}. Delete it before you change anything: the next start \
             replaces the database with the backup it names",
            marker.display()
        ))),
    }
}

/// Applies a pending restore before a process that keeps no lock opens the
/// database.
///
/// Without this, a write made between a restore and the server's next start
/// lands in the database which that start replaces.
///
/// While a server holds the lock this waits briefly, because a server exits
/// once it has written the marker.
///
/// # Arguments
///
/// * `db_path` - Path of the database file.
///
/// # Errors
///
/// Returns [`BcError::Conflict`] if a restore is still pending and another
/// process still holds the lock after the wait, or [`BcError::Internal`] if the
/// restore fails. A failed restore is cancelled, so the next call succeeds.
pub(crate) async fn settle_pending_restore(db_path: &Path) -> Result<(), BcError> {
    let marker = marker_path(db_path);
    if !marker.exists() {
        return Ok(());
    }
    match acquire_lock(db_path).await {
        Ok(_lock) => apply(db_path).await,
        // The process holding the lock applied the restore as it started.
        Err(bc_core::BcError::DatabaseInUse(_)) if !marker.exists() => Ok(()),
        Err(bc_core::BcError::DatabaseInUse(_)) => Err(BcError::Conflict(
            "a restore is waiting for the server to exit and would discard this command's \
             changes. Nothing was read or written; try again once the server has restarted"
                .to_owned(),
        )),
        Err(e) => Err(BcError::Internal(e.to_string())),
    }
}
