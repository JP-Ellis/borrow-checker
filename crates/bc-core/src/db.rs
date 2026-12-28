//! SQLite connection pool setup and shared database utilities.

use std::path::Path;

use bc_models::CommodityCode;
use sqlx::SqlitePool;
use sqlx::migrate::MigrateError;
use sqlx::migrate::Migrator;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::sqlite::SqliteJournalMode;
use sqlx::sqlite::SqliteSynchronous;

use crate::BackupKind;
use crate::BackupPolicy;
use crate::BackupService;
use crate::BcError;
use crate::BcResult;

/// The migrations bundled into this build.
pub(crate) static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

/// Opens (or creates) the SQLite database at `url` and runs all pending migrations.
///
/// Pass `"sqlite::memory:"` for an in-memory database (useful in tests).
///
/// Intended for in-memory / test use; production code should use [`open_db_at`].
///
/// # Errors
///
/// Returns [`BcError::Database`](crate::BcError::Database) if the pool
/// cannot be created or migrations fail.
#[inline]
pub async fn open_db(url: &str) -> BcResult<SqlitePool> {
    // Enable SQLite foreign-key enforcement per-connection.
    // NOTE: account_commodities and account_tags have FKs to commodities and tags.
    // Inserting into those join tables requires the referenced commodity/tag records
    // to already exist, so any test or service that inserts into those tables must
    // first insert the parent commodity or tag row.
    let opts = url
        .parse::<SqliteConnectOptions>()?
        .create_if_missing(true)
        .pragma("foreign_keys", "ON")
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal);

    let pool = SqlitePool::connect_with(opts).await?;

    migrate(&pool).await?;

    tracing::info!("database opened and migrations applied");
    Ok(pool)
}

/// Opens (or creates) the SQLite database at the given filesystem path and
/// runs all pending migrations.
///
/// Prefer this over [`open_db`] for production callers — it uses
/// [`SqliteConnectOptions::filename`] which handles platform path separators
/// correctly (avoids backslash issues on Windows).
///
/// # Arguments
///
/// * `path` - Filesystem path to the SQLite database file.
///
/// # Returns
///
/// A connected and migrated [`SqlitePool`].
///
/// # Errors
///
/// Returns [`BcError::Database`] if the pool cannot be created or migrations fail.
#[inline]
pub async fn open_db_at(path: &std::path::Path) -> BcResult<SqlitePool> {
    let opts = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .pragma("foreign_keys", "ON")
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal);

    let pool = SqlitePool::connect_with(opts).await?;
    migrate(&pool).await?;
    crate::ensure_ledger_id(&pool).await?;
    tracing::info!("database opened and migrations applied");
    Ok(pool)
}

/// Opens the database, taking an automatic snapshot before applying pending
/// migrations, then runs migrations and names the currency of each acquisition
/// cost stored without one.
///
/// The snapshot is taken only when all of the following hold: the policy has
/// `auto_pre_migration` enabled, the database file already existed and was
/// non-empty before this call, and there are migrations not yet applied. A fresh
/// or up-to-date database is never backed up here.
///
/// A failed upgrade leaves the old schema and data in place, so the snapshot
/// written by each retry is equivalent to the first.
///
/// # Arguments
///
/// * `path` - Filesystem path to the SQLite database file.
/// * `policy` - Backup directory and retention policy.
/// * `display` - The configured display currency.
///
/// # Returns
///
/// A connected and migrated [`SqlitePool`].
///
/// # Errors
///
/// Returns [`BcError::Database`](crate::BcError::Database) if the pool cannot be
/// created, the snapshot fails, or migrations fail.
#[inline]
pub async fn open_db_with_backup(
    path: &Path,
    policy: &BackupPolicy,
    display: &CommodityCode,
) -> BcResult<SqlitePool> {
    let pool = open_with_backup(path, policy, &MIGRATOR).await?;
    crate::cost_currency::complete(&pool, display).await?;
    Ok(pool)
}

