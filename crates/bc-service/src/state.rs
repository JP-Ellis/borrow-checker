//! Shared services and the startup sequence that builds them.

use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::LazyLock;
use std::sync::Mutex;
use std::sync::PoisonError;
use std::time::Duration;
use std::time::Instant;

use bc_api::Command;
use bc_api::Reply;
use jiff::civil::Date;

use crate::Handle;
use crate::commands::plugins::LazyPlugins;
use crate::commands::plugins::LazyReporters;
use crate::commands::plugins::lazy_importers;
use crate::commands::plugins::lazy_plugins;
use crate::commands::plugins::lazy_reporters;
use crate::pending_restore;

/// How long a server waits for the database lock, and a restore for running
/// commands.
///
/// A server started to replace another can overlap its exit.
pub(crate) const LOCK_WAIT: Duration = Duration::from_secs(2);

/// Pause between lock attempts while waiting.
pub(crate) const LOCK_RETRY: Duration = Duration::from_millis(100);

/// Services and startup snapshot shared by every command.
///
/// Pre-built services share the underlying SQLite pool via internal cloning.
/// Stored here rather than a raw pool so `bc-server` need not name `sqlx` types.
///
/// `bc-server` shares one state across threads, so every field is
/// `Send + Sync`.
#[expect(
    clippy::field_scoped_visibility_modifiers,
    reason = "fields are crate-internal; getters add no value for an internal state bag"
)]
pub struct AppState {
    /// Account projection service.
    pub(crate) accounts: bc_core::AccountService,
    /// Transaction service.
    pub(crate) transactions: bc_core::TransactionService,
    /// Import-provenance service.
    pub(crate) sources: bc_core::SourceService,
    /// Balance engine — computes running balances and cash-flow aggregations.
    pub(crate) balance_engine: bc_core::BalanceEngine,
    /// Budget CRUD service.
    pub(crate) budgets: bc_core::BudgetService,
    /// Budget tree and overview service.
    pub(crate) budget_tree: bc_core::BudgetTreeService,
    /// Tag service — hierarchy, resolution, and membership.
    pub(crate) tags: bc_core::TagService,
    /// Metadata key registry — lookup, retype, and rename.
    pub(crate) metadata: bc_core::MetadataService,
    /// Commodity/currency registry service.
    pub(crate) commodities: bc_core::CommodityService,
    /// Transfer resolution service — merge/unmerge and suggestion matching.
    pub(crate) transfers: bc_core::TransferService,
    /// Backup service (snapshot + rotation), shared with [`Self::engine`] so a
    /// policy saved from Settings reaches pre-import snapshots too.
    pub(crate) backup: Arc<bc_core::BackupService>,
    /// The settings this state was opened with, as clients see them.
    pub(crate) settings: bc_api::SettingsInfo,
    /// Resolved database file path (used by restore).
    pub(crate) db_path: PathBuf,
    /// Import profile storage.
    pub(crate) profiles: bc_core::ImportProfileService,
    /// Import batch provenance: listing, discard preview and discard.
    pub(crate) batches: bc_core::ImportBatchService,
    /// Runs import profiles; preview and commit both go through it.
    pub(crate) engine: bc_core::ImportEngine,
    /// Importers by name: every loaded plugin, plus any the opener registered.
    pub(crate) importers: Arc<bc_core::LazyImporterRegistry>,
    /// Saved report definitions.
    pub(crate) report_definitions: bc_core::ReportDefinitionService,
    /// Reporters by name: every loaded plugin, plus any the opener registered.
    pub(crate) reporters: Arc<LazyReporters>,
    /// The clock that dates a report: returns the local date.
    pub(crate) today: fn() -> Date,
    /// The plugins. A server loads them before it listens, and a command when
    /// it first needs one.
    pub(crate) plugin_registry: Arc<LazyPlugins>,
    /// `import.documents-root`, which importers read below; without it no
    /// importer can read a file.
    pub(crate) documents_root: Option<PathBuf>,
    /// Asset valuation and depreciation service.
    pub(crate) assets: bc_core::AssetService,
    /// Loan terms and amortisation service.
    pub(crate) loans: bc_core::LoanService,
    /// Budget status engine.
    pub(crate) budget_status: bc_core::BudgetStatusEngine,
    /// Rate source for reports that value one commodity in another.
    pub(crate) fx: Arc<dyn bc_core::FxRateService>,
    /// Builds export snapshots and applies edited exports.
    pub(crate) round_trip: bc_core::roundtrip::RoundTripService,
    /// Whether to snapshot before an import or an apply writes
    /// (`backup.auto-pre-import`).
    pub(crate) auto_pre_import: bool,
    /// Whether to snapshot before discarding an import batch
    /// (`backup.auto-pre-discard`).
    pub(crate) auto_pre_discard: bool,
    /// The open ledger's backup pool as of startup; a restore is confined to it.
    startup_backup_dir: PathBuf,
    /// Held for the life of a server's state: keeps a second server off the
    /// database. `None` for a state from [`Self::open_shared`].
    pub(crate) lock: Option<bc_core::DbLock>,
    /// A command's share of the database, which keeps a restore from replacing
    /// it. `None` for a server, and once [`Self::close`] has run.
    share: Mutex<Option<bc_core::OpenLock>>,
}

