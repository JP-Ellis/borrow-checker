//! BorrowChecker core engine.
//!
//! Provides the append-only event log, SQLite read projections,
//! account and transaction services, balance engine, and settings store.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
#![expect(
    clippy::pub_use,
    reason = "re-exports are intentional for an ergonomic public API surface"
)]

pub(crate) mod account;
pub(crate) mod accrual;
#[cfg(feature = "api")]
pub mod api;
pub(crate) mod asset;
pub mod backup;
pub(crate) mod balance;
pub(crate) mod budget;
pub(crate) mod budget_partition;
pub(crate) mod budget_tree;
pub(crate) mod commodity;
pub(crate) mod cost_currency;
pub(crate) mod db;
pub(crate) mod db_lock;
pub(crate) mod error;
pub(crate) mod events;
pub(crate) mod export;
pub(crate) mod fx;
pub(crate) mod headline;
pub(crate) mod import;
pub(crate) mod import_drift;
pub(crate) mod import_exec;
pub(crate) mod ledger;
pub(crate) mod legs;
pub(crate) mod loan;
pub(crate) mod metadata;
pub(crate) mod period_overlap;
pub(crate) mod quote;
pub(crate) mod report;
pub mod report_plugin;
pub mod residual;
pub(crate) mod reversal;
pub mod roundtrip;
pub mod search;
pub(crate) mod settings;
pub(crate) mod source;
pub(crate) mod tag;
pub(crate) mod transaction;
pub(crate) mod transfer;
pub(crate) mod warning;

