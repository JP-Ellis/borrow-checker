//! Append-only event log and event types.

use bc_models::AccountId;
use bc_models::AccountType;
use bc_models::Amount;
use bc_models::BudgetId;
use bc_models::BudgetRevisionId;
use bc_models::CommodityId;
use bc_models::Cost;
use bc_models::DepreciationId;
use bc_models::EventId;
use bc_models::ImportBatchId;
use bc_models::LoanId;
use bc_models::MetaKey;
use bc_models::MetaType;
use bc_models::Metadata;
use bc_models::Period;
use bc_models::PostingId;
use bc_models::Quote;
use bc_models::Reconciliation;
use bc_models::RolloverPolicy;
use bc_models::SourceRefId;
use bc_models::TagId;
use bc_models::Transaction;
use bc_models::TransactionId;
use bc_models::ValuationId;
use bc_models::ValuationSource;
use jiff::Timestamp;
use jiff::civil::Date;
use rust_decimal::Decimal;
use sqlx::SqlitePool;

use crate::BcResult;
use crate::account::Acquisition;

/// All domain events produced by the core engine.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "PascalCase")]
pub enum Event {
    /// A new account was created.
    AccountCreated {
        /// The new account's ID.
        id: AccountId,
        /// Display name of the new account.
        name: String,
        /// Classification in the chart of accounts.
        account_type: AccountType,
        /// Optional free-text description.
        description: Option<String>,
        /// Business date the account opened, if declared at creation.
        opened_on: Option<jiff::civil::Date>,
    },
    /// An account was archived.
    AccountArchived {
        /// The account's ID.
        id: AccountId,
    },
    /// A previously archived account was unarchived.
    AccountUnarchived {
        /// The account unarchived.
        id: AccountId,
    },
    /// An account was closed on a business date.
    AccountClosed {
        /// The account closed.
        id: AccountId,
        /// The business date it closed on.
        closed_on: jiff::civil::Date,
    },
    /// A previously closed account was reopened.
    AccountReopened {
        /// The account reopened.
        id: AccountId,
    },
    /// An account's declared opening date was set, corrected or cleared.
    ///
    /// Both sides are recorded so the change can be walked backwards, matching
    /// [`Self::TransactionDateChanged`]. `None` on either side means the date
    /// was undeclared.
    AccountOpenedOnChanged {
        /// The account whose opening date changed.
        id: AccountId,
        /// Opening date before the change.
        from: Option<jiff::civil::Date>,
        /// Opening date after the change.
        to: Option<jiff::civil::Date>,
    },
    /// An account's allowed commodity list was set or replaced.
    ///
    /// Both sides are recorded so the change can be walked backwards, matching
    /// [`Self::AccountOpenedOnChanged`].
    AccountCommoditiesChanged {
        /// The account whose commodity list changed.
        id: AccountId,
        /// Commodity list before the change, in position order.
        from: Vec<CommodityId>,
        /// Commodity list after the change, in position order.
        to: Vec<CommodityId>,
    },
    /// An account's description was set, corrected or cleared.
    AccountDescriptionChanged {
        /// The account whose description changed.
        id: AccountId,
        /// Description before the change; `None` means none was set.
        from: Option<String>,
        /// Description after the change; `None` clears it.
        to: Option<String>,
    },
    /// An account's tag set was replaced.
    AccountTagsChanged {
        /// The account whose tags changed.
        id: AccountId,
        /// Tags before the change.
        from: Vec<TagId>,
        /// Tags after the change.
        to: Vec<TagId>,
    },
    /// A closed account's closing date was corrected.
    AccountClosedOnChanged {
        /// The account whose closing date changed.
        id: AccountId,
        /// Closing date before the change.
        from: Date,
        /// Closing date after the change.
        to: Date,
    },
    /// An account was renamed.
    AccountRenamed {
        /// The account renamed.
        id: AccountId,
        /// Name before the change.
        from: String,
        /// Name after the change.
        to: String,
    },
    /// An account was moved under a different parent.
    AccountMoved {
        /// The account moved.
        id: AccountId,
        /// Parent before the change; `None` means it was a root.
        from: Option<AccountId>,
        /// Parent after the change; `None` makes it a root.
        to: Option<AccountId>,
    },
    /// An account's acquisition record was replaced.
    AccountAcquisitionChanged {
        /// The account whose acquisition record changed.
        id: AccountId,
        /// Acquisition record before the change.
        from: Acquisition,
        /// Acquisition record after the change.
        to: Acquisition,
    },
    /// A new transaction was recorded.
    TransactionCreated {
        /// The new transaction's ID.
        id: TransactionId,
    },
    /// A transaction was deleted.
    TransactionDeleted {
        /// The deleted transaction's ID.
        id: TransactionId,
        /// What the transaction held, for the audit log.
        snapshot: DeletedTransaction,
        /// Whether its source references were kept as orphans.
        kept_provenance: bool,
    },
    /// A reversal transaction was created for an existing transaction.
    TransactionReversed {
        /// The original transaction's ID.
        original_id: TransactionId,
        /// The new reversal transaction's ID.
        reversal_id: TransactionId,
    },
    /// A transaction's date was changed.
    TransactionDateChanged {
        /// The transaction's ID.
        id: TransactionId,
        /// Date before the change.
        from: jiff::civil::Date,
        /// Date after the change.
        to: jiff::civil::Date,
    },
    /// A transaction's description was changed.
    TransactionDescriptionChanged {
        /// The transaction's ID.
        id: TransactionId,
        /// Description before the change.
        from: String,
        /// Description after the change.
        to: String,
    },
    /// A transaction's tag set was changed.
    TransactionTagsChanged {
        /// The transaction's ID.
        id: TransactionId,
        /// Tags added in this change.
        added: Vec<TagId>,
        /// Tags removed in this change.
        removed: Vec<TagId>,
    },
    /// A transaction's metadata list was replaced.
    ///
    /// The payload is the owner's whole list on each side, not a per-key or
    /// per-entry delta. Repeated keys are legal, so "which entry changed" has
    /// no answer; and `position` orders an owner's entries across all its keys
    /// and is the display order, so a reorder is an edit in its own right that
    /// only a whole-list payload can express.
    ///
    /// [`bc_models::MetaEntry::mismatched`] rides along inside each entry but
    /// is advisory: the write path derives it from the value against the key's
    /// registered type and ignores whatever the entry claims.
    TransactionMetadataChanged {
        /// The transaction's ID.
        id: TransactionId,
        /// The full metadata list before the change.
        before: Metadata,
        /// The full metadata list after the change.
        after: Metadata,
    },
    /// A transaction's reconciliation state was changed.
    TransactionReconciled {
        /// The transaction's ID.
        id: TransactionId,
        /// Reconciliation state before the change.
        from: Reconciliation,
        /// Reconciliation state after the change.
        to: Reconciliation,
    },
    /// A posting was moved to a different account (recategorised).
    PostingRecategorised {
        /// The owning transaction's ID.
        id: TransactionId,
        /// The posting that moved.
        posting_id: PostingId,
        /// Account before the change.
        from_account: AccountId,
        /// Account after the change.
        to_account: AccountId,
    },
    /// A posting's amount was changed.
    PostingAmountChanged {
        /// The owning transaction's ID.
        id: TransactionId,
        /// The posting whose amount changed.
        posting_id: PostingId,
        /// Amount before the change, or `None` if previously elided.
        from: Option<Amount>,
        /// Amount after the change, or `None` if now elided.
        to: Option<Amount>,
    },
    /// A posting's metadata list was replaced.
    ///
    /// Whole-list, with the same semantics as
    /// [`Self::TransactionMetadataChanged`]. `id` is the owning transaction:
    /// posting events aggregate on their transaction so they reach
    /// [`crate::TransactionService::audit_trail`], which queries by transaction
    /// ID.
    PostingMetadataChanged {
        /// The owning transaction's ID.
        id: TransactionId,
        /// The posting whose entries were replaced.
        posting_id: PostingId,
        /// The full metadata list before the change.
        before: Metadata,
        /// The full metadata list after the change.
        after: Metadata,
    },
    /// A posting's tag set was changed.
    ///
    /// Shaped like [`Self::TransactionTagsChanged`]. `id` is the owning
    /// transaction, so the event reaches
    /// [`crate::TransactionService::audit_trail`].
    PostingTagsChanged {
        /// The owning transaction's ID.
        id: TransactionId,
        /// The posting whose tags changed.
        posting_id: PostingId,
        /// Tags added in this change, sorted by ID.
        added: Vec<TagId>,
        /// Tags removed in this change, sorted by ID.
        removed: Vec<TagId>,
    },
    /// A posting's accrual spread window was changed.
    PostingSpreadChanged {
        /// The owning transaction's ID.
        id: TransactionId,
        /// The posting whose spread changed.
        posting_id: PostingId,
        /// Spread `(from, until)` before the change, or `None` if unset.
        from: Option<(jiff::civil::Date, jiff::civil::Date)>,
        /// Spread `(from, until)` after the change, or `None` if cleared.
        to: Option<(jiff::civil::Date, jiff::civil::Date)>,
    },
    /// A posting's price or cost basis was set, changed or cleared.
    ///
    /// Both pairs are carried even when only one changed, so a replay can
    /// restore the leg's whole annotation from this one event.
    PostingAnnotationChanged {
        /// The owning transaction's ID.
        id: TransactionId,
        /// The posting whose annotation changed.
        posting_id: PostingId,
        /// Price before the change, or `None` if unset.
        price_from: Option<Quote>,
        /// Price after the change, or `None` if cleared.
        price_to: Option<Quote>,
        /// Cost basis before the change, or `None` if unset.
        cost_from: Option<Cost>,
        /// Cost basis after the change, or `None` if cleared.
        cost_to: Option<Cost>,
    },
    /// A posting (leg) was added to a transaction (also covers splits).
    ///
    /// Carries every field of the new leg, so a replay needs no other event
    /// to restore it.
    PostingAdded {
        /// The owning transaction's ID.
        id: TransactionId,
        /// The new posting's ID.
        posting_id: PostingId,
        /// The account the new posting hits.
        account: AccountId,
        /// The new posting's amount, or `None` if elided.
        amount: Option<Amount>,
        /// The new posting's price annotation, if any.
        price: Option<Quote>,
        /// The new posting's cost basis, if any.
        cost: Option<Cost>,
        /// The new posting's metadata, in display order.
        metadata: Metadata,
        /// The new posting's own tags.
        tag_ids: Vec<TagId>,
        /// The new posting's spread `(from, until)`, or `None` if unset.
        spread: Option<(jiff::civil::Date, jiff::civil::Date)>,
    },
    /// A posting (leg) was removed from a transaction.
    PostingRemoved {
        /// The owning transaction's ID.
        id: TransactionId,
        /// The removed posting's ID.
        posting_id: PostingId,
    },
    /// A point-in-time market value was recorded for an asset account.
    AssetValuationRecorded {
        /// Unique identifier for this valuation record.
        id: ValuationId,
        /// The account whose value was assessed.
        account_id: AccountId,
        /// Assessed market value (positive).
        market_value: Decimal,
        /// Commodity of the valuation (e.g. `"AUD"`).
        commodity: String,
        /// Source / authority for this valuation.
        source: ValuationSource,
        /// Business date of the assessment (not the insertion timestamp).
        recorded_at: Date,
    },
    /// A depreciation amount was calculated for an asset account.
    DepreciationCalculated {
        /// Unique identifier for this depreciation record.
        id: DepreciationId,
        /// The account being depreciated.
        account_id: AccountId,
        /// Depreciation amount (positive = asset value reduced by this amount).
        amount: Decimal,
        /// Commodity (e.g. `"AUD"`).
        commodity: String,
        /// Start of the depreciation period (inclusive).
        period_start: Date,
        /// End of the depreciation period (inclusive).
        period_end: Date,
    },
    /// Loan terms were set or updated for an asset account.
    ///
    /// **Note:** `compounding_frequency` and `offset_account_ids` are stored only in the
    /// `loan_terms` and `loan_offset_accounts` projection tables, not in this event.
    /// Event replay alone cannot recover these fields; the projection DB is canonical.
    LoanTermsSet {
        /// Unique identifier for this loan terms record.
        id: LoanId,
        /// The account these terms apply to.
        account_id: AccountId,
        /// Original principal amount.
        principal: Decimal,
        /// Annual interest rate as a fraction (e.g. `0.065` = 6.5 %).
        annual_rate: Decimal,
        /// Date the loan commenced.
        start_date: Date,
        /// Total term in months.
        term_months: u32,
        /// Repayment frequency.
        repayment_frequency: Period,
        /// Commodity of the loan (e.g. `"AUD"`).
        commodity: String,
    },
    /// A budget anchor was created together with its initial revision.
    BudgetCreated {
        /// The new anchor's ID.
        budget_id: BudgetId,
        /// Account the budget is anchored to.
        account_id: AccountId,
        /// When the anchor was created.
        created_at: Timestamp,
        /// The initial revision's ID.
        revision_id: BudgetRevisionId,
        /// The initial revision's effective-from date.
        effective_from: jiff::civil::Date,
        /// Display name (initial revision).
        name: Option<String>,
        /// Target amount (initial revision).
        target: Option<Amount>,
        /// Source expression behind `target`, if any.
        target_expr: Option<String>,
        /// What the target is for.
        intent: bc_models::BudgetIntent,
        /// Period (initial revision).
        period: Period,
        /// Rollover policy (initial revision).
        rollover: RolloverPolicy,
        /// Tag filter (initial revision).
        tag_filter: Option<TagId>,
    },
    /// A revision was added or amended (upsert by `revision_id`).
    BudgetRevisionSet {
        /// Anchor this revision belongs to.
        budget_id: BudgetId,
        /// Revision being set.
        revision_id: BudgetRevisionId,
        /// Effective-from date.
        effective_from: jiff::civil::Date,
        /// Display name.
        name: Option<String>,
        /// Target amount.
        target: Option<Amount>,
        /// Source expression behind `target`, if any.
        target_expr: Option<String>,
        /// What the target is for.
        intent: bc_models::BudgetIntent,
        /// Period.
        period: Period,
        /// Rollover policy.
        rollover: RolloverPolicy,
        /// Tag filter.
        tag_filter: Option<TagId>,
    },
    /// A revision was removed.
    BudgetRevisionRemoved {
        /// Anchor this revision belonged to.
        budget_id: BudgetId,
        /// Revision removed.
        revision_id: BudgetRevisionId,
    },
    /// A budget was archived.
    BudgetArchived {
        /// The budget's ID.
        budget_id: BudgetId,
        /// When the budget was archived.
        archived_at: jiff::Timestamp,
    },
    /// A source reference (import provenance) was attached to a transaction.
    TransactionSourceAttached {
        /// The new source reference's ID.
        id: SourceRefId,
        /// The transaction this row produced.
        transaction_id: TransactionId,
        /// The specific posting this statement leg produced.
        posting_id: PostingId,
        /// The account whose statement produced this row.
        account_id: AccountId,
        /// Value date of the row.
        date: jiff::civil::Date,
        /// Raw imported narration.
        narration: String,
        /// Amount as recorded on the statement, or `None` for an elided leg.
        amount: Option<Amount>,
        /// Institution reference, if any.
        reference: Option<String>,
        /// Occurrence ordinal among identical fingerprints.
        occurrence: u32,
    },
    /// A source reference was detached from a transaction.
    TransactionSourceDetached {
        /// The detached source reference's ID.
        id: SourceRefId,
        /// The transaction it belonged to. For an orphan, this is the deleted
        /// transaction.
        transaction_id: TransactionId,
    },
    /// Two transactions were merged: `absorbed` was fused into `survivor_id`.
    TransactionsMerged {
        /// The surviving transaction that gained the absorbed posting and refs.
        survivor_id: TransactionId,
        /// Snapshot of the absorbed transaction, for reversal.
        absorbed: AbsorbedTransaction,
        /// Survivor's value date before the merge (restored on unmerge).
        survivor_date_before: Date,
        /// Survivor's transaction-level tags before the merge (restored on unmerge).
        survivor_tags_before: Vec<TagId>,
        /// Survivor's metadata before the merge (restored on unmerge).
        survivor_metadata_before: Metadata,
        /// Survivor's reconciliation state before the merge (restored on unmerge).
        survivor_reconciliation_before: Reconciliation,
        /// Whether the merge flagged the survivor. Absent from events stored
        /// before a merge could, which reads as `false`.
        #[serde(default)]
        flagged: bool,
    },
    /// A previous merge on `survivor_id` was reversed, restoring `absorbed_id`.
    TransactionUnmerged {
        /// The transaction the merge had fused into.
        survivor_id: TransactionId,
        /// The transaction restored by the unmerge.
        absorbed_id: TransactionId,
    },
    /// A metadata key entered the registry.
    ///
    /// Emitted when a key is first written, whether by an explicit
    /// registration or by the auto-registration every metadata write performs.
    /// Both paths go through the same insert, so both are recorded and neither
    /// double-records. Without the write path emitting, a log replayed from
    /// empty would hold retypes and renames of keys it never saw registered.
    ///
    /// `ty` is the type the registry ended up holding. A key already present
    /// keeps its own type and emits nothing at all.
    MetadataKeyRegistered {
        /// The newly registered key.
        key: MetaKey,
        /// The type it registered with.
        ty: MetaType,
    },
    /// A metadata key's registered type was changed.
    ///
    /// Every entry stored under the key was refitted to `to` in the same
    /// database transaction: values that parse are converted, values that do
    /// not are stored as text and flagged. A retype where `from == to` changes
    /// nothing and emits nothing.
    MetadataKeyRetyped {
        /// The retyped key.
        key: MetaKey,
        /// The type it held before.
        from: MetaType,
        /// The type it holds now.
        to: MetaType,
    },
    /// A metadata key was renamed, carrying every entry under it across.
    ///
    /// The key keeps its registered type and its original registration time: a
    /// rename is the same key under a new name. Renaming onto a key that
    /// already exists is rejected rather than merged, because a merge would
    /// lose which entries came from which key and no event could record it
    /// faithfully enough to replay.
    ///
    /// The event aggregates on `from`, so it closes the old name's aggregate.
    /// Nothing is filed under the new name, so a reader holding the current
    /// name cannot reach the rename by aggregate lookup; it finds the rename by
    /// scanning `MetadataKeyRenamed` payloads for a matching `to`, then repeats
    /// from `from` to walk further back. The key's registration time stays on
    /// the original [`Self::MetadataKeyRegistered`] row at the end of that
    /// walk.
    MetadataKeyRenamed {
        /// The name the key held before.
        from: MetaKey,
        /// The name it holds now.
        to: MetaKey,
    },
    /// A metadata key left the registry, taking every entry under it.
    ///
    /// `ty` records what the key held, so a reader reaching this row knows what
    /// was destroyed without walking back to the registration. One event covers
    /// however many rows the delete removed, as for
    /// [`Self::TransactionsMerged`] and [`Self::ImportBatchDiscarded`]: a
    /// per-row event would write thousands describing a single user action.
    ///
    /// A key deleted while unused records `entries: 0`.
    MetadataKeyDeleted {
        /// The deleted key.
        key: MetaKey,
        /// The type it held.
        ty: MetaType,
        /// How many entries were removed with it, across both owner tables.
        entries: u64,
    },
    /// An import batch was discarded, undoing the run that produced it.
    ///
    /// One event covers the whole discard. Emitting a `PostingRemoved` per row
    /// would write hundreds of events describing a single user action;
    /// [`Self::TransactionsMerged`] is the precedent for one event covering a
    /// multi-row change.
    ImportBatchDiscarded {
        /// The batch that was discarded.
        batch_id: ImportBatchId,
        /// Postings deleted because the run had created them.
        removed_postings: u64,
        /// Transactions deleted because the discard left them with no postings.
        removed_transactions: u64,
        /// References removed from postings the run adopted rather than
        /// created. Those postings still stand.
        detached_adopted: u64,
        /// Tombstoned references removed, freeing their occurrence slots so a
        /// re-import can recreate those legs.
        freed_tombstones: u64,
        /// Any other reference — another run's, or one attached with no batch
        /// at all — that went with a transaction this discard deleted.
        other_batch_references_removed: u64,
        /// Any other reference left naming a deleted posting whose transaction
        /// survived, so it became a tombstone rather than going away.
        other_batch_references_tombstoned: u64,
        /// Of `removed_postings`, those the user had edited since the import.
        edited_postings: u64,
        /// Of `removed_postings`, those in a transaction reconciled against a
        /// statement.
        reconciled_postings: u64,
        /// Of `removed_postings`, those in a transaction flagged for review.
        flagged_postings: u64,
        /// Tags the run created that nothing else named, deleted with it.
        removed_tags: u64,
        /// Tags the run created that had since been applied elsewhere and so
        /// stayed.
        kept_tags: u64,
        /// Accounts the run created that nothing else named, deleted with it.
        removed_accounts: u64,
        /// Accounts the run created that something else had since come to
        /// name, and so stayed.
        kept_accounts: u64,
        /// Account fields the run filled that still held its value, cleared
        /// back to empty.
        reverted_fields: u64,
        /// Transactions the run edited that still stood as it left them,
        /// restored to their state before it.
        reverted_edits: u64,
        /// Transactions the run edited that had since changed, left as they
        /// were.
        kept_edits: u64,
        /// Postings the run added to the kept edits, which stayed with them.
        kept_added_postings: u64,
        /// Transactions the run deleted, restored with their own IDs.
        restored_transactions: u64,
        /// The backup taken just before this discard, when one was. Restoring
        /// it is the way back.
        snapshot: Option<String>,
    },
}

