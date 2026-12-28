//! Database backup: `VACUUM INTO` snapshots with conservative rotation.

use std::fs::File;
use std::io::Read as _;
use std::path::Path;
use std::path::PathBuf;

use bc_models::LedgerId;
use sqlx::SqlitePool;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::sqlite::SqliteJournalMode;
use sqlx::sqlite::SqlitePoolOptions;

use crate::BcError;
use crate::BcResult;

/// The origin of a backup, encoded in its filename suffix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
#[expect(
    clippy::module_name_repetitions,
    reason = "BackupKind is the clearest public name for this type; re-exported at the crate root"
)]
pub enum BackupKind {
    /// Created explicitly by the user (`.manual`).
    Manual,
    /// Created automatically before running database migrations (`.pre-migration`).
    PreMigration,
    /// Created automatically as a safety snapshot just before a restore swap (`.pre-restore`).
    PreRestore,
    /// Created automatically before an import run (`.pre-import`).
    PreImport,
    /// Created automatically before discarding an import batch (`.pre-discard`).
    PreDiscard,
}

impl BackupKind {
    /// Returns the filename suffix for this kind (without dots).
    #[inline]
    #[must_use = "returns the filename suffix naming this backup kind"]
    pub fn suffix(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::PreMigration => "pre-migration",
            Self::PreRestore => "pre-restore",
            Self::PreImport => "pre-import",
            Self::PreDiscard => "pre-discard",
        }
    }

    /// Whether rotation prunes this kind. Only manual backups are exempt.
    #[inline]
    #[must_use = "returns whether rotation may prune backups of this kind"]
    pub const fn is_rotated(self) -> bool {
        match self {
            Self::Manual => false,
            Self::PreMigration | Self::PreRestore | Self::PreImport | Self::PreDiscard => true,
        }
    }

    /// Parses a kind from a filename suffix, if recognised.
    #[inline]
    #[must_use = "returns the parsed backup kind, or `None` if unrecognised"]
    pub fn from_suffix(s: &str) -> Option<Self> {
        match s {
            "manual" => Some(Self::Manual),
            "pre-migration" => Some(Self::PreMigration),
            "pre-restore" => Some(Self::PreRestore),
            "pre-import" => Some(Self::PreImport),
            "pre-discard" => Some(Self::PreDiscard),
            _ => None,
        }
    }
}

/// Metadata about a single backup file on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
#[expect(
    clippy::module_name_repetitions,
    reason = "BackupRecord is the clearest public name for this type; re-exported at the crate root"
)]
pub struct BackupRecord {
    /// Absolute path to the backup file.
    pub path: PathBuf,
    /// Whether the backup was created manually or automatically.
    pub kind: BackupKind,
    /// The creation timestamp parsed from the filename (local civil time).
    pub created_at: jiff::civil::DateTime,
    /// File size in bytes.
    pub size_bytes: u64,
}

/// Runtime backup and rotation policy (translated from `bc_config::BackupSection`).
#[derive(Debug, Clone)]
#[non_exhaustive]
#[expect(
    clippy::module_name_repetitions,
    reason = "BackupPolicy is the clearest public name for this type; re-exported at the crate root"
)]
pub struct BackupPolicy {
    /// Directory backups are written to and rotated within.
    pub dir: PathBuf,
    /// "Keep N newest" retention limit.
    pub retain_count: Option<u32>,
    /// "Keep newer than N days" retention limit.
    pub retain_days: Option<u32>,
    /// Whether to snapshot automatically before migrations.
    pub auto_pre_migration: bool,
}

impl BackupPolicy {
    /// Creates a new backup policy.
    ///
    /// # Arguments
    ///
    /// * `dir` - Directory backups live in.
    /// * `retain_count` - "Keep N newest" limit, or `None`.
    /// * `retain_days` - "Keep newer than N days" limit, or `None`.
    /// * `auto_pre_migration` - Whether pre-migration snapshots are enabled.
    #[inline]
    #[must_use = "constructs a `BackupPolicy` without touching the filesystem"]
    pub fn new(
        dir: PathBuf,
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

/// Decides which backups to prune under the conservative union policy.
///
/// `ages_days` MUST be sorted newest-first (ascending age). A backup is kept if
/// it is among the `retain_count` newest **or** newer than `retain_days`; it is
/// pruned only if it satisfies neither. When both limits are `None`, nothing is
/// pruned.
///
/// # Arguments
///
/// * `ages_days` - Age of each backup in whole days, newest-first.
/// * `retain_count` - "Keep N newest" limit.
/// * `retain_days` - "Keep newer than N days" limit.
///
/// # Returns
///
/// The indices (into `ages_days`) of backups to delete.
#[must_use = "returns the indices to prune; no backup is deleted here"]
pub fn prune_indices(
    ages_days: &[i64],
    retain_count: Option<u32>,
    retain_days: Option<u32>,
) -> Vec<usize> {
    if retain_count.is_none() && retain_days.is_none() {
        return Vec::new();
    }
    ages_days
        .iter()
        .enumerate()
        .filter_map(|(i, &age)| {
            #[expect(
                clippy::as_conversions,
                reason = "index i is a small slice position; u64::try_from would be fallible for no practical benefit here"
            )]
            let within_count = retain_count.is_some_and(|n| (i as u64) < u64::from(n));
            let within_age = retain_days.is_some_and(|d| age < i64::from(d));
            (!(within_count || within_age)).then_some(i)
        })
        .collect()
}

/// Timestamp format used in backup filenames.
///
/// Millisecond precision (`%3f`, three digits, no separator) gives filenames
/// sub-second uniqueness so two snapshots taken within the same second do not
/// collide, while the same format string round-trips through `strptime` to
/// recover `created_at`.
const TS_FMT: &str = "%Y%m%d-%H%M%S%3f";

/// Backup service: snapshots the SQLite database and rotates old snapshots.
///
/// Unlike the projection services this owns the database **file path** (not just
/// the pool) because `VACUUM INTO` writes a sibling file and rotation manages the
/// backup directory.
#[non_exhaustive]
pub struct Service {
    /// Live pool used to run `VACUUM INTO`.
    pool: SqlitePool,
    /// Path of the live database file (used by callers doing restore swaps).
    db_path: PathBuf,
    /// Ledger the managed pool belongs to; replaced by [`rekey`](Self::rekey).
    ledger_id: std::sync::Mutex<LedgerId>,
    /// Backup directory and retention policy.
    ///
    /// Behind a [`std::sync::Mutex`] so the policy can be hot-reloaded (e.g.
    /// after the user saves new backup settings) without rebuilding the
    /// service. The lock is only ever held long enough to clone the policy out
    /// or replace it — never across an `.await`.
    policy: std::sync::Mutex<BackupPolicy>,
}

impl Service {
    /// Creates a new backup service.
    ///
    /// # Arguments
    ///
    /// * `pool` - Live connection pool to the database being backed up.
    /// * `db_path` - Filesystem path of the live database file.
    /// * `ledger_id` - The database's ledger ID; names its pool directory.
    /// * `policy` - Backup directory and retention policy.
    #[inline]
    #[must_use = "constructs a backup service without taking any snapshot"]
    pub fn new(
        pool: SqlitePool,
        db_path: PathBuf,
        ledger_id: LedgerId,
        policy: BackupPolicy,
    ) -> Self {
        Self {
            pool,
            db_path,
            ledger_id: std::sync::Mutex::new(ledger_id),
            policy: std::sync::Mutex::new(policy),
        }
    }

