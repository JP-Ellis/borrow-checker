//! Import API types: profiles, the dry-run preview, the commit outcome, and
//! batch history with discard.
//!
//! Counts cross as `u64`, ids as their string form, timestamps as RFC 3339
//! and dates as `YYYY-MM-DD`. A tagged enum serialises as an object whose
//! `kind` names the variant.

use serde::Deserialize;
use serde::Serialize;
use ts_rs::TS;

use crate::Amount;
use crate::BcError;
use crate::Warning;

// MARK: Profiles

/// Every import profile, and whether any importer can read a file.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ImportProfiles {
    /// Whether `import.documents-root` is set; without it no importer can
    /// read a file.
    pub documents_root_set: bool,
    /// Every profile, by name.
    pub profiles: Vec<ImportProfileInfo>,
}

/// One import profile, as the list shows it.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ImportProfileInfo {
    /// The profile's ID.
    pub id: String,
    /// The profile's unique name.
    pub name: String,
    /// The importer the profile names.
    pub importer: String,
    /// Whether that importer is loaded.
    pub installed: bool,
    /// The importer configuration, as pretty-printed JSON.
    pub config_text: String,
    /// When the profile was created.
    #[ts(as = "crate::typescript::IsoTimestamp")]
    pub created_at: jiff::Timestamp,
}

/// One import profile with its configuration.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ProfileDetail {
    /// The profile's ID.
    pub id: String,
    /// The profile's unique name.
    pub name: String,
    /// The importer the profile names, loaded or not.
    pub importer: String,
    /// The importer configuration.
    ///
    /// JavaScript rounds an integer past 2^53 when it parses this. The
    /// `config_text` of `list_import_profiles` keeps every digit.
    #[ts(type = "Record<string, unknown>")]
    pub config: serde_json::Value,
    /// When the profile was created.
    #[ts(as = "crate::typescript::IsoTimestamp")]
    pub created_at: jiff::Timestamp,
}

// MARK: Upload

/// Most an uploaded statement, or any other request body, may hold, in MiB.
pub const MAX_BODY_MIB: usize = 64;

/// A statement stored where its import profile reads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct StoredUpload {
    /// The name the statement is stored under.
    pub file_name: String,
    /// Whether the same file was there before, so nothing was written.
    pub already_present: bool,
}

impl StoredUpload {
    /// Describes a stored statement.
    ///
    /// # Arguments
    ///
    /// * `file_name` - The name it is stored under.
    /// * `already_present` - Whether the same file was there before.
    #[must_use = "describes an upload without storing anything"]
    #[inline]
    pub fn new(file_name: impl Into<String>, already_present: bool) -> Self {
        Self {
            file_name: file_name.into(),
            already_present,
        }
    }
}

/// A statement file that an import profile reads.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct StatementInfo {
    /// Its name in the profile's directory.
    pub file_name: String,
    /// Its size in bytes.
    pub bytes: u64,
}

/// What uploading a set of statements would do, computed without storing one.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct UploadPreview {
    /// What an upload would do with each statement, in the order sent.
    pub files: Vec<UploadCheck>,
    /// A dry run of the profile over its stored statements and the accepted
    /// ones. `None` when no statement was accepted.
    pub run: Option<ProfileRun>,
}

/// Whether an upload would take one statement.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "status", rename_all = "snake_case")]
#[non_exhaustive]
pub enum UploadCheck {
    /// It would be stored.
    Accepted {
        /// Whether the same file is there already.
        already_present: bool,
    },
    /// It would be refused, so the dry run leaves it out.
    Refused {
        /// Why.
        error: BcError,
    },
}

// MARK: Preview

/// What committing a profile would write, computed without writing.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ImportPreview {
    /// The profile previewed.
    pub profile: String,
    /// The parsed source's fingerprint, 16 hex digits; `commit_import`
    /// refuses a source that parses to a different one.
    pub fingerprint: String,
    /// Each source the importer read and how it fared, in read order. A
    /// failed source contributes no row, so its rows are missing from every
    /// count below.
    pub sources: Vec<SourceOutcomeInfo>,
    /// Transactions the commit would create.
    pub new_transactions: u64,
    /// Legs it would book onto transactions an earlier run created.
    pub attached_postings: u64,
    /// Rows whose every resolved leg is already stored.
    pub already_imported: u64,
    /// Legs it would skip, whatever the cause.
    pub skipped_postings: u64,
    /// Legs it would skip because their account path names no account.
    pub unresolved_account_postings: u64,
    /// Legs it would skip because their commodity code names no registered
    /// commodity.
    pub unresolved_commodity_postings: u64,
    /// Legs it would skip for any other cause.
    pub other_skipped_postings: u64,
    /// Legs it would skip because the user deleted them; not part of
    /// `skipped_postings`.
    pub skipped_rejected: u64,
    /// Account paths naming no account, each with the legs it costs.
    pub unresolved_accounts: Vec<UnresolvedItem>,
    /// Commodity codes naming no registered commodity, each with the legs it
    /// costs.
    pub unresolved_commodities: Vec<UnresolvedItem>,
    /// Skipped legs by cause, in the cause's declaration order.
    pub skips_by_cause: Vec<CauseCount>,
    /// Advisory warnings on legs the commit would still write: declaration
    /// conflicts and postings into archived accounts. A lower bound; the
    /// commit may raise more, such as a date outside an account's life or a
    /// commodity outside its list.
    pub warnings: Vec<Warning>,
    /// Account paths the source's declarations would create, sorted.
    pub would_create_accounts: Vec<String>,
    /// Each account open and close the source's declarations would apply, in
    /// application order.
    pub declared: Vec<DeclaredAccountInfo>,
    /// Tag paths the commit would create, sorted.
    pub would_create_tags: Vec<String>,
    /// Net movement per account, sorted by account path.
    pub account_totals: Vec<AccountTotal>,
    /// Every parsed row with its fate, in source order.
    pub rows: Vec<PreviewRow>,
    /// What comparing the source's printed balances with the ledger found,
    /// one entry per account and commodity series.
    pub balance_checks: Vec<BalanceCheckInfo>,
    /// Diagnostics whose location matches no row.
    pub other_diagnostics: Vec<DiagnosticInfo>,
    /// What the run would do with the metadata of rows already imported;
    /// `None` when it was not asked to fill any.
    pub metadata_fill: Option<MetadataFillInfo>,
}