/// Snapshot of the transaction absorbed by a merge, sufficient to recreate it on unmerge.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AbsorbedTransaction {
    /// The absorbed transaction's ID (recreated verbatim on unmerge).
    pub id: TransactionId,
    /// Value date.
    pub date: Date,
    /// Description (bank narration captured at import).
    pub description: String,
    /// Reconciliation state.
    pub reconciliation: Reconciliation,
    /// Creation timestamp, preserved for stable identity across a merge/unmerge cycle.
    pub created_at: Timestamp,
    /// Transaction-level tag IDs.
    pub tag_ids: Vec<TagId>,
    /// Typed key-value metadata, in display order.
    pub metadata: Metadata,
    /// The single posting moved onto the survivor.
    pub posting_id: PostingId,
    /// The posting's original position within the absorbed transaction.
    pub posting_position: u32,
    /// Source references moved onto the survivor.
    pub source_ref_ids: Vec<SourceRefId>,
}

/// Snapshot of a deleted transaction, enough for the audit log to show it.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DeletedTransaction {
    /// Value date.
    pub date: Date,
    /// Description.
    pub description: String,
    /// Reconciliation state at deletion.
    pub reconciliation: Reconciliation,
    /// Transaction-level tag IDs.
    pub tag_ids: Vec<TagId>,
    /// Its legs, in position order.
    pub postings: Vec<DeletedPosting>,
}

