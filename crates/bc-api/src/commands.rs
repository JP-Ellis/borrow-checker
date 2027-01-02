//! Every command `bc-server` serves: its name, arguments and output.
//!
//! The `registry!` table lists each command once. It declares a marker type
//! per command, whose [`Command`] impl a caller and a handler both name, and
//! [`for_each_command!`](crate::for_each_command), which `bc_service::dispatch`
//! is generated from.
#![expect(
    clippy::exhaustive_structs,
    reason = "a caller builds arguments by literal, so a new field breaks every caller"
)]

mod account;
mod asset;
mod budget;
mod commodities;
mod export;
mod import;
mod metadata;
mod report;
mod report_plugin;
mod transaction;

pub use account::ArchiveAccountArgs;
pub use account::CloseAccountArgs;
pub use account::CreateAccountArgs;
pub use account::CreateAccountPathArgs;
pub use account::GetAccountDetailArgs;
pub use account::PreviewArchiveAccountArgs;
pub use account::PreviewCloseAccountArgs;
pub use account::ReopenAccountArgs;
pub use account::UnarchiveAccountArgs;
pub use account::UpdateAccountArgs;
pub use asset::AmortizationScheduleArgs;
pub use asset::BookValueArgs;
pub use asset::RecordDepreciationArgs;
pub use asset::RecordValuationArgs;
pub use asset::SetLoanTermsArgs;
pub use budget::AmendBudgetArgs;
pub use budget::ArchiveBudgetArgs;
pub use budget::BudgetStatusArgs;
pub use budget::CreateBudgetArgs;
pub use budget::EffectiveDate;
pub use budget::GetBudgetOverviewArgs;
pub use budget::GetBudgetRowTransactionsArgs;
pub use budget::GetNativePeriodsArgs;
pub use budget::ListBudgetRevisionsArgs;
pub use budget::ListBudgetsArgs;
pub use budget::RemoveBudgetRevisionArgs;
pub use budget::ResolveEffectiveDateArgs;
pub use budget::ReviseBudgetArgs;
pub use commodities::FindCommodityArgs;
pub use commodities::PatchCommodityArgs;
pub use export::ApplyTransactionsArgs;
pub use export::ExportLedgerArgs;
pub use import::CreateImportProfileArgs;
pub use import::DeleteImportProfileArgs;
pub use import::GetImportProfileArgs;
pub use import::ListStatementsArgs;
pub use import::PreviewUploadArgs;
pub use import::RemoveStatementArgs;
pub use import::StatementFile;
pub use import::SyncProfilesArgs;
pub use import::UpdateImportProfileArgs;
pub use metadata::DeleteMetadataKeyArgs;
pub use metadata::RegisterMetadataKeyArgs;
pub use report::CategoryReportArgs;
pub use report::NetWorthArgs;
pub use report_plugin::CreateReportDefinitionArgs;
pub use report_plugin::ReportNameArgs;
pub use report_plugin::ReportParam;
pub use report_plugin::RunReportArgs;
pub use report_plugin::UpdateReportDefinitionArgs;
use serde::Serialize;
use serde::de::DeserializeOwned;
pub use transaction::AmendTransactionArgs;
pub use transaction::RecordTransactionArgs;
use ts_rs::TS;

/// One command: what it is called on the wire, what it takes and what it
/// returns.
pub trait Command {
    /// The name in `POST /rpc/{name}`.
    const NAME: &'static str;
    /// What it does, from its doc comment in the `registry!` table.
    const DOCS: &'static str;
    /// Whether it changes stored data, in the ledger, its backups or its
    /// config. A command that only sometimes does counts as one that does.
    const WRITES: bool;
    /// The arguments, a JSON object on the wire.
    type Args: Serialize + DeserializeOwned + TS + 'static;
    /// The result on success, sent as the `value` of a [`Reply`](crate::Reply).
    type Output: Serialize + DeserializeOwned + TS + 'static;
}

/// Reads the `read` or `write` that starts a `registry!` entry.
macro_rules! writes {
    (read) => {
        false
    };
    (write) => {
        true
    };
}

