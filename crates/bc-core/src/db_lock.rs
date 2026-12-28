//! Advisory locks that keep a restore from replacing a database in use.
//!
//! Every process with the database open holds one of two locks. The web server
//! holds [`DbLock`], which only one process can. Every other command holds
//! [`OpenLock`], which any number can share. Replacing the file needs both to
//! itself, as a [`SwapLock`], because a process that has the old file open
//! would go on writing to it unseen.
//!
//! The order is [`DbLock`], then [`SwapLock`]. A process releases its own
//! [`OpenLock`] before it waits for a [`SwapLock`], and never waits for a
//! [`DbLock`] while it holds one.
//!
//! The kernel releases every lock when its holder exits, crashes included. The
//! lock files stay: deleting one would let two processes lock different files
//! of the same name.

use core::mem::ManuallyDrop;
use std::fs::File;
use std::fs::OpenOptions;
use std::fs::TryLockError;
use std::io::ErrorKind;
use std::path::Path;
use std::path::PathBuf;

use crate::BcError;
use crate::BcResult;

/// Holds an exclusive lock on `<db>.lock` until dropped.
///
/// The web server holds one for its lifetime. Any other process holds one while
/// it replaces the database or its ledger ID.
#[derive(Debug)]
pub struct DbLock {
    /// The open lock file; the lock lives as long as this handle.
    _file: File,
    /// Path of the lock file.
    path: PathBuf,
    /// Path of the locked database.
    db_path: PathBuf,
}

impl DbLock {
    /// Takes the lock for the database at `db_path`, without waiting.
    ///
    /// # Arguments
    ///
    /// * `db_path` - Path of the SQLite database file.
    ///
    /// # Returns
    ///
    /// The held lock.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::DatabaseInUse`] if another handle holds the lock, or
    /// [`BcError::BadData`] if the lock file cannot be opened or locked.
    #[inline]
    pub fn acquire(db_path: &Path) -> BcResult<Self> {
        let path = beside(db_path, ".lock");
        let file = open_lock_file(&path).map_err(|e| failed(&path, &e))?;
        locked(file.try_lock(), &path)?;
        Ok(Self {
            _file: file,
            path,
            db_path: db_path.to_path_buf(),
        })
    }

    /// Returns the path of the lock file.
    #[inline]
    #[must_use = "returns the lock file's path and changes nothing"]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Returns the path of the locked database.
    #[inline]
    #[must_use = "returns the database's path and changes nothing"]
    pub fn db_path(&self) -> &Path {
        &self.db_path
    }
}

/// A shared lock on `<db>.open-lock`, held by a command that has the database
/// open.
///
/// Taken before the first connection opens, and released by
/// [`release`](Self::release) once the last has closed. Dropping it keeps the
/// lock until the process exits: a dropped connection pool closes its files on
/// other threads, and SQLite deletes the `-wal` as it closes.
#[derive(Debug)]
#[must_use = "the lock is held until `release` or the end of the process"]
pub struct OpenLock {
    /// The open lock file, or `None` in a directory this process cannot write
    /// to.
    file: Option<ManuallyDrop<File>>,
}

impl OpenLock {
    /// Takes a share of the lock for the database at `db_path`, without
    /// waiting.
    ///
    /// SQLite can use a database in a read-only directory whose sidecars
    /// exist. If the lock file is missing there, this succeeds without a lock.
    /// Replacing the database would need to write to the same directory.
    ///
    /// # Arguments
    ///
    /// * `db_path` - Path of the SQLite database file.
    ///
    /// # Returns
    ///
    /// The held share.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::DatabaseInUse`] while another process replaces the
    /// database, or [`BcError::BadData`] if the lock file cannot be opened or
    /// locked.
    #[inline]
    pub fn acquire(db_path: &Path) -> BcResult<Self> {
        let path = open_lock_path(db_path);
        let file = match open_lock_file(&path) {
            Ok(file) => file,
            Err(e) if is_read_only(&e) && !path.exists() => return Ok(Self { file: None }),
            Err(e) => return Err(failed(&path, &e)),
        };
        locked(file.try_lock_shared(), &path)?;
        Ok(Self {
            file: Some(ManuallyDrop::new(file)),
        })
    }

    /// Releases the share. No connection may be open.
    #[inline]
    pub fn release(self) {
        drop(self.file.map(ManuallyDrop::into_inner));
    }
}

/// Holds `<db>.open-lock` exclusively until dropped, so no process has the
/// database open except the holder of the [`DbLock`] it borrows.
#[derive(Debug)]
pub struct SwapLock<'lock> {
    /// The open lock file; the lock lives as long as this handle.
    _file: File,
    /// The lock that keeps a server and any other swap out.
    db: &'lock DbLock,
}