/// One leg of a [`DeletedTransaction`].
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DeletedPosting {
    /// The account the leg posted to.
    pub account_id: AccountId,
    /// Its amount; `None` for an elided leg.
    pub amount: Option<Amount>,
}

impl From<&Transaction> for DeletedTransaction {
    #[inline]
    fn from(tx: &Transaction) -> Self {
        Self {
            date: tx.date(),
            description: tx.description().to_owned(),
            reconciliation: tx.reconciliation(),
            tag_ids: tx.tag_ids().to_vec(),
            postings: tx
                .postings()
                .iter()
                .map(|p| DeletedPosting {
                    account_id: p.account_id().clone(),
                    amount: p.amount().cloned(),
                })
                .collect(),
        }
    }
}

impl Event {
    /// Returns the string kind tag for this event (used as a DB discriminator).
    #[must_use = "returns the event's kind tag, as used by the database"]
    #[inline]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::AccountCreated { .. } => "AccountCreated",
            Self::AccountArchived { .. } => "AccountArchived",
            Self::AccountClosed { .. } => "AccountClosed",
            Self::AccountReopened { .. } => "AccountReopened",
            Self::AccountUnarchived { .. } => "AccountUnarchived",
            Self::AccountOpenedOnChanged { .. } => "AccountOpenedOnChanged",
            Self::AccountCommoditiesChanged { .. } => "AccountCommoditiesChanged",
            Self::AccountDescriptionChanged { .. } => "AccountDescriptionChanged",
            Self::AccountTagsChanged { .. } => "AccountTagsChanged",
            Self::AccountClosedOnChanged { .. } => "AccountClosedOnChanged",
            Self::AccountRenamed { .. } => "AccountRenamed",
            Self::AccountMoved { .. } => "AccountMoved",
            Self::AccountAcquisitionChanged { .. } => "AccountAcquisitionChanged",
            Self::TransactionCreated { .. } => "TransactionCreated",
            Self::TransactionDeleted { .. } => "TransactionDeleted",
            Self::TransactionReversed { .. } => "TransactionReversed",
            Self::TransactionDateChanged { .. } => "TransactionDateChanged",
            Self::TransactionDescriptionChanged { .. } => "TransactionDescriptionChanged",
            Self::TransactionTagsChanged { .. } => "TransactionTagsChanged",
            Self::TransactionMetadataChanged { .. } => "TransactionMetadataChanged",
            Self::TransactionReconciled { .. } => "TransactionReconciled",
            Self::PostingRecategorised { .. } => "PostingRecategorised",
            Self::PostingAmountChanged { .. } => "PostingAmountChanged",
            Self::PostingMetadataChanged { .. } => "PostingMetadataChanged",
            Self::PostingTagsChanged { .. } => "PostingTagsChanged",
            Self::PostingSpreadChanged { .. } => "PostingSpreadChanged",
            Self::PostingAnnotationChanged { .. } => "PostingAnnotationChanged",
            Self::PostingAdded { .. } => "PostingAdded",
            Self::PostingRemoved { .. } => "PostingRemoved",
            Self::AssetValuationRecorded { .. } => "AssetValuationRecorded",
            Self::DepreciationCalculated { .. } => "DepreciationCalculated",
            Self::LoanTermsSet { .. } => "LoanTermsSet",
            Self::BudgetCreated { .. } => "BudgetCreated",
            Self::BudgetRevisionSet { .. } => "BudgetRevisionSet",
            Self::BudgetRevisionRemoved { .. } => "BudgetRevisionRemoved",
            Self::BudgetArchived { .. } => "BudgetArchived",
            Self::TransactionSourceAttached { .. } => "TransactionSourceAttached",
            Self::TransactionSourceDetached { .. } => "TransactionSourceDetached",
            Self::TransactionsMerged { .. } => "TransactionsMerged",
            Self::TransactionUnmerged { .. } => "TransactionUnmerged",
            Self::MetadataKeyRegistered { .. } => "MetadataKeyRegistered",
            Self::MetadataKeyRetyped { .. } => "MetadataKeyRetyped",
            Self::MetadataKeyRenamed { .. } => "MetadataKeyRenamed",
            Self::MetadataKeyDeleted { .. } => "MetadataKeyDeleted",
            Self::ImportBatchDiscarded { .. } => "ImportBatchDiscarded",
        }
    }

    /// Returns the aggregate ID this event belongs to.
    #[must_use = "returns the ID of the aggregate this event belongs to"]
    #[inline]
    pub fn aggregate_id(&self) -> String {
        match self {
            Self::AccountCreated { id, .. }
            | Self::AccountArchived { id }
            | Self::AccountClosed { id, .. }
            | Self::AccountReopened { id }
            | Self::AccountUnarchived { id }
            | Self::AccountOpenedOnChanged { id, .. }
            | Self::AccountCommoditiesChanged { id, .. }
            | Self::AccountDescriptionChanged { id, .. }
            | Self::AccountTagsChanged { id, .. }
            | Self::AccountClosedOnChanged { id, .. }
            | Self::AccountRenamed { id, .. }
            | Self::AccountMoved { id, .. }
            | Self::AccountAcquisitionChanged { id, .. } => id.to_string(),
            Self::TransactionCreated { id }
            | Self::TransactionDeleted { id, .. }
            | Self::TransactionDateChanged { id, .. }
            | Self::TransactionDescriptionChanged { id, .. }
            | Self::TransactionTagsChanged { id, .. }
            | Self::TransactionMetadataChanged { id, .. }
            | Self::TransactionReconciled { id, .. }
            | Self::PostingRecategorised { id, .. }
            | Self::PostingAmountChanged { id, .. }
            | Self::PostingMetadataChanged { id, .. }
            | Self::PostingTagsChanged { id, .. }
            | Self::PostingSpreadChanged { id, .. }
            | Self::PostingAnnotationChanged { id, .. }
            | Self::PostingAdded { id, .. }
            | Self::PostingRemoved { id, .. } => id.to_string(),
            Self::TransactionReversed { original_id, .. } => original_id.to_string(),
            // Asset/loan events belong to the account aggregate: `account_id` is the
            // aggregate root, so it is used as the aggregate ID rather than the entity's
            // own ID (`valuation_id`, `depreciation_id`, `loan_id`). This differs from
            // transaction events, which use their own `id` as the aggregate ID.
            Self::AssetValuationRecorded { account_id, .. }
            | Self::DepreciationCalculated { account_id, .. }
            | Self::LoanTermsSet { account_id, .. } => account_id.to_string(),
            Self::BudgetCreated { budget_id, .. }
            | Self::BudgetRevisionSet { budget_id, .. }
            | Self::BudgetRevisionRemoved { budget_id, .. }
            | Self::BudgetArchived { budget_id, .. } => budget_id.to_string(),
            Self::TransactionSourceAttached { transaction_id, .. }
            | Self::TransactionSourceDetached { transaction_id, .. } => transaction_id.to_string(),
            Self::TransactionsMerged { survivor_id, .. }
            | Self::TransactionUnmerged { survivor_id, .. } => survivor_id.to_string(),
            // The registry has no entity ID: a key is its own aggregate. Every
            // other aggregate ID is a prefixed `define_id!` string, so a bare
            // key can never collide with one.
            Self::MetadataKeyRegistered { key, .. }
            | Self::MetadataKeyRetyped { key, .. }
            | Self::MetadataKeyDeleted { key, .. } => key.as_str().to_owned(),
            Self::MetadataKeyRenamed { from, .. } => from.as_str().to_owned(),
            Self::ImportBatchDiscarded { batch_id, .. } => batch_id.to_string(),
        }
    }
}

