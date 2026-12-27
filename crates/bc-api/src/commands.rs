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

use serde::Serialize;
use serde::de::DeserializeOwned;
use ts_rs::TS;

/// One command: what it is called on the wire, what it takes and what it
/// returns.
pub trait Command {
    /// The name in `POST /rpc/{name}`.
    const NAME: &'static str;
    /// What it does, from its doc comment in the `registry!` table.
    const DOCS: &'static str;
    /// The arguments, a JSON object on the wire.
    type Args: Serialize + DeserializeOwned + TS + 'static;
    /// The result on success, sent as the `value` of a [`Reply`](crate::Reply).
    type Output: Serialize + DeserializeOwned + TS + 'static;
}

/// Declares the commands from `Marker = "wire_name", Args => Output;` entries.
///
/// The leading `$` is passed in because a macro cannot otherwise write one into
/// the macro it defines.
macro_rules! registry {
    ($d:tt $($(#[doc = $doc:literal])+ $name:ident = $wire:literal, $args:ty => $output:ty;)+) => {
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
    ListAccounts = "list_accounts", NoArgs => Vec<crate::AccountNode>;

    /// Lists every account, archived included, with its editable fields,
    /// in tree order.
    ListAccountDetails = "list_account_details", NoArgs => Vec<crate::AccountDetail>;

    /// Gets one account with its editable fields.
    GetAccountDetail = "get_account_detail", GetAccountDetailArgs => crate::AccountDetail;

    /// Creates an account.
    CreateAccount = "create_account", CreateAccountArgs => crate::AccountDetail;

    /// Applies a patch to an account whose event count is unchanged.
    UpdateAccount = "update_account", UpdateAccountArgs => crate::AccountDetail;

    /// Closes an account on a date, optionally with its open descendants.
    CloseAccount = "close_account", CloseAccountArgs => ();

    /// Reopens a closed account.
    ReopenAccount = "reopen_account", ReopenAccountArgs => ();

    /// Archives an account, optionally with its active descendants.
    ArchiveAccount = "archive_account", ArchiveAccountArgs => ();

    /// Unarchives an archived account.
    UnarchiveAccount = "unarchive_account", UnarchiveAccountArgs => ();

    /// Previews what closing an account on a date would do.
    PreviewCloseAccount = "preview_close_account", PreviewCloseAccountArgs => crate::ClosePreviewDto;

    /// Previews what archiving an account would do.
    PreviewArchiveAccount = "preview_archive_account", PreviewArchiveAccountArgs => crate::ArchivePreviewDto;

    // MARK: Transactions

    /// Lists transactions for a specific account.
    ListTransactions = "list_transactions", ListTransactionsArgs => Vec<crate::Transaction>;

    /// Creates a new transaction.
    CreateTransaction = "create_transaction", CreateTransactionArgs => crate::CreatedTransaction;

    /// Applies a desired transaction state (edit in place).
    EditTransaction = "edit_transaction", EditTransactionArgs => ();

    /// Sets a transaction's reconciliation state.
    SetReconciliation = "set_reconciliation", SetReconciliationArgs => ();

    /// Reverses a transaction, creating a linked negated reversal transaction.
    ReverseTransaction = "reverse_transaction", ReverseTransactionArgs => String;

    /// Deletes a transaction, keeping or forgetting its import provenance.
    DeleteTransaction = "delete_transaction", DeleteTransactionArgs => crate::DeleteOutcome;

    /// Summarises the import provenance a transaction carries.
    TransactionProvenance = "transaction_provenance", TransactionProvenanceArgs => crate::TransactionProvenance;

    /// Lists rejected statement rows.
    ListRejectedSources = "list_rejected_sources", ListRejectedSourcesArgs => Vec<crate::RejectedRow>;

    /// Releases rejected statement rows so a re-import can offer them again.
    ReleaseRejectedSources = "release_rejected_sources", ReleaseRejectedSourcesArgs => u64;

    /// Loads one transaction by ID.
    GetTransaction = "get_transaction", GetTransactionArgs => crate::Transaction;

    /// Runs a structured transaction search.
    SearchTransactions = "search_transactions", SearchTransactionsArgs => Vec<crate::FilteredTransaction>;

    /// Loads the audit trail for a transaction.
    GetTransactionAudit = "get_transaction_audit", GetTransactionAuditArgs => Vec<crate::AuditEntry>;

    // MARK: Register and account figures

    /// Gets inflow, outflow, internal and balance stats for an account over
    /// the `date_from`–`date_until` window.
    GetAccountStats = "get_account_stats", GetAccountStatsArgs => crate::AccountStats;

    /// Fetches one page of the account register with running balances.
    RegisterPage = "register_page", RegisterPageArgs => crate::RegisterPage;

    /// Gets period-bucketed cash-flow data for a sparkline chart.
    GetAccountSparkline = "get_account_sparkline", GetAccountSparklineArgs => Vec<crate::SparkPoint>;

    // MARK: Backup

    /// Snapshots the database to the managed backup directory.
    BackupDatabase = "backup_database", NoArgs => crate::BackupInfo;

    /// Lists existing backups.
    ListBackups = "list_backups", NoArgs => Vec<crate::BackupInfo>;

    /// Deletes one backup from the open ledger's pool.
    DeleteBackup = "delete_backup", DeleteBackupArgs => ();

    /// Restores the database from a backup file (restarts the server).
    RestoreDatabase = "restore_database", RestoreDatabaseArgs => ();

    /// Reads the current backup settings.
    GetBackupSettings = "get_backup_settings", NoArgs => crate::BackupSettings;

    /// Persists updated backup settings.
    UpdateBackupSettings = "update_backup_settings", UpdateBackupSettingsArgs => ();

    // MARK: Budget

    /// Gets budget tree and summary for a display window.
    GetBudgetOverview = "get_budget_overview", GetBudgetOverviewArgs => crate::BudgetOverview;

    /// Gets native period breakdown for one budget in a display window.
    GetNativePeriods = "get_native_periods", GetNativePeriodsArgs => Vec<crate::NativePeriodRow>;

    /// Gets the transactions behind one budget tree row.
    GetBudgetRowTransactions = "get_budget_row_transactions", GetBudgetRowTransactionsArgs => Vec<crate::BudgetRowTransaction>;

    /// Lists a budget's revisions for a display window.
    ListBudgetRevisions = "list_budget_revisions", ListBudgetRevisionsArgs => Vec<crate::BudgetRevisionView>;

    /// Resolves a snap effective date to the next grid boundary.
    ResolveEffectiveDate = "resolve_effective_date", ResolveEffectiveDateArgs => EffectiveDate;

    /// Adds or amends a budget revision.
    ReviseBudget = "revise_budget", ReviseBudgetArgs => ();

    /// Removes a budget revision.
    RemoveBudgetRevision = "remove_budget_revision", RemoveBudgetRevisionArgs => ();

    /// Archives a budget.
    ArchiveBudget = "archive_budget", ArchiveBudgetArgs => ();

    /// Creates a new budget on an account.
    CreateBudget = "create_budget", CreateBudgetArgs => ();

    /// Sets an accrual spread on a posting.
    SetPostingSpread = "set_posting_spread", SetPostingSpreadArgs => ();

    /// Clears the accrual spread from a posting.
    ClearPostingSpread = "clear_posting_spread", ClearPostingSpreadArgs => ();

    // MARK: Commodities

    /// Lists registered commodities/currencies.
    ListCurrencies = "list_currencies", NoArgs => Vec<crate::CommodityInfo>;

    /// Creates a new commodity/currency.
    CreateCurrency = "create_currency", CreateCurrencyArgs => crate::CommodityInfo;

    /// Updates an existing commodity/currency.
    UpdateCurrency = "update_currency", UpdateCurrencyArgs => ();

    /// Deletes a commodity/currency.
    DeleteCurrency = "delete_currency", DeleteCurrencyArgs => ();

    // MARK: Metadata keys

    /// Lists every registered metadata key with its type.
    ListMetadataKeys = "list_metadata_keys", NoArgs => Vec<crate::MetaKeyDefDto>;

    /// Changes a metadata key's registered type, re-asserting every stored
    /// value against it.
    RetypeMetadataKey = "retype_metadata_key", RetypeMetadataKeyArgs => crate::MetaTypeDto;

    /// Renames a metadata key, carrying its entries with it.
    RenameMetadataKey = "rename_metadata_key", RenameMetadataKeyArgs => ();

    // MARK: Plugins and settings

    /// Lists installed plugins.
    ListPlugins = "list_plugins", NoArgs => Vec<crate::PluginInfo>;

    /// Gets the current application settings.
    GetSettings = "get_settings", NoArgs => crate::SettingsInfo;

    // MARK: Tags

    /// Creates the full colon-path tag hierarchy, returning the leaf ID.
    CreateTag = "create_tag", CreateTagArgs => String;

    /// Renames a tag, keeping its subtree.
    RenameTag = "rename_tag", RenameTagArgs => ();

    /// Deletes a tag.
    DeleteTag = "delete_tag", DeleteTagArgs => ();

    /// Lists all tags as id/path pairs.
    ListTags = "list_tags", NoArgs => Vec<crate::TagInfo>;

    // MARK: Transfers

    /// Merges two single-posting transactions into one.
    MergeTransactions = "merge_transactions", MergeTransactionsArgs => ();

    /// Reverses the most recent merge on a transaction.
    UnmergeTransaction = "unmerge_transaction", UnmergeTransactionArgs => String;

    /// Proposes candidate transfer pairs for review.
    SuggestTransfers = "suggest_transfers", NoArgs => Vec<crate::TransferSuggestion>;

    // MARK: Query

    /// Fetches every fact query text resolves against.
    QueryCatalog = "query_catalog", NoArgs => crate::QueryCatalog;

    /// Lists a text metadata key's stored values containing a needle.
    MetadataValues = "metadata_values", MetadataValuesArgs => Vec<crate::MetaValueCount>;

    // MARK: Import

    /// Lists every import profile and whether its importer is loaded.
    ListImportProfiles = "list_import_profiles", NoArgs => crate::ImportProfiles;

    /// Dry-runs an import profile and reports each row's fate.
    PreviewImport = "preview_import", PreviewImportArgs => crate::PreviewResult;

    /// Runs an import profile, refusing a source that changed since
    /// its preview.
    CommitImport = "commit_import", CommitImportArgs => crate::CommitResult;

    /// Lists every import batch, newest first.
    ListImportBatches = "list_import_batches", NoArgs => Vec<crate::ImportBatchInfo>;

    /// Computes what discarding an import batch would do, writing
    /// nothing.
    PreviewDiscard = "preview_discard", BatchArgs => crate::DiscardPreview;

    /// Discards an import batch, snapshotting first when
    /// `backup.auto-pre-discard` is on.
    DiscardBatch = "discard_batch", BatchArgs => crate::DiscardInfo;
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

/// Arguments for the `get_account_detail` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct GetAccountDetailArgs {
    /// Account ID.
    pub id: String,
}

/// Arguments for the `create_account` command.
#[derive(bon::Builder, Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct CreateAccountArgs {
    /// Display name.
    pub name: String,
    /// Parent account ID, or `None` for a root.
    pub parent_id: Option<String>,
    /// Account type; a child must match its parent's.
    pub account_type: crate::AccountType,
    /// Free-text description.
    pub description: Option<String>,
    /// Allowed commodity codes, in order; the first is the display default.
    pub commodity_codes: Vec<String>,
    /// Tag IDs to attach.
    pub tag_ids: Vec<String>,
    /// Date the account opened, or `None` to leave it undeclared.
    #[ts(as = "Option<crate::typescript::IsoDate>")]
    pub opened_on: Option<jiff::civil::Date>,
    /// Acquisition record, for an account that tracks a physical asset.
    pub acquisition: Option<crate::AcquisitionDto>,
}

/// Arguments for the `update_account` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct UpdateAccountArgs {
    /// Account ID.
    pub id: String,
    /// The account's event count when the editor loaded it.
    pub expected_events: u64,
    /// The changes to apply.
    pub patch: crate::AccountPatchDto,
}

/// Arguments for the `close_account` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct CloseAccountArgs {
    /// Account ID.
    pub id: String,
    /// The closing date.
    #[ts(as = "crate::typescript::IsoDate")]
    pub on: jiff::civil::Date,
    /// Close the open descendants too, rather than refusing.
    pub cascade: bool,
}