/// Declares the commands from `read Marker = "wire_name", Args => Output;`
/// entries, where a command that changes stored data says `write`.
///
/// The leading `$` is passed in because a macro cannot otherwise write one into
/// the macro it defines.
macro_rules! registry {
    ($d:tt $($(#[doc = $doc:literal])+ $access:ident $name:ident = $wire:literal, $args:ty => $output:ty;)+) => {
        $(
            $(#[doc = $doc])+
            #[derive(Debug, Clone, Copy)]
            #[non_exhaustive]
            pub struct $name;

            impl Command for $name {
                type Args = $args;
                type Output = $output;

                const NAME: &'static str = $wire;
                const DOCS: &'static str = concat!($($doc, "\n"),+);
                const WRITES: bool = writes!($access);
            }
        )+

        /// Calls `$callback!` with the type of every command, comma-separated.
        #[macro_export]
        macro_rules! for_each_command {
            ($d callback:path) => {
                $d callback! { $($crate::commands::$name),+ }
            };
        }
    };
}

registry! {
    $
    // MARK: Accounts

    /// Lists all active accounts.
    read ListAccounts = "list_accounts", NoArgs => Vec<crate::AccountNode>;

    /// Lists every account, archived included, with its editable fields,
    /// in tree order.
    read ListAccountDetails = "list_account_details", NoArgs => Vec<crate::AccountDetail>;

    /// Gets one account, named by ID or colon path, with its editable fields.
    read GetAccountDetail = "get_account_detail", GetAccountDetailArgs => crate::AccountDetail;

    /// Creates an account.
    write CreateAccount = "create_account", CreateAccountArgs => crate::AccountDetail;

    /// Creates an account from a colon path, with any missing ancestors.
    ///
    /// An account already at the path is reused when every attribute given
    /// matches it, and refused when one differs. Ancestors get only a name and
    /// a type.
    write CreateAccountPath = "create_account_path", CreateAccountPathArgs => crate::CreatedAccounts;

    /// Applies a patch to an account whose event count is unchanged.
    write UpdateAccount = "update_account", UpdateAccountArgs => crate::AccountDetail;

    /// Closes an account on a date, optionally with its open descendants.
    write CloseAccount = "close_account", CloseAccountArgs => ();

    /// Reopens a closed account.
    write ReopenAccount = "reopen_account", ReopenAccountArgs => ();

    /// Archives an account, optionally with its active descendants.
    write ArchiveAccount = "archive_account", ArchiveAccountArgs => ();

    /// Unarchives an archived account.
    write UnarchiveAccount = "unarchive_account", UnarchiveAccountArgs => ();

    /// Previews what closing an account on a date would do.
    read PreviewCloseAccount = "preview_close_account", PreviewCloseAccountArgs => crate::ClosePreviewDto;

    /// Previews what archiving an account would do.
    read PreviewArchiveAccount = "preview_archive_account", PreviewArchiveAccountArgs => crate::ArchivePreviewDto;

    // MARK: Assets

    /// Records an asset account's market value on a date, returning the
    /// valuation's ID.
    ///
    /// The gap between `value` and the account's balance on `date` is posted
    /// against `counterpart`.
    write RecordValuation = "record_valuation", RecordValuationArgs => String;

    /// Records an asset account's depreciation since the last one recorded, or
    /// since it was acquired.
    write RecordDepreciation = "record_depreciation", RecordDepreciationArgs => ();

    /// Sets the loan terms of an asset account, replacing any earlier ones.
    write SetLoanTerms = "set_loan_terms", SetLoanTermsArgs => ();

    /// Computes a loan's repayments from its latest terms and the current
    /// balances of its offset accounts.
    read AmortizationSchedule = "amortization_schedule", AmortizationScheduleArgs => crate::AmortizationSchedule;

    /// Reports an asset account's acquisition cost less its recorded
    /// depreciation, or `None` without an acquisition cost.
    read BookValue = "book_value", BookValueArgs => Option<crate::Amount>;

    // MARK: Transactions

    /// Creates a new transaction.
    write CreateTransaction = "create_transaction", CreateTransactionArgs => crate::CreatedTransaction;

    /// Records a transaction whose accounts, tags and metadata are named as
    /// typed. It is stored reconciled, since a person entered it.
    ///
    /// Nothing is written, tags included, when any check fails.
    write RecordTransaction = "record_transaction", RecordTransactionArgs => crate::RecordedTransaction;

    /// Changes parts of a stored transaction, with accounts, tags, metadata and
    /// postings named as typed.
    ///
    /// Whatever no change names is kept. Nothing is written, tags included,
    /// when any check fails. The write is refused with a conflict when the
    /// transaction changed since the command read it. Tags the command created
    /// by then stay, and the error names them.
    write AmendTransaction = "amend_transaction", AmendTransactionArgs => crate::AmendedTransaction;

    /// Applies a desired transaction state (edit in place).
    write EditTransaction = "edit_transaction", EditTransactionArgs => ();

    /// Sets a transaction's reconciliation state.
    write SetReconciliation = "set_reconciliation", SetReconciliationArgs => ();

    /// Reverses a transaction, creating a linked negated reversal transaction.
    write ReverseTransaction = "reverse_transaction", ReverseTransactionArgs => String;

    /// Deletes a transaction, keeping or forgetting its import provenance.
    write DeleteTransaction = "delete_transaction", DeleteTransactionArgs => crate::DeleteOutcome;

    /// Summarises the import provenance a transaction carries.
    read TransactionProvenance = "transaction_provenance", TransactionProvenanceArgs => crate::TransactionProvenance;

    /// Lists rejected statement rows.
    read ListRejectedSources = "list_rejected_sources", ListRejectedSourcesArgs => Vec<crate::RejectedRow>;

    /// Releases rejected statement rows so a re-import can offer them again.
    write ReleaseRejectedSources = "release_rejected_sources", ReleaseRejectedSourcesArgs => u64;

    /// Loads one transaction by ID.
    read GetTransaction = "get_transaction", GetTransactionArgs => crate::Transaction;

    /// Runs a structured transaction search.
    read SearchTransactions = "search_transactions", SearchTransactionsArgs => Vec<crate::FilteredTransaction>;

    /// Loads the audit trail for a transaction.
    read GetTransactionAudit = "get_transaction_audit", GetTransactionAuditArgs => Vec<crate::AuditEntry>;

    // MARK: Register and account figures

    /// Gets inflow, outflow, internal and balance stats for an account over
    /// the `date_from`–`date_until` window.
    read GetAccountStats = "get_account_stats", GetAccountStatsArgs => crate::AccountStats;

    /// Fetches one page of the account register with running balances.
    read RegisterPage = "register_page", RegisterPageArgs => crate::RegisterPage;

    /// Gets period-bucketed cash-flow data for a sparkline chart.
    read GetAccountSparkline = "get_account_sparkline", GetAccountSparklineArgs => Vec<crate::SparkPoint>;

    // MARK: Reports

    /// Reports net worth over the asset and liability accounts.
    ///
    /// Archived accounts are included, and one is listed only while it holds
    /// something. An unregistered commodity is refused.
    read NetWorth = "net_worth", NetWorthArgs => crate::NetWorth;

    /// Totals postings by account over a window, rolled up the account tree.
    ///
    /// A posting counts on its transaction's date, and a spread does not move
    /// it. Archived accounts are included. An unregistered commodity is
    /// refused.
    read CategoryReport = "category_report", CategoryReportArgs => crate::CategoryReport;

    // MARK: Report plugins

    /// Lists every report definition by name, and whether its report plugin is
    /// loaded.
    read ListReportDefinitions = "list_report_definitions", NoArgs => Vec<crate::ReportDefinitionInfo>;

    /// Saves a report definition.
    ///
    /// One whose report plugin is not loaded is saved with a warning. A loaded
    /// plugin checks the config, and nothing is saved when it refuses.
    write CreateReportDefinition = "create_report_definition", CreateReportDefinitionArgs => crate::ReportDefinitionDetail;

    /// Gets one report definition with its config.
    read GetReportDefinition = "get_report_definition", ReportNameArgs => crate::ReportDefinitionDetail;

    /// Changes the given fields of a report definition and leaves the rest.
    ///
    /// A new plugin or config is checked as in `create_report_definition`. A
    /// rename checks neither.
    write UpdateReportDefinition = "update_report_definition", UpdateReportDefinitionArgs => crate::ReportDefinitionDetail;

    /// Deletes a report definition.
    write DeleteReportDefinition = "delete_report_definition", ReportNameArgs => ();

    /// Gets what a report is and the parameters a run takes.
    ///
    /// A definition whose plugin is not loaded is refused.
    read DescribeReport = "describe_report", ReportNameArgs => crate::ReportInfo;

    /// Runs a report and returns its document. Nothing is stored.
    ///
    /// A definition whose plugin is not loaded is refused, and so is a
    /// parameter that `describe_report` does not accept.
    read RunReport = "run_report", RunReportArgs => crate::ReportDocument;

    // MARK: Export

    /// Renders transactions through an exporter plugin and returns the files.
    ///
    /// Nothing is written on the server.
    read ExportLedger = "export_ledger", ExportLedgerArgs => crate::ExportedLedger;

    /// Applies an edited working export as one import batch.
    ///
    /// A file with any problem is refused whole, listing every problem, one
    /// per line. Otherwise each transaction that was changed, reconciled or
    /// deleted since the export is refused and the rest are written, each
    /// flagged for review if `flag` is set. The file is read on its own: an
    /// `include` in it is a problem.
    write ApplyTransactions = "apply_transactions", ApplyTransactionsArgs => crate::ApplyReport;

    // MARK: Backup

    /// Snapshots the database to the managed backup directory.
    write BackupDatabase = "backup_database", NoArgs => crate::BackupInfo;

    /// Lists existing backups.
    read ListBackups = "list_backups", NoArgs => Vec<crate::BackupInfo>;

    /// Deletes one backup from the open ledger's pool.
    write DeleteBackup = "delete_backup", DeleteBackupArgs => ();

    /// Restores the database from a backup file (restarts the server).
    write RestoreDatabase = "restore_database", RestoreDatabaseArgs => ();

    /// Reads the current backup settings.
    read GetBackupSettings = "get_backup_settings", NoArgs => crate::BackupSettings;

    /// Persists updated backup settings.
    write UpdateBackupSettings = "update_backup_settings", UpdateBackupSettingsArgs => ();

    // MARK: Budget

    /// Gets budget tree and summary for a display window.
    ///
    /// The window is the calendar period of `period_type` holding
    /// `period_start`, the same for every budget. A budget whose own periods
    /// do not line up with it has its target pro-rated over the overlap.
    /// `budget_status` reports each budget over its own period, so the two
    /// can show different figures for one budget on one day.
    read GetBudgetOverview = "get_budget_overview", GetBudgetOverviewArgs => crate::BudgetOverview;

    /// Gets native period breakdown for one budget in a display window.
    read GetNativePeriods = "get_native_periods", GetNativePeriodsArgs => Vec<crate::NativePeriodRow>;

    /// Gets the transactions behind one budget tree row.
    read GetBudgetRowTransactions = "get_budget_row_transactions", GetBudgetRowTransactionsArgs => Vec<crate::BudgetRowTransaction>;

    /// Lists a budget's revisions for a display window.
    read ListBudgetRevisions = "list_budget_revisions", ListBudgetRevisionsArgs => Vec<crate::BudgetRevisionView>;

    /// Resolves a snap effective date to the next grid boundary.
    read ResolveEffectiveDate = "resolve_effective_date", ResolveEffectiveDateArgs => EffectiveDate;

    /// Adds or amends a budget revision.
    write ReviseBudget = "revise_budget", ReviseBudgetArgs => crate::BudgetInfo;

    /// Removes a budget revision.
    write RemoveBudgetRevision = "remove_budget_revision", RemoveBudgetRevisionArgs => ();

    /// Lists the active budgets, each with the revision governing a date.
    read ListBudgets = "list_budgets", ListBudgetsArgs => Vec<crate::BudgetInfo>;

    /// Reports every active budget over its own period holding a date.
    ///
    /// Each budget's window is one period of its governing revision, counted
    /// from that revision's `effective_from`: a monthly budget effective on
    /// the 15th runs from the 15th to the 14th. `get_budget_overview` reports
    /// one calendar window for all budgets, so the two can show different
    /// figures for one budget on one day.
    read BudgetStatus = "budget_status", BudgetStatusArgs => Vec<crate::BudgetStatusRow>;

    /// Changes some fields of one budget revision, and never adds a revision.
    ///
    /// It amends the revision governing `as_of`, or the first revision when
    /// `as_of` precedes them all. `governing` in the reply is the amended
    /// revision.
    write AmendBudget = "amend_budget", AmendBudgetArgs => crate::BudgetInfo;

    /// Archives a budget.
    write ArchiveBudget = "archive_budget", ArchiveBudgetArgs => ();

    /// Creates a new budget on an account.
    ///
    /// `governing` in the reply is the budget's first revision, even when it
    /// takes effect later.
    write CreateBudget = "create_budget", CreateBudgetArgs => crate::BudgetInfo;

    // MARK: Commodities

    /// Lists registered commodities/currencies.
    read ListCurrencies = "list_currencies", NoArgs => Vec<crate::CommodityInfo>;

    /// Finds the commodity a code, symbol or alias names.
    ///
    /// A code matches in any case, a symbol or an alias exactly.
    read FindCommodity = "find_commodity", FindCommodityArgs => crate::CommodityInfo;

    /// Creates a new commodity/currency.
    write CreateCurrency = "create_currency", CreateCurrencyArgs => crate::CommodityInfo;

    /// Changes the given fields of a commodity and leaves the rest.
    write PatchCommodity = "patch_commodity", PatchCommodityArgs => crate::CommodityInfo;

    /// Deletes a commodity/currency.
    write DeleteCurrency = "delete_currency", DeleteCurrencyArgs => ();

    // MARK: Metadata keys

    /// Lists every registered metadata key with its type.
    read ListMetadataKeys = "list_metadata_keys", NoArgs => Vec<crate::MetaKeyDefDto>;

    /// Counts the entries stored under every registered metadata key.
    read MetadataUsage = "metadata_usage", NoArgs => Vec<crate::MetadataKeyUsage>;

    /// Registers a metadata key with a type; an existing key keeps its own.
    write RegisterMetadataKey = "register_metadata_key", RegisterMetadataKeyArgs => crate::RegisteredKey;

    /// Changes a metadata key's registered type, re-asserting every stored
    /// value against it.
    write RetypeMetadataKey = "retype_metadata_key", RetypeMetadataKeyArgs => crate::RetypeCounts;

    /// Renames a metadata key, returning how many entries moved with it.
    write RenameMetadataKey = "rename_metadata_key", RenameMetadataKeyArgs => u64;

    /// Deletes a metadata key, returning the entries removed with it.
    write DeleteMetadataKey = "delete_metadata_key", DeleteMetadataKeyArgs => crate::MetadataUsage;

    // MARK: Plugins and settings

    /// Lists installed plugins.
    read ListPlugins = "list_plugins", NoArgs => Vec<crate::PluginInfo>;

    /// Gets the settings the ledger was opened with.
    ///
    /// An edit to the config file shows here once the server restarts.
    read GetSettings = "get_settings", NoArgs => crate::SettingsInfo;

    // MARK: Tags

    /// Creates the full colon-path tag hierarchy, returning the leaf ID.
    write CreateTag = "create_tag", CreateTagArgs => String;

    /// Renames a tag, keeping its subtree.
    write RenameTag = "rename_tag", RenameTagArgs => ();

    /// Deletes a tag.
    write DeleteTag = "delete_tag", DeleteTagArgs => ();

    /// Lists all tags as id/path pairs.
    read ListTags = "list_tags", NoArgs => Vec<crate::TagInfo>;

    // MARK: Transfers

    /// Merges two single-posting transactions into one.
    write MergeTransactions = "merge_transactions", MergeTransactionsArgs => ();

    /// Reverses the most recent merge on a transaction.
    write UnmergeTransaction = "unmerge_transaction", UnmergeTransactionArgs => String;

    /// Proposes candidate transfer pairs for review.
    read SuggestTransfers = "suggest_transfers", NoArgs => Vec<crate::TransferSuggestion>;

    // MARK: Query

    /// Fetches every fact query text resolves against.
    read QueryCatalog = "query_catalog", NoArgs => crate::QueryCatalog;

    /// Lists a text metadata key's stored values containing a needle.
    read MetadataValues = "metadata_values", MetadataValuesArgs => Vec<crate::MetaValueCount>;

    // MARK: Import

    /// Lists every import profile and whether its importer is loaded.
    read ListImportProfiles = "list_import_profiles", NoArgs => crate::ImportProfiles;

    /// Creates an import profile.
    ///
    /// One whose importer is not loaded, or refuses the config, is saved with
    /// a warning.
    write CreateImportProfile = "create_import_profile", CreateImportProfileArgs => crate::ProfileDetail;

    /// Gets one import profile with its config.
    read GetImportProfile = "get_import_profile", GetImportProfileArgs => crate::ProfileDetail;

    /// Changes the given fields of an import profile and leaves the rest.
    ///
    /// The importer checks the config on every save, a rename included, and a
    /// refusal is a warning.
    write UpdateImportProfile = "update_import_profile", UpdateImportProfileArgs => crate::ProfileDetail;

    /// Deletes an import profile.
    ///
    /// The batches it ran stay, without a profile name, and so do their
    /// transactions.
    write DeleteImportProfile = "delete_import_profile", DeleteImportProfileArgs => ();

    /// Dry-runs an import profile and reports each row's fate.
    read PreviewImport = "preview_import", PreviewImportArgs => crate::PreviewResult;

    /// Checks statements as an upload would, then dry-runs the profile as if
    /// the accepted ones were stored. Stores nothing.
    read PreviewUpload = "preview_upload", PreviewUploadArgs => crate::UploadPreview;

    /// Lists the statement files an import profile reads, by name.
    read ListStatements = "list_statements", ListStatementsArgs => Vec<crate::StatementInfo>;

    /// Deletes a statement file that an import profile reads.
    ///
    /// A file is refused while the ledger holds postings that no other
    /// statement of the profile accounts for.
    write RemoveStatement = "remove_statement", RemoveStatementArgs => ();

    /// Runs an import profile, refusing a source that changed since
    /// its preview.
    write CommitImport = "commit_import", CommitImportArgs => crate::CommitResult;

    /// Runs one import profile, or every one in name order.
    ///
    /// A profile that fails does not stop the ones after it. The first
    /// write waits for one snapshot, when `backup.auto-pre-import` is on.
    /// A dry run writes nothing and takes no snapshot.
    write SyncProfiles = "sync_profiles", SyncProfilesArgs => crate::SyncReport;

    /// Lists every import batch, newest first.
    read ListImportBatches = "list_import_batches", NoArgs => Vec<crate::ImportBatchInfo>;

    /// Computes what discarding an import batch would do, writing
    /// nothing.
    read PreviewDiscard = "preview_discard", BatchArgs => crate::DiscardPreview;

    /// Discards an import batch, snapshotting first when
    /// `backup.auto-pre-discard` is on.
    write DiscardBatch = "discard_batch", BatchArgs => crate::DiscardInfo;
}

// MARK: Argument structs

/// Arguments of a command that takes none.
///
/// Serialises to `{}` and reads any JSON value, which it ignores.
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(from = "serde::de::IgnoredAny")]
#[ts(type = "Record<string, never>")]
#[expect(
    clippy::empty_structs_with_brackets,
    reason = "serde serialises `struct S {}` as `{}` but `struct S;` as `null`"
)]
pub struct NoArgs {}