/// Runs [`open_db_with_backup`] with the given migrations.
async fn open_with_backup(
    path: &Path,
    policy: &BackupPolicy,
    migrator: &Migrator,
) -> BcResult<SqlitePool> {
    let pre_existing = std::fs::metadata(path).is_ok_and(|m| m.len() > 0);

    let opts = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .pragma("foreign_keys", "ON")
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal);
    let pool = SqlitePool::connect_with(opts).await?;

    // Resolved before migrations so the pre-migration snapshot lands in the
    // pool of the ID this file will carry; persisted once `meta` exists.
    let ledger_id = crate::ledger::read(&pool).await?.unwrap_or_default();

    if policy.auto_pre_migration && pre_existing && has_pending_migrations(&pool, migrator).await? {
        let svc = BackupService::new(
            pool.clone(),
            path.to_path_buf(),
            ledger_id.clone(),
            policy.clone(),
        );
        svc.backup(BackupKind::PreMigration, None).await?;
        tracing::info!("pre-migration backup written");
    }

    run_migrations(&pool, migrator).await?;
    crate::ledger::persist(&pool, &ledger_id).await?;
    tracing::info!("database opened and migrations applied");
    Ok(pool)
}

/// Applies every pending bundled migration, or none of them.
///
/// # Errors
///
/// Returns [`BcError::Migration`] if a migration fails, or
/// [`BcError::Database`] if the write lock cannot be taken.
pub(crate) async fn migrate(pool: &SqlitePool) -> BcResult<()> {
    run_migrations(pool, &MIGRATOR).await
}

/// Applies every pending migration in `migrator` in one transaction.
///
/// `BEGIN IMMEDIATE` takes the write lock before the applied migrations are
/// read, so a concurrent upgrade waits and then finds nothing left to apply. An
/// up-to-date database is only validated, which needs no write lock.
///
/// # Errors
///
/// Returns [`BcError::Migration`] if a migration fails, opts out of
/// transactions or cannot be committed, or [`BcError::Database`] if the write
/// lock cannot be taken.
async fn run_migrations(pool: &SqlitePool, migrator: &Migrator) -> BcResult<()> {
    if let Some(migration) = migrator.iter().find(|m| m.no_tx) {
        return Err(MigrateError::Source(
            format!(
                "migration {} is marked `-- no-transaction`, but an upgrade runs in one transaction",
                migration.version
            )
            .into(),
        )
        .into());
    }
    if !has_pending_migrations(pool, migrator).await? {
        migrator.run(pool).await?;
        return Ok(());
    }
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    // `Migrator::run` calls this too. Borrowing the transaction through `run`
    // makes callers' futures fail to prove `Send`.
    migrator.run_direct(None, &mut *tx, false).await?;
    tx.commit().await.map_err(MigrateError::from)?;
    Ok(())
}

/// Returns `true` if any migration in `migrator` is absent from `_sqlx_migrations`
/// (or that table does not yet exist).
///
/// sqlx applies every absent migration, including one older than the newest
/// applied.
async fn has_pending_migrations(pool: &SqlitePool, migrator: &Migrator) -> BcResult<bool> {
    // Missing table (fresh DB) ⇒ everything is pending; treat query error as such.
    let applied: Vec<i64> = sqlx::query_scalar("SELECT version FROM _sqlx_migrations")
        .fetch_all(pool)
        .await
        .unwrap_or_default();
    Ok(migrator.iter().any(|m| !applied.contains(&m.version)))
}

// Schema tables (managed by migrations in ./migrations/):
//   events, accounts, commodities, account_commodities, tags, account_tags,
//   transactions, postings, transaction_tags, posting_tags,
//   balances (read-cache, deferred — computed live, not yet used),
//   meta (key-value settings store).
//
// import_profiles table: deferred to Milestone 2 (Format Compatibility).
// See DESIGN.md §4.2 and §5.3.

/// Serialises a serde-enabled unit enum to its canonical database string.
///
/// Uses the type's [`serde::Serialize`] implementation, which must produce a
/// JSON string value (i.e. a unit enum with `#[serde(rename_all = "...")]`).
///
/// # Arguments
///
/// * `val` - The enum value to serialise.
///
/// # Returns
///
/// The string representation as stored in the database (e.g. `"snake_case"`).
///
/// # Errors
///
/// Returns [`BcError::BadData`] if the serde output is not a plain string (future-proofing
/// against `#[non_exhaustive]` additions).
/// Returns [`BcError::Serialisation`] if serialisation itself fails.
#[inline]
pub(crate) fn to_db_str<T>(val: T) -> BcResult<String>
where
    T: serde::Serialize,
{
    match serde_json::to_value(val)? {
        serde_json::Value::String(s) => Ok(s),
        other @ (serde_json::Value::Null
        | serde_json::Value::Bool(_)
        | serde_json::Value::Number(_)
        | serde_json::Value::Array(_)
        | serde_json::Value::Object(_)) => Err(BcError::BadData(format!(
            "expected a string serde value, got: {other:?}"
        ))),
    }
}

