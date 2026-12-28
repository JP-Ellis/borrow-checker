//! The restore a server leaves for the next process that opens the database.

use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;
use std::time::Instant;

use bc_api::BcError;
use bc_core::BackupPolicy;
use bc_core::DbLock;
use bc_core::OpenLock;
use bc_core::SwapLock;

use crate::state::LOCK_RETRY;
use crate::state::LOCK_WAIT;
use crate::state::retry_while_in_use;

/// How long a command waits for a restore that is running to finish.
///
/// The restore copies the ledger twice, so a large one takes seconds.
const RESTORE_WAIT: Duration = Duration::from_secs(30);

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

/// Waits briefly until no command has the database open, and keeps others from
/// opening it.
///
/// # Arguments
///
/// * `lock` - The held database lock.
///
/// # Returns
///
/// The lock a restore needs.
///
/// # Errors
///
/// Returns [`BcError::Conflict`] if a command still has the database open after
/// [`LOCK_WAIT`], or [`BcError::Internal`] if the lock file cannot be locked.
pub(crate) async fn exclude_commands(lock: &DbLock) -> Result<SwapLock<'_>, BcError> {
    match retry_while_in_use(LOCK_WAIT, || SwapLock::acquire(lock)).await {
        Err(bc_core::BcError::DatabaseInUse(_)) => Err(BcError::Conflict(
            "another borrow-checker command has the ledger open, and a restore would lose its \
             changes. Nothing was restored; let the command finish, then restore again"
                .to_owned(),
        )),
        other => other.map_err(BcError::from),
    }
}

/// Restores the backup a pending-restore marker names, if there is a marker.
///
/// The caller has no connection open and holds no [`OpenLock`].
///
/// The marker goes whether or not the restore succeeds. One left in place would
/// replace the database at some later start, losing everything written since.
///
/// # Arguments
///
/// * `lock` - The held lock of the database to restore.
/// * `policy` - Names the backup directory for the pre-restore snapshot.
///
/// # Errors
///
/// Returns [`BcError::Internal`] if the marker cannot be read or removed, a
/// command keeps the database open, or the restore fails. A failed restore
/// leaves the database as it was.
pub(crate) async fn apply(lock: &DbLock, policy: &BackupPolicy) -> Result<(), BcError> {
    let marker = marker_path(lock.db_path());
    let restored = match std::fs::read_to_string(&marker) {
        Ok(backup) => restore(Path::new(backup.trim()), lock, policy).await,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => Err(BcError::Internal(e.to_string())),
    };
    std::fs::remove_file(&marker).map_err(|e| {
        BcError::Internal(format!(
            "could not remove {}: {e}. Delete it before you change anything: the next start \
             replaces the database with the backup it names",
            marker.display()
        ))
    })?;
    restored.map_err(|why| {
        BcError::Internal(format!(
            "the pending restore failed and was cancelled; the database is unchanged: {why}"
        ))
    })
}

/// Restores `backup` once no command has the database open.
async fn restore(backup: &Path, lock: &DbLock, policy: &BackupPolicy) -> Result<(), BcError> {
    let swap = exclude_commands(lock).await?;
    bc_core::BackupService::restore(backup, &swap, policy).await?;
    Ok(())
}

/// Takes a command's share of the database, applying a pending restore first.
///
/// Without the restore, a write made between a server's restore and its next
/// start lands in the database which that start replaces. The marker is read
/// under the share, which a server needs to itself before it writes one, so no
/// restore can become pending while the share is held.
///
/// While a server holds the database lock this waits briefly, because a server
/// exits once it has written the marker.
///
/// # Arguments
///
/// * `db_path` - Path of the database file.
/// * `policy` - Names the backup directory for the pre-restore snapshot.
///
/// # Returns
///
/// The held share. No restore is pending.
///
/// # Errors
///
/// Returns [`BcError::Conflict`] if a restore is still running or pending after
/// the wait, or [`BcError::Internal`] if the restore fails. A failed restore is
/// cancelled, so the next call succeeds.
pub(crate) async fn open_lock(db_path: &Path, policy: &BackupPolicy) -> Result<OpenLock, BcError> {
    let marker = marker_path(db_path);
    let mut blocked_since = None;
    loop {
        let share = match retry_while_in_use(RESTORE_WAIT, || OpenLock::acquire(db_path)).await {
            Err(bc_core::BcError::DatabaseInUse(_)) => {
                return Err(BcError::Conflict(
                    "a restore is still running. Nothing was read or written; try again once it \
                     has finished"
                        .to_owned(),
                ));
            }
            other => other?,
        };
        if !marker.exists() {
            return Ok(share);
        }
        // A restore needs the share gone, this process's included.
        share.release();
        match DbLock::acquire(db_path) {
            Ok(lock) => apply(&lock, policy).await?,
            Err(bc_core::BcError::DatabaseInUse(_)) => {
                if blocked_since.get_or_insert_with(Instant::now).elapsed() >= LOCK_WAIT {
                    return Err(BcError::Conflict(
                        "a restore is waiting for the server to exit and would discard this \
                         command's changes. Nothing was read or written; try again once the \
                         server has restarted"
                            .to_owned(),
                    ));
                }
                tokio::time::sleep(LOCK_RETRY).await;
            }
            Err(e) => return Err(e.into()),
        }
    }
}