impl From<serde::de::IgnoredAny> for NoArgs {
    #[inline]
    fn from(_: serde::de::IgnoredAny) -> Self {
        Self {}
    }
}

/// Arguments for the `create_transaction` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct CreateTransactionArgs {
    /// The transaction to create.
    pub tx: crate::NewTransaction,
}

/// Arguments for the `edit_transaction` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct EditTransactionArgs {
    /// The desired state.
    pub tx: crate::EditTransaction,
    /// The transaction as the editor loaded it.
    pub base: crate::EditTransaction,
}

/// Arguments for the `set_reconciliation` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct SetReconciliationArgs {
    /// Transaction ID.
    pub id: String,
    /// The new state.
    pub reconciliation: crate::Reconciliation,
}

/// Arguments for the `reverse_transaction` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct ReverseTransactionArgs {
    /// Transaction ID.
    pub id: String,
}

/// Arguments for the `delete_transaction` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct DeleteTransactionArgs {
    /// Transaction ID.
    pub id: String,
    /// Drop the import provenance too, so a re-import offers the rows again.
    pub forget_provenance: bool,
}

/// Arguments for the `transaction_provenance` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct TransactionProvenanceArgs {
    /// Transaction ID.
    pub id: String,
}

/// Arguments for the `list_rejected_sources` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct ListRejectedSourcesArgs {
    /// Restrict to one account, by path or ID; `None` lists every account.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub account: Option<String>,
}