/// Deserialises a serde-enabled unit enum from its canonical database string.
///
/// Uses the type's [`serde::Deserialize`] implementation.
///
/// # Arguments
///
/// * `s` - The string as stored in the database.
///
/// # Returns
///
/// The deserialised enum value.
///
/// # Errors
///
/// Returns [`BcError::Serialisation`] if the string is not recognised by the
/// type's deserialiser (e.g. unknown variant).
#[inline]
pub(crate) fn from_db_str<T>(s: &str) -> BcResult<T>
where
    T: serde::de::DeserializeOwned,
{
    serde_json::from_value(serde_json::Value::String(s.to_owned())).map_err(Into::into)
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use std::path::Path;

    use pretty_assertions::assert_eq;
    use sqlx::SqlSafeStr as _;
    use sqlx::migrate::Migration;
    use sqlx::migrate::MigrationType;
    use sqlx::migrate::Migrator;
    use sqlx::sqlite::SqliteConnectOptions;

    use crate::BackupPolicy;

    #[tokio::test]
    async fn pre_migration_backup_taken_when_migrations_pending() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("db.sqlite");
        let backups = dir.path().join("backups");

        // Seed a pre-existing, non-empty DB WITHOUT running BC migrations, so
        // "pending migrations" is a genuine migratable state (no _sqlx_migrations
        // table yet) rather than a re-run of already-applied, non-idempotent DDL.
        {
            let opts = sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&db_path)
                .create_if_missing(true);
            let pool = sqlx::SqlitePool::connect_with(opts)
                .await
                .expect("seed raw db");
            sqlx::query("CREATE TABLE seed_marker (x INTEGER)")
                .execute(&pool)
                .await
                .expect("create seed table");
            pool.close().await;
        }

        let policy = BackupPolicy::new(backups.clone(), Some(5), None, true);
        let pool = crate::open_db_with_backup(&db_path, &policy, &"AUD".into())
            .await
            .expect("open with backup");
        let id = crate::ensure_ledger_id(&pool).await.expect("ledger id");
        pool.close().await;

        let pool_dir = backups.join(id.to_string());
        let count = std::fs::read_dir(&pool_dir).map_or(0, core::iter::Iterator::count);
        assert_eq!(
            count, 1,
            "the pre-migration backup lands in the persisted ledger's pool"
        );
    }

    #[tokio::test]
    async fn no_backup_for_fresh_database() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("db.sqlite");
        let backups = dir.path().join("backups");
        let policy = BackupPolicy::new(backups.clone(), Some(5), None, true);

        let pool = crate::open_db_with_backup(&db_path, &policy, &"AUD".into())
            .await
            .expect("open fresh");
        pool.close().await;

        assert!(
            !backups.exists()
                || std::fs::read_dir(&backups).map_or(0, core::iter::Iterator::count) == 0,
            "a brand-new database has nothing to back up"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_migration_older_than_the_newest_applied_one_is_pending(pool: sqlx::SqlitePool) {
        sqlx::query(
            "UPDATE _sqlx_migrations SET version = 999912312359
             WHERE version = (SELECT min(version) FROM _sqlx_migrations)",
        )
        .execute(&pool)
        .await
        .expect("replace the oldest applied version with a later one");

        assert!(
            super::has_pending_migrations(&pool, &super::MIGRATOR)
                .await
                .expect("check")
        );
    }

    /// The bundled migrations followed by one migration per entry of `extra`.
    fn upgrade(extra: &[(&'static str, bool)]) -> Migrator {
        let added = (999_900_000_000..)
            .zip(extra)
            .map(|(version, &(sql, no_tx))| {
                Migration::new(
                    version,
                    "extra".into(),
                    MigrationType::Simple,
                    sql.into_sql_str(),
                    no_tx,
                )
            });
        Migrator::with_migrations(super::MIGRATOR.iter().cloned().chain(added).collect())
    }

    /// An upgrade that changes the schema and data, then fails.
    fn failing_upgrade() -> Migrator {
        upgrade(&[
            (
                "ALTER TABLE tags ADD COLUMN colour TEXT; UPDATE tags SET name = 'rewritten'",
                false,
            ),
            ("INSERT INTO no_such_table VALUES (1)", false),
        ])
    }

    /// Creates a current database holding one tag.
    async fn seed(path: &Path) {
        let pool = crate::open_db_at(path).await.expect("create db");
        sqlx::query("INSERT INTO tags (id, name, created_at) VALUES (?, ?, ?)")
            .bind("tag_a")
            .bind("groceries")
            .bind("2026-01-01T00:00:00Z")
            .execute(&pool)
            .await
            .expect("insert tag");
        pool.close().await;
    }

    /// The schema, applied migrations and tags of the database at `path`.
    async fn contents(path: &Path) -> Vec<(String, String)> {
        let pool = sqlx::SqlitePool::connect_with(SqliteConnectOptions::new().filename(path))
            .await
            .expect("open db");
        let rows = sqlx::query_as(
            "SELECT * FROM (SELECT name, coalesce(sql, '') FROM sqlite_master ORDER BY name)
             UNION ALL
             SELECT * FROM (SELECT CAST(version AS TEXT), hex(checksum) || installed_on || execution_time
                            FROM _sqlx_migrations ORDER BY version)
             UNION ALL
             SELECT * FROM (SELECT id, name FROM tags ORDER BY id)",
        )
        .fetch_all(&pool)
        .await
        .expect("read contents");
        pool.close().await;
        rows
    }

    #[tokio::test]
    async fn a_failed_upgrade_leaves_the_database_unchanged() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("db.sqlite");
        let policy = BackupPolicy::new(dir.path().join("backups"), Some(2), None, true);
        seed(&db_path).await;
        let before = contents(&db_path).await;

        super::open_with_backup(&db_path, &policy, &failing_upgrade())
            .await
            .expect_err("the second migration fails");

        assert_eq!(contents(&db_path).await, before);
    }

    #[tokio::test]
    async fn repeated_failed_upgrades_keep_a_pre_upgrade_backup() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("db.sqlite");
        let policy = BackupPolicy::new(dir.path().join("backups"), Some(2), None, true);
        seed(&db_path).await;
        let before = contents(&db_path).await;

        for _ in 0..4_u8 {
            super::open_with_backup(&db_path, &policy, &failing_upgrade())
                .await
                .expect_err("the second migration fails");
        }

        let pool = crate::open_db_at(&db_path)
            .await
            .expect("the old version opens");
        let id = crate::ensure_ledger_id(&pool).await.expect("ledger id");
        let backups = crate::BackupService::new(pool, db_path, id, policy)
            .list()
            .expect("list backups");
        let oldest = backups.last().expect("a backup survives");
        assert_eq!(contents(&oldest.path).await, before);
    }

    #[tokio::test]
    async fn an_upgrade_waits_for_another_process_running_the_same_one() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("db.sqlite");
        seed(&db_path).await;
        let first = crate::open_db_at(&db_path).await.expect("first process");
        let second = crate::open_db_at(&db_path).await.expect("second process");
        let migrator = upgrade(&[("ALTER TABLE tags ADD COLUMN colour TEXT", false)]);

        let mut tx = first.begin_with("BEGIN IMMEDIATE").await.expect("begin");
        migrator.run(&mut *tx).await.expect("first upgrade");
        let (waited, ()) = tokio::join!(super::run_migrations(&second, &migrator), async {
            tokio::time::sleep(core::time::Duration::from_millis(200)).await;
            tx.commit().await.expect("commit");
        });

        waited.expect("the second process finds the upgrade applied");
    }

    #[tokio::test]
    async fn a_migration_that_opts_out_of_transactions_is_refused() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("db.sqlite");
        seed(&db_path).await;
        let before = contents(&db_path).await;
        let pool = crate::open_db_at(&db_path).await.expect("open");

        super::run_migrations(&pool, &upgrade(&[("DELETE FROM tags", true)]))
            .await
            .expect_err("no-transaction migrations are refused");
        pool.close().await;

        assert_eq!(contents(&db_path).await, before);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn open_db_runs_migrations(pool: sqlx::SqlitePool) {
        let row: (i64,) = sqlx::query_as("SELECT count(*) FROM events")
            .fetch_one(&pool)
            .await
            .expect("events table should exist");
        assert_eq!(row.0, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn sibling_tags_with_same_name_are_rejected(pool: sqlx::SqlitePool) {
        sqlx::query("INSERT INTO tags (id, name, created_at) VALUES (?, ?, ?)")
            .bind("tag_a")
            .bind("person")
            .bind("2026-01-01T00:00:00Z")
            .execute(&pool)
            .await
            .expect("first root insert should succeed");

        let dup = sqlx::query("INSERT INTO tags (id, name, created_at) VALUES (?, ?, ?)")
            .bind("tag_b")
            .bind("person")
            .bind("2026-01-01T00:00:00Z")
            .execute(&pool)
            .await;

        assert!(
            dup.is_err(),
            "duplicate root name must violate the unique index"
        );
    }
}