pub use account::AccountPatch;
pub use account::Acquisition;
pub use account::ArchivePreview;
pub use account::Cascade;
pub use account::ClosePreview;
pub use account::Created as CreatedAccounts;
pub use account::PathSpec;
pub use account::Service as AccountService;
pub use asset::Service as AssetService;
pub use backup::BackupKind;
pub use backup::BackupPolicy;
pub use backup::BackupRecord;
pub use backup::Service as BackupService;
pub use balance::AccountTotals;
pub use balance::Engine as BalanceEngine;
pub use balance::NetWorth;
pub use balance::NetWorthRow;
pub use balance::PostingBucket;
pub use balance::ScopeLedger;
pub use balance::Valuation;
pub use bc_models::BudgetWindow;
pub use bc_models::governing_revision;
pub use budget::BudgetService;
pub use budget::BudgetStatus;
pub use budget::BudgetStatusEngine;
pub use budget::PostingKey;
pub use budget::ValuedPosting;
pub use budget::WindowValuation;
pub use budget::sign_flips;
pub use budget_tree::BudgetOverview;
pub use budget_tree::BudgetTreeItem;
pub use budget_tree::BudgetTreeService;
pub use budget_tree::BudgetTreeSummary;
pub use budget_tree::Figure;
pub use budget_tree::NativePeriodStatus;
pub use budget_tree::RowKind;
pub use budget_tree::RowPosting;
pub use commodity::Service as CommodityService;
pub use db::open_db;
pub use db::open_db_at;
pub use db::open_db_with_backup;
pub use db_lock::DbLock;
pub use db_lock::OpenLock;
pub use db_lock::SwapLock;
pub use error::BcError;
pub use error::BcResult;
pub use events::DeletedPosting;
pub use events::DeletedTransaction;
pub use events::Event;
pub use events::EventRecord;
pub use events::SqliteStore as SqliteEventStore;
pub use export::AccountEntry as ExportAccountEntry;
pub use export::BalanceEntry as ExportBalanceEntry;
pub use export::BudgetEntry as ExportBudgetEntry;
pub use export::CommodityEntry as ExportCommodityEntry;
pub use export::Error as ExportError;
pub use export::Exporter;
pub use export::File as ExportFile;
pub use export::Level as ExportLevel;
pub use export::PostingEntry as ExportPostingEntry;
pub use export::Snapshot as ExportSnapshot;
pub use export::TransactionEntry as ExportTransactionEntry;
pub use fx::FxError;
pub use fx::FxRateService;
pub use fx::NoopFxRateService;
pub use fx::noop_fx;
pub use headline::Headline;
pub use import::AccountClose;
pub use import::AccountOpen;
pub use import::Config as ImportConfig;
pub use import::Declaration;
pub use import::Directive;
pub use import::Error as ImportError;
pub use import::Importer;
pub use import::NativePosting;
pub use import::NativeTransaction;
pub use import::Output as ImportOutput;
pub use import::RawMetaEntry;
pub use import::RawMetaValue;
pub use import::RawPosting;
pub use import::RawTransaction;
pub use import::SourceLocation;
pub use import::SourceName;
pub use import::SourceOutcome;
pub use import::SourceStatus;
pub use import::StatementLocation;
pub use import::account_path::AccountPath;
pub use import::account_path::AccountResolver;
pub use import::account_path::Resolution;
pub use import::batch::AccountRecord as ImportBatchAccountRecord;
pub use import::batch::Counts as ImportBatchCounts;
pub use import::batch::ImportBatch;
pub use import::batch::Service as ImportBatchService;
pub use import::commodity::CommodityResolver;
pub use import::declare::DeclarationKind;
pub use import::declare::DeclaredAccount;
pub use import::discard::Dependant as DiscardDependant;
pub use import::discard::Outcome as DiscardOutcome;
pub use import::discard::Record as DiscardRecord;
pub use import::engine::FailureStage;
pub use import::engine::ImportEngine;
pub use import::engine::Mode as ImportMode;
pub use import::engine::ProfileFailure;
pub use import::engine::ProfileRef;
pub use import::engine::ProfileResult;
pub use import::engine::ProfileRun;
pub use import::engine::Selection as ImportSelection;
pub use import::engine::SourceFingerprint;
pub use import::engine::SyncReport;
pub use import::fill::KeyFill;
pub use import::fill::MetadataFill;
pub use import::profile::ImportProfile;
pub use import::profile::Service as ImportProfileService;
pub use import::registry::Factory as ImporterFactory;
pub use import::registry::LazyRegistry as LazyImporterRegistry;
pub use import::registry::Registry as ImporterRegistry;
pub use import_drift::BalanceCheck;
pub use import_drift::BalanceCheckStatus;
pub use import_drift::UncheckedReason;
pub use import_exec::Abort as ImportAbort;
pub use import_exec::Blocker;
pub use import_exec::Diagnostic;
pub use import_exec::ImportOutcome;
pub use import_exec::ImportPlan;
pub use import_exec::LegFate;
pub use import_exec::PlannedLeg;
pub use import_exec::PlannedRow;
pub use import_exec::RowFate;
pub use import_exec::SkipCause;
pub use import_exec::execute_import;
pub use import_exec::plan_import;
pub use ledger::ensure_ledger_id;
pub use loan::Service as LoanService;
pub use metadata::registry::Deletion;
pub use metadata::registry::Registered;
pub use metadata::registry::Retyped;
pub use metadata::registry::Service as MetadataService;
pub use metadata::usage::Usage as MetaKeyUsage;
pub use period_overlap::PeriodOverlap;
pub use report::Report as CategoryReport;
pub use report::Row as CategoryRow;
pub use report::category_totals;
pub use report_plugin::Config as ReportConfig;
pub use report_plugin::DefinitionService as ReportDefinitionService;
pub use report_plugin::Error as ReporterError;
pub use report_plugin::LedgerError as ReportLedgerError;
pub use report_plugin::Registry as ReporterRegistry;
pub use report_plugin::ReportDefinition;
pub use report_plugin::ReportLedger;
pub use report_plugin::Reporter;
pub use settings::Store as SettingsStore;
pub use source::PostingProvenance;
pub use source::ProvenanceSummary;
pub use source::RejectedLeg;
pub use source::RejectedRow;
pub use source::ReleaseTarget;
pub use source::Service as SourceService;
pub use source::SlotHolder;
pub use source::StoredLeg;
pub use tag::Created as CreatedTags;
pub use tag::Service as TagService;
pub use transaction::DeleteMode;
pub use transaction::DeleteOutcome;
pub use transaction::Service as TransactionService;
pub use transaction::refuse_reversal_edit;
pub use transaction::validate_postings;
pub use transfer::Service as TransferService;
pub use transfer::TransferSuggestion;
pub use warning::BalanceDrift;
pub use warning::DeclaredField;
pub use warning::DriftCause;
pub use warning::DriftKind;
pub use warning::Warned;
pub use warning::Warning;

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod migration_smoke {
    #[sqlx::test(migrations = "./migrations")]
    async fn transaction_sources_table_exists(pool: sqlx::SqlitePool) {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='transaction_sources'",
        )
        .fetch_one(&pool)
        .await
        .expect("query sqlite_master");
        pretty_assertions::assert_eq!(count, 1, "transaction_sources table must exist");
    }
}