/// Arguments for the `release_rejected_sources` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct ReleaseRejectedSourcesArgs {
    /// `source_ref_…` or `transaction_…` IDs to release.
    pub targets: Vec<String>,
}

/// Arguments for the `get_account_stats` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct GetAccountStatsArgs {
    /// Account ID.
    pub account_id: String,
    /// Restrict to one commodity.
    pub commodity: Option<String>,
    /// Include descendant accounts.
    pub include_descendants: bool,
    /// Inclusive start; `None` for no lower bound.
    #[ts(as = "Option<crate::typescript::IsoDate>")]
    pub date_from: Option<jiff::civil::Date>,
    /// Exclusive end; `None` for no upper bound.
    #[ts(as = "Option<crate::typescript::IsoDate>")]
    pub date_until: Option<jiff::civil::Date>,
    /// Global transaction filter.
    pub filter: Option<crate::Filter>,
}

/// Arguments for the `search_transactions` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct SearchTransactionsArgs {
    /// The query text and window to search.
    pub filter: crate::Filter,
}

/// Arguments for the `register_page` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct RegisterPageArgs {
    /// The page request.
    pub request: crate::RegisterRequest,
}

/// Arguments for the `get_transaction_audit` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct GetTransactionAuditArgs {
    /// Transaction ID.
    pub id: String,
}

