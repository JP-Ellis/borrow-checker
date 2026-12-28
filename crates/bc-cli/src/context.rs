//! Application context: the command backend and the core service handles.

use crate::backend::Backend;

/// Shared application context threaded through every command handler.
#[non_exhaustive]
pub struct AppContext {
    /// Whether to emit JSON instead of human-readable output.
    pub json: bool,
    /// Runs the commands of `bc-api`.
    pub backend: Backend,
    /// The loaded plugins, or `None` when the registry failed to initialise.
    pub plugin_registry: Option<bc_plugins::PluginRegistry>,
    /// Account service.
    pub accounts: bc_core::AccountService,
    /// Import source references, for releasing rejected rows.
    pub sources: bc_core::SourceService,
    /// Backup service (snapshot + restore + rotation).
    pub backup: std::sync::Arc<bc_core::BackupService>,
    /// Import batch provenance service.
    pub batches: bc_core::ImportBatchService,
    /// Runs import profiles: `import run` and `sync` both go through it.
    pub engine: bc_core::ImportEngine,
    /// Whether to snapshot the database before an apply writes.
    pub auto_pre_import: bool,
    /// Whether to snapshot the database before discarding an import batch.
    pub auto_pre_discard: bool,
    /// Builds export snapshots and their sidecars.
    pub round_trip: bc_core::roundtrip::RoundTripService,
}

impl AppContext {
    /// Opens the ledger named by [`bc_config::Settings::db_path`], creating it
    /// if it does not exist.
    ///
    /// The core handles share the backend's connection pool and plugins, so
    /// the ledger opens once. A plugin registry that fails to initialise is
    /// logged, and the CLI runs without plugins.
    ///
    /// # Arguments
    ///
    /// * `settings` - Application settings (database path, plugin search paths).
    /// * `json` - Whether commands should emit JSON output.
    ///
    /// # Errors
    ///
    /// Returns [`bc_api::BcError::Conflict`] if a restore is pending while a
    /// server holds the database, or [`bc_api::BcError::Internal`] if that
    /// restore fails or the database cannot be opened or migrated.
    #[inline]
    pub async fn open(settings: &bc_config::Settings, json: bool) -> crate::error::CliResult<Self> {
        let state = bc_service::AppState::open_shared(settings).await?;
        let core = state.core_handles();
        Ok(Self {
            json,
            backend: Backend::Local(Box::new(state)),
            plugin_registry: core.plugin_registry,
            accounts: core.accounts,
            sources: core.sources,
            backup: core.backup,
            batches: core.batches,
            engine: core.engine,
            auto_pre_import: core.auto_pre_import,
            auto_pre_discard: core.auto_pre_discard,
            round_trip: core.round_trip,
        })
    }
}