    /// Returns the ledger ID this service backs up.
    #[inline]
    #[must_use = "returns a copy of the ledger ID being backed up"]
    pub fn ledger_id(&self) -> LedgerId {
        self.ledger_id
            .lock()
            .map_or_else(|e| e.into_inner().clone(), |g| g.clone())
    }

    /// Returns this ledger's pool directory, `{dir}/{ledger-id}`.
    ///
    /// Every managed snapshot, listing and rotation stays inside it, so ledgers
    /// sharing a backup directory never see each other's backups.
    #[inline]
    #[must_use = "returns this ledger's pool directory path without creating it"]
    pub fn pool_dir(&self) -> PathBuf {
        self.current_policy().dir.join(self.ledger_id().to_string())
    }

    /// Returns the live database file path.
    #[inline]
    #[must_use = "returns the live database file path and changes nothing"]
    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    /// Returns a clone of the current backup policy.
    ///
    /// Recovers transparently from a poisoned lock (a panic while the policy
    /// was held would only ever have occurred mid-clone/replace, so the inner
    /// value is always consistent).
    ///
    /// # Returns
    ///
    /// The currently active [`BackupPolicy`].
    #[inline]
    #[must_use = "returns a clone of the policy; editing it leaves the service as is"]
    pub fn current_policy(&self) -> BackupPolicy {
        self.policy
            .lock()
            .map_or_else(|e| e.into_inner().clone(), |g| g.clone())
    }

    /// Replaces the in-memory backup policy.
    ///
    /// Used to hot-reload retention/directory settings after the user saves new
    /// backup configuration, so subsequent [`backup`](Self::backup),
    /// [`list`](Self::list) and [`rotate`](Self::rotate) calls observe the new
    /// policy without restarting.
    ///
    /// # Arguments
    ///
    /// * `policy` - The new policy to apply from now on.
    #[inline]
    pub fn set_policy(&self, policy: BackupPolicy) {
        match self.policy.lock() {
            Ok(mut guard) => *guard = policy,
            Err(poisoned) => *poisoned.into_inner() = policy,
        }
    }

    /// Closes the underlying connection pool.
    ///
    /// `SqlitePool` clones share the same underlying state, so closing this
    /// service's clone closes the pool for the whole process. Every
    /// connection has closed when this returns.
    #[inline]
    pub async fn close_pool(&self) {
        self.pool.close().await;
    }

    /// Replaces the live database with a backup, after a pre-restore snapshot
    /// of it.
    ///
    /// `lock` keeps every other process off the database, so the snapshot holds
    /// every write the swap replaces. The caller has no connection open either.
    ///
    /// # Arguments
    ///
    /// * `candidate` - Path to the backup or ledger file to restore.
    /// * `lock` - The lock on the database to replace.
    /// * `policy` - Names the backup directory the snapshot goes to.
    ///
    /// # Errors
    ///
    /// Returns [`BcError`] if the live database cannot be snapshotted, or
    /// `candidate` cannot replace it. The database is unchanged in either case.
    #[inline]
    pub async fn restore(
        candidate: &Path,
        lock: &crate::SwapLock<'_>,
        policy: &BackupPolicy,
    ) -> BcResult<()> {
        let db_path = lock.db_path();
        if db_path.try_exists()? {
            let pool = open_existing(db_path, SqliteJournalMode::Wal).await?;
            let snapshot = Self::snapshot_before_restore(&pool, db_path, policy).await;
            pool.close().await;
            snapshot?;
        }
        Self::swap_in(candidate, db_path).await
    }

    /// Snapshots the ledger open in `pool` into its own backup pool.
    async fn snapshot_before_restore(
        pool: &SqlitePool,
        db_path: &Path,
        policy: &BackupPolicy,
    ) -> BcResult<()> {
        let ledger_id = crate::ledger::read(pool).await?.ok_or_else(|| {
            BcError::InvalidInput(format!(
                "{} has no ledger ID, so it cannot be backed up first",
                db_path.display()
            ))
        })?;
        Self::new(
            pool.clone(),
            db_path.to_path_buf(),
            ledger_id,
            policy.clone(),
        )
        .pre_restore_snapshot()
        .await?;
        Ok(())
    }

    /// Atomically swaps a backup file in as the live database,
    /// keeping the live database's ledger ID and clearing stale WAL sidecars.
    ///
    /// The candidate is copied to a sibling temp file on the same filesystem,
    /// stamped with the live database's ledger ID, and then atomically renamed
    /// over `db_path`. The restored database therefore stays in this ledger's
    /// pool, whatever ID the candidate carried: a legacy backup has none and a
    /// foreign one names another pool. When the live ID cannot be read (no
    /// file, no ID, or not a database), the candidate keeps its own.
    ///
    /// The copy is checked for a ledger again, because a pending restore runs
    /// some time after [`validate`](Self::validate) and the file can have
    /// changed since.
    ///
    /// The database is opened in WAL mode everywhere, so a `{db_path}-wal` /
    /// `{db_path}-shm` pair left over from the database being replaced would be
    /// replayed by SQLite's recovery on the next open, silently corrupting the
    /// freshly restored file. This removes those sidecars just before the
    /// rename.
    ///
    /// If any step before the rename fails, `db_path` is left untouched (the
    /// original database), never half-written, so an interrupted restore
    /// cannot corrupt the live database.
    ///
    /// The caller MUST ensure no live connection holds the database, which
    /// [`restore`](Self::restore) does.
    ///
    /// # Arguments
    ///
    /// * `candidate` - Path to the backup or ledger file to swap in. Changes
    ///   still in a `-wal` beside it are included.
    /// * `db_path` - Path of the live database file to overwrite.
    ///
    /// # Returns
    ///
    /// `()` on a successful swap.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::InvalidInput`] if `candidate` holds no ledger or
    /// keeps changing while it is read, or another [`BcError`] if the copy,
    /// the ID stamp, a sidecar removal (other
    /// than the sidecar being absent) or the rename fails.
    async fn swap_in(candidate: &Path, db_path: &Path) -> BcResult<()> {
        let live_id = read_file_ledger_id(db_path).await;
        let tmp = sibling(db_path, ".restore-tmp");
        let prepared = async {
            copy_ledger(candidate, &tmp).await?;
            match &live_id {
                Some(id) => stamp_ledger_id(&tmp, id).await,
                None => Ok(()),
            }
        }
        .await;
        if let Err(e) = prepared {
            drop(remove_with_sidecars(&tmp));
            return Err(e);
        }
        for suffix in ["-wal", "-shm"] {
            remove_if_present(&sibling(db_path, suffix))?;
        }
        std::fs::rename(&tmp, db_path)?;
        Ok(())
    }