/// Arguments for the `get_account_sparkline` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct GetAccountSparklineArgs {
    /// Account ID.
    pub account_id: String,
    /// Restrict to one commodity.
    pub commodity: Option<String>,
    /// Include descendant accounts.
    pub include_descendants: bool,
    /// Number of buckets.
    pub count: Option<u32>,
    /// Bucket period.
    pub period: Option<crate::Period>,
    /// Last bucket's reference date.
    #[ts(as = "Option<crate::typescript::IsoDate>")]
    pub as_of: Option<jiff::civil::Date>,
    /// Global transaction filter.
    pub filter: Option<crate::Filter>,
}

/// Arguments for the `get_transaction` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct GetTransactionArgs {
    /// Transaction ID.
    pub id: String,
}

/// Arguments for the `restore_database` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct RestoreDatabaseArgs {
    /// Path of the backup to restore.
    pub path: String,
}

/// Arguments for the `delete_backup` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct DeleteBackupArgs {
    /// The backup's file name, as `list_backups` reports it.
    pub file_name: String,
}

/// Arguments for the `update_backup_settings` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct UpdateBackupSettingsArgs {
    /// The settings to persist.
    pub settings: crate::BackupSettings,
}

/// Arguments for the `create_currency` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct CreateCurrencyArgs {
    /// The commodity to create.
    pub info: crate::CommodityInfo,
}