/// Arguments for the `reopen_account` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct ReopenAccountArgs {
    /// Account ID.
    pub id: String,
}

/// Arguments for the `archive_account` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct ArchiveAccountArgs {
    /// Account ID.
    pub id: String,
    /// Archive the active descendants too, rather than refusing.
    pub cascade: bool,
}

/// Arguments for the `unarchive_account` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct UnarchiveAccountArgs {
    /// Account ID.
    pub id: String,
}

/// Arguments for the `preview_close_account` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct PreviewCloseAccountArgs {
    /// Account ID.
    pub id: String,
    /// The prospective closing date.
    #[ts(as = "crate::typescript::IsoDate")]
    pub on: jiff::civil::Date,
}

/// Arguments for the `preview_archive_account` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct PreviewArchiveAccountArgs {
    /// Account ID.
    pub id: String,
}

/// Arguments for the `list_transactions` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct ListTransactionsArgs {
    /// Account whose transactions to list.
    pub account_id: String,
    /// Inclusive start.
    #[ts(as = "crate::typescript::IsoDate")]
    pub date_from: jiff::civil::Date,
    /// Exclusive end.
    #[ts(as = "crate::typescript::IsoDate")]
    pub date_until: jiff::civil::Date,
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
    /// Restrict to one account ID; `None` lists every account.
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