    /// Creates a consistent snapshot of the database.
    ///
    /// Writes via `VACUUM INTO` to a temporary file, then atomically renames it
    /// into place. When `dest` is `None` the snapshot lands in this ledger's
    /// pool with a timestamped name, and the pool is rotated afterwards (which
    /// never prunes [`BackupKind::Manual`]); when `dest` is `Some`, it is
    /// written exactly there and rotation is skipped.
    ///
    /// # Arguments
    ///
    /// * `kind` - The [`BackupKind`]; sets the filename suffix and whether
    ///   rotation can prune it.
    /// * `dest` - Explicit output path, or `None` for this ledger's pool.
    ///
    /// # Returns
    ///
    /// A [`BackupRecord`] describing the written file.
    ///
    /// # Errors
    ///
    /// Returns [`BcError`] if the directory cannot be created, `VACUUM INTO`
    /// fails, or the rename fails.
    #[inline]
    pub async fn backup(&self, kind: BackupKind, dest: Option<&Path>) -> BcResult<BackupRecord> {
        if let Some(target) = dest {
            let stamp = jiff::ZonedDateTime::now().strftime(TS_FMT).to_string();
            self.vacuum_into(target).await?;
            return record_from(target.to_path_buf(), kind, &stamp);
        }
        let record = self.write_managed_snapshot(kind).await?;
        self.rotate()?;
        Ok(record)
    }

    /// Writes a pre-restore safety snapshot into this ledger's pool WITHOUT
    /// applying rotation.
    ///
    /// Rotation is deliberately skipped: a restore's candidate is itself a file
    /// in this pool, and rotating while inserting this snapshot could
    /// prune the very backup being restored. If the pool holds
    /// `retain_count` pre-restore snapshots and the user restores the oldest one
    /// to undo a restore, a rotating snapshot would push the count over the limit
    /// and delete that oldest file — the candidate — before the swap ever runs.
    /// Skipping rotation keeps the candidate intact; any resulting over-count
    /// is reconciled by the next ordinary [`backup`](Self::backup) call.
    ///
    /// # Returns
    ///
    /// A [`BackupRecord`] describing the written safety snapshot.
    ///
    /// # Errors
    ///
    /// Returns [`BcError`] if the directory cannot be created, `VACUUM INTO`
    /// fails, or the rename fails.
    async fn pre_restore_snapshot(&self) -> BcResult<BackupRecord> {
        self.write_managed_snapshot(BackupKind::PreRestore).await
    }

    /// Writes a timestamped snapshot into this ledger's pool and returns its
    /// record, WITHOUT applying rotation.
    async fn write_managed_snapshot(&self, kind: BackupKind) -> BcResult<BackupRecord> {
        let stamp = jiff::ZonedDateTime::now().strftime(TS_FMT).to_string();
        let dir = self.pool_dir();
        std::fs::create_dir_all(&dir)?;
        let target = dir.join(format!("{stamp}.{}.sqlite", kind.suffix()));
        self.vacuum_into(&target).await?;
        record_from(target, kind, &stamp)
    }

    /// Runs `VACUUM INTO` to `target` via a temp file + atomic rename.
    async fn vacuum_into(&self, target: &Path) -> BcResult<()> {
        let tmp = target.with_extension("tmp");
        // A stale temp from an interrupted run would make VACUUM INTO fail.
        drop(std::fs::remove_file(&tmp));
        // VACUUM INTO takes a string literal; single-quote-escape the path.
        let escaped = tmp.to_string_lossy().replace('\'', "''");
        // The escaped path is the only interpolated value; it is not user-controlled
        // SQL, so asserting safety here is sound.
        sqlx::query(sqlx::AssertSqlSafe(format!("VACUUM INTO '{escaped}'")))
            .execute(&self.pool)
            .await?;
        std::fs::rename(&tmp, target)?;
        Ok(())
    }

    /// Lists this ledger's managed backups, newest-first.
    ///
    /// Only files of the form `{stamp}.{kind}.sqlite` in
    /// [`pool_dir`](Self::pool_dir) are returned.
    ///
    /// # Errors
    ///
    /// Returns [`BcError`] if the directory cannot be read.
    #[inline]
    pub fn list(&self) -> BcResult<Vec<BackupRecord>> {
        let mut out = Vec::new();
        let dir = self.pool_dir();
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            // A not-yet-created backup dir simply has no backups.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
            Err(e) => return Err(e.into()),
        };
        for entry_result in entries {
            let dir_entry = entry_result?;
            let path = dir_entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if let Some(rec) = parse_record(&path, name) {
                out.push(rec);
            }
        }
        out.sort_by_key(|rec| core::cmp::Reverse(rec.created_at));
        Ok(out)
    }

    /// Test-only helper: write a snapshot with an explicit timestamp string.
    #[cfg(test)]
    #[cfg_attr(coverage_nightly, coverage(off))]
    async fn write_snapshot_for_test(&self, kind: BackupKind, stamp: &str) -> BcResult<()> {
        let dir = self.pool_dir();
        std::fs::create_dir_all(&dir)?;
        let target = dir.join(format!("{stamp}.{}.sqlite", kind.suffix()));
        self.vacuum_into(&target).await
    }

    /// Validates that `candidate` is a real, migratable BorrowChecker database.
    ///
    /// Works on a temporary copy, so the caller's file is never mutated. The
    /// copy must hold a ledger before any migration runs, because migrating an
    /// empty file creates an empty ledger.
    ///
    /// # Arguments
    ///
    /// * `candidate` - Path to the backup or ledger file to validate. Changes
    ///   still in a `-wal` beside it are included.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::InvalidInput`] if the file holds no ledger or keeps
    /// changing while it is read, or another [`BcError`] if it cannot be copied, opened or migrated.
    #[inline]
    pub async fn validate(candidate: &Path) -> BcResult<()> {
        let dir = tempfile::TempDir::new()?;
        let tmp = dir.path().join("candidate.sqlite");
        copy_ledger(candidate, &tmp).await?;
        crate::open_db_at(&tmp).await?.close().await;
        Ok(())
    }

    /// Applies the retention policy to each automatic kind independently,
    /// deleting backups that satisfy neither the count nor the age limit
    /// within their kind (see [`prune_indices`]). Kinds that are not
    /// [`is_rotated`](BackupKind::is_rotated), which is only `Manual`, are
    /// never pruned.
    ///
    /// # Errors
    ///
    /// Returns [`BcError`] if the directory cannot be read or a file cannot be
    /// deleted.
    #[inline]
    pub fn rotate(&self) -> BcResult<()> {
        let records = self.list()?;
        let policy = self.current_policy();
        let now = jiff::ZonedDateTime::now();
        let mut kinds: Vec<BackupKind> = records
            .iter()
            .map(|r| r.kind)
            .filter(|kind| kind.is_rotated())
            .collect();
        kinds.sort_by_key(|kind| kind.suffix());
        kinds.dedup();
        for kind in kinds {
            // `list` is newest-first, so each filtered group is too.
            let group: Vec<&BackupRecord> = records.iter().filter(|r| r.kind == kind).collect();
            let ages: Vec<i64> = group.iter().map(|r| age_days(&now, r.created_at)).collect();
            for i in prune_indices(&ages, policy.retain_count, policy.retain_days) {
                if let Some(record) = group.get(i) {
                    std::fs::remove_file(&record.path)?;
                }
            }
        }
        Ok(())
    }

    /// Deletes one backup from this ledger's pool.
    ///
    /// `file_name` must be a bare `{stamp}.{kind}.sqlite` name. It is resolved
    /// only inside [`pool_dir`](Self::pool_dir), so legacy root files and other
    /// ledgers' backups are unreachable. Any kind may be deleted; this is the
    /// only way a manual backup goes away.
    ///
    /// # Arguments
    ///
    /// * `file_name` - The backup's file name, as listed.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::InvalidInput`] if `file_name` is not a bare managed
    /// backup name, [`BcError::NotFound`] if no such backup exists in the pool,
    /// or another [`BcError`] if the file cannot be removed.
    #[inline]
    pub fn delete(&self, file_name: &str) -> BcResult<()> {
        let bare = Path::new(file_name).file_name().and_then(|n| n.to_str()) == Some(file_name);
        let managed = file_name
            .strip_suffix(".sqlite")
            .and_then(|rest| rest.rsplit_once('.'))
            .is_some_and(|(stamp, suffix)| {
                BackupKind::from_suffix(suffix).is_some()
                    && jiff::civil::DateTime::strptime(TS_FMT, stamp).is_ok()
            });
        if !(bare && managed) {
            return Err(BcError::InvalidInput(format!(
                "not a backup file name: {file_name:?}"
            )));
        }
        let path = self.pool_dir().join(file_name);
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Err(BcError::NotFound(format!("backup {file_name}")))
            }
            Err(e) => Err(e.into()),
        }
    }

    /// Gives the database a fresh ledger ID, so later backups start a new pool.
    ///
    /// Run on a hand-made copy of a database, which otherwise shares its
    /// source's pool. No files move: the old pool stays under the old ID.
    ///
    /// # Returns
    ///
    /// The old and new ledger IDs.
    ///
    /// # Errors
    ///
    /// Returns [`BcError`] if the `meta` write fails.
    #[inline]
    pub async fn rekey(&self) -> BcResult<(LedgerId, LedgerId)> {
        let old = self.ledger_id();
        let new = LedgerId::new();
        crate::ledger::replace(&self.pool, &new).await?;
        match self.ledger_id.lock() {
            Ok(mut guard) => *guard = new.clone(),
            Err(poisoned) => *poisoned.into_inner() = new.clone(),
        }
        Ok((old, new))
    }
}