/// Arguments for the `delete_currency` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct DeleteCurrencyArgs {
    /// Commodity ID.
    pub id: String,
}

/// Arguments for the `retype_metadata_key` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct RetypeMetadataKeyArgs {
    /// The key to retype.
    pub key: String,
    /// The type to give it.
    pub ty: crate::MetaTypeDto,
}

/// Arguments for the `rename_metadata_key` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct RenameMetadataKeyArgs {
    /// The key's current name.
    pub from: String,
    /// The name to give it.
    pub to: String,
}

/// Arguments for the `metadata_values` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct MetadataValuesArgs {
    /// The text key.
    pub key: String,
    /// The text each value must contain, ignoring ASCII case.
    pub needle: String,
    /// The most values to return.
    pub limit: u32,
}

/// Arguments for the `create_tag` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct CreateTagArgs {
    /// Colon-separated tag path.
    pub path: String,
}

/// Arguments for the `rename_tag` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct RenameTagArgs {
    /// Tag ID.
    pub id: String,
    /// New leaf name.
    pub new_name: String,
}

/// Arguments for the `delete_tag` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct DeleteTagArgs {
    /// Tag ID.
    pub id: String,
}

/// Arguments for the `merge_transactions` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct MergeTransactionsArgs {
    /// Transaction that keeps both legs.
    pub survivor: String,
    /// Transaction merged into the survivor.
    pub absorbed: String,
    /// Mark the survivor `Flagged`, whatever state the two were in.
    pub flag: bool,
}