/// A raw event record as stored in the `events` table.
#[non_exhaustive]
#[derive(Debug, sqlx::FromRow)]
pub struct EventRecord {
    /// Event ID.
    pub id: String,
    /// Event kind tag.
    pub kind: String,
    /// ID of the affected aggregate.
    pub aggregate_id: String,
    /// JSON-encoded event payload.
    pub payload: String,
    /// When the event was appended (RFC 3339).
    pub created_at: String,
}

/// An append-only event store backed by SQLite.
#[derive(Debug, Clone)]
pub struct SqliteStore {
    /// The SQLite connection pool.
    pool: SqlitePool,
}

impl SqliteStore {
    /// Creates a new event store using the given connection pool.
    #[must_use = "constructs an event store without reading or writing events"]
    #[inline]
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// Appends an event to the log.
    ///
    /// # Errors
    ///
    /// Returns an error if serialisation or the database insert fails.
    #[inline]
    pub async fn append(&self, event: &Event) -> BcResult<()> {
        let event_id = EventId::new().to_string();
        let kind = event.kind();
        let aggregate_id = event.aggregate_id();
        let payload = serde_json::to_string(event)?;
        let created_at = Timestamp::now().to_string();

        sqlx::query(
            "INSERT INTO events (id, kind, aggregate_id, payload, created_at) VALUES (?, ?, ?, ?, ?)"
        )
        .bind(&event_id)
        .bind(kind)
        .bind(&aggregate_id)
        .bind(&payload)
        .bind(&created_at)
        .execute(&self.pool)
        .await?;

        tracing::debug!(%kind, %aggregate_id, "event appended");
        Ok(())
    }