/// Appends `suffix` to `path`'s file name.
fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

/// Removes `path`, treating an absent file as success.
fn remove_if_present(path: &Path) -> BcResult<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

/// Removes `path` and its `-wal` / `-shm` sidecars, treating absent files as
/// success.
fn remove_with_sidecars(path: &Path) -> BcResult<()> {
    remove_if_present(path)?;
    for suffix in ["-wal", "-shm"] {
        remove_if_present(&sibling(path, suffix))?;
    }
    Ok(())
}

/// Opens a single-connection pool on an existing file without migrating it.
async fn open_existing(path: &Path, journal: SqliteJournalMode) -> BcResult<SqlitePool> {
    let opts = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(false)
        .journal_mode(journal);
    Ok(SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(opts)
        .await?)
}

/// Reads the ledger ID stored in the database file at `path`.
///
/// Returns `None` when the file is missing, is not a database, or carries no
/// valid ID; each failure is logged at `warn` except a missing file. Closing
/// the connection checkpoints the live WAL into the main file.
async fn read_file_ledger_id(path: &Path) -> Option<LedgerId> {
    if !path.exists() {
        return None;
    }
    let result = async {
        let pool = open_existing(path, SqliteJournalMode::Wal).await?;
        let id = crate::ledger::read(&pool).await;
        pool.close().await;
        id
    }
    .await;
    result
        .inspect_err(|e| {
            tracing::warn!(
                path = %path.display(),
                error = %e,
                "could not read the live ledger ID; the restored database keeps its own"
            );
        })
        .ok()
        .flatten()
}

/// How often [`copy_ledger`] reads a file that changes under it.
const COPY_ATTEMPTS: u32 = 5;

/// Pause between those attempts.
const COPY_RETRY: core::time::Duration = core::time::Duration::from_millis(100);

/// Copies the ledger in `candidate` to the single file `copy`, with everything
/// committed to a `-wal` beside it.
///
/// Only reads the candidate's files. SQLite would write to them: opening a
/// database updates its `-shm`, and closing it can checkpoint its `-wal`.
///
/// # Arguments
///
/// * `candidate` - The backup or ledger file to copy. Another process may have
///   it open.
/// * `copy` - The file to write, replacing it and its sidecars. It is left in
///   rollback-journal mode with no sidecars, unmigrated.
///
/// # Errors
///
/// Returns [`BcError::InvalidInput`] if the candidate holds no ledger or no
/// consistent copy could be made, or another [`BcError`] if a file cannot be
/// read or written.
async fn copy_ledger(candidate: &Path, copy: &Path) -> BcResult<()> {
    // SQLite keeps the sidecars beside a symlink's target.
    let source = std::fs::canonicalize(candidate)?;
    for attempt in 0..COPY_ATTEMPTS {
        if attempt > 0 {
            tokio::time::sleep(COPY_RETRY).await;
        }
        remove_with_sidecars(copy)?;
        if copy_unchanged(&source, copy)? {
            return require_ledger(copy, candidate).await;
        }
    }
    Err(BcError::InvalidInput(format!(
        "{} is part-way through a change. Close whatever has it open and try again",
        candidate.display()
    )))
}

/// Copies the database file `source` and its `-wal`, and reports whether the
/// two copies belong together.
///
/// A checkpoint between the two copies would tear the pair. Both files are
/// therefore read a second time. If neither differs from its copy, the pair is
/// what was on disk at the moment between the readings, and SQLite recovers
/// every committed transaction from the files of any single moment.
///
/// A rollback journal means the main file holds a half-written transaction.
fn copy_unchanged(source: &Path, copy: &Path) -> BcResult<bool> {
    let journal = sibling(source, "-journal");
    let (source_wal, copied_wal) = (sibling(source, "-wal"), sibling(copy, "-wal"));
    if journal.try_exists()? {
        return Ok(false);
    }
    std::fs::copy(source, copy)?;
    // SQLite replays any `-wal` it finds, even one left by a database that was
    // since replaced. A file outside WAL mode cannot own one.
    let wal_mode = is_wal_mode(copy)?;
    let has_wal = wal_mode && present(std::fs::copy(&source_wal, &copied_wal))?.is_some();
    let wal_unchanged = if has_wal {
        present(same_contents(&source_wal, &copied_wal))?.unwrap_or(false)
    } else {
        !wal_mode || !source_wal.try_exists()?
    };
    Ok(wal_unchanged && same_contents(source, copy)? && !journal.try_exists()?)
}

/// Turns the error for an absent file into `None`.
fn present<T>(result: std::io::Result<T>) -> std::io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Whether the header of the database file at `path` selects WAL mode.
///
/// SQLite writes the header before it creates a `-wal`, and removes the `-wal`
/// before it changes the header back.
fn is_wal_mode(path: &Path) -> std::io::Result<bool> {
    let mut header = Vec::new();
    File::open(path)?.take(20).read_to_end(&mut header)?;
    // Byte 19 is the read version of the file format.
    Ok(header.get(19) == Some(&2))
}

/// Whether two files hold the same bytes.
fn same_contents(left_path: &Path, right_path: &Path) -> std::io::Result<bool> {
    const CHUNK: u64 = 64 * 1024;
    let (mut left_file, mut right_file) = (File::open(left_path)?, File::open(right_path)?);
    let (mut left, mut right) = (Vec::new(), Vec::new());
    loop {
        left.clear();
        right.clear();
        left_file.by_ref().take(CHUNK).read_to_end(&mut left)?;
        right_file.by_ref().take(CHUNK).read_to_end(&mut right)?;
        if left != right {
            return Ok(false);
        }
        if left.is_empty() {
            return Ok(true);
        }
    }
}