impl AppState {
    /// Runs command `C` in-process.
    ///
    /// # Arguments
    ///
    /// * `args` - The command's typed arguments.
    ///
    /// # Returns
    ///
    /// The command's output, with any warnings the call raised.
    ///
    /// # Errors
    ///
    /// Returns the command's own [`bc_api::BcError`].
    #[inline]
    pub async fn call<C>(&self, args: C::Args) -> Result<Reply<C::Output>, bc_api::BcError>
    where
        C: Command,
        Self: Handle<C>,
    {
        <Self as Handle<C>>::handle(self, args).await
    }

    /// Opens the database named by `settings` for a server, and builds every
    /// service.
    ///
    /// Takes the database lock first, waiting briefly for a departing process
    /// to release it, applies a pending restore, snapshots before pending
    /// migrations if the policy asks, then seeds default commodities. Loads the
    /// plugins last, so that no request waits for them.
    ///
    /// # Arguments
    ///
    /// * `settings` - Loaded configuration.
    ///
    /// # Returns
    ///
    /// The ready state.
    ///
    /// # Errors
    ///
    /// Returns [`bc_api::BcError::Internal`] if the lock is still held
    /// elsewhere after the wait, the database cannot be opened or migrated, or
    /// seeding fails.
    #[inline]
    pub async fn open(settings: &bc_config::Settings) -> Result<Self, bc_api::BcError> {
        Self::open_with_importers(settings, |_| {}).await
    }

    /// Opens the database named by `settings` for one short-lived command, and
    /// builds every service.
    ///
    /// The state shares the database with a running server and with other
    /// commands. No restore can replace the database until [`Self::close`], or
    /// the end of the process. A pending restore is applied first. Plugins load
    /// only when the command needs one.
    ///
    /// # Arguments
    ///
    /// * `settings` - Loaded configuration.
    ///
    /// # Returns
    ///
    /// The ready state.
    ///
    /// # Errors
    ///
    /// Returns [`bc_api::BcError::Conflict`] if a restore is still running, or
    /// pending while a server holds the lock, or [`bc_api::BcError::Internal`] if that restore
    /// fails, the database cannot be opened or migrated, or seeding fails.
    #[inline]
    pub async fn open_shared(settings: &bc_config::Settings) -> Result<Self, bc_api::BcError> {
        let db_path = prepare_db_path(settings).map_err(|e| internal(&e))?;
        let share = pending_restore::open_lock(&db_path, &backup_policy(settings)).await?;
        Self::build(settings, db_path, Held::Share(share), |_| {}, |_| {}).await
    }

