//! Application context: shared database pool and service handles.

/// Shared application context threaded through every command handler.
#[non_exhaustive]
pub struct AppContext {
    /// Whether to emit JSON instead of human-readable output.
    pub json: bool,
    /// Fortnightly anchor date from config.
    pub fortnightly_anchor: Option<jiff::civil::Date>,
    /// 1-based month the financial year starts in, from config.
    pub fy_start_month: u8,
    /// 1-based day of `fy_start_month` the financial year starts on, from config.
    pub fy_start_day: u8,
    /// Raw plugin registry — retains manifest metadata for `plugin list`.
    pub plugin_registry: bc_plugins::PluginRegistry,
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
    /// Transfer resolution service (merge / unmerge / suggest).
    pub transfers: bc_core::TransferService,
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
    /// Opens the SQLite database (creating it and its parent directories if
    /// they do not exist), loads plugins from the configured search paths, and
    /// initialises all core services.
    ///
    /// A restore that a server left pending is applied first.
    ///
    /// The database path is resolved via [`bc_config::Settings::db_path`].
    ///
    /// # Arguments
    ///
    /// * `settings` - Application settings (database path, plugin search paths).
    /// * `json` - Whether commands should emit JSON output.
    ///
    /// # Errors
    ///
    /// Returns [`bc_api::BcError::Conflict`] if a restore is pending while a
    /// server holds the database, or another [`crate::error::CliError`] if that
    /// restore fails, the database directory cannot be created, the database
    /// cannot be opened, migrations fail, or the plugin registry cannot
    /// initialise.
    #[inline]
    pub async fn open(settings: &bc_config::Settings, json: bool) -> crate::error::CliResult<Self> {
        let db_path = settings.db_path();
        tracing::info!(db_path = %db_path.display(), "opening database");

        if let Some(parent) = db_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)
                .map_err(|e| bc_core::BcError::InvalidInput(e.to_string()))?;
        }

        bc_service::settle_pending_restore(&db_path).await?;

        let backup_section = settings.backup();
        let policy = bc_core::BackupPolicy::new(
            backup_section.resolved_dir(),
            backup_section.retain_count(),
            backup_section.retain_days(),
            backup_section.auto_pre_migration(),
        );
        let pool = bc_core::open_db_with_backup(&db_path, &policy).await?;
        let ledger_id = bc_core::ensure_ledger_id(&pool).await?;

        let plugin_registry =
            bc_plugins::PluginRegistry::load(settings.plugin_paths(), settings.documents_root())
                .map_err(|e| bc_core::BcError::InvalidInput(e.to_string()))?;
        let importers = std::sync::Arc::new(plugin_registry.build_importer_registry());

        let commodities = bc_core::CommodityService::new(pool.clone());
        commodities.seed_defaults().await?;

        let transactions = bc_core::TransactionService::new(pool.clone());
        let sources = bc_core::SourceService::new(pool.clone());
        let accounts = bc_core::AccountService::new(pool.clone());
        let tags = bc_core::TagService::new(pool.clone());
        let batches = bc_core::ImportBatchService::new(pool.clone());
        let profiles = bc_core::ImportProfileService::new(pool.clone());
        let backup = std::sync::Arc::new(bc_core::BackupService::new(
            pool.clone(),
            db_path.clone(),
            ledger_id,
            policy,
        ));
        let engine = bc_core::ImportEngine::builder()
            .transactions(transactions.clone())
            .sources(sources.clone())
            .accounts(accounts.clone())
            .commodities(commodities.clone())
            .tags(tags.clone())
            .batches(batches.clone())
            .profiles(profiles.clone())
            .importers(std::sync::Arc::clone(&importers))
            .backup(std::sync::Arc::clone(&backup))
            .snapshot_before_write(backup_section.auto_pre_import())
            .build();

        let fx = bc_core::noop_fx();
        Ok(Self {
            json,
            fortnightly_anchor: settings.fortnightly_anchor(),
            fy_start_month: settings.financial_year_start_month(),
            fy_start_day: settings.financial_year_start_day(),
            plugin_registry,
            importers,
            accounts,
            commodities,
            transactions,
            sources,
            balances: bc_core::BalanceEngine::new(pool.clone()),
            profiles,
            assets: bc_core::AssetService::new(pool.clone()),
            loans: bc_core::LoanService::new(pool.clone()),
            budgets: bc_core::BudgetService::new(pool.clone()),
            tags,
            metadata: bc_core::MetadataService::new(pool.clone()),
            backup,
            db_path,
            transfers: bc_core::TransferService::new(pool.clone()),
            batches,
            engine,
            auto_pre_import: backup_section.auto_pre_import(),
            auto_pre_discard: backup_section.auto_pre_discard(),
            round_trip: bc_core::roundtrip::RoundTripService::new(pool.clone()),
            budget_status: bc_core::BudgetStatusEngine::new(pool, std::sync::Arc::clone(&fx)),
            fx,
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