/// Checks that a copy of a restore candidate holds a ledger, without migrating
/// it.
///
/// Every migrated ledger, however old, has the tables this looks for. Opening
/// the copy outside WAL mode merges its `-wal` into it and removes the
/// sidecars.
///
/// # Arguments
///
/// * `copy` - The copy to open.
/// * `candidate` - The file it was copied from, which the error names.
///
/// # Errors
///
/// Returns [`BcError::InvalidInput`] if the file is not a database or lacks
/// those tables, or [`BcError::Database`] if it cannot be read.
async fn require_ledger(copy: &Path, candidate: &Path) -> BcResult<()> {
    let result = async {
        let pool = open_existing(copy, SqliteJournalMode::Delete).await?;
        let found = sqlx::query_scalar::<_, bool>(
            "SELECT count(*) = 3 FROM sqlite_master \
             WHERE type = 'table' AND name IN ('_sqlx_migrations', 'events', 'meta')",
        )
        .fetch_one(&pool)
        .await;
        pool.close().await;
        Ok(found?)
    }
    .await;
    let is_ledger = match result {
        Err(BcError::Database(e)) if is_not_a_database(&e) => false,
        other => other?,
    };
    if is_ledger {
        Ok(())
    } else {
        Err(BcError::InvalidInput(format!(
            "{} does not hold a BorrowChecker ledger",
            candidate.display()
        )))
    }
}

/// Whether `error` is SQLite's `SQLITE_NOTADB`.
fn is_not_a_database(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(sqlx::error::DatabaseError::code)
        .is_some_and(|code| code == "26")
}

/// Overwrites the ledger ID of the database file at `path`.
///
/// The file is left in rollback-journal mode with no sidecars; the next WAL
/// open switches it back.
async fn stamp_ledger_id(path: &Path, id: &LedgerId) -> BcResult<()> {
    let pool = open_existing(path, SqliteJournalMode::Delete).await?;
    let result = crate::ledger::replace(&pool, id).await;
    pool.close().await;
    result
}

/// Whole-days age of `created_at` (local civil time) relative to `now`.
///
/// If `created_at` cannot be resolved to a zoned instant (e.g. it falls in a DST
/// gap) this returns `0` — treating the backup as newest so the age rule never
/// prunes it. This is a deliberate keep-on-uncertainty policy: an undatable
/// backup is never a prune candidate. The failure is logged at `warn`.
fn age_days(now: &jiff::ZonedDateTime, created_at: jiff::civil::DateTime) -> i64 {
    let Ok(created_zoned) = created_at.to_zoned_datetime(now.time_zone().clone()) else {
        tracing::warn!(
            %created_at,
            "could not resolve backup timestamp to a zoned instant; treating as newest to avoid pruning an undatable backup"
        );
        return 0;
    };
    let secs = now
        .timestamp()
        .duration_since(created_zoned.timestamp())
        .as_secs();
    #[expect(
        clippy::integer_division,
        clippy::integer_division_remainder_used,
        reason = "converting whole seconds to whole days is an intentional floor division"
    )]
    let days = secs / 86_400;
    days
}

/// Builds a [`BackupRecord`] for a just-written file from its path, kind and the
/// timestamp string used in its name.
fn record_from(path: PathBuf, kind: BackupKind, stamp: &str) -> BcResult<BackupRecord> {
    let size_bytes = std::fs::metadata(&path)?.len();
    let created_at = jiff::civil::DateTime::strptime(TS_FMT, stamp)
        .map_err(|e| BcError::BadData(format!("bad timestamp: {e}")))?;
    Ok(BackupRecord {
        path,
        kind,
        created_at,
        size_bytes,
    })
}