/// What a run did, or would do, with the metadata of rows already imported.
///
/// Every count is a number of transactions. A transaction counts once for each
/// key, its legs included, and one that gains the key anywhere counts as added.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct MetadataFillInfo {
    /// Transactions that gain at least one entry.
    pub transactions: u64,
    /// Of those, the reconciled ones. They stay reconciled.
    pub reconciled: u64,
    /// What became of each key the rows state, sorted by key.
    pub keys: Vec<KeyFillInfo>,
}

/// What a fill did with one metadata key.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct KeyFillInfo {
    /// The key.
    pub key: String,
    /// Transactions that gain it.
    pub added: u64,
    /// Transactions left alone because they hold it with the row's value.
    pub present: u64,
    /// Transactions left alone because they hold it with another value.
    pub differing: u64,
    /// Transactions skipped because an identical row may own the value.
    pub ambiguous: u64,
    /// Transactions skipped because a merge absorbed the row.
    pub merged: u64,
    /// Transactions skipped because the key is reserved for export.
    pub reserved: u64,
}

/// One source an importer read, such as a statement file, and how it fared.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct SourceOutcomeInfo {
    /// The source as the importer names it, e.g. `statements/2025-06.csv`.
    pub source: String,
    /// Whether it parsed.
    pub status: SourceStatusInfo,
}

/// Whether a [`SourceOutcomeInfo`]'s source parsed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum SourceStatusInfo {
    /// Read and parsed.
    Parsed {
        /// Directives the source yielded.
        directives: u64,
    },
    /// Not read, or not parsed; its rows are missing.
    Failed {
        /// Why, as the importer put it.
        reason: String,
    },
}

/// One account open or close a run's declarations applied, or would apply.
///
/// An `open` is listed when it creates its account or fills an empty opening
/// date, and a `close` when it closes an open account.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct DeclaredAccountInfo {
    /// The declared account path.
    pub account: String,
    /// Whether the declaration opens or closes the account.
    pub kind: DeclarationKindInfo,
    /// The declared date, `YYYY-MM-DD`.
    pub date: String,
}

/// Which declaration a [`DeclaredAccountInfo`] records.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum DeclarationKindInfo {
    /// An `open`.
    Open,
    /// A `close`.
    Close,
}

/// An account path or commodity code naming nothing, and the legs it costs.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct UnresolvedItem {
    /// The path or code as the plan renders it.
    pub name: String,
    /// Legs skipped because of it.
    pub postings: u64,
}

/// Legs charged to one skip cause.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct CauseCount {
    /// The cause's lower-case label, e.g. `unresolved account`.
    pub cause: String,
    /// Legs charged to it.
    pub postings: u64,
}

/// One account's net movement.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct AccountTotal {
    /// The account path.
    pub account: String,
    /// One amount per commodity in first-seen order; empty when the legs net
    /// to zero.
    pub amounts: Vec<Amount>,
}

/// One parsed row and what a commit would do with it.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct PreviewRow {
    /// Where the source says the row came from.
    pub location: String,
    /// The row's date, `YYYY-MM-DD`.
    pub date: String,
    /// The row's description.
    pub description: String,
    /// What the commit would do with the row.
    pub fate: RowFateInfo,
    /// The row's legs, in document order.
    pub legs: Vec<PreviewLeg>,
    /// Diagnostics at the row's location.
    pub diagnostics: Vec<DiagnosticInfo>,
    /// The balance-drift warning that names this row, as its message.
    pub drift: Option<String>,
}

