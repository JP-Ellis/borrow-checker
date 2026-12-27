//! Application context: the command backend and the core service handles.

use crate::backend::Backend;

/// Shared application context threaded through every command handler.
#[non_exhaustive]
pub struct AppContext {
    /// Whether to emit JSON instead of human-readable output.
    pub json: bool,
    /// Runs the commands of `bc-api`.
    pub backend: Backend,
    /// Fortnightly anchor date from config.
    pub fortnightly_anchor: Option<jiff::civil::Date>,
    /// 1-based month the financial year starts in, from config.
    pub fy_start_month: u8,
    /// 1-based day of `fy_start_month` the financial year starts on, from config.
    pub fy_start_day: u8,
    /// The loaded plugins, or `None` when the registry failed to initialise.
    pub plugin_registry: Option<bc_plugins::PluginRegistry>,
    /// Loaded importer plugins (WASM + any native adapters).
    pub importers: std::sync::Arc<bc_core::ImporterRegistry>,
    /// Account service.
    pub accounts: bc_core::AccountService,
    /// Commodity registry service.
    pub commodities: bc_core::CommodityService,
    /// Transaction service.
    pub transactions: bc_core::TransactionService,
    /// Import source references, read to warn when an edit removes an imported leg.
    pub sources: bc_core::SourceService,
    /// Balance computation engine.
    pub balances: bc_core::BalanceEngine,
    /// Import profile service.
    pub profiles: bc_core::ImportProfileService,
    /// Asset valuation and depreciation service.
    pub assets: bc_core::AssetService,
    /// Loan terms and amortization service.
    pub loans: bc_core::LoanService,
    /// Budget service.
    pub budgets: bc_core::BudgetService,
    /// Budget status engine.
    pub budget_status: bc_core::BudgetStatusEngine,
    /// Rate source for reports that value one commodity in another.
    pub fx: std::sync::Arc<dyn bc_core::FxRateService>,
    /// Tag service.
    pub tags: bc_core::TagService,
    /// Metadata key registry.
    pub metadata: bc_core::MetadataService,
    /// Backup service (snapshot + restore + rotation).
    pub backup: std::sync::Arc<bc_core::BackupService>,
    /// Resolved database file path (used by restore to swap the file).
    pub db_path: std::path::PathBuf,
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
            fortnightly_anchor: settings.fortnightly_anchor(),
            fy_start_month: settings.financial_year_start_month(),
            fy_start_day: settings.financial_year_start_day(),
            plugin_registry: core.plugin_registry,
            importers: core.importers,
            accounts: core.accounts,
            commodities: core.commodities,
            transactions: core.transactions,
            sources: core.sources,
            balances: core.balances,
            profiles: core.profiles,
            assets: core.assets,
            loans: core.loans,
            budgets: core.budgets,
            budget_status: core.budget_status,
            fx: core.fx,
            tags: core.tags,
            metadata: core.metadata,
            db_path: settings.db_path(),
            backup: core.backup,
            batches: core.batches,
            engine: core.engine,
            auto_pre_import: core.auto_pre_import,
            auto_pre_discard: core.auto_pre_discard,
            round_trip: core.round_trip,
        })
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;

    /// The fields `AppContext` copies out of `Settings` must exist and default
    /// to the Australian financial year, so `--period financial-year` needs no
    /// flag out of the box.
    #[test]
    fn settings_expose_the_australian_financial_year_start() {
        let settings = bc_config::Settings::default();
        assert_eq!(settings.financial_year_start_month(), 7);
        assert_eq!(settings.financial_year_start_day(), 1);
    }
}