/// Parses a [`BackupRecord`] from a filename of the managed form.
fn parse_record(path: &Path, name: &str) -> Option<BackupRecord> {
    let rest = name.strip_suffix(".sqlite")?;
    let (stamp, suffix) = rest.rsplit_once('.')?;
    let kind = BackupKind::from_suffix(suffix)?;
    let created_at = jiff::civil::DateTime::strptime(TS_FMT, stamp).ok()?;
    let size_bytes = std::fs::metadata(path).ok()?.len();
    Some(BackupRecord {
        path: path.to_path_buf(),
        kind,
        created_at,
        size_bytes,
    })
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use std::path::PathBuf;

    use pretty_assertions::assert_eq;
    use pretty_assertions::assert_ne;
    use rstest::rstest;
    use sqlx::SqlitePool;
    use sqlx::migrate::Migrator;
    use sqlx::sqlite::SqliteConnectOptions;

    use super::prune_indices;
    use crate::BackupKind;
    use crate::BackupPolicy;

    /// Builds a Service over a fresh on-disk DB in `dir`, returning (service, `db_path`).
    async fn service_in(dir: &std::path::Path) -> (super::Service, PathBuf) {
        let db_path = dir.join("db.sqlite");
        let svc = service_at(&db_path, dir.join("backups"), Some(5)).await;
        (svc, db_path)
    }

    /// Builds a Service over a fresh DB at `db_path` backing up under `root`.
    async fn service_at(
        db_path: &std::path::Path,
        root: PathBuf,
        retain_count: Option<u32>,
    ) -> super::Service {
        let pool = crate::open_db_at(db_path).await.expect("open db");
        let id = crate::ensure_ledger_id(&pool).await.expect("ledger id");
        let policy = BackupPolicy::new(root, retain_count, None, true);
        super::Service::new(pool, db_path.to_path_buf(), id, policy)
    }

    #[rstest]
    #[case::manual(BackupKind::Manual, false)]
    #[case::pre_migration(BackupKind::PreMigration, true)]
    #[case::pre_restore(BackupKind::PreRestore, true)]
    #[case::pre_import(BackupKind::PreImport, true)]
    #[case::pre_discard(BackupKind::PreDiscard, true)]
    fn only_manual_backups_are_exempt_from_rotation(
        #[case] kind: BackupKind,
        #[case] rotated: bool,
    ) {
        assert_eq!(kind.is_rotated(), rotated);
    }

    #[test]
    fn pre_import_kind_round_trips_through_its_suffix() {
        assert_eq!(BackupKind::PreImport.suffix(), "pre-import");
        assert_eq!(
            BackupKind::from_suffix("pre-import"),
            Some(BackupKind::PreImport)
        );
    }

    #[test]
    fn the_pre_discard_kind_round_trips_through_its_suffix() {
        assert_eq!(BackupKind::PreDiscard.suffix(), "pre-discard");
        assert_eq!(
            BackupKind::from_suffix("pre-discard"),
            Some(BackupKind::PreDiscard)
        );
    }

    #[tokio::test]
    async fn two_ledgers_under_one_root_never_see_or_prune_each_other() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("backups");
        let a = service_at(&dir.path().join("a.sqlite"), root.clone(), Some(1)).await;
        let b = service_at(&dir.path().join("b.sqlite"), root, Some(1)).await;

        a.backup(BackupKind::PreImport, None).await.expect("a1");
        b.backup(BackupKind::PreImport, None).await.expect("b1");
        b.backup(BackupKind::PreImport, None).await.expect("b2");

        assert_eq!(a.list().expect("a list").len(), 1, "b's rotation spared a");
        assert_eq!(b.list().expect("b list").len(), 1);
        assert_ne!(a.pool_dir(), b.pool_dir());
    }

    #[tokio::test]
    async fn snapshots_land_in_the_ledger_pool() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (svc, _db) = service_in(dir.path()).await;

        let rec = svc.backup(BackupKind::Manual, None).await.expect("backup");

        assert_eq!(
            rec.path.parent(),
            Some(
                dir.path()
                    .join("backups")
                    .join(svc.ledger_id().to_string())
                    .as_path()
            )
        );
    }

    #[tokio::test]
    async fn a_legacy_root_file_is_never_listed_or_rotated() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("backups");
        std::fs::create_dir_all(&root).expect("mkdir");
        let legacy = root.join("20250101-000000000.pre-import.sqlite");
        std::fs::write(&legacy, b"legacy").expect("legacy");
        let svc = service_at(&dir.path().join("db.sqlite"), root, Some(1)).await;

        svc.backup(BackupKind::PreImport, None).await.expect("b1");
        svc.backup(BackupKind::PreImport, None).await.expect("b2");

        assert!(legacy.exists(), "rotation must not touch the root");
        assert_eq!(svc.list().expect("list").len(), 1);
    }

    #[tokio::test]
    async fn backup_produces_openable_copy() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (svc, _db) = service_in(dir.path()).await;

        let rec = svc.backup(BackupKind::Manual, None).await.expect("backup");
        assert!(rec.path.exists(), "backup file should exist");
        assert_eq!(rec.kind, BackupKind::Manual);
        assert!(rec.size_bytes > 0);

        // The copy opens and has the schema (events table exists).
        let pool2 = crate::open_db_at(&rec.path).await.expect("reopen backup");
        let n: (i64,) = sqlx::query_as("SELECT count(*) FROM events")
            .fetch_one(&pool2)
            .await
            .expect("events table present in backup");
        assert_eq!(n.0, 0);
    }

    #[tokio::test]
    async fn list_returns_backups_newest_first() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (svc, _db) = service_in(dir.path()).await;
        // Two backups with distinct filenames (inject timestamps directly).
        svc.write_snapshot_for_test(BackupKind::PreMigration, "20260101-000000000")
            .await
            .expect("snap1");
        svc.write_snapshot_for_test(BackupKind::Manual, "20260601-000000000")
            .await
            .expect("snap2");

        let list = svc.list().expect("list");
        assert_eq!(list.len(), 2);
        assert_eq!(
            list.first().expect("first backup").kind,
            BackupKind::Manual,
            "June backup is newest"
        );
        assert_eq!(
            list.get(1).expect("second backup").kind,
            BackupKind::PreMigration
        );
    }

    /// Retention policy cases for [`prune_indices`], covering both limits unset,
    /// count-only, age-only, and the two union scenarios (delete only when a
    /// backup is beyond both limits, and the age rule rescuing an old backup that
    /// is beyond the count limit).
    #[rstest]
    // both limits unset ⇒ keep all.
    #[case(&[0, 10, 100, 400], None, None, vec![])]
    // keep 2 newest ⇒ delete indices 2 and 3 (ages ignored).
    #[case(&[0, 1, 500, 9000], Some(2), None, vec![2, 3])]
    // keep < 90 days ⇒ delete the 100- and 400-day-old ones.
    #[case(&[0, 10, 100, 400], None, Some(90), vec![2, 3])]
    // count=2, days=90: only backups beyond BOTH limits are deleted.
    #[case(&[0, 10, 100, 400], Some(2), Some(90), vec![2, 3])]
    // count=1, days=90: index 1 (10d) is beyond count but within age ⇒ kept.
    #[case(&[0, 10, 100], Some(1), Some(90), vec![2])]
    fn prune_indices_cases(
        #[case] ages_days: &[i64],
        #[case] retain_count: Option<u32>,
        #[case] retain_days: Option<u32>,
        #[case] expected: Vec<usize>,
    ) {
        assert_eq!(
            prune_indices(ages_days, retain_count, retain_days),
            expected
        );
    }

    /// What a restore candidate holds.
    #[derive(Debug, Clone, Copy)]
    enum Candidate {
        /// A backup this version wrote.
        Backup,
        /// A ledger with only the first migration applied.
        OlderVersion,
        /// Zero bytes, which SQLite reads as a new database.
        Empty,
        /// Another program's SQLite database.
        OtherProgram,
        /// Bytes that are not a SQLite database.
        NotADatabase,
    }

    /// Writes a candidate of the given kind to `path`.
    async fn write_candidate(kind: Candidate, path: &std::path::Path) {
        let raw = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true);
        match kind {
            Candidate::Backup => {
                let source = path.with_extension("source");
                service_at(&source, path.with_extension("backups"), None)
                    .await
                    .backup(BackupKind::Manual, Some(path))
                    .await
                    .expect("backup");
            }
            Candidate::OlderVersion => {
                let first = crate::db::MIGRATOR.iter().take(1).cloned().collect();
                let pool = SqlitePool::connect_with(raw).await.expect("create");
                Migrator::with_migrations(first)
                    .run(&pool)
                    .await
                    .expect("apply the first migration");
                pool.close().await;
            }
            Candidate::OtherProgram => {
                let pool = SqlitePool::connect_with(raw).await.expect("create");
                sqlx::query("CREATE TABLE recipes (title TEXT)")
                    .execute(&pool)
                    .await
                    .expect("create table");
                pool.close().await;
            }
            Candidate::Empty => std::fs::write(path, b"").expect("write"),
            Candidate::NotADatabase => std::fs::write(path, b"not a database").expect("write"),
        }
    }

    #[rstest]
    #[case::backup(Candidate::Backup, true)]
    #[case::older_version(Candidate::OlderVersion, true)]
    #[case::empty(Candidate::Empty, false)]
    #[case::other_program(Candidate::OtherProgram, false)]
    #[case::not_a_database(Candidate::NotADatabase, false)]
    #[tokio::test]
    async fn validate_accepts_only_a_ledger(#[case] kind: Candidate, #[case] accepted: bool) {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("candidate.sqlite");
        write_candidate(kind, &path).await;

        let result = crate::BackupService::validate(&path).await;

        let expected = if accepted {
            Ok(())
        } else {
            Err(format!(
                "invalid input: {} does not hold a BorrowChecker ledger",
                path.display()
            ))
        };
        assert_eq!(result.map_err(|e| e.to_string()), expected);
    }

    /// Where the ledger at a restore candidate's path keeps its second tag.
    #[derive(Debug, Clone, Copy)]
    enum Wal {
        /// The schema and both tags are only in the `-wal`.
        HoldsEverything,
        /// The first tag is in the main file, the second only in the `-wal`.
        HoldsTheSecondTag,
        /// The main file is a backup of the first tag, put over a ledger whose
        /// `-wal` stayed behind.
        BelongsToAReplacedLedger,
    }

    /// Adds a tag called `name`.
    async fn add_tag(pool: &SqlitePool, name: &str) {
        sqlx::query("INSERT INTO tags (id, name, created_at) VALUES (?1, ?1, '2026-01-01')")
            .bind(name)
            .execute(pool)
            .await
            .expect("insert tag");
    }

    /// Writes a ledger with an unfinished `-wal` to `dir`, as a process that
    /// exits without closing it leaves it, and returns its path.
    async fn ledger_with_wal(dir: &std::path::Path, wal: Wal) -> PathBuf {
        let live = dir.join("live.sqlite");
        let candidate = dir.join("candidate.sqlite");
        let svc = service_at(&live, dir.join("backups"), None).await;
        add_tag(&svc.pool, "first").await;
        match wal {
            Wal::HoldsEverything => {}
            Wal::HoldsTheSecondTag => {
                sqlx::query("PRAGMA wal_checkpoint(FULL)")
                    .execute(&svc.pool)
                    .await
                    .expect("checkpoint");
            }
            Wal::BelongsToAReplacedLedger => {
                svc.backup(BackupKind::Manual, Some(&candidate))
                    .await
                    .expect("backup");
            }
        }
        add_tag(&svc.pool, "second").await;
        if !matches!(wal, Wal::BelongsToAReplacedLedger) {
            std::fs::copy(&live, &candidate).expect("copy main file");
        }
        for suffix in ["-wal", "-shm"] {
            std::fs::copy(
                crate::backup::sibling(&live, suffix),
                crate::backup::sibling(&candidate, suffix),
            )
            .expect("copy sidecar");
        }
        svc.close_pool().await;
        candidate
    }

    #[rstest]
    #[case::all_in_the_wal(Wal::HoldsEverything, &["first", "second"])]
    #[case::partly_checkpointed(Wal::HoldsTheSecondTag, &["first", "second"])]
    #[case::stale_wal(Wal::BelongsToAReplacedLedger, &["first"])]
    #[tokio::test]
    async fn a_restore_includes_what_the_candidate_committed_to_its_wal(
        #[case] wal: Wal,
        #[case] restored: &[&str],
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let candidate = ledger_with_wal(dir.path(), wal).await;
        let source_files = || {
            ["", "-wal", "-shm"].map(|suffix| {
                std::fs::read(crate::backup::sibling(&candidate, suffix)).expect("source file")
            })
        };
        let before = source_files();
        let db_path = dir.path().join("db.sqlite");
        crate::open_db_at(&db_path)
            .await
            .expect("live ledger")
            .close()
            .await;

        crate::BackupService::validate(&candidate)
            .await
            .expect("validate");
        crate::BackupService::swap_in(&candidate, &db_path)
            .await
            .expect("swap");

        assert!(before == source_files(), "the source files are unchanged");
        assert!(!crate::backup::sibling(&db_path, "-wal").exists());
        let pool = crate::open_db_at(&db_path).await.expect("open restored");
        let tags: Vec<String> = sqlx::query_scalar("SELECT name FROM tags ORDER BY name")
            .fetch_all(&pool)
            .await
            .expect("tags");
        assert_eq!(tags, restored);
    }

    #[tokio::test]
    async fn validate_refuses_a_file_with_a_transaction_half_written() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("candidate.sqlite");
        write_candidate(Candidate::Backup, &path).await;
        std::fs::write(crate::backup::sibling(&path, "-journal"), b"journal").expect("write");

        let refused = crate::BackupService::validate(&path).await;

        assert!(
            matches!(&refused, Err(crate::BcError::InvalidInput(why)) if why.contains("part-way")),
            "{refused:?}"
        );
    }

    #[tokio::test]
    async fn rotate_keeps_newest_count() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("db.sqlite");
        let svc = service_at(&db_path, dir.path().join("backups"), Some(2)).await;
        for stamp in [
            "20260101-000000000",
            "20260201-000000000",
            "20260301-000000000",
        ] {
            svc.write_snapshot_for_test(BackupKind::PreMigration, stamp)
                .await
                .expect("snap");
        }
        svc.rotate().expect("rotate");
        let list = svc.list().expect("list");
        assert_eq!(list.len(), 2, "only the 2 newest survive");
        assert_eq!(
            list.first().expect("first backup").created_at.to_string(),
            "2026-03-01T00:00:00"
        );
        assert_eq!(
            list.get(1).expect("second backup").created_at.to_string(),
            "2026-02-01T00:00:00"
        );
    }

    #[tokio::test]
    async fn backup_rotates_when_over_managed_count_limit() {
        let dir = tempfile::tempdir().expect("tempdir");
        let svc = service_at(
            &dir.path().join("db.sqlite"),
            dir.path().join("backups"),
            Some(1),
        )
        .await;

        svc.write_snapshot_for_test(BackupKind::PreImport, "20260101-000000000")
            .await
            .expect("snap1");
        svc.backup(BackupKind::PreImport, None)
            .await
            .expect("backup2");

        let list = svc.list().expect("list");
        assert_eq!(
            list.len(),
            1,
            "managed backup() call should trigger rotation"
        );
        assert_ne!(
            list.first().expect("first").created_at.to_string(),
            "2026-01-01T00:00:00",
            "newest backup survives"
        );
    }

    #[tokio::test]
    async fn pre_restore_snapshot_does_not_rotate_out_candidate() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("db.sqlite");
        let svc = service_at(&db_path, dir.path().join("backups"), Some(1)).await;

        let b1 = svc
            .write_managed_snapshot(BackupKind::PreRestore)
            .await
            .expect("b1");
        svc.pre_restore_snapshot().await.expect("snapshot");

        assert!(
            b1.path.exists(),
            "candidate B1 must survive: pre_restore_snapshot must not rotate"
        );
        assert_eq!(svc.list().expect("list").len(), 2);

        svc.backup(BackupKind::Manual, None)
            .await
            .expect("ordinary backup");
        let pre_restores = svc
            .list()
            .expect("list")
            .into_iter()
            .filter(|r| r.kind == BackupKind::PreRestore)
            .count();
        assert_eq!(
            pre_restores, 1,
            "the next ordinary backup reconciles the over-count"
        );
    }

    #[tokio::test]
    async fn routine_imports_never_evict_manual_or_pre_migration() {
        let dir = tempfile::tempdir().expect("tempdir");
        let svc = service_at(
            &dir.path().join("db.sqlite"),
            dir.path().join("backups"),
            Some(5),
        )
        .await;
        svc.write_snapshot_for_test(BackupKind::Manual, "20250101-000000000")
            .await
            .expect("manual");
        svc.write_snapshot_for_test(BackupKind::PreMigration, "20250102-000000000")
            .await
            .expect("pre-migration");

        for _ in 0_u8..6_u8 {
            svc.backup(BackupKind::PreImport, None)
                .await
                .expect("import");
        }

        let kinds: Vec<BackupKind> = svc.list().expect("list").iter().map(|r| r.kind).collect();
        assert_eq!(
            kinds
                .iter()
                .filter(|k| **k == BackupKind::PreImport)
                .count(),
            5
        );
        assert!(kinds.contains(&BackupKind::Manual));
        assert!(kinds.contains(&BackupKind::PreMigration));
    }

    #[tokio::test]
    async fn manual_backups_are_never_rotated() {
        let dir = tempfile::tempdir().expect("tempdir");
        let svc = service_at(
            &dir.path().join("db.sqlite"),
            dir.path().join("backups"),
            Some(1),
        )
        .await;

        for _ in 0_u8..3_u8 {
            svc.backup(BackupKind::Manual, None).await.expect("manual");
        }

        assert_eq!(svc.list().expect("list").len(), 3);
    }

    #[rstest]
    #[case(BackupKind::PreMigration)]
    #[case(BackupKind::PreImport)]
    #[case(BackupKind::PreDiscard)]
    #[case(BackupKind::PreRestore)]
    #[tokio::test]
    async fn each_automatic_kind_keeps_its_own_count(#[case] kind: BackupKind) {
        let dir = tempfile::tempdir().expect("tempdir");
        let svc = service_at(
            &dir.path().join("db.sqlite"),
            dir.path().join("backups"),
            Some(2),
        )
        .await;
        for stamp in [
            "20260101-000000000",
            "20260201-000000000",
            "20260301-000000000",
        ] {
            svc.write_snapshot_for_test(kind, stamp)
                .await
                .expect("snap");
        }
        // Another kind's snapshots must not count against `kind`.
        let other = if kind == BackupKind::PreImport {
            BackupKind::PreDiscard
        } else {
            BackupKind::PreImport
        };
        for stamp in ["20260401-000000000", "20260501-000000000"] {
            svc.write_snapshot_for_test(other, stamp)
                .await
                .expect("other");
        }

        svc.rotate().expect("rotate");

        let list = svc.list().expect("list");
        assert_eq!(list.iter().filter(|r| r.kind == kind).count(), 2);
        assert_eq!(list.iter().filter(|r| r.kind == other).count(), 2);
    }

    #[tokio::test]
    async fn swap_in_leaves_db_intact_when_candidate_missing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("db.sqlite");
        std::fs::write(&db_path, b"original database bytes").expect("seed db");
        let missing = dir.path().join("does-not-exist.sqlite");

        assert!(
            super::Service::swap_in(&missing, &db_path).await.is_err(),
            "swap_in must fail when the candidate does not exist"
        );
        let after = std::fs::read(&db_path).expect("db still readable");
        assert_eq!(
            after, b"original database bytes",
            "failed swap must leave the original db untouched, never truncated"
        );
    }

    /// How a restore candidate's ledger ID differs from the live database's.
    #[derive(Debug, Clone, Copy)]
    enum CandidateId {
        /// The `ledger-id` row is deleted, as in a backup from before IDs.
        Stripped,
        /// The row names another ledger.
        Foreign,
    }

    #[rstest]
    #[case::stripped(CandidateId::Stripped)]
    #[case::foreign(CandidateId::Foreign)]
    #[tokio::test]
    async fn a_restore_keeps_the_live_ledger_id(#[case] candidate_id: CandidateId) {
        let dir = tempfile::tempdir().expect("tempdir");
        let (svc, db_path) = service_in(dir.path()).await;
        let original = svc.ledger_id();
        let candidate = dir.path().join("candidate.sqlite");
        svc.backup(BackupKind::Manual, Some(&candidate))
            .await
            .expect("backup");
        let candidate_pool = crate::open_db_at(&candidate).await.expect("open candidate");
        match candidate_id {
            CandidateId::Stripped => {
                sqlx::query("DELETE FROM meta WHERE key = 'ledger-id'")
                    .execute(&candidate_pool)
                    .await
                    .expect("strip");
            }
            CandidateId::Foreign => {
                crate::ledger::replace(&candidate_pool, &bc_models::LedgerId::new())
                    .await
                    .expect("foreign");
            }
        }
        candidate_pool.close().await;

        let snapshot = svc.pre_restore_snapshot().await.expect("pre-restore");
        svc.close_pool().await;
        super::Service::swap_in(&candidate, &db_path)
            .await
            .expect("swap");

        let pool = crate::open_db_with_backup(&db_path, &svc.current_policy(), &"AUD".into())
            .await
            .expect("reopen");
        assert_eq!(crate::ensure_ledger_id(&pool).await.expect("id"), original);
        let reopened = super::Service::new(pool, db_path, original, svc.current_policy());
        assert!(
            reopened
                .list()
                .expect("list")
                .iter()
                .any(|r| r.path == snapshot.path),
            "the pre-restore snapshot stays in the ledger's pool"
        );
    }

    #[tokio::test]
    async fn back_to_back_managed_backups_get_distinct_filenames() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (svc, _db) = service_in(dir.path()).await;

        // No injected timestamps: rely on sub-second filename uniqueness.
        svc.backup(BackupKind::Manual, None).await.expect("b1");
        svc.backup(BackupKind::Manual, None).await.expect("b2");

        let list = svc.list().expect("list");
        assert_eq!(list.len(), 2, "two distinct managed backups must be listed");
        assert_ne!(
            list.first().expect("first").path,
            list.get(1).expect("second").path,
            "back-to-back backups must have distinct filenames"
        );
    }

    #[tokio::test]
    async fn delete_removes_a_managed_backup_of_any_kind() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (svc, _db) = service_in(dir.path()).await;
        let rec = svc.backup(BackupKind::Manual, None).await.expect("backup");
        let name = rec
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .expect("name")
            .to_owned();

        svc.delete(&name).expect("delete");

        assert!(!rec.path.exists());
        assert_eq!(svc.list().expect("list").len(), 0, "the pool is empty");
    }

    #[rstest]
    #[case::parent("../20260101-000000000.manual.sqlite")]
    #[case::separator("sub/20260101-000000000.manual.sqlite")]
    #[case::absolute("/tmp/20260101-000000000.manual.sqlite")]
    #[case::not_a_backup("notes.txt")]
    #[case::empty("")]
    #[tokio::test]
    async fn delete_refuses_a_name_that_is_not_a_bare_backup_file(#[case] name: &str) {
        let dir = tempfile::tempdir().expect("tempdir");
        let (svc, _db) = service_in(dir.path()).await;

        let err = svc.delete(name).expect_err("must refuse");

        assert!(matches!(err, crate::BcError::InvalidInput(_)), "{err:?}");
    }

    #[tokio::test]
    async fn delete_of_a_missing_backup_is_not_found() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (svc, _db) = service_in(dir.path()).await;

        let err = svc
            .delete("20260101-000000000.manual.sqlite")
            .expect_err("absent");

        assert!(matches!(err, crate::BcError::NotFound(_)), "{err:?}");
    }

    #[tokio::test]
    async fn delete_cannot_reach_a_legacy_or_foreign_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("backups");
        let a = service_at(&dir.path().join("a.sqlite"), root.clone(), Some(5)).await;
        let b = service_at(&dir.path().join("b.sqlite"), root.clone(), Some(5)).await;
        let foreign = b.backup(BackupKind::Manual, None).await.expect("b backup");
        let foreign_name = foreign
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .expect("name")
            .to_owned();
        let legacy = root.join("20250101-000000000.manual.sqlite");
        std::fs::write(&legacy, b"legacy").expect("legacy");

        assert!(a.delete(&foreign_name).is_err());
        assert!(a.delete("20250101-000000000.manual.sqlite").is_err());
        assert!(foreign.path.exists());
        assert!(legacy.exists());
    }

    #[tokio::test]
    async fn rekey_sends_later_snapshots_to_a_new_pool_and_keeps_the_old_one() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (svc, _db) = service_in(dir.path()).await;
        let before = svc.backup(BackupKind::Manual, None).await.expect("before");
        let old_pool = svc.pool_dir();

        let (old, new) = svc.rekey().await.expect("rekey");
        let after = svc.backup(BackupKind::Manual, None).await.expect("after");

        assert_ne!(old, new);
        assert_eq!(svc.ledger_id(), new);
        assert_eq!(
            crate::ensure_ledger_id(&svc.pool).await.expect("stored"),
            new
        );
        assert!(before.path.exists(), "the old pool stays on disk");
        assert_eq!(before.path.parent(), Some(old_pool.as_path()));
        assert_eq!(after.path.parent(), Some(svc.pool_dir().as_path()));
        assert_eq!(
            svc.list().expect("list").len(),
            1,
            "only the new pool is listed"
        );
    }
}