/// Arguments for the `get_budget_overview` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct GetBudgetOverviewArgs {
    /// Display period.
    pub period_type: crate::Period,
    /// Display period start.
    #[ts(as = "crate::typescript::IsoDate")]
    pub period_start: jiff::civil::Date,
    /// Global transaction filter.
    pub filter: Option<crate::Filter>,
}

/// Arguments for the `get_native_periods` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct GetNativePeriodsArgs {
    /// Budget ID.
    pub budget_id: String,
    /// Inclusive display start.
    #[ts(as = "crate::typescript::IsoDate")]
    pub display_start: jiff::civil::Date,
    /// Exclusive display end.
    #[ts(as = "crate::typescript::IsoDate")]
    pub display_end: jiff::civil::Date,
    /// Global transaction filter.
    pub filter: Option<crate::Filter>,
}

/// Arguments for the `get_budget_row_transactions` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct GetBudgetRowTransactionsArgs {
    /// Budget tree row ID.
    pub row_id: String,
    /// Display period.
    pub period_type: crate::Period,
    /// Display period start.
    #[ts(as = "crate::typescript::IsoDate")]
    pub period_start: jiff::civil::Date,
    /// Global transaction filter.
    pub filter: Option<crate::Filter>,
}

/// Arguments for the `list_budget_revisions` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct ListBudgetRevisionsArgs {
    /// Budget ID.
    pub budget_id: String,
    /// Inclusive display start.
    #[ts(as = "crate::typescript::IsoDate")]
    pub display_start: jiff::civil::Date,
    /// Exclusive display end.
    #[ts(as = "crate::typescript::IsoDate")]
    pub display_end: jiff::civil::Date,
}