    /// Opens the state as [`Self::open`] does, letting `register` add
    /// importers beside the loaded plugins.
    ///
    /// Plugins are WASM components that need a `wasm32-wasip2` build, so a
    /// test registers a native importer here instead.
    ///
    /// # Arguments
    ///
    /// * `settings` - Loaded configuration.
    /// * `register` - Adds importers to the registry the engine runs.
    ///
    /// # Returns
    ///
    /// The ready state.
    ///
    /// # Errors
    ///
    /// As [`Self::open`].
    pub(crate) async fn open_with_importers(
        settings: &bc_config::Settings,
        register: impl FnOnce(&mut bc_core::ImporterRegistry) + Send + 'static,
    ) -> Result<Self, bc_api::BcError> {
        Self::open_with(settings, register, |_| {}).await
    }

    /// Opens the state as [`Self::open_with_importers`] does, for native
    /// reporters in a test.
    ///
    /// # Arguments
    ///
    /// * `settings` - Loaded configuration.
    /// * `register` - Adds reporters beside the loaded plugins.
    ///
    /// # Returns
    ///
    /// The ready state.
    ///
    /// # Errors
    ///
    /// As [`Self::open`].
    #[cfg(test)]
    pub(crate) async fn open_with_reporters(
        settings: &bc_config::Settings,
        register: impl FnOnce(&mut bc_core::ReporterRegistry) + Send + 'static,
    ) -> Result<Self, bc_api::BcError> {
        Self::open_with(settings, |_| {}, register).await
    }

    /// Opens the state as [`Self::open`] does, with what the openers register.
    ///
    /// # Arguments
    ///
    /// * `settings` - Loaded configuration.
    /// * `importers` - Adds importers beside the loaded plugins.
    /// * `reporters` - Adds reporters beside the loaded plugins.
    ///
    /// # Returns
    ///
    /// The ready state.
    ///
    /// # Errors
    ///
    /// As [`Self::open`].
    async fn open_with(
        settings: &bc_config::Settings,
        importers: impl FnOnce(&mut bc_core::ImporterRegistry) + Send + 'static,
        reporters: impl FnOnce(&mut bc_core::ReporterRegistry) + Send + 'static,
    ) -> Result<Self, bc_api::BcError> {
        let db_path = prepare_db_path(settings).map_err(|e| internal(&e))?;
        let lock = retry_while_in_use(LOCK_WAIT, || bc_core::DbLock::acquire(&db_path))
            .await
            .map_err(|e| internal(&e))?;
        // A failed restore leaves the database as it was, so the server still
        // starts on it.
        if let Err(e) = pending_restore::apply(&lock, &backup_policy(settings)).await {
            tracing::error!(error = %e, "starting without the pending restore");
        }
        let held = Held::Database(lock);
        let state = Self::build(settings, db_path, held, importers, reporters).await?;
        LazyLock::force(&state.importers);
        LazyLock::force(&state.reporters);
        Ok(state)
    }