/// What comparing one series' printed balances with the ledger found.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct BalanceCheckInfo {
    /// The series account's colon-joined path.
    pub account: String,
    /// The commodity code the balances are stated in.
    pub commodity: String,
    /// The first date of the series, `YYYY-MM-DD`.
    pub from: String,
    /// The last date compared, or the last date of an unchecked series,
    /// `YYYY-MM-DD`.
    pub to: String,
    /// Whether the source and the ledger agreed.
    pub status: BalanceCheckStatusInfo,
}

impl BalanceCheckInfo {
    /// The line a front end prints for this check, or `None` when the source
    /// and ledger differ.
    ///
    /// A difference already shows as a warning on its rows, so it has no line
    /// of its own.
    ///
    /// # Returns
    ///
    /// Such as `"Balance check: Assets:Bank AUD agrees with source
    /// 2026-01-03..2026-01-31."`, or `"Balance check: Assets:Bank AUD not
    /// checked: account does not exist."`.
    #[must_use = "returns the balance check line to print; prints nothing itself"]
    #[inline]
    pub fn line(&self) -> Option<String> {
        let Self {
            account,
            commodity,
            from,
            to,
            status,
        } = self;
        match status {
            BalanceCheckStatusInfo::Agreed => Some(format!(
                "Balance check: {account} {commodity} agrees with source {from}..{to}."
            )),
            BalanceCheckStatusInfo::Unchecked { reason } => {
                let why = match reason {
                    UncheckedReasonInfo::MissingAccount => "account does not exist",
                    UncheckedReasonInfo::UnknownCommodity => "commodity is not registered",
                    UncheckedReasonInfo::Overflow => "amounts too large to compare",
                    UncheckedReasonInfo::LedgerUnreadable => "ledger could not be read",
                };
                Some(format!(
                    "Balance check: {account} {commodity} not checked: {why}."
                ))
            }
            BalanceCheckStatusInfo::Differs => None,
        }
    }
}

/// The result of comparing one series.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum BalanceCheckStatusInfo {
    /// Every checkpoint matched.
    Agreed,
    /// At least one drift warning was raised.
    Differs,
    /// The series was not compared.
    Unchecked {
        /// Why it was not.
        reason: UncheckedReasonInfo,
    },
}

/// Why a series went unchecked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum UncheckedReasonInfo {
    /// The account path names no account.
    MissingAccount,
    /// The commodity is not registered.
    UnknownCommodity,
    /// An arithmetic overflow skipped a checkpoint.
    Overflow,
    /// The account's stored ledger could not be read.
    LedgerUnreadable,
}

/// What a commit would do with one row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum RowFateInfo {
    /// Create a transaction.
    Create,
    /// Book at least one new leg onto `owner`.
    Attach {
        /// The existing transaction's id.
        owner: String,
    },
    /// Nothing: every resolved leg is already stored on `owner`.
    AlreadyImported {
        /// The existing transaction's id.
        owner: String,
    },
    /// Nothing: the legs already belong to several transactions.
    Conflict {
        /// Those transactions' ids.
        owners: Vec<String>,
    },
    /// Nothing: no leg reached the write.
    Skipped {
        /// The skip cause's label.
        cause: String,
    },
    /// Nothing: the user deleted the transaction built from this row.
    Rejected {
        /// The deleted transaction's id; releasing it lets the next import
        /// recreate the row.
        deleted: String,
    },
}

/// One leg as the document states it.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct PreviewLeg {
    /// The account path as stated.
    pub account: String,
    /// The amount, or `None` for the elided residual.
    pub amount: Option<Amount>,
    /// What a commit would do with the leg.
    pub fate: LegFateInfo,
    /// The `source_ref_…` id of the tombstone holding the leg's slot, when
    /// the user deleted this leg from a transaction that still exists;
    /// releasing it lets the next import reattach the leg.
    pub tombstone: Option<String>,
}

/// What a commit would do with one leg.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum LegFateInfo {
    /// Write it.
    New,
    /// Nothing: it is already stored.
    Stored,
    /// Skip it.
    Skipped {
        /// The skip cause's label.
        cause: String,
    },
    /// Skip it: the user deleted it, or its whole row.
    Rejected,
}

/// One leg or row a run cannot persist, and why.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct DiagnosticInfo {
    /// Where the source says it came from.
    pub location: String,
    /// The skip cause's label.
    pub cause: String,
    /// The offending path, code or conflict.
    pub detail: String,
}

// MARK: Run results

/// The step at which a profile's run stopped.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum FailureStageInfo {
    /// The profile names an importer that is not loaded.
    UnknownImporter,
    /// The importer could not read or parse its files.
    Importer,
    /// The engine failed while planning or writing.
    Engine,
    /// The source parsed differently from the previewed one.
    SourceChanged,
}

/// Why a profile's run produced nothing, or stopped part-way.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ImportFailure {
    /// The step that failed.
    pub stage: FailureStageInfo,
    /// The underlying error's message.
    pub message: String,
    /// The error itself, when the ledger raised it. Unset when the importer
    /// is missing, could not read its files, or read a changed source.
    pub error: Option<BcError>,
    /// The batch a commit opened before it stopped, holding every row
    /// written so far; discarding it undoes them.
    pub batch_id: Option<String>,
}