/// Arguments for the `resolve_effective_date` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct ResolveEffectiveDateArgs {
    /// Budget ID.
    pub budget_id: String,
    /// Requested date.
    #[ts(as = "crate::typescript::IsoDate")]
    pub date: jiff::civil::Date,
    /// Revision to ignore while resolving.
    pub exclude_revision_id: Option<String>,
}

/// The date `resolve_effective_date` settled on.
// [`Command::Output`] needs `TS`, which `jiff`'s own type lacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(transparent)]
pub struct EffectiveDate(#[ts(as = "crate::typescript::IsoDate")] pub jiff::civil::Date);

/// Arguments for the `revise_budget` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct ReviseBudgetArgs {
    /// Budget ID.
    pub budget_id: String,
    /// Revision to amend, or `None` to add one.
    pub revision_id: Option<String>,
    /// Revision start.
    #[ts(as = "crate::typescript::IsoDate")]
    pub effective_from: jiff::civil::Date,
    /// Display name.
    pub name: Option<String>,
    /// Target expression.
    pub target: Option<String>,
    /// Target currency.
    pub target_currency: Option<String>,
    /// Spend or save intent.
    pub intent: Option<crate::BudgetIntent>,
    /// Rollover policy.
    pub rollover: crate::RolloverPolicy,
    /// Budget period.
    pub period: crate::Period,
    /// Tag filter, or `None` if unfiltered; only the ID is read.
    pub tag_filter: Option<crate::TagInfo>,
}

/// Arguments for the `remove_budget_revision` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct RemoveBudgetRevisionArgs {
    /// Budget ID.
    pub budget_id: String,
    /// Revision ID.
    pub revision_id: String,
}

/// Arguments for the `archive_budget` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct ArchiveBudgetArgs {
    /// Budget ID.
    pub budget_id: String,
}

/// Arguments for the `create_budget` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct CreateBudgetArgs {
    /// Account the budget covers.
    pub account_id: String,
    /// First revision's start.
    #[ts(as = "crate::typescript::IsoDate")]
    pub effective_from: jiff::civil::Date,
    /// Display name.
    pub name: Option<String>,
    /// Target expression.
    pub target: Option<String>,
    /// Target currency.
    pub target_currency: Option<String>,
    /// Spend or save intent.
    pub intent: Option<crate::BudgetIntent>,
    /// Budget period.
    pub period: crate::Period,
    /// Rollover policy.
    pub rollover: crate::RolloverPolicy,
    /// Tag filter, or `None` if unfiltered; only the ID is read.
    pub tag_filter: Option<crate::TagInfo>,
}

/// Arguments for the `set_posting_spread` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct SetPostingSpreadArgs {
    /// Posting ID.
    pub posting_id: String,
    /// Inclusive spread start.
    #[ts(as = "crate::typescript::IsoDate")]
    pub spread_from: jiff::civil::Date,
    /// Inclusive spread end, the last day of the spread.
    #[ts(as = "crate::typescript::IsoDate")]
    pub spread_until: jiff::civil::Date,
}

/// Arguments for the `clear_posting_spread` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct ClearPostingSpreadArgs {
    /// Posting ID.
    pub posting_id: String,
}

/// Arguments for the `create_currency` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct CreateCurrencyArgs {
    /// The commodity to create.
    pub info: crate::CommodityInfo,
}

/// Arguments for the `update_currency` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct UpdateCurrencyArgs {
    /// The commodity's new state.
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