    /// Opens the pool at `db_path` and builds every service over it.
    ///
    /// # Arguments
    ///
    /// * `settings` - Loaded configuration.
    /// * `db_path` - Path of the database file, with no restore pending.
    /// * `held` - The lock the state keeps.
    /// * `register_importers` - Adds importers to the registry the engine runs.
    /// * `register_reporters` - Adds reporters to the registry reports run from.
    ///
    /// # Returns
    ///
    /// The ready state.
    ///
    /// # Errors
    ///
    /// Returns [`bc_api::BcError::Internal`] if the database cannot be opened
    /// or migrated, or seeding fails.
    async fn build(
        settings: &bc_config::Settings,
        db_path: PathBuf,
        held: Held,
        register_importers: impl FnOnce(&mut bc_core::ImporterRegistry) + Send + 'static,
        register_reporters: impl FnOnce(&mut bc_core::ReporterRegistry) + Send + 'static,
    ) -> Result<Self, bc_api::BcError> {
        let (lock, share) = match held {
            Held::Database(lock) => (Some(lock), None),
            Held::Share(share) => (None, Some(share)),
        };
        let b = settings.backup();
        let policy = backup_policy(settings);
        let pool = bc_core::open_db_with_backup(&db_path, &policy, settings.display_commodity())
            .await
            .map_err(|e| internal(&e))?;
        let ledger_id = bc_core::ensure_ledger_id(&pool)
            .await
            .map_err(|e| internal(&e))?;
        let backup = Arc::new(bc_core::BackupService::new(
            pool.clone(),
            db_path.clone(),
            ledger_id,
            policy,
        ));
        let startup_backup_dir = backup.pool_dir();
        // A server confines restores to this directory, so it must exist. A
        // missing one only disables restore, which refuses it at call time.
        if lock.is_some()
            && let Err(e) = std::fs::create_dir_all(&startup_backup_dir)
        {
            tracing::warn!(
                path = %startup_backup_dir.display(),
                error = %e,
                "could not create the backup pool directory"
            );
        }
        let plugin_registry = Arc::new(lazy_plugins(settings));
        let importers = lazy_importers(&plugin_registry, register_importers);
        let reporters = lazy_reporters(&plugin_registry, register_reporters);

        let fx = bc_core::noop_fx();
        let commodities = bc_core::CommodityService::new(pool.clone());
        commodities
            .seed_defaults()
            .await
            .map_err(|e| internal(&e))?;

        let accounts = bc_core::AccountService::new(pool.clone());
        let transactions = bc_core::TransactionService::new(pool.clone());
        let sources = bc_core::SourceService::new(pool.clone());
        let tags = bc_core::TagService::new(pool.clone());
        let profiles = bc_core::ImportProfileService::new(pool.clone());
        let batches = bc_core::ImportBatchService::new(pool.clone());
        let report_definitions = bc_core::ReportDefinitionService::new(pool.clone());
        let engine = bc_core::ImportEngine::builder()
            .transactions(transactions.clone())
            .sources(sources.clone())
            .accounts(accounts.clone())
            .commodities(commodities.clone())
            .tags(tags.clone())
            .batches(batches.clone())
            .profiles(profiles.clone())
            .importers(Arc::clone(&importers))
            .backup(Arc::clone(&backup))
            .snapshot_before_write(b.auto_pre_import())
            .build();

        Ok(Self {
            accounts,
            transactions,
            sources,
            balance_engine: bc_core::BalanceEngine::new(pool.clone()),
            budgets: bc_core::BudgetService::new(pool.clone()),
            tags,
            metadata: bc_core::MetadataService::new(pool.clone()),
            commodities,
            budget_tree: bc_core::BudgetTreeService::new(pool.clone(), Arc::clone(&fx)),
            budget_status: bc_core::BudgetStatusEngine::new(pool.clone(), Arc::clone(&fx)),
            fx,
            assets: bc_core::AssetService::new(pool.clone()),
            loans: bc_core::LoanService::new(pool.clone()),
            round_trip: bc_core::roundtrip::RoundTripService::new(pool.clone()),
            auto_pre_import: b.auto_pre_import(),
            transfers: bc_core::TransferService::new(pool),
            backup,
            settings: bc_api::SettingsInfo::from(settings),
            db_path,
            profiles,
            batches,
            engine,
            importers,
            report_definitions,
            reporters,
            today: || jiff::ZonedDateTime::now().date(),
            plugin_registry,
            documents_root: settings.documents_root().map(Path::to_path_buf),
            auto_pre_discard: b.auto_pre_discard(),
            startup_backup_dir,
            lock,
            share: Mutex::new(share),
        })
    }

    /// Closes the shared pool, checkpointing the WAL into the database file,
    /// and then lets a restore replace it.
    #[inline]
    pub async fn close(&self) {
        self.backup.close_pool().await;
        let share = self
            .share
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(open) = share {
            open.release();
        }
    }