/// What `preview_import` produced.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
#[expect(
    clippy::large_enum_variant,
    reason = "built once per call and serialised at once; boxing buys nothing"
)]
pub enum PreviewResult {
    /// The plan.
    Ready(ImportPreview),
    /// Why there is no plan.
    Failed(ImportFailure),
}

/// What `commit_import` produced.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum CommitResult {
    /// The rows were written.
    Imported(ImportResult),
    /// Nothing was written: the source changed since the preview. Carries
    /// the fresh preview.
    Changed(ImportPreview),
    /// The run failed; a `batch_id` names rows already written.
    Failed(ImportFailure),
}

/// What a committed run wrote.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ImportResult {
    /// The batch recording the run.
    pub batch_id: String,
    /// Each source the importer read and how it fared, in read order. The
    /// run wrote what parsed; a failed source's rows are missing until a
    /// re-run reads it.
    pub sources: Vec<SourceOutcomeInfo>,
    /// Transactions created.
    pub new_transactions: u64,
    /// Legs booked onto transactions an earlier run created.
    pub attached_postings: u64,
    /// Legs skipped, whatever the cause.
    pub skipped_postings: u64,
    /// Legs skipped because their account path named no account.
    pub unresolved_account_postings: u64,
    /// Legs skipped because their commodity code named no registered
    /// commodity.
    pub unresolved_commodity_postings: u64,
    /// Legs skipped for any other cause.
    pub other_skipped_postings: u64,
    /// Legs skipped because the user deleted them; not part of
    /// `skipped_postings`.
    pub skipped_rejected: u64,
    /// Skipped legs by cause, in the cause's declaration order.
    pub skips_by_cause: Vec<CauseCount>,
    /// Account paths that named no account, sorted.
    pub unresolved_accounts: Vec<String>,
    /// Commodity codes that named no registered commodity, sorted.
    pub unresolved_commodities: Vec<String>,
    /// Tag paths the run created, sorted.
    pub created_tags: Vec<String>,
    /// Account paths the run's declarations created, sorted.
    pub created_accounts: Vec<String>,
    /// Each account open and close the run's declarations applied, in
    /// application order.
    pub declared: Vec<DeclaredAccountInfo>,
    /// What comparing the source's printed balances with the ledger found,
    /// one entry per account and commodity series.
    pub balance_checks: Vec<BalanceCheckInfo>,
    /// What the run did with the metadata of rows already imported; `None`
    /// when it was not asked to fill any.
    pub metadata_fill: Option<MetadataFillInfo>,
    /// The pre-import snapshot's path, when the policy took one.
    pub snapshot: Option<String>,
}

// MARK: Sweeps

/// What `sync_profiles` did.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct SyncReport {
    /// The pre-import snapshot's path, when the call took one. One snapshot
    /// covers every profile.
    pub snapshot: Option<String>,
    /// One entry per profile, in the order they ran.
    pub profiles: Vec<ProfileRun>,
}

/// One profile's share of a [`SyncReport`].
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ProfileRun {
    /// The profile's name.
    pub profile: String,
    /// The importer the profile names.
    pub importer: String,
    /// How the run ended.
    pub outcome: ProfileOutcome,
}

/// How one profile's run ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "status", rename_all = "snake_case")]
#[non_exhaustive]
pub enum ProfileOutcome {
    /// A dry run's plan.
    Planned {
        /// What a commit would write.
        preview: ImportPreview,
        /// What stops the plan from being clean. Empty when a commit would
        /// write every row the source holds.
        blockers: Vec<ImportBlocker>,
    },
    /// The rows were written.
    Committed {
        /// What the run wrote.
        result: ImportResult,
        /// Advisory warnings about the rows it wrote.
        warnings: Vec<Warning>,
    },
    /// The run stopped. A `batch_id` names rows it had already written.
    Failed {
        /// Why it stopped.
        failure: ImportFailure,
    },
}

/// One kind of problem a dry run found, which the user can fix before
/// importing.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ImportBlocker {
    /// The kind of problem.
    pub kind: ImportBlockerKind,
    /// One line per problem: `<source>: <reason>`, an account path, a
    /// commodity code, or `<cause> ×<legs>`.
    pub items: Vec<String>,
}

/// The kind of problem an [`ImportBlocker`] lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ImportBlockerKind {
    /// Sources the importer could not read or parse.
    UnreadableFiles,
    /// Account paths that name no account.
    UnresolvedAccount,
    /// Commodity codes that name no registered commodity.
    UnresolvedCommodity,
    /// Legs skipped for any other cause.
    OtherSkips,
}

// MARK: Batches

/// Where an import batch stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum BatchState {
    /// The run finished.
    Complete,
    /// The run stopped before finishing; its rows stay until discarded.
    Incomplete,
    /// The batch was discarded.
    Discarded,
}