    /// Returns all events for a given aggregate ID in insertion order.
    ///
    /// # Errors
    ///
    /// Returns an error if the database query fails.
    #[inline]
    pub async fn replay_for(&self, aggregate_id: &str) -> BcResult<Vec<EventRecord>> {
        let records = sqlx::query_as::<_, EventRecord>(
            "SELECT id, kind, aggregate_id, payload, created_at FROM events WHERE aggregate_id = ? ORDER BY seq ASC"
        )
        .bind(aggregate_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(records)
    }
}

/// Inserts an event record within an existing database transaction.
///
/// Used by services that need to append an event atomically alongside
/// their own projection writes, sharing a single [`sqlx::SqliteConnection`].
///
/// # Arguments
///
/// * `event` - The event to insert.
/// * `conn` - An open, in-progress database transaction connection.
///
/// # Errors
///
/// Returns an error if serialisation or the database insert fails.
#[inline]
pub(crate) async fn insert_event(event: &Event, conn: &mut sqlx::SqliteConnection) -> BcResult<()> {
    let event_id = EventId::new().to_string();
    let kind = event.kind();
    let aggregate_id = event.aggregate_id();
    let payload = serde_json::to_string(event)?;
    let created_at = Timestamp::now().to_string();

    sqlx::query(
        "INSERT INTO events (id, kind, aggregate_id, payload, created_at) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&event_id)
    .bind(kind)
    .bind(&aggregate_id)
    .bind(&payload)
    .bind(&created_at)
    .execute(conn)
    .await?;

    tracing::debug!(%kind, %aggregate_id, "event appended");
    Ok(())
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use std::collections::BTreeSet;

    use bc_models::AccountId;
    use bc_models::CommodityCode;
    use bc_models::SourceRefId;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rust_decimal::Decimal;
    use serde_json::Value;

    use super::*;

    /// Stored payloads covering every event kind and every nested enum value.
    /// Lines are only ever appended.
    const EVENTS_V1: &str = include_str!("fixtures/events-v1.jsonl");

    /// The lines of [`EVENTS_V1`] as they read once a ledger holding them opens.
    async fn opened_events_v1(pool: &sqlx::SqlitePool) -> Vec<String> {
        for (seq, line) in (1_i64..).zip(EVENTS_V1.lines()) {
            sqlx::query(
                "INSERT INTO events (seq, id, kind, aggregate_id, payload, created_at) \
                 VALUES (?1, ?1, json_extract(?2, '$.type'), '', ?2, '2026-01-01T00:00:00Z')",
            )
            .bind(seq)
            .bind(line)
            .execute(pool)
            .await
            .expect("store the line");
        }
        crate::cost_currency::complete(pool, &CommodityCode::new("AUD"))
            .await
            .expect("name the currencies");
        sqlx::query_scalar("SELECT payload FROM events ORDER BY seq")
            .fetch_all(pool)
            .await
            .expect("read the lines back")
    }

    /// Transactions as the import batch tables store them. A new field gets a new
    /// `transaction-v{n}.json`, listed here.
    const TRANSACTIONS: &[&str] = &[include_str!("fixtures/transaction-v1.json")];

    /// Every variant's tag, from serde's unknown-variant error.
    fn event_kinds() -> BTreeSet<String> {
        let err = serde_json::from_str::<Event>(r#"{"type":"?"}"#)
            .expect_err("unknown tag")
            .to_string();
        // "unknown variant `?`, expected one of `A`, `B`, ..."
        err.split('`')
            .skip(3)
            .step_by(2)
            .map(str::to_owned)
            .collect()
    }

    /// Asserts that every key and value in `stored` survives in `back`, at any
    /// depth. `back` may hold extra object keys. Arrays match element by element.
    fn assert_keeps(stored: &Value, back: &Value, path: &str) {
        match (stored, back) {
            (Value::Object(expected), Value::Object(actual)) => {
                for (key, value) in expected {
                    let child = format!("{path}.{key}");
                    let kept = actual
                        .get(key)
                        .unwrap_or_else(|| panic!("{child}: key dropped"));
                    assert_keeps(value, kept, &child);
                }
            }
            (Value::Array(expected), Value::Array(actual)) => {
                assert_eq!(expected.len(), actual.len(), "{path}: array length");
                for (index, (value, kept)) in expected.iter().zip(actual).enumerate() {
                    assert_keeps(value, kept, &format!("{path}[{index}]"));
                }
            }
            _ => assert_eq!(stored, back, "{path}: value changed"),
        }
    }

    /// Every object key in `value` at any depth, as a path from `path`. Array
    /// elements share one path.
    fn key_paths(value: &Value, path: &str) -> BTreeSet<String> {
        match value {
            Value::Object(fields) => fields
                .iter()
                .flat_map(|(key, child)| {
                    let child_path = format!("{path}.{key}");
                    let mut paths = key_paths(child, &child_path);
                    paths.insert(child_path);
                    paths
                })
                .collect(),
            Value::Array(items) => items
                .iter()
                .flat_map(|item| key_paths(item, &format!("{path}[]")))
                .collect(),
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => BTreeSet::new(),
        }
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn the_v1_fixture_covers_every_event_kind(pool: sqlx::SqlitePool) {
        let covered: BTreeSet<String> = opened_events_v1(&pool)
            .await
            .iter()
            .map(|line| {
                serde_json::from_str::<Event>(line)
                    .expect(line)
                    .kind()
                    .to_owned()
            })
            .collect();
        assert_eq!(covered, event_kinds());
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn stored_v1_payloads_keep_every_field(pool: sqlx::SqlitePool) {
        for line in opened_events_v1(&pool).await {
            let stored: Value = serde_json::from_str(&line).expect("json");
            let event: Event = serde_json::from_str(&line).expect(&line);
            let back = serde_json::to_value(&event).expect("serialise");
            assert_keeps(&stored, &back, event.kind());
        }
    }

    #[test]
    fn stored_transactions_keep_every_field() {
        for json in TRANSACTIONS {
            let stored: Value = serde_json::from_str(json).expect("json");
            let transaction: Transaction = serde_json::from_str(json).expect("transaction");
            let back = serde_json::to_value(&transaction).expect("serialise");
            assert_keeps(&stored, &back, "transaction");
        }
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn the_v1_fixture_holds_every_event_field(pool: sqlx::SqlitePool) {
        let mut stored = BTreeSet::new();
        let mut written = BTreeSet::new();
        for (line, opened) in EVENTS_V1.lines().zip(opened_events_v1(&pool).await) {
            let event: Event = serde_json::from_str(&opened).expect(&opened);
            let back = serde_json::to_value(&event).expect("serialise");
            stored.extend(key_paths(
                &serde_json::from_str(line).expect("json"),
                event.kind(),
            ));
            written.extend(key_paths(&back, event.kind()));
        }
        let missing: Vec<_> = written.difference(&stored).collect();
        assert!(
            missing.is_empty(),
            "append a line to fixtures/events-v1.jsonl that holds {missing:?}"
        );
    }

    #[test]
    fn the_transaction_fixtures_hold_every_field() {
        let mut stored = BTreeSet::new();
        let mut written = BTreeSet::new();
        for json in TRANSACTIONS {
            let transaction: Transaction = serde_json::from_str(json).expect("transaction");
            let back = serde_json::to_value(&transaction).expect("serialise");
            stored.extend(key_paths(
                &serde_json::from_str(json).expect("json"),
                "transaction",
            ));
            written.extend(key_paths(&back, "transaction"));
        }
        let missing: Vec<_> = written.difference(&stored).collect();
        assert!(
            missing.is_empty(),
            "add a fixtures/transaction-v{{n}}.json to TRANSACTIONS that holds {missing:?}"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn append_and_replay_account_created(pool: sqlx::SqlitePool) {
        use bc_models::AccountType;

        let store = SqliteStore::new(pool.clone());
        let id = AccountId::new();
        let event = Event::AccountCreated {
            id: id.clone(),
            name: "Test".to_owned(),
            account_type: AccountType::Asset,
            description: None,
            opened_on: None,
        };

        store.append(&event).await.expect("append should succeed");

        let records = store
            .replay_for(&id.to_string())
            .await
            .expect("replay should succeed");
        assert_eq!(records.len(), 1);
        let first = records.first().expect("records should be non-empty");
        assert_eq!(first.kind, "AccountCreated");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn replay_for_returns_events_in_insertion_order(pool: sqlx::SqlitePool) {
        use bc_models::AccountType;

        let store = SqliteStore::new(pool.clone());
        let id = AccountId::new();

        store
            .append(&Event::AccountCreated {
                id: id.clone(),
                name: "Created".to_owned(),
                account_type: AccountType::Asset,
                description: None,
                opened_on: None,
            })
            .await
            .expect("first append should succeed");
        store
            .append(&Event::AccountDescriptionChanged {
                id: id.clone(),
                from: None,
                to: Some("Everyday".to_owned()),
            })
            .await
            .expect("second append should succeed");
        store
            .append(&Event::AccountArchived { id: id.clone() })
            .await
            .expect("third append should succeed");

        let records = store
            .replay_for(&id.to_string())
            .await
            .expect("replay should succeed");

        assert_eq!(records.len(), 3);
        assert_eq!(
            records.first().expect("first record should exist").kind,
            "AccountCreated"
        );
        assert_eq!(
            records.get(1).expect("second record should exist").kind,
            "AccountDescriptionChanged"
        );
        assert_eq!(
            records.get(2).expect("third record should exist").kind,
            "AccountArchived"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn replay_for_returns_empty_for_unknown_aggregate(pool: sqlx::SqlitePool) {
        let store = SqliteStore::new(pool.clone());
        let records = store
            .replay_for("account_nonexistent_id")
            .await
            .expect("replay should succeed");
        assert_eq!(records.len(), 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn transaction_metadata_changed_round_trips(pool: sqlx::SqlitePool) {
        use bc_models::MetaEntry;
        use bc_models::MetaKey;
        use bc_models::MetaValue;
        use bc_models::Metadata;
        use bc_models::TransactionId;
        use rust_decimal_macros::dec;

        let store = SqliteStore::new(pool.clone());
        let id = TransactionId::new();
        let meta_key = |name: &str| MetaKey::new(name).expect("valid key");
        let event = Event::TransactionMetadataChanged {
            id: id.clone(),
            before: Metadata::new(vec![MetaEntry::new(
                meta_key("payee"),
                MetaValue::Text("Generic Grocer".to_owned()),
            )]),
            after: Metadata::new(vec![
                MetaEntry::new(
                    meta_key("payee"),
                    MetaValue::Text("Other Grocer".to_owned()),
                ),
                MetaEntry::new(meta_key("invoice"), MetaValue::Number(dec!(1502))),
            ]),
        };

        assert_eq!(event.aggregate_id(), id.to_string());
        store.append(&event).await.expect("append");

        let records = store.replay_for(&id.to_string()).await.expect("replay");
        let record = records.first().expect("one record");
        assert_eq!(record.kind, "TransactionMetadataChanged");
        let replayed: Event =
            serde_json::from_str(&record.payload).expect("payload should deserialise");
        assert_eq!(
            replayed, event,
            "the whole list survives a JSON round-trip through the log, order included"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn posting_metadata_changed_aggregates_on_its_transaction(pool: sqlx::SqlitePool) {
        use bc_models::MetaEntry;
        use bc_models::MetaKey;
        use bc_models::MetaValue;
        use bc_models::Metadata;
        use bc_models::PostingId;
        use bc_models::TransactionId;

        let store = SqliteStore::new(pool.clone());
        let id = TransactionId::new();
        let event = Event::PostingMetadataChanged {
            id: id.clone(),
            posting_id: PostingId::new(),
            before: Metadata::default(),
            after: Metadata::new(vec![MetaEntry::new(
                MetaKey::new("note").expect("valid key"),
                MetaValue::Text("new medication".to_owned()),
            )]),
        };

        assert_eq!(
            event.aggregate_id(),
            id.to_string(),
            "the aggregate is the transaction, not the posting, so the event \
             reaches the transaction's audit trail"
        );
        store.append(&event).await.expect("append");
        let records = store.replay_for(&id.to_string()).await.expect("replay");
        let record = records.first().expect("one record");
        assert_eq!(record.kind, "PostingMetadataChanged");
        let replayed: Event =
            serde_json::from_str(&record.payload).expect("payload should deserialise");
        assert_eq!(replayed, event);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn posting_tags_changed_aggregates_on_its_transaction(pool: sqlx::SqlitePool) {
        use bc_models::PostingId;
        use bc_models::TagId;
        use bc_models::TransactionId;

        let store = SqliteStore::new(pool.clone());
        let id = TransactionId::new();
        let event = Event::PostingTagsChanged {
            id: id.clone(),
            posting_id: PostingId::new(),
            added: vec![TagId::new()],
            removed: vec![TagId::new()],
        };

        assert_eq!(
            event.aggregate_id(),
            id.to_string(),
            "the aggregate is the transaction, not the posting, so the event \
             reaches the transaction's audit trail"
        );
        store.append(&event).await.expect("append");
        let records = store.replay_for(&id.to_string()).await.expect("replay");
        let record = records.first().expect("one record");
        assert_eq!(record.kind, "PostingTagsChanged");
        let replayed: Event =
            serde_json::from_str(&record.payload).expect("payload should deserialise");
        assert_eq!(replayed, event);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn asset_valuation_recorded_round_trips(pool: sqlx::SqlitePool) {
        use bc_models::ValuationId;
        use bc_models::ValuationSource;
        use jiff::civil::date;
        use rust_decimal_macros::dec;

        let store = SqliteStore::new(pool.clone());
        let account_id = AccountId::new();
        let event = Event::AssetValuationRecorded {
            id: ValuationId::new(),
            account_id: account_id.clone(),
            market_value: dec!(650_000),
            commodity: "AUD".to_owned(),
            source: ValuationSource::ProfessionalAppraisal,
            recorded_at: date(2026, 3, 31),
        };

        store.append(&event).await.expect("append should succeed");
        let records = store
            .replay_for(&account_id.to_string())
            .await
            .expect("replay");
        assert_eq!(records.len(), 1);
        assert_eq!(
            records.first().expect("one record").kind,
            "AssetValuationRecorded"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn depreciation_calculated_round_trips(pool: sqlx::SqlitePool) {
        use bc_models::DepreciationId;
        use jiff::civil::date;
        use rust_decimal_macros::dec;

        let store = SqliteStore::new(pool.clone());
        let account_id = AccountId::new();
        let event = Event::DepreciationCalculated {
            id: DepreciationId::new(),
            account_id: account_id.clone(),
            amount: dec!(16_250),
            commodity: "AUD".to_owned(),
            period_start: date(2026, 1, 1),
            period_end: date(2026, 3, 31),
        };

        store.append(&event).await.expect("append");
        let records = store
            .replay_for(&account_id.to_string())
            .await
            .expect("replay");
        assert_eq!(records.first().expect("one").kind, "DepreciationCalculated");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn loan_terms_set_round_trips(pool: sqlx::SqlitePool) {
        use bc_models::LoanId;
        use bc_models::Period;
        use jiff::civil::date;
        use rust_decimal_macros::dec;

        let store = SqliteStore::new(pool.clone());
        let account_id = AccountId::new();
        let event = Event::LoanTermsSet {
            id: LoanId::new(),
            account_id: account_id.clone(),
            principal: dec!(100_000),
            annual_rate: dec!(0.065),
            start_date: date(2026, 1, 1),
            term_months: 360,
            repayment_frequency: Period::Monthly,
            commodity: "AUD".to_owned(),
        };

        store.append(&event).await.expect("append");
        let records = store
            .replay_for(&account_id.to_string())
            .await
            .expect("replay");
        assert_eq!(records.first().expect("one").kind, "LoanTermsSet");
    }

    #[test]
    fn budget_created_round_trips() {
        let budget_id = BudgetId::new();
        let event = Event::BudgetCreated {
            budget_id: budget_id.clone(),
            account_id: bc_models::AccountId::new(),
            created_at: jiff::Timestamp::now(),
            revision_id: bc_models::BudgetRevisionId::new(),
            effective_from: jiff::civil::Date::constant(2026, 1, 1),
            name: Some("Groceries".to_owned()),
            target: Some(bc_models::Amount::new(
                bc_models::Decimal::new(75, 1),
                bc_models::CommodityCode::new("AUD"),
            )),
            target_expr: Some("(30.00 / 4)".to_owned()),
            intent: bc_models::BudgetIntent::Goal,
            period: bc_models::Period::Weekly,
            rollover: bc_models::RolloverPolicy::ResetToZero,
            tag_filter: None,
        };
        let json = serde_json::to_string(&event).expect("ser");
        let back: Event = serde_json::from_str(&json).expect("de");
        assert_eq!(back.kind(), "BudgetCreated");
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "Event is #[non_exhaustive]; wildcard arm required"
        )]
        match back {
            Event::BudgetCreated {
                name,
                effective_from,
                target,
                target_expr,
                intent,
                ..
            } => {
                assert_eq!(name, Some("Groceries".to_owned()));
                assert_eq!(effective_from, jiff::civil::Date::constant(2026, 1, 1));
                assert_eq!(
                    target,
                    Some(bc_models::Amount::new(
                        bc_models::Decimal::new(75, 1),
                        bc_models::CommodityCode::new("AUD"),
                    ))
                );
                assert_eq!(target_expr, Some("(30.00 / 4)".to_owned()));
                assert_eq!(intent, bc_models::BudgetIntent::Goal);
            }
            other => panic!("expected BudgetCreated, got {other:?}"),
        }
    }

    #[test]
    fn budget_revision_set_round_trips() {
        let event = Event::BudgetRevisionSet {
            budget_id: BudgetId::new(),
            revision_id: bc_models::BudgetRevisionId::new(),
            effective_from: jiff::civil::Date::constant(2027, 1, 1),
            name: None,
            target: Some(bc_models::Amount::new(
                bc_models::Decimal::new(75, 1),
                bc_models::CommodityCode::new("AUD"),
            )),
            target_expr: Some("(30.00 / 4)".to_owned()),
            intent: bc_models::BudgetIntent::Goal,
            period: bc_models::Period::Weekly,
            rollover: bc_models::RolloverPolicy::CarryForward,
            tag_filter: None,
        };
        let json = serde_json::to_string(&event).expect("ser");
        let back: Event = serde_json::from_str(&json).expect("de");
        assert_eq!(back.kind(), "BudgetRevisionSet");
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "Event is #[non_exhaustive]; wildcard arm required"
        )]
        match back {
            Event::BudgetRevisionSet {
                effective_from,
                target,
                target_expr,
                intent,
                ..
            } => {
                assert_eq!(effective_from, jiff::civil::Date::constant(2027, 1, 1));
                assert_eq!(
                    target,
                    Some(bc_models::Amount::new(
                        bc_models::Decimal::new(75, 1),
                        bc_models::CommodityCode::new("AUD"),
                    ))
                );
                assert_eq!(target_expr, Some("(30.00 / 4)".to_owned()));
                assert_eq!(intent, bc_models::BudgetIntent::Goal);
            }
            other => panic!("expected BudgetRevisionSet, got {other:?}"),
        }
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn budget_archived_round_trips(pool: sqlx::SqlitePool) {
        let store = SqliteStore::new(pool.clone());
        let budget_id = BudgetId::new();
        let event = Event::BudgetArchived {
            budget_id: budget_id.clone(),
            archived_at: Timestamp::now(),
        };

        store.append(&event).await.expect("append");
        let records = store
            .replay_for(&budget_id.to_string())
            .await
            .expect("replay");
        assert_eq!(records.first().expect("one").kind, "BudgetArchived");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn account_created_payload_round_trips(pool: sqlx::SqlitePool) {
        use bc_models::AccountType;

        let store = SqliteStore::new(pool.clone());
        let id = AccountId::new();
        let original = Event::AccountCreated {
            id: id.clone(),
            name: "Round-Trip Account".to_owned(),
            account_type: AccountType::Asset,
            description: Some("A test description".to_owned()),
            opened_on: Some(date(2020, 1, 1)),
        };

        store
            .append(&original)
            .await
            .expect("append should succeed");

        let records = store
            .replay_for(&id.to_string())
            .await
            .expect("replay should succeed");
        let record = records.first().expect("one record should exist");

        let replayed: Event =
            serde_json::from_str(&record.payload).expect("payload should deserialise");

        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "Event is #[non_exhaustive]; wildcard arm is required for exhaustive match in tests"
        )]
        match replayed {
            Event::AccountCreated {
                id: replayed_id,
                name,
                account_type,
                description,
                opened_on,
            } => {
                assert_eq!(replayed_id, id);
                assert_eq!(name, "Round-Trip Account");
                assert_eq!(account_type, AccountType::Asset);
                assert_eq!(description, Some("A test description".to_owned()));
                assert_eq!(opened_on, Some(date(2020, 1, 1)));
            }
            other => panic!("expected AccountCreated, got {other:?}"),
        }
    }

    #[test]
    fn posting_recategorised_round_trips() {
        use bc_models::PostingId;

        let event = Event::PostingRecategorised {
            id: TransactionId::new(),
            posting_id: PostingId::new(),
            from_account: AccountId::new(),
            to_account: AccountId::new(),
        };
        let json = serde_json::to_string(&event).expect("serialise");
        let back: Event = serde_json::from_str(&json).expect("deserialise");
        assert_eq!(event.kind(), back.kind());
        assert_eq!(event.kind(), "PostingRecategorised");
    }

    #[test]
    fn transaction_reconciled_round_trips() {
        use bc_models::Reconciliation;

        let tx = TransactionId::new();
        let event = Event::TransactionReconciled {
            id: tx.clone(),
            from: Reconciliation::Unreconciled,
            to: Reconciliation::Reconciled,
        };
        let json = serde_json::to_string(&event).expect("serialise");
        let back: Event = serde_json::from_str(&json).expect("deserialise");
        assert_eq!(back.kind(), "TransactionReconciled");
        assert_eq!(back.aggregate_id(), tx.to_string());
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "Event is #[non_exhaustive]; wildcard arm required"
        )]
        match back {
            Event::TransactionReconciled { from, to, .. } => {
                assert_eq!(from, Reconciliation::Unreconciled);
                assert_eq!(to, Reconciliation::Reconciled);
            }
            other => panic!("expected TransactionReconciled, got {other:?}"),
        }
    }

    #[test]
    fn decomposed_events_aggregate_on_transaction_id() {
        let tx = TransactionId::new();
        let event = Event::TransactionMetadataChanged {
            id: tx.clone(),
            before: bc_models::Metadata::default(),
            after: bc_models::Metadata::new(vec![bc_models::MetaEntry::new(
                bc_models::MetaKey::new("payee").expect("valid key"),
                bc_models::MetaValue::Text("Generic Grocer".to_owned()),
            )]),
        };
        assert_eq!(event.aggregate_id(), tx.to_string());
        assert_eq!(event.kind(), "TransactionMetadataChanged");
    }

    #[test]
    fn merged_event_serde_round_trip() {
        let absorbed = super::AbsorbedTransaction {
            id: TransactionId::new(),
            date: date(2025, 6, 27),
            description: "TRANSFER".to_owned(),
            reconciliation: bc_models::Reconciliation::Reconciled,
            created_at: Timestamp::now(),
            tag_ids: Vec::new(),
            metadata: bc_models::Metadata::new(vec![bc_models::MetaEntry::new(
                bc_models::MetaKey::new("payee").expect("valid key"),
                bc_models::MetaValue::Text("Generic Grocer".to_owned()),
            )]),
            posting_id: PostingId::new(),
            posting_position: 0,
            source_ref_ids: vec![SourceRefId::new()],
        };
        let survivor_id = TransactionId::new();
        let event = Event::TransactionsMerged {
            survivor_id: survivor_id.clone(),
            absorbed,
            survivor_date_before: date(2025, 6, 26),
            survivor_tags_before: Vec::new(),
            survivor_metadata_before: bc_models::Metadata::default(),
            survivor_reconciliation_before: bc_models::Reconciliation::Unreconciled,
            flagged: true,
        };

        assert_eq!(event.kind(), "TransactionsMerged");
        assert_eq!(event.aggregate_id(), survivor_id.to_string());

        let json = serde_json::to_string(&event).expect("serialise");
        let back: Event = serde_json::from_str(&json).expect("deserialise");
        assert_eq!(back.kind(), "TransactionsMerged");
    }

    #[test]
    fn source_attached_aggregates_on_transaction_id() {
        let tx = TransactionId::new();
        let event = Event::TransactionSourceAttached {
            id: SourceRefId::new(),
            transaction_id: tx.clone(),
            posting_id: PostingId::new(),
            account_id: AccountId::new(),
            date: date(2025, 6, 27),
            narration: "ACME".to_owned(),
            amount: Some(Amount::new(
                Decimal::from(100_i32),
                CommodityCode::new("AUD"),
            )),
            reference: None,
            occurrence: 0,
        };
        assert_eq!(event.kind(), "TransactionSourceAttached");
        assert_eq!(event.aggregate_id(), tx.to_string());
    }
}