    /// Returns the open ledger's backup pool as of startup; a restore is
    /// confined to it.
    ///
    /// # Returns
    ///
    /// The startup pool, unchanged by later settings updates.
    #[inline]
    #[must_use = "returns the backup directory that restores are confined to"]
    pub fn backup_dir(&self) -> PathBuf {
        self.startup_backup_dir.clone()
    }
}

/// Wraps a failure to open the state as [`bc_api::BcError::Internal`]: no
/// caller's input caused it.
fn internal(e: &dyn core::fmt::Display) -> bc_api::BcError {
    bc_api::BcError::Internal(e.to_string())
}

/// The lock a state keeps on its database.
enum Held {
    /// A server's.
    Database(bc_core::DbLock),
    /// A command's.
    Share(bc_core::OpenLock),
}

/// The backup directory and retention `settings` configure.
pub(crate) fn backup_policy(settings: &bc_config::Settings) -> bc_core::BackupPolicy {
    let b = settings.backup();
    bc_core::BackupPolicy::new(
        b.resolved_dir(),
        b.retain_count(),
        b.retain_days(),
        b.auto_pre_migration(),
    )
}

/// Takes a lock, retrying while another process keeps it.
///
/// # Arguments
///
/// * `wait` - How long to retry for.
/// * `acquire` - Tries once to take the lock.
///
/// # Returns
///
/// The held lock.
///
/// # Errors
///
/// Returns [`bc_core::BcError::DatabaseInUse`] if the lock is still held after
/// `wait`, or any other error from `acquire` at once.
pub(crate) async fn retry_while_in_use<T>(
    wait: Duration,
    acquire: impl Fn() -> bc_core::BcResult<T>,
) -> bc_core::BcResult<T> {
    let started = Instant::now();
    loop {
        let result = acquire();
        if matches!(result, Err(bc_core::BcError::DatabaseInUse(_))) && started.elapsed() < wait {
            tokio::time::sleep(LOCK_RETRY).await;
            continue;
        }
        return result;
    }
}