/// Arguments for the `unmerge_transaction` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct UnmergeTransactionArgs {
    /// The merged transaction.
    pub transaction: String,
}

/// Arguments for the `preview_import` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct PreviewImportArgs {
    /// The profile's unique name.
    pub profile: String,
}

/// Arguments for the `commit_import` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct CommitImportArgs {
    /// The profile's unique name.
    pub profile: String,
    /// The fingerprint its preview reported; a source that now parses
    /// differently refuses the commit.
    pub fingerprint: String,
}

/// Arguments for the `preview_discard` and `discard_batch` commands.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct BatchArgs {
    /// The batch's id.
    pub batch: String,
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    fn sample_edit() -> crate::EditTransaction {
        crate::EditTransaction::new(
            "tx-1".to_owned(),
            jiff::civil::date(2026, 1, 3),
            "Supermarket".to_owned(),
            Vec::new(),
            crate::Reconciliation::Unreconciled,
            Vec::new(),
            vec![crate::EditPosting::new(
                Some("p-1".to_owned()),
                "acct-1".to_owned(),
                None,
                Vec::new(),
                Vec::new(),
                None,
                None,
            )],
        )
    }

    #[rstest]
    #[case::reverse(serde_json::json!({ "id": "tx-1" }))]
    fn reverse_args_round_trip(#[case] json: serde_json::Value) {
        let args: ReverseTransactionArgs = serde_json::from_value(json.clone()).expect("de");
        assert_eq!(serde_json::to_value(&args).expect("ser"), json);
    }

    #[test]
    fn provenance_args_round_trip() {
        let json = serde_json::json!({ "id": "tx-1" });
        let args: TransactionProvenanceArgs = serde_json::from_value(json.clone()).expect("de");
        assert_eq!(serde_json::to_value(&args).expect("ser"), json);
    }

    #[rstest]
    #[case::keep(serde_json::json!({ "id": "tx-1", "forget_provenance": false }))]
    #[case::forget(serde_json::json!({ "id": "tx-1", "forget_provenance": true }))]
    fn delete_args_round_trip(#[case] json: serde_json::Value) {
        let args: DeleteTransactionArgs = serde_json::from_value(json.clone()).expect("de");
        assert_eq!(serde_json::to_value(&args).expect("ser"), json);
    }

    #[rstest]
    #[case::all(serde_json::json!({ "account": null }))]
    #[case::one(serde_json::json!({ "account": "account_1" }))]
    fn list_rejected_args_round_trip(#[case] json: serde_json::Value) {
        let args: ListRejectedSourcesArgs = serde_json::from_value(json.clone()).expect("de");
        assert_eq!(serde_json::to_value(&args).expect("ser"), json);
    }

    #[test]
    fn list_rejected_args_default_to_all_accounts() {
        let args: ListRejectedSourcesArgs =
            serde_json::from_value(serde_json::json!({})).expect("de");
        assert_eq!(args.account, None);
    }

    #[test]
    fn release_args_round_trip() {
        let json = serde_json::json!({ "targets": ["transaction_1", "source_ref_2"] });
        let args: ReleaseRejectedSourcesArgs = serde_json::from_value(json.clone()).expect("de");
        assert_eq!(serde_json::to_value(&args).expect("ser"), json);
    }

    #[test]
    fn edit_args_carry_tx_and_base() {
        let json = serde_json::json!({ "tx": sample_edit(), "base": sample_edit() });
        let args: EditTransactionArgs = serde_json::from_value(json).expect("de");
        assert_eq!(args.tx, args.base);
    }

    #[test]
    fn retype_args_use_the_wire_names() {
        let args: RetypeMetadataKeyArgs =
            serde_json::from_value(serde_json::json!({ "key": "invoice", "ty": "number" }))
                .expect("de");
        assert_eq!(args.key, "invoice");
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test code")]
    fn register_page_args_nest_under_request() {
        let request = crate::RegisterRequest::new(
            crate::Filter::default(),
            "acct-1".to_owned(),
            false,
            None,
            100,
        );
        let json = serde_json::to_value(RegisterPageArgs { request }).expect("ser");
        assert_eq!(json["request"]["account_id"], "acct-1");
    }

    #[test]
    fn commit_args_use_the_wire_names() {
        let json = serde_json::json!({ "profile": "groceries", "fingerprint": "00000000000000ff" });
        let args: CommitImportArgs = serde_json::from_value(json.clone()).expect("de");
        assert_eq!(serde_json::to_value(&args).expect("ser"), json);
    }
}