impl<'lock> SwapLock<'lock> {
    /// Takes the lock for the database `db` locks, without waiting.
    ///
    /// The caller must have released its own [`OpenLock`], which would refuse
    /// this one.
    ///
    /// # Arguments
    ///
    /// * `db` - The held database lock.
    ///
    /// # Returns
    ///
    /// The held lock.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::DatabaseInUse`] if a command has the database open,
    /// or [`BcError::BadData`] if the lock file cannot be opened or locked.
    #[inline]
    pub fn acquire(db: &'lock DbLock) -> BcResult<Self> {
        let path = open_lock_path(db.db_path());
        let file = open_lock_file(&path).map_err(|e| failed(&path, &e))?;
        locked(file.try_lock(), &path)?;
        Ok(Self { _file: file, db })
    }

    /// Returns the path of the database that may be replaced.
    #[inline]
    #[must_use = "returns the database's path and changes nothing"]
    pub fn db_path(&self) -> &Path {
        self.db.db_path()
    }
}

/// Returns the path [`OpenLock`] and [`SwapLock`] lock.
fn open_lock_path(db_path: &Path) -> PathBuf {
    beside(db_path, ".open-lock")
}

/// Appends `suffix` to `db_path`'s file name.
fn beside(db_path: &Path, suffix: &str) -> PathBuf {
    let mut name = db_path.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    db_path.with_file_name(name)
}

/// Opens the lock file at `path`, creating it if it is missing.
///
/// A lock needs no write access, so a file that belongs to another user is
/// opened for reading.
fn open_lock_file(path: &Path) -> std::io::Result<File> {
    let created = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path);
    match created {
        Err(e) if is_read_only(&e) => File::open(path).map_err(|_missing| e),
        other => other,
    }
}

/// Whether `error` says that this process may not write.
fn is_read_only(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem
    )
}

/// Maps the outcome of locking the file at `path`.
fn locked(outcome: Result<(), TryLockError>, path: &Path) -> BcResult<()> {
    match outcome {
        Ok(()) => Ok(()),
        Err(TryLockError::WouldBlock) => Err(BcError::DatabaseInUse(path.to_path_buf())),
        Err(TryLockError::Error(e)) => Err(failed(path, &e)),
    }
}

/// The error for a lock file that cannot be opened or locked.
fn failed(path: &Path, error: &std::io::Error) -> BcError {
    BcError::BadData(format!("lock file {}: {error}", path.display()))
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;

    use super::DbLock;
    use super::OpenLock;
    use super::SwapLock;
    use crate::BcError;

    #[test]
    fn second_acquire_fails_while_first_is_held() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = dir.path().join("ledger.db");
        let first = DbLock::acquire(&db).expect("first lock");

        let second = DbLock::acquire(&db);

        match second {
            Err(BcError::DatabaseInUse(path)) => assert_eq!(path, first.path()),
            other => panic!("expected DatabaseInUse, got {other:?}"),
        }
    }

    #[test]
    fn acquire_succeeds_after_the_holder_drops() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = dir.path().join("ledger.db");
        drop(DbLock::acquire(&db).expect("first lock"));

        DbLock::acquire(&db).expect("second lock, after the first released");
    }

    #[test]
    fn lock_file_sits_beside_the_database() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = dir.path().join("ledger.db");

        let lock = DbLock::acquire(&db).expect("lock");

        assert_eq!(lock.path(), dir.path().join("ledger.db.lock"));
    }

    #[test]
    fn a_swap_waits_for_every_share_to_be_released() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = dir.path().join("ledger.db");
        let lock = DbLock::acquire(&db).expect("lock");
        let [first, second] = [(); 2].map(|()| OpenLock::acquire(&db).expect("share"));

        first.release();
        let refused = SwapLock::acquire(&lock).err();
        second.release();
        let swap = SwapLock::acquire(&lock).expect("no share is left");

        for error in [refused, OpenLock::acquire(&db).err()] {
            assert!(
                matches!(error, Some(BcError::DatabaseInUse(_))),
                "{error:?}"
            );
        }
        drop(swap);
        drop(OpenLock::acquire(&db).expect("share after the swap"));
        SwapLock::acquire(&lock).expect_err("a dropped share lasts until the process exits");
    }

    #[cfg(unix)]
    #[test]
    fn a_share_needs_no_lock_file_in_a_read_only_directory() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempfile::tempdir().expect("tempdir");
        let set_mode = |mode| {
            std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(mode))
                .expect("chmod");
        };
        set_mode(0o555);

        let share = OpenLock::acquire(&dir.path().join("ledger.db"));

        set_mode(0o755);
        share.expect("share").release();
    }

    #[test]
    fn in_use_message_names_the_lock_file() {
        let e = BcError::DatabaseInUse("/data/ledger.db.lock".into());
        assert_eq!(
            e.to_string(),
            "database is in use by another BorrowChecker process (lock: /data/ledger.db.lock)"
        );
    }
}