/// A finished run's tallies.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct BatchCounts {
    /// Transactions created.
    pub new_transactions: u64,
    /// Legs booked onto transactions an earlier run created.
    pub attached_postings: u64,
    /// Legs skipped, whatever the cause.
    pub skipped_postings: u64,
    /// Legs skipped because their account path named no account.
    pub unresolved_account_postings: u64,
    /// Legs skipped because their commodity code named no registered
    /// commodity.
    pub unresolved_commodity_postings: u64,
    /// Legs skipped for any other cause.
    pub other_skipped_postings: u64,
}

/// One import batch in the history.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ImportBatchInfo {
    /// The batch's id.
    pub id: String,
    /// The profile's name, or `None` when no profile drove the run or it
    /// has since been deleted.
    pub profile: Option<String>,
    /// The importer used.
    pub importer: String,
    /// When the run started, RFC 3339.
    pub started_at: String,
    /// When the run finished, RFC 3339.
    pub finished_at: Option<String>,
    /// Where the batch stands.
    pub state: BatchState,
    /// The run's tallies; `None` when it never finished.
    pub counts: Option<BatchCounts>,
    /// The discard's outcome, on a discarded batch.
    pub discard: Option<DiscardInfo>,
}

/// What a discard removed, kept or detached.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct DiscardCounts {
    /// Postings deleted because the run had created them.
    pub removed_postings: u64,
    /// Transactions deleted because the discard left them with no postings.
    pub removed_transactions: u64,
    /// References removed from postings the run adopted; those postings stay.
    pub detached_adopted: u64,
    /// Tombstoned references removed, freeing their slots.
    pub freed_tombstones: u64,
    /// Other batches' references that went with a deleted transaction.
    pub other_batch_references_removed: u64,
    /// Other batches' references left naming a deleted posting, as tombstones.
    pub other_batch_references_tombstoned: u64,
    /// Removed postings the user had edited.
    pub edited_postings: u64,
    /// Removed postings in a reconciled transaction.
    pub reconciled_postings: u64,
    /// Removed postings in a flagged transaction.
    pub flagged_postings: u64,
    /// Tags the run created that nothing else names, deleted.
    pub removed_tags: u64,
    /// Tags the run created that something else now names, kept.
    pub kept_tags: u64,
    /// Accounts the run created that nothing else names, deleted.
    pub removed_accounts: u64,
    /// Accounts the run created that something else now names, kept.
    pub kept_accounts: u64,
    /// Fields the run filled on existing accounts, cleared back to empty.
    pub reverted_fields: u64,
    /// Transactions the run edited and nobody changed since, restored to
    /// their state before it.
    pub reverted_edits: u64,
    /// Transactions the run edited that have changed since, left as they are.
    pub kept_edits: u64,
    /// Postings the run added to the kept edits, which stay with them.
    pub kept_added_postings: u64,
    /// Transactions the run deleted, restored.
    pub restored_transactions: u64,
}

/// A discard as the history keeps it.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct DiscardInfo {
    /// What the discard did.
    pub counts: DiscardCounts,
    /// When it happened, RFC 3339.
    pub discarded_at: String,
    /// The pre-discard snapshot's path, or `None` when none was taken.
    pub snapshot: Option<String>,
}

/// A later batch that owns legs on a batch's transactions, blocking its
/// discard.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct DiscardDependant {
    /// The later batch's id.
    pub batch_id: String,
    /// Its importer.
    pub importer: String,
    /// When it started, RFC 3339.
    pub started_at: String,
    /// Live postings it owns on the blocked batch's transactions; zero when
    /// it only edited or deleted them.
    pub postings: u64,
    /// Distinct transactions of the blocked batch that it owns those legs on.
    pub transactions: u64,
    /// Distinct transactions of the blocked batch that it edited or deleted.
    pub edited: u64,
}

