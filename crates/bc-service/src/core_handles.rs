//! The core services behind a state, for CLI commands that call them directly.

use std::sync::Arc;

use crate::AppState;

/// Clones of the core services behind an [`AppState`].
///
/// They share its connection pool, plugins and backup policy, so a process
/// that uses both still opens the ledger once.
#[non_exhaustive]
pub struct CoreHandles {
    /// The loaded plugins, or `None` when the registry failed to initialise.
    pub plugin_registry: Option<bc_plugins::PluginRegistry>,
    /// Importers by name.
    pub importers: Arc<bc_core::ImporterRegistry>,
    /// Account service.
    pub accounts: bc_core::AccountService,
    /// Commodity registry service.
    pub commodities: bc_core::CommodityService,
    /// Transaction service.
    pub transactions: bc_core::TransactionService,
    /// Import-provenance service.
    pub sources: bc_core::SourceService,
    /// Balance engine.
    pub balances: bc_core::BalanceEngine,
    /// Import profile storage.
    pub profiles: bc_core::ImportProfileService,
    /// Asset valuation and depreciation service.
    pub assets: bc_core::AssetService,
    /// Loan terms and amortisation service.
    pub loans: bc_core::LoanService,
    /// Budget CRUD service.
    pub budgets: bc_core::BudgetService,
    /// Budget status engine.
    pub budget_status: bc_core::BudgetStatusEngine,
    /// Rate source for reports that value one commodity in another.
    pub fx: Arc<dyn bc_core::FxRateService>,
    /// Tag service.
    pub tags: bc_core::TagService,
    /// Metadata key registry.
    pub metadata: bc_core::MetadataService,
    /// Backup service.
    pub backup: Arc<bc_core::BackupService>,
    /// Import batch provenance service.
    pub batches: bc_core::ImportBatchService,
    /// Runs import profiles.
    pub engine: bc_core::ImportEngine,
    /// Whether to snapshot before an import or an apply writes.
    pub auto_pre_import: bool,
    /// Whether to snapshot before discarding an import batch.
    pub auto_pre_discard: bool,
    /// Builds export snapshots and applies edited exports.
    pub round_trip: bc_core::roundtrip::RoundTripService,
}

impl AppState {
    /// Returns clones of the core services behind this state.
    ///
    /// # Returns
    ///
    /// Handles that share this state's connection pool.
    #[must_use = "returns the handles and changes nothing"]
    pub fn core_handles(&self) -> CoreHandles {
        CoreHandles {
            plugin_registry: self.plugin_registry.clone(),
            importers: Arc::clone(&self.importers),
            accounts: self.accounts.clone(),
            commodities: self.commodities.clone(),
            transactions: self.transactions.clone(),
            sources: self.sources.clone(),
            balances: self.balance_engine.clone(),
            profiles: self.profiles.clone(),
            assets: self.assets.clone(),
            loans: self.loans.clone(),
            budgets: self.budgets.clone(),
            budget_status: self.budget_status.clone(),
            fx: Arc::clone(&self.fx),
            tags: self.tags.clone(),
            metadata: self.metadata.clone(),
            backup: Arc::clone(&self.backup),
            batches: self.batches.clone(),
            engine: self.engine.clone(),
            auto_pre_import: self.auto_pre_import,
            auto_pre_discard: self.auto_pre_discard,
            round_trip: self.round_trip.clone(),
        }
    }
}
