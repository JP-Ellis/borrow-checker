//! The core services behind a state, for CLI commands that call them directly.

use std::sync::Arc;

use crate::AppState;

/// Clones of the core services behind an [`AppState`].
///
/// They share its connection pool, plugins and backup policy, so a process
/// that uses both still opens the ledger once.
#[non_exhaustive]
pub struct CoreHandles {
    /// Account service.
    pub accounts: bc_core::AccountService,
    /// Commodity registry service.
    pub commodities: bc_core::CommodityService,
    /// Transaction service.
    pub transactions: bc_core::TransactionService,
    /// Import-provenance service.
    pub sources: bc_core::SourceService,
    /// Import profile storage.
    pub profiles: bc_core::ImportProfileService,
    /// Tag service.
    pub tags: bc_core::TagService,
    /// Backup service.
    pub backup: Arc<bc_core::BackupService>,
    /// Import batch provenance service.
    pub batches: bc_core::ImportBatchService,
    /// Runs import profiles.
    pub engine: bc_core::ImportEngine,
    /// Whether to snapshot before discarding an import batch.
    pub auto_pre_discard: bool,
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
            accounts: self.accounts.clone(),
            commodities: self.commodities.clone(),
            transactions: self.transactions.clone(),
            sources: self.sources.clone(),
            profiles: self.profiles.clone(),
            tags: self.tags.clone(),
            backup: Arc::clone(&self.backup),
            batches: self.batches.clone(),
            engine: self.engine.clone(),
            auto_pre_discard: self.auto_pre_discard,
        }
    }
}