/// What discarding a batch would do, computed in a rolled-back transaction.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum DiscardPreview {
    /// The discard can run.
    Ready {
        /// What it would do.
        counts: DiscardCounts,
        /// Whether `backup.auto-pre-discard` will snapshot first.
        snapshot_planned: bool,
    },
    /// Later batches built on this one; discard them first, newest first.
    Blocked {
        /// Those batches, newest first.
        dependants: Vec<DiscardDependant>,
    },
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use core::fmt::Debug;

    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal_macros::dec;
    use serde::Serialize;
    use serde::de::DeserializeOwned;
    use serde_json::json;

    use super::*;
    use crate::WarningKind;

    /// Serialises `dto`, checks it decodes back unchanged, and returns the JSON.
    fn round_trip<T>(dto: &T) -> serde_json::Value
    where
        T: Serialize + DeserializeOwned + PartialEq + Debug,
    {
        let json = serde_json::to_value(dto).expect("ser");
        let back: T = serde_json::from_value(json.clone()).expect("de");
        assert_eq!(&back, dto);
        json
    }

    /// `value` in AUD.
    fn aud(value: rust_decimal::Decimal) -> Amount {
        Amount::new(value, "AUD")
    }

    /// A leg on `account` for `value` AUD.
    fn leg(account: &str, value: rust_decimal::Decimal, fate: LegFateInfo) -> PreviewLeg {
        PreviewLeg {
            account: account.to_owned(),
            amount: Some(aud(value)),
            fate,
            tombstone: None,
        }
    }

    /// A Supermarket row at `location` with one leg.
    fn row(location: &str, fate: RowFateInfo, leg: PreviewLeg) -> PreviewRow {
        PreviewRow {
            location: location.to_owned(),
            date: "2026-01-03".to_owned(),
            description: "Supermarket".to_owned(),
            fate,
            legs: vec![leg],
            diagnostics: Vec::new(),
            drift: None,
        }
    }

    /// An open that creates an account and a close of another.
    fn declared() -> Vec<DeclaredAccountInfo> {
        vec![
            DeclaredAccountInfo {
                account: "Expenses:Snacks".to_owned(),
                kind: DeclarationKindInfo::Open,
                date: "2026-01-01".to_owned(),
            },
            DeclaredAccountInfo {
                account: "Assets:Bank:Savings".to_owned(),
                kind: DeclarationKindInfo::Close,
                date: "2026-01-31".to_owned(),
            },
        ]
    }

    /// One row per row fate, and every leg fate once among them.
    fn preview_rows() -> Vec<PreviewRow> {
        let unresolved = DiagnosticInfo {
            location: "statement.csv row 2".to_owned(),
            cause: "unresolved account".to_owned(),
            detail: "Expenses:Dining".to_owned(),
        };
        let mut created = row(
            "statement.csv row 2",
            RowFateInfo::Create,
            leg("Checking", dec!(-42.00), LegFateInfo::New),
        );
        created.legs.push(PreviewLeg {
            account: "Expenses:Dining".to_owned(),
            amount: None,
            fate: LegFateInfo::Skipped {
                cause: "unresolved account".to_owned(),
            },
            tombstone: None,
        });
        created.diagnostics.push(unresolved);
        let mut stored = row(
            "statement.csv row 4",
            RowFateInfo::AlreadyImported {
                owner: "transaction_2".to_owned(),
            },
            leg("Checking", dec!(-5.00), LegFateInfo::Stored),
        );
        stored.legs.push(PreviewLeg {
            tombstone: Some("source_ref_1".to_owned()),
            ..leg("Groceries", dec!(5.00), LegFateInfo::Rejected)
        });
        vec![
            created,
            row(
                "statement.csv row 3",
                RowFateInfo::Attach {
                    owner: "transaction_1".to_owned(),
                },
                leg("Groceries", dec!(5.00), LegFateInfo::New),
            ),
            stored,
            row(
                "statement.csv row 5",
                RowFateInfo::Conflict {
                    owners: vec!["transaction_3".to_owned(), "transaction_4".to_owned()],
                },
                leg(
                    "Checking",
                    dec!(-7.00),
                    LegFateInfo::Skipped {
                        cause: "multi-owner conflict".to_owned(),
                    },
                ),
            ),
            row(
                "statement.csv row 6",
                RowFateInfo::Skipped {
                    cause: "unregistered commodity".to_owned(),
                },
                leg(
                    "Checking",
                    dec!(-1.00),
                    LegFateInfo::Skipped {
                        cause: "unregistered commodity".to_owned(),
                    },
                ),
            ),
            row(
                "statement.csv row 7",
                RowFateInfo::Rejected {
                    deleted: "transaction_5".to_owned(),
                },
                leg("Checking", dec!(-3.00), LegFateInfo::Rejected),
            ),
        ]
    }

    /// One source of each status.
    fn sources() -> Vec<SourceOutcomeInfo> {
        vec![
            SourceOutcomeInfo {
                source: "statements/2025-06.csv".to_owned(),
                status: SourceStatusInfo::Parsed { directives: 3 },
            },
            SourceOutcomeInfo {
                source: "statements/2025-07.csv".to_owned(),
                status: SourceStatusInfo::Failed {
                    reason: "bad value for field 'Date'".to_owned(),
                },
            },
        ]
    }

    /// One check of each status kind.
    fn balance_checks() -> Vec<BalanceCheckInfo> {
        [
            BalanceCheckStatusInfo::Agreed,
            BalanceCheckStatusInfo::Differs,
            BalanceCheckStatusInfo::Unchecked {
                reason: UncheckedReasonInfo::MissingAccount,
            },
        ]
        .into_iter()
        .map(|status| BalanceCheckInfo {
            account: "Assets:Bank".to_owned(),
            commodity: "AUD".to_owned(),
            from: "2026-01-03".to_owned(),
            to: "2026-01-31".to_owned(),
            status,
        })
        .collect()
    }

    /// A preview naming every row and leg fate once.
    fn preview() -> ImportPreview {
        ImportPreview {
            profile: "groceries".to_owned(),
            fingerprint: "00000000000000ff".to_owned(),
            sources: sources(),
            new_transactions: 1,
            attached_postings: 1,
            already_imported: 1,
            skipped_postings: 2,
            unresolved_account_postings: 1,
            unresolved_commodity_postings: 1,
            other_skipped_postings: 0,
            skipped_rejected: 2,
            unresolved_accounts: vec![UnresolvedItem {
                name: "Expenses:Dining".to_owned(),
                postings: 1,
            }],
            unresolved_commodities: vec![UnresolvedItem {
                name: "XYZ".to_owned(),
                postings: 1,
            }],
            skips_by_cause: vec![CauseCount {
                cause: "unresolved account".to_owned(),
                postings: 1,
            }],
            warnings: vec![Warning::new(
                WarningKind::PostingIntoArchivedAccount,
                Some("account_1".to_owned()),
                "Checking is archived",
            )],
            would_create_accounts: vec!["Expenses:Snacks".to_owned()],
            declared: declared(),
            would_create_tags: vec!["shop".to_owned()],
            account_totals: vec![
                AccountTotal {
                    account: "Checking".to_owned(),
                    amounts: vec![aud(dec!(-42.00))],
                },
                AccountTotal {
                    account: "Savings".to_owned(),
                    amounts: Vec::new(),
                },
            ],
            rows: preview_rows(),
            balance_checks: balance_checks(),
            other_diagnostics: vec![DiagnosticInfo {
                location: "statement.csv".to_owned(),
                cause: "ignored declaration".to_owned(),
                detail: "duplicate open for Checking".to_owned(),
            }],
            metadata_fill: None,
        }
    }

    /// Every discard count distinct, so a swapped field shows.
    fn discard_counts() -> DiscardCounts {
        DiscardCounts {
            removed_postings: 120,
            removed_transactions: 42,
            detached_adopted: 1,
            freed_tombstones: 2,
            other_batch_references_removed: 3,
            other_batch_references_tombstoned: 4,
            edited_postings: 5,
            reconciled_postings: 6,
            flagged_postings: 7,
            removed_tags: 8,
            kept_tags: 9,
            removed_accounts: 10,
            kept_accounts: 11,
            reverted_fields: 12,
            reverted_edits: 13,
            kept_edits: 14,
            kept_added_postings: 16,
            restored_transactions: 15,
        }
    }

    #[test]
    fn import_profiles_wire_shape() {
        let dto = ImportProfiles {
            documents_root_set: true,
            profiles: vec![ImportProfileInfo {
                id: "profile_1".to_owned(),
                name: "groceries".to_owned(),
                importer: "csv".to_owned(),
                installed: false,
                config_text: "{\n  \"account\": \"123456789\"\n}".to_owned(),
                created_at: jiff::Timestamp::UNIX_EPOCH,
            }],
        };
        insta::assert_json_snapshot!(round_trip(&dto));
    }

    #[test]
    fn preview_ready_wire_shape() {
        insta::assert_json_snapshot!(round_trip(&PreviewResult::Ready(preview())));
    }

    #[test]
    fn preview_failed_wire_shape() {
        let dto = PreviewResult::Failed(ImportFailure {
            stage: FailureStageInfo::Importer,
            message: "parse error: unreadable statement".to_owned(),
            error: None,
            batch_id: None,
        });
        insta::assert_json_snapshot!(round_trip(&dto));
    }

    /// A run that wrote rows, skipped legs and took a snapshot.
    fn import_result() -> ImportResult {
        ImportResult {
            batch_id: "import_batch_1".to_owned(),
            sources: sources(),
            new_transactions: 42,
            attached_postings: 3,
            skipped_postings: 7,
            unresolved_account_postings: 4,
            unresolved_commodity_postings: 2,
            other_skipped_postings: 1,
            skipped_rejected: 1,
            skips_by_cause: vec![CauseCount {
                cause: "unresolved account".to_owned(),
                postings: 7,
            }],
            unresolved_accounts: vec!["Expenses:Dining".to_owned()],
            unresolved_commodities: Vec::new(),
            created_tags: vec!["shop".to_owned()],
            created_accounts: vec!["Expenses:Snacks".to_owned()],
            declared: declared(),
            balance_checks: balance_checks(),
            metadata_fill: Some(MetadataFillInfo {
                transactions: 3,
                reconciled: 1,
                keys: vec![KeyFillInfo {
                    key: "card".to_owned(),
                    added: 3,
                    present: 4,
                    differing: 2,
                    ambiguous: 5,
                    merged: 6,
                    reserved: 0,
                }],
            }),
            snapshot: Some("/backups/ledger/20260103-090000.pre-import.sqlite".to_owned()),
        }
    }

    #[test]
    fn commit_imported_wire_shape() {
        insta::assert_json_snapshot!(round_trip(&CommitResult::Imported(import_result())));
    }

    #[test]
    fn sync_report_wire_shape() {
        let run = |profile: &str, outcome| ProfileRun {
            profile: profile.to_owned(),
            importer: "csv".to_owned(),
            outcome,
        };
        let dto = SyncReport {
            snapshot: Some("/backups/ledger/20260103-090000.pre-import.sqlite".to_owned()),
            profiles: vec![
                run(
                    "groceries",
                    ProfileOutcome::Planned {
                        preview: preview(),
                        blockers: vec![ImportBlocker {
                            kind: ImportBlockerKind::UnresolvedAccount,
                            items: vec!["Expenses:Dining".to_owned()],
                        }],
                    },
                ),
                run(
                    "savings",
                    ProfileOutcome::Committed {
                        result: import_result(),
                        warnings: vec![Warning::new(
                            WarningKind::PostingIntoArchivedAccount,
                            Some("account_1".to_owned()),
                            "Checking is archived",
                        )],
                    },
                ),
                run(
                    "travel",
                    ProfileOutcome::Failed {
                        failure: ImportFailure {
                            stage: FailureStageInfo::UnknownImporter,
                            message: "no importer named 'ofx'".to_owned(),
                            error: None,
                            batch_id: None,
                        },
                    },
                ),
            ],
        };
        insta::assert_json_snapshot!(round_trip(&dto));
    }

    #[test]
    fn commit_changed_wire_shape() {
        insta::assert_json_snapshot!(round_trip(&CommitResult::Changed(preview())));
    }

    #[test]
    fn commit_failed_wire_shape() {
        let dto = CommitResult::Failed(ImportFailure {
            stage: FailureStageInfo::Engine,
            message: "database error: disk full".to_owned(),
            error: Some(BcError::Internal("database error: disk full".to_owned())),
            batch_id: Some("import_batch_1".to_owned()),
        });
        insta::assert_json_snapshot!(round_trip(&dto));
    }

    #[test]
    fn batches_wire_shape() {
        let counts = BatchCounts {
            new_transactions: 42,
            attached_postings: 3,
            skipped_postings: 7,
            unresolved_account_postings: 4,
            unresolved_commodity_postings: 2,
            other_skipped_postings: 1,
        };
        let dto = vec![
            ImportBatchInfo {
                id: "import_batch_3".to_owned(),
                profile: Some("groceries".to_owned()),
                importer: "csv".to_owned(),
                started_at: "2026-01-05T09:00:00Z".to_owned(),
                finished_at: Some("2026-01-05T09:00:05Z".to_owned()),
                state: BatchState::Complete,
                counts: Some(counts.clone()),
                discard: None,
            },
            ImportBatchInfo {
                id: "import_batch_2".to_owned(),
                profile: None,
                importer: "csv".to_owned(),
                started_at: "2026-01-04T09:00:00Z".to_owned(),
                finished_at: None,
                state: BatchState::Incomplete,
                counts: None,
                discard: None,
            },
            ImportBatchInfo {
                id: "import_batch_1".to_owned(),
                profile: Some("groceries".to_owned()),
                importer: "csv".to_owned(),
                started_at: "2026-01-03T09:00:00Z".to_owned(),
                finished_at: Some("2026-01-03T09:00:05Z".to_owned()),
                state: BatchState::Discarded,
                counts: Some(counts),
                discard: Some(DiscardInfo {
                    counts: discard_counts(),
                    discarded_at: "2026-01-06T10:00:00Z".to_owned(),
                    snapshot: Some("/backups/ledger/20260106-100000.pre-discard.sqlite".to_owned()),
                }),
            },
        ];
        insta::assert_json_snapshot!(round_trip(&dto));
    }

    #[test]
    fn discard_preview_ready_wire_shape() {
        let dto = DiscardPreview::Ready {
            counts: discard_counts(),
            snapshot_planned: true,
        };
        insta::assert_json_snapshot!(round_trip(&dto));
    }

    #[test]
    fn discard_preview_blocked_wire_shape() {
        let dto = DiscardPreview::Blocked {
            dependants: vec![DiscardDependant {
                batch_id: "import_batch_2".to_owned(),
                importer: "csv".to_owned(),
                started_at: "2026-01-04T09:00:00Z".to_owned(),
                postings: 3,
                transactions: 2,
                edited: 1,
            }],
        };
        insta::assert_json_snapshot!(round_trip(&dto));
    }

    #[rstest]
    #[case(
        json!({ "kind": "agreed" }),
        Some("Balance check: Assets:Bank AUD agrees with source 2026-01-03..2026-01-31.")
    )]
    #[case(
        json!({ "kind": "unchecked", "reason": "missing_account" }),
        Some("Balance check: Assets:Bank AUD not checked: account does not exist.")
    )]
    #[case(
        json!({ "kind": "unchecked", "reason": "unknown_commodity" }),
        Some("Balance check: Assets:Bank AUD not checked: commodity is not registered.")
    )]
    #[case(
        json!({ "kind": "unchecked", "reason": "overflow" }),
        Some("Balance check: Assets:Bank AUD not checked: amounts too large to compare.")
    )]
    #[case(
        json!({ "kind": "unchecked", "reason": "ledger_unreadable" }),
        Some("Balance check: Assets:Bank AUD not checked: ledger could not be read.")
    )]
    #[case(json!({ "kind": "differs" }), None)]
    fn balance_check_line_copy(#[case] status: serde_json::Value, #[case] expected: Option<&str>) {
        let check: BalanceCheckInfo = serde_json::from_value(json!({
            "account": "Assets:Bank",
            "commodity": "AUD",
            "from": "2026-01-03",
            "to": "2026-01-31",
            "status": status,
        }))
        .expect("fixture matches BalanceCheckInfo");
        assert_eq!(check.line().as_deref(), expected);
    }
}