/// Resolves the database path from `settings` and creates its directory.
///
/// # Arguments
///
/// * `settings` - Loaded configuration.
///
/// # Returns
///
/// The path of the database file to open.
///
/// # Errors
///
/// Returns an I/O error if the database's parent directory cannot be created.
fn prepare_db_path(settings: &bc_config::Settings) -> std::io::Result<PathBuf> {
    let db_path = settings.db_path();
    tracing::info!(db_path = %db_path.display(), "opening database");
    if let Some(parent) = db_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    Ok(db_path)
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_core::ImportConfig;
    use bc_core::ImportError;
    use bc_core::ImportOutput;
    use bc_core::Importer;
    use bc_core::ImporterFactory;
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    /// Parses nothing; enough to prove the opener's registration reached the engine.
    struct EmptyImporter;

    impl Importer for EmptyImporter {
        fn name(&self) -> &'static str {
            "empty"
        }

        fn import(&self, _config: &ImportConfig) -> Result<ImportOutput, ImportError> {
            Ok(ImportOutput::default())
        }

        fn validate(&self, _config: &ImportConfig) -> Result<(), ImportError> {
            Ok(())
        }

        fn source_location(
            &self,
            _config: &ImportConfig,
        ) -> Result<bc_core::StatementLocation, ImportError> {
            Err(ImportError::MissingField("source_file".to_owned()))
        }
    }

    /// Builds an [`EmptyImporter`].
    fn make_empty() -> Box<dyn Importer> {
        Box::new(EmptyImporter)
    }

    /// Settings that keep the database and backups inside `dir`.
    fn settings_in(dir: &tempfile::TempDir) -> bc_config::Settings {
        let mut settings = bc_config::Settings::default();
        settings.set_db_path(dir.path().join("ledger.db"));
        settings.set_backup_dir(dir.path().join("backups"));
        settings
    }

    /// Compiles only for a value the server can share across threads.
    fn assert_send_sync<T>(_: &T)
    where
        T: Send + Sync,
    {
    }

    #[test]
    fn prepare_db_path_uses_the_configured_path() {
        let dir = tempfile::tempdir().expect("tempdir");
        let configured = dir.path().join("ledger").join("db.sqlite");
        let mut settings = bc_config::Settings::default();
        settings.set_db_path(configured.clone());

        let db_path = prepare_db_path(&settings).expect("prepare");

        assert_eq!(db_path, configured);
        assert!(
            dir.path().join("ledger").is_dir(),
            "parent directory created"
        );
    }

    #[tokio::test]
    async fn open_with_importers_adds_to_the_plugin_importers() {
        let dir = tempfile::tempdir().expect("tempdir");

        let state = AppState::open_with_importers(&settings_in(&dir), |registry| {
            registry.register(ImporterFactory::new("empty", make_empty));
        })
        .await
        .expect("open");

        let names: Vec<&str> = state.importers.names().collect();
        assert_eq!(names, vec!["empty"]);
        assert!(
            (**state.plugin_registry)
                .as_ref()
                .is_some_and(bc_plugins::PluginRegistry::is_empty),
            "no plugin directory is configured, so the registry loads empty"
        );
    }

    #[tokio::test]
    async fn open_reads_the_import_settings() {
        let dir = tempfile::tempdir().expect("tempdir");

        let state = AppState::open(&settings_in(&dir)).await.expect("open");

        assert_send_sync(&state.plugin_registry);
        assert_send_sync(&state.engine);
        assert_send_sync(&state);
        assert_eq!(state.documents_root, None, "the default leaves it unset");
        assert!(
            state.auto_pre_discard,
            "the default snapshots before a discard"
        );
        assert_eq!(
            state
                .call::<bc_api::commands::ListPlugins>(bc_api::commands::NoArgs {})
                .await
                .expect("list")
                .value,
            Vec::new()
        );
    }

    /// Creates the asset account `name`.
    async fn create_account(state: &AppState, name: &str) {
        state
            .accounts
            .create()
            .name(name)
            .account_type(bc_models::AccountType::Asset)
            .call()
            .await
            .expect("create account");
    }

    /// The names of every account, sorted.
    async fn account_names(state: &AppState) -> Vec<String> {
        let accounts = state.accounts.list_all().await.expect("list accounts");
        let mut names: Vec<String> = accounts.iter().map(|a| a.name().to_owned()).collect();
        names.sort();
        names
    }

    /// A ledger holding `InBackup` and `AfterBackup`, and the path of a backup
    /// taken between the two.
    async fn ledger_with_backup(dir: &tempfile::TempDir) -> PathBuf {
        let state = AppState::open(&settings_in(dir)).await.expect("open");
        create_account(&state, "InBackup").await;
        let backup = state
            .backup
            .backup(bc_core::BackupKind::Manual, None)
            .await
            .expect("backup");
        create_account(&state, "AfterBackup").await;
        state.close().await;
        backup.path
    }

    /// Leaves what a server leaves behind after a restore of `backup`.
    fn request_restore(dir: &tempfile::TempDir, backup: &Path) {
        std::fs::write(
            dir.path().join("ledger.db.restore-pending"),
            backup.to_str().expect("utf8"),
        )
        .expect("write marker");
    }

    #[tokio::test]
    async fn open_shared_writes_beside_a_running_server() {
        let dir = tempfile::tempdir().expect("tempdir");
        let server = AppState::open(&settings_in(&dir)).await.expect("open");

        let shared = AppState::open_shared(&settings_in(&dir))
            .await
            .expect("open beside the server");
        create_account(&shared, "Shared").await;

        assert_eq!(account_names(&server).await, ["Shared"]);
    }

    #[tokio::test]
    async fn open_shared_refuses_while_a_server_still_has_to_restore() {
        let dir = tempfile::tempdir().expect("tempdir");
        let backup = ledger_with_backup(&dir).await;
        let server = AppState::open(&settings_in(&dir)).await.expect("open");
        request_restore(&dir, &backup);

        let refused = AppState::open_shared(&settings_in(&dir)).await.err();

        assert!(
            matches!(refused, Some(bc_api::BcError::Conflict(_))),
            "{refused:?}"
        );
        assert_eq!(account_names(&server).await, ["AfterBackup", "InBackup"]);
        // The server's exit frees the lock, and the next command restores.
        server.close().await;
        drop(server);
        let shared = AppState::open_shared(&settings_in(&dir))
            .await
            .expect("open after the server exits");
        create_account(&shared, "AfterRestore").await;
        shared.close().await;
        let restarted = AppState::open(&settings_in(&dir)).await.expect("restart");
        assert_eq!(
            account_names(&restarted).await,
            ["AfterRestore", "InBackup"]
        );
    }

    #[rstest]
    #[case::deleted(None)]
    #[case::emptied(Some(""))]
    #[tokio::test]
    async fn open_shared_reports_a_failed_restore_once(#[case] backup_now_holds: Option<&str>) {
        let dir = tempfile::tempdir().expect("tempdir");
        let backup = ledger_with_backup(&dir).await;
        request_restore(&dir, &backup);
        match backup_now_holds {
            Some(content) => std::fs::write(&backup, content).expect("overwrite the backup"),
            None => std::fs::remove_file(&backup).expect("delete the backup"),
        }

        let failed = AppState::open_shared(&settings_in(&dir)).await.err();
        let state = AppState::open_shared(&settings_in(&dir))
            .await
            .expect("the restore was cancelled");

        assert!(
            matches!(failed, Some(bc_api::BcError::Internal(_))),
            "{failed:?}"
        );
        assert_eq!(account_names(&state).await, ["AfterBackup", "InBackup"]);
    }

    #[tokio::test]
    async fn a_shared_state_restores_at_once() {
        let dir = tempfile::tempdir().expect("tempdir");
        let backup = ledger_with_backup(&dir).await;
        let shared = AppState::open_shared(&settings_in(&dir))
            .await
            .expect("open");

        restore(&shared, &backup).await.expect("restore");

        let reopened = AppState::open(&settings_in(&dir)).await.expect("reopen");
        assert_eq!(account_names(&reopened).await, ["InBackup"]);
    }

    /// Asks `state` to restore `backup`.
    async fn restore(state: &AppState, backup: &Path) -> Result<(), bc_api::BcError> {
        let path = backup.to_str().expect("utf8").to_owned();
        state
            .call::<bc_api::commands::RestoreDatabase>(bc_api::commands::RestoreDatabaseArgs {
                path,
            })
            .await
            .map(|reply| reply.value)
    }

    #[rstest]
    #[case::from_a_server(true)]
    #[case::from_a_command(false)]
    #[tokio::test]
    async fn a_restore_refuses_while_a_command_has_the_ledger_open(#[case] from_server: bool) {
        let dir = tempfile::tempdir().expect("tempdir");
        let backup = ledger_with_backup(&dir).await;
        let settings = settings_in(&dir);
        let command = AppState::open_shared(&settings).await.expect("open");
        let restorer = if from_server {
            AppState::open(&settings).await
        } else {
            AppState::open_shared(&settings).await
        }
        .expect("open beside the command");

        let refused = restore(&restorer, &backup).await;
        create_account(&command, "AfterRefusal").await;
        restorer.close().await;
        drop(restorer);
        command.close().await;

        assert!(
            matches!(refused, Err(bc_api::BcError::Conflict(_))),
            "{refused:?}"
        );
        let next = AppState::open(&settings).await.expect("no restore is left");
        assert_eq!(
            account_names(&next).await,
            ["AfterBackup", "AfterRefusal", "InBackup"]
        );
    }

    #[tokio::test]
    async fn a_pending_restore_is_cancelled_while_a_command_has_the_ledger_open() {
        let dir = tempfile::tempdir().expect("tempdir");
        let backup = ledger_with_backup(&dir).await;
        let settings = settings_in(&dir);
        let command = AppState::open_shared(&settings).await.expect("open");
        request_restore(&dir, &backup);

        let server = AppState::open(&settings).await.expect("open");
        create_account(&command, "AfterRefusal").await;
        command.close().await;
        server.close().await;
        drop(server);

        let next = AppState::open(&settings).await.expect("reopen");
        assert_eq!(
            account_names(&next).await,
            ["AfterBackup", "AfterRefusal", "InBackup"]
        );
    }

    #[tokio::test]
    async fn a_write_after_the_restore_request_is_in_the_pre_restore_backup() {
        let dir = tempfile::tempdir().expect("tempdir");
        let backup = ledger_with_backup(&dir).await;
        let settings = settings_in(&dir);
        let server = AppState::open(&settings).await.expect("open");
        restore(&server, &backup).await.expect("restore");
        create_account(&server, "AfterRequest").await;
        server.close().await;
        drop(server);

        let restored = AppState::open_shared(&settings).await.expect("open");
        assert_eq!(account_names(&restored).await, ["InBackup"]);
        let backups = restored.backup.list().expect("list backups");
        let replaced = backups
            .iter()
            .find(|b| b.kind == bc_core::BackupKind::PreRestore)
            .expect("a pre-restore backup");
        restore(&restored, &replaced.path).await.expect("undo");

        let undone = AppState::open(&settings).await.expect("reopen");
        assert_eq!(
            account_names(&undone).await,
            ["AfterBackup", "AfterRequest", "InBackup"]
        );
    }

    #[tokio::test]
    async fn commands_started_together_share_the_restored_ledger() {
        let dir = tempfile::tempdir().expect("tempdir");
        let backup = ledger_with_backup(&dir).await;
        let settings = settings_in(&dir);
        request_restore(&dir, &backup);

        let (first, second) = tokio::join!(
            AppState::open_shared(&settings),
            AppState::open_shared(&settings)
        );
        let states = [first.expect("first"), second.expect("second")];
        let [one, other] = &states;
        create_account(one, "One").await;
        create_account(other, "Other").await;

        for state in &states {
            assert_eq!(account_names(state).await, ["InBackup", "One", "Other"]);
        }
    }

    #[tokio::test]
    async fn a_shared_state_refuses_to_restore_beside_a_server() {
        let dir = tempfile::tempdir().expect("tempdir");
        let backup = ledger_with_backup(&dir).await;
        let shared = AppState::open_shared(&settings_in(&dir))
            .await
            .expect("open");
        let server = AppState::open(&settings_in(&dir)).await.expect("open");

        let refused = restore(&shared, &backup).await.err();

        assert!(
            matches!(&refused, Some(bc_api::BcError::Internal(why)) if why.contains("in use")),
            "{refused:?}"
        );
        assert_eq!(account_names(&server).await, ["AfterBackup", "InBackup"]);
        AppState::open_shared(&settings_in(&dir))
            .await
            .expect("no restore is left for the next command");
    }

    #[tokio::test]
    async fn a_restore_that_failed_never_replaces_later_writes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let backup = ledger_with_backup(&dir).await;
        let unmounted = dir.path().join("unmounted.sqlite");
        std::fs::rename(&backup, &unmounted).expect("move the backup away");
        request_restore(&dir, &backup);

        let state = AppState::open(&settings_in(&dir)).await.expect("open");
        create_account(&state, "AfterFailure").await;
        state.close().await;
        drop(state);
        std::fs::rename(&unmounted, &backup).expect("bring the backup back");
        let restarted = AppState::open(&settings_in(&dir)).await.expect("reopen");

        assert_eq!(
            account_names(&restarted).await,
            ["AfterBackup", "AfterFailure", "InBackup"]
        );
    }
}
