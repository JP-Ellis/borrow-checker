//! Import execution: resolve every raw leg's account path and commodity code,
//! then create transactions and attach per-leg provenance for the legs that
//! are new.
//!
//! The run first applies the document's account declarations
//! ([`crate::import::declare`]), so its legs resolve against the accounts they
//! open. It is then a pipeline of six steps, each its own function below:
//!
//! 1. **Resolve** every leg's account path and commodity code against one
//!    snapshot of the account tree and commodity registry ([`resolve_legs`]).
//! 2. **Validate** each raw transaction's structure — two or more elided legs
//!    leave the residual ambiguous ([`has_ambiguous_residual`]).
//! 3. **Allocate** an occurrence slot per `(account, fingerprint)` across every
//!    leg of the run ([`allocate_occurrences`]).
//! 4. **Match** each planned leg against the legs already stored
//!    ([`Writer::owner_of`]).
//! 5. **Corroborate** a matched candidate — every posting already on it must be
//!    explained by a leg of this document transaction ([`corroborate`]).
//! 6. **Decide and write** per transaction — create, attach, or skip
//!    ([`Writer::write_row`]).

use core::future::Future;
use core::future::ready;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::collections::HashSet;

use bc_models::AccountId;
use bc_models::Amount;
use bc_models::Balances;
use bc_models::CommodityCode;
use bc_models::Cost;
use bc_models::ImportBatchId;
use bc_models::MetaEntry;
use bc_models::MetaKey;
use bc_models::MetaValue;
use bc_models::Metadata;
use bc_models::Posting;
use bc_models::PostingId;
use bc_models::Quote;
use bc_models::Reconciliation;
use bc_models::SourceRef;
use bc_models::SourceRefId;
use bc_models::TagId;
use bc_models::TagPath;
use bc_models::Transaction;
use bc_models::TransactionId;
use jiff::Timestamp;
use jiff::civil::Date;

use crate::AccountPath;
use crate::AccountResolver;
use crate::BalanceDrift;
use crate::BcResult;
use crate::CommodityResolver;
use crate::Declaration;
use crate::DeclaredField;
use crate::RawMetaEntry;
use crate::RawMetaValue;
use crate::RawPosting;
use crate::RawTransaction;
use crate::Resolution;
use crate::SlotHolder;
use crate::SourceOutcome;
use crate::StoredLeg;
use crate::Warning;
use crate::import::declare;
use crate::import::declare::Declared;
use crate::import::declare::DeclaredAccount;
use crate::import::declare::Writes;
use crate::import::fill;
use crate::import::fill::MetadataFill;
use crate::import_drift::BalanceCheck;
use crate::import_drift::Movement;
use crate::import_drift::drift_checks;
use crate::import_drift::prepare_series;

/// What an import run did.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportOutcome {
    /// The batch recording this run.
    pub batch_id: ImportBatchId,
    /// Transactions created.
    pub new_transactions: usize,
    /// Legs of the document booked onto transactions an earlier run created.
    ///
    /// Counts legs *adopted* as well as legs inserted: where the user had
    /// already added the missing leg by hand, this run records provenance
    /// against their posting rather than appending a second one, so the
    /// transaction's own posting count does not always move with this number.
    pub attached_postings: usize,
    /// Postings that could not be persisted, whatever the cause. The sum of
    /// [`Self::unresolved_account_postings`],
    /// [`Self::unresolved_commodity_postings`] and
    /// [`Self::other_skipped_postings`].
    pub skipped_postings: usize,
    /// Postings skipped because their account path named no existing account.
    ///
    /// These are the legs [`Self::unresolved_accounts`] accounts for; creating
    /// those accounts and re-running attaches them.
    pub unresolved_account_postings: usize,
    /// Postings skipped because their commodity code named no registered commodity.
    ///
    /// These are the legs [`Self::unresolved_commodities`] accounts for;
    /// registering those commodities and re-running attaches them.
    pub unresolved_commodity_postings: usize,
    /// Postings skipped for any other reason — a malformed account path, a blank
    /// commodity code, an ambiguous residual, legs owned by several
    /// transactions, or a candidate that failed to corroborate. Each was warned
    /// about individually.
    pub other_skipped_postings: usize,
    /// Legs skipped because the user deleted them: a leg tombstone, an orphan
    /// of a deleted transaction, or a leg sharing a row with one. Not part of
    /// [`Self::skipped_postings`], which counts legs that could not be
    /// persisted.
    pub skipped_rejected: usize,
    /// Account paths that resolved to no account, deduplicated and sorted.
    ///
    /// This is the actionable output: create these accounts and re-run, and the
    /// next pass attaches the legs this one skipped.
    pub unresolved_accounts: Vec<String>,
    /// The distinct unregistered codes encountered, in sorted order. This is the
    /// register-these-then-re-run worklist.
    pub unresolved_commodities: Vec<String>,
    /// Tag paths this run created, sorted. Tags name no balance, so an unknown
    /// one is created rather than skipped; this is the list that makes a typo
    /// visible, since a wrong tag is cheap to rename or delete but an omitted
    /// one is expensive to reconstruct.
    pub created_tags: Vec<String>,
    /// Account paths this run's declarations created, sorted, ancestors
    /// included.
    pub created_accounts: Vec<String>,
    /// Each account open and close this run's declarations applied, in the
    /// order they applied. An `open` that filled only a commodity list, or
    /// that matched or conflicted with the stored account, is not listed.
    pub declared: Vec<DeclaredAccount>,
    /// Postings charged to each [`SkipCause`] encountered, in the cause's
    /// declaration order. The three coarse buckets above group causes into
    /// `unresolved_account`/`unresolved_commodity`/`other`; this keeps every
    /// cause distinct.
    ///
    /// This is not the same as counting [`Self::diagnostics`] per cause: one
    /// diagnostic can be noted for a row while charging several of its
    /// postings (a [`SkipCause::MultiOwnerConflict`] row loses every leg that
    /// failed to match, noted once), and [`SkipCause::MalformedTag`] is noted
    /// without charging any posting at all, since the tag is dropped but the
    /// leg still persists. A cause with no charge does not appear here.
    pub charged_by_cause: Vec<(SkipCause, usize)>,
    /// Every leg or row this run could not persist, in encounter order, with
    /// the cause and the document location. The counts above are the totals of
    /// these; this is the per-row detail behind them.
    ///
    /// Granularity differs by cause. A leg or row diagnostic is recorded per
    /// occurrence, so two rows naming one missing account yield two entries.
    /// A [`SkipCause::MalformedTag`] is recorded per distinct spelling, because
    /// tag paths are deduplicated before they are parsed: one bad tag named by
    /// two hundred rows yields a single entry, carrying the first row's
    /// location. Such an entry costs no posting and so appears in no count.
    ///
    /// A declaration that could not apply, or applied only in part, is also
    /// recorded here at its own location. It costs no posting either.
    pub diagnostics: Vec<Diagnostic>,
    /// Advisory warnings raised by postings that were nonetheless written: a
    /// commodity outside an account's declared list, a date outside its
    /// declared life, or an archived account. A declaration that disagrees with
    /// a stored account, or that the account service refused, warns here too.
    ///
    /// Deliberately separate from [`Self::diagnostics`] and
    /// [`Self::charged_by_cause`], which account for postings that were thrown
    /// away and whose counts must keep summing to [`Self::skipped_postings`].
    pub warnings: Vec<Warning>,
    /// One entry per balance series the source reported: what was compared.
    ///
    /// A series that resolves names its registered account path and commodity
    /// code, and stated spellings that resolve alike are one series. One that
    /// does not resolve names the path and code as the source states them.
    /// Sorted by account path, then commodity code.
    pub balance_checks: Vec<BalanceCheck>,
    /// What the run did with the metadata of rows already imported, or `None`
    /// when it was not asked to fill any.
    pub metadata_fill: Option<MetadataFill>,
    /// Each source the importer read, and whether it parsed, in read order.
    ///
    /// A failed source contributed no row, so nothing above counts what it
    /// held. The run still commits the sources that parsed; re-running once
    /// the failed one reads picks up its rows, since an import is idempotent.
    /// Empty when the run was not fed by an importer.
    pub sources: Vec<SourceOutcome>,
}

impl ImportOutcome {
    /// Returns each source that failed, as `(source, reason)`, in read order.
    #[must_use = "returns the failed sources with the reason for each"]
    #[inline]
    pub fn failed_sources(&self) -> Vec<(String, String)> {
        failed_sources(&self.sources)
    }
}

/// What an import run **would** do, computed without writing anything.
///
/// Every field up to [`Self::unresolved_commodities`] mirrors the
/// [`ImportOutcome`] field of the same name, [`Self::would_create_tags`]
/// mirrors [`ImportOutcome::created_tags`], and
/// [`Self::would_create_accounts`] mirrors [`ImportOutcome::created_accounts`].
/// That correspondence is asserted by the crate's equivalence tests: a plan and
/// the run it predicts walk identical branches. No leg decision observes a
/// write the run made. Each declaration decision, refusals included, reads the
/// run's own view of the accounts, which both sinks update alike.
///
/// The absent field is the batch: a dry run opens none.
///
/// # Limits
///
/// A plan predicts decisions, not writes. If a real run's *insert* fails, those
/// legs are charged to [`Self::other_skipped_postings`] under
/// [`SkipCause::RowLocalFailure`], and no plan will have predicted it: the sink
/// is the one step a plan does not perform. The report therefore describes what
/// the run would do **absent a write failure**.
///
/// [`SkipCause::RowLocalFailure`] can still appear here, because the steps
/// *above* the sink are shared and two of them raise it: a row whose amounts
/// overflow when summed, and an unreadable stored transaction met while
/// matching an owner. Both are decisions a real run would reach the same way,
/// so a plan reporting one is predicting the run rather than diverging from it.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportPlan {
    /// Transactions the run would create.
    pub new_transactions: usize,
    /// Legs it would book onto transactions an earlier run created.
    ///
    /// Counts legs *adopted* as well as legs inserted, exactly as
    /// [`ImportOutcome::attached_postings`] does.
    pub attached_postings: usize,
    /// Postings it could not persist, whatever the cause. The sum of
    /// [`Self::unresolved_account_postings`],
    /// [`Self::unresolved_commodity_postings`] and
    /// [`Self::other_skipped_postings`].
    pub skipped_postings: usize,
    /// Postings whose account path names no existing account.
    pub unresolved_account_postings: usize,
    /// Postings whose commodity code names no registered commodity.
    pub unresolved_commodity_postings: usize,
    /// Postings skipped for any other reason — a malformed account path, a
    /// blank commodity code, an ambiguous residual, legs owned by several
    /// transactions, or a candidate that failed to corroborate.
    pub other_skipped_postings: usize,
    /// Legs it would skip because the user deleted them. Mirrors
    /// [`ImportOutcome::skipped_rejected`], and like it is not part of
    /// [`Self::skipped_postings`].
    pub skipped_rejected: usize,
    /// Account paths that resolve to no account, deduplicated and sorted.
    ///
    /// This is the actionable output: create these accounts and re-run.
    pub unresolved_accounts: Vec<String>,
    /// The distinct unregistered codes encountered, sorted.
    pub unresolved_commodities: Vec<String>,
    /// Tag paths the run would create, sorted. A path already in the tag tree
    /// is not listed, so this is the typo-spotting list rather than the full
    /// set of tags the document names.
    pub would_create_tags: Vec<String>,
    /// Account paths the run's declarations would create, sorted, ancestors
    /// included. Mirrors [`ImportOutcome::created_accounts`].
    pub would_create_accounts: Vec<String>,
    /// Each account open and close the run's declarations would apply, in
    /// application order. Mirrors [`ImportOutcome::declared`].
    pub declared: Vec<DeclaredAccount>,
    /// Per-account sums of the legs that would post, keyed by rendered account
    /// path and sorted by it. Multi-commodity by construction: an account
    /// touched in two commodities holds a bucket for each.
    ///
    /// A leg that elides its amount still moves its account, because the
    /// balance engine derives its value from its siblings; the residual is
    /// derived here through the same function the read path uses, so this
    /// figure tracks the balance a real run would leave behind. That holds for
    /// a leg appended to an earlier run's transaction as much as for one on a
    /// transaction this run would create, since the residual is taken over the
    /// transaction's whole leg set either way.
    ///
    /// An account can therefore appear here having been booked no posting at
    /// all: appending a leg to a transaction that already holds an elided one
    /// changes what that elided leg derives, moving its account. Such an entry
    /// carries the movement, not the resulting balance, exactly as every other
    /// entry does.
    ///
    /// Two elided legs on one transaction are the exception, and not one this
    /// report invents: the balance engine attributes such a residual to neither
    /// leg, so neither bucket moves here.
    ///
    /// An account whose legs net to zero still holds a bucket — an empty one —
    /// so the report can say the account was touched rather than omitting it.
    pub account_totals: Vec<(String, Balances)>,
    /// Postings that would be charged to each [`SkipCause`] encountered, in
    /// the cause's declaration order. Mirrors
    /// [`ImportOutcome::charged_by_cause`]; see that field for why this is
    /// not the same as counting [`Self::diagnostics`] per cause.
    pub charged_by_cause: Vec<(SkipCause, usize)>,
    /// Every leg or row the run would skip, in encounter order, with the cause
    /// and the document location. The counts above are the totals of these.
    pub diagnostics: Vec<Diagnostic>,
    /// Advisory warnings the run would raise without skipping anything: a
    /// declaration that disagrees with a stored account, and a posting into an
    /// archived account, both raised during resolution.
    ///
    /// A lower bound. A plan never runs `check_postings`, so a commit can add
    /// the warnings that check raises: a commodity outside an account's
    /// declared list, or a date outside its declared life.
    ///
    /// Deliberately separate from [`Self::diagnostics`] and
    /// [`Self::charged_by_cause`], which account for postings that were thrown
    /// away and whose counts must keep summing to [`Self::skipped_postings`].
    pub warnings: Vec<Warning>,
    /// One entry per balance series the source reported. Mirrors
    /// [`ImportOutcome::balance_checks`].
    pub balance_checks: Vec<BalanceCheck>,
    /// One entry per document transaction, in document order, with what the
    /// run decides for it and for each of its legs. Each row's diagnostics are
    /// copies of entries in [`Self::diagnostics`], which stays the complete
    /// list.
    pub rows: Vec<PlannedRow>,
    /// What the run would do with the metadata of rows already imported.
    /// Mirrors [`ImportOutcome::metadata_fill`].
    pub metadata_fill: Option<MetadataFill>,
    /// Each source the importer read, and whether it parsed, in read order.
    /// Mirrors [`ImportOutcome::sources`]; a failed source is a blocker.
    pub sources: Vec<SourceOutcome>,
}

/// Adds `postings` to `tally`'s entry for `cause`, creating it if this is the
/// first charge against that cause.
///
/// # Arguments
///
/// * `tally` - The per-cause tally to update.
/// * `cause` - Why the postings were charged.
/// * `postings` - How many to add.
fn charge_cause(tally: &mut BTreeMap<SkipCause, usize>, cause: SkipCause, postings: usize) {
    tally
        .entry(cause)
        .and_modify(|charged| *charged = charged.saturating_add(postings))
        .or_insert(postings);
}

/// Running totals and diagnostics for one import run, with skips attributed to
/// their cause.
#[derive(Debug, Default)]
struct Counts {
    /// Transactions created so far.
    new_transactions: usize,
    /// Postings appended to already-existing transactions so far.
    attached_postings: usize,
    /// Postings skipped because their account path named no existing account.
    unresolved_account_postings: usize,
    /// Postings skipped because their commodity code named no registered commodity.
    unresolved_commodity_postings: usize,
    /// Postings skipped for any other reason.
    other_skipped_postings: usize,
    /// Legs skipped because the user deleted them. Kept apart from the three
    /// buckets above, which count legs that could not be persisted.
    skipped_rejected: usize,
    /// Postings charged to each cause, keyed by the cause itself rather than
    /// the three coarse buckets above. `charge` and `note` are independent —
    /// one note can precede a charge of several postings, or precede none at
    /// all — so this cannot be recovered by counting diagnostics per cause.
    charged_by_cause: BTreeMap<SkipCause, usize>,
    /// Every leg or row this run could not persist, in encounter order.
    diagnostics: Vec<Diagnostic>,
    /// Advisory warnings raised by postings that were nonetheless written,
    /// deliberately kept apart from `diagnostics` and `charged_by_cause`. See
    /// [`ImportOutcome::warnings`] for why.
    warnings: Vec<Warning>,
    /// `(variant, account)` pairs already represented in `warnings`, so a run
    /// over many rows against one account reports each finding once rather
    /// than once per posting. Mirrors the warn-once precedent
    /// [`resolve_leg`] already set for [`Warning::PostingIntoArchivedAccount`]
    /// — extended here to the other three variants, which `check_postings`
    /// otherwise raises afresh for every posting it checks.
    warned_seen: HashSet<WarningKey>,
}

impl Counts {
    /// Records one unpersistable leg or row without charging it.
    ///
    /// # Arguments
    ///
    /// * `location` - Where the document says it came from.
    /// * `cause` - Why it could not be persisted.
    /// * `detail` - The offending path, code, or conflict.
    fn note(&mut self, location: &str, cause: SkipCause, detail: impl Into<String>) {
        self.diagnostics.push(Diagnostic {
            location: location.to_owned(),
            cause,
            detail: detail.into(),
        });
    }

    /// Charges `postings` to the tally `cause` belongs to, and to the cause's
    /// own line.
    ///
    /// Every charge in the run passes through here, so the coarse split and the
    /// per-cause breakdown are incremented together and cannot disagree about
    /// how much was lost. Which coarse column a cause lands in is
    /// [`Bucket::of`]'s decision alone.
    ///
    /// # Arguments
    ///
    /// * `cause` - Why the postings were skipped.
    /// * `postings` - How many were lost.
    fn charge(&mut self, cause: SkipCause, postings: usize) {
        let bucket = match Bucket::of(cause) {
            Bucket::UnresolvedAccount => &mut self.unresolved_account_postings,
            Bucket::UnresolvedCommodity => &mut self.unresolved_commodity_postings,
            Bucket::Other => &mut self.other_skipped_postings,
        };
        *bucket = bucket.saturating_add(postings);

        charge_cause(&mut self.charged_by_cause, cause, postings);
    }

    /// Returns the total skipped, whatever the cause.
    fn skipped(&self) -> usize {
        self.unresolved_account_postings
            .saturating_add(self.unresolved_commodity_postings)
            .saturating_add(self.other_skipped_postings)
    }

    /// Adds the write-time guard's warnings for one row, deduplicated to at
    /// most one per `(variant, account)` for the whole run.
    ///
    /// [`Warning::PostingIntoArchivedAccount`] is dropped outright: the
    /// resolution pass already raised its own warn-once version of that
    /// finding into `self.warnings` before any row was written (see
    /// [`resolve_leg`]), so a second copy from the write-time guard would
    /// double up. The other variants get no such treatment upstream —
    /// `check_postings` raises one per posting it checks — so without this
    /// dedup, importing thousands of postings against one closed or
    /// out-of-list account would report thousands of identical lines.
    ///
    /// # Arguments
    ///
    /// * `warnings` - The warnings one row's write raised.
    fn push_warnings(&mut self, warnings: Vec<Warning>) {
        for warning in warnings {
            if matches!(warning, Warning::PostingIntoArchivedAccount { .. }) {
                continue;
            }
            if let Some(key) = WarningKey::of(&warning)
                && !self.warned_seen.insert(key)
            {
                continue;
            }
            self.warnings.push(warning);
        }
    }
}

/// A [`Warning`] variant paired with the account it names, used to dedup
/// warnings that `check_postings` otherwise raises once per posting. The
/// account-life variants collapse to one per account for the whole run; the
/// commodity variant also keys on the code, so each distinct undeclared
/// commodity is still reported once.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum WarningKey {
    /// Keys a [`Warning::CommodityOutsideAccountList`] by account *and* code:
    /// two undeclared codes in one account are two distinct facts, and
    /// collapsing them would report the first and hide the second.
    CommodityOutsideAccountList(AccountId, String),
    /// Keys a [`Warning::PostingBeforeAccountOpened`].
    PostingBeforeAccountOpened(AccountId),
    /// Keys a [`Warning::PostingAfterAccountClosed`].
    PostingAfterAccountClosed(AccountId),
    /// Keys a [`Warning::QuoteInOwnCommodity`] by account *and* code, for
    /// the same reason as `CommodityOutsideAccountList`: an account quoted in
    /// its own AUD and in its own USD is two distinct facts.
    QuoteInOwnCommodity(AccountId, String),
    /// Keys a [`Warning::DeclarationConflict`] by account *and* field: one
    /// account can disagree on its opening date and its commodities at once.
    DeclarationConflict(AccountId, DeclaredField),
}

impl WarningKey {
    /// Returns the dedup key for `warning`, or `None` for a variant this
    /// module does not dedup at collection: [`Warning::PostingIntoArchivedAccount`]
    /// is deduped upstream, and [`Warning::Unbalanced`],
    /// [`Warning::UnbalancedMerge`], [`Warning::MergeMovedDate`],
    /// [`Warning::PostingsBeforeNewOpeningDate`] and
    /// [`Warning::BudgetSignFlip`] never arise here. [`Warning::BalanceDrift`]
    /// is never deduped: each drift is a distinct finding.
    fn of(warning: &Warning) -> Option<Self> {
        match *warning {
            Warning::CommodityOutsideAccountList {
                ref account_id,
                ref commodity_code,
                ..
            } => Some(Self::CommodityOutsideAccountList(
                account_id.clone(),
                commodity_code.clone(),
            )),
            Warning::PostingBeforeAccountOpened { ref account_id, .. } => {
                Some(Self::PostingBeforeAccountOpened(account_id.clone()))
            }
            Warning::PostingAfterAccountClosed { ref account_id, .. } => {
                Some(Self::PostingAfterAccountClosed(account_id.clone()))
            }
            Warning::QuoteInOwnCommodity {
                ref account_id,
                ref commodity_code,
                ..
            } => Some(Self::QuoteInOwnCommodity(
                account_id.clone(),
                commodity_code.clone(),
            )),
            Warning::DeclarationConflict {
                ref account_id,
                field,
                ..
            } => Some(Self::DeclarationConflict(account_id.clone(), field)),
            Warning::PostingIntoArchivedAccount { .. }
            | Warning::PostingsBeforeNewOpeningDate { .. }
            | Warning::DeclarationNotApplied { .. }
            | Warning::InvertedSpread { .. }
            | Warning::LaterValuationExists { .. }
            | Warning::OtherCommodityHeld { .. }
            | Warning::DepreciationInOtherCommodity { .. }
            | Warning::Unbalanced { .. }
            | Warning::UnbalancedMerge { .. }
            | Warning::MergeMovedDate { .. }
            | Warning::BalanceDrift(_)
            | Warning::BudgetSignFlip { .. } => None,
        }
    }
}

/// The coarse column a [`SkipCause`] is charged to.
///
/// The report leads with this three-way split, so which column a cause lands in
/// is decided once, here, rather than at each site that keeps a tally.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bucket {
    /// The leg's account path named no existing account.
    UnresolvedAccount,
    /// The leg's commodity code named no registered commodity.
    UnresolvedCommodity,
    /// Anything else.
    Other,
}

impl Bucket {
    /// Returns the column `cause` is charged to.
    ///
    /// Exhaustive by design: a new [`SkipCause`] fails to compile here until
    /// someone says which column it belongs in.
    ///
    /// # Arguments
    ///
    /// * `cause` - Why the postings were skipped.
    ///
    /// # Returns
    ///
    /// The coarse column, which is the only thing that decides it.
    fn of(cause: SkipCause) -> Self {
        match cause {
            SkipCause::UnresolvedAccount => Self::UnresolvedAccount,
            SkipCause::UnresolvedCommodity => Self::UnresolvedCommodity,
            SkipCause::MalformedPath
            | SkipCause::MalformedTag
            | SkipCause::BlankCommodity
            | SkipCause::AmbiguousResidual
            | SkipCause::UndeterminedResidual
            | SkipCause::MultiOwnerConflict
            | SkipCause::FailedCorroboration
            | SkipCause::RowLocalFailure
            | SkipCause::IgnoredDeclaration => Self::Other,
        }
    }
}

/// Why one leg — or one whole transaction — could not be persisted this run.
#[non_exhaustive]
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum SkipCause {
    /// The leg's account path named no existing account. Creating the account
    /// and re-running attaches the leg.
    UnresolvedAccount,
    /// The leg's commodity code named no registered commodity. Registering the
    /// commodity and re-running attaches the leg.
    UnresolvedCommodity,
    /// The leg's account path could not be parsed.
    MalformedPath,
    /// A tag path stated by the row or one of its legs could not be parsed. The
    /// tag is dropped and the leg still persists, so this costs no posting.
    MalformedTag,
    /// The leg stated an amount with no commodity code.
    BlankCommodity,
    /// Two or more legs elide their amount, so the residual is undetermined.
    AmbiguousResidual,
    /// The elided leg is the only one that resolved, and the document fixes no
    /// single amount for it.
    UndeterminedResidual,
    /// The legs of one document transaction already belong to several
    /// transactions.
    MultiOwnerConflict,
    /// A posting of the matched transaction is not explained by this document
    /// transaction.
    FailedCorroboration,
    /// A step failed in a way charged to the row rather than the run — the
    /// write itself, the summing of the row's amounts, or reading the
    /// transaction a leg would attach to.
    ///
    /// A dry run cannot report the write, which is the one step it does not
    /// perform, but it reports the other two: they sit above the sink and a
    /// real run reaches them identically.
    RowLocalFailure,
    /// An account declaration the run did not apply: a repeat of an earlier
    /// one for the same account, or a path the account tree refused to create.
    /// It costs no posting.
    IgnoredDeclaration,
}

impl SkipCause {
    /// Returns the stable, lower-case label this cause groups under in a report.
    ///
    /// # Returns
    ///
    /// A short noun phrase such as `unresolved account`.
    #[must_use = "returns the report label for this skip cause"]
    #[inline]
    pub fn label(self) -> &'static str {
        match self {
            Self::UnresolvedAccount => "unresolved account",
            Self::UnresolvedCommodity => "unregistered commodity",
            Self::MalformedPath => "malformed account path",
            Self::MalformedTag => "malformed tag path",
            Self::BlankCommodity => "blank commodity code",
            Self::AmbiguousResidual => "ambiguous residual",
            Self::UndeterminedResidual => "undetermined residual",
            Self::MultiOwnerConflict => "multi-owner conflict",
            Self::FailedCorroboration => "failed corroboration",
            Self::RowLocalFailure => "write failure",
            Self::IgnoredDeclaration => "ignored declaration",
        }
    }
}

/// One reason a plan is not clean: postings the run would skip that the user
/// can fix before running for real.
///
/// This is the dry-run gate, expressed once. Warnings never appear here:
/// they describe postings that are written, and a gate on them would block
/// what the design says to warn about.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Blocker {
    /// Sources the importer could not read or parse, each with the reason.
    /// Their rows are missing from the plan altogether; fix the profile or
    /// the file, then re-run.
    UnreadableFiles(Vec<(String, String)>),
    /// Account paths naming no account; `account create` each, then re-run.
    UnresolvedAccounts(Vec<String>),
    /// Commodity codes naming no registered commodity; `commodity create`
    /// each, then re-run.
    UnresolvedCommodities(Vec<String>),
    /// Postings charged to every other cause, each with its count. These
    /// point at a profile defect or a document the importer cannot express.
    OtherSkips(Vec<(SkipCause, usize)>),
}

impl Blocker {
    /// Returns the stable snake-case key a machine-readable report uses.
    #[must_use = "returns the report key for this blocker"]
    #[inline]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::UnreadableFiles(_) => "unreadable_files",
            Self::UnresolvedAccounts(_) => "unresolved_account",
            Self::UnresolvedCommodities(_) => "unresolved_commodity",
            Self::OtherSkips(_) => "other_skips",
        }
    }

    /// Returns the lower-case heading a human-readable report prints.
    #[must_use = "returns the report heading for this blocker"]
    #[inline]
    pub fn label(&self) -> &'static str {
        match self {
            Self::UnreadableFiles(_) => "unreadable file",
            Self::UnresolvedAccounts(_) => "unresolved account",
            Self::UnresolvedCommodities(_) => "unresolved commodity",
            Self::OtherSkips(_) => "other skips",
        }
    }

    /// Returns one line per item: `<source>: <reason>`, a path, a code, or
    /// `<cause> ×<count>`.
    #[must_use = "returns the blocker's printable lines, one per item"]
    #[inline]
    pub fn items(&self) -> Vec<String> {
        match self {
            Self::UnreadableFiles(failed) => failed
                .iter()
                .map(|(source, reason)| format!("{source}: {reason}"))
                .collect(),
            Self::UnresolvedAccounts(paths) => paths.clone(),
            Self::UnresolvedCommodities(codes) => codes.clone(),
            Self::OtherSkips(charged) => charged
                .iter()
                .map(|(cause, count)| format!("{} ×{count}", cause.label()))
                .collect(),
        }
    }
}

impl ImportPlan {
    /// Returns what stops this plan from being clean, in a fixed order:
    /// unreadable files, unresolved accounts, unresolved commodities, then
    /// every other charged cause. Empty when every source parsed and the run
    /// would skip nothing.
    #[must_use = "returns what stops the plan from being clean"]
    #[inline]
    pub fn blockers(&self) -> Vec<Blocker> {
        let mut blockers = Vec::new();
        let unreadable = self.failed_sources();
        if !unreadable.is_empty() {
            blockers.push(Blocker::UnreadableFiles(unreadable));
        }
        if !self.unresolved_accounts.is_empty() {
            blockers.push(Blocker::UnresolvedAccounts(
                self.unresolved_accounts.clone(),
            ));
        }
        if !self.unresolved_commodities.is_empty() {
            blockers.push(Blocker::UnresolvedCommodities(
                self.unresolved_commodities.clone(),
            ));
        }
        let other: Vec<(SkipCause, usize)> = self
            .charged_by_cause
            .iter()
            .filter(|(cause, charged)| {
                *charged > 0
                    && !matches!(
                        cause,
                        SkipCause::UnresolvedAccount | SkipCause::UnresolvedCommodity
                    )
            })
            .copied()
            .collect();
        if !other.is_empty() {
            blockers.push(Blocker::OtherSkips(other));
        }
        blockers
    }

    /// Returns each source that failed, as `(source, reason)`, in read order.
    #[must_use = "returns the failed sources with the reason for each"]
    #[inline]
    pub fn failed_sources(&self) -> Vec<(String, String)> {
        failed_sources(&self.sources)
    }

    /// Returns the references of every leg in the source that the ledger
    /// already holds a posting for.
    #[must_use = "returns the references the source accounts for"]
    #[inline]
    pub fn stored_references(&self) -> HashSet<SourceRefId> {
        self.rows
            .iter()
            .flat_map(|row| &row.legs)
            .filter_map(|leg| leg.stored.clone())
            .collect()
    }

    /// Returns `true` when the run would skip nothing: [`Self::blockers`] is
    /// empty.
    #[must_use = "returns whether the run would skip nothing"]
    #[inline]
    pub fn is_clean(&self) -> bool {
        self.blockers().is_empty()
    }

    /// Returns the diagnostics no row claims, in encounter order: those of
    /// account declarations, and any whose location names no row.
    #[must_use = "returns the diagnostics that no row claims"]
    #[inline]
    pub fn unmatched_diagnostics(&self) -> Vec<&Diagnostic> {
        let mut claimed: HashMap<&Diagnostic, usize> = HashMap::new();
        for diagnostic in self.rows.iter().flat_map(|row| &row.diagnostics) {
            let count = claimed.entry(diagnostic).or_insert(0);
            *count = count.saturating_add(1);
        }
        self.diagnostics
            .iter()
            .filter(|diagnostic| match claimed.get_mut(diagnostic) {
                Some(count) if *count > 0 => {
                    *count = count.saturating_sub(1);
                    false
                }
                _ => true,
            })
            .collect()
    }
}

/// Returns each failed source in `sources` as `(source, reason)`, in order.
///
/// # Arguments
///
/// * `sources` - A run's source outcomes.
fn failed_sources(sources: &[SourceOutcome]) -> Vec<(String, String)> {
    sources
        .iter()
        .filter_map(|outcome| {
            outcome
                .failure()
                .map(|reason| (outcome.source.display.clone(), reason.to_owned()))
        })
        .collect()
}

/// One leg or row the run could not persist, and why.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Diagnostic {
    /// Where the document says this came from, as `location_of` renders it.
    pub location: String,
    /// Why it was skipped.
    pub cause: SkipCause,
    /// Human-readable detail: the offending path, code, or conflict.
    pub detail: String,
}

/// One document transaction, and what the run decides for it and for each of
/// its legs.
///
/// [`ImportPlan::rows`] holds one per raw transaction, in document order. The
/// decision is the one `Writer::write_row` reaches for every sink, so a
/// plan's fates are the fates a committed run meets, absent a write failure.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedRow {
    /// Where the document says the row came from, as `location_of` renders it.
    pub location: String,
    /// The row's date, as the document states it.
    pub date: jiff::civil::Date,
    /// The row's description, as the document states it.
    pub description: String,
    /// What the run does with the row.
    pub fate: RowFate,
    /// One entry per leg the document states, in document order.
    pub legs: Vec<PlannedLeg>,
    /// The diagnostics raised against this row by resolution or by the write
    /// decision, plus a malformed-tag diagnostic whose location is this
    /// row's. A tag spelling is diagnosed once per run, so only the first row
    /// naming it carries the diagnostic.
    pub diagnostics: Vec<Diagnostic>,
    /// The first balance drift that names this row, if any.
    pub drift: Option<BalanceDrift>,
}

/// What a run does with one document transaction.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowFate {
    /// Creates a transaction from the legs that resolved.
    Create,
    /// Books at least one new leg onto a transaction an earlier run created.
    Attach {
        /// The transaction the row's stored legs belong to.
        owner: TransactionId,
    },
    /// Books nothing: every leg that resolved is already stored.
    AlreadyImported {
        /// The transaction holding the row's legs.
        owner: TransactionId,
    },
    /// Books nothing: the row's stored legs belong to several transactions.
    Conflict {
        /// The transactions claiming the row's legs, in leg order.
        owners: Vec<TransactionId>,
    },
    /// Books nothing, for this cause. A row whose every leg was dropped during
    /// resolution carries the first dropped leg's cause. A row stating no legs
    /// carries [`SkipCause::UndeterminedResidual`], though the importer
    /// boundary already refuses such a row.
    Skipped(SkipCause),
    /// Books nothing: the user deleted the transaction an earlier run built
    /// from this row, keeping its provenance.
    Rejected {
        /// The deleted transaction, which releases the row.
        deleted: TransactionId,
    },
}

/// One leg of a [`PlannedRow`].
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedLeg {
    /// The account path as the document states it.
    pub account: String,
    /// The amount as the document states it; `None` for an elided leg.
    pub amount: Option<Amount>,
    /// What the run does with the leg.
    pub fate: LegFate,
    /// The reference an earlier run stored for this leg, while its posting
    /// still exists.
    pub stored: Option<SourceRefId>,
    /// The tombstone holding the leg's slot, when the user deleted this leg
    /// from a transaction that still exists. Releasing it lets the next
    /// import reattach the leg.
    pub tombstone: Option<SourceRefId>,
}

/// What a run does with one leg.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegFate {
    /// Booked by this run: inserted, or adopted from a posting entered by
    /// hand, as [`ImportPlan::attached_postings`] counts it.
    New,
    /// An earlier run already stored it.
    Stored,
    /// Not booked, for this cause.
    Skipped(SkipCause),
    /// Not booked: the user deleted it, or its whole row. Counted in
    /// [`ImportPlan::skipped_rejected`], not [`ImportPlan::skipped_postings`].
    Rejected,
}

impl PlannedRow {
    /// Starts a row's report before the write decision.
    ///
    /// Legs that resolution dropped carry their cause. Every other leg is
    /// marked [`LegFate::New`] until [`Self::settle`] decides it. The row's
    /// fate is the one that stands when no leg reaches the write decision.
    ///
    /// # Arguments
    ///
    /// * `raw` - The document transaction.
    /// * `dropped` - Each leg resolution dropped, by its index in
    ///   `raw.postings`, with the cause.
    /// * `diagnostics` - The diagnostics resolution raised against this row.
    ///
    /// # Returns
    ///
    /// The seeded row.
    fn seed(
        raw: &RawTransaction,
        dropped: &[(usize, SkipCause)],
        diagnostics: Vec<Diagnostic>,
    ) -> Self {
        let legs = raw
            .postings
            .iter()
            .enumerate()
            .map(|(index, posting)| PlannedLeg {
                account: posting.account.clone(),
                amount: posting.amount.clone(),
                fate: dropped
                    .iter()
                    .find(|(at, _)| *at == index)
                    .map_or(LegFate::New, |&(_, cause)| LegFate::Skipped(cause)),
                stored: None,
                tombstone: None,
            })
            .collect();
        let fate = RowFate::Skipped(
            dropped
                .first()
                .map_or(SkipCause::UndeterminedResidual, |&(_, cause)| cause),
        );
        Self {
            location: location_of(raw).to_owned(),
            date: raw.date,
            description: raw.description.clone(),
            fate,
            legs,
            diagnostics,
            drift: None,
        }
    }

    /// Records the write decision: the row's fate and each resolved leg's.
    ///
    /// A stored leg stays stored, and a deleted leg rejected, whatever the
    /// row's fate. An unstored leg is booked when the row creates or
    /// attaches, and otherwise takes the row's cause.
    ///
    /// # Arguments
    ///
    /// * `legs` - The row's planned legs.
    /// * `slots` - What holds each leg's slot, index-aligned with `legs`.
    /// * `fate` - What the write decision did with the row.
    fn settle(&mut self, legs: &[LegPlan], slots: &[Option<StoredLeg>], fate: RowFate) {
        for (leg, slot) in legs.iter().zip(slots) {
            let holder = slot.as_ref().map(|stored| &stored.holder);
            let leg_fate = match (holder, &fate) {
                (Some(SlotHolder::Tombstone(_) | SlotHolder::Rejected(_)), _)
                | (None, RowFate::Rejected { .. }) => LegFate::Rejected,
                (Some(SlotHolder::Live(_)), _) | (None, RowFate::AlreadyImported { .. }) => {
                    LegFate::Stored
                }
                (None, RowFate::Create | RowFate::Attach { .. }) => LegFate::New,
                (None, RowFate::Conflict { .. }) => LegFate::Skipped(SkipCause::MultiOwnerConflict),
                (None, RowFate::Skipped(cause)) => LegFate::Skipped(*cause),
            };
            if let Some(planned) = self.legs.get_mut(leg.index) {
                planned.fate = leg_fate;
                planned.stored = slot
                    .as_ref()
                    .filter(|stored| matches!(stored.holder, SlotHolder::Live(_)))
                    .map(|stored| stored.reference.clone());
                planned.tombstone = slot
                    .as_ref()
                    .filter(|stored| matches!(stored.holder, SlotHolder::Tombstone(_)))
                    .map(|stored| stored.reference.clone());
            }
        }
        self.fate = fate;
    }

    /// Records that the user rejected the row: it and every leg it states,
    /// resolved or not, are skipped as rejected.
    ///
    /// # Arguments
    ///
    /// * `deleted` - The deleted transaction holding the row's slots.
    fn reject(&mut self, deleted: TransactionId) {
        for leg in &mut self.legs {
            leg.fate = LegFate::Rejected;
        }
        self.fate = RowFate::Rejected { deleted };
    }
}

/// Returns the diagnostics noted at or after `mark`, cloned.
///
/// # Arguments
///
/// * `diagnostics` - The run's diagnostics so far.
/// * `mark` - Their length before the step being attributed.
///
/// # Returns
///
/// The diagnostics that step added.
fn noted_since(diagnostics: &[Diagnostic], mark: usize) -> Vec<Diagnostic> {
    diagnostics
        .get(mark..)
        .map_or_else(Vec::new, <[Diagnostic]>::to_vec)
}

/// Gives each diagnostic to the first row at its location.
///
/// For the tag pre-pass, whose diagnostics carry the first naming row's
/// location but no row index.
///
/// # Arguments
///
/// * `rows` - The planned rows, in document order.
/// * `diagnostics` - Diagnostics to attribute by location.
fn attach_by_location(rows: &mut [PlannedRow], diagnostics: &[Diagnostic]) {
    for diagnostic in diagnostics {
        if let Some(row) = rows
            .iter_mut()
            .find(|row| row.location == diagnostic.location)
        {
            row.diagnostics.push(diagnostic.clone());
        }
    }
}

/// One leg whose account path resolved to an existing account.
#[derive(Debug, Clone)]
struct ResolvedLeg {
    /// The account the leg's path named.
    account_id: AccountId,
    /// The rendered account path this leg resolved through.
    account_path: String,
    /// The leg's amount as the document stated it; `None` for the elided residual.
    amount: Option<Amount>,
    /// The leg's price, commodity canonicalised.
    price: Option<Quote>,
    /// The leg's cost basis, commodity canonicalised.
    cost: Option<Cost>,
    /// The leg's dedup fingerprint, over the document's own values.
    fingerprint: String,
    /// The leg's metadata, with every account path the document stated bound.
    metadata: Metadata,
    /// The leg's tag paths, as the document stated them.
    tag_paths: Vec<String>,
    /// The first day of the leg's accrual spread, if the document states one.
    spread_from: Option<Date>,
    /// The last day of the leg's accrual spread, if the document states one.
    spread_until: Option<Date>,
    /// The leg's position in its raw transaction's posting list.
    index: usize,
}

/// A resolved leg together with the occurrence slot it claims for this run.
#[derive(Debug, Clone)]
struct LegPlan {
    /// The account the leg's path named.
    account_id: AccountId,
    /// The rendered account path this leg resolved through.
    account_path: String,
    /// The leg's amount as the document stated it; `None` for the elided residual.
    amount: Option<Amount>,
    /// The leg's price, commodity canonicalised.
    price: Option<Quote>,
    /// The leg's cost basis, commodity canonicalised.
    cost: Option<Cost>,
    /// The leg's dedup fingerprint, over the document's own values.
    fingerprint: String,
    /// The leg's metadata, with every account path the document stated bound.
    metadata: Metadata,
    /// The leg's tag paths, as the document stated them.
    tag_paths: Vec<String>,
    /// The first day of the leg's accrual spread, if the document states one.
    spread_from: Option<Date>,
    /// The last day of the leg's accrual spread, if the document states one.
    spread_until: Option<Date>,
    /// The occurrence slot this leg claims within `(account, fingerprint)`.
    occurrence: u32,
    /// The leg's position in its raw transaction's posting list.
    index: usize,
}

impl LegPlan {
    /// Builds the posting this leg persists as.
    ///
    /// # Arguments
    ///
    /// * `residual` - Amount to give an elided leg whose derived value would
    ///   otherwise be lost; `None` keeps the leg elided.
    /// * `tags` - Rendered-path → tag-ID map from the run's pre-pass. A path
    ///   absent from it failed to parse and was already warned about, so it is
    ///   dropped here rather than costing the leg.
    ///
    /// # Returns
    ///
    /// A freshly-identified [`Posting`] on this leg's account.
    fn posting(&self, residual: Option<&Amount>, tags: &HashMap<String, TagId>) -> Posting {
        Posting::builder()
            .id(PostingId::new())
            .account_id(self.account_id.clone())
            .maybe_amount(self.amount.clone().or_else(|| residual.cloned()))
            .maybe_price(self.price.clone())
            .maybe_cost(self.cost.clone())
            .metadata(self.metadata.clone())
            .tag_ids(resolve_tag_ids(&self.tag_paths, tags))
            .maybe_spread_from(self.spread_from)
            .maybe_spread_until(self.spread_until)
            .build()
    }
}

/// Maps stated tag paths onto the IDs the run's pre-pass created.
///
/// # Arguments
///
/// * `stated` - Tag paths as the document wrote them.
/// * `tags` - Rendered-path → tag-ID map from the pre-pass.
///
/// # Returns
///
/// The IDs of the paths that parsed, deduplicated, in first-seen order. A path
/// the map does not hold failed to parse and was warned about there.
fn resolve_tag_ids(stated: &[String], tags: &HashMap<String, TagId>) -> Vec<TagId> {
    let mut out: Vec<TagId> = Vec::new();
    for path in stated {
        if let Some(id) = tags.get(path)
            && !out.contains(id)
        {
            out.push(id.clone());
        }
    }
    out
}

/// Tag paths materialised for one run, with the paths that failed to parse.
struct Tags {
    /// Leaf tag ID for every path that parsed, keyed by its rendered form.
    ids: HashMap<String, TagId>,
    /// The rendered paths this run brought into existence, sorted.
    created: Vec<String>,
    /// The paths that failed to parse and were dropped.
    diagnostics: Vec<Diagnostic>,
}

/// The outcome of the resolution pass over every leg of every raw transaction.
struct Resolved {
    /// Resolved legs per raw transaction, index-aligned with the input slice.
    ///
    /// An entry is shorter than its raw transaction's posting list when some leg
    /// was skipped, and empty when the whole transaction was.
    rows: Vec<Vec<ResolvedLeg>>,
    /// What each raw transaction lost, index-aligned with [`Self::rows`].
    ///
    /// Held uncharged until the slot lookup says whether the row was
    /// rejected: a rejected row's lost legs count as rejected, not as a skip.
    skips: Vec<Vec<Skip>>,
    /// Per raw transaction, index-aligned with [`Self::rows`]: each leg this
    /// pass dropped, by its index in the posting list, with the cause.
    dropped: Vec<Vec<(usize, SkipCause)>>,
    /// Archived-account warnings, one per distinct account.
    warnings: Vec<Warning>,
}

/// Postings the resolution pass could not persist, with why.
struct Skip {
    /// Why they could not be persisted.
    cause: SkipCause,
    /// The offending path, code, or shape, for the diagnostic.
    detail: String,
    /// How many postings this costs: one per leg, or every posting of a row
    /// skipped whole.
    postings: usize,
    /// The name that resolved to nothing, for the run's worklists; `None` for
    /// every other cause.
    missing: Option<MissingName>,
}

/// A name in the document that resolved to nothing.
enum MissingName {
    /// An account path naming no account.
    Account(String),
    /// A commodity code naming no registered commodity.
    Commodity(String),
}

impl Skip {
    /// A skip costing one leg, naming nothing missing.
    ///
    /// # Arguments
    ///
    /// * `cause` - Why the leg could not be persisted.
    /// * `detail` - The offending path, code, or shape.
    ///
    /// # Returns
    ///
    /// The skip.
    fn leg(cause: SkipCause, detail: String) -> Self {
        Self {
            cause,
            detail,
            postings: 1_usize,
            missing: None,
        }
    }
}

/// A committed run that stopped before it finished.
///
/// Every row written before the stop stays written — each in its own
/// transaction, under the batch this names — so the run is undone with
/// `import discard`, not by a rollback. `batch_id` is `None` when the stop
/// came before the batch opened, in which case nothing was written.
#[non_exhaustive]
#[derive(Debug)]
pub struct Abort {
    /// The batch left open, when the run got that far.
    pub batch_id: Option<ImportBatchId>,
    /// What stopped the run. Boxed so the `Err` variant stays small.
    pub source: Box<crate::BcError>,
}

impl std::fmt::Display for Abort {
    #[inline]
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.source.fmt(f)
    }
}

impl std::error::Error for Abort {
    #[inline]
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.source.as_ref())
    }
}

/// Imports raw transactions, persisting every resolvable posting.
///
/// Each leg's account **path** is resolved to an id; a leg naming no existing
/// account is skipped and its path reported, so the user can create the account
/// and re-run — the next pass attaches the leg to the transaction this pass
/// created. Provenance is recorded per leg, which is what makes that possible.
///
/// A leg's **commodity code** is resolved the same way and for the same reason:
/// a code naming no registered commodity is skipped and reported, so the user
/// can register it and re-run. Resolution also canonicalises the code, so `btc`
/// and `BTC` become the one registered commodity rather than two.
///
/// A transaction is skipped whole when the document does not determine what it
/// would persist: two or more elided legs leave the residual ambiguous, or the
/// only leg that resolved is the elided one and the document fixes no single
/// amount for it. Every other failure costs one leg, not the row.
///
/// The stored legs are loaded once per run, before any write, so a leg cannot
/// attach to a transaction created earlier in the *same* batch — it defers to
/// the next run. That is what keeps dedup decisions consistent across the run.
///
/// # Arguments
///
/// * `transactions` - Transaction persistence service.
/// * `sources` - Source-reference persistence service.
/// * `accounts` - Account service, snapshotted once for path resolution.
/// * `commodities` - Commodity service, snapshotted once for code resolution.
/// * `tags` - Tag service, used to materialise every path the run names.
/// * `batches` - Import batch provenance service.
/// * `profile_id` - The driving profile, if the run is profile-driven.
/// * `importer` - Stable importer name, recorded on the batch.
/// * `declarations` - Account declarations in source order.
/// * `raws` - Parsed transactions in document order.
/// * `fill_metadata` - Whether to add the metadata keys that rows already
///   imported state and their transactions lack; see [`MetadataFill`].
///
/// # Returns
///
/// An [`ImportOutcome`] summarising what was written and what was skipped.
///
/// # Errors
///
/// Returns an [`Abort`] on query, insert, or batch-record failure. Rows
/// already written stay written, each under the batch the abort names, so
/// the caller can hand that id to `import discard`.
#[expect(
    clippy::too_many_arguments,
    reason = "one parameter per service the run reads or writes; bundling them \
              into a struct would only move the same list one level out"
)]
#[inline]
pub async fn execute_import(
    transactions: &crate::TransactionService,
    sources: &crate::SourceService,
    accounts: &crate::AccountService,
    commodities: &crate::CommodityService,
    tags: &crate::TagService,
    batches: &crate::ImportBatchService,
    profile_id: Option<&bc_models::ProfileId>,
    importer: &str,
    declarations: &[Declaration],
    raws: &[RawTransaction],
    fill_metadata: bool,
) -> Result<ImportOutcome, Abort> {
    let mut sink = Commit {
        transactions,
        sources,
        batches,
        batch_id: None,
        movement: Movement::default(),
    };
    let run = match run_with(
        &mut sink,
        transactions,
        sources,
        accounts,
        commodities,
        tags,
        batches,
        profile_id,
        importer,
        declarations,
        raws,
        fill_metadata,
    )
    .await
    {
        Ok(run) => run,
        Err(source) => {
            return Err(Abort {
                batch_id: sink.batch_id.take(),
                source: Box::new(source),
            });
        }
    };

    let batch_id = run.batch_id.ok_or_else(|| Abort {
        batch_id: None,
        source: Box::new(crate::BcError::BadData(
            "the commit sink opened no batch".to_owned(),
        )),
    })?;

    Ok(ImportOutcome {
        batch_id,
        new_transactions: run.counts.new_transactions,
        attached_postings: run.counts.attached_postings,
        skipped_postings: run.counts.skipped(),
        unresolved_account_postings: run.counts.unresolved_account_postings,
        unresolved_commodity_postings: run.counts.unresolved_commodity_postings,
        other_skipped_postings: run.counts.other_skipped_postings,
        skipped_rejected: run.counts.skipped_rejected,
        unresolved_accounts: run.unresolved_accounts,
        unresolved_commodities: run.unresolved_commodities,
        created_tags: run.created_tags,
        created_accounts: run.created_accounts,
        declared: run.declared,
        charged_by_cause: run.counts.charged_by_cause.into_iter().collect(),
        diagnostics: run.counts.diagnostics,
        warnings: run.counts.warnings,
        balance_checks: run.balance_checks,
        metadata_fill: run.metadata_fill,
        sources: Vec::new(),
    })
}

/// Reports what [`execute_import`] would do, without writing anything.
///
/// This is not a separate resolution pass: it is the same run, with the
/// terminal writes diverted into a sink that only tallies. Every branch —
/// account and commodity resolution, occurrence allocation, owner matching,
/// corroboration, residual materialisation — is the code a real run takes, so a
/// plan cannot disagree with the run it predicts. What makes that safe is that
/// the stored legs are read once before any write, so no leg decision observes
/// a write the run made. Each declaration decision reads the run's own view of
/// the accounts, which both sinks update alike.
///
/// Tag paths are resolved rather than created, so a plan leaves the tag tree
/// untouched and reports the paths a real run would bring into existence.
/// Account declarations are decided the same way: a would-be account enters
/// the run's account snapshot under a fresh id, so legs into it resolve as
/// they will in the real run.
///
/// # Limits
///
/// A plan predicts decisions, not writes. A real run whose insert fails charges
/// those legs to [`ImportOutcome::other_skipped_postings`] under
/// [`SkipCause::RowLocalFailure`]; no plan predicts that, the sink being the one
/// step it does not perform. The report describes what the run would do absent a
/// write failure. See [`ImportPlan`] for the row-local failures a plan *does*
/// report, which arise above the sink and so are shared with a real run.
///
/// # Arguments
///
/// * `transactions` - Transaction service, read for the pool the run shares.
/// * `sources` - Source-reference service, snapshotted for the stored legs.
/// * `accounts` - Account service, snapshotted once for path resolution.
/// * `commodities` - Commodity service, snapshotted once for code resolution.
/// * `tags` - Tag service, used to resolve every path the run names.
/// * `batches` - Import batch provenance service; a plan opens no batch.
/// * `profile_id` - The driving profile, if the run is profile-driven.
/// * `importer` - Stable importer name a real run would record on its batch.
/// * `declarations` - Account declarations in source order.
/// * `raws` - Parsed transactions in document order.
/// * `fill_metadata` - Whether the run would fill metadata, as for
///   [`execute_import`].
///
/// # Returns
///
/// An [`ImportPlan`] summarising what would be written and what would be
/// skipped.
///
/// # Errors
///
/// Returns [`crate::BcError`] on query failure.
#[expect(
    clippy::too_many_arguments,
    reason = "the same parameter list as `execute_import`, which it must mirror \
              exactly for a caller to swap one for the other"
)]
#[inline]
pub async fn plan_import(
    transactions: &crate::TransactionService,
    sources: &crate::SourceService,
    accounts: &crate::AccountService,
    commodities: &crate::CommodityService,
    tags: &crate::TagService,
    batches: &crate::ImportBatchService,
    profile_id: Option<&bc_models::ProfileId>,
    importer: &str,
    declarations: &[Declaration],
    raws: &[RawTransaction],
    fill_metadata: bool,
) -> BcResult<ImportPlan> {
    let mut sink = Plan::default();
    let run = run_with(
        &mut sink,
        transactions,
        sources,
        accounts,
        commodities,
        tags,
        batches,
        profile_id,
        importer,
        declarations,
        raws,
        fill_metadata,
    )
    .await?;

    Ok(ImportPlan {
        new_transactions: run.counts.new_transactions,
        attached_postings: run.counts.attached_postings,
        skipped_postings: run.counts.skipped(),
        unresolved_account_postings: run.counts.unresolved_account_postings,
        unresolved_commodity_postings: run.counts.unresolved_commodity_postings,
        other_skipped_postings: run.counts.other_skipped_postings,
        skipped_rejected: run.counts.skipped_rejected,
        unresolved_accounts: run.unresolved_accounts,
        unresolved_commodities: run.unresolved_commodities,
        would_create_tags: run.created_tags,
        would_create_accounts: run.created_accounts,
        declared: run.declared,
        account_totals: sink.movement().totals().into_iter().collect(),
        charged_by_cause: run.counts.charged_by_cause.into_iter().collect(),
        diagnostics: run.counts.diagnostics,
        warnings: run.counts.warnings,
        balance_checks: run.balance_checks,
        rows: run.rows,
        metadata_fill: run.metadata_fill,
        sources: Vec::new(),
    })
}

/// What one import run produced, whatever sink it wrote through.
struct Run {
    /// The batch the sink opened, if it opened one at all.
    batch_id: Option<ImportBatchId>,
    /// The run's totals and the diagnostics behind them.
    counts: Counts,
    /// Tag paths the sink brought into existence, sorted.
    created_tags: Vec<String>,
    /// Account paths the sink's declarations brought into existence, sorted.
    created_accounts: Vec<String>,
    /// Opens and closes the sink's declarations applied, in application order.
    declared: Vec<DeclaredAccount>,
    /// Distinct account paths naming no account, sorted.
    unresolved_accounts: Vec<String>,
    /// Distinct codes naming no registered commodity, sorted.
    unresolved_commodities: Vec<String>,
    /// One report per document transaction, in document order.
    rows: Vec<PlannedRow>,
    /// One check per balance series, sorted by key.
    balance_checks: Vec<BalanceCheck>,
    /// What the run did with metadata on rows already imported, when asked.
    metadata_fill: Option<MetadataFill>,
}

/// Runs the whole import pipeline, sending every write to `sink`.
///
/// Every decision — resolution, occurrence allocation, owner matching,
/// corroboration, residual materialisation — happens here and is therefore
/// shared by every sink. The stored legs are loaded once, before the first
/// write, so no leg decision observes a write this run made. Declarations go
/// through [`Sink::apply_declarations`], and each sink updates the run's
/// account view alike. Together these let a sink that writes nothing walk
/// identical branches.
///
/// # Arguments
///
/// * `sink` - Where this run's writes go.
/// * `transactions` - Transaction persistence service.
/// * `sources` - Source-reference persistence service.
/// * `accounts` - Account service, snapshotted once for path resolution.
/// * `commodities` - Commodity service, snapshotted once for code resolution.
/// * `tags` - Tag service, passed to the sink's tag pre-pass.
/// * `batches` - Import batch provenance service, passed to the sink.
/// * `profile_id` - The driving profile, if the run is profile-driven.
/// * `importer` - Stable importer name, recorded on the batch.
/// * `declarations` - Account declarations in source order.
/// * `raws` - Parsed transactions in document order.
/// * `fill_metadata` - Whether to fill metadata on rows already imported.
///
/// # Returns
///
/// The batch the sink opened, the run's totals and diagnostics, and the
/// resolution worklists.
///
/// # Errors
///
/// Returns [`crate::BcError`] on query, insert, or batch-record failure.
#[expect(
    clippy::too_many_arguments,
    reason = "one parameter per service the run reads or writes; bundling them \
              into a struct would only move the same list one level out"
)]
async fn run_with<S>(
    sink: &mut S,
    transactions: &crate::TransactionService,
    sources: &crate::SourceService,
    accounts: &crate::AccountService,
    commodities: &crate::CommodityService,
    tags: &crate::TagService,
    batches: &crate::ImportBatchService,
    profile_id: Option<&bc_models::ProfileId>,
    importer: &str,
    declarations: &[Declaration],
    raws: &[RawTransaction],
    fill_metadata: bool,
) -> BcResult<Run>
where
    S: Sink,
{
    let mut resolver = crate::AccountResolver::load(accounts).await?;
    let registry = commodities.list_all().await?;
    let commodity_resolver = CommodityResolver::from_commodities(&registry);
    let batch_id = sink.open_batch(batches, profile_id, importer).await?;

    // Declarations apply before any leg resolves, so a leg into an account
    // opened in this document resolves, and `check_postings` sees the declared
    // dates.
    let declared = sink
        .apply_declarations(
            accounts,
            &commodity_resolver,
            &registry,
            &mut resolver,
            declarations,
        )
        .await?;

    let tag_pass = sink.ensure_tags(tags, batches, raws).await?;

    let pass = resolve_legs(&resolver, &commodity_resolver, raws);
    // The stored ledger is read before any write, like the stored legs.
    let series = prepare_series(
        transactions.pool(),
        &resolver,
        &commodity_resolver,
        &declared.created,
        raws,
    )
    .await;
    let planned = allocate_occurrences(pass.rows);
    // One query per touched account for the whole run, not per row.
    let mut writer = Writer {
        transactions,
        sources,
        commodities: &commodity_resolver,
        accounts: &resolver,
        existing: sources.existing_legs(&touched_accounts(&planned)).await?,
        tags: tag_pass.ids,
        filler: fill_metadata.then(|| Filler::new(raws, &planned)),
        sink: &mut *sink,
    };

    let mut counts = Counts::default();
    let mut missing = Missing::new(
        declared.unresolved_accounts,
        declared.unresolved_commodities,
    );
    let mut resolution_diagnostics: Vec<Vec<Diagnostic>> = Vec::with_capacity(raws.len());
    for ((raw, legs), skips) in raws.iter().zip(&planned).zip(pass.skips) {
        // `write_row` skips a rejected row whole, so the legs that did not
        // resolve go with it: they block nothing, and creating their accounts
        // would bring nothing back.
        if writer.is_rejected(legs) {
            counts.skipped_rejected = skips.iter().fold(counts.skipped_rejected, |total, skip| {
                total.saturating_add(skip.postings)
            });
            resolution_diagnostics.push(Vec::new());
            continue;
        }
        let mark = counts.diagnostics.len();
        for skip in skips {
            missing.charge(raw, skip, &mut counts);
        }
        resolution_diagnostics.push(noted_since(&counts.diagnostics, mark));
    }
    // Declarations ran first, then the tag pre-pass, so their diagnostics and
    // warnings precede the resolution pass's.
    let mut diagnostics = declared.diagnostics;
    diagnostics.extend(tag_pass.diagnostics.iter().cloned());
    diagnostics.append(&mut counts.diagnostics);
    counts.diagnostics = diagnostics;
    counts.push_warnings(declared.warnings);
    counts.warnings.extend(pass.warnings);

    let mut reports: Vec<PlannedRow> = Vec::with_capacity(raws.len());
    for (((raw, legs), dropped), noted) in raws
        .iter()
        .zip(&planned)
        .zip(&pass.dropped)
        .zip(resolution_diagnostics)
    {
        let mut row = PlannedRow::seed(raw, dropped, noted);
        let mark = counts.diagnostics.len();
        writer.write_row(raw, legs, &mut counts, &mut row).await?;
        row.diagnostics
            .extend(noted_since(&counts.diagnostics, mark));
        reports.push(row);
    }
    let metadata_fill = writer.filler.map(|filler| filler.tally.into());
    attach_by_location(&mut reports, &tag_pass.diagnostics);

    // Drift findings follow every row-level warning and are never deduped.
    let (drift, balance_checks) = drift_checks(
        &series,
        raws,
        &mut reports,
        sink.movement(),
        &commodity_resolver,
    );
    counts.warnings.extend(drift);

    sink.close_batch(batches, &counts).await?;

    Ok(Run {
        batch_id,
        counts,
        created_tags: tag_pass.created,
        created_accounts: declared.created,
        declared: declared.applied,
        unresolved_accounts: missing.accounts.into_iter().collect(),
        unresolved_commodities: missing.commodities.into_iter().collect(),
        rows: reports,
        balance_checks,
        metadata_fill,
    })
}

/// The run's worklists of names that resolved to nothing, built from the rows
/// that were not rejected.
struct Missing {
    /// Distinct account paths naming no account.
    accounts: BTreeSet<String>,
    /// Distinct codes naming no registered commodity.
    commodities: BTreeSet<String>,
    /// Account paths already logged, so a file naming one missing account in
    /// every row logs one line.
    warned_accounts: BTreeSet<String>,
    /// Codes already logged, likewise.
    warned_commodities: BTreeSet<String>,
}

impl Missing {
    /// Starts the worklists from the names the declarations lacked.
    ///
    /// # Arguments
    ///
    /// * `accounts` - Account paths naming no account.
    /// * `commodities` - Codes naming no registered commodity.
    ///
    /// # Returns
    ///
    /// The worklists, with nothing logged yet.
    fn new(accounts: BTreeSet<String>, commodities: BTreeSet<String>) -> Self {
        Self {
            accounts,
            commodities,
            warned_accounts: BTreeSet::new(),
            warned_commodities: BTreeSet::new(),
        }
    }

    /// Charges one skip to the run and adds the name it lacked, if any, to the
    /// matching worklist.
    ///
    /// # Arguments
    ///
    /// * `raw` - The transaction the skip came from, for its location.
    /// * `skip` - What was lost.
    /// * `counts` - Run totals to charge.
    fn charge(&mut self, raw: &RawTransaction, skip: Skip, counts: &mut Counts) {
        match skip.missing {
            Some(MissingName::Account(path)) => {
                if self.warned_accounts.insert(path.clone()) {
                    tracing::warn!(
                        location = location_of(raw),
                        account = path.as_str(),
                        detail = skip.detail.as_str(),
                        "account path names no existing account; create it and re-run \
                         to attach the legs skipped now"
                    );
                }
                self.accounts.insert(path);
            }
            Some(MissingName::Commodity(code)) => {
                if self.warned_commodities.insert(code.clone()) {
                    tracing::warn!(
                        location = location_of(raw),
                        commodity = code.as_str(),
                        "commodity code names no registered commodity; register it and \
                         re-run to attach the legs skipped now"
                    );
                }
                self.commodities.insert(code);
            }
            None => {}
        }
        counts.note(location_of(raw), skip.cause, skip.detail);
        counts.charge(skip.cause, skip.postings);
    }
}

/// Step 1 and 2: resolves every leg's account path, dropping the legs — or the
/// whole transaction — that cannot be persisted this run.
///
/// # Arguments
///
/// * `resolver` - The account-tree snapshot to resolve paths against.
/// * `commodities` - The registry snapshot to resolve commodity codes against.
/// * `raws` - Parsed transactions in document order.
///
/// # Returns
///
/// The resolved legs per transaction, what each transaction lost and which of
/// its legs, and the archived-account warnings.
fn resolve_legs(
    resolver: &AccountResolver,
    commodities: &CommodityResolver,
    raws: &[RawTransaction],
) -> Resolved {
    let mut out = Resolved {
        rows: Vec::with_capacity(raws.len()),
        skips: Vec::with_capacity(raws.len()),
        dropped: Vec::with_capacity(raws.len()),
        warnings: Vec::new(),
    };
    // Warn-once guard only: which archived accounts have already been reported.
    // Unlike an unresolved account this is not part of the outcome — importing
    // into an archived account succeeds.
    let mut archived: BTreeSet<String> = BTreeSet::new();

    for raw in raws {
        if has_ambiguous_residual(raw) {
            tracing::warn!(
                location = location_of(raw),
                postings = raw.postings.len(),
                "two or more elided legs leave the residual ambiguous; skipping the transaction"
            );
            out.skips.push(vec![Skip {
                cause: SkipCause::AmbiguousResidual,
                detail: format!("{} legs, two or more elided", raw.postings.len()),
                postings: raw.postings.len(),
                missing: None,
            }]);
            out.rows.push(Vec::new());
            out.dropped.push(
                (0..raw.postings.len())
                    .map(|index| (index, SkipCause::AmbiguousResidual))
                    .collect(),
            );
            continue;
        }

        let mut legs = Vec::with_capacity(raw.postings.len());
        let mut skips = Vec::new();
        let mut dropped = Vec::new();
        for (index, posting) in raw.postings.iter().enumerate() {
            let mut guards = ResolveGuards {
                archived_seen: &mut archived,
                warnings: &mut out.warnings,
            };
            match resolve_leg(resolver, commodities, raw, posting, index, &mut guards) {
                Ok(leg) => legs.push(leg),
                Err(skip) => {
                    dropped.push((index, skip.cause));
                    skips.push(skip);
                }
            }
        }
        out.rows.push(legs);
        out.skips.push(skips);
        out.dropped.push(dropped);
    }

    out
}

/// Parses every distinct tag path the document names, in encounter order.
///
/// A path that will not parse warns once and is dropped. It costs the tag, never
/// the leg: tags are decoration, the amount is the value.
///
/// # Arguments
///
/// * `raws` - Parsed transactions in document order.
///
/// # Returns
///
/// The paths that parsed, and a diagnostic per distinct spelling that did not.
fn parse_tag_paths(raws: &[RawTransaction]) -> (Vec<TagPath>, Vec<Diagnostic>) {
    let mut parsed: Vec<TagPath> = Vec::new();
    let mut diagnostics: Vec<Diagnostic> = Vec::new();
    // Also the warn-once guard: a spelling reaches the `Err` arm only the first
    // time `insert` returns `true` for it, since every later occurrence hits the
    // `continue` above.
    let mut seen: BTreeSet<String> = BTreeSet::new();

    for raw in raws {
        let leg_tags = raw.postings.iter().flat_map(|posting| posting.tags.iter());
        for stated in raw.tags.iter().chain(leg_tags) {
            if !seen.insert(stated.clone()) {
                continue;
            }
            match stated.parse::<TagPath>() {
                Ok(path) => parsed.push(path),
                Err(error) => {
                    tracing::warn!(
                        location = location_of(raw),
                        tag = stated.as_str(),
                        %error,
                        "malformed tag path; dropping the tag and keeping the leg"
                    );
                    diagnostics.push(Diagnostic {
                        location: location_of(raw).to_owned(),
                        cause: SkipCause::MalformedTag,
                        detail: stated.clone(),
                    });
                }
            }
        }
    }

    (parsed, diagnostics)
}

/// Step 2: reports whether `raw` leaves its residual ambiguous.
///
/// Two or more elided legs cannot both absorb the residual, so the transaction
/// is unrepresentable rather than merely unbalanced.
///
/// # Arguments
///
/// * `raw` - The transaction to inspect.
///
/// # Returns
///
/// `true` if two or more legs elide their amount.
fn has_ambiguous_residual(raw: &RawTransaction) -> bool {
    raw.postings
        .iter()
        .filter(|posting| posting.amount.is_none())
        .count()
        >= 2_usize
}

/// The warn-once guard and warnings accumulator [`resolve_leg`] updates,
/// grouped into one value so the function keeps a reasonable arity.
struct ResolveGuards<'a> {
    /// Warn-once guard for archived accounts already reported.
    archived_seen: &'a mut BTreeSet<String>,
    /// Run-level warnings accumulator; gains one
    /// [`Warning::PostingIntoArchivedAccount`] the first time a distinct
    /// archived account is named, and one [`Warning::InvertedSpread`] per leg
    /// whose spread ends before it starts.
    warnings: &'a mut Vec<Warning>,
}

/// Resolves one leg, reporting the diagnostics a skipped leg warrants.
///
/// # Arguments
///
/// * `resolver` - The account-tree snapshot to resolve against.
/// * `commodities` - The registry snapshot to resolve commodity codes against.
/// * `raw` - The transaction the leg belongs to, for diagnostics.
/// * `posting` - The leg to resolve.
/// * `index` - The leg's position in `raw.postings`.
/// * `guards` - The warn-once guards and warnings accumulator to update.
///
/// # Returns
///
/// The [`ResolvedLeg`], or the [`Skip`] that stopped it being persisted this
/// run.
fn resolve_leg(
    resolver: &AccountResolver,
    commodities: &CommodityResolver,
    raw: &RawTransaction,
    posting: &RawPosting,
    index: usize,
    guards: &mut ResolveGuards<'_>,
) -> Result<ResolvedLeg, Skip> {
    let path = match AccountPath::parse(&posting.account) {
        Ok(parsed) => parsed,
        Err(error) => {
            tracing::warn!(
                location = location_of(raw),
                account = posting.account.as_str(),
                %error,
                "malformed account path; skipping this leg"
            );
            return Err(Skip::leg(SkipCause::MalformedPath, posting.account.clone()));
        }
    };
    let rendered = path.to_string();

    let account_id = match resolver.resolve(&path) {
        Resolution::Resolved { id, archived } => {
            // Warn once per distinct account, for the same reason the unresolved
            // path below does: one archived account named by every row of a file
            // should log one line, not one per row.
            if archived && guards.archived_seen.insert(rendered.clone()) {
                tracing::warn!(
                    location = location_of(raw),
                    account = %path,
                    "importing into an archived account"
                );
                guards.warnings.push(Warning::PostingIntoArchivedAccount {
                    account_id: id.clone(),
                    account_path: rendered.clone(),
                });
            }
            id
        }
        Resolution::Missing {
            resolved_prefix,
            missing_segment,
        } => {
            return Err(Skip {
                cause: SkipCause::UnresolvedAccount,
                detail: format!(
                    "{rendered} (resolved as far as '{resolved_prefix}', missing \
                     '{missing_segment}')"
                ),
                postings: 1_usize,
                missing: Some(MissingName::Account(rendered)),
            });
        }
    };

    let amount = match canonicalise(commodities, posting.amount.as_ref()) {
        Canonical::Resolved(amount) => amount,
        Canonical::Unregistered(code) => {
            return Err(Skip {
                cause: SkipCause::UnresolvedCommodity,
                detail: code.clone(),
                postings: 1_usize,
                missing: Some(MissingName::Commodity(code)),
            });
        }
        Canonical::Blank => {
            tracing::warn!(
                location = location_of(raw),
                "posting has a blank commodity code; skipping this leg"
            );
            return Err(Skip::leg(SkipCause::BlankCommodity, String::new()));
        }
    };

    // A balance is corroboration, not the posting itself: an unresolved
    // commodity on it costs the balance, not the leg. The balance feeds the
    // drift check, which reports such a series unchecked.
    if let Canonical::Unregistered(code) = canonicalise(commodities, posting.balance.as_ref()) {
        tracing::warn!(
            location = location_of(raw),
            commodity = code.as_str(),
            "reported balance names an unregistered commodity; dropping the balance"
        );
    }

    let price = canonicalise_quote(commodities, "price", posting.price.as_ref(), raw);
    let cost = canonicalise_cost(commodities, posting.cost.as_ref(), raw);

    let (spread_from, spread_until) = spread_of(raw, posting, &account_id, &rendered, guards);

    Ok(ResolvedLeg {
        // Fingerprinted over the *canonical* code, so a file stating `btc` and a
        // later one stating `BTC` produce one fingerprint, not two, and the
        // second re-import dedups rather than duplicating the posting.
        fingerprint: SourceRef::compute_fingerprint(
            raw.date,
            &raw.description,
            amount.as_ref(),
            raw.reference.as_deref(),
        ),
        account_id,
        account_path: rendered,
        amount,
        price,
        cost,
        metadata: resolve_metadata(resolver, location_of(raw), &posting.metadata),
        tag_paths: posting.tags.clone(),
        spread_from,
        spread_until,
        index,
    })
}

/// Reads a leg's spread, warning when it ends before it starts.
///
/// The spread is kept as stated either way: warn, don't block.
///
/// # Arguments
///
/// * `raw` - The transaction the leg belongs to, for the diagnostic.
/// * `posting` - The leg.
/// * `account_id` - The leg's resolved account.
/// * `path` - The account's rendered path, for display.
/// * `guards` - The warnings accumulator to update.
///
/// # Returns
///
/// The spread's first and last days, each when stated.
fn spread_of(
    raw: &RawTransaction,
    posting: &RawPosting,
    account_id: &AccountId,
    path: &str,
    guards: &mut ResolveGuards<'_>,
) -> (Option<Date>, Option<Date>) {
    let spread_from = posting.native.as_ref().and_then(|n| n.spread_from);
    let spread_until = posting.native.as_ref().and_then(|n| n.spread_until);
    if let (Some(from), Some(until)) = (spread_from, spread_until)
        && until < from
    {
        tracing::warn!(
            location = location_of(raw),
            account = path,
            %from,
            %until,
            "spread ends before it starts; storing it as stated"
        );
        guards.warnings.push(Warning::InvertedSpread {
            account_id: account_id.clone(),
            account_path: path.to_owned(),
            spread_from: from,
            spread_until: until,
        });
    }
    (spread_from, spread_until)
}

/// The outcome of canonicalising one optional amount's commodity code.
enum Canonical {
    /// Resolved — `None` when the amount was elided to begin with.
    Resolved(Option<Amount>),
    /// The code named no registered commodity.
    Unregistered(String),
    /// The code was empty.
    Blank,
}

/// Rewrites an amount's commodity code to its registered spelling.
///
/// # Arguments
///
/// * `commodities` - The registry snapshot to resolve against.
/// * `amount` - The amount to canonicalise; `None` for an elided leg.
///
/// # Returns
///
/// The canonicalised amount, or why it could not be resolved.
fn canonicalise(commodities: &CommodityResolver, amount: Option<&Amount>) -> Canonical {
    let Some(stated) = amount else {
        return Canonical::Resolved(None);
    };
    let trimmed = stated.commodity().as_str().trim();
    if trimmed.is_empty() {
        return Canonical::Blank;
    }
    match commodities.resolve(&CommodityCode::new(trimmed)) {
        Some(code) => {
            Canonical::Resolved(Some(Amount::new(stated.value(), CommodityCode::new(code))))
        }
        None => Canonical::Unregistered(trimmed.to_owned()),
    }
}

/// Rewrites a quote's commodity code to its registered spelling.
///
/// An unregistered code costs the quote, not the leg: the leg persists
/// unpriced (so it weighs as its amount) and the diagnostic names the line.
///
/// # Arguments
///
/// * `commodities` - The registry snapshot to resolve against.
/// * `what` - `"price"` or `"cost"`, for the diagnostic.
/// * `quote` - The quote to canonicalise; `None` when the source stated none.
/// * `raw` - The transaction the quote belongs to, for the diagnostic.
///
/// # Returns
///
/// The canonicalised quote, or `None` when there was none or its commodity
/// could not be resolved.
fn canonicalise_quote(
    commodities: &CommodityResolver,
    what: &str,
    quote: Option<&Quote>,
    raw: &RawTransaction,
) -> Option<Quote> {
    let stated = quote?;
    match canonicalise(commodities, Some(stated.amount())) {
        Canonical::Resolved(Some(amount)) => Some(match *stated {
            Quote::PerUnit(_) => Quote::PerUnit(amount),
            Quote::Total(_) => Quote::Total(amount),
        }),
        // `stated.amount()` is always `Some`, so the elided case cannot occur.
        Canonical::Resolved(None) => None,
        Canonical::Unregistered(code) => {
            tracing::warn!(
                location = location_of(raw),
                commodity = code.as_str(),
                "{what} names an unregistered commodity; dropping the {what}"
            );
            None
        }
        Canonical::Blank => {
            tracing::warn!(
                location = location_of(raw),
                "{what} has a blank commodity code; dropping the {what}"
            );
            None
        }
    }
}

/// Rewrites a cost's basis commodity to its registered spelling, keeping the
/// lot date and label.
///
/// # Arguments
///
/// * `commodities` - The registry snapshot to resolve against.
/// * `cost` - The cost to canonicalise; `None` when the source stated none.
/// * `raw` - The transaction the cost belongs to, for the diagnostic.
///
/// # Returns
///
/// The canonicalised cost, or `None` when there was none or its basis
/// commodity could not be resolved (see [`canonicalise_quote`]).
fn canonicalise_cost(
    commodities: &CommodityResolver,
    cost: Option<&Cost>,
    raw: &RawTransaction,
) -> Option<Cost> {
    let stated = cost?;
    let basis = canonicalise_quote(commodities, "cost", Some(stated.basis()), raw)?;
    Some(
        Cost::builder()
            .basis(basis)
            .maybe_date(stated.date())
            .maybe_label(stated.label().map(str::to_owned))
            .build(),
    )
}

/// Step 3: claims an occurrence slot for every resolved leg.
///
/// Slots are allocated per `(account, fingerprint)` across **all** legs of the
/// run, not per transaction, so two genuinely identical legs on one account take
/// distinct slots. Allocation restarts at zero each run, which is what makes a
/// re-import land on the same slots it wrote last time and therefore dedup.
///
/// # Arguments
///
/// * `rows` - Resolved legs per transaction, in document order.
///
/// # Returns
///
/// The same rows with each leg's occurrence assigned.
fn allocate_occurrences(rows: Vec<Vec<ResolvedLeg>>) -> Vec<Vec<LegPlan>> {
    let mut claimed: HashMap<(String, String), u32> = HashMap::new();
    rows.into_iter()
        .map(|legs| {
            legs.into_iter()
                .map(|leg| {
                    let slot = claimed
                        .entry((leg.account_id.to_string(), leg.fingerprint.clone()))
                        .or_insert(0_u32);
                    let occurrence = *slot;
                    *slot = slot.saturating_add(1_u32);
                    LegPlan {
                        account_id: leg.account_id,
                        account_path: leg.account_path,
                        amount: leg.amount,
                        price: leg.price,
                        cost: leg.cost,
                        fingerprint: leg.fingerprint,
                        metadata: leg.metadata,
                        tag_paths: leg.tag_paths,
                        spread_from: leg.spread_from,
                        spread_until: leg.spread_until,
                        index: leg.index,
                        occurrence,
                    }
                })
                .collect()
        })
        .collect()
}

/// Returns every account named by a planned leg, without duplicates.
///
/// # Arguments
///
/// * `rows` - Planned legs per transaction.
///
/// # Returns
///
/// The distinct accounts, in first-seen order.
fn touched_accounts(rows: &[Vec<LegPlan>]) -> Vec<AccountId> {
    let mut seen: HashSet<AccountId> = HashSet::new();
    let mut accounts: Vec<AccountId> = Vec::new();
    for leg in rows.iter().flatten() {
        if seen.insert(leg.account_id.clone()) {
            accounts.push(leg.account_id.clone());
        }
    }
    accounts
}

/// A leg of the document, paired with whether it is already stored.
struct Candidate<'leg> {
    /// The planned leg.
    leg: &'leg LegPlan,
    /// Whether a stored reference already claims this leg's occurrence slot.
    stored: bool,
}

/// What corroborating a candidate transaction established.
struct Corroborated<'leg> {
    /// Legs whose posting the user already wrote by hand: adopt that posting by
    /// recording provenance against it, rather than inserting a second one.
    adoptions: Vec<(PostingId, &'leg LegPlan)>,
    /// Legs with no posting at all, which must be inserted.
    insertions: Vec<&'leg LegPlan>,
}

/// Step 5: explains every posting already on `existing` with a leg of the
/// document transaction, or reports that one cannot be explained.
///
/// This is what makes appending a leg to an existing transaction safe. Two
/// distinct document transactions can share an identical leg; if one of them was
/// only partially imported, occurrence ordinals alone could point at the wrong
/// transaction. Requiring the candidate to be fully explained by *this* document
/// transaction rules that out. Each posting consumes at most one leg, so one leg
/// cannot explain two postings.
///
/// A posting is explained one of two ways, and which one applies turns on
/// whether it carries provenance:
///
/// - **By its reference.** A posting an import wrote is explained when its
///   reference's `(account, fingerprint, occurrence)` matches a leg. Every
///   component comes from the reference, which records what the *document*
///   said, so an edit to the posting — a corrected amount, a recategorisation —
///   moves the posting but never its reference, and the document's remaining
///   legs can still arrive. Matching on the posting's current amount or account
///   instead would strand them permanently.
/// - **By adoption.** A posting with no provenance is one the user wrote, in all
///   likelihood the very leg an earlier pass could not resolve. It is explained
///   by an unstored leg on its account carrying the same amount, and that leg is
///   then *adopted*: provenance is recorded against the existing posting instead
///   of a duplicate being inserted.
///
/// A posting explained neither way belongs to some other document, and the
/// candidate is refused.
///
/// # Arguments
///
/// * `existing` - The candidate transaction already in the database.
/// * `legs` - Every leg of the document transaction, stored or not.
/// * `provenance` - Provenance of `existing`'s postings, keyed by posting id,
///   from [`crate::SourceService::provenance_by_posting`].
///
/// # Returns
///
/// The legs to adopt and to insert, or `None` when a posting is unexplained.
fn corroborate<'leg>(
    existing: &Transaction,
    legs: &[Candidate<'leg>],
    provenance: &HashMap<String, crate::PostingProvenance>,
) -> Option<Corroborated<'leg>> {
    let mut unconsumed: Vec<&Candidate<'leg>> = legs.iter().collect();
    let mut adoptions = Vec::new();

    for posting in existing.postings() {
        let index = if let Some(recorded) = provenance.get(&posting.id().to_string()) {
            // Written by an import: match what the document said, not what the
            // posting now holds — account included, since an edit can
            // recategorise the posting away from the account it was booked to.
            unconsumed.iter().position(|candidate| {
                candidate.leg.account_id == recorded.account_id
                    && candidate.leg.fingerprint == recorded.fingerprint
                    && candidate.leg.occurrence == recorded.occurrence
            })?
        } else {
            // Written by the user: match on the value, and adopt it.
            let found = unconsumed.iter().position(|candidate| {
                !candidate.stored
                    && candidate.leg.account_id == *posting.account_id()
                    && candidate.leg.amount.as_ref() == posting.amount()
            })?;
            let adopted = unconsumed.get(found).map(|candidate| candidate.leg)?;
            adoptions.push((posting.id().clone(), adopted));
            found
        };
        unconsumed.swap_remove(index);
    }

    // Whatever no posting accounted for, and is not already stored elsewhere,
    // has no posting yet.
    let insertions = unconsumed
        .into_iter()
        .filter(|candidate| !candidate.stored)
        .map(|candidate| candidate.leg)
        .collect();

    Some(Corroborated {
        adoptions,
        insertions,
    })
}

/// Builds the postings of a brand-new transaction, in leg order.
///
/// An elided leg normally persists with no amount, staying derived: fingerprints
/// are recorded over the document's own values, so a residual computed now could
/// never invalidate them later. When *no* concrete leg accompanies it — its
/// siblings named accounts that do not exist — keeping it elided would discard
/// the document's only statement of value, so the residual over the document's
/// concrete legs is materialised onto the posting. Provenance still fingerprints
/// the empty amount, so the dedup key never depends on which siblings resolved.
///
/// # Arguments
///
/// * `raw` - The document transaction, for the residual.
/// * `legs` - The planned legs to persist.
/// * `commodities` - The registry snapshot the residual's commodity is
///   canonicalised against.
/// * `tags` - Rendered-path → tag-ID map from the run's pre-pass.
///
/// # Returns
///
/// The postings, or `None` when the residual must be materialised but the
/// document does not determine it.
fn build_postings(
    raw: &RawTransaction,
    legs: &[LegPlan],
    commodities: &CommodityResolver,
    tags: &HashMap<String, TagId>,
) -> BcResult<Option<Vec<Posting>>> {
    let residual = if legs.iter().all(|leg| leg.amount.is_none()) {
        match document_residual(raw, commodities)? {
            Some(residual) => Some(residual),
            None => return Ok(None),
        }
    } else {
        None
    };
    Ok(Some(
        legs.iter()
            .map(|leg| leg.posting(residual.as_ref(), tags))
            .collect(),
    ))
}

/// Returns the amount an elided leg of `raw` absorbs, per the document itself.
///
/// # Arguments
///
/// * `raw` - The document transaction.
/// * `commodities` - The registry snapshot each concrete leg's code is
///   canonicalised against before summing, so two spellings of one commodity
///   contribute to a single balance rather than two.
///
/// # Returns
///
/// The negated sum of the concrete legs' canonical weights — each leg's cost
/// basis, else its price, else its amount, as [`bc_models::weight_of`] ranks
/// them — or `None` when the legs are absent, net to zero, name a code that
/// resolves to no registered commodity, or span several commodities once
/// weighed — in all four cases the document does not determine a single
/// residual amount.
///
/// # Errors
///
/// Returns [`crate::BcError::BadData`] if weighing a leg or summing the weights
/// leaves [`rust_decimal::Decimal`]'s range. That is a defect in the row rather
/// than an undetermined residual, and reporting it as the latter would name a
/// cause the document does not have.
pub(crate) fn document_residual(
    raw: &RawTransaction,
    commodities: &CommodityResolver,
) -> BcResult<Option<Amount>> {
    let mut balances = Balances::new();
    for posting in raw
        .postings
        .iter()
        .filter(|posting| posting.amount.is_some())
    {
        let amount = match canonicalise(commodities, posting.amount.as_ref()) {
            Canonical::Resolved(Some(amount)) => amount,
            // An amount whose commodity does not resolve leaves the document
            // without a residual it determines, exactly as an absent, net-zero,
            // or multi-commodity residual does.
            Canonical::Resolved(None) | Canonical::Unregistered(_) | Canonical::Blank => {
                return Ok(None);
            }
        };
        let price = canonicalise_quote(commodities, "price", posting.price.as_ref(), raw);
        let cost = canonicalise_cost(commodities, posting.cost.as_ref(), raw);
        let weight = bc_models::weight_of(&amount, cost.as_ref(), price.as_ref())
            .map_err(|e| crate::BcError::BadData(format!("weighing this leg overflowed: {e}")))?;
        balances.try_sub(&weight).map_err(|e| {
            crate::BcError::BadData(format!("summing this row's weights overflowed: {e}"))
        })?;
    }
    let mut held = balances.into_iter();
    Ok(match (held.next(), held.next()) {
        (Some(residual), None) => Some(residual),
        _ => None,
    })
}

/// Human-facing location of `raw`, for diagnostics.
///
/// # Arguments
///
/// * `raw` - The transaction to describe.
///
/// # Returns
///
/// The importer-reported location, or a placeholder when it reported none.
fn location_of(raw: &RawTransaction) -> &str {
    raw.source_location
        .as_ref()
        .map_or("<unknown source>", |location| location.display.as_str())
}

/// Applies the run's per-row failure policy to one row's step.
///
/// A condition local to this row — input that cannot be represented, or a
/// `UNIQUE` violation showing its slot is already claimed — warns and skips the
/// row, exactly as every other unpersistable-row case in this pipeline does.
/// One bad row among thousands must not abort the run and leave a half-written
/// database behind an unclosed batch. A genuine I/O failure still propagates.
///
/// # Arguments
///
/// * `result` - The outcome of the row's step.
/// * `raw` - The document transaction, for diagnostics.
/// * `action` - What the run was attempting, for the warning.
/// * `postings` - Legs lost if the row is skipped.
/// * `counts` - Run totals to update.
///
/// # Returns
///
/// The value on success, or `None` if the row was skipped.
///
/// # Errors
///
/// Returns the original error when it is not row-local.
fn row_local_value<T>(
    result: BcResult<T>,
    raw: &RawTransaction,
    action: &str,
    postings: usize,
    counts: &mut Counts,
) -> BcResult<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if is_row_local(&error) => {
            tracing::warn!(
                location = location_of(raw),
                action,
                %error,
                "this document transaction cannot be persisted as it stands; skipping the \
                 row and continuing the run"
            );
            counts.note(location_of(raw), SkipCause::RowLocalFailure, action);
            counts.charge(SkipCause::RowLocalFailure, postings);
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// Binds every account path a document's metadata names to an account.
///
/// The six self-contained value types pass through untouched. An account path
/// that names an account becomes a [`MetaValue::Account`]; one that is
/// malformed or names nothing becomes text and warns. Keeping the path as text
/// is what makes the entry repairable: the write path reads it against the
/// key's registered type, finds a path where an id belongs, and flags it.
///
/// # Arguments
///
/// * `resolver` - The account-tree snapshot to resolve against.
/// * `location` - Where the document stated these entries, for diagnostics.
/// * `entries` - The entries the importer stated, in display order.
///
/// # Returns
///
/// The same entries in the same order, every account bound that could be.
fn resolve_metadata(
    resolver: &AccountResolver,
    location: &str,
    entries: &[RawMetaEntry],
) -> Metadata {
    entries
        .iter()
        .map(|entry| {
            let value = match entry.value {
                RawMetaValue::Resolved(ref value) => value.clone(),
                RawMetaValue::AccountPath(ref stated) => {
                    resolve_meta_account(resolver, location, &entry.key, stated)
                }
            };
            MetaEntry::new(entry.key.clone(), value)
        })
        .collect()
}

/// Binds one account path stated as a metadata value.
///
/// # Arguments
///
/// * `resolver` - The account-tree snapshot to resolve against.
/// * `location` - Where the document stated this entry, for diagnostics.
/// * `key` - The key the path is filed under, for diagnostics.
/// * `stated` - The account path as the document wrote it.
///
/// # Returns
///
/// The bound account, or the path as text when nothing binds it.
fn resolve_meta_account(
    resolver: &AccountResolver,
    location: &str,
    key: &MetaKey,
    stated: &str,
) -> MetaValue {
    let Ok(path) = AccountPath::parse(stated) else {
        tracing::warn!(
            location,
            key = key.as_str(),
            account = stated,
            "malformed account path in metadata; keeping the path as text"
        );
        return MetaValue::Text(stated.to_owned());
    };
    match resolver.resolve(&path) {
        Resolution::Resolved { id, .. } => MetaValue::Account(id),
        Resolution::Missing { .. } => {
            tracing::warn!(
                location,
                key = key.as_str(),
                account = stated,
                "account path in metadata names no account; keeping the path as text"
            );
            MetaValue::Text(stated.to_owned())
        }
    }
}

/// Reports whether `error` describes one row's data rather than a failure of
/// the run itself.
///
/// # Arguments
///
/// * `error` - The error a row's write returned.
///
/// # Returns
///
/// `true` if the run may warn, skip the row, and carry on.
///
/// [`crate::BcError::InvalidInput`] is deliberately **not** row-local. Every
/// per-row rejection in this pipeline raises [`crate::BcError::BadData`]; the one
/// thing that raises `InvalidInput` here is
/// [`crate::SourceService::attach_in_tx`] refusing a reference whose posting does
/// not belong to the named transaction and account. That is an internal
/// invariant this module is responsible for upholding, so it must surface as a
/// failure rather than be absorbed into the skip count.
fn is_row_local(error: &crate::BcError) -> bool {
    matches!(*error, crate::BcError::BadData(_))
        || matches!(
            *error,
            crate::BcError::Database(sqlx::Error::Database(ref inner))
                if inner.is_unique_violation()
        )
}

/// Returns the one posting of `stored` that elides its amount.
///
/// # Arguments
///
/// * `stored` - The postings the owning transaction already holds.
///
/// # Returns
///
/// The single elided posting, or `None` when none or several elide — in both of
/// those cases no one leg absorbs the transaction's residual.
fn single_elided<'post>(stored: &[StoredPosting<'post>]) -> Option<StoredPosting<'post>> {
    let mut elided = stored.iter().filter(|held| held.posting.amount().is_none());
    let first = elided.next()?;
    elided.next().is_none().then_some(*first)
}

/// A posting the owning transaction already holds, with the account path it
/// sits on.
///
/// A [`Posting`] carries an [`AccountId`], not a path, and rendering one back
/// needs the account tree — which the sinks do not hold. The run resolves it
/// once here so a report can name the account a stored leg moves.
#[derive(Debug, Clone, Copy)]
struct StoredPosting<'post> {
    /// The rendered path of the account this posting is booked to, or `None`
    /// when the run's account snapshot does not name it.
    account_path: Option<&'post str>,
    /// The posting as it is stored.
    posting: &'post Posting,
}

/// Where an import run's writes go.
///
/// Every decision the run makes — resolution, occurrence allocation, owner
/// matching, corroboration, residual materialisation — happens above this
/// trait and is shared by all implementations. Only the terminal writes differ,
/// plus declarations, where a refusal the commit sink would meet is predicted
/// by the plan sink. That is what lets a dry run be the same run: no leg
/// decision observes a write the run made, and every declaration decision
/// reads the account view both sinks update alike.
trait Sink {
    /// Applies, or merely decides, the run's account declarations.
    ///
    /// Every account created, or that would be, enters `resolver`, so a leg
    /// into it resolves in this run.
    ///
    /// # Arguments
    ///
    /// * `accounts` - Account service, read for stored state.
    /// * `commodities` - The run's commodity code resolver.
    /// * `registry` - Every registered commodity.
    /// * `resolver` - The run's account snapshot.
    /// * `declarations` - Account declarations in source order.
    ///
    /// # Returns
    ///
    /// The created paths, warnings, diagnostics and worklist entries.
    ///
    /// # Errors
    ///
    /// Returns [`crate::BcError`] on database failure.
    async fn apply_declarations(
        &mut self,
        accounts: &crate::AccountService,
        commodities: &CommodityResolver,
        registry: &[bc_models::Commodity],
        resolver: &mut AccountResolver,
        declarations: &[Declaration],
    ) -> BcResult<Declared>;

    /// Materialises or merely resolves the tag paths the document names.
    ///
    /// # Arguments
    ///
    /// * `tags` - The tag service to resolve or create through.
    /// * `batches` - Import batch provenance service, for a sink that records
    ///   what it created against its batch.
    /// * `raws` - Parsed transactions in document order.
    ///
    /// # Returns
    ///
    /// The rendered-path → leaf-ID map, the paths this run brought into
    /// existence, and a diagnostic per path that would not parse.
    ///
    /// # Errors
    ///
    /// Returns [`crate::BcError`] on query or insert failure.
    async fn ensure_tags(
        &self,
        tags: &crate::TagService,
        batches: &crate::ImportBatchService,
        raws: &[RawTransaction],
    ) -> BcResult<Tags>;

    /// Opens the batch this run's writes are stamped with, if it writes any.
    ///
    /// Called once, before the first row, so a sink that stamps the batch onto
    /// what it writes may record it here rather than reaching for interior
    /// mutability.
    ///
    /// # Arguments
    ///
    /// * `batches` - Import batch provenance service.
    /// * `profile_id` - The driving profile, if the run is profile-driven.
    /// * `importer` - Stable importer name, recorded on the batch.
    ///
    /// # Returns
    ///
    /// The batch opened, or `None` from a sink that records no provenance.
    ///
    /// # Errors
    ///
    /// Returns [`crate::BcError`] on insert failure.
    async fn open_batch(
        &mut self,
        batches: &crate::ImportBatchService,
        profile_id: Option<&bc_models::ProfileId>,
        importer: &str,
    ) -> BcResult<Option<ImportBatchId>>;

    /// Persists a new transaction and the provenance of each of its legs.
    ///
    /// # Arguments
    ///
    /// * `raw` - The document transaction the legs came from.
    /// * `tx` - The transaction to create, postings included.
    /// * `postings` - Its postings, index-aligned with `legs`.
    /// * `legs` - The planned legs those postings were built from.
    ///
    /// # Returns
    ///
    /// Advisory warnings the write-time guard raised for this transaction's
    /// postings. A sink that performs no such check (a dry-run plan) returns
    /// none.
    ///
    /// # Errors
    ///
    /// Returns [`crate::BcError`] on insert failure.
    async fn create(
        &mut self,
        raw: &RawTransaction,
        tx: Transaction,
        postings: &[Posting],
        legs: &[LegPlan],
    ) -> BcResult<Vec<Warning>>;

    /// Appends unstored legs to the transaction that owns their siblings.
    ///
    /// # Arguments
    ///
    /// * `raw` - The document transaction the legs came from.
    /// * `owner` - The transaction their stored siblings belong to.
    /// * `owner_date` - `owner`'s own value date, checked against each
    ///   inserted posting's account exactly as [`Sink::create`] checks a new
    ///   transaction's postings.
    /// * `stored` - Every posting `owner` already holds, as loaded before this
    ///   row was decided. Together with `postings` this is the complete leg set
    ///   the transaction will hold, which is what a residual has to be derived
    ///   from; the adopted postings are among these, so a sink must not count
    ///   them again from `adoptions`.  Each carries the account path it sits
    ///   on, which the posting itself cannot supply.
    /// * `postings` - The postings to append, index-aligned with `insertions`.
    /// * `insertions` - The legs those postings were built from.
    /// * `adoptions` - Legs whose posting the user already wrote, paired with
    ///   the posting to record provenance against.
    ///
    /// # Returns
    ///
    /// Advisory warnings the write-time guard raised for the appended
    /// postings. A sink that performs no such check (a dry-run plan) returns
    /// none.
    ///
    /// # Errors
    ///
    /// Returns [`crate::BcError`] on insert failure.
    #[expect(
        clippy::too_many_arguments,
        reason = "one parameter per fact the write needs; bundling them into a \
                  struct would only move the same list one level out"
    )]
    async fn attach(
        &mut self,
        raw: &RawTransaction,
        owner: &TransactionId,
        owner_date: jiff::civil::Date,
        stored: &[StoredPosting<'_>],
        postings: &[Posting],
        insertions: &[&LegPlan],
        adoptions: &[(PostingId, &LegPlan)],
    ) -> BcResult<Vec<Warning>>;

    /// Adds the metadata a row states to the transaction an earlier run
    /// imported it as, where that transaction lacks it.
    ///
    /// # Arguments
    ///
    /// * `pool` - The pool to read and write through.
    /// * `owner` - The transaction to fill.
    /// * `stated` - What the row states for it and its legs.
    ///
    /// # Returns
    ///
    /// What was added, or would be, and what was left out.
    ///
    /// # Errors
    ///
    /// Returns [`crate::BcError`] on query or insert failure, a missing
    /// transaction included.
    async fn fill(
        &mut self,
        pool: &sqlx::SqlitePool,
        owner: &TransactionId,
        stated: &[fill::Stated],
    ) -> BcResult<fill::Decision>;

    /// Records the run's totals against the batch, if it opened one.
    ///
    /// # Arguments
    ///
    /// * `batches` - Import batch provenance service.
    /// * `counts` - The run's totals.
    ///
    /// # Errors
    ///
    /// Returns [`crate::BcError`] on update failure.
    async fn close_batch(
        &self,
        batches: &crate::ImportBatchService,
        counts: &Counts,
    ) -> BcResult<()>;

    /// The dated movement of every posting this sink has been handed.
    ///
    /// Both sinks fold through the same functions, so a plan and a commit
    /// report the same movement for the same input.
    fn movement(&self) -> &Movement;
}

/// The sink that persists what the run decided.
struct Commit<'svc> {
    /// Transaction persistence service.
    transactions: &'svc crate::TransactionService,
    /// Source-reference persistence service.
    sources: &'svc crate::SourceService,
    /// Import batch provenance service, for recording declarations.
    batches: &'svc crate::ImportBatchService,
    /// The batch stamped onto every reference this run writes, set by
    /// [`Sink::open_batch`] before the first row is written.
    batch_id: Option<ImportBatchId>,
    /// The dated movement of every posting this sink has written.
    movement: Movement,
}

impl Commit<'_> {
    /// Returns the batch every reference this sink writes is stamped with.
    ///
    /// # Returns
    ///
    /// The batch [`Sink::open_batch`] opened.
    ///
    /// # Errors
    ///
    /// Returns [`crate::BcError::InvalidInput`] if the sink is asked to write
    /// before its batch is open. Like every other broken invariant this module
    /// is itself responsible for, that fails the run rather than being absorbed
    /// into the skip count — a reference written without its batch is
    /// provenance silently lost.
    fn batch(&self) -> BcResult<&ImportBatchId> {
        self.batch_id.as_ref().ok_or_else(|| {
            crate::BcError::InvalidInput(
                "the commit sink was asked to write before opening its batch".to_owned(),
            )
        })
    }

    /// Builds the provenance record for one persisted leg.
    ///
    /// The recorded amount is the *canonicalised* amount — the commodity code
    /// resolved to its registered spelling, elided still included — not the
    /// document's raw text. This is deliberate: fingerprinting the raw code
    /// would make a file importing `btc` and a later one importing `BTC`
    /// produce different fingerprints for the same posting and duplicate it.
    ///
    /// # Arguments
    ///
    /// * `raw` - The document transaction.
    /// * `leg` - The planned leg.
    /// * `batch_id` - The batch this run stamps onto what it writes.
    /// * `transaction_id` - The transaction the posting belongs to.
    /// * `posting_id` - The posting this leg produced.
    /// * `owns_posting` - `true` when this run inserted that posting, `false`
    ///   when it adopted a posting the user had already written.
    ///
    /// # Returns
    ///
    /// The [`SourceRef`] to persist.
    fn source_ref(
        raw: &RawTransaction,
        leg: &LegPlan,
        batch_id: &ImportBatchId,
        transaction_id: &TransactionId,
        posting_id: &PostingId,
        owns_posting: bool,
    ) -> SourceRef {
        SourceRef::builder()
            .id(SourceRefId::new())
            .transaction_id(transaction_id.clone())
            .posting_id(Some(posting_id.clone()))
            .account_id(leg.account_id.clone())
            .date(raw.date)
            .narration(raw.description.clone())
            .amount(leg.amount.clone())
            .reference(raw.reference.clone())
            .occurrence(leg.occurrence)
            .import_batch_id(Some(batch_id.clone()))
            .owns_posting(owns_posting)
            .created_at(Timestamp::now())
            .build()
    }
}

impl Sink for Commit<'_> {
    /// Writes each declaration's steps, recording every creation and fill
    /// against the batch straight after it is made.
    async fn apply_declarations(
        &mut self,
        accounts: &crate::AccountService,
        commodities: &CommodityResolver,
        registry: &[bc_models::Commodity],
        resolver: &mut AccountResolver,
        declarations: &[Declaration],
    ) -> BcResult<Declared> {
        let writes = Writes::Commit {
            batches: self.batches,
            batch_id: self.batch()?,
        };
        declare::apply(
            writes,
            accounts,
            commodities,
            registry,
            resolver,
            declarations,
        )
        .await
    }

    /// Creates every tag path the document names, before any row is written.
    ///
    /// Creation is a pre-pass rather than per-row work because a tag created
    /// inside a row's database transaction would vanish if that row hit the
    /// row-local skip path, while the in-memory map still held its ID — every
    /// later row naming that tag would then fail on the `tags` foreign key. The
    /// cost of the pre-pass is that a run whose rows are all skipped still
    /// leaves its tags behind; a tag is cheap to delete, and reconstructing an
    /// omitted one by hand across a bulk import is not.
    async fn ensure_tags(
        &self,
        tags: &crate::TagService,
        batches: &crate::ImportBatchService,
        raws: &[RawTransaction],
    ) -> BcResult<Tags> {
        let (parsed, diagnostics) = parse_tag_paths(raws);
        let created = tags.create_paths(&parsed).await?;
        // Recorded in its own transaction: a crash between the two leaves the
        // tags unrecorded, which is what every run did before they were
        // recorded at all.
        batches.record_tags(self.batch()?, &created.minted).await?;
        Ok(Tags {
            ids: created.ids,
            created: created.created,
            diagnostics,
        })
    }

    async fn open_batch(
        &mut self,
        batches: &crate::ImportBatchService,
        profile_id: Option<&bc_models::ProfileId>,
        importer: &str,
    ) -> BcResult<Option<ImportBatchId>> {
        let batch_id = batches.open(profile_id, importer).await?;
        self.batch_id = Some(batch_id.clone());
        Ok(Some(batch_id))
    }

    /// Creates the transaction and attaches its provenance atomically, so a
    /// failure can never leave a posting without the reference that stops a
    /// later re-import duplicating it.
    async fn create(
        &mut self,
        raw: &RawTransaction,
        tx: Transaction,
        postings: &[Posting],
        legs: &[LegPlan],
    ) -> BcResult<Vec<Warning>> {
        let batch_id = self.batch()?;
        let tx_id = tx.id().clone();
        let mut db_tx = self.transactions.pool().begin().await?;
        let warned = self.transactions.create_in_tx(&mut db_tx, tx).await?;
        for (posting, leg) in postings.iter().zip(legs) {
            let source = Self::source_ref(raw, leg, batch_id, &tx_id, posting.id(), true);
            self.sources.attach_in_tx(&mut db_tx, &source).await?;
        }
        db_tx.commit().await?;
        fold_created(&mut self.movement, raw.date, postings, legs);
        Ok(warned.warnings)
    }

    /// The owner's stored postings feed only the movement fold: the writes and
    /// the provenance do not depend on what the transaction already holds.
    async fn attach(
        &mut self,
        raw: &RawTransaction,
        owner: &TransactionId,
        owner_date: jiff::civil::Date,
        stored: &[StoredPosting<'_>],
        postings: &[Posting],
        insertions: &[&LegPlan],
        adoptions: &[(PostingId, &LegPlan)],
    ) -> BcResult<Vec<Warning>> {
        let batch_id = self.batch()?;
        let mut db_tx = self.transactions.pool().begin().await?;
        let warnings = if postings.is_empty() {
            Vec::new()
        } else {
            self.transactions
                .add_postings_in_tx(&mut db_tx, owner, owner_date, postings)
                .await?
        };
        for (posting, leg) in postings.iter().zip(insertions) {
            let source = Self::source_ref(raw, leg, batch_id, owner, posting.id(), true);
            self.sources.attach_in_tx(&mut db_tx, &source).await?;
        }
        for (posting_id, leg) in adoptions {
            let source = Self::source_ref(raw, leg, batch_id, owner, posting_id, false);
            self.sources.attach_in_tx(&mut db_tx, &source).await?;
        }
        db_tx.commit().await?;
        fold_attached(&mut self.movement, owner_date, stored, postings, insertions);
        Ok(warnings)
    }

    async fn fill(
        &mut self,
        pool: &sqlx::SqlitePool,
        owner: &TransactionId,
        stated: &[fill::Stated],
    ) -> BcResult<fill::Decision> {
        fill::write(pool, self.batch()?, owner, stated).await
    }

    fn movement(&self) -> &Movement {
        &self.movement
    }

    /// Records the run's totals against the batch this sink opened.
    async fn close_batch(
        &self,
        batches: &crate::ImportBatchService,
        counts: &Counts,
    ) -> BcResult<()> {
        batches
            .close(
                self.batch()?,
                crate::ImportBatchCounts {
                    new_transactions: counts.new_transactions,
                    attached_postings: counts.attached_postings,
                    unresolved_account_postings: counts.unresolved_account_postings,
                    unresolved_commodity_postings: counts.unresolved_commodity_postings,
                    other_skipped_postings: counts.other_skipped_postings,
                },
            )
            .await
    }
}

/// A [`Sink`] that records what a run would write and writes nothing.
///
/// It holds no service, no pool and no transaction, so it cannot commit: the
/// guarantee is structural, not a matter of discipline.
#[derive(Debug, Default)]
struct Plan {
    /// The dated movement of the legs handed to this sink.
    movement: Movement,
}

// MARK: Movement fold

/// Folds one leg's value into `movement` on `date`.
///
/// A posting always claims a bucket, even when it moves nothing, so an account
/// whose legs net to zero stays distinguishable from one the run never touches.
///
/// # Arguments
///
/// * `movement` - The movement to fold into.
/// * `date` - The date the ledger books the posting on.
/// * `posting` - The posting the run writes.
/// * `leg` - The plan it came from, which carries the rendered path.
/// * `derived` - The per-commodity residual this posting absorbs, when it is
///   the row's one elided leg and the row determines one; `None` when the
///   posting states its own amount or the residual is unavailable.
fn record(
    movement: &mut Movement,
    date: jiff::civil::Date,
    posting: &Posting,
    leg: &LegPlan,
    derived: Option<&Balances>,
) {
    match posting.amount() {
        // A stated amount moves its account by itself.
        Some(amount) => {
            // A total that overflows `Decimal` is a report defect, not a run
            // failure: the legs still post. The bucket keeps its last good
            // value.
            if movement.add(&leg.account_path, date, amount).is_err() {
                warn_overflow(&leg.account_path);
            }
        }
        // An elided leg moves by whatever residual it absorbs, which is
        // nothing at all when the transaction determines none.
        None => shift(movement, &leg.account_path, date, derived, None),
    }
}

/// Moves `path`'s total on `date` by `add` minus `subtract`, per commodity.
///
/// The bucket is claimed whatever the movement, so an account the run touches
/// stays distinguishable from one it never names, including an account whose
/// legs net to zero.
///
/// # Arguments
///
/// * `movement` - The movement to fold into.
/// * `path` - The rendered account path to move.
/// * `date` - The date the ledger books the movement on.
/// * `add` - Per-commodity amounts the account gains.
/// * `subtract` - Per-commodity amounts it loses.
fn shift(
    movement: &mut Movement,
    path: &str,
    date: jiff::civil::Date,
    add: Option<&Balances>,
    subtract: Option<&Balances>,
) {
    if movement.shift(path, date, add, subtract).is_err() {
        warn_overflow(path);
    }
}

/// Warns that `path`'s reported figure is short of the truth.
///
/// # Arguments
///
/// * `path` - The account whose total could not be kept.
fn warn_overflow(path: &str) {
    tracing::warn!(
        account = path,
        "the account's planned total overflowed; the reported figure is short"
    );
}

/// Derives the residual a transaction's one elided leg absorbs.
///
/// An elided leg is not weightless: the balance engine derives its value
/// from its siblings, so a report that left the bucket empty would say an
/// account nets to zero when the import is about to move it. This is
/// [`crate::residual::residual_of_postings`], the very function the balance
/// read path derives its own residuals through, so the reported figure and
/// the balance the user later reads cannot drift apart.
///
/// # Arguments
///
/// * `postings` - **Every** posting the transaction will hold once this
///   run's writes land, the ones already stored included. A partial set
///   would name a residual the transaction does not have.
///
/// # Returns
///
/// The per-commodity residual, or `None` when the transaction has no elided
/// leg, has more than one, or overflows.
fn residual<'post>(postings: impl IntoIterator<Item = &'post Posting>) -> Option<Balances> {
    // Two or more elided legs never reach a create — `has_ambiguous_residual`
    // skips the row whole, and resolution only ever drops legs — but an
    // attach can still meet one stored beside one appended, and the balance
    // engine attributes that residual to neither. `residual_of` classifies
    // it as `Ambiguous` and nothing is folded, exactly as the read path does.
    match crate::residual::residual_of_postings(postings) {
        Ok(crate::residual::Residual::Attributable(balances)) => Some(balances),
        Ok(crate::residual::Residual::NotElided | crate::residual::Residual::Ambiguous) => None,
        Err(error) => {
            tracing::warn!(
                %error,
                "the row's residual overflowed; its elided leg is reported as moving nothing"
            );
            None
        }
    }
}

/// Folds the postings a run writes into `movement`, each on `date`.
///
/// # Arguments
///
/// * `movement` - The movement to fold into.
/// * `date` - The date the ledger books the postings on.
/// * `postings` - The postings the run writes, index-aligned with `legs`. Only
///   these move a total: a posting the transaction already holds is already in
///   the user's balances.
/// * `legs` - The plans those postings were built from.
/// * `residual` - The transaction's residual, from [`residual`].
fn record_legs<'leg>(
    movement: &mut Movement,
    date: jiff::civil::Date,
    postings: &[Posting],
    legs: impl IntoIterator<Item = &'leg LegPlan>,
    residual: Option<&Balances>,
) {
    for (posting, leg) in postings.iter().zip(legs) {
        let derived = if posting.amount().is_none() {
            residual
        } else {
            None
        };
        record(movement, date, posting, leg, derived);
    }
}

/// Folds a created transaction's postings into `movement`, dated `date`.
///
/// A brand-new transaction holds exactly these postings, so they are the whole
/// leg set the residual is derived from.
fn fold_created(
    movement: &mut Movement,
    date: jiff::civil::Date,
    postings: &[Posting],
    legs: &[LegPlan],
) {
    let derived = residual(postings);
    record_legs(movement, date, postings, legs, derived.as_ref());
}

/// Folds the postings appended to an existing transaction into `movement`.
///
/// Two accounts move here, not one. The appended legs move their own, and an
/// elided leg the transaction *already* holds moves too: its value is derived
/// from its siblings, and this run is adding siblings. That second movement
/// writes no posting, so it is easy to miss, and missing it would report an
/// account as untouched in exactly the workflow this feature exists for: create
/// the missing account, re-run, watch the rest land.
///
/// An adoption is not among either: its posting is already the user's own and
/// already in their balances, so it moves no total, though it does feed the
/// residual by way of `stored`, which is where its posting sits.
///
/// # Arguments
///
/// * `movement` - The movement to fold into.
/// * `owner_date` - The date the ledger books the owner, and so every leg here,
///   on.
/// * `stored` - Every posting the owner already holds.
/// * `postings` - The postings appended.
/// * `insertions` - The legs those postings were built from.
fn fold_attached(
    movement: &mut Movement,
    owner_date: jiff::civil::Date,
    stored: &[StoredPosting<'_>],
    postings: &[Posting],
    insertions: &[&LegPlan],
) {
    let before = residual(stored.iter().map(|held| held.posting));
    let after = residual(stored.iter().map(|held| held.posting).chain(postings));

    // The stored elided leg, if there is exactly one, held `before` and will
    // hold `after`, so it moves by the difference. Both being `None` covers the
    // ordinary case of no stored elided leg at all, and the two-elided case
    // where the balance engine attributes the residual to neither leg, which
    // is a movement of `-before` and equally right.
    if let Some(held) = single_elided(stored) {
        if let Some(path) = held.account_path {
            shift(movement, path, owner_date, after.as_ref(), before.as_ref());
        } else {
            // The run's account snapshot does not name this account, so the
            // report has nothing to file the movement under; it can only have
            // been deleted since the snapshot was taken.
            tracing::warn!(
                posting = %held.posting.id(),
                "a stored elided posting sits on an account the run cannot name; its \
                 planned movement is unreported"
            );
        }
    }

    record_legs(
        movement,
        owner_date,
        postings,
        insertions.iter().copied(),
        after.as_ref(),
    );
}

impl Sink for Plan {
    /// Decides each declaration's steps and writes nothing. A would-be account
    /// enters `resolver` under a fresh id.
    ///
    /// The account service's refusals (an open descendant blocking a close, a
    /// closing date before the opening date, or the reverse) are checked against
    /// the run's view of the accounts before each step, as a commit checks them,
    /// so a plan warns and decides as the commit does.
    async fn apply_declarations(
        &mut self,
        accounts: &crate::AccountService,
        commodities: &CommodityResolver,
        registry: &[bc_models::Commodity],
        resolver: &mut AccountResolver,
        declarations: &[Declaration],
    ) -> BcResult<Declared> {
        declare::apply(
            Writes::Plan,
            accounts,
            commodities,
            registry,
            resolver,
            declarations,
        )
        .await
    }

    /// Resolves the tag paths rather than creating them, so the tag tree is left
    /// exactly as the plan found it while still reporting what a run would add.
    async fn ensure_tags(
        &self,
        tags: &crate::TagService,
        _batches: &crate::ImportBatchService,
        raws: &[RawTransaction],
    ) -> BcResult<Tags> {
        let (parsed, diagnostics) = parse_tag_paths(raws);
        let resolved = tags.resolve_paths(&parsed).await?;
        Ok(Tags {
            ids: resolved.ids,
            created: resolved.created,
            diagnostics,
        })
    }

    /// Opens no batch: a dry run records no provenance.
    fn open_batch(
        &mut self,
        _batches: &crate::ImportBatchService,
        _profile_id: Option<&bc_models::ProfileId>,
        _importer: &str,
    ) -> impl Future<Output = BcResult<Option<ImportBatchId>>> {
        ready(Ok(None))
    }

    /// Raises no warnings: `check_postings` needs a `&mut sqlx::SqliteConnection`,
    /// and `Plan` holds no connection by design (see the struct doc), so it cannot
    /// run here. A plan's warnings are therefore only the declaration conflicts
    /// and those [`resolve_leg`] already raised during resolution (the
    /// archived-account one) — a lower bound, not the complete set a real run
    /// will produce.
    fn create(
        &mut self,
        raw: &RawTransaction,
        _tx: Transaction,
        postings: &[Posting],
        legs: &[LegPlan],
    ) -> impl Future<Output = BcResult<Vec<Warning>>> {
        fold_created(&mut self.movement, raw.date, postings, legs);
        ready(Ok(Vec::new()))
    }

    /// Records the appended legs, and the movement the appending causes
    /// elsewhere.
    ///
    /// Two accounts move here, not one. The appended legs move their own, and
    /// an elided leg the transaction *already* holds moves too: its value is
    /// derived from its siblings, and this run is adding siblings. That second
    /// movement writes no posting, so it is easy to miss, and missing it would
    /// report an account as untouched in exactly the workflow this feature
    /// exists for — create the missing account, re-run, watch the rest land.
    ///
    /// An adoption is not among either: its posting is already the user's own
    /// and already in their balances, so it moves no total, though it does feed
    /// the residual by way of `stored`, which is where its posting sits.
    ///
    /// Raises no warnings, for the same reason [`Self::create`] raises none: no
    /// connection is available to run `check_postings` here.
    fn attach(
        &mut self,
        _raw: &RawTransaction,
        _owner: &TransactionId,
        owner_date: jiff::civil::Date,
        stored: &[StoredPosting<'_>],
        postings: &[Posting],
        insertions: &[&LegPlan],
        _adoptions: &[(PostingId, &LegPlan)],
    ) -> impl Future<Output = BcResult<Vec<Warning>>> {
        fold_attached(&mut self.movement, owner_date, stored, postings, insertions);
        ready(Ok(Vec::new()))
    }

    /// Decides what would be added, and adds nothing.
    async fn fill(
        &mut self,
        pool: &sqlx::SqlitePool,
        owner: &TransactionId,
        stated: &[fill::Stated],
    ) -> BcResult<fill::Decision> {
        let mut conn = pool.acquire().await?;
        let (_, decision) = fill::plan(&mut conn, owner, stated).await?;
        Ok(decision)
    }

    /// Closes no batch, because none was opened.
    fn close_batch(
        &self,
        _batches: &crate::ImportBatchService,
        _counts: &Counts,
    ) -> impl Future<Output = BcResult<()>> {
        ready(Ok(()))
    }

    fn movement(&self) -> &Movement {
        &self.movement
    }
}

/// The rows of a run as a metadata fill needs them, with its running totals.
struct Filler<'run> {
    /// Every planned leg of the run with the row it came from, keyed by
    /// `(account id string, fingerprint)`. Legs under one key differ only in
    /// their occurrence.
    twins: HashMap<(String, String), Vec<(&'run RawTransaction, &'run LegPlan)>>,
    /// What the fill has decided so far.
    tally: fill::Tally,
}

impl<'run> Filler<'run> {
    /// Indexes the run's legs.
    ///
    /// # Arguments
    ///
    /// * `raws` - Parsed transactions in document order.
    /// * `planned` - Their planned legs, index-aligned with `raws`.
    ///
    /// # Returns
    ///
    /// The index, with nothing tallied.
    fn new(raws: &'run [RawTransaction], planned: &'run [Vec<LegPlan>]) -> Self {
        let mut twins: HashMap<_, Vec<_>> = HashMap::new();
        for (raw, legs) in raws.iter().zip(planned) {
            for leg in legs {
                twins
                    .entry((leg.account_id.to_string(), leg.fingerprint.clone()))
                    .or_default()
                    .push((raw, leg));
            }
        }
        Self {
            twins,
            tally: fill::Tally::default(),
        }
    }

    /// Reports whether `leg` and its identical legs all satisfy `agrees`, and
    /// the source still lists every one of them that is stored.
    ///
    /// The occurrence of an identical leg follows document order, which a
    /// bank may change between exports. What they all state belongs to each
    /// of them whatever the order. A stored leg the source no longer lists
    /// may state something else.
    ///
    /// # Arguments
    ///
    /// * `leg` - The leg in question.
    /// * `existing` - The stored legs, as [`Writer::existing`] holds them.
    /// * `agrees` - Whether an identical leg, and its row, state the same.
    ///
    /// # Returns
    ///
    /// `true` if what `leg` states cannot belong to another stored leg.
    fn is_certain(
        &self,
        leg: &LegPlan,
        existing: &HashMap<(String, String), Vec<StoredLeg>>,
        agrees: impl Fn(&RawTransaction, &LegPlan) -> bool,
    ) -> bool {
        let slot = (leg.account_id.to_string(), leg.fingerprint.clone());
        let listed = self.twins.get(&slot).map_or(&[][..], Vec::as_slice);
        existing.get(&slot).map_or(0, Vec::len) <= listed.len()
            && listed.iter().all(|(raw, twin)| agrees(raw, twin))
    }

    /// Returns what a row states for its transaction.
    ///
    /// One leg that is certain to be the row's own settles a key.
    ///
    /// # Arguments
    ///
    /// * `raw` - The row.
    /// * `legs` - Its legs that place it on the transaction.
    /// * `existing` - The stored legs, as [`Writer::existing`] holds them.
    /// * `entries` - The row's own metadata, resolved.
    ///
    /// # Returns
    ///
    /// The entries, with the keys an identical row may own instead.
    fn row_states(
        &self,
        raw: &RawTransaction,
        legs: &[&LegPlan],
        existing: &HashMap<(String, String), Vec<StoredLeg>>,
        entries: Metadata,
    ) -> fill::Stated {
        let is_own = |key: &MetaKey| {
            legs.iter().any(|leg| {
                self.is_certain(leg, existing, |twin, _| {
                    stated_under(&twin.metadata, key).eq(stated_under(&raw.metadata, key))
                })
            })
        };
        fill::Stated {
            posting: None,
            ambiguous: raw
                .metadata
                .iter()
                .map(|entry| &entry.key)
                .filter(|key| !is_own(key))
                .cloned()
                .collect(),
            entries,
        }
    }

    /// Returns what a row states for the posting of one of its legs.
    ///
    /// # Arguments
    ///
    /// * `posting` - The posting the leg was imported as.
    /// * `leg` - The leg.
    /// * `existing` - The stored legs, as [`Writer::existing`] holds them.
    ///
    /// # Returns
    ///
    /// The entries, with the keys an identical leg may own instead.
    fn leg_states(
        &self,
        posting: &PostingId,
        leg: &LegPlan,
        existing: &HashMap<(String, String), Vec<StoredLeg>>,
    ) -> fill::Stated {
        let is_own = |key: &MetaKey| {
            self.is_certain(leg, existing, |_, twin| {
                twin.metadata.get_all(key).eq(leg.metadata.get_all(key))
            })
        };
        fill::Stated {
            posting: Some(posting.clone()),
            ambiguous: leg
                .metadata
                .iter()
                .map(MetaEntry::key)
                .filter(|key| !is_own(key))
                .cloned()
                .collect(),
            entries: leg.metadata.clone(),
        }
    }
}

/// Returns the values `entries` state under `key`, in order.
fn stated_under<'raw>(
    entries: &'raw [RawMetaEntry],
    key: &'raw MetaKey,
) -> impl Iterator<Item = &'raw RawMetaValue> {
    entries
        .iter()
        .filter(move |entry| entry.key == *key)
        .map(|entry| &entry.value)
}

/// The write half of an import run: everything the per-row decision needs.
struct Writer<'svc, S> {
    /// Transaction persistence service.
    transactions: &'svc crate::TransactionService,
    /// Source-reference persistence service.
    sources: &'svc crate::SourceService,
    /// Commodity registry snapshot, for canonicalising a materialised
    /// residual's commodity code.
    commodities: &'svc CommodityResolver,
    /// Account tree snapshot, for naming the account a stored posting sits on.
    accounts: &'svc AccountResolver,
    /// Legs already stored for every account this run touches, keyed by
    /// `(account id string, fingerprint)`.
    existing: HashMap<(String, String), Vec<StoredLeg>>,
    /// Rendered-path → tag-ID map from the run's pre-pass.
    tags: HashMap<String, TagId>,
    /// The metadata fill, when the run was asked for one.
    filler: Option<Filler<'svc>>,
    /// Where this run's writes go.
    sink: &'svc mut S,
}

impl<S> Writer<'_, S>
where
    S: Sink,
{
    /// Step 6: matches one transaction's legs, then creates, attaches, or
    /// skips, recording the decision on `row`.
    ///
    /// # Arguments
    ///
    /// * `raw` - The document transaction.
    /// * `legs` - Its planned legs; empty when nothing resolved.
    /// * `counts` - Run totals to update.
    /// * `row` - The row's report, seeded before the call. A row with no
    ///   planned legs keeps its seeded fate.
    ///
    /// # Errors
    ///
    /// Returns [`crate::BcError`] on query or insert failure.
    async fn write_row(
        &mut self,
        raw: &RawTransaction,
        legs: &[LegPlan],
        counts: &mut Counts,
        row: &mut PlannedRow,
    ) -> BcResult<()> {
        if legs.is_empty() {
            return Ok(());
        }

        let slots: Vec<Option<StoredLeg>> = legs.iter().map(|leg| self.slot_of(leg)).collect();
        let holders: Vec<Option<SlotHolder>> = slots
            .iter()
            .map(|slot| slot.as_ref().map(|stored| stored.holder.clone()))
            .collect();
        // A row the user deleted whole stays deleted, even where a leg that
        // could not resolve before now could: rebuilding the rest would
        // resurrect part of what they rejected.
        if let Some(deleted) = holders.iter().flatten().find_map(|holder| match holder {
            SlotHolder::Rejected(deleted) => Some(deleted.clone()),
            SlotHolder::Live(_) | SlotHolder::Tombstone(_) => None,
        }) {
            counts.skipped_rejected = counts.skipped_rejected.saturating_add(legs.len());
            row.reject(deleted);
            return Ok(());
        }
        counts.skipped_rejected = counts.skipped_rejected.saturating_add(
            holders
                .iter()
                .flatten()
                .filter(|holder| matches!(holder, SlotHolder::Tombstone(_)))
                .count(),
        );
        let owners: Vec<Option<TransactionId>> = holders
            .iter()
            .map(|holder| {
                holder
                    .as_ref()
                    .and_then(SlotHolder::live_transaction)
                    .cloned()
            })
            .collect();
        let mut distinct: Vec<&TransactionId> = Vec::new();
        for owner in owners.iter().flatten() {
            if !distinct.contains(&owner) {
                distinct.push(owner);
            }
        }

        let fate = match distinct.as_slice() {
            [] => self.create(raw, legs, counts).await?,
            [owner] => {
                let candidates: Vec<Candidate<'_>> = legs
                    .iter()
                    .zip(&owners)
                    .map(|(leg, owner_of_leg)| Candidate {
                        leg,
                        stored: owner_of_leg.is_some(),
                    })
                    .collect();
                let (fate, adopted) = self.attach(raw, &candidates, owner, counts).await?;
                if matches!(
                    fate,
                    RowFate::Attach { .. } | RowFate::AlreadyImported { .. }
                ) {
                    self.fill(raw, legs, &slots, &adopted, owner, counts)
                        .await?;
                }
                fate
            }
            conflicting => {
                // Only the legs that are not already stored are lost; the ones
                // that matched a stored leg are already in the database.
                let unstored = owners.iter().filter(|owner| owner.is_none()).count();
                tracing::warn!(
                    location = location_of(raw),
                    transactions = ?conflicting,
                    unstored,
                    "the legs of one document transaction already belong to several \
                     transactions; skipping rather than guessing which one owns it"
                );
                counts.note(
                    location_of(raw),
                    SkipCause::MultiOwnerConflict,
                    format!("{} transactions claim these legs", conflicting.len()),
                );
                counts.charge(SkipCause::MultiOwnerConflict, unstored);
                RowFate::Conflict {
                    owners: conflicting.iter().map(|owner| (*owner).clone()).collect(),
                }
            }
        };
        row.settle(legs, &slots, fate);
        Ok(())
    }

    /// Reports whether the user rejected the row `legs` came from: any of its
    /// slots held by an orphaned reference marks the whole row.
    ///
    /// # Arguments
    ///
    /// * `legs` - The row's planned legs.
    ///
    /// # Returns
    ///
    /// `true` if any leg's slot is [`SlotHolder::Rejected`].
    fn is_rejected(&self, legs: &[LegPlan]) -> bool {
        legs.iter()
            .any(|leg| matches!(self.owner_of(leg), Some(SlotHolder::Rejected(_))))
    }

    /// Step 4: finds what already holds `leg`'s slot, if anything.
    ///
    /// # Arguments
    ///
    /// * `leg` - The planned leg to match.
    ///
    /// # Returns
    ///
    /// The slot's holder, or `None` when this slot is unwritten.
    fn owner_of(&self, leg: &LegPlan) -> Option<SlotHolder> {
        self.slot_of(leg).map(|stored| stored.holder)
    }

    /// Finds the stored reference occupying `leg`'s slot, if any.
    ///
    /// # Arguments
    ///
    /// * `leg` - The planned leg to match.
    ///
    /// # Returns
    ///
    /// The stored reference, or `None` when this slot is unwritten.
    fn slot_of(&self, leg: &LegPlan) -> Option<StoredLeg> {
        self.existing
            .get(&(leg.account_id.to_string(), leg.fingerprint.clone()))?
            .iter()
            .find(|stored| stored.occurrence == leg.occurrence)
            .cloned()
    }

    /// Creates a transaction from `legs` and records provenance for each.
    ///
    /// # Arguments
    ///
    /// * `raw` - The document transaction.
    /// * `legs` - Its planned legs, none of which is already stored.
    /// * `counts` - Run totals to update.
    ///
    /// # Returns
    ///
    /// What became of the row.
    ///
    /// # Errors
    ///
    /// Returns [`crate::BcError`] on insert failure.
    async fn create(
        &mut self,
        raw: &RawTransaction,
        legs: &[LegPlan],
        counts: &mut Counts,
    ) -> BcResult<RowFate> {
        // An overflow is this row's own defect, so it warns and skips like any
        // other unpersistable row rather than aborting the run.
        let built = row_local_value(
            build_postings(raw, legs, self.commodities, &self.tags),
            raw,
            "summing the row's weights",
            legs.len(),
            counts,
        )?;
        let Some(Some(postings)) = built else {
            if built.is_none() {
                return Ok(RowFate::Skipped(SkipCause::RowLocalFailure));
            }
            tracing::warn!(
                location = location_of(raw),
                "the elided leg is the only leg that resolved, and the document gives it no \
                 single amount — its concrete legs are absent, net to zero, name a \
                 commodity that resolves to nothing registered, or span several \
                 commodities; skipping the transaction"
            );
            counts.note(
                location_of(raw),
                SkipCause::UndeterminedResidual,
                "the elided leg is the only leg that resolved".to_owned(),
            );
            counts.charge(SkipCause::UndeterminedResidual, legs.len());
            return Ok(RowFate::Skipped(SkipCause::UndeterminedResidual));
        };

        // A freshly imported transaction may hold fewer legs than the document
        // did, so it can be unbalanced (an accepted state). Unless the document
        // states a reconciliation, it stays `Unreconciled` until its remaining
        // legs arrive.
        let tx = Transaction::builder()
            .id(TransactionId::new())
            .date(raw.date)
            .description(raw.description.clone())
            .metadata(resolve_metadata(
                self.accounts,
                location_of(raw),
                &raw.metadata,
            ))
            .tag_ids(resolve_tag_ids(&raw.tags, &self.tags))
            .postings(postings.clone())
            .reconciliation(
                raw.native
                    .as_ref()
                    .and_then(|native| native.reconciliation)
                    .unwrap_or(Reconciliation::Unreconciled),
            )
            .created_at(Timestamp::now())
            .build();

        let written = self.sink.create(raw, tx, &postings, legs).await;

        let Some(warnings) =
            row_local_value(written, raw, "creating the transaction", legs.len(), counts)?
        else {
            return Ok(RowFate::Skipped(SkipCause::RowLocalFailure));
        };
        counts.push_warnings(warnings);

        counts.new_transactions = counts.new_transactions.saturating_add(1_usize);
        Ok(RowFate::Create)
    }

    /// Appends the legs an earlier run could not persist to the transaction it
    /// created.
    ///
    /// Only the inserted postings' own tags are applied — `raw.tags`, the
    /// document's transaction-level tags, are not, because `owner` already
    /// exists and a re-import must not revise a transaction's own fields (the
    /// same invariant that keeps its note from being overwritten, see
    /// `attaching_a_leg_does_not_revise_transaction_metadata`). The one wrinkle:
    /// the pre-pass still creates and reports those paths in
    /// [`ImportOutcome::created_tags`] even when this path ends up linking
    /// nothing to them, since creation happens before any row decides whether
    /// it is creating or attaching.
    ///
    /// # Arguments
    ///
    /// * `raw` - The document transaction.
    /// * `candidates` - Every leg of the document, flagged as stored or not.
    /// * `owner` - The transaction its stored legs belong to.
    /// * `counts` - Run totals to update.
    ///
    /// # Returns
    ///
    /// What became of the row, and the postings it adopted with their legs.
    ///
    /// # Errors
    ///
    /// Returns [`crate::BcError`] on query or insert failure.
    #[expect(
        clippy::too_many_lines,
        reason = "the lookups, corroboration, logging and write are one decision whose \
                  exits each name the row's fate"
    )]
    async fn attach<'leg>(
        &mut self,
        raw: &RawTransaction,
        candidates: &[Candidate<'leg>],
        owner: &TransactionId,
        counts: &mut Counts,
    ) -> BcResult<(RowFate, Vec<(PostingId, &'leg LegPlan)>)> {
        let unstored = candidates.iter().filter(|c| !c.stored).count();
        if unstored == 0 {
            return Ok((
                RowFate::AlreadyImported {
                    owner: owner.clone(),
                },
                Vec::new(),
            ));
        }

        // Both lookups precede any write *of this row*, but not of the run: they
        // read live, inside the write loop, so an earlier row of the same run
        // could in principle have changed what they return. What stops it is the
        // occurrence slot. A leg matches an owner through
        // `(account, fingerprint, occurrence)`, `allocate_occurrences` hands each
        // leg of the run a distinct slot within that key, and a slot is claimed
        // by at most one stored leg — so no two rows of one run can match the
        // same owner, and no row sees this transaction after another row of the
        // same run has appended to it. Relaxing corroboration, or allocating
        // slots per row rather than per run, breaks that and makes this a stale
        // read.
        //
        // One hole in the argument, recorded rather than closed. `existing_legs`
        // does not join `postings`, so a reference whose posting was deleted
        // still names its owner while contributing no posting for a row to
        // explain. That construct can leave a real run failing corroboration
        // where a plan does not, which is the one place the two can part
        // company. It is the run that is the more conservative of the two, so
        // the plan over-promises rather than the run over-writing — the safe
        // direction for a report, and the reason this is a note and not a fix.
        //
        // A failure of either lookup is row-local: one unreadable candidate must
        // not abort a run whose other rows are fine.
        let looked_up: BcResult<(Transaction, HashMap<String, crate::PostingProvenance>)> = async {
            let candidate = self.transactions.find_by_id(owner).await?;
            let provenance = self.sources.provenance_by_posting(owner).await?;
            Ok((candidate, provenance))
        }
        .await;
        let Some((candidate, provenance)) = row_local_value(
            looked_up,
            raw,
            "reading the matched transaction",
            unstored,
            counts,
        )?
        else {
            return Ok((RowFate::Skipped(SkipCause::RowLocalFailure), Vec::new()));
        };

        let Some(Corroborated {
            adoptions,
            insertions,
        }) = corroborate(&candidate, candidates, &provenance)
        else {
            tracing::warn!(
                location = location_of(raw),
                transaction = %owner,
                "a posting of the matched transaction is not explained by this document \
                 transaction; skipping rather than grafting a leg onto the wrong transaction"
            );
            counts.note(
                location_of(raw),
                SkipCause::FailedCorroboration,
                format!("transaction {owner}"),
            );
            counts.charge(SkipCause::FailedCorroboration, unstored);
            return Ok((RowFate::Skipped(SkipCause::FailedCorroboration), Vec::new()));
        };

        // Appending a leg to a balanced, reconciled transaction unbalances it.
        // That is allowed — a partial import can legitimately have been
        // reconciled — but the user must be told their reconciliation is stale.
        if !insertions.is_empty() && candidate.reconciliation() != Reconciliation::Unreconciled {
            tracing::warn!(
                location = location_of(raw),
                transaction = %owner,
                reconciliation = ?candidate.reconciliation(),
                postings = insertions.len(),
                "attaching a leg to a transaction that is no longer unreconciled; its \
                 reconciliation no longer reflects its postings"
            );
        }

        for (posting_id, _leg) in &adoptions {
            tracing::info!(
                location = location_of(raw),
                transaction = %owner,
                posting = %posting_id,
                "this leg is already present as a posting with no provenance; recording the \
                 import against it rather than adding a second copy"
            );
        }

        // The candidate already holds a concrete leg, so an unstored elided leg
        // stays elided here — there is a sibling for it to be derived from.
        let postings: Vec<Posting> = insertions
            .iter()
            .map(|leg| leg.posting(None, &self.tags))
            .collect();

        let stored: Vec<StoredPosting<'_>> = candidate
            .postings()
            .iter()
            .map(|posting| StoredPosting {
                account_path: self.accounts.path_of(posting.account_id()),
                posting,
            })
            .collect();

        let written = self
            .sink
            .attach(
                raw,
                owner,
                candidate.date(),
                &stored,
                &postings,
                &insertions,
                &adoptions,
            )
            .await;

        let Some(warnings) = row_local_value(
            written,
            raw,
            "appending the unstored legs",
            unstored,
            counts,
        )?
        else {
            return Ok((RowFate::Skipped(SkipCause::RowLocalFailure), Vec::new()));
        };
        counts.push_warnings(warnings);

        counts.attached_postings = counts.attached_postings.saturating_add(unstored);
        Ok((
            RowFate::Attach {
                owner: owner.clone(),
            },
            adoptions,
        ))
    }

    /// Adds the metadata keys that `raw` states and the transaction it was
    /// imported as lacks. Does nothing unless the run was asked to fill.
    ///
    /// Only legs that an earlier run stored, or that this one adopted, are
    /// filled. A leg this run inserted brought its metadata with it, and a
    /// leg the user deleted has nowhere to put any.
    ///
    /// # Arguments
    ///
    /// * `raw` - The document transaction.
    /// * `legs` - Its planned legs.
    /// * `slots` - What held each leg's slot before the run, index-aligned
    ///   with `legs`.
    /// * `adopted` - The postings this run adopted, with their legs.
    /// * `owner` - The transaction the row was imported as.
    /// * `counts` - Run totals, for a failure local to the row.
    ///
    /// # Errors
    ///
    /// Returns [`crate::BcError`] on query or insert failure.
    async fn fill(
        &mut self,
        raw: &RawTransaction,
        legs: &[LegPlan],
        slots: &[Option<StoredLeg>],
        adopted: &[(PostingId, &LegPlan)],
        owner: &TransactionId,
        counts: &mut Counts,
    ) -> BcResult<()> {
        let Some(filler) = &self.filler else {
            return Ok(());
        };
        if raw.metadata.is_empty() && legs.iter().all(|leg| leg.metadata.is_empty()) {
            return Ok(());
        }
        // The legs that place the row on `owner`: all but the deleted ones.
        let placed: Vec<(&LegPlan, Option<&PostingId>)> = legs
            .iter()
            .zip(slots)
            .filter_map(|(leg, slot)| match slot {
                None => Some((leg, None)),
                Some(stored) => stored.posting.as_ref().map(|posting| (leg, Some(posting))),
            })
            .collect();
        if placed.is_empty() {
            return Ok(());
        }

        let on_owner: Vec<&LegPlan> = placed.iter().map(|&(leg, _)| leg).collect();
        let entries = resolve_metadata(self.accounts, location_of(raw), &raw.metadata);
        let mut stated = vec![filler.row_states(raw, &on_owner, &self.existing, entries)];
        stated.extend(
            placed
                .iter()
                .filter_map(|&(leg, posting)| Some((posting?, leg)))
                .chain(adopted.iter().map(|&(ref posting, leg)| (posting, leg)))
                .map(|(posting, leg)| filler.leg_states(posting, leg, &self.existing)),
        );

        // Someone may have deleted the transaction, or merged it into another,
        // since the run read its source references.
        let attempt = self
            .sink
            .fill(self.transactions.pool(), owner, &stated)
            .await
            .map_err(|error| {
                if let crate::BcError::NotFound(id) = error {
                    crate::BcError::BadData(format!("{id} is gone since the run started"))
                } else {
                    error
                }
            });
        let decision = row_local_value(attempt, raw, "filling the metadata", 0, counts)?;
        if let (Some(decided), Some(Filler { tally, .. })) = (decision, &mut self.filler) {
            tally.count(decided);
        }
        Ok(())
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_models::AccountType;
    use bc_models::Amount;
    use bc_models::CommodityCode;
    use bc_models::CommodityId;
    use bc_models::Quote;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;
    use sqlx::SqlitePool;

    use super::*;
    use crate::AccountClose;
    use crate::AccountOpen;
    use crate::BalanceCheck;
    use crate::BalanceCheckStatus;
    use crate::BalanceDrift;
    use crate::DeclarationKind;
    use crate::DeleteMode;
    use crate::DriftCause;
    use crate::DriftKind;
    use crate::NativePosting;
    use crate::NativeTransaction;
    use crate::PathSpec;
    use crate::RawPosting;
    use crate::RejectedRow;
    use crate::ReleaseTarget;
    use crate::SourceLocation;
    use crate::UncheckedReason;
    use crate::account::Cascade;

    /// Builds a text metadata entry, panicking on a key the tests wrote wrong.
    fn meta_text(key: &str, value: &str) -> RawMetaEntry {
        RawMetaEntry::resolved(
            MetaKey::new(key).expect("test key must be valid"),
            MetaValue::Text(value.to_owned()),
        )
    }

    /// Builds a date metadata entry, panicking on a key the tests wrote wrong.
    fn meta_date(key: &str, when: jiff::civil::Date) -> RawMetaEntry {
        RawMetaEntry::resolved(
            MetaKey::new(key).expect("test key must be valid"),
            MetaValue::Date(when),
        )
    }

    /// Builds an unresolved account-path metadata entry.
    fn meta_account(key: &str, path: &str) -> RawMetaEntry {
        RawMetaEntry::account_path(MetaKey::new(key).expect("test key must be valid"), path)
    }

    /// Builds the service bundle every test needs.
    struct Services {
        transactions: crate::TransactionService,
        sources: crate::SourceService,
        accounts: crate::AccountService,
        commodities: crate::CommodityService,
        batches: crate::ImportBatchService,
        tags: crate::TagService,
    }

    /// Creates the five services over one pool, with the default commodity set
    /// seeded — every leg's code is now resolved against the registry, so a run
    /// over an empty one would skip every leg for want of a commodity.
    async fn services(pool: &SqlitePool) -> Services {
        let commodities = crate::CommodityService::new(pool.clone());
        commodities
            .seed_defaults()
            .await
            .expect("seed the default commodities");
        Services {
            transactions: crate::TransactionService::new(pool.clone()),
            sources: crate::SourceService::new(pool.clone()),
            accounts: crate::AccountService::new(pool.clone()),
            commodities,
            batches: crate::ImportBatchService::new(pool.clone()),
            tags: crate::TagService::new(pool.clone()),
        }
    }

    /// Runs an import with no profile, under the "test" importer name.
    async fn run(svcs: &Services, raws: &[RawTransaction]) -> ImportOutcome {
        execute_import(
            &svcs.transactions,
            &svcs.sources,
            &svcs.accounts,
            &svcs.commodities,
            &svcs.tags,
            &svcs.batches,
            None,
            "test",
            &[],
            raws,
            false,
        )
        .await
        .expect("import")
    }

    /// Creates `Assets:Bank` and `Expenses:Food`, returning their leaf IDs.
    async fn two_account_tree(pool: &SqlitePool) -> (AccountId, AccountId) {
        let svc = crate::AccountService::new(pool.clone());
        let assets = svc
            .create()
            .name("Assets")
            .account_type(AccountType::Asset)
            .call()
            .await
            .expect("Assets");
        let bank = svc
            .create()
            .name("Bank")
            .account_type(AccountType::Asset)
            .parent_id(&assets)
            .call()
            .await
            .expect("Bank");
        let expenses = svc
            .create()
            .name("Expenses")
            .account_type(AccountType::Expense)
            .call()
            .await
            .expect("Expenses");
        let food = svc
            .create()
            .name("Food")
            .account_type(AccountType::Expense)
            .parent_id(&expenses)
            .call()
            .await
            .expect("Food");
        (bank, food)
    }

    /// Creates only `Assets:Bank`, leaving `Expenses:Food` absent.
    async fn bank_only_tree(pool: &SqlitePool) -> AccountId {
        let svc = crate::AccountService::new(pool.clone());
        let assets = svc
            .create()
            .name("Assets")
            .account_type(AccountType::Asset)
            .call()
            .await
            .expect("Assets");
        svc.create()
            .name("Bank")
            .account_type(AccountType::Asset)
            .parent_id(&assets)
            .call()
            .await
            .expect("Bank")
    }

    /// Creates `Expenses:Food`, returning its leaf ID.
    async fn add_food(pool: &SqlitePool) -> AccountId {
        let svc = crate::AccountService::new(pool.clone());
        let expenses = svc
            .create()
            .name("Expenses")
            .account_type(AccountType::Expense)
            .call()
            .await
            .expect("Expenses");
        svc.create()
            .name("Food")
            .account_type(AccountType::Expense)
            .parent_id(&expenses)
            .call()
            .await
            .expect("Food")
    }

    /// Creates an account beside `sibling`, under the same parent.
    async fn sibling_of(
        pool: &SqlitePool,
        sibling: &AccountId,
        name: &str,
        ty: AccountType,
    ) -> AccountId {
        let svc = crate::AccountService::new(pool.clone());
        let existing = svc.find_by_id(sibling).await.expect("sibling account");
        svc.create()
            .name(name)
            .account_type(ty)
            .maybe_parent_id(existing.parent_id())
            .call()
            .await
            .expect("create sibling")
    }

    /// A posting leg on `account`; `None` elides the amount.
    fn leg(account: &str, amount: Option<i64>) -> RawPosting {
        RawPosting::builder()
            .account(account)
            .maybe_amount(
                amount.map(|value| Amount::new(Decimal::from(value), CommodityCode::new("AUD"))),
            )
            .build()
    }

    /// A transaction dated 2025-06-27, named `description`, with `legs`.
    fn raw_with(description: &str, legs: Vec<RawPosting>) -> RawTransaction {
        RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description(description)
            .postings(legs)
            .build()
    }

    /// Returns the transaction owning the single posting on `account`.
    async fn owner_of_posting(pool: &SqlitePool, account: &AccountId) -> String {
        sqlx::query_scalar("SELECT transaction_id FROM postings WHERE account_id = ?")
            .bind(account.to_string())
            .fetch_one(pool)
            .await
            .expect("posting owner")
    }

    /// Counts the postings of one transaction.
    async fn postings_of(pool: &SqlitePool, transaction: &str) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM postings WHERE transaction_id = ?")
            .bind(transaction)
            .fetch_one(pool)
            .await
            .expect("count postings of transaction")
    }

    /// Counts the postings booked to one account.
    async fn postings_of_account(pool: &SqlitePool, account: &AccountId) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM postings WHERE account_id = ?")
            .bind(account.to_string())
            .fetch_one(pool)
            .await
            .expect("count postings of account")
    }

    /// A two-leg transaction: `Expenses:Food` +50, `Assets:Bank` elided.
    fn split_raw(description: &str) -> RawTransaction {
        RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description(description)
            .postings(vec![
                RawPosting::builder()
                    .account("Expenses:Food")
                    .maybe_amount(Some(Amount::new(
                        Decimal::from(50_i64),
                        CommodityCode::new("AUD"),
                    )))
                    .build(),
                RawPosting::builder().account("Assets:Bank").build(),
            ])
            .build()
    }

    /// A transaction with `concrete` legs — each `(account, amount, code)` —
    /// plus an elided leg on `Assets:Bank`.
    fn row_with_elided_bank(description: &str, concrete: &[(&str, i64, &str)]) -> RawTransaction {
        let mut postings: Vec<RawPosting> = concrete
            .iter()
            .map(|(account, amount, code)| {
                RawPosting::builder()
                    .account(*account)
                    .maybe_amount(Some(Amount::new(
                        Decimal::from(*amount),
                        CommodityCode::new(*code),
                    )))
                    .build()
            })
            .collect();
        postings.push(RawPosting::builder().account("Assets:Bank").build());
        raw_with(description, postings)
    }

    fn raw(desc: &str, amount: i64) -> RawTransaction {
        RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description(desc)
            .postings(vec![
                RawPosting::builder()
                    .account("Assets:Bank")
                    .maybe_amount(Some(Amount::new(
                        Decimal::from(amount),
                        CommodityCode::new("AUD"),
                    )))
                    .build(),
            ])
            .build()
    }

    async fn tx_count(pool: &SqlitePool) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM transactions")
            .fetch_one(pool)
            .await
            .expect("count transactions")
    }

    async fn posting_count(pool: &SqlitePool) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM postings")
            .fetch_one(pool)
            .await
            .expect("count postings")
    }

    /// Counts stored source references.
    async fn source_count(pool: &SqlitePool) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM transaction_sources")
            .fetch_one(pool)
            .await
            .expect("count sources")
    }

    /// Reads the `note` column of the single posting booked to `account`.
    async fn note_of_posting(pool: &SqlitePool, account: &AccountId) -> Option<String> {
        sqlx::query_scalar(
            "SELECT m.value_text FROM posting_metadata m \
             JOIN postings p ON m.posting_id = p.id \
             WHERE p.account_id = ? AND m.key = 'note'",
        )
        .bind(account.to_string())
        .fetch_optional(pool)
        .await
        .expect("posting note")
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn posting_note_is_persisted(pool: SqlitePool) {
        let (bank, _food) = two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let raw = raw_with(
            "coffee",
            vec![
                RawPosting::builder()
                    .account("Assets:Bank")
                    .maybe_amount(Some(Amount::new(
                        Decimal::from(50_i64),
                        CommodityCode::new("AUD"),
                    )))
                    .metadata(vec![meta_text("note", "paid by card")])
                    .build(),
            ],
        );

        run(&svcs, &[raw]).await;

        assert_eq!(
            note_of_posting(&pool, &bank).await,
            Some("paid by card".to_owned())
        );
    }

    /// Reads the stored reconciliation state of the single transaction.
    async fn reconciliation_of_transaction(pool: &SqlitePool) -> String {
        sqlx::query_scalar("SELECT reconciliation FROM transactions")
            .fetch_one(pool)
            .await
            .expect("transaction reconciliation")
    }

    /// Reads the spread window stored on the single posting of `account`.
    async fn spread_of_posting(
        pool: &SqlitePool,
        account: &AccountId,
    ) -> (Option<String>, Option<String>) {
        sqlx::query_as("SELECT spread_from, spread_until FROM postings WHERE account_id = ?")
            .bind(account.to_string())
            .fetch_one(pool)
            .await
            .expect("posting spread")
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn import_honours_native_reconciliation_and_spread(pool: SqlitePool) {
        let (bank, _food) = two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let raw = RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description("insurance")
            .postings(vec![
                RawPosting::builder()
                    .account("Assets:Bank")
                    .maybe_amount(Some(Amount::new(
                        Decimal::from(120_i64),
                        CommodityCode::new("AUD"),
                    )))
                    .native(
                        NativePosting::builder()
                            .spread_from(date(2025, 7, 1))
                            .spread_until(date(2026, 6, 30))
                            .build(),
                    )
                    .build(),
            ])
            .native(
                NativeTransaction::builder()
                    .reconciliation(Reconciliation::Reconciled)
                    .build(),
            )
            .build();

        run(&svcs, &[raw]).await;

        assert_eq!(reconciliation_of_transaction(&pool).await, "reconciled");
        assert_eq!(
            spread_of_posting(&pool, &bank).await,
            (Some("2025-07-01".to_owned()), Some("2026-06-30".to_owned()))
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_inverted_spread_is_stored_with_a_warning(pool: SqlitePool) {
        let (bank, _food) = two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let raw = RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description("insurance")
            .postings(vec![
                RawPosting::builder()
                    .account("Assets:Bank")
                    .amount(Amount::new(
                        Decimal::from(120_i64),
                        CommodityCode::new("AUD"),
                    ))
                    .native(
                        NativePosting::builder()
                            .spread_from(date(2026, 6, 30))
                            .spread_until(date(2025, 7, 1))
                            .build(),
                    )
                    .build(),
            ])
            .build();
        let expected = Warning::InvertedSpread {
            account_id: bank.clone(),
            account_path: "Assets:Bank".to_owned(),
            spread_from: date(2026, 6, 30),
            spread_until: date(2025, 7, 1),
        };

        let planned = plan(&svcs, std::slice::from_ref(&raw)).await;
        assert!(
            planned.warnings.contains(&expected),
            "{:?}",
            planned.warnings
        );

        let outcome = run(&svcs, &[raw]).await;
        assert_eq!(outcome.warnings, vec![expected]);
        assert_eq!(
            spread_of_posting(&pool, &bank).await,
            (Some("2026-06-30".to_owned()), Some("2025-07-01".to_owned()))
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn import_without_native_stays_unreconciled(pool: SqlitePool) {
        let (bank, _food) = two_account_tree(&pool).await;
        let svcs = services(&pool).await;

        run(&svcs, &[raw("coffee", 5)]).await;

        assert_eq!(reconciliation_of_transaction(&pool).await, "unreconciled");
        assert_eq!(spread_of_posting(&pool, &bank).await, (None, None));
    }

    /// Reads the `note` column of the single stored transaction.
    async fn note_of_transaction(pool: &SqlitePool) -> Option<String> {
        sqlx::query_scalar("SELECT value_text FROM transaction_metadata WHERE key = 'note'")
            .fetch_optional(pool)
            .await
            .expect("transaction note")
    }

    /// Reads every date-keyed metadata entry of the single transaction, in
    /// display order.
    async fn dates_of_transaction(pool: &SqlitePool) -> Vec<(String, String)> {
        sqlx::query_as(
            "SELECT m.key, m.value_text FROM transaction_metadata m \
             JOIN metadata_keys k ON m.key = k.key \
             WHERE k.value_type = 'date' ORDER BY m.position",
        )
        .fetch_all(pool)
        .await
        .expect("transaction dates")
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn transaction_note_and_dates_persist_as_metadata(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let raw = RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description("groceries")
            .metadata(vec![
                meta_text("note", "split with flatmate"),
                meta_date("settled", date(2025, 6, 29)),
                meta_date("posted", date(2025, 6, 28)),
            ])
            .postings(vec![leg("Assets:Bank", Some(50_i64))])
            .build();

        run(&svcs, &[raw]).await;

        assert_eq!(
            note_of_transaction(&pool).await,
            Some("split with flatmate".to_owned())
        );
        assert_eq!(
            dates_of_transaction(&pool).await,
            vec![
                ("settled".to_owned(), "2025-06-29".to_owned()),
                ("posted".to_owned(), "2025-06-28".to_owned()),
            ],
            "entries keep the order the document stated them in"
        );
    }

    /// Reads the stored text and account foreign key of the single entry filed
    /// under `key`.
    async fn entry_under(pool: &SqlitePool, key: &str) -> Option<(String, Option<String>)> {
        sqlx::query_as("SELECT value_text, value_account FROM transaction_metadata WHERE key = ?")
            .bind(key)
            .fetch_optional(pool)
            .await
            .expect("metadata entry")
    }

    /// Imports one transaction carrying `stated` as an account-valued entry.
    async fn run_with_counterparty(pool: &SqlitePool, stated: &str) {
        let svcs = services(pool).await;
        let raw = RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description("groceries")
            .metadata(vec![meta_account("counterparty", stated)])
            .postings(vec![leg("Assets:Bank", Some(50_i64))])
            .build();
        run(&svcs, &[raw]).await;
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_account_path_in_metadata_binds_to_that_account(pool: SqlitePool) {
        let (_bank, food) = two_account_tree(&pool).await;

        run_with_counterparty(&pool, "Expenses:Food").await;

        assert_eq!(
            entry_under(&pool, "counterparty").await,
            Some(("Expenses:Food".to_owned(), Some(food.to_string()))),
            "a bound account is stored by id, with its path for a human to read"
        );
    }

    /// A plugin has no account tree, so it can only name an account by path. A
    /// path the tree does not hold costs the binding, never the entry: the text
    /// survives for the user to repair.
    #[sqlx::test(migrations = "./migrations")]
    async fn an_account_path_naming_nothing_stays_text(pool: SqlitePool) {
        two_account_tree(&pool).await;

        run_with_counterparty(&pool, "Assets:Nowhere").await;

        assert_eq!(
            entry_under(&pool, "counterparty").await,
            Some(("Assets:Nowhere".to_owned(), None))
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_malformed_account_path_stays_text(pool: SqlitePool) {
        two_account_tree(&pool).await;

        run_with_counterparty(&pool, "").await;

        assert_eq!(
            entry_under(&pool, "counterparty").await,
            Some((String::new(), None))
        );
    }

    /// Reads the stored text and account foreign key of the single entry filed
    /// under `key` on the leg booked to `account`.
    async fn leg_entry_under(
        pool: &SqlitePool,
        account: &AccountId,
        key: &str,
    ) -> Option<(String, Option<String>)> {
        sqlx::query_as(
            "SELECT m.value_text, m.value_account FROM posting_metadata m \
             JOIN postings p ON m.posting_id = p.id \
             WHERE p.account_id = ? AND m.key = ?",
        )
        .bind(account.to_string())
        .bind(key)
        .fetch_optional(pool)
        .await
        .expect("leg metadata entry")
    }

    /// Imports one transaction whose only leg states `stated` as an
    /// account-valued entry.
    async fn run_with_leg_counterparty(pool: &SqlitePool, stated: &str) {
        let svcs = services(pool).await;
        let raw = raw_with(
            "groceries",
            vec![
                RawPosting::builder()
                    .account("Assets:Bank")
                    .maybe_amount(Some(Amount::new(
                        Decimal::from(50_i64),
                        CommodityCode::new("AUD"),
                    )))
                    .metadata(vec![meta_account("counterparty", stated)])
                    .build(),
            ],
        );
        run(&svcs, &[raw]).await;
    }

    /// A leg's entries reach the resolver down a different call path from a
    /// row's — `resolve_leg` rather than the writer — so binding is asserted on
    /// each owner rather than inferred from the other.
    #[sqlx::test(migrations = "./migrations")]
    async fn an_account_path_on_a_leg_binds_to_that_account(pool: SqlitePool) {
        let (bank, food) = two_account_tree(&pool).await;

        run_with_leg_counterparty(&pool, "Expenses:Food").await;

        assert_eq!(
            leg_entry_under(&pool, &bank, "counterparty").await,
            Some(("Expenses:Food".to_owned(), Some(food.to_string())))
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_account_path_on_a_leg_naming_nothing_stays_text(pool: SqlitePool) {
        let (bank, _food) = two_account_tree(&pool).await;

        run_with_leg_counterparty(&pool, "Assets:Nowhere").await;

        assert_eq!(
            leg_entry_under(&pool, &bank, "counterparty").await,
            Some(("Assets:Nowhere".to_owned(), None))
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_repeated_date_label_becomes_two_entries(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let raw = RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description("groceries")
            .metadata(vec![
                meta_date("posted", date(2025, 6, 28)),
                meta_date("posted", date(2025, 6, 30)),
                meta_date("settled", date(2025, 6, 29)),
            ])
            .postings(vec![leg("Assets:Bank", Some(50_i64))])
            .build();

        let outcome = run(&svcs, &[raw]).await;

        // Metadata permits repeated keys, so both `posted` entries are kept.
        // They previously had to be deduplicated because `transaction_dates`
        // was keyed by `(transaction_id, label)`; dropping one now would
        // discard data for no reason.
        assert_eq!(outcome.new_transactions, 1);
        assert_eq!(
            dates_of_transaction(&pool).await,
            vec![
                ("posted".to_owned(), "2025-06-28".to_owned()),
                ("posted".to_owned(), "2025-06-30".to_owned()),
                ("settled".to_owned(), "2025-06-29".to_owned()),
            ]
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn attaching_a_leg_does_not_revise_transaction_metadata(pool: SqlitePool) {
        // First run: only Assets:Bank exists, so the Expenses:Food leg is skipped
        // and the transaction is created carrying the document's note.
        bank_only_tree(&pool).await;
        let svcs = services(&pool).await;
        let first = RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description("groceries")
            .metadata(vec![meta_text("note", "original note")])
            .postings(vec![
                leg("Assets:Bank", Some(-50_i64)),
                leg("Expenses:Food", Some(50_i64)),
            ])
            .build();
        run(&svcs, &[first]).await;

        // Second run: the account now exists and the document's note has changed.
        // The missing leg attaches; the note must not follow it.
        add_food(&pool).await;
        let second = RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description("groceries")
            .metadata(vec![meta_text("note", "revised note")])
            .postings(vec![
                leg("Assets:Bank", Some(-50_i64)),
                leg("Expenses:Food", Some(50_i64)),
            ])
            .build();
        let outcome = run(&svcs, &[second]).await;

        assert_eq!(outcome.attached_postings, 1);
        assert_eq!(
            note_of_transaction(&pool).await,
            Some("original note".to_owned())
        );
    }

    /// `Writer::attach` deliberately does not apply `raw.tags` to the
    /// transaction it attaches onto — invariant 2 of the spec, and the sibling
    /// case to `attaching_a_leg_does_not_revise_transaction_metadata`, which
    /// pins the same invariant for the note. Naming a brand-new tag on the
    /// second run's document must not attach it to the existing transaction,
    /// even though the tag itself is still created and reported: the pre-pass
    /// that creates it runs before any row decides whether it is creating or
    /// attaching, so `created_tags` names the path while nothing links to it.
    /// If `attach` were changed to apply `raw.tags`, this would fail on the
    /// first assertion below.
    #[sqlx::test(migrations = "./migrations")]
    async fn attaching_a_leg_does_not_add_a_new_transaction_tag(pool: SqlitePool) {
        // First run: only Assets:Bank exists, so the Expenses:Food leg is skipped
        // and the transaction is created carrying no tags.
        bank_only_tree(&pool).await;
        let svcs = services(&pool).await;
        let first = RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description("groceries")
            .postings(vec![
                leg("Assets:Bank", Some(-50_i64)),
                leg("Expenses:Food", Some(50_i64)),
            ])
            .build();
        run(&svcs, &[first]).await;

        // Second run: the account now exists and the document names a new
        // transaction-level tag. The missing leg attaches; the tag must not.
        add_food(&pool).await;
        let second = RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description("groceries")
            .tags(vec!["urgent".to_owned()])
            .postings(vec![
                leg("Assets:Bank", Some(-50_i64)),
                leg("Expenses:Food", Some(50_i64)),
            ])
            .build();
        let outcome = run(&svcs, &[second]).await;

        assert_eq!(outcome.attached_postings, 1);
        assert!(
            tag_names_of_transaction(&pool).await.is_empty(),
            "attach must not apply the document's transaction-level tags"
        );
        assert_eq!(
            outcome.created_tags,
            vec!["urgent".to_owned()],
            "the pre-pass still creates and reports the tag, even though it links to nothing"
        );
    }

    /// `Writer::attach` is the one code path that builds a posting outside
    /// `Writer::create` — a leg an earlier run could not persist, joining the
    /// transaction that earlier run did create. It has its own `leg.posting(...)`
    /// call site, so it needs its own coverage that tags survive it.
    #[sqlx::test(migrations = "./migrations")]
    async fn an_attached_leg_carries_its_tags(pool: SqlitePool) {
        // First run: only Assets:Bank exists, so the Expenses:Food leg is skipped
        // and the transaction is created with just the Bank posting.
        bank_only_tree(&pool).await;
        let svcs = services(&pool).await;
        let first = RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description("groceries")
            .postings(vec![
                leg("Assets:Bank", Some(-50_i64)),
                leg("Expenses:Food", Some(50_i64)),
            ])
            .build();
        run(&svcs, &[first]).await;

        // Second run: Food now exists, so its leg attaches to the transaction the
        // first run created. This leg carries a tag the first run never saw.
        let food = add_food(&pool).await;
        let second = RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description("groceries")
            .postings(vec![
                leg("Assets:Bank", Some(-50_i64)),
                RawPosting::builder()
                    .account("Expenses:Food")
                    .maybe_amount(Some(Amount::new(
                        Decimal::from(50_i64),
                        CommodityCode::new("AUD"),
                    )))
                    .tags(vec!["reimbursable".to_owned()])
                    .build(),
            ])
            .build();
        let outcome = run(&svcs, &[second]).await;

        assert_eq!(outcome.attached_postings, 1);
        let posting_tags: Vec<String> = sqlx::query_scalar(
            "SELECT t.name FROM posting_tags pt \
             JOIN tags t ON t.id = pt.tag_id \
             JOIN postings p ON p.id = pt.posting_id \
             WHERE p.account_id = ? ORDER BY t.name",
        )
        .bind(food.to_string())
        .fetch_all(&pool)
        .await
        .expect("posting tag names");
        assert_eq!(posting_tags, vec!["reimbursable".to_owned()]);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn import_is_idempotent_and_incremental(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;

        let batch = vec![raw("COFFEE", -5), raw("LUNCH", -20)];

        let first = run(&svcs, &batch).await;
        assert_eq!(first.new_transactions, 2);
        assert_eq!(tx_count(&pool).await, 2);
        assert_eq!(
            posting_count(&pool).await,
            2,
            "each imported transaction has exactly one posting"
        );

        // Re-import the identical batch: nothing new.
        let second = run(&svcs, &batch).await;
        assert_eq!(second.new_transactions, 0);
        assert_eq!(second.attached_postings, 0);
        assert_eq!(tx_count(&pool).await, 2);

        // Append a genuinely new row: only it imports.
        let grown = vec![raw("COFFEE", -5), raw("LUNCH", -20), raw("DINNER", -40)];
        let third = run(&svcs, &grown).await;
        assert_eq!(third.new_transactions, 1);
        assert_eq!(tx_count(&pool).await, 3);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn import_reports_warnings_without_charging_a_skip(pool: SqlitePool) {
        let (bank, _food) = two_account_tree(&pool).await;
        let svcs = services(&pool).await;

        // Close the destination account before every imported row's date, via
        // direct SQL: `Service` exposes no method to set `closed_on` after
        // creation, so the write-time guard's own tests (`warning.rs`) seed it
        // the same way.
        sqlx::query("UPDATE accounts SET closed_on = ?1 WHERE id = ?2")
            .bind(date(2019, 1, 1).to_string())
            .bind(bank.to_string())
            .execute(&pool)
            .await
            .expect("seed closed_on");

        let batch = vec![raw("COFFEE", -5), raw("LUNCH", -20)];
        let outcome = run(&svcs, &batch).await;

        assert!(
            !outcome.warnings.is_empty(),
            "expected a closed-account warning"
        );
        assert_eq!(outcome.skipped_postings, 0, "a warning must not skip a leg");
        assert!(
            outcome.charged_by_cause.is_empty(),
            "{:?}",
            outcome.charged_by_cause
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_multi_row_import_into_one_closed_account_warns_once(pool: SqlitePool) {
        let (bank, _food) = two_account_tree(&pool).await;
        let svcs = services(&pool).await;

        sqlx::query("UPDATE accounts SET closed_on = ?1 WHERE id = ?2")
            .bind(date(2019, 1, 1).to_string())
            .bind(bank.to_string())
            .execute(&pool)
            .await
            .expect("seed closed_on");

        // Several rows, all posting to the same closed account: the write-time
        // guard raises one `PostingAfterAccountClosed` per posting it checks,
        // so without a collection-site dedup this would report one line per
        // row rather than one per account.
        let batch = vec![
            raw("COFFEE", -5),
            raw("LUNCH", -20),
            raw("DINNER", -40),
            raw("SNACK", -3),
        ];
        let outcome = run(&svcs, &batch).await;

        assert_eq!(outcome.new_transactions, 4);
        assert_eq!(outcome.skipped_postings, 0, "a warning must not skip a leg");
        assert_eq!(
            outcome
                .warnings
                .iter()
                .filter(|w| matches!(w, Warning::PostingAfterAccountClosed { .. }))
                .count(),
            1,
            "one closed-account warning per account for the whole run, not one per posting: \
             {:?}",
            outcome.warnings
        );
    }

    /// Builds a row posting `amount` of `code` into `Assets:Bank`.
    fn raw_in(desc: &str, amount: i64, code: &str) -> RawTransaction {
        RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description(desc)
            .postings(vec![
                RawPosting::builder()
                    .account("Assets:Bank")
                    .maybe_amount(Some(Amount::new(
                        Decimal::from(amount),
                        CommodityCode::new(code),
                    )))
                    .build(),
            ])
            .build()
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn each_undeclared_commodity_is_reported_once_per_account(pool: SqlitePool) {
        let (bank, _food) = two_account_tree(&pool).await;
        let svcs = services(&pool).await;

        // `Assets:Bank` declares AUD and nothing else.
        let aud: String = sqlx::query_scalar("SELECT id FROM commodities WHERE code = 'AUD'")
            .fetch_one(&pool)
            .await
            .expect("find AUD");
        sqlx::query(
            "INSERT INTO account_commodities (account_id, commodity_id, position) \
             VALUES (?1, ?2, 0)",
        )
        .bind(bank.to_string())
        .bind(&aud)
        .execute(&pool)
        .await
        .expect("declare AUD");

        // Two rows in BTC and two in ETH. Repeats of one code collapse, but the
        // two distinct codes are two distinct facts: reporting only the first
        // would send the user to fix BTC and leave them to rediscover ETH on
        // the next run.
        let batch = vec![
            raw_in("COIN", -1, "BTC"),
            raw_in("COIN AGAIN", -2, "BTC"),
            raw_in("ETHER", -3, "ETH"),
            raw_in("ETHER AGAIN", -4, "ETH"),
        ];
        let outcome = run(&svcs, &batch).await;

        assert_eq!(outcome.new_transactions, 4);
        assert_eq!(outcome.skipped_postings, 0, "a warning must not skip a leg");

        let mut codes: Vec<&str> = outcome
            .warnings
            .iter()
            .filter_map(|w| match *w {
                Warning::CommodityOutsideAccountList {
                    ref commodity_code, ..
                } => Some(commodity_code.as_str()),
                Warning::PostingBeforeAccountOpened { .. }
                | Warning::PostingsBeforeNewOpeningDate { .. }
                | Warning::PostingAfterAccountClosed { .. }
                | Warning::PostingIntoArchivedAccount { .. }
                | Warning::QuoteInOwnCommodity { .. }
                | Warning::DeclarationConflict { .. }
                | Warning::DeclarationNotApplied { .. }
                | Warning::InvertedSpread { .. }
                | Warning::LaterValuationExists { .. }
                | Warning::OtherCommodityHeld { .. }
                | Warning::DepreciationInOtherCommodity { .. }
                | Warning::Unbalanced { .. }
                | Warning::UnbalancedMerge { .. }
                | Warning::MergeMovedDate { .. }
                | Warning::BalanceDrift(_)
                | Warning::BudgetSignFlip { .. } => None,
            })
            .collect();
        codes.sort_unstable();
        assert_eq!(codes, vec!["BTC", "ETH"], "{:?}", outcome.warnings);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_attached_leg_into_a_closed_account_is_warned(pool: SqlitePool) {
        bank_only_tree(&pool).await;
        let svcs = services(&pool).await;
        let batch = vec![split_raw("SPLIT")];

        // `Expenses:Food` does not exist yet, so the first pass attaches only
        // the `Assets:Bank` leg and skips the other for want of an account.
        let first = run(&svcs, &batch).await;
        assert_eq!(first.skipped_postings, 1);
        assert_eq!(posting_count(&pool).await, 1);

        // The user creates the missing account, but it is already closed as of
        // a date before this row's — the second pass attaches the leg into it
        // anyway (warn, don't block), and must say so exactly as a freshly
        // created transaction would. This is the attach counterpart of
        // `import_reports_warnings_without_charging_a_skip`: only `Sink::create`
        // used to run the write-time guard, so a leg reaching an existing
        // transaction through `Sink::attach` warned on neither channel.
        let food = add_food(&pool).await;
        sqlx::query("UPDATE accounts SET closed_on = ?1 WHERE id = ?2")
            .bind(date(2019, 1, 1).to_string())
            .bind(food.to_string())
            .execute(&pool)
            .await
            .expect("seed closed_on");

        let second = run(&svcs, &batch).await;

        assert_eq!(
            second.new_transactions, 0,
            "the transaction already exists; it must not be duplicated"
        );
        assert_eq!(second.attached_postings, 1, "the leg is still attached");
        assert_eq!(
            posting_count(&pool).await,
            2,
            "the leg was written despite the warning"
        );
        assert_eq!(second.skipped_postings, 0, "a warning must not skip a leg");
        assert!(
            second
                .warnings
                .iter()
                .any(|w| matches!(w, Warning::PostingAfterAccountClosed { .. })),
            "attaching into a closed account must warn: {:?}",
            second.warnings
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn identical_rows_both_import_first_run(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;

        // Two legitimately identical rows (same day, narration, amount, no reference).
        let batch = vec![raw("COFFEE", -5), raw("COFFEE", -5)];
        let imported = run(&svcs, &batch).await;
        assert_eq!(
            imported.new_transactions, 2,
            "both identical rows import at occurrences 0 and 1"
        );
        assert_eq!(tx_count(&pool).await, 2);

        let again = run(&svcs, &batch).await;
        assert_eq!(again.new_transactions, 0, "re-import of both is a no-op");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn rows_without_a_concrete_amount_are_skipped(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;

        let amountless = RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description("PENDING")
            .postings(vec![RawPosting::builder().account("Assets:Bank").build()])
            .build();
        let batch = vec![raw("COFFEE", -5), amountless];

        let imported = run(&svcs, &batch).await;
        assert_eq!(
            imported.new_transactions, 1,
            "only the row with a concrete posting amount is imported"
        );
        assert_eq!(tx_count(&pool).await, 1);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn every_leg_of_a_multi_posting_row_is_persisted(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;

        let outcome = run(&svcs, &[split_raw("SPLIT")]).await;

        assert_eq!(outcome.new_transactions, 1);
        assert_eq!(outcome.skipped_postings, 0);
        assert_eq!(outcome.unresolved_accounts, Vec::<String>::new());
        assert_eq!(tx_count(&pool).await, 1);
        assert_eq!(
            posting_count(&pool).await,
            2,
            "both legs are persisted, not just the first"
        );
        assert_eq!(
            source_count(&pool).await,
            2,
            "provenance is per-leg, including the elided one"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn the_elided_leg_persists_without_an_amount(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        run(&svcs, &[split_raw("SPLIT")]).await;

        let elided_postings: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM postings WHERE amount IS NULL")
                .fetch_one(&pool)
                .await
                .expect("count");
        assert_eq!(
            elided_postings, 1,
            "the residual stays derived so later passes cannot invalidate it"
        );

        let elided_sources: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM transaction_sources WHERE amount IS NULL")
                .fetch_one(&pool)
                .await
                .expect("count");
        assert_eq!(elided_sources, 1);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_unresolvable_leg_is_skipped_and_the_rest_import(pool: SqlitePool) {
        // Only Assets:Bank exists; Expenses:Food does not.
        bank_only_tree(&pool).await;
        let svcs = services(&pool).await;

        let outcome = run(&svcs, &[split_raw("SPLIT")]).await;

        assert_eq!(outcome.new_transactions, 1, "the transaction still imports");
        assert_eq!(outcome.skipped_postings, 1);
        assert_eq!(
            outcome.unresolved_accounts,
            vec!["Expenses:Food".to_owned()],
            "the report names exactly what the user must create"
        );
        assert_eq!(
            posting_count(&pool).await,
            1,
            "only the resolvable leg persists"
        );

        // The batch record must attribute the skip to the cause it had, since a
        // later discard reasons from these numbers.
        let batch = svcs
            .batches
            .find_by_id(&outcome.batch_id)
            .await
            .expect("the batch record");
        let counts = batch.counts.expect("a closed batch reports its counts");
        assert_eq!(counts.skipped(), 1);
        assert_eq!(
            counts.unresolved_account_postings, 1,
            "the skip is attributed to the missing account, not to some other cause"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_second_pass_attaches_the_previously_missing_leg(pool: SqlitePool) {
        bank_only_tree(&pool).await;
        let svcs = services(&pool).await;
        let batch = vec![split_raw("SPLIT")];

        let first = run(&svcs, &batch).await;
        assert_eq!(first.skipped_postings, 1);
        assert_eq!(posting_count(&pool).await, 1);

        // The user creates the missing account and re-runs.
        add_food(&pool).await;

        let second = run(&svcs, &batch).await;

        assert_eq!(
            second.new_transactions, 0,
            "the transaction already exists; it must not be duplicated"
        );
        assert_eq!(second.attached_postings, 1);
        assert_eq!(tx_count(&pool).await, 1, "still exactly one transaction");
        assert_eq!(
            posting_count(&pool).await,
            2,
            "the missing leg was attached"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_second_pass_attaches_to_the_original_not_its_reversal(pool: SqlitePool) {
        bank_only_tree(&pool).await;
        let svcs = services(&pool).await;
        let batch = vec![split_raw("SPLIT")];
        run(&svcs, &batch).await;
        let original = svcs
            .transactions
            .list()
            .await
            .expect("list")
            .first()
            .map(|tx| tx.id().clone())
            .expect("imported");
        let reversal = svcs.transactions.reverse(&original).await.expect("reverse");
        add_food(&pool).await;

        let second = run(&svcs, &batch).await;

        assert_eq!(second.new_transactions, 0);
        assert_eq!(second.attached_postings, 1);
        assert_eq!(tx_count(&pool).await, 2);
        assert_eq!(postings_of(&pool, &original.to_string()).await, 2);
        assert_eq!(
            postings_of(&pool, &reversal.to_string()).await,
            2,
            "the reversal follows its original"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_fully_imported_row_is_a_no_op_on_re_import(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let batch = vec![split_raw("SPLIT")];

        run(&svcs, &batch).await;
        let again = run(&svcs, &batch).await;

        assert_eq!(again.new_transactions, 0);
        assert_eq!(again.attached_postings, 0);
        assert_eq!(tx_count(&pool).await, 1);
        assert_eq!(posting_count(&pool).await, 2);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn unresolved_accounts_are_deduplicated(pool: SqlitePool) {
        bank_only_tree(&pool).await;
        let svcs = services(&pool).await;

        let batch: Vec<RawTransaction> = (0_i32..25_i32)
            .map(|i| {
                raw_with(
                    &format!("SPLIT {i}"),
                    vec![
                        leg("Expenses:Food", Some(50)),
                        leg("Bills:Rent", Some(20)),
                        leg("Assets:Bank", None),
                    ],
                )
            })
            .collect();
        let outcome = run(&svcs, &batch).await;

        assert_eq!(outcome.skipped_postings, 50);
        assert_eq!(
            outcome.unresolved_accounts,
            vec!["Bills:Rent".to_owned(), "Expenses:Food".to_owned()],
            "each missing account is reported once, in sorted order, not 25 times each"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn two_elided_legs_skip_the_whole_transaction(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;

        let ambiguous = RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description("AMBIGUOUS")
            .postings(vec![
                RawPosting::builder().account("Assets:Bank").build(),
                RawPosting::builder().account("Expenses:Food").build(),
            ])
            .build();

        let outcome = run(&svcs, &[ambiguous]).await;

        assert_eq!(
            outcome.new_transactions, 0,
            "two elided legs make the residual ambiguous, so nothing persists"
        );
        assert_eq!(outcome.skipped_postings, 2);
        assert_eq!(tx_count(&pool).await, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_malformed_path_skips_only_its_own_leg(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;

        let malformed = RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description("BAD PATH")
            .postings(vec![
                RawPosting::builder()
                    .account("Expenses:Food")
                    .maybe_amount(Some(Amount::new(
                        Decimal::from(50_i64),
                        CommodityCode::new("AUD"),
                    )))
                    .build(),
                RawPosting::builder().account("Assets::Bank").build(),
            ])
            .build();

        let outcome = run(&svcs, &[malformed]).await;

        assert_eq!(outcome.new_transactions, 1);
        assert_eq!(outcome.skipped_postings, 1);
        assert_eq!(posting_count(&pool).await, 1);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn identical_legs_on_one_account_take_distinct_occurrences(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;

        // Two separate transactions whose Expenses:Food legs are identical.
        let batch = vec![split_raw("SPLIT"), split_raw("SPLIT")];
        let outcome = run(&svcs, &batch).await;

        assert_eq!(outcome.new_transactions, 2);
        let occurrences: Vec<i64> = sqlx::query_scalar(
            "SELECT occurrence FROM transaction_sources \
             WHERE amount IS NOT NULL ORDER BY occurrence",
        )
        .fetch_all(&pool)
        .await
        .expect("occurrences");
        assert_eq!(
            occurrences,
            vec![0, 1],
            "identical legs must occupy distinct slots or the UNIQUE key rejects them"
        );

        let again = run(&svcs, &batch).await;
        assert_eq!(again.new_transactions, 0, "re-import stays a no-op");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_leg_naming_an_archived_account_still_imports(pool: SqlitePool) {
        let (bank, food) = two_account_tree(&pool).await;
        crate::AccountService::new(pool.clone())
            .archive(&food, Cascade::Reject)
            .await
            .expect("archive Expenses:Food");
        let svcs = services(&pool).await;

        // Archiving records that an account is no longer in use; it does not make
        // history unimportable, so the leg persists and is only warned about.
        let outcome = run(&svcs, &[split_raw("SPLIT")]).await;

        assert_eq!(outcome.new_transactions, 1);
        assert_eq!(
            outcome.skipped_postings, 0,
            "an archived account resolves; it is not a missing one"
        );
        assert_eq!(outcome.unresolved_accounts, Vec::<String>::new());
        assert_eq!(postings_of_account(&pool, &food).await, 1);
        assert_eq!(postings_of_account(&pool, &bank).await, 1);

        // The resolution pass raises the warn-once version of this warning; the
        // write-time guard raises its own per-posting one for the same account,
        // which the collection site filters out so the two do not double up.
        assert_eq!(
            outcome
                .warnings
                .iter()
                .filter(|warning| matches!(warning, Warning::PostingIntoArchivedAccount { .. }))
                .count(),
            1,
            "{:?}",
            outcome.warnings
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn identical_legs_on_different_accounts_share_occurrence_zero(pool: SqlitePool) {
        let (bank, _food) = two_account_tree(&pool).await;
        sibling_of(&pool, &bank, "Cash", AccountType::Asset).await;
        let svcs = services(&pool).await;

        // Two legs of one transaction that fingerprint identically — same date,
        // narration, amount and (absent) reference — on different accounts. Slots
        // are allocated per account, so both take occurrence 0; keying on the
        // fingerprint alone would push the second to 1 and shift the ordinals a
        // later pass matches against.
        let document = raw_with(
            "TRANSFER",
            vec![
                leg("Assets:Bank", Some(-25)),
                leg("Assets:Cash", Some(-25)),
                leg("Expenses:Food", Some(50)),
            ],
        );
        let outcome = run(&svcs, core::slice::from_ref(&document)).await;
        assert_eq!(outcome.new_transactions, 1);

        let slots: Vec<(String, i64)> = sqlx::query_as(
            "SELECT account_id, occurrence FROM transaction_sources \
             WHERE amount = '-25' ORDER BY account_id",
        )
        .fetch_all(&pool)
        .await
        .expect("the two identical legs");
        assert_eq!(slots.len(), 2, "both legs are recorded");
        assert!(
            slots.iter().all(|(_account, occurrence)| *occurrence == 0),
            "each account's slots are counted independently, got {slots:?}"
        );

        let again = run(&svcs, &[document]).await;
        assert_eq!(
            again.new_transactions, 0,
            "and a re-import still recognises both legs"
        );
        assert_eq!(again.attached_postings, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_lone_resolvable_residual_carries_the_document_amount(pool: SqlitePool) {
        // Only Assets:Bank exists, and it is the elided leg: with no concrete
        // sibling to derive from, the residual the document states is persisted
        // so the account's balance is right straight away.
        bank_only_tree(&pool).await;
        let svcs = services(&pool).await;

        run(&svcs, &[split_raw("SPLIT")]).await;

        let amount: Option<String> = sqlx::query_scalar("SELECT amount FROM postings")
            .fetch_one(&pool)
            .await
            .expect("posting amount");
        assert_eq!(
            amount,
            Some("-50".to_owned()),
            "the residual over the document's concrete legs is materialised"
        );

        let source_amount: Option<String> =
            sqlx::query_scalar("SELECT amount FROM transaction_sources")
                .fetch_one(&pool)
                .await
                .expect("source amount");
        assert_eq!(
            source_amount, None,
            "provenance still fingerprints the empty amount, so the dedup key does \
             not depend on which siblings resolved"
        );
    }

    /// The residual is derived from the *raw* concrete legs, so its commodity
    /// code must be canonicalised exactly as any other leg's is — a
    /// materialised residual must never carry a non-canonical spelling into
    /// the database.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_materialised_residual_stores_the_canonical_spelling(pool: SqlitePool) {
        // Only Assets:Bank exists; Expenses:Food does not, so the elided Bank
        // leg is the only one that resolves and its residual is materialised.
        bank_only_tree(&pool).await;
        let svcs = services(&pool).await;

        run(
            &svcs,
            &[row_with_elided_bank(
                "SPLIT",
                &[("Expenses:Food", 50, "aud")],
            )],
        )
        .await;

        let stored: (Option<String>, Option<String>) =
            sqlx::query_as("SELECT amount, commodity FROM postings")
                .fetch_one(&pool)
                .await
                .expect("posting");
        assert_eq!(stored.0, Some("-50".to_owned()));
        assert_eq!(
            stored.1,
            Some("AUD".to_owned()),
            "the materialised residual is stored in the registry's canonical spelling, \
             not the document's own"
        );
    }

    /// Two spellings of one commodity among the concrete legs must sum as one
    /// commodity, not two — summing the raw spellings would leave `Balances`
    /// holding two entries and `document_residual` would report the row as
    /// spanning several commodities, when it in fact spans exactly one.
    #[sqlx::test(migrations = "./migrations")]
    async fn two_spellings_of_one_commodity_sum_as_one(pool: SqlitePool) {
        bank_only_tree(&pool).await;
        let svcs = services(&pool).await;

        let outcome = run(
            &svcs,
            &[row_with_elided_bank(
                "SPLIT",
                &[("Expenses:Food", 30, "aud"), ("Expenses:Fun", 20, "AUD")],
            )],
        )
        .await;

        assert_eq!(
            outcome.new_transactions, 1,
            "the residual is determined once the two spellings are merged"
        );
        let stored: (Option<String>, Option<String>) =
            sqlx::query_as("SELECT amount, commodity FROM postings")
                .fetch_one(&pool)
                .await
                .expect("posting");
        assert_eq!(
            stored.0,
            Some("-50".to_owned()),
            "the two spellings summed as one commodity, not two"
        );
        assert_eq!(stored.1, Some("AUD".to_owned()));
    }

    /// A residual whose only concrete leg names an unregistered commodity
    /// must not persist an unregistered code — the row is skipped, exactly as
    /// an absent, net-zero, or multi-commodity residual already is.
    #[sqlx::test(migrations = "./migrations")]
    async fn an_unresolvable_residual_commodity_skips_the_transaction(pool: SqlitePool) {
        bank_only_tree(&pool).await;
        let svcs = services(&pool).await;

        let outcome = run(
            &svcs,
            &[row_with_elided_bank(
                "SPLIT",
                &[("Expenses:Food", 50, "DOGE")],
            )],
        )
        .await;

        assert_eq!(
            outcome.new_transactions, 0,
            "the document does not determine a persistable residual"
        );
        assert_eq!(tx_count(&pool).await, 0);
        assert_eq!(posting_count(&pool).await, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_uncorroborated_candidate_is_not_grafted_onto(pool: SqlitePool) {
        bank_only_tree(&pool).await;
        let food = add_food(&pool).await;
        let svc = crate::AccountService::new(pool.clone());
        let expenses = svc.find_by_id(&food).await.expect("Food");
        svc.create()
            .name("Fun")
            .account_type(AccountType::Expense)
            .maybe_parent_id(expenses.parent_id())
            .call()
            .await
            .expect("Fun");
        let svcs = services(&pool).await;

        // The first document transaction imports whole.
        run(&svcs, &[split_raw("SPLIT")]).await;

        // A *different* document transaction whose Expenses:Food leg is
        // identical, so it matches the stored leg at the same occurrence, but
        // whose counter-leg names another account entirely.
        let lookalike = RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description("SPLIT")
            .postings(vec![
                RawPosting::builder()
                    .account("Expenses:Food")
                    .maybe_amount(Some(Amount::new(
                        Decimal::from(50_i64),
                        CommodityCode::new("AUD"),
                    )))
                    .build(),
                RawPosting::builder().account("Expenses:Fun").build(),
            ])
            .build();

        let outcome = run(&svcs, &[lookalike]).await;

        assert_eq!(
            outcome.attached_postings, 0,
            "the candidate holds a posting this document does not explain, so its \
             missing leg must not be grafted on"
        );
        assert_eq!(outcome.new_transactions, 0);
        assert_eq!(outcome.skipped_postings, 1);
        assert_eq!(
            posting_count(&pool).await,
            2,
            "the first transaction is left exactly as it was"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_missing_leg_attaches_to_the_transaction_owning_its_siblings(pool: SqlitePool) {
        let (bank, food) = two_account_tree(&pool).await;
        let svcs = services(&pool).await;

        // Two transactions sharing a date and a narration, so their identical
        // Expenses:Food legs collide on fingerprint; only the second names an
        // account that does not exist yet.
        let plain = raw_with(
            "COFFEE",
            vec![
                leg("Expenses:Food", Some(50)),
                leg("Assets:Bank", Some(-50)),
            ],
        );
        let with_fun = raw_with(
            "COFFEE",
            vec![
                leg("Expenses:Food", Some(50)),
                leg("Expenses:Fun", Some(30)),
                leg("Assets:Bank", None),
            ],
        );
        let batch = vec![plain, with_fun];

        let first = run(&svcs, &batch).await;
        assert_eq!(first.new_transactions, 2);
        assert_eq!(first.skipped_postings, 1, "only the Expenses:Fun leg waits");

        let fun = sibling_of(&pool, &food, "Fun", AccountType::Expense).await;
        let second = run(&svcs, &batch).await;

        assert_eq!(second.new_transactions, 0);
        assert_eq!(second.attached_postings, 1);
        assert_eq!(tx_count(&pool).await, 2, "still exactly two transactions");

        // The *elided* Assets:Bank posting belongs to the second transaction
        // alone, so it identifies which of the two candidates the leg had to land
        // on. (The first transaction's Assets:Bank leg is concrete.)
        let expected: String = sqlx::query_scalar(
            "SELECT transaction_id FROM postings WHERE account_id = ? AND amount IS NULL",
        )
        .bind(bank.to_string())
        .fetch_one(&pool)
        .await
        .expect("elided leg owner");
        assert_eq!(
            owner_of_posting(&pool, &fun).await,
            expected,
            "the leg must attach to the transaction owning its siblings, not merely \
             to a transaction that happens to share a leg"
        );
        assert_eq!(postings_of(&pool, &expected).await, 3);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_elided_leg_does_not_excuse_a_foreign_posting(pool: SqlitePool) {
        let (bank, _food) = two_account_tree(&pool).await;
        sibling_of(&pool, &bank, "Cash", AccountType::Asset).await;
        let svcs = services(&pool).await;

        // One statement imports whole, leaving Assets:Bank at -50.
        let imported = raw_with(
            "COFFEE",
            vec![
                leg("Expenses:Food", Some(50)),
                leg("Assets:Bank", Some(-50)),
            ],
        );
        run(&svcs, &[imported]).await;

        // A genuinely different transaction that happens to share the date, the
        // narration and the Expenses:Food leg, so that leg matches the stored one
        // and names the first transaction as the candidate. Its residual is -30,
        // not the -50 the candidate holds, so the candidate is not this
        // transaction and must not be appended to.
        let lookalike = raw_with(
            "COFFEE",
            vec![
                leg("Expenses:Food", Some(50)),
                leg("Assets:Cash", Some(-20)),
                leg("Assets:Bank", None),
            ],
        );
        let outcome = run(&svcs, &[lookalike]).await;

        assert_eq!(
            outcome.attached_postings, 0,
            "a posting is explained by the reference it carries, and this document \
             fixes no leg matching the candidate's stored Assets:Bank reference"
        );
        assert_eq!(outcome.new_transactions, 0);
        assert_eq!(outcome.skipped_postings, 2);
        assert_eq!(tx_count(&pool).await, 1);
        assert_eq!(
            posting_count(&pool).await,
            2,
            "the candidate keeps exactly the two legs it was imported with"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_residual_coinciding_with_a_foreign_posting_does_not_corroborate(pool: SqlitePool) {
        let (bank, food) = two_account_tree(&pool).await;
        sibling_of(&pool, &bank, "Cash", AccountType::Asset).await;
        sibling_of(&pool, &food, "Fun", AccountType::Expense).await;
        let svcs = services(&pool).await;

        // One statement imports whole, leaving Assets:Bank at -50.
        let imported = raw_with(
            "COFFEE",
            vec![
                leg("Expenses:Food", Some(50)),
                leg("Assets:Bank", Some(-50)),
            ],
        );
        run(&svcs, &[imported]).await;

        // A different transaction sharing the date, the narration and the
        // Expenses:Food leg, so that leg names the first transaction as the
        // candidate. Its extra legs net to zero, so its residual is -50 — exactly
        // what the candidate's Assets:Bank posting already holds. Matching on that
        // amount would corroborate a foreign transaction; matching on the stored
        // reference (which fingerprints -50, not an absent amount) refuses it.
        let lookalike = raw_with(
            "COFFEE",
            vec![
                leg("Expenses:Food", Some(50)),
                leg("Assets:Cash", Some(10)),
                leg("Expenses:Fun", Some(-10)),
                leg("Assets:Bank", None),
            ],
        );
        let outcome = run(&svcs, &[lookalike]).await;

        assert_eq!(
            outcome.attached_postings, 0,
            "a residual that coincides with a foreign posting's amount must not \
             corroborate the transaction holding it"
        );
        assert_eq!(outcome.new_transactions, 0);
        assert_eq!(outcome.skipped_postings, 3);
        assert_eq!(tx_count(&pool).await, 1);
        assert_eq!(
            posting_count(&pool).await,
            2,
            "the candidate keeps exactly the two legs it was imported with"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn legs_owned_by_several_transactions_are_skipped(pool: SqlitePool) {
        let (bank, _food) = two_account_tree(&pool).await;
        sibling_of(&pool, &bank, "Cash", AccountType::Asset).await;
        let svcs = services(&pool).await;

        // Two single-leg statements import as two separate transactions.
        let separate = vec![
            raw_with("ACME", vec![leg("Expenses:Food", Some(50))]),
            raw_with("ACME", vec![leg("Assets:Cash", Some(-20))]),
        ];
        let first = run(&svcs, &separate).await;
        assert_eq!(first.new_transactions, 2);

        // A document pairing those two legs: each is already owned, by a
        // different transaction, so which one it belongs to is unknowable.
        let paired = raw_with(
            "ACME",
            vec![
                leg("Expenses:Food", Some(50)),
                leg("Assets:Cash", Some(-20)),
            ],
        );
        let outcome = run(&svcs, &[paired]).await;

        assert_eq!(
            outcome.new_transactions, 0,
            "the legs already exist, so the document must not be duplicated"
        );
        assert_eq!(
            outcome.attached_postings, 0,
            "neither owner may absorb the other's leg"
        );
        assert_eq!(
            outcome.skipped_postings, 0,
            "both legs are already stored, so nothing was lost — only the pairing \
             was refused"
        );
        assert_eq!(tx_count(&pool).await, 2);
        assert_eq!(posting_count(&pool).await, 2);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_multi_owner_conflict_charges_only_the_unstored_legs(pool: SqlitePool) {
        let (bank, food) = two_account_tree(&pool).await;
        sibling_of(&pool, &bank, "Cash", AccountType::Asset).await;
        sibling_of(&pool, &food, "Fun", AccountType::Expense).await;
        let svcs = services(&pool).await;

        // Two single-leg statements import as two separate transactions.
        let separate = vec![
            raw_with("ACME", vec![leg("Expenses:Food", Some(50))]),
            raw_with("ACME", vec![leg("Assets:Cash", Some(-20))]),
        ];
        assert_eq!(run(&svcs, &separate).await.new_transactions, 2);

        // A document pairing those two legs plus one that is not stored anywhere.
        let paired = raw_with(
            "ACME",
            vec![
                leg("Expenses:Food", Some(50)),
                leg("Assets:Cash", Some(-20)),
                leg("Expenses:Fun", Some(-30)),
            ],
        );
        let outcome = run(&svcs, &[paired]).await;

        assert_eq!(outcome.attached_postings, 0);
        assert_eq!(
            outcome.skipped_postings, 1,
            "only the Expenses:Fun leg is lost; the other two are already stored"
        );
        assert_eq!(outcome.other_skipped_postings, 1);
        assert_eq!(outcome.unresolved_account_postings, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_hand_added_elided_leg_is_adopted_not_duplicated(pool: SqlitePool) {
        // Only Expenses:Food exists, so the document's elided Assets:Bank leg
        // waits for a later pass.
        let food = add_food(&pool).await;
        let svcs = services(&pool).await;

        let document = raw_with(
            "COFFEE",
            vec![leg("Expenses:Food", Some(50)), leg("Assets:Bank", None)],
        );
        assert_eq!(
            run(&svcs, core::slice::from_ref(&document))
                .await
                .new_transactions,
            1
        );

        // Assets:Bank appears, and the user separately hand-adds an elided leg on
        // it — the obvious response to the partial-import warning. That leg
        // carries no provenance, so the document's elided leg is still unstored;
        // it must be recorded against the posting the user wrote rather than
        // appended beside it, which would leave two elided legs.
        let bank = bank_only_tree(&pool).await;
        let owner: TransactionId = owner_of_posting(&pool, &food)
            .await
            .parse()
            .expect("owning transaction id");
        let stored = svcs
            .transactions
            .find_by_id(&owner)
            .await
            .expect("stored transaction");
        let mut postings = stored.postings().to_vec();
        postings.push(
            Posting::builder()
                .id(PostingId::new())
                .account_id(bank.clone())
                .build(),
        );
        svcs.transactions
            .edit(
                Transaction::builder()
                    .id(owner.clone())
                    .date(stored.date())
                    .description(stored.description())
                    .postings(postings)
                    .reconciliation(stored.reconciliation())
                    .created_at(*stored.created_at())
                    .build(),
            )
            .await
            .expect("hand-add an elided leg");

        // A second, unrelated row proves the run carries on either way.
        let good = raw_with(
            "LUNCH",
            vec![
                leg("Expenses:Food", Some(20)),
                leg("Assets:Bank", Some(-20)),
            ],
        );
        let outcome = run(&svcs, &[document.clone(), good]).await;

        assert_eq!(
            outcome.new_transactions, 1,
            "the run completes and still imports the unrelated row"
        );
        assert_eq!(
            outcome.attached_postings, 1,
            "the document's elided leg is accounted for by the posting the user added"
        );
        assert_eq!(outcome.skipped_postings, 0);
        assert_eq!(
            postings_of(&pool, &owner.to_string()).await,
            2,
            "the hand-added leg is adopted, not duplicated"
        );

        // Adoption claims the occurrence slot, so the leg cannot reappear later.
        let third = run(&svcs, &[document]).await;
        assert_eq!(third.attached_postings, 0);
        assert_eq!(third.new_transactions, 0);
        assert_eq!(
            postings_of(&pool, &owner.to_string()).await,
            2,
            "a further re-import adds nothing"
        );

        let batch = svcs
            .batches
            .find_by_id(&outcome.batch_id)
            .await
            .expect("the batch is still closed with its final counts");
        let counts = batch.counts.expect("a closed batch reports its counts");
        assert_eq!(counts.new_transactions, 1);
        assert_eq!(counts.attached_postings, 1);
        assert_eq!(counts.skipped(), 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_hand_added_concrete_leg_is_adopted_not_duplicated(pool: SqlitePool) {
        // Only Expenses:Food exists, so the document's Assets:Bank leg waits.
        let food = add_food(&pool).await;
        let svcs = services(&pool).await;

        let document = raw_with(
            "COFFEE",
            vec![
                leg("Expenses:Food", Some(50)),
                leg("Assets:Bank", Some(-50)),
            ],
        );
        let first = run(&svcs, core::slice::from_ref(&document)).await;
        assert_eq!(first.new_transactions, 1);
        assert_eq!(first.unresolved_account_postings, 1);

        // The user creates the account and adds the leg themselves, exactly as
        // the warning invited them to.
        let bank = bank_only_tree(&pool).await;
        let owner: TransactionId = owner_of_posting(&pool, &food)
            .await
            .parse()
            .expect("owning transaction id");
        let stored = svcs
            .transactions
            .find_by_id(&owner)
            .await
            .expect("stored transaction");
        let mut postings = stored.postings().to_vec();
        postings.push(
            Posting::builder()
                .id(PostingId::new())
                .account_id(bank.clone())
                .amount(Amount::new(
                    Decimal::from(-50_i64),
                    CommodityCode::new("AUD"),
                ))
                .build(),
        );
        svcs.transactions
            .edit(
                Transaction::builder()
                    .id(owner.clone())
                    .date(stored.date())
                    .description(stored.description())
                    .postings(postings)
                    .reconciliation(stored.reconciliation())
                    .created_at(*stored.created_at())
                    .build(),
            )
            .await
            .expect("hand-add the missing leg");

        let second = run(&svcs, core::slice::from_ref(&document)).await;
        assert_eq!(
            postings_of(&pool, &owner.to_string()).await,
            2,
            "the leg the user added must not be duplicated, which would unbalance \
             the transaction"
        );
        assert_eq!(second.new_transactions, 0, "no second transaction either");
        assert_eq!(second.attached_postings, 1);

        // Provenance now names the user's posting, so the slot is claimed.
        assert_eq!(source_count(&pool).await, 2);
        let third = run(&svcs, &[document]).await;
        assert_eq!(third.attached_postings, 0);
        assert_eq!(postings_of(&pool, &owner.to_string()).await, 2);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn editing_an_imported_leg_does_not_strand_its_siblings(pool: SqlitePool) {
        // Only Expenses:Food exists, so Assets:Bank waits for a later pass.
        let food = add_food(&pool).await;
        let svcs = services(&pool).await;

        let document = raw_with(
            "COFFEE",
            vec![
                leg("Expenses:Food", Some(50)),
                leg("Assets:Bank", Some(-50)),
            ],
        );
        assert_eq!(
            run(&svcs, core::slice::from_ref(&document))
                .await
                .new_transactions,
            1
        );

        // The user corrects the imported leg's amount. Its posting id survives,
        // so its source reference does too — and the reference still records what
        // the *document* said, which is what the next pass matches on.
        let owner: TransactionId = owner_of_posting(&pool, &food)
            .await
            .parse()
            .expect("owning transaction id");
        let stored = svcs
            .transactions
            .find_by_id(&owner)
            .await
            .expect("stored transaction");
        let corrected: Vec<Posting> = stored
            .postings()
            .iter()
            .map(|posting| {
                Posting::builder()
                    .id(posting.id().clone())
                    .account_id(posting.account_id().clone())
                    .amount(Amount::new(
                        Decimal::from(60_i64),
                        CommodityCode::new("AUD"),
                    ))
                    .build()
            })
            .collect();
        svcs.transactions
            .edit(
                Transaction::builder()
                    .id(owner.clone())
                    .date(stored.date())
                    .description(stored.description())
                    .postings(corrected)
                    .reconciliation(stored.reconciliation())
                    .created_at(*stored.created_at())
                    .build(),
            )
            .await
            .expect("correct the amount");

        let bank = bank_only_tree(&pool).await;
        let second = run(&svcs, &[document]).await;

        assert_eq!(
            second.attached_postings, 1,
            "an edit to one leg must not strand the document's remaining legs"
        );
        assert_eq!(second.new_transactions, 0, "and must not fork a duplicate");
        assert_eq!(postings_of(&pool, &owner.to_string()).await, 2);
        assert_eq!(
            owner_of_posting(&pool, &bank).await,
            owner.to_string(),
            "the leg lands on the transaction its sibling belongs to"
        );

        // The user's correction is left alone.
        let amount: Option<String> =
            sqlx::query_scalar("SELECT amount FROM postings WHERE account_id = ?")
                .bind(food.to_string())
                .fetch_one(&pool)
                .await
                .expect("edited posting");
        assert_eq!(amount.as_deref(), Some("60"));
    }

    #[test]
    fn a_bad_row_is_skipped_and_charged_to_the_run() {
        let raw = split_raw("COFFEE");
        let mut counts = Counts::default();

        let outcome = row_local_value::<()>(
            Err(crate::BcError::BadData(
                "two or more elided postings".into(),
            )),
            &raw,
            "creating the transaction",
            2,
            &mut counts,
        )
        .expect("a bad row must not abort the run");

        assert!(outcome.is_none(), "the row is skipped");
        assert_eq!(counts.other_skipped_postings, 2, "and its legs are charged");
        assert_eq!(counts.new_transactions, 0);
    }

    #[test]
    fn a_broken_invariant_aborts_the_run() {
        let raw = split_raw("COFFEE");
        let mut counts = Counts::default();

        // `attach_in_tx` raises this when handed a reference whose posting does
        // not belong to the named transaction — this module's own invariant, not
        // a defect in the document.
        let result = row_local_value::<()>(
            Err(crate::BcError::InvalidInput(
                "posting is not on this tx".into(),
            )),
            &raw,
            "attaching the source reference",
            2,
            &mut counts,
        );

        assert!(
            matches!(result, Err(crate::BcError::InvalidInput(_))),
            "an internal invariant violation must surface, got {result:?}"
        );
        assert_eq!(
            counts.other_skipped_postings, 0,
            "and must not be absorbed into the skip count"
        );
    }

    #[test]
    fn a_successful_step_yields_its_value_and_charges_nothing() {
        let raw = split_raw("COFFEE");
        let mut counts = Counts::default();

        let outcome = row_local_value(Ok(7_u8), &raw, "creating the transaction", 2, &mut counts)
            .expect("success");

        assert_eq!(outcome, Some(7_u8));
        assert_eq!(counts.other_skipped_postings, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_duplicate_slot_is_row_local_but_a_check_violation_is_not(pool: SqlitePool) {
        let (bank, _food) = two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let document = raw("COFFEE", -5);
        run(&svcs, core::slice::from_ref(&document)).await;

        // Re-inserting a reference over an occupied (account, fingerprint,
        // occurrence) slot is a document-level collision: row-local.
        let (id, tx_id, fingerprint): (String, String, String) = sqlx::query_as(
            "SELECT id, transaction_id, fingerprint FROM transaction_sources LIMIT 1",
        )
        .fetch_one(&pool)
        .await
        .expect("the stored reference");
        let duplicate = sqlx::query(
            "INSERT INTO transaction_sources \
             (id, transaction_id, account_id, date, narration, amount, commodity, occurrence, \
              fingerprint, created_at) \
             VALUES (?, ?, ?, '2025-06-27', 'COFFEE', '-5', 'AUD', 0, ?, '2025-06-27T00:00:00Z')",
        )
        .bind(format!("{id}x"))
        .bind(&tx_id)
        .bind(bank.to_string())
        .bind(&fingerprint)
        .execute(&pool)
        .await
        .expect_err("the unique slot key must reject this");
        assert!(
            is_row_local(&crate::BcError::from(duplicate)),
            "a slot collision must warn and skip the row"
        );

        // A half-populated amount pair violates a CHECK: the data is malformed in
        // a way no document can cause, so the run must not absorb it.
        let malformed = sqlx::query(
            "INSERT INTO transaction_sources \
             (id, transaction_id, account_id, date, narration, amount, commodity, occurrence, \
              fingerprint, created_at) \
             VALUES (?, ?, ?, '2025-06-27', 'COFFEE', '-5', NULL, 9, 'other', \
              '2025-06-27T00:00:00Z')",
        )
        .bind(format!("{id}y"))
        .bind(&tx_id)
        .bind(bank.to_string())
        .execute(&pool)
        .await
        .expect_err("the CHECK must reject an amount without a commodity");
        assert!(
            !is_row_local(&crate::BcError::from(malformed)),
            "a constraint violation that no document can cause must abort the run"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn recategorising_an_imported_leg_does_not_strand_its_siblings(pool: SqlitePool) {
        // Only Expenses:Food exists, so Assets:Bank waits for a later pass.
        let food = add_food(&pool).await;
        let svcs = services(&pool).await;

        let document = raw_with(
            "COFFEE",
            vec![
                leg("Expenses:Food", Some(50)),
                leg("Assets:Bank", Some(-50)),
            ],
        );
        assert_eq!(
            run(&svcs, core::slice::from_ref(&document))
                .await
                .new_transactions,
            1
        );

        // The user recategorises the imported leg onto a different account. The
        // posting id survives, so its reference does too, and the reference keeps
        // the account the *document* named — which is what the next pass matches.
        let dining = sibling_of(&pool, &food, "Dining", AccountType::Expense).await;
        let owner: TransactionId = owner_of_posting(&pool, &food)
            .await
            .parse()
            .expect("owning transaction id");
        let stored = svcs
            .transactions
            .find_by_id(&owner)
            .await
            .expect("stored transaction");
        let moved: Vec<Posting> = stored
            .postings()
            .iter()
            .map(|posting| {
                Posting::builder()
                    .id(posting.id().clone())
                    .account_id(dining.clone())
                    .maybe_amount(posting.amount().cloned())
                    .build()
            })
            .collect();
        svcs.transactions
            .edit(
                Transaction::builder()
                    .id(owner.clone())
                    .date(stored.date())
                    .description(stored.description())
                    .postings(moved)
                    .reconciliation(stored.reconciliation())
                    .created_at(*stored.created_at())
                    .build(),
            )
            .await
            .expect("recategorise the leg");

        let bank = bank_only_tree(&pool).await;
        let second = run(&svcs, &[document]).await;

        assert_eq!(
            second.attached_postings, 1,
            "recategorising one leg must not strand the document's remaining legs"
        );
        assert_eq!(second.new_transactions, 0, "and must not fork a duplicate");
        assert_eq!(postings_of(&pool, &owner.to_string()).await, 2);
        assert_eq!(
            owner_of_posting(&pool, &bank).await,
            owner.to_string(),
            "the leg lands on the transaction its sibling belongs to"
        );

        // The recategorisation is left alone, and no leg reappears on the account
        // the document named.
        assert_eq!(postings_of_account(&pool, &dining).await, 1);
        assert_eq!(postings_of_account(&pool, &food).await, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_deleted_leg_is_not_recreated_by_a_re_import(pool: SqlitePool) {
        let (_bank, food) = two_account_tree(&pool).await;
        let svcs = services(&pool).await;

        let document = raw_with(
            "COFFEE",
            vec![
                leg("Expenses:Food", Some(50)),
                leg("Assets:Bank", Some(-50)),
            ],
        );

        let first = run(&svcs, core::slice::from_ref(&document)).await;
        assert_eq!(first.new_transactions, 1);
        assert_eq!(posting_count(&pool).await, 2);

        // The user deliberately deletes the Assets:Bank leg.
        drop_leg_except(&svcs, &pool, &food).await;
        assert_eq!(posting_count(&pool).await, 1);

        // Re-importing the unchanged document must respect that deletion: the
        // tombstoned reference still claims the leg's occurrence slot, so the
        // leg is never seen as missing.
        let second = run(&svcs, &[document]).await;

        assert_eq!(
            second.attached_postings, 0,
            "a leg the user deleted must not be resurrected by a re-import"
        );
        assert_eq!(second.new_transactions, 0);
        assert_eq!(
            posting_count(&pool).await,
            1,
            "the deleted leg stays deleted"
        );
    }

    /// Edits the transaction owning `keep`'s posting down to that one leg,
    /// leaving a tombstone for every other leg.
    async fn drop_leg_except(svcs: &Services, pool: &SqlitePool, keep: &AccountId) {
        let owner: TransactionId = owner_of_posting(pool, keep)
            .await
            .parse()
            .expect("owning transaction id");
        let stored = svcs
            .transactions
            .find_by_id(&owner)
            .await
            .expect("stored transaction");
        let kept: Vec<Posting> = stored
            .postings()
            .iter()
            .filter(|posting| posting.account_id() == keep)
            .cloned()
            .collect();
        assert_eq!(kept.len(), 1, "exactly one leg is kept");
        let edited = Transaction::builder()
            .id(owner.clone())
            .date(stored.date())
            .description(stored.description())
            .postings(kept)
            .reconciliation(stored.reconciliation())
            .created_at(*stored.created_at())
            .build();
        svcs.transactions.edit(edited).await.expect("edit");
    }

    /// The COFFEE document: `Expenses:Food` +50 against `Assets:Bank` -50.
    fn coffee() -> RawTransaction {
        raw_with(
            "COFFEE",
            vec![
                leg("Expenses:Food", Some(50)),
                leg("Assets:Bank", Some(-50)),
            ],
        )
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_kept_delete_stays_deleted_on_re_import(pool: SqlitePool) {
        let (_bank, food) = two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let document = coffee();
        run(&svcs, core::slice::from_ref(&document)).await;
        let owner: TransactionId = owner_of_posting(&pool, &food).await.parse().expect("id");

        svcs.transactions
            .delete(&owner, DeleteMode::KeepProvenance)
            .await
            .expect("delete");
        let second = run(&svcs, &[document]).await;

        assert_eq!(second.new_transactions, 0);
        assert_eq!(second.attached_postings, 0);
        assert_eq!(second.skipped_rejected, 2);
        assert_eq!(
            second.skipped_postings, 0,
            "a rejected leg is not a failure"
        );
        assert_eq!(tx_count(&pool).await, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_dry_run_reports_the_rejected_legs_a_real_run_skips(pool: SqlitePool) {
        let (_bank, food) = two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let document = coffee();
        run(&svcs, core::slice::from_ref(&document)).await;
        let owner: TransactionId = owner_of_posting(&pool, &food).await.parse().expect("id");
        svcs.transactions
            .delete(&owner, DeleteMode::KeepProvenance)
            .await
            .expect("delete");

        let planned = plan(&svcs, core::slice::from_ref(&document)).await;
        let second = run(&svcs, &[document]).await;

        assert_eq!(planned.skipped_rejected, 2);
        assert_eq!(planned.skipped_rejected, second.skipped_rejected);
        assert_eq!(planned.skipped_postings, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_forgotten_delete_returns_on_re_import(pool: SqlitePool) {
        let (_bank, food) = two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let document = coffee();
        run(&svcs, core::slice::from_ref(&document)).await;
        let owner: TransactionId = owner_of_posting(&pool, &food).await.parse().expect("id");

        svcs.transactions
            .delete(&owner, DeleteMode::ForgetProvenance)
            .await
            .expect("delete");
        let second = run(&svcs, &[document]).await;

        assert_eq!(second.new_transactions, 1);
        assert_eq!(second.skipped_rejected, 0);
        assert_eq!(tx_count(&pool).await, 1);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_rejected_row_is_skipped_whole_when_a_new_leg_resolves(pool: SqlitePool) {
        // The first run books only the bank leg; the user deletes that
        // transaction; Expenses:Food then exists. The row must not come back
        // as a lone food leg.
        let bank = bank_only_tree(&pool).await;
        let svcs = services(&pool).await;
        let document = coffee();
        run(&svcs, core::slice::from_ref(&document)).await;
        let owner: TransactionId = owner_of_posting(&pool, &bank).await.parse().expect("id");
        svcs.transactions
            .delete(&owner, DeleteMode::KeepProvenance)
            .await
            .expect("delete");
        add_food(&pool).await;

        let second = run(&svcs, &[document]).await;

        assert_eq!(second.new_transactions, 0);
        assert_eq!(second.attached_postings, 0);
        assert_eq!(second.skipped_rejected, 2, "both legs of the rejected row");
        assert_eq!(tx_count(&pool).await, 0);
    }

    /// Imports COFFEE with `Expenses:Food` absent, then deletes the lone bank
    /// leg's transaction keeping its provenance: the row is rejected while its
    /// food leg still names no account.
    async fn reject_coffee_with_an_unresolved_leg(svcs: &Services, pool: &SqlitePool) {
        let bank = bank_only_tree(pool).await;
        let first = run(svcs, &[coffee()]).await;
        assert_eq!(first.unresolved_accounts, vec!["Expenses:Food".to_owned()]);
        let owner: TransactionId = owner_of_posting(pool, &bank).await.parse().expect("id");
        svcs.transactions
            .delete(&owner, DeleteMode::KeepProvenance)
            .await
            .expect("delete");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_rejected_row_reports_no_unresolved_account(pool: SqlitePool) {
        let svcs = services(&pool).await;
        reject_coffee_with_an_unresolved_leg(&svcs, &pool).await;

        let second = run(&svcs, &[coffee()]).await;

        assert_eq!(second.unresolved_accounts, Vec::<String>::new());
        assert_eq!(second.unresolved_account_postings, 0);
        assert_eq!(second.skipped_postings, 0);
        assert_eq!(second.diagnostics, Vec::new());
        assert_eq!(
            second.skipped_rejected, 2,
            "the unresolved leg is skipped with the rejected row"
        );
        assert_eq!(tx_count(&pool).await, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_rejected_row_plans_no_unresolved_account(pool: SqlitePool) {
        let svcs = services(&pool).await;
        reject_coffee_with_an_unresolved_leg(&svcs, &pool).await;

        let planned = plan(&svcs, &[coffee()]).await;

        assert_eq!(planned.blockers(), Vec::new());
        assert_eq!(planned.unresolved_accounts, Vec::<String>::new());
        assert_eq!(planned.unresolved_account_postings, 0);
        assert_eq!(planned.skipped_postings, 0);
        assert_eq!(planned.diagnostics, Vec::new());
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_deleted_leg_counts_as_rejected(pool: SqlitePool) {
        let (_bank, food) = two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let document = coffee();
        run(&svcs, core::slice::from_ref(&document)).await;
        drop_leg_except(&svcs, &pool, &food).await;

        let second = run(&svcs, &[document]).await;

        assert_eq!(second.attached_postings, 0);
        assert_eq!(second.skipped_rejected, 1);
        assert_eq!(second.skipped_postings, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn discard_frees_only_its_own_orphans(pool: SqlitePool) {
        // Two batches on one transaction. The first run books the bank leg;
        // after Expenses:Food exists, a second run attaches the food leg.
        // Delete (keep), then discard the second run: only its orphan is
        // freed, and the first run's orphan still blocks the row.
        let bank = bank_only_tree(&pool).await;
        let svcs = services(&pool).await;
        let document = coffee();
        run(&svcs, core::slice::from_ref(&document)).await;
        add_food(&pool).await;
        let second = run(&svcs, core::slice::from_ref(&document)).await;
        assert_eq!(second.attached_postings, 1);
        let owner: TransactionId = owner_of_posting(&pool, &bank).await.parse().expect("id");
        svcs.transactions
            .delete(&owner, DeleteMode::KeepProvenance)
            .await
            .expect("delete");

        let discarded = svcs
            .batches
            .discard(&second.batch_id, None)
            .await
            .expect("discard")
            .outcome;

        assert_eq!(discarded.freed_tombstones, 1);
        assert_eq!(
            discarded.removed_transactions, 0,
            "an orphan names no live transaction to sweep"
        );
        assert_eq!(
            source_count(&pool).await,
            1,
            "the first run's orphan remains"
        );
        let third = run(&svcs, &[document]).await;
        assert_eq!(third.new_transactions, 0);
        assert_eq!(third.skipped_rejected, 2);
        assert_eq!(tx_count(&pool).await, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn the_outcome_records_a_batch(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;

        let outcome = run(&svcs, &[split_raw("SPLIT")]).await;

        let batch = svcs
            .batches
            .find_by_id(&outcome.batch_id)
            .await
            .expect("batch recorded");
        assert_eq!(batch.importer, "test");
        assert_eq!(
            batch
                .counts
                .expect("a closed batch reports its counts")
                .new_transactions,
            1
        );

        let stamped: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM transaction_sources WHERE import_batch_id = ?",
        )
        .bind(outcome.batch_id.to_string())
        .fetch_one(&pool)
        .await
        .expect("count");
        assert_eq!(
            stamped, 2,
            "every leg's provenance names the run that wrote it"
        );
    }

    /// Hand-adds a posting on `account` for `amount`, mirroring the way a user
    /// responds to a partial-import warning by writing the missing leg
    /// themselves.
    ///
    /// Loads the single stored transaction — the only one an import that has
    /// run so far could have produced — rather than looking one up by
    /// posting, since `account` has no posting on it yet.
    async fn add_posting_by_hand(svcs: &Services, account: &AccountId, amount: i64) {
        let mut stored_transactions = svcs.transactions.list().await.expect("list transactions");
        let stored = stored_transactions
            .pop()
            .expect("exactly one stored transaction");
        assert!(
            stored_transactions.is_empty(),
            "add_posting_by_hand expects a single stored transaction"
        );
        let mut postings = stored.postings().to_vec();
        postings.push(
            Posting::builder()
                .id(PostingId::new())
                .account_id(account.clone())
                .amount(Amount::new(
                    Decimal::from(amount),
                    CommodityCode::new("AUD"),
                ))
                .build(),
        );
        svcs.transactions
            .edit(
                Transaction::builder()
                    .id(stored.id().clone())
                    .date(stored.date())
                    .description(stored.description())
                    .postings(postings)
                    .reconciliation(stored.reconciliation())
                    .created_at(*stored.created_at())
                    .build(),
            )
            .await
            .expect("hand-add the missing leg");
    }

    /// Every source reference in the database, in insertion order.
    async fn all_refs(pool: &SqlitePool) -> Vec<(bool, String)> {
        sqlx::query_as(
            "SELECT owns_posting, account_id FROM transaction_sources ORDER BY created_at",
        )
        .fetch_all(pool)
        .await
        .expect("query refs")
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_inserted_leg_is_recorded_as_owned(pool: SqlitePool) {
        let svcs = services(&pool).await;
        two_account_tree(&pool).await;
        let raw = raw_with(
            "ACME",
            vec![
                leg("Assets:Bank", Some(-50)),
                leg("Expenses:Food", Some(50)),
            ],
        );

        run(&svcs, &[raw]).await;

        let refs = all_refs(&pool).await;
        assert_eq!(refs.len(), 2);
        assert!(
            refs.iter().all(|(owns, _)| *owns),
            "every leg this run inserted is owned by it"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_adopted_leg_is_not_recorded_as_owned(pool: SqlitePool) {
        // Pass one: only Assets:Bank exists, so the food leg is skipped and the
        // transaction lands one-sided.
        let svcs = services(&pool).await;
        bank_only_tree(&pool).await;
        let raw = raw_with(
            "ACME",
            vec![
                leg("Assets:Bank", Some(-50)),
                leg("Expenses:Food", Some(50)),
            ],
        );
        run(&svcs, core::slice::from_ref(&raw)).await;

        // The user creates the account and adds the missing leg by hand — the
        // obvious response to the partial-import warning.
        let food = add_food(&pool).await;
        add_posting_by_hand(&svcs, &food, 50).await;

        // Pass two adopts that posting rather than inserting a second one.
        run(&svcs, core::slice::from_ref(&raw)).await;

        let refs = all_refs(&pool).await;
        let adopted: Vec<&(bool, String)> = refs.iter().filter(|(owns, _)| !owns).collect();
        assert_eq!(
            adopted.len(),
            1,
            "the hand-written leg was adopted, not created"
        );
        assert_eq!(
            adopted.first().expect("one adopted reference").1,
            food.to_string()
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_wrong_run_can_be_discarded_and_redone(pool: SqlitePool) {
        let svcs = services(&pool).await;
        two_account_tree(&pool).await;

        // The wrong run: amounts sign-flipped, as an inverted convention gives.
        let wrong = vec![
            raw_with(
                "ACME",
                vec![
                    leg("Assets:Bank", Some(50)),
                    leg("Expenses:Food", Some(-50)),
                ],
            ),
            raw_with(
                "BETA",
                vec![
                    leg("Assets:Bank", Some(75)),
                    leg("Expenses:Food", Some(-75)),
                ],
            ),
        ];
        let bad = run(&svcs, &wrong).await;
        assert_eq!(bad.new_transactions, 2);

        let outcome = svcs
            .batches
            .discard(&bad.batch_id, None)
            .await
            .expect("discard")
            .outcome;
        assert_eq!(outcome.removed_postings, 4);
        assert_eq!(outcome.removed_transactions, 2);

        // The corrected run. These rows fingerprint differently from the wrong
        // ones, so nothing here depends on dedup — only on the wrong rows being
        // gone.
        let right = vec![
            raw_with(
                "ACME",
                vec![
                    leg("Assets:Bank", Some(-50)),
                    leg("Expenses:Food", Some(50)),
                ],
            ),
            raw_with(
                "BETA",
                vec![
                    leg("Assets:Bank", Some(-75)),
                    leg("Expenses:Food", Some(75)),
                ],
            ),
        ];
        let good = run(&svcs, &right).await;

        assert_eq!(good.new_transactions, 2);
        let remaining: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM transactions")
            .fetch_one(&pool)
            .await
            .expect("count");
        assert_eq!(remaining, 2, "only the corrected rows remain");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn re_importing_the_identical_document_lands_after_a_discard(pool: SqlitePool) {
        // The sharper case: the *same* rows, so every fingerprint matches what the
        // discarded run held. Only genuinely freed slots let this import anything.
        let svcs = services(&pool).await;
        two_account_tree(&pool).await;
        let rows = vec![raw_with(
            "ACME",
            vec![
                leg("Assets:Bank", Some(-50)),
                leg("Expenses:Food", Some(50)),
            ],
        )];

        let first = run(&svcs, &rows).await;
        svcs.batches
            .discard(&first.batch_id, None)
            .await
            .expect("discard");
        let second = run(&svcs, &rows).await;

        assert_eq!(
            second.new_transactions, 1,
            "the freed slot lets the identical row import again"
        );
        let refs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM transaction_sources")
            .fetch_one(&pool)
            .await
            .expect("count");
        assert_eq!(refs, 2, "the second run's references replaced the first's");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_freed_tombstone_slot_lets_the_leg_reappear(pool: SqlitePool) {
        // The discard module's own tests prove a tombstone's reference row is
        // gone once discarded; this proves a later import actually repopulates
        // the slot, through the real import path rather than the database
        // directly.
        let (_bank, food) = two_account_tree(&pool).await;
        let svcs = services(&pool).await;

        let document = raw_with(
            "COFFEE",
            vec![
                leg("Expenses:Food", Some(50)),
                leg("Assets:Bank", Some(-50)),
            ],
        );

        let first = run(&svcs, core::slice::from_ref(&document)).await;
        assert_eq!(first.new_transactions, 1);
        assert_eq!(posting_count(&pool).await, 2);

        // The user deletes the Assets:Bank leg, leaving its reference a
        // tombstone: gone as a posting, still holding its occurrence slot.
        let owner: TransactionId = owner_of_posting(&pool, &food)
            .await
            .parse()
            .expect("owning transaction id");
        let stored = svcs
            .transactions
            .find_by_id(&owner)
            .await
            .expect("stored transaction");
        let kept: Vec<Posting> = stored
            .postings()
            .iter()
            .filter(|posting| *posting.account_id() == food)
            .cloned()
            .collect();
        assert_eq!(kept.len(), 1, "exactly the Expenses:Food leg is kept");
        svcs.transactions
            .edit(
                Transaction::builder()
                    .id(owner.clone())
                    .date(stored.date())
                    .description(stored.description())
                    .postings(kept)
                    .reconciliation(stored.reconciliation())
                    .created_at(*stored.created_at())
                    .build(),
            )
            .await
            .expect("delete the Assets:Bank leg");
        assert_eq!(posting_count(&pool).await, 1);

        // Discarding the whole run must free the tombstoned slot along with
        // the surviving leg's — not just the postings that still exist.
        svcs.batches
            .discard(&first.batch_id, None)
            .await
            .expect("discard");
        assert_eq!(
            source_count(&pool).await,
            0,
            "discard clears every reference the run held, tombstoned or not"
        );

        let second = run(&svcs, &[document]).await;

        assert_eq!(
            second.new_transactions, 1,
            "the freed tombstone slot lets the whole row import again"
        );
        assert_eq!(
            posting_count(&pool).await,
            2,
            "the leg the user deleted is back, imported fresh"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_surviving_transactions_leg_is_freed_by_discard(pool: SqlitePool) {
        // The other round-trip tests all discard a batch that owns every leg
        // of its transaction(s), so the transaction ends up empty and
        // `ON DELETE CASCADE` on `transactions` sweeps its references away
        // regardless of whether discard itself hard-deleted or merely
        // tombstoned them — that cascade would paper over the exact bug this
        // feature exists to prevent. Here the transaction survives its
        // batch's discard, so nothing but a genuine hard delete can free the
        // leg's slot.
        let (_bank, food) = two_account_tree(&pool).await;
        let svcs = services(&pool).await;

        // Batch 1: COFFEE lands as a lone, unbalanced Assets:Bank leg — not
        // owned by the batch under test.
        let solo = raw_with("COFFEE", vec![leg("Assets:Bank", Some(-50))]);
        let batch1 = run(&svcs, core::slice::from_ref(&solo)).await;
        assert_eq!(batch1.new_transactions, 1);
        assert_eq!(posting_count(&pool).await, 1);

        // Batch 2, under a wrong configuration: alongside COFFEE's own
        // Expenses:Food leg (fine on its own), RENT imports with its sign
        // backwards. Import batches are discarded as a whole, so fixing RENT
        // means redoing the batch — taking COFFEE's correct leg down with it.
        let full = raw_with(
            "COFFEE",
            vec![
                leg("Assets:Bank", Some(-50)),
                leg("Expenses:Food", Some(50)),
            ],
        );
        let sign_wrong = raw_with(
            "RENT",
            vec![
                leg("Assets:Bank", Some(120)),
                leg("Expenses:Food", Some(-120)),
            ],
        );
        let batch2 = run(&svcs, &[full.clone(), sign_wrong]).await;
        assert_eq!(
            batch2.new_transactions, 1,
            "RENT lands as its own (wrong) transaction"
        );
        assert_eq!(
            batch2.attached_postings, 1,
            "COFFEE's Food leg attaches to the transaction batch 1 started"
        );
        assert_eq!(posting_count(&pool).await, 4);

        let outcome = svcs
            .batches
            .discard(&batch2.batch_id, None)
            .await
            .expect("discard")
            .outcome;
        assert_eq!(
            outcome.removed_postings, 3,
            "COFFEE's Food leg and both of RENT's legs were batch 2's own"
        );
        assert_eq!(
            outcome.removed_transactions, 1,
            "RENT's transaction is left with nothing and is swept"
        );
        assert_eq!(
            posting_count(&pool).await,
            1,
            "only batch 1's Assets:Bank leg on COFFEE remains"
        );

        // Corrected configuration: COFFEE is resubmitted byte-for-byte
        // unchanged (its Food leg was never wrong; the batch-wide discard
        // simply wiped its reference), RENT with its sign fixed.
        let sign_right = raw_with(
            "RENT",
            vec![
                leg("Assets:Bank", Some(-120)),
                leg("Expenses:Food", Some(120)),
            ],
        );
        let batch3 = run(&svcs, &[full, sign_right]).await;

        assert_eq!(
            batch3.attached_postings, 1,
            "freeing batch 2's slot lets COFFEE's Food leg attach again"
        );
        assert_eq!(
            batch3.new_transactions, 1,
            "RENT imports cleanly under the corrected sign"
        );
        assert_eq!(
            posting_count(&pool).await,
            4,
            "COFFEE (2 legs) and the corrected RENT (2 legs)"
        );
        assert_eq!(
            postings_of_account(&pool, &food).await,
            2,
            "COFFEE's and RENT's Food legs both landed"
        );
    }

    // MARK: Commodity resolution

    /// Creates every segment of `path` that does not already exist, returning
    /// the leaf. Idempotent, so a test may re-run an import over the same tree.
    async fn ensure_path(pool: &SqlitePool, path: &str) -> AccountId {
        let svc = crate::AccountService::new(pool.clone());
        let account_type = match path.split(':').next() {
            Some("Liabilities") => AccountType::Liability,
            Some("Income") => AccountType::Income,
            Some("Expenses") => AccountType::Expense,
            Some("Equity") => AccountType::Equity,
            _ => AccountType::Asset,
        };
        let mut parent: Option<AccountId> = None;
        for segment in path.split(':') {
            let existing: Option<String> =
                sqlx::query_scalar("SELECT id FROM accounts WHERE name = ? AND parent_id IS ?")
                    .bind(segment)
                    .bind(parent.as_ref().map(ToString::to_string))
                    .fetch_optional(pool)
                    .await
                    .expect("look up an account by parent and name");
            parent = Some(match existing {
                Some(id) => id.parse::<AccountId>().expect("a stored account id"),
                None => svc
                    .create()
                    .name(segment)
                    .account_type(account_type)
                    .maybe_parent_id(parent.as_ref())
                    .call()
                    .await
                    .expect("create the account"),
            });
        }
        parent.expect("a non-empty path names at least one account")
    }

    /// A one-leg transaction on `account`, stating `amount` in `code`.
    fn coded_leg(account: &str, amount: Decimal, code: &str) -> RawPosting {
        RawPosting::builder()
            .account(account)
            .maybe_amount(Some(Amount::new(amount, CommodityCode::new(code))))
            .build()
    }

    /// Imports one row holding a single leg on `account` for `amount` `code`.
    async fn import_one_leg(
        pool: &SqlitePool,
        account: &str,
        amount: Decimal,
        code: &str,
    ) -> ImportOutcome {
        ensure_path(pool, account).await;
        let svcs = services(pool).await;
        let row = raw_with("PAYMENT", vec![coded_leg(account, amount, code)]);
        run(&svcs, &[row]).await
    }

    /// Imports `rows` distinct one-leg rows, every one naming `code`.
    async fn import_n_legs(
        pool: &SqlitePool,
        account: &str,
        code: &str,
        rows: usize,
    ) -> ImportOutcome {
        ensure_path(pool, account).await;
        let svcs = services(pool).await;
        let batch: Vec<RawTransaction> = (0..rows)
            .map(|i| {
                raw_with(
                    &format!("PAYMENT {i}"),
                    vec![coded_leg(account, Decimal::from(5_i64), code)],
                )
            })
            .collect();
        run(&svcs, &batch).await
    }

    /// Imports one row holding a leg on each of `first` and `second`, each
    /// stated in its own commodity code.
    async fn import_two_legs(
        pool: &SqlitePool,
        first: (&str, &str),
        second: (&str, &str),
    ) -> ImportOutcome {
        ensure_path(pool, first.0).await;
        ensure_path(pool, second.0).await;
        let svcs = services(pool).await;
        let row = raw_with(
            "SPLIT",
            vec![
                coded_leg(first.0, Decimal::from(5_i64), first.1),
                coded_leg(second.0, Decimal::from(-5_i64), second.1),
            ],
        );
        run(&svcs, &[row]).await
    }

    /// Imports one row whose single leg states its amount in `codes.0` and the
    /// running balance the source reported in `codes.1`.
    async fn import_leg_with_balance(
        pool: &SqlitePool,
        account: &str,
        codes: (&str, &str),
    ) -> ImportOutcome {
        ensure_path(pool, account).await;
        let svcs = services(pool).await;
        let leg = RawPosting::builder()
            .account(account)
            .maybe_amount(Some(Amount::new(
                Decimal::from(5_i64),
                CommodityCode::new(codes.0),
            )))
            .maybe_balance(Some(Amount::new(
                Decimal::from(100_i64),
                CommodityCode::new(codes.1),
            )))
            .build();
        run(&svcs, &[raw_with("PAYMENT", vec![leg])]).await
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn unregistered_commodity_skips_the_leg_and_reports_it(pool: sqlx::SqlitePool) {
        // Registry holds only the seeded defaults; DOGE is not among them.
        let outcome = import_one_leg(&pool, "Assets:Bank:Checking", dec!(5), "DOGE").await;
        assert_eq!(outcome.unresolved_commodity_postings, 1);
        assert_eq!(outcome.unresolved_commodities, vec!["DOGE".to_owned()]);
        assert_eq!(outcome.new_transactions, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_lower_case_code_resolves_and_stores_the_registered_spelling(pool: sqlx::SqlitePool) {
        let outcome = import_one_leg(&pool, "Assets:Bank:Checking", dec!(5), "aud").await;
        assert_eq!(outcome.unresolved_commodity_postings, 0);
        let stored: String = sqlx::query_scalar("SELECT commodity FROM postings")
            .fetch_one(&pool)
            .await
            .expect("one posting");
        assert_eq!(stored, "AUD");
    }

    /// A code padded with whitespace is not "blank" and must still resolve —
    /// otherwise it is reported as unregistered under a code the user cannot
    /// usefully register (registering `AUD` would not fix `" AUD "`).
    #[sqlx::test(migrations = "./migrations")]
    async fn a_padded_code_resolves_to_the_canonical_code(pool: sqlx::SqlitePool) {
        let outcome = import_one_leg(&pool, "Assets:Bank:Checking", dec!(5), " AUD ").await;
        assert_eq!(outcome.unresolved_commodity_postings, 0);
        assert_eq!(outcome.unresolved_commodities, Vec::<String>::new());
        let stored: String = sqlx::query_scalar("SELECT commodity FROM postings")
            .fetch_one(&pool)
            .await
            .expect("one posting");
        assert_eq!(stored, "AUD");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_alias_resolves_to_the_canonical_code(pool: sqlx::SqlitePool) {
        let outcome = import_one_leg(&pool, "Assets:Bank:Checking", dec!(5), "AU$").await;
        assert_eq!(outcome.unresolved_commodity_postings, 0);
        let stored: String = sqlx::query_scalar("SELECT commodity FROM postings")
            .fetch_one(&pool)
            .await
            .expect("one posting");
        assert_eq!(stored, "AUD");
    }

    /// One unregistered code named by many rows warns once and is listed once,
    /// exactly as an unknown account path already is.
    #[sqlx::test(migrations = "./migrations")]
    async fn one_unregistered_code_is_listed_once_however_many_rows_name_it(
        pool: sqlx::SqlitePool,
    ) {
        let outcome = import_n_legs(&pool, "Assets:Bank:Checking", "DOGE", 5).await;
        assert_eq!(outcome.unresolved_commodity_postings, 5);
        assert_eq!(outcome.unresolved_commodities, vec!["DOGE".to_owned()]);
    }

    /// A sibling leg that resolves still persists; the run is not lost.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_resolvable_sibling_leg_persists(pool: sqlx::SqlitePool) {
        let outcome = import_two_legs(
            &pool,
            ("Assets:Bank:Checking", "AUD"),
            ("Assets:Crypto:Wallet", "DOGE"),
        )
        .await;
        assert_eq!(outcome.unresolved_commodity_postings, 1);
        assert_eq!(
            outcome
                .attached_postings
                .saturating_add(outcome.new_transactions),
            1
        );
    }

    /// Registering the commodity and re-running attaches what was skipped —
    /// the same recovery path an unknown account already has.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_skipped_leg_attaches_after_the_commodity_is_registered(pool: sqlx::SqlitePool) {
        let first = import_one_leg(&pool, "Assets:Bank:Checking", dec!(5), "DOGE").await;
        assert_eq!(first.unresolved_commodity_postings, 1);

        crate::CommodityService::new(pool.clone())
            .create(
                &bc_models::Commodity::builder()
                    .code("DOGE")
                    .decimals(8)
                    .is_iso(false)
                    .build(),
            )
            .await
            .expect("register DOGE");

        let second = import_one_leg(&pool, "Assets:Bank:Checking", dec!(5), "DOGE").await;
        assert_eq!(second.unresolved_commodity_postings, 0);
        assert_eq!(second.new_transactions, 1);
    }

    /// The dedup fingerprint is computed over the *canonical* code, so the same
    /// posting stated `aud` in one file and `AUD` in the next dedups rather
    /// than importing twice. Fingerprinting the raw code would silently
    /// duplicate every posting whose file changed the spelling of its currency.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_re_import_spelling_the_code_differently_dedups(pool: sqlx::SqlitePool) {
        let first = import_one_leg(&pool, "Assets:Bank:Checking", dec!(5), "aud").await;
        assert_eq!(first.new_transactions, 1);

        let second = import_one_leg(&pool, "Assets:Bank:Checking", dec!(5), "AUD").await;
        assert_eq!(
            second.new_transactions, 0,
            "the same posting spelled AUD rather than aud is not a new transaction"
        );
        assert_eq!(second.attached_postings, 0);
        assert_eq!(
            posting_count(&pool).await,
            1,
            "one posting, not one per spelling"
        );
    }

    /// A balance is corroboration, not the posting: an unresolved commodity on
    /// it costs the balance, not the leg.
    #[sqlx::test(migrations = "./migrations")]
    async fn an_unresolved_balance_commodity_drops_the_balance_not_the_leg(pool: sqlx::SqlitePool) {
        let outcome = import_leg_with_balance(&pool, "Assets:Bank:Checking", ("AUD", "DOGE")).await;
        assert_eq!(outcome.unresolved_commodity_postings, 0);
        assert_eq!(outcome.new_transactions, 1);
    }

    /// A stated price survives the import and reaches the stored posting, so
    /// the transaction balances by weight the way the source ledger did. USD
    /// and AUD are both in the seeded default set, so neither needs registering.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_priced_leg_persists_its_quote_and_balances(pool: sqlx::SqlitePool) {
        ensure_path(&pool, "Assets:Bank").await;
        let software = ensure_path(&pool, "Expenses:Software").await;
        let svcs = services(&pool).await;
        let quote = Quote::Total(Amount::new(dec!(6.37), "AUD"));
        let row = raw_with(
            "SUBSCRIPTION",
            vec![
                coded_leg("Assets:Bank", dec!(-6.37), "AUD"),
                RawPosting::builder()
                    .account("Expenses:Software")
                    .amount(Amount::new(dec!(4.00), "USD"))
                    .price(quote.clone())
                    .build(),
            ],
        );

        let outcome = run(&svcs, &[row]).await;
        assert_eq!(outcome.new_transactions, 1);
        assert_eq!(outcome.skipped_postings, 0);
        assert!(outcome.warnings.is_empty(), "{:?}", outcome.warnings);

        let owner: TransactionId = owner_of_posting(&pool, &software)
            .await
            .parse()
            .expect("owning transaction id");
        let stored = svcs
            .transactions
            .find_by_id(&owner)
            .await
            .expect("stored transaction");
        let leg = stored
            .postings()
            .iter()
            .find(|p| *p.account_id() == software)
            .expect("software leg");
        assert_eq!(leg.price(), Some(&quote));
        assert!(stored.balanced(), "{stored:?}");
    }

    /// When every concrete leg of a row is dropped and the elided leg is
    /// materialised, the residual is the negated sum of the concrete legs'
    /// *weights*: `-2 ETH @ 300 AUD` into an account that does not exist leaves
    /// a gains leg of `600 AUD`, never `2 ETH`.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_materialised_residual_weighs_the_priced_leg(pool: sqlx::SqlitePool) {
        // Income:Gains exists and is elided; Assets:Crypto does not, so the
        // priced leg is dropped and the residual is materialised onto Gains.
        // ETH and AUD are both in the seeded default set.
        let gains = ensure_path(&pool, "Income:Gains").await;
        let svcs = services(&pool).await;
        let row = raw_with(
            "SELL ETH",
            vec![
                RawPosting::builder()
                    .account("Assets:Crypto")
                    .amount(Amount::new(dec!(-2), "ETH"))
                    .price(Quote::PerUnit(Amount::new(dec!(300), "AUD")))
                    .build(),
                RawPosting::builder().account("Income:Gains").build(),
            ],
        );

        let outcome = run(&svcs, &[row]).await;
        assert_eq!(outcome.new_transactions, 1);
        assert_eq!(outcome.skipped_postings, 1, "{:?}", outcome.warnings);

        let owner: TransactionId = owner_of_posting(&pool, &gains)
            .await
            .parse()
            .expect("owning transaction id");
        let stored = svcs
            .transactions
            .find_by_id(&owner)
            .await
            .expect("stored transaction");
        let leg = stored
            .postings()
            .iter()
            .find(|p| *p.account_id() == gains)
            .expect("gains leg");
        assert_eq!(leg.amount(), Some(&Amount::new(dec!(600), "AUD")));
    }

    /// An unregistered commodity on a quote costs the quote, not the leg: the
    /// leg persists unpriced and weighs as its amount.
    #[sqlx::test(migrations = "./migrations")]
    async fn an_unresolved_quote_commodity_drops_the_quote_not_the_leg(pool: sqlx::SqlitePool) {
        ensure_path(&pool, "Assets:Bank").await;
        let software = ensure_path(&pool, "Expenses:Software").await;
        let svcs = services(&pool).await;
        let row = raw_with(
            "SUBSCRIPTION",
            vec![
                coded_leg("Assets:Bank", dec!(-4), "USD"),
                RawPosting::builder()
                    .account("Expenses:Software")
                    .amount(Amount::new(dec!(4), "USD"))
                    .price(Quote::Total(Amount::new(dec!(6.37), "DOGE")))
                    .build(),
            ],
        );

        let outcome = run(&svcs, &[row]).await;
        assert_eq!(outcome.new_transactions, 1);
        assert_eq!(outcome.unresolved_commodity_postings, 0);

        let owner: TransactionId = owner_of_posting(&pool, &software)
            .await
            .parse()
            .expect("owning transaction id");
        let stored = svcs
            .transactions
            .find_by_id(&owner)
            .await
            .expect("stored transaction");
        let leg = stored
            .postings()
            .iter()
            .find(|p| *p.account_id() == software)
            .expect("software leg");
        assert_eq!(leg.price(), None);
        assert!(stored.balanced(), "{stored:?}");
    }

    /// A quote in the leg's own commodity reaches the caller as one warning
    /// per account and commodity, the same dedup `CommodityOutsideAccountList`
    /// gets: repeats of one code collapse, but a second code is a second fact.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_quote_in_the_legs_own_commodity_warns_once_per_account_and_code(
        pool: sqlx::SqlitePool,
    ) {
        ensure_path(&pool, "Assets:Bank").await;
        let fees = ensure_path(&pool, "Expenses:Fees").await;
        let svcs = services(&pool).await;
        let priced = |description: &str, code: &str| {
            raw_with(
                description,
                vec![
                    coded_leg("Assets:Bank", dec!(-2606.20), code),
                    RawPosting::builder()
                        .account("Expenses:Fees")
                        .amount(Amount::new(dec!(7.85), code))
                        .price(Quote::PerUnit(Amount::new(dec!(332), code)))
                        .build(),
                ],
            )
        };

        let outcome = run(
            &svcs,
            &[
                priced("FEE ONE", "AUD"),
                priced("FEE TWO", "AUD"),
                priced("FEE THREE", "USD"),
            ],
        )
        .await;
        assert_eq!(outcome.new_transactions, 3);
        assert_eq!(
            outcome.warnings,
            vec![
                Warning::QuoteInOwnCommodity {
                    account_id: fees.clone(),
                    account_path: "Expenses:Fees".to_owned(),
                    commodity_code: "AUD".to_owned(),
                },
                Warning::QuoteInOwnCommodity {
                    account_id: fees,
                    account_path: "Expenses:Fees".to_owned(),
                    commodity_code: "USD".to_owned(),
                },
            ]
        );
    }

    /// Reads the rendered paths of every tag attached to the single transaction.
    async fn tag_names_of_transaction(pool: &SqlitePool) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT t.name FROM transaction_tags tt \
             JOIN tags t ON t.id = tt.tag_id ORDER BY t.name",
        )
        .fetch_all(pool)
        .await
        .expect("transaction tag names")
    }

    /// Reads the rendered paths of every tag attached to `account`'s posting.
    async fn tag_names_of_posting(pool: &SqlitePool, account: &AccountId) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT t.name FROM posting_tags pt \
             JOIN tags t ON t.id = pt.tag_id \
             JOIN postings p ON p.id = pt.posting_id \
             WHERE p.account_id = ? ORDER BY t.name",
        )
        .bind(account.to_string())
        .fetch_all(pool)
        .await
        .expect("posting tag names")
    }

    /// A tag the document names does not exist yet, so the run creates it and
    /// attaches it to the transaction it names it on.
    #[sqlx::test(migrations = "./migrations")]
    async fn transaction_tags_are_created_and_attached(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let raw = RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description("groceries")
            .tags(vec!["household".to_owned()])
            .postings(vec![leg("Assets:Bank", Some(50_i64))])
            .build();

        let outcome = run(&svcs, &[raw]).await;

        assert_eq!(outcome.created_tags, vec!["household".to_owned()]);
        assert_eq!(
            tag_names_of_transaction(&pool).await,
            vec!["household".to_owned()]
        );
    }

    /// No accounts exist, so every leg is skipped — but the pre-pass runs first
    /// and its tags must persist, since it sits outside the rows' transactions.
    /// This is the accepted trade of running tag creation before any row is
    /// written: it is cheap to delete a tag a fully-skipped run leaves behind,
    /// far cheaper than reconstructing one an in-transaction rollback erased.
    #[sqlx::test(migrations = "./migrations")]
    async fn tags_survive_a_run_whose_rows_all_skip(pool: SqlitePool) {
        let svcs = services(&pool).await;
        let raw = RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description("groceries")
            .tags(vec!["household".to_owned()])
            .postings(vec![leg("Assets:Bank", Some(50_i64))])
            .build();

        let outcome = run(&svcs, &[raw]).await;

        assert_eq!(outcome.new_transactions, 0);
        assert_eq!(outcome.created_tags, vec!["household".to_owned()]);
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tags")
            .fetch_one(&pool)
            .await
            .expect("count tags");
        assert_eq!(count, 1);
    }

    /// The run records every tag it minted against its batch, ancestors
    /// included, so a discard can reverse them; a plan writes no tags and so
    /// records none.
    #[sqlx::test(migrations = "./migrations")]
    async fn minted_tags_are_recorded_against_the_batch(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let raw = RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description("groceries")
            .tags(vec!["household:food".to_owned()])
            .postings(vec![leg("Assets:Bank", Some(50_i64))])
            .build();

        let planned = plan(&svcs, std::slice::from_ref(&raw)).await;
        assert_eq!(planned.would_create_tags, vec!["household:food".to_owned()]);
        let after_plan: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM import_batch_tags")
            .fetch_one(&pool)
            .await
            .expect("count recorded");
        assert_eq!(after_plan, 0, "a plan opens no batch and mints no tag");

        let outcome = run(&svcs, &[raw]).await;

        let recorded: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM import_batch_tags WHERE import_batch_id = ?")
                .bind(outcome.batch_id.to_string())
                .fetch_one(&pool)
                .await
                .expect("count recorded");
        assert_eq!(recorded, 2, "household and household:food");
    }

    /// Import, discard, import: the tag tree ends where it started plus one
    /// run's worth, not two — a discarded run's tags go with it, and the
    /// second run mints them afresh and says so.
    #[sqlx::test(migrations = "./migrations")]
    async fn import_discard_import_leaves_the_tag_tree_flat(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let raw = RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description("groceries")
            .tags(vec!["household:food".to_owned()])
            .postings(vec![leg("Assets:Bank", Some(50_i64))])
            .build();

        let first = run(&svcs, std::slice::from_ref(&raw)).await;
        let discarded = svcs
            .batches
            .discard(&first.batch_id, None)
            .await
            .expect("discard")
            .outcome;
        assert_eq!(discarded.removed_tags, 2, "household and household:food");

        let second = run(&svcs, &[raw]).await;

        assert_eq!(
            second.created_tags,
            vec!["household:food".to_owned()],
            "the second run mints the path again, as the first did"
        );
        let tags: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tags")
            .fetch_one(&pool)
            .await
            .expect("count tags");
        assert_eq!(tags, 2, "one run's tags, not two runs' worth");
    }

    /// A tag path that will not parse warns once and is dropped; the leg it was
    /// stated on still persists. Unlike an unresolved account or commodity, a
    /// bad tag never costs the leg — tags are decoration, the amount is the
    /// value.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_malformed_tag_costs_the_tag_not_the_leg(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let raw = RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description("groceries")
            .tags(vec!["person::alpha".to_owned()])
            .postings(vec![leg("Assets:Bank", Some(50_i64))])
            .build();

        let outcome = run(&svcs, &[raw]).await;

        assert_eq!(outcome.new_transactions, 1);
        assert_eq!(outcome.skipped_postings, 0);
        assert_eq!(outcome.created_tags, Vec::<String>::new());
        assert_eq!(tag_names_of_transaction(&pool).await, Vec::<String>::new());
    }

    /// A malformed tag is its own cause, not the account-path one: a report
    /// grouping by cause and printing a count per group would otherwise
    /// overstate the postings lost to malformed account paths. It is noted but
    /// never charged, so no count moves.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_malformed_tag_is_diagnosed_without_being_charged(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let raw = RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description("groceries")
            .tags(vec!["person::alpha".to_owned()])
            .postings(vec![leg("Assets:Bank", Some(50_i64))])
            .build();

        let outcome = run(&svcs, &[raw]).await;

        let causes: Vec<SkipCause> = outcome.diagnostics.iter().map(|d| d.cause).collect();
        assert_eq!(causes, vec![SkipCause::MalformedTag]);
        let detail = outcome
            .diagnostics
            .first()
            .map(|d| d.detail.clone())
            .expect("one diagnostic");
        assert_eq!(detail, "person::alpha");
        assert_eq!(
            outcome.other_skipped_postings, 0,
            "a dropped tag costs the tag, never a posting"
        );
        assert_eq!(outcome.skipped_postings, 0);
    }

    /// The warn-once guard is keyed on the spelling, not the leg, so the second
    /// occurrence of a bad path takes the `continue` arm rather than the `Err`
    /// arm. It must still be dropped there: a spelling that warns once has to
    /// stay dropped everywhere it appears, on postings as much as on the
    /// transaction.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_repeated_malformed_posting_tag_stays_dropped(pool: SqlitePool) {
        let (bank, food) = two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let raw = RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description("groceries")
            .postings(vec![
                RawPosting::builder()
                    .account("Assets:Bank")
                    .maybe_amount(Some(Amount::new(
                        Decimal::from(-50_i64),
                        CommodityCode::new("AUD"),
                    )))
                    .tags(vec!["person::alpha".to_owned(), "reimbursable".to_owned()])
                    .build(),
                RawPosting::builder()
                    .account("Expenses:Food")
                    .maybe_amount(Some(Amount::new(
                        Decimal::from(50_i64),
                        CommodityCode::new("AUD"),
                    )))
                    .tags(vec!["person::alpha".to_owned()])
                    .build(),
            ])
            .build();

        let outcome = run(&svcs, &[raw]).await;

        // Both legs persist, and only the parsable tag was created.
        assert_eq!(outcome.new_transactions, 1);
        assert_eq!(outcome.skipped_postings, 0);
        assert_eq!(outcome.created_tags, vec!["reimbursable".to_owned()]);

        assert_eq!(
            tag_names_of_posting(&pool, &bank).await,
            vec!["reimbursable".to_owned()]
        );
        assert_eq!(
            tag_names_of_posting(&pool, &food).await,
            Vec::<String>::new()
        );
    }

    /// `Transaction::effective_tags` already unions the two levels, so they are
    /// persisted separately rather than posting tags being flattened upward.
    #[sqlx::test(migrations = "./migrations")]
    async fn posting_tags_stay_at_the_posting_level(pool: SqlitePool) {
        let (bank, _food) = two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let raw = RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description("groceries")
            .tags(vec!["household".to_owned()])
            .postings(vec![
                RawPosting::builder()
                    .account("Assets:Bank")
                    .maybe_amount(Some(Amount::new(
                        Decimal::from(50_i64),
                        CommodityCode::new("AUD"),
                    )))
                    .tags(vec!["reimbursable".to_owned()])
                    .build(),
            ])
            .build();

        let outcome = run(&svcs, &[raw]).await;

        assert_eq!(
            outcome.created_tags,
            vec!["household".to_owned(), "reimbursable".to_owned()]
        );
        // The transaction carries only its own tag...
        assert_eq!(
            tag_names_of_transaction(&pool).await,
            vec!["household".to_owned()]
        );
        // ...and the posting only its own.
        assert_eq!(
            tag_names_of_posting(&pool, &bank).await,
            vec!["reimbursable".to_owned()]
        );
    }

    /// A re-import of the same document names the same tag again, but
    /// `create_paths` reuses the existing tag rather than minting a duplicate,
    /// so the second run's `created_tags` is empty.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_re_run_creates_no_further_tags(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let raw = RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description("groceries")
            .tags(vec!["household".to_owned()])
            .postings(vec![leg("Assets:Bank", Some(50_i64))])
            .build();
        run(&svcs, std::slice::from_ref(&raw)).await;

        let outcome = run(&svcs, &[raw]).await;

        assert_eq!(outcome.created_tags, Vec::<String>::new());
        assert_eq!(outcome.new_transactions, 0);
    }

    /// A later import naming a case variant of an already-imported tag resolves
    /// to the existing tag rather than forking a sibling — `tag_names_match` exercised
    /// through the whole import stack, not just at the `TagService` level (see
    /// `create_paths_maps_case_variants_to_one_tag` in `tag.rs`) or for an
    /// identical spelling (see `a_re_run_creates_no_further_tags` above).
    #[sqlx::test(migrations = "./migrations")]
    async fn a_later_import_folds_a_case_variant_tag(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let first = RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description("groceries")
            .tags(vec!["household".to_owned()])
            .postings(vec![leg("Assets:Bank", Some(50_i64))])
            .build();
        run(&svcs, &[first]).await;

        let second = RawTransaction::builder()
            .date(date(2025, 6, 28))
            .description("more groceries")
            .tags(vec!["Household".to_owned()])
            .postings(vec![leg("Assets:Bank", Some(30_i64))])
            .build();
        let outcome = run(&svcs, &[second]).await;

        assert!(
            outcome.created_tags.is_empty(),
            "a case variant of an existing tag must not be reported as created"
        );
        assert_eq!(outcome.new_transactions, 1);
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tags")
            .fetch_one(&pool)
            .await
            .expect("count tags");
        assert_eq!(
            count, 1,
            "the case variant must fold onto the one existing tag row"
        );
    }

    /// The warn-once guard collapses two rows naming one missing account into a
    /// single log line, but the report needs both rows, so the diagnostic must
    /// be recorded per occurrence rather than per distinct path.
    #[sqlx::test(migrations = "./migrations")]
    async fn every_occurrence_of_a_missing_account_is_diagnosed(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let docs = vec![
            raw_with(
                "ONE",
                vec![
                    leg("Assets:Bank", Some(-5_i64)),
                    leg("Expenses:Utilities:Gas", Some(5_i64)),
                ],
            ),
            raw_with(
                "TWO",
                vec![
                    leg("Assets:Bank", Some(-7_i64)),
                    leg("Expenses:Utilities:Gas", Some(7_i64)),
                ],
            ),
        ];

        let outcome = run(&svcs, &docs).await;

        let missing: Vec<&Diagnostic> = outcome
            .diagnostics
            .iter()
            .filter(|d| d.cause == SkipCause::UnresolvedAccount)
            .collect();
        assert_eq!(
            missing.len(),
            2,
            "the warn-once guard must not collapse per-row diagnostics"
        );
        assert_eq!(outcome.unresolved_accounts, vec!["Expenses:Utilities:Gas"]);
    }

    /// A path that will not parse is its own cause, distinct from a path that
    /// parses but names nothing.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_malformed_path_is_diagnosed_as_such(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let doc = raw_with(
            "BAD",
            vec![
                leg("Assets:Bank", Some(-5_i64)),
                leg("Assets::Checking", Some(5_i64)),
            ],
        );

        let outcome = run(&svcs, core::slice::from_ref(&doc)).await;

        let causes: Vec<SkipCause> = outcome.diagnostics.iter().map(|d| d.cause).collect();
        assert!(causes.contains(&SkipCause::MalformedPath), "got {causes:?}");
        assert_eq!(outcome.other_skipped_postings, 1);
    }

    /// A row skipped whole for an ambiguous residual is diagnosed once, for the
    /// row, rather than once per leg.
    #[sqlx::test(migrations = "./migrations")]
    async fn an_ambiguous_residual_is_diagnosed_as_such(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let doc = raw_with(
            "TWO ELIDED",
            vec![leg("Assets:Bank", None), leg("Expenses:Food", None)],
        );

        let outcome = run(&svcs, core::slice::from_ref(&doc)).await;

        let causes: Vec<SkipCause> = outcome.diagnostics.iter().map(|d| d.cause).collect();
        assert_eq!(causes, vec![SkipCause::AmbiguousResidual]);
    }

    /// The diagnostic carries the document location, so a report can point the
    /// user at the row rather than only at the cause.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_diagnostic_names_the_document_location(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let doc = raw_with(
            "ONE",
            vec![
                leg("Assets:Bank", Some(-5_i64)),
                leg("Expenses:Utilities:Gas", Some(5_i64)),
            ],
        );

        let outcome = run(&svcs, core::slice::from_ref(&doc)).await;

        let first = outcome.diagnostics.first().expect("one diagnostic");
        assert_eq!(first.location, location_of(&doc));
    }

    // MARK: Declarations

    /// Runs an import of `decls` and `raws` with no profile.
    async fn run_declared(
        svcs: &Services,
        decls: &[Declaration],
        raws: &[RawTransaction],
    ) -> ImportOutcome {
        execute_import(
            &svcs.transactions,
            &svcs.sources,
            &svcs.accounts,
            &svcs.commodities,
            &svcs.tags,
            &svcs.batches,
            None,
            "test",
            decls,
            raws,
            false,
        )
        .await
        .expect("import")
    }

    /// Plans an import of `decls` and `raws` with no profile.
    async fn plan_declared(
        svcs: &Services,
        decls: &[Declaration],
        raws: &[RawTransaction],
    ) -> ImportPlan {
        plan_import(
            &svcs.transactions,
            &svcs.sources,
            &svcs.accounts,
            &svcs.commodities,
            &svcs.tags,
            &svcs.batches,
            None,
            "test",
            decls,
            raws,
            false,
        )
        .await
        .expect("the plan")
    }

    /// The location every fixture declaration of `kind` on `path` reports.
    fn decl_location(kind: &str, path: &str) -> SourceLocation {
        SourceLocation::builder()
            .display(format!("ledger.beancount {kind} {path}"))
            .build()
    }

    /// An `open` of `path` on `on`, declaring `codes`.
    fn open_decl(path: &str, on: jiff::civil::Date, codes: &[&str]) -> Declaration {
        Declaration::Open(
            AccountOpen::builder()
                .date(on)
                .account(path)
                .commodities(codes.iter().map(|code| (*code).to_owned()).collect())
                .source_location(decl_location("open", path))
                .build(),
        )
    }

    /// A `close` of `path` on `on`.
    fn close_decl(path: &str, on: jiff::civil::Date) -> Declaration {
        Declaration::Close(
            AccountClose::builder()
                .date(on)
                .account(path)
                .source_location(decl_location("close", path))
                .build(),
        )
    }

    /// A one-leg transaction on `Assets:Bank:Checking` dated `on`.
    fn checking_row(description: &str, on: jiff::civil::Date, amount: i64) -> RawTransaction {
        RawTransaction::builder()
            .date(on)
            .description(description)
            .postings(vec![leg("Assets:Bank:Checking", Some(amount))])
            .build()
    }

    /// Stores `path` with `opened_on` and `commodities` on its leaf.
    async fn store_account(
        svcs: &Services,
        path: &str,
        opened_on: Option<jiff::civil::Date>,
        commodities: Vec<CommodityId>,
    ) -> AccountId {
        svcs.accounts
            .create_path(
                &PathSpec::builder()
                    .path(AccountPath::parse(path).expect("a valid path"))
                    .maybe_opened_on(opened_on)
                    .commodity_ids(commodities)
                    .build(),
            )
            .await
            .expect("store the account")
    }

    /// Reads the stored account at `path`.
    async fn account_at(svcs: &Services, path: &str) -> bc_models::Account {
        let resolver = AccountResolver::load(&svcs.accounts)
            .await
            .expect("load the account tree");
        let Resolution::Resolved { id, .. } =
            resolver.resolve(&AccountPath::parse(path).expect("a valid path"))
        else {
            panic!("{path} is not stored");
        };
        svcs.accounts.find_by_id(&id).await.expect("the account")
    }

    /// The id of the registered commodity coded `code`.
    async fn commodity_id(svcs: &Services, code: &str) -> CommodityId {
        svcs.commodities
            .list_all()
            .await
            .expect("list commodities")
            .into_iter()
            .find(|commodity| commodity.code() == code)
            .map(|commodity| commodity.id().clone())
            .expect("a seeded commodity")
    }

    /// Counts the account events in the log.
    async fn account_event_count(pool: &SqlitePool) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM events WHERE kind LIKE 'Account%'")
            .fetch_one(pool)
            .await
            .expect("count account events")
    }

    /// An `open` creates the account before legs resolve, so a leg into it
    /// lands in the same run.
    #[sqlx::test(migrations = "./migrations")]
    async fn open_creates_account_and_its_leg_resolves(pool: SqlitePool) {
        let svcs = services(&pool).await;
        let aud = commodity_id(&svcs, "AUD").await;
        let decls = [open_decl(
            "Assets:Bank:Checking",
            date(2019, 3, 1),
            &["AUD"],
        )];
        let raws = [checking_row("DEPOSIT", date(2019, 6, 1), 5_i64)];

        let outcome = run_declared(&svcs, &decls, &raws).await;

        assert_eq!(
            outcome.created_accounts,
            vec!["Assets", "Assets:Bank", "Assets:Bank:Checking"]
        );
        assert_eq!(outcome.new_transactions, 1);
        assert_eq!(outcome.unresolved_accounts, Vec::<String>::new());
        assert!(outcome.warnings.is_empty(), "{:?}", outcome.warnings);
        let checking = account_at(&svcs, "Assets:Bank:Checking").await;
        assert_eq!(checking.opened_on(), Some(date(2019, 3, 1)));
        assert_eq!(checking.commodities(), [aud]);
    }

    /// Only the missing segments are created and listed.
    #[sqlx::test(migrations = "./migrations")]
    async fn open_creates_only_the_missing_segments(pool: SqlitePool) {
        let svcs = services(&pool).await;
        store_account(&svcs, "Assets:Bank", None, Vec::new()).await;
        let decls = [open_decl("Assets:Bank:Checking", date(2019, 3, 1), &[])];

        let outcome = run_declared(&svcs, &decls, &[]).await;

        assert_eq!(outcome.created_accounts, vec!["Assets:Bank:Checking"]);
    }

    /// A `close` lands before `check_postings` runs, so the run's own posting
    /// after it warns.
    #[sqlx::test(migrations = "./migrations")]
    async fn posting_after_declared_close_warns(pool: SqlitePool) {
        let svcs = services(&pool).await;
        let decls = [
            open_decl("Assets:Bank:Checking", date(2019, 3, 1), &["AUD"]),
            close_decl("Assets:Bank:Checking", date(2020, 1, 1)),
        ];
        let raws = [checking_row("LATE", date(2020, 2, 1), 5_i64)];

        let outcome = run_declared(&svcs, &decls, &raws).await;

        assert_eq!(
            account_at(&svcs, "Assets:Bank:Checking").await.closed_on(),
            Some(date(2020, 1, 1))
        );
        assert!(
            outcome
                .warnings
                .iter()
                .any(|warning| matches!(warning, Warning::PostingAfterAccountClosed { .. })),
            "{:?}",
            outcome.warnings
        );
    }

    /// Review Focus 1: a `close` dated before the stored opening date is
    /// refused with a warning, and the import carries on.
    #[sqlx::test(migrations = "./migrations")]
    async fn open_after_close_in_one_file_warns_not_aborts(pool: SqlitePool) {
        let svcs = services(&pool).await;
        store_account(
            &svcs,
            "Assets:Bank:Checking",
            Some(date(2019, 3, 1)),
            Vec::new(),
        )
        .await;
        let decls = [
            close_decl("Assets:Bank:Checking", date(2019, 1, 1)),
            open_decl("Assets:Bank:Checking", date(2019, 3, 1), &[]),
        ];

        let outcome = run_declared(&svcs, &decls, &[]).await;

        let [
            Warning::DeclarationNotApplied {
                ref account_path, ..
            },
        ] = outcome.warnings[..]
        else {
            panic!("expected one refusal, got {:?}", outcome.warnings);
        };
        assert_eq!(account_path, "Assets:Bank:Checking");
        assert_eq!(
            account_at(&svcs, "Assets:Bank:Checking").await.closed_on(),
            None
        );
    }

    /// Review Focus 2: `Cascade::Reject` refuses to close a parent with an
    /// open child, and the refusal names the parent.
    #[sqlx::test(migrations = "./migrations")]
    async fn close_of_parent_with_open_child_warns(pool: SqlitePool) {
        let svcs = services(&pool).await;
        store_account(&svcs, "Assets:Bank:Checking", None, Vec::new()).await;
        let decls = [close_decl("Assets:Bank", date(2020, 1, 1))];

        let outcome = run_declared(&svcs, &decls, &[]).await;

        let [
            Warning::DeclarationNotApplied {
                ref account_path, ..
            },
        ] = outcome.warnings[..]
        else {
            panic!("expected one refusal, got {:?}", outcome.warnings);
        };
        assert_eq!(account_path, "Assets:Bank");
        assert_eq!(account_at(&svcs, "Assets:Bank").await.closed_on(), None);
    }

    /// Review Focus 3: an `open` declaring no commodities neither compares nor
    /// changes the stored list.
    #[sqlx::test(migrations = "./migrations")]
    async fn declared_empty_commodities_leave_stored_list(pool: SqlitePool) {
        let svcs = services(&pool).await;
        let aud = commodity_id(&svcs, "AUD").await;
        store_account(
            &svcs,
            "Assets:Bank:Checking",
            Some(date(2019, 3, 1)),
            vec![aud.clone()],
        )
        .await;
        let decls = [open_decl("Assets:Bank:Checking", date(2019, 3, 1), &[])];

        let outcome = run_declared(&svcs, &decls, &[]).await;

        assert!(outcome.warnings.is_empty(), "{:?}", outcome.warnings);
        assert_eq!(
            account_at(&svcs, "Assets:Bank:Checking")
                .await
                .commodities(),
            [aud]
        );
    }

    /// A declared date differing from the stored one warns and keeps the
    /// stored date.
    #[sqlx::test(migrations = "./migrations")]
    async fn conflicting_opened_on_warns_and_keeps_stored(pool: SqlitePool) {
        let svcs = services(&pool).await;
        let id = store_account(
            &svcs,
            "Assets:Bank:Checking",
            Some(date(2018, 1, 1)),
            Vec::new(),
        )
        .await;
        let decls = [open_decl("Assets:Bank:Checking", date(2019, 3, 1), &[])];

        let outcome = run_declared(&svcs, &decls, &[]).await;

        assert_eq!(
            outcome.warnings,
            vec![Warning::DeclarationConflict {
                account_id: id,
                account_path: "Assets:Bank:Checking".to_owned(),
                field: DeclaredField::OpenedOn,
                stored: "2018-01-01".to_owned(),
                declared: "2019-03-01".to_owned(),
            }]
        );
        assert_eq!(
            account_at(&svcs, "Assets:Bank:Checking").await.opened_on(),
            Some(date(2018, 1, 1))
        );
    }

    /// An unregistered code joins the worklist; the account is still created
    /// with the codes that did resolve.
    #[sqlx::test(migrations = "./migrations")]
    async fn unresolved_open_commodity_reported(pool: SqlitePool) {
        let svcs = services(&pool).await;
        let aud = commodity_id(&svcs, "AUD").await;
        let decls = [open_decl(
            "Assets:Bank:Checking",
            date(2019, 3, 1),
            &["XXX", "AUD"],
        )];

        let outcome = run_declared(&svcs, &decls, &[]).await;

        assert_eq!(outcome.unresolved_commodities, vec!["XXX"]);
        assert_eq!(
            outcome.diagnostics,
            vec![Diagnostic {
                location: "ledger.beancount open Assets:Bank:Checking".to_owned(),
                cause: SkipCause::UnresolvedCommodity,
                detail: "XXX".to_owned(),
            }]
        );
        let checking = account_at(&svcs, "Assets:Bank:Checking").await;
        assert_eq!(checking.opened_on(), Some(date(2019, 3, 1)));
        assert_eq!(checking.commodities(), [aud]);
    }

    /// An `open` the tree refuses to create reports only the refusal: its
    /// codes would describe an account that will not exist.
    async fn assert_refused_open_reports_no_codes(svcs: &Services, path: &str) {
        let decls = [open_decl(path, date(2019, 3, 1), &["XXX"])];

        let outcome = plan_then_commit(svcs, &decls, &[]).await;

        assert_eq!(outcome.unresolved_commodities, Vec::<String>::new());
        assert_eq!(
            outcome
                .diagnostics
                .iter()
                .map(|diagnostic| diagnostic.cause)
                .collect::<Vec<_>>(),
            vec![SkipCause::IgnoredDeclaration],
            "{:?}",
            outcome.diagnostics
        );
        assert_eq!(outcome.created_accounts, Vec::<String>::new());
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_open_under_an_unknown_root_reports_no_codes(pool: SqlitePool) {
        let svcs = services(&pool).await;
        assert_refused_open_reports_no_codes(&svcs, "Bogus:Checking").await;
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_open_under_a_closed_parent_reports_no_codes(pool: SqlitePool) {
        let svcs = services(&pool).await;
        let bank = store_account(&svcs, "Assets:Bank", None, Vec::new()).await;
        svcs.accounts
            .close(&bank, date(2019, 1, 1), Cascade::Reject)
            .await
            .expect("close the parent");
        assert_refused_open_reports_no_codes(&svcs, "Assets:Bank:Checking").await;
    }

    /// A `close` of a missing account joins the account worklist and creates
    /// nothing.
    #[sqlx::test(migrations = "./migrations")]
    async fn close_of_missing_account_is_unresolved(pool: SqlitePool) {
        let svcs = services(&pool).await;
        let decls = [close_decl("Assets:Bank:Checking", date(2020, 1, 1))];

        let outcome = run_declared(&svcs, &decls, &[]).await;

        assert_eq!(outcome.unresolved_accounts, vec!["Assets:Bank:Checking"]);
        assert_eq!(outcome.created_accounts, Vec::<String>::new());
        assert_eq!(
            outcome
                .diagnostics
                .iter()
                .map(|diagnostic| diagnostic.cause)
                .collect::<Vec<_>>(),
            vec![SkipCause::UnresolvedAccount]
        );
        let accounts: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM accounts")
            .fetch_one(&pool)
            .await
            .expect("count accounts");
        assert_eq!(accounts, 0);
    }

    /// The earliest `open` applies wherever it is listed; the other is
    /// diagnosed and skipped.
    #[sqlx::test(migrations = "./migrations")]
    async fn duplicate_open_records_diagnostic(pool: SqlitePool) {
        let svcs = services(&pool).await;
        let decls = [
            open_decl("Assets:Bank:Checking", date(2019, 4, 1), &[]),
            open_decl("Assets:Bank:Checking", date(2019, 3, 1), &[]),
        ];

        let outcome = run_declared(&svcs, &decls, &[]).await;

        assert_eq!(
            outcome.diagnostics,
            vec![Diagnostic {
                location: "ledger.beancount open Assets:Bank:Checking".to_owned(),
                cause: SkipCause::IgnoredDeclaration,
                detail: "duplicate open for Assets:Bank:Checking; the earliest, then the \
                         first listed, applies"
                    .to_owned(),
            }]
        );
        assert!(outcome.warnings.is_empty(), "{:?}", outcome.warnings);
        assert_eq!(
            account_at(&svcs, "Assets:Bank:Checking").await.opened_on(),
            Some(date(2019, 3, 1))
        );
    }

    /// A declaration path that will not parse is diagnosed as for a leg.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_malformed_declaration_path_is_diagnosed(pool: SqlitePool) {
        let svcs = services(&pool).await;
        let decls = [open_decl("Assets::Checking", date(2019, 3, 1), &[])];

        let outcome = run_declared(&svcs, &decls, &[]).await;

        assert_eq!(
            outcome.diagnostics,
            vec![Diagnostic {
                location: "ledger.beancount open Assets::Checking".to_owned(),
                cause: SkipCause::MalformedPath,
                detail: "Assets::Checking".to_owned(),
            }]
        );
        assert_eq!(outcome.created_accounts, Vec::<String>::new());
    }

    /// A path the account tree refuses to create is diagnosed rather than
    /// aborting the run, and a plan predicts the refusal.
    #[sqlx::test(migrations = "./migrations")]
    async fn an_open_under_an_unknown_root_is_ignored(pool: SqlitePool) {
        let svcs = services(&pool).await;
        let decls = [open_decl("Savings:Jar", date(2019, 3, 1), &[])];

        let planned = plan_declared(&svcs, &decls, &[]).await;
        let outcome = run_declared(&svcs, &decls, &[]).await;

        assert_eq!(outcome.created_accounts, Vec::<String>::new());
        assert_eq!(
            outcome
                .diagnostics
                .iter()
                .map(|diagnostic| diagnostic.cause)
                .collect::<Vec<_>>(),
            vec![SkipCause::IgnoredDeclaration]
        );
        assert_eq!(planned.would_create_accounts, outcome.created_accounts);
        assert_eq!(planned.diagnostics, outcome.diagnostics);
    }

    /// A re-run compares every field equal: it writes nothing and warns about
    /// nothing.
    #[sqlx::test(migrations = "./migrations")]
    async fn reimport_is_quiet(pool: SqlitePool) {
        let svcs = services(&pool).await;
        let decls = [
            open_decl("Assets:Bank:Checking", date(2019, 3, 1), &["AUD"]),
            close_decl("Assets:Bank:Checking", date(2020, 1, 1)),
        ];
        run_declared(&svcs, &decls, &[]).await;
        let events = account_event_count(&pool).await;

        let again = run_declared(&svcs, &decls, &[]).await;

        assert_eq!(again.created_accounts, Vec::<String>::new());
        assert!(again.warnings.is_empty(), "{:?}", again.warnings);
        assert_eq!(account_event_count(&pool).await, events);
    }

    /// Every creation and fill is recorded against the batch, so a discard
    /// can take it back.
    #[sqlx::test(migrations = "./migrations")]
    async fn commit_records_declarations_against_batch(pool: SqlitePool) {
        let svcs = services(&pool).await;
        let bank = store_account(&svcs, "Assets:Bank", None, Vec::new()).await;
        let decls = [
            open_decl("Assets:Bank", date(2019, 1, 1), &[]),
            open_decl("Assets:Bank:Checking", date(2019, 3, 1), &[]),
        ];

        let outcome = run_declared(&svcs, &decls, &[]).await;

        let checking = account_at(&svcs, "Assets:Bank:Checking").await;
        let mut rows: Vec<(String, i64, Option<String>)> = sqlx::query_as(
            "SELECT account_id, created, opened_on FROM import_batch_accounts \
             WHERE import_batch_id = ?",
        )
        .bind(outcome.batch_id.to_string())
        .fetch_all(&pool)
        .await
        .expect("the batch's account rows");
        rows.sort();
        let mut expected = vec![
            (bank.to_string(), 0_i64, Some("2019-01-01".to_owned())),
            (checking.id().to_string(), 1_i64, None),
        ];
        expected.sort();
        assert_eq!(rows, expected);
    }

    // MARK: Dry run

    /// Plans an import with no profile, under the "test" importer name.
    async fn plan(svcs: &Services, raws: &[RawTransaction]) -> ImportPlan {
        plan_import(
            &svcs.transactions,
            &svcs.sources,
            &svcs.accounts,
            &svcs.commodities,
            &svcs.tags,
            &svcs.batches,
            None,
            "test",
            &[],
            raws,
            false,
        )
        .await
        .expect("the plan")
    }

    /// Snapshots every table an import can write, for a writes-nothing assertion.
    async fn table_counts(pool: &SqlitePool) -> Vec<(&'static str, i64)> {
        let mut out = Vec::new();
        for (table, query) in [
            ("transactions", "SELECT COUNT(*) FROM transactions"),
            ("postings", "SELECT COUNT(*) FROM postings"),
            (
                "transaction_sources",
                "SELECT COUNT(*) FROM transaction_sources",
            ),
            ("tags", "SELECT COUNT(*) FROM tags"),
            ("import_batches", "SELECT COUNT(*) FROM import_batches"),
        ] {
            let count: i64 = sqlx::query_scalar(query)
                .fetch_one(pool)
                .await
                .expect("the count");
            out.push((table, count));
        }
        out
    }

    /// Documents spanning every branch the plan must predict: a clean create, a
    /// missing account, an unregistered commodity, a malformed path, and two
    /// elided legs.
    fn interesting_documents() -> Vec<RawTransaction> {
        // Tags are the one thing the two sinks reach different services for —
        // one creates the paths, the other only resolves them — so a fixture
        // naming none would leave the field most worth comparing compared as
        // empty against empty.
        let mut coffee = raw("COFFEE", -5_i64);
        coffee.tags = vec!["holiday".to_owned()];
        vec![
            coffee,
            raw_with(
                "MISSING",
                vec![
                    leg("Assets:Bank", Some(-5_i64)),
                    leg("Expenses:Utilities:Gas", Some(5_i64)),
                ],
            ),
            raw_with(
                "UNREGISTERED",
                vec![
                    leg("Assets:Bank", Some(-6_i64)),
                    coded_leg("Expenses:Food", dec!(6), "DOGE"),
                ],
            ),
            raw_with(
                "BADPATH",
                vec![
                    leg("Assets:Bank", Some(-5_i64)),
                    leg("Assets::Checking", Some(5_i64)),
                ],
            ),
            raw_with(
                "TWOELIDED",
                vec![leg("Assets:Bank", None), leg("Expenses:Food", None)],
            ),
        ]
    }

    /// The whole point of a dry run: it touches no table an import writes.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_plan_writes_nothing(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let mut tagged = raw_with(
            "TAGGED",
            vec![
                leg("Assets:Bank", Some(-9_i64)),
                leg("Expenses:Food", Some(9_i64)),
            ],
        );
        tagged.tags = vec!["holiday".to_owned()];
        let docs = vec![raw("COFFEE", -5_i64), tagged];
        let before = table_counts(&pool).await;

        plan(&svcs, &docs).await;

        assert_eq!(table_counts(&pool).await, before);
    }

    /// The load-bearing claim of the feature: a plan is the run it predicts,
    /// with the terminal writes diverted. Every count, both worklists, the tag
    /// list and the diagnostics must agree, because no decision in a run
    /// observes a write that run made.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_plan_predicts_what_the_run_does(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let docs = interesting_documents();

        let planned = plan(&svcs, &docs).await;
        let outcome = run(&svcs, &docs).await;

        assert_eq!(planned.new_transactions, outcome.new_transactions);
        assert_eq!(planned.attached_postings, outcome.attached_postings);
        assert_eq!(planned.skipped_postings, outcome.skipped_postings);
        assert_eq!(
            planned.unresolved_account_postings,
            outcome.unresolved_account_postings
        );
        assert_eq!(
            planned.unresolved_commodity_postings,
            outcome.unresolved_commodity_postings
        );
        assert_eq!(
            planned.other_skipped_postings,
            outcome.other_skipped_postings
        );
        assert_eq!(planned.unresolved_accounts, outcome.unresolved_accounts);
        assert_eq!(
            planned.unresolved_commodities,
            outcome.unresolved_commodities
        );
        assert_eq!(planned.would_create_tags, outcome.created_tags);
        assert_eq!(planned.charged_by_cause, outcome.charged_by_cause);
        assert_eq!(planned.diagnostics, outcome.diagnostics);

        assert_eq!(planned.new_transactions, 4, "the fixture must create rows");
        assert_eq!(
            planned.would_create_tags,
            vec!["holiday".to_owned()],
            "the fixture must name a tag, or the tag equality above is vacuous — and it is \
             the one field the two sinks reach different services for"
        );
        assert_eq!(
            (
                planned.unresolved_account_postings,
                planned.unresolved_commodity_postings,
                planned.other_skipped_postings
            ),
            (1, 1, 3),
            "every skip bucket must be exercised, or the equality above is vacuous"
        );
        assert_eq!(
            planned.charged_by_cause,
            vec![
                (SkipCause::UnresolvedAccount, 1),
                (SkipCause::UnresolvedCommodity, 1),
                (SkipCause::MalformedPath, 1),
                (SkipCause::AmbiguousResidual, 2),
            ],
            "TWOELIDED charges both of its legs to one diagnostic, so this must diverge from \
             counting diagnostics per cause, or the equality above is vacuous"
        );
    }

    /// A plan creates what the run creates: a leg into a declared account
    /// resolves in both, and the would-be accounts match the created ones.
    #[sqlx::test(migrations = "./migrations")]
    async fn plan_matches_commit_for_declarations(pool: SqlitePool) {
        let svcs = services(&pool).await;
        let decls = [
            open_decl("Assets:Bank:Checking", date(2019, 3, 1), &["AUD"]),
            open_decl("Expenses:Food", date(2019, 3, 1), &[]),
            open_decl("Assets:Bank", date(2019, 3, 1), &[]),
        ];
        let raws = [raw_with(
            "GROCERIES",
            vec![
                leg("Assets:Bank:Checking", Some(-5_i64)),
                leg("Expenses:Food", Some(5_i64)),
            ],
        )];
        let accounts_before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM accounts")
            .fetch_one(&pool)
            .await
            .expect("count accounts");

        let planned = plan_declared(&svcs, &decls, &raws).await;
        let accounts_after_plan: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM accounts")
            .fetch_one(&pool)
            .await
            .expect("count accounts");
        let outcome = run_declared(&svcs, &decls, &raws).await;

        assert_eq!(
            accounts_after_plan, accounts_before,
            "a plan creates no account"
        );
        assert_eq!(planned.would_create_accounts, outcome.created_accounts);
        assert_eq!(
            planned.would_create_accounts,
            vec![
                "Assets",
                "Assets:Bank",
                "Assets:Bank:Checking",
                "Expenses",
                "Expenses:Food"
            ],
            "the fixture must create accounts, or the equality above is vacuous"
        );
        assert_eq!(planned.unresolved_accounts, Vec::<String>::new());
        assert_eq!(planned.new_transactions, 1);
        assert_eq!(planned.new_transactions, outcome.new_transactions);
        assert_eq!(planned.diagnostics, outcome.diagnostics);
        assert_eq!(
            planned.warnings, outcome.warnings,
            "an ancestor filled after its child was created is decided alike"
        );
    }

    /// Plans then commits `decls` and `raws`, asserting the plan predicted the
    /// accounts, warnings, diagnostics and worklists the commit produced.
    async fn plan_then_commit(
        svcs: &Services,
        decls: &[Declaration],
        raws: &[RawTransaction],
    ) -> ImportOutcome {
        let planned = plan_declared(svcs, decls, raws).await;
        let outcome = run_declared(svcs, decls, raws).await;
        assert_eq!(planned.would_create_accounts, outcome.created_accounts);
        assert_eq!(planned.declared, outcome.declared);
        // Compared as rendered: a would-be account carries the plan's own id.
        let rendered = |warnings: &[Warning]| -> Vec<String> {
            warnings.iter().map(ToString::to_string).collect()
        };
        assert_eq!(rendered(&planned.warnings), rendered(&outcome.warnings));
        assert_eq!(planned.diagnostics, outcome.diagnostics);
        assert_eq!(planned.unresolved_accounts, outcome.unresolved_accounts);
        assert_eq!(
            planned.unresolved_commodities,
            outcome.unresolved_commodities
        );
        assert_eq!(planned.new_transactions, outcome.new_transactions);
        outcome
    }

    /// The R5 fixture: a close dated before the stored opening date is refused
    /// in the plan as in the commit.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_plan_predicts_a_close_before_opening(pool: SqlitePool) {
        let svcs = services(&pool).await;
        store_account(
            &svcs,
            "Assets:Bank:Checking",
            Some(date(2019, 3, 1)),
            Vec::new(),
        )
        .await;
        let decls = [
            close_decl("Assets:Bank:Checking", date(2019, 1, 1)),
            open_decl("Assets:Bank:Checking", date(2019, 3, 1), &[]),
        ];

        let outcome = plan_then_commit(&svcs, &decls, &[]).await;

        assert!(
            matches!(
                outcome.warnings[..],
                [Warning::DeclarationNotApplied { .. }]
            ),
            "the fixture must be refused, or the parity above is vacuous: {:?}",
            outcome.warnings
        );
    }

    /// A parent close refused for an open child leaves the parent open, so a
    /// later open of a new child under it is created in the plan as in the
    /// commit, and a leg into that child resolves in both.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_plan_predicts_a_refused_parent_close_then_a_child_open(pool: SqlitePool) {
        let svcs = services(&pool).await;
        store_account(&svcs, "Assets:Bank:Checking", None, Vec::new()).await;
        let decls = [
            close_decl("Assets:Bank", date(2020, 1, 1)),
            open_decl("Assets:Bank:Savings", date(2020, 2, 1), &[]),
        ];
        let raws = [raw_with(
            "TRANSFER",
            vec![
                leg("Assets:Bank:Checking", Some(-5_i64)),
                leg("Assets:Bank:Savings", Some(5_i64)),
            ],
        )];

        let outcome = plan_then_commit(&svcs, &decls, &raws).await;

        assert_eq!(outcome.created_accounts, vec!["Assets:Bank:Savings"]);
        assert_eq!(outcome.unresolved_accounts, Vec::<String>::new());
        assert_eq!(outcome.new_transactions, 1);
        assert!(
            matches!(
                outcome.warnings[..],
                [Warning::DeclarationNotApplied { .. }]
            ),
            "{:?}",
            outcome.warnings
        );
    }

    /// A child the run itself creates blocks its parent's close, in the plan
    /// as in the commit.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_plan_counts_a_created_child_as_blocking(pool: SqlitePool) {
        let svcs = services(&pool).await;
        let decls = [
            open_decl("Assets:Bank:Checking", date(2019, 3, 1), &[]),
            close_decl("Assets:Bank", date(2020, 1, 1)),
        ];

        let outcome = plan_then_commit(&svcs, &decls, &[]).await;

        assert!(
            matches!(
                outcome.warnings[..],
                [Warning::DeclarationNotApplied { .. }]
            ),
            "{:?}",
            outcome.warnings
        );
    }

    /// A child closed earlier in the run no longer blocks its parent's close,
    /// in the plan as in the commit.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_plan_counts_a_close_it_applied(pool: SqlitePool) {
        let svcs = services(&pool).await;
        store_account(&svcs, "Assets:Bank:Checking", None, Vec::new()).await;
        let decls = [
            close_decl("Assets:Bank:Checking", date(2020, 1, 1)),
            close_decl("Assets:Bank", date(2020, 1, 1)),
        ];

        let outcome = plan_then_commit(&svcs, &decls, &[]).await;

        assert_eq!(outcome.warnings, Vec::<Warning>::new());
        assert_eq!(
            account_at(&svcs, "Assets:Bank").await.closed_on(),
            Some(date(2020, 1, 1))
        );
    }

    /// A parent and child closing on one date both close, whichever is
    /// listed first: the child applies first, so it no longer blocks.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_parent_listed_before_its_child_closes_with_it(pool: SqlitePool) {
        let svcs = services(&pool).await;
        store_account(&svcs, "Assets:Bank:Checking", None, Vec::new()).await;
        let decls = [
            close_decl("Assets:Bank", date(2020, 1, 1)),
            close_decl("Assets:Bank:Checking", date(2020, 1, 1)),
        ];

        let outcome = plan_then_commit(&svcs, &decls, &[]).await;

        assert_eq!(outcome.warnings, Vec::<Warning>::new());
        for path in ["Assets:Bank", "Assets:Bank:Checking"] {
            assert_eq!(
                account_at(&svcs, path).await.closed_on(),
                Some(date(2020, 1, 1)),
                "{path}"
            );
        }
    }

    /// A `close` listed before the `open` it follows applies after it: the
    /// account is created, then closed, and nothing is left unresolved.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_close_listed_before_its_open_applies_after_it(pool: SqlitePool) {
        let svcs = services(&pool).await;
        let decls = [
            close_decl("Assets:Bank:Checking", date(2020, 1, 1)),
            open_decl("Assets:Bank:Checking", date(2019, 3, 1), &[]),
        ];

        let outcome = plan_then_commit(&svcs, &decls, &[]).await;

        assert_eq!(
            outcome.created_accounts,
            vec!["Assets", "Assets:Bank", "Assets:Bank:Checking"]
        );
        assert_eq!(outcome.unresolved_accounts, Vec::<String>::new());
        assert_eq!(outcome.warnings, Vec::<Warning>::new());
        assert_eq!(outcome.diagnostics, Vec::<Diagnostic>::new());
        let checking = account_at(&svcs, "Assets:Bank:Checking").await;
        assert_eq!(
            (checking.opened_on(), checking.closed_on()),
            (Some(date(2019, 3, 1)), Some(date(2020, 1, 1)))
        );
    }

    /// Renders the opens and closes a run applied as `open <path> <date>` or
    /// `close <path> <date>`, in order.
    fn declared_lines(declared: &[DeclaredAccount]) -> Vec<String> {
        declared
            .iter()
            .map(|entry| {
                let kind = match entry.kind {
                    DeclarationKind::Open => "open",
                    DeclarationKind::Close => "close",
                };
                format!("{kind} {} {}", entry.account, entry.date)
            })
            .collect()
    }

    /// An `open` that creates its account is listed, once, under the
    /// declared path, though its ancestors are created with it.
    #[sqlx::test(migrations = "./migrations")]
    async fn an_open_that_creates_is_declared(pool: SqlitePool) {
        let svcs = services(&pool).await;
        let decls = [open_decl("Assets:Bank:Checking", date(2019, 3, 1), &[])];

        let outcome = plan_then_commit(&svcs, &decls, &[]).await;

        assert_eq!(
            declared_lines(&outcome.declared),
            ["open Assets:Bank:Checking 2019-03-01"]
        );
    }

    /// An `open` that fills a stored account's empty opening date is listed.
    #[sqlx::test(migrations = "./migrations")]
    async fn an_open_that_fills_the_opening_date_is_declared(pool: SqlitePool) {
        let svcs = services(&pool).await;
        store_account(&svcs, "Assets:Bank:Checking", None, Vec::new()).await;
        let decls = [open_decl("Assets:Bank:Checking", date(2019, 3, 1), &[])];

        let outcome = plan_then_commit(&svcs, &decls, &[]).await;

        assert_eq!(
            declared_lines(&outcome.declared),
            ["open Assets:Bank:Checking 2019-03-01"]
        );
    }

    /// A `close` of an open account is listed, after the opens it follows.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_close_of_an_open_account_is_declared(pool: SqlitePool) {
        let svcs = services(&pool).await;
        store_account(&svcs, "Assets:Bank:Savings", None, Vec::new()).await;
        let decls = [
            close_decl("Assets:Bank:Savings", date(2020, 1, 1)),
            open_decl("Assets:Bank:Checking", date(2019, 3, 1), &[]),
        ];

        let outcome = plan_then_commit(&svcs, &decls, &[]).await;

        assert_eq!(
            declared_lines(&outcome.declared),
            [
                "open Assets:Bank:Checking 2019-03-01",
                "close Assets:Bank:Savings 2020-01-01"
            ]
        );
    }

    /// A declaration equal to the stored value, one that conflicts with it,
    /// one that fills only commodities, and one the account service refuses
    /// apply nothing a reader would call an open or a close, so none is
    /// listed.
    #[rstest]
    #[case::equal_open(
        (Some(date(2019, 3, 1)), None),
        open_decl("Assets:Bank:Checking", date(2019, 3, 1), &[])
    )]
    #[case::conflicting_open(
        (Some(date(2018, 1, 1)), None),
        open_decl("Assets:Bank:Checking", date(2019, 3, 1), &[])
    )]
    #[case::commodities_only_open(
        (Some(date(2019, 3, 1)), None),
        open_decl("Assets:Bank:Checking", date(2019, 3, 1), &["AUD"])
    )]
    #[case::equal_close(
        (Some(date(2019, 3, 1)), Some(date(2020, 1, 1))),
        close_decl("Assets:Bank:Checking", date(2020, 1, 1))
    )]
    #[case::conflicting_close(
        (Some(date(2019, 3, 1)), Some(date(2019, 12, 31))),
        close_decl("Assets:Bank:Checking", date(2020, 1, 1))
    )]
    #[case::refused_close(
        (Some(date(2019, 3, 1)), None),
        close_decl("Assets:Bank:Checking", date(2019, 1, 1))
    )]
    #[tokio::test]
    async fn a_declaration_that_changes_nothing_is_not_declared(
        #[case] stored: (Option<jiff::civil::Date>, Option<jiff::civil::Date>),
        #[case] decl: Declaration,
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let pool = crate::open_db_at(&dir.path().join("db.sqlite"))
            .await
            .expect("open db");
        let svcs = services(&pool).await;
        let id = store_account(&svcs, "Assets:Bank:Checking", stored.0, Vec::new()).await;
        if let Some(closed_on) = stored.1 {
            svcs.accounts
                .close(&id, closed_on, Cascade::Reject)
                .await
                .expect("close the stored account");
        }

        let outcome = plan_then_commit(&svcs, &[decl], &[]).await;

        assert_eq!(outcome.declared, Vec::<DeclaredAccount>::new());
    }

    /// Every charge passes through `Counts::charge`, which increments the
    /// coarse column and the cause's own line together. A charge that reached
    /// only one of the two would leave the report's headline split disagreeing
    /// with the breakdown beneath it, and this is what notices.
    ///
    /// The equality is exact rather than approximate: a
    /// [`SkipCause::MalformedTag`] is only ever *noted*, never charged, so it
    /// costs no posting and enters neither tally.
    #[sqlx::test(migrations = "./migrations")]
    async fn the_per_cause_tally_sums_to_the_coarse_total(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let mut docs = interesting_documents();
        let mut malformed = raw("BADTAG", -3_i64);
        malformed.tags = vec!["person::alpha".to_owned()];
        docs.push(malformed);

        let outcome = run(&svcs, &docs).await;

        let per_cause: usize = outcome
            .charged_by_cause
            .iter()
            .map(|&(_, postings)| postings)
            .sum();
        assert_eq!(
            per_cause, outcome.skipped_postings,
            "the breakdown must account for exactly what the coarse split does"
        );
        assert!(
            outcome.skipped_postings > 0,
            "the fixture must skip something, or the equality above is vacuous"
        );
        assert!(
            outcome
                .diagnostics
                .iter()
                .any(|entry| entry.cause == SkipCause::MalformedTag),
            "the fixture must raise a malformed tag, or the exactness is untested"
        );
        assert!(
            !outcome
                .charged_by_cause
                .iter()
                .any(|&(cause, _)| cause == SkipCause::MalformedTag),
            "a malformed tag is noted, never charged, so it must not enter the tally"
        );
    }

    /// The attach branch is only reachable once an earlier run has left a
    /// transaction behind, so it needs its own fixture: import with the account
    /// missing, create it, then plan the same document again.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_plan_predicts_an_attach_against_a_partial_first_run(pool: SqlitePool) {
        bank_only_tree(&pool).await;
        let svcs = services(&pool).await;
        let docs = vec![raw_with(
            "SPLIT",
            vec![
                leg("Assets:Bank", Some(-5_i64)),
                leg("Expenses:Food", Some(5_i64)),
            ],
        )];
        run(&svcs, &docs).await;
        add_food(&pool).await;

        let planned = plan(&svcs, &docs).await;
        let outcome = run(&svcs, &docs).await;

        assert_eq!(
            planned.attached_postings, 1,
            "the second pass attaches the leg"
        );
        assert_eq!(planned.attached_postings, outcome.attached_postings);
    }

    /// The per-account totals are the report's headline figure, so they must sum
    /// every leg that would post rather than only the last row's.
    #[sqlx::test(migrations = "./migrations")]
    async fn account_totals_sum_the_legs_that_would_post(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let docs = vec![raw("COFFEE", -5_i64), raw("LUNCH", -7_i64)];

        let planned = plan(&svcs, &docs).await;

        let checking = planned
            .account_totals
            .iter()
            .find(|(path, _)| path == "Assets:Bank")
            .map(|(_, balances)| balances.get("AUD"))
            .expect("the account posts");
        assert_eq!(checking, Some(dec!(-12)));
    }

    /// `RowLocalFailure` covers the write, which a plan skips, but also the
    /// steps above the sink, which it does not. Summing a row's amounts is one
    /// of those, so an overflow there is a skip the plan is obliged to predict —
    /// the run reaches it before the sink is ever consulted.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_plan_predicts_a_row_local_failure_raised_above_the_sink(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        // The two concrete legs resolve to nothing, so the elided leg is the
        // only one left and the residual is taken from the document — where the
        // two amounts sum past `Decimal`'s range.
        let doc = raw_with(
            "OVERFLOW",
            vec![
                leg("Assets:Bank", None),
                RawPosting::builder()
                    .account("Nowhere:One")
                    .maybe_amount(Some(Amount::new(Decimal::MAX, CommodityCode::new("AUD"))))
                    .build(),
                RawPosting::builder()
                    .account("Nowhere:Two")
                    .maybe_amount(Some(Amount::new(Decimal::MAX, CommodityCode::new("AUD"))))
                    .build(),
            ],
        );

        let planned = plan(&svcs, core::slice::from_ref(&doc)).await;
        let outcome = run(&svcs, core::slice::from_ref(&doc)).await;

        assert!(
            planned
                .charged_by_cause
                .iter()
                .any(|(cause, _)| *cause == SkipCause::RowLocalFailure),
            "the plan reports the overflow, which happens above the sink"
        );
        assert_eq!(
            planned.charged_by_cause, outcome.charged_by_cause,
            "and charges it exactly as the run does"
        );
    }

    /// A real run creates the tags it names before writing a row; a plan must
    /// report the same list without bringing any of them into existence.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_plan_creates_no_tags(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let mut doc = raw("COFFEE", -5_i64);
        doc.tags = vec!["holiday".to_owned()];

        let planned = plan(&svcs, core::slice::from_ref(&doc)).await;

        assert_eq!(planned.would_create_tags, vec!["holiday".to_owned()]);
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tags")
            .fetch_one(&pool)
            .await
            .expect("the count");
        assert_eq!(count, 0);
    }

    /// An adoption is the one thing the plan sink is handed and deliberately
    /// discards: the posting is already the user's own, so the run records
    /// provenance against it rather than writing anything, and no balance
    /// moves. It still counts as an attachment, and it still feeds the
    /// residual, because its posting is among the stored ones.
    #[sqlx::test(migrations = "./migrations")]
    async fn an_adoption_is_counted_but_moves_no_total(pool: SqlitePool) {
        let food = add_food(&pool).await;
        let svcs = services(&pool).await;
        let document = raw_with(
            "COFFEE",
            vec![leg("Expenses:Food", Some(50_i64)), leg("Assets:Bank", None)],
        );
        run(&svcs, core::slice::from_ref(&document)).await;

        // The user creates the account and hand-writes the missing leg, which
        // carries no provenance — the obvious response to a partial import.
        let bank = bank_only_tree(&pool).await;
        let owner: TransactionId = owner_of_posting(&pool, &food)
            .await
            .parse()
            .expect("owning transaction id");
        let stored = svcs
            .transactions
            .find_by_id(&owner)
            .await
            .expect("stored transaction");
        let mut postings = stored.postings().to_vec();
        postings.push(
            Posting::builder()
                .id(PostingId::new())
                .account_id(bank)
                .build(),
        );
        svcs.transactions
            .edit(
                Transaction::builder()
                    .id(owner.clone())
                    .date(stored.date())
                    .description(stored.description())
                    .postings(postings)
                    .reconciliation(stored.reconciliation())
                    .created_at(*stored.created_at())
                    .build(),
            )
            .await
            .expect("hand-add an elided leg");
        let before = table_counts(&pool).await;

        let planned = plan(&svcs, core::slice::from_ref(&document)).await;

        assert_eq!(
            planned.attached_postings, 1,
            "the leg is accounted for, by adoption rather than insertion"
        );
        assert_eq!(
            bucket(&planned, "Assets:Bank"),
            Some(&Balances::new()),
            "the account is touched, but the user's own posting already holds its value"
        );
        assert_eq!(
            table_counts(&pool).await,
            before,
            "planning an adoption still writes nothing"
        );
    }

    /// Runs `raws` through `sink`, leaving its movement to read afterwards.
    async fn drive<S>(sink: &mut S, svcs: &Services, raws: &[RawTransaction]) -> Run
    where
        S: Sink,
    {
        run_with(
            sink,
            &svcs.transactions,
            &svcs.sources,
            &svcs.accounts,
            &svcs.commodities,
            &svcs.tags,
            &svcs.batches,
            None,
            "test",
            &[],
            raws,
            false,
        )
        .await
        .expect("the run")
    }

    /// The plan and the commit sink are fed the same dated movement, so a
    /// balance computed from either agrees.
    #[sqlx::test(migrations = "./migrations")]
    async fn commit_and_plan_record_the_same_movement(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let mut second = raw("LUNCH", -7_i64);
        second.date = date(2025, 6, 28);
        let docs = vec![raw("COFFEE", -5_i64), second];

        let mut plan_sink = Plan::default();
        drive(&mut plan_sink, &svcs, &docs).await;
        let planned = plan_sink.movement();
        let mut commit = Commit {
            transactions: &svcs.transactions,
            sources: &svcs.sources,
            batches: &svcs.batches,
            batch_id: None,
            movement: Movement::default(),
        };
        drive(&mut commit, &svcs, &docs).await;
        let committed = commit.movement();

        for (dom, expected) in [(27_i8, -5_i64), (28_i8, -12_i64)] {
            let day = date(2025, 6, dom);
            assert_eq!(
                planned.through("Assets:Bank", "AUD", day),
                Some(Decimal::from(expected))
            );
            assert_eq!(
                committed.through("Assets:Bank", "AUD", day),
                planned.through("Assets:Bank", "AUD", day),
                "the sinks agree on {day}"
            );
        }
    }

    /// An adopted posting is already in the ledger's stored balance, so the
    /// run's dated movement must not count it again.
    #[sqlx::test(migrations = "./migrations")]
    async fn adoption_moves_no_dated_total(pool: SqlitePool) {
        let food = add_food(&pool).await;
        let svcs = services(&pool).await;
        let document = raw_with(
            "COFFEE",
            vec![leg("Expenses:Food", Some(50_i64)), leg("Assets:Bank", None)],
        );
        run(&svcs, core::slice::from_ref(&document)).await;
        let bank = bank_only_tree(&pool).await;
        let owner: TransactionId = owner_of_posting(&pool, &food)
            .await
            .parse()
            .expect("owning transaction id");
        let stored = svcs
            .transactions
            .find_by_id(&owner)
            .await
            .expect("stored transaction");
        let mut postings = stored.postings().to_vec();
        postings.push(
            Posting::builder()
                .id(PostingId::new())
                .account_id(bank)
                .build(),
        );
        svcs.transactions
            .edit(
                Transaction::builder()
                    .id(owner.clone())
                    .date(stored.date())
                    .description(stored.description())
                    .postings(postings)
                    .reconciliation(stored.reconciliation())
                    .created_at(*stored.created_at())
                    .build(),
            )
            .await
            .expect("hand-add an elided leg");

        let mut plan_sink = Plan::default();
        drive(&mut plan_sink, &svcs, core::slice::from_ref(&document)).await;

        for day in [date(2025, 6, 27), Date::MAX] {
            assert_eq!(
                plan_sink.movement().through("Assets:Bank", "AUD", day),
                Some(Decimal::ZERO),
                "no movement through {day}"
            );
        }
    }

    // MARK: Balance drift

    /// An `AUD` amount of `value`.
    fn aud(value: i64) -> Amount {
        Amount::new(Decimal::from(value), CommodityCode::new("AUD"))
    }

    /// A one-leg `Assets:Bank` row on `on` that reports `balance`.
    fn raw_on(on: Date, desc: &str, amount: i64, balance: i64) -> RawTransaction {
        RawTransaction::builder()
            .date(on)
            .description(desc)
            .postings(vec![
                RawPosting::builder()
                    .account("Assets:Bank")
                    .maybe_amount(Some(aud(amount)))
                    .maybe_balance(Some(aud(balance)))
                    .build(),
            ])
            .source_location(
                SourceLocation::builder()
                    .display(format!("bank.csv {desc}"))
                    .build(),
            )
            .build()
    }

    /// A clean two-day statement: `-5` then `-7` from an empty ledger.
    fn clean_rows() -> Vec<RawTransaction> {
        vec![
            raw_on(date(2025, 6, 27), "COFFEE", -5, -5),
            raw_on(date(2025, 6, 28), "LUNCH", -7, -12),
        ]
    }

    /// Plans `raws`, then commits them, asserting both report the same drift.
    async fn plan_then_run(
        svcs: &Services,
        raws: &[RawTransaction],
    ) -> (ImportPlan, ImportOutcome) {
        let planned = plan(svcs, raws).await;
        let outcome = run(svcs, raws).await;
        assert_eq!(
            planned.warnings, outcome.warnings,
            "plan and commit warn alike"
        );
        assert_eq!(
            planned.balance_checks, outcome.balance_checks,
            "plan and commit check alike"
        );
        (planned, outcome)
    }

    /// The drift a warning carries, if it is one.
    fn drift_of(warning: &Warning) -> Option<&BalanceDrift> {
        if let Warning::BalanceDrift(drift) = warning {
            Some(drift)
        } else {
            None
        }
    }

    /// The drift warnings among `warnings`, as `(kind, reported - derived)`.
    fn drifts(warnings: &[Warning]) -> Vec<(DriftKind, Option<Decimal>)> {
        warnings
            .iter()
            .filter_map(drift_of)
            .map(|drift| {
                (
                    drift.kind.clone(),
                    drift.reported.checked_sub(drift.derived),
                )
            })
            .collect()
    }

    /// The check a two-day `Assets:Bank` statement reports with `status`.
    fn bank_check(path: &str, status: BalanceCheckStatus) -> BalanceCheck {
        BalanceCheck {
            account_path: path.to_owned(),
            commodity_code: "AUD".to_owned(),
            from: date(2025, 6, 27),
            to: date(2025, 6, 28),
            status,
        }
    }

    /// Returns the transaction described `description`.
    async fn transaction_named(pool: &SqlitePool, description: &str) -> TransactionId {
        let id: String = sqlx::query_scalar("SELECT id FROM transactions WHERE description = ?")
            .bind(description)
            .fetch_one(pool)
            .await
            .expect("transaction by description");
        id.parse().expect("transaction id")
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn no_balances_no_checks(pool: SqlitePool) {
        bank_only_tree(&pool).await;
        let svcs = services(&pool).await;

        let (planned, _) = plan_then_run(&svcs, &[raw("COFFEE", -5_i64)]).await;

        assert_eq!(planned.balance_checks, Vec::new());
        assert_eq!(drifts(&planned.warnings), Vec::new());
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn clean_import_agrees(pool: SqlitePool) {
        bank_only_tree(&pool).await;
        let svcs = services(&pool).await;

        let (planned, _) = plan_then_run(&svcs, &clean_rows()).await;

        assert_eq!(
            planned.balance_checks,
            vec![bank_check("Assets:Bank", BalanceCheckStatus::Agreed)]
        );
        assert_eq!(drifts(&planned.warnings), Vec::new());
        assert!(planned.rows.iter().all(|row| row.drift.is_none()));
    }

    /// The bank prints no balance on a debit, and the newest day ends on one.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_day_ending_on_a_blank_balance_raises_no_drift(pool: SqlitePool) {
        bank_only_tree(&pool).await;
        let svcs = services(&pool).await;
        let mut debit = raw_on(date(2025, 6, 29), "TRANSFER OUT", -12, 0);
        for posting in &mut debit.postings {
            posting.balance = None;
        }
        let rows = [
            debit,
            raw_on(date(2025, 6, 29), "TRANSFER IN", 7, 12),
            raw_on(date(2025, 6, 28), "INTEREST", 2, 5),
            raw_on(date(2025, 6, 27), "DEPOSIT", 3, 3),
        ];

        let (planned, _) = plan_then_run(&svcs, &rows).await;

        assert_eq!(drifts(&planned.warnings), Vec::new());
        assert_eq!(
            planned.balance_checks,
            vec![bank_check("Assets:Bank", BalanceCheckStatus::Agreed)]
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn standing_offset_warns_every_import(pool: SqlitePool) {
        let bank = bank_only_tree(&pool).await;
        let svcs = services(&pool).await;
        svcs.transactions
            .create(
                Transaction::builder()
                    .id(TransactionId::new())
                    .date(date(2025, 6, 1))
                    .description("OPENING")
                    .postings(vec![
                        Posting::builder()
                            .id(PostingId::new())
                            .account_id(bank)
                            .amount(aud(50))
                            .build(),
                    ])
                    .reconciliation(Reconciliation::Unreconciled)
                    .created_at(Timestamp::now())
                    .build(),
            )
            .await
            .expect("hand-write the offset");

        let (planned, _) = plan_then_run(&svcs, &clean_rows()).await;

        assert_eq!(
            drifts(&planned.warnings),
            vec![
                (DriftKind::Opening, Some(dec!(-50))),
                (DriftKind::Closing, Some(dec!(-50))),
            ]
        );
        assert_eq!(
            planned.balance_checks,
            vec![bank_check("Assets:Bank", BalanceCheckStatus::Differs)]
        );
    }

    /// A statement on a split account covers its sub-accounts, in the stored
    /// ledger and in the rows themselves, and leaves its siblings out.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_parent_statement_covers_its_subtree(pool: SqlitePool) {
        let bank = bank_only_tree(&pool).await;
        let mine = crate::AccountService::new(pool.clone())
            .create()
            .name("Mine")
            .account_type(AccountType::Asset)
            .parent_id(&bank)
            .call()
            .await
            .expect("Mine");
        let sibling = sibling_of(&pool, &bank, "Bank Two", AccountType::Asset).await;
        let svcs = services(&pool).await;
        let posting = |account: &AccountId, value: i64| {
            Posting::builder()
                .id(PostingId::new())
                .account_id(account.clone())
                .amount(aud(value))
                .build()
        };
        svcs.transactions
            .create(
                Transaction::builder()
                    .id(TransactionId::new())
                    .date(date(2025, 6, 1))
                    .description("OPENING")
                    .postings(vec![posting(&mine, 50), posting(&sibling, 1000)])
                    .reconciliation(Reconciliation::Unreconciled)
                    .created_at(Timestamp::now())
                    .build(),
            )
            .await
            .expect("hand-write the opening balances");
        let mut rows = vec![
            raw_on(date(2025, 6, 27), "COFFEE", -3, 45),
            raw_on(date(2025, 6, 28), "TRANSFER", -7, 38),
        ];
        for (row, split) in rows.iter_mut().zip([
            leg("Assets:Bank:Mine", Some(-2)),
            leg("Assets:Bank Two", Some(7)),
        ]) {
            row.postings.push(split);
        }

        let (planned, _) = plan_then_run(&svcs, &rows).await;

        assert_eq!(drifts(&planned.warnings), Vec::new());
        assert_eq!(
            planned.balance_checks,
            vec![bank_check("Assets:Bank", BalanceCheckStatus::Agreed)]
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn reimport_of_the_same_file_agrees(pool: SqlitePool) {
        bank_only_tree(&pool).await;
        let svcs = services(&pool).await;
        run(&svcs, &clean_rows()).await;

        let (planned, _) = plan_then_run(&svcs, &clean_rows()).await;

        assert_eq!(planned.new_transactions, 0);
        assert_eq!(
            planned.balance_checks,
            vec![bank_check("Assets:Bank", BalanceCheckStatus::Agreed)]
        );
        assert_eq!(drifts(&planned.warnings), Vec::new());
    }

    /// Adoption needs an owner to match, so the first row lands without its
    /// bank leg, and the user writes that leg by hand before the re-import.
    #[sqlx::test(migrations = "./migrations")]
    async fn adopted_leg_does_not_double_count(pool: SqlitePool) {
        let food = add_food(&pool).await;
        let svcs = services(&pool).await;
        let two_leg = |row: RawTransaction, spent: i64| RawTransaction {
            postings: [
                vec![leg("Expenses:Food", Some(spent))],
                row.postings.clone(),
            ]
            .concat(),
            ..row
        };
        let [first, second] = clean_rows().try_into().expect("two rows");
        let rows = vec![two_leg(first, 5), two_leg(second, 7)];
        run(&svcs, rows.get(..1).expect("first row")).await;
        let bank = bank_only_tree(&pool).await;
        let owner: TransactionId = owner_of_posting(&pool, &food)
            .await
            .parse()
            .expect("owning transaction id");
        let stored = svcs
            .transactions
            .find_by_id(&owner)
            .await
            .expect("stored transaction");
        let mut postings = stored.postings().to_vec();
        postings.push(
            Posting::builder()
                .id(PostingId::new())
                .account_id(bank)
                .amount(aud(-5))
                .build(),
        );
        svcs.transactions
            .edit(
                Transaction::builder()
                    .id(owner.clone())
                    .date(stored.date())
                    .description(stored.description())
                    .postings(postings)
                    .reconciliation(stored.reconciliation())
                    .created_at(*stored.created_at())
                    .build(),
            )
            .await
            .expect("hand-add the bank leg");

        let (planned, _) = plan_then_run(&svcs, &rows).await;

        assert_eq!(planned.attached_postings, 1, "the bank leg is adopted");
        assert_eq!(planned.new_transactions, 1);
        assert_eq!(
            planned.balance_checks,
            vec![bank_check("Assets:Bank", BalanceCheckStatus::Agreed)]
        );
        assert_eq!(drifts(&planned.warnings), Vec::new());
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn deleted_row_keeps_warning(pool: SqlitePool) {
        bank_only_tree(&pool).await;
        let svcs = services(&pool).await;
        run(&svcs, &clean_rows()).await;
        let coffee = transaction_named(&pool, "COFFEE").await;
        svcs.transactions
            .delete(&coffee, DeleteMode::KeepProvenance)
            .await
            .expect("delete");

        let (planned, _) = plan_then_run(&svcs, &clean_rows()).await;

        let first = planned.rows.first().expect("first row");
        assert_eq!(
            first.legs.first().map(|leg| leg.fate),
            Some(LegFate::Rejected)
        );
        assert_eq!(
            drifts(&planned.warnings),
            vec![
                (
                    DriftKind::Changed {
                        before: Decimal::ZERO,
                        since: date(2025, 6, 26),
                        location: Some(first.location.clone()),
                        cause: Some(DriftCause::LegDeleted),
                    },
                    Some(dec!(-5))
                ),
                (DriftKind::Closing, Some(dec!(-5))),
            ]
        );
        assert_eq!(
            first.drift.as_ref(),
            planned.warnings.first().and_then(drift_of)
        );
        assert!(planned.rows.get(1).is_some_and(|row| row.drift.is_none()));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn missing_account_reports_unchecked(pool: SqlitePool) {
        bank_only_tree(&pool).await;
        let svcs = services(&pool).await;
        let mut rows = clean_rows();
        for row in &mut rows {
            for posting in &mut row.postings {
                "Assets:Nowhere".clone_into(&mut posting.account);
            }
        }

        let (planned, _) = plan_then_run(&svcs, &rows).await;

        assert_eq!(
            planned.balance_checks,
            vec![bank_check(
                "Assets:Nowhere",
                BalanceCheckStatus::Unchecked {
                    reason: UncheckedReason::MissingAccount
                }
            )]
        );
        assert_eq!(drifts(&planned.warnings), Vec::new());
    }

    /// Two spellings of one commodity resolve to one series.
    #[sqlx::test(migrations = "./migrations")]
    async fn case_variant_codes_are_one_series(pool: SqlitePool) {
        bank_only_tree(&pool).await;
        let svcs = services(&pool).await;
        let mut rows = clean_rows();
        if let Some(posting) = rows.first_mut().and_then(|row| row.postings.first_mut()) {
            posting.amount = Some(Amount::new(dec!(-5), CommodityCode::new("aud")));
            posting.balance = Some(Amount::new(dec!(-5), CommodityCode::new("aud")));
        }

        let (planned, _) = plan_then_run(&svcs, &rows).await;

        assert_eq!(
            planned.balance_checks,
            vec![bank_check("Assets:Bank", BalanceCheckStatus::Agreed)]
        );
        assert_eq!(drifts(&planned.warnings), Vec::new());
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn unregistered_balance_commodity_is_unchecked(pool: SqlitePool) {
        bank_only_tree(&pool).await;
        let svcs = services(&pool).await;
        let mut rows = clean_rows();
        for posting in rows.iter_mut().flat_map(|row| &mut row.postings) {
            posting.balance = posting
                .balance
                .take()
                .map(|balance| Amount::new(balance.value(), CommodityCode::new("XYZ")));
        }

        let (planned, _) = plan_then_run(&svcs, &rows).await;

        assert_eq!(
            planned.balance_checks,
            vec![BalanceCheck {
                commodity_code: "XYZ".to_owned(),
                ..bank_check(
                    "Assets:Bank",
                    BalanceCheckStatus::Unchecked {
                        reason: UncheckedReason::UnknownCommodity
                    }
                )
            }]
        );
        assert_eq!(drifts(&planned.warnings), Vec::new());
    }

    /// A series leg whose commodity does not resolve names its skip as the
    /// cause of the drift it leaves.
    #[sqlx::test(migrations = "./migrations")]
    async fn unresolved_series_leg_names_its_skip(pool: SqlitePool) {
        bank_only_tree(&pool).await;
        let svcs = services(&pool).await;
        let mut rows = clean_rows();
        if let Some(posting) = rows.get_mut(1).and_then(|row| row.postings.first_mut()) {
            posting.amount = Some(Amount::new(dec!(-7), CommodityCode::new("XYZ")));
        }

        let (planned, _) = plan_then_run(&svcs, &rows).await;

        let causes: Vec<Option<DriftCause>> = planned
            .warnings
            .iter()
            .filter_map(drift_of)
            .filter_map(|drift| match drift.kind {
                DriftKind::Changed { cause, .. } => Some(cause),
                DriftKind::Opening | DriftKind::Closing => None,
            })
            .collect();
        assert_eq!(
            causes,
            vec![Some(DriftCause::LegSkipped {
                cause: SkipCause::UnresolvedCommodity
            })]
        );
        assert!(planned.rows.get(1).is_some_and(|row| row.drift.is_some()));
    }

    /// One `Assets:Bank` row per `(day of June 2025, amount, balance)`, each
    /// described `D<day>`.
    fn june(rows: &[(i8, i64, i64)]) -> Vec<RawTransaction> {
        rows.iter()
            .map(|&(day, amount, balance)| {
                raw_on(date(2025, 6, day), &format!("D{day}"), amount, balance)
            })
            .collect()
    }

    /// The days 1–3 statement a partial-overlap re-import builds on.
    fn first_file() -> Vec<RawTransaction> {
        june(&[(1, -5, -5), (2, -7, -12), (3, -3, -15)])
    }

    /// A second statement over days 2–5 re-states days 2–3 and agrees.
    #[sqlx::test(migrations = "./migrations")]
    async fn partial_overlap_reimport_agrees(pool: SqlitePool) {
        bank_only_tree(&pool).await;
        let svcs = services(&pool).await;
        run(&svcs, &first_file()).await;
        let second = june(&[(2, -7, -12), (3, -3, -15), (4, -2, -17), (5, -4, -21)]);

        let (planned, _) = plan_then_run(&svcs, &second).await;

        let fates: Vec<Option<LegFate>> = planned
            .rows
            .iter()
            .map(|row| row.legs.first().map(|leg| leg.fate))
            .collect();
        assert_eq!(
            fates,
            vec![
                Some(LegFate::Stored),
                Some(LegFate::Stored),
                Some(LegFate::New),
                Some(LegFate::New),
            ]
        );
        assert_eq!(
            planned.balance_checks,
            vec![BalanceCheck {
                from: date(2025, 6, 2),
                to: date(2025, 6, 5),
                ..bank_check("Assets:Bank", BalanceCheckStatus::Agreed)
            }]
        );
        assert_eq!(drifts(&planned.warnings), Vec::new());
    }

    /// A new day of an overlapping re-import whose balance is off by 10
    /// moves the difference there and closes on it; the opening still agrees.
    #[sqlx::test(migrations = "./migrations")]
    async fn partial_overlap_reimport_names_a_bad_new_day(pool: SqlitePool) {
        bank_only_tree(&pool).await;
        let svcs = services(&pool).await;
        run(&svcs, &first_file()).await;
        let second = june(&[(2, -7, -12), (3, -3, -15), (4, -2, -17), (5, -4, -11)]);

        let (planned, _) = plan_then_run(&svcs, &second).await;

        let last = planned.rows.get(3).expect("the day 5 row");
        assert_eq!(
            drifts(&planned.warnings),
            vec![
                (
                    DriftKind::Changed {
                        before: Decimal::ZERO,
                        since: date(2025, 6, 4),
                        location: Some(last.location.clone()),
                        cause: Some(DriftCause::SourceStep),
                    },
                    Some(dec!(10))
                ),
                (DriftKind::Closing, Some(dec!(10))),
            ]
        );
        assert_eq!(
            last.drift.as_ref(),
            planned.warnings.first().and_then(drift_of)
        );
    }

    /// A statement that omits a movement its later balances include names
    /// the row after the gap and closes on the missing amount.
    #[sqlx::test(migrations = "./migrations")]
    async fn dropped_row_names_the_row_after_the_gap(pool: SqlitePool) {
        bank_only_tree(&pool).await;
        let svcs = services(&pool).await;
        let rows = june(&[(1, -5, -5), (3, -3, -15)]);

        let (planned, _) = plan_then_run(&svcs, &rows).await;

        let after = planned.rows.get(1).expect("the row after the gap");
        assert_eq!(
            drifts(&planned.warnings),
            vec![
                (
                    DriftKind::Changed {
                        before: Decimal::ZERO,
                        since: date(2025, 6, 1),
                        location: Some(after.location.clone()),
                        cause: Some(DriftCause::SourceStep),
                    },
                    Some(dec!(-7))
                ),
                (DriftKind::Closing, Some(dec!(-7))),
            ]
        );
        assert_eq!(
            after.drift.as_ref(),
            planned.warnings.first().and_then(drift_of)
        );
        assert!(planned.rows.first().is_some_and(|row| row.drift.is_none()));
    }

    /// A card statement that prints the amount owed as positive agrees with
    /// a ledger that holds the debt as negative, even for a one-row sync.
    #[sqlx::test(migrations = "./migrations")]
    async fn one_row_card_sync_orients_by_the_ledger(pool: SqlitePool) {
        let card = ensure_path(&pool, "Liabilities:Card").await;
        let svcs = services(&pool).await;
        svcs.transactions
            .create(
                Transaction::builder()
                    .id(TransactionId::new())
                    .date(date(2025, 6, 1))
                    .description("OPENING")
                    .postings(vec![
                        Posting::builder()
                            .id(PostingId::new())
                            .account_id(card)
                            .amount(aud(-100))
                            .build(),
                    ])
                    .reconciliation(Reconciliation::Unreconciled)
                    .created_at(Timestamp::now())
                    .build(),
            )
            .await
            .expect("hand-write the card balance");
        let mut row = raw_on(date(2025, 6, 27), "COFFEE", -20, 120);
        for posting in &mut row.postings {
            "Liabilities:Card".clone_into(&mut posting.account);
        }

        let (planned, _) = plan_then_run(&svcs, &[row]).await;

        assert_eq!(
            planned.balance_checks,
            vec![BalanceCheck {
                to: date(2025, 6, 27),
                ..bank_check("Liabilities:Card", BalanceCheckStatus::Agreed)
            }]
        );
        assert_eq!(drifts(&planned.warnings), Vec::new());
    }

    /// Two newest-first statements concatenated in filename order, with the
    /// sign inverted, orient as one series.
    #[sqlx::test(migrations = "./migrations")]
    async fn concatenated_newest_first_statements_agree(pool: SqlitePool) {
        bank_only_tree(&pool).await;
        let svcs = services(&pool).await;
        let rows = vec![
            raw_on(date(2025, 6, 28), "LUNCH", -7, 12),
            raw_on(date(2025, 6, 27), "COFFEE", -5, 5),
            raw_on(date(2025, 7, 2), "BAKERY", -1, 18),
            raw_on(date(2025, 7, 2), "TEA", -2, 17),
            raw_on(date(2025, 7, 1), "PARKING", -3, 15),
        ];

        let (planned, _) = plan_then_run(&svcs, &rows).await;

        assert_eq!(
            planned.balance_checks,
            vec![BalanceCheck {
                to: date(2025, 7, 2),
                ..bank_check("Assets:Bank", BalanceCheckStatus::Agreed)
            }]
        );
        assert_eq!(drifts(&planned.warnings), Vec::new());
    }

    /// A stored leg the ledger read cannot parse leaves the series unchecked
    /// and the import running.
    #[sqlx::test(migrations = "./migrations")]
    async fn unreadable_ledger_leaves_the_series_unchecked(pool: SqlitePool) {
        bank_only_tree(&pool).await;
        let svcs = services(&pool).await;
        run(&svcs, &[raw_on(date(2025, 6, 1), "OPENING", 50, 50)]).await;
        sqlx::query("UPDATE postings SET amount = 'not a number'")
            .execute(&pool)
            .await
            .expect("corrupt the stored amount");

        let (planned, outcome) = plan_then_run(&svcs, &clean_rows()).await;

        assert_eq!(
            planned.balance_checks,
            vec![bank_check(
                "Assets:Bank",
                BalanceCheckStatus::Unchecked {
                    reason: UncheckedReason::LedgerUnreadable
                }
            )]
        );
        assert_eq!(drifts(&planned.warnings), Vec::new());
        assert_eq!(outcome.new_transactions, 2);
    }

    /// An elided series leg moves by the row's residual.
    #[sqlx::test(migrations = "./migrations")]
    async fn elided_series_leg_takes_the_residual(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let rows: Vec<RawTransaction> = clean_rows()
            .into_iter()
            .zip([5_i64, 7_i64])
            .map(|(row, spent)| {
                let balance = row.postings.first().and_then(|leg| leg.balance.clone());
                RawTransaction {
                    postings: vec![
                        leg("Expenses:Food", Some(spent)),
                        RawPosting::builder()
                            .account("Assets:Bank")
                            .maybe_balance(balance)
                            .build(),
                    ],
                    ..row
                }
            })
            .collect();

        let (planned, _) = plan_then_run(&svcs, &rows).await;

        assert_eq!(
            planned.balance_checks,
            vec![bank_check("Assets:Bank", BalanceCheckStatus::Agreed)]
        );
        assert_eq!(drifts(&planned.warnings), Vec::new());
    }

    /// A stored elided leg reaches the stored ledger through its residual.
    #[sqlx::test(migrations = "./migrations")]
    async fn stored_elided_leg_enters_the_ledger(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let mut earlier = split_raw("GROCERIES");
        earlier.date = date(2025, 6, 1);
        run(&svcs, &[earlier]).await;
        let rows = vec![
            raw_on(date(2025, 6, 27), "COFFEE", -5, -55),
            raw_on(date(2025, 6, 28), "LUNCH", -7, -62),
        ];

        let (planned, _) = plan_then_run(&svcs, &rows).await;

        assert_eq!(
            planned.balance_checks,
            vec![bank_check("Assets:Bank", BalanceCheckStatus::Agreed)]
        );
        assert_eq!(drifts(&planned.warnings), Vec::new());
    }

    /// A leg attached to an earlier run's transaction moves the ledger on the
    /// owner's date, and both sinks report the same drift from it.
    #[sqlx::test(migrations = "./migrations")]
    async fn attached_leg_drift_is_dated_by_its_owner(pool: SqlitePool) {
        let food = add_food(&pool).await;
        let svcs = services(&pool).await;
        let [first, _] = clean_rows().try_into().expect("two rows");
        let document = RawTransaction {
            postings: [vec![leg("Expenses:Food", Some(5))], first.postings.clone()].concat(),
            ..first
        };
        run(&svcs, core::slice::from_ref(&document)).await;
        bank_only_tree(&pool).await;
        let owner: TransactionId = owner_of_posting(&pool, &food)
            .await
            .parse()
            .expect("owning transaction id");
        let stored = svcs
            .transactions
            .find_by_id(&owner)
            .await
            .expect("stored transaction");
        svcs.transactions
            .edit(
                Transaction::builder()
                    .id(owner.clone())
                    .date(date(2025, 6, 20))
                    .description(stored.description())
                    .postings(stored.postings().to_vec())
                    .reconciliation(stored.reconciliation())
                    .created_at(*stored.created_at())
                    .build(),
            )
            .await
            .expect("redate the owner");

        let mut plan_sink = Plan::default();
        let planned = drive(&mut plan_sink, &svcs, core::slice::from_ref(&document)).await;
        let mut commit = Commit {
            transactions: &svcs.transactions,
            sources: &svcs.sources,
            batches: &svcs.batches,
            batch_id: None,
            movement: Movement::default(),
        };
        let committed = drive(&mut commit, &svcs, core::slice::from_ref(&document)).await;

        assert_eq!(planned.counts.attached_postings, 1);
        assert_eq!(committed.counts.attached_postings, 1);
        assert_eq!(planned.counts.warnings, committed.counts.warnings);
        assert_eq!(planned.balance_checks, committed.balance_checks);
        assert_eq!(
            drifts(&planned.counts.warnings),
            vec![
                (DriftKind::Opening, Some(dec!(5))),
                (
                    DriftKind::Changed {
                        before: dec!(5),
                        since: date(2025, 6, 26),
                        location: None,
                        cause: None,
                    },
                    Some(Decimal::ZERO)
                ),
            ]
        );
        for sink in [plan_sink.movement(), commit.movement()] {
            assert_eq!(
                sink.through("Assets:Bank", "AUD", date(2025, 6, 19)),
                Some(Decimal::ZERO)
            );
            assert_eq!(
                sink.through("Assets:Bank", "AUD", date(2025, 6, 20)),
                Some(dec!(-5))
            );
        }
    }

    /// Returns the bucket `path` holds in `planned`, or `None` if the plan never
    /// touched that account.
    fn bucket<'plan>(planned: &'plan ImportPlan, path: &str) -> Option<&'plan Balances> {
        planned
            .account_totals
            .iter()
            .find(|(account, _)| account == path)
            .map(|(_, balances)| balances)
    }

    /// An elided leg is not weightless: the balance engine derives its value
    /// from its siblings, so a plan that left the bucket empty would report an
    /// account as unmoved when the import is about to move it.
    #[sqlx::test(migrations = "./migrations")]
    async fn an_elided_leg_posts_the_rows_residual(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let docs = vec![split_raw("GROCERIES")];

        let planned = plan(&svcs, &docs).await;

        assert_eq!(
            bucket(&planned, "Expenses:Food").and_then(|b| b.get("AUD")),
            Some(dec!(50)),
            "the concrete leg posts what it states"
        );
        assert_eq!(
            bucket(&planned, "Assets:Bank").and_then(|b| b.get("AUD")),
            Some(dec!(-50)),
            "the elided leg absorbs the residual of its siblings"
        );
    }

    /// The figure the report prints must be the movement the user will actually
    /// see, so it is pinned against the balance engine's own reading of the
    /// ledger after the same documents are imported for real.
    #[sqlx::test(migrations = "./migrations")]
    async fn the_planned_total_matches_the_balance_the_run_leaves(pool: SqlitePool) {
        let (bank, food) = two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let docs = vec![split_raw("GROCERIES")];

        let planned = plan(&svcs, &docs).await;
        run(&svcs, &docs).await;

        let engine = crate::BalanceEngine::new(pool.clone());
        for (account, path) in [(&bank, "Assets:Bank"), (&food, "Expenses:Food")] {
            let actual = engine
                .balance_for(account, "AUD")
                .await
                .expect("the balance");
            assert_eq!(
                bucket(&planned, path).and_then(|b| b.get("AUD")),
                Some(actual.value()),
                "the plan's figure for {path} must be the balance the run leaves"
            );
        }
    }

    /// The same guarantee on the attach path, where the elided leg is appended
    /// to a transaction an earlier run created and its residual is fixed by
    /// siblings this run does not write. Deliberately phrased in balances
    /// rather than residuals: it asks only whether the figure the user is shown
    /// is the figure they get.
    #[sqlx::test(migrations = "./migrations")]
    async fn the_planned_total_matches_the_balance_an_attach_leaves(pool: SqlitePool) {
        ensure_path(&pool, "Expenses:Food").await;
        let svcs = services(&pool).await;
        let docs = vec![split_raw("GROCERIES")];
        run(&svcs, &docs).await;
        let bank = ensure_path(&pool, "Assets:Bank").await;

        let planned = plan(&svcs, &docs).await;
        run(&svcs, &docs).await;

        assert_eq!(
            planned.attached_postings, 1,
            "the elided leg must reach the attach path, not the create path"
        );
        let actual = crate::BalanceEngine::new(pool.clone())
            .balance_for(&bank, "AUD")
            .await
            .expect("the balance");
        assert_eq!(
            actual.value(),
            dec!(-50),
            "the appended leg moves the account"
        );
        assert_eq!(
            bucket(&planned, "Assets:Bank").and_then(|b| b.get("AUD")),
            Some(actual.value()),
            "the plan's figure must be the balance the attach leaves"
        );
    }

    /// The other orientation of the attach path, and the one that writes no
    /// posting at all for the account that moves: the elided leg is *already*
    /// stored, and this run appends a sibling to it. Its derived value shifts,
    /// so the account moves without this run booking anything to it.
    ///
    /// This is the workflow the feature exists for — create the missing
    /// account, re-run, watch the rest land — so a report that omitted the
    /// account would omit it exactly when the user is looking for it.
    #[sqlx::test(migrations = "./migrations")]
    async fn the_planned_total_matches_a_shift_in_a_stored_legs_residual(pool: SqlitePool) {
        ensure_path(&pool, "Expenses:Food").await;
        let bank = ensure_path(&pool, "Assets:Bank").await;
        let svcs = services(&pool).await;
        let docs = vec![raw_with(
            "TRIP",
            vec![
                coded_leg("Expenses:Food", dec!(30), "AUD"),
                coded_leg("Expenses:Travel", dec!(20), "AUD"),
                leg("Assets:Bank", None),
            ],
        )];
        run(&svcs, &docs).await;
        let engine = crate::BalanceEngine::new(pool.clone());
        let opening = engine
            .balance_for(&bank, "AUD")
            .await
            .expect("the balance")
            .value();
        assert_eq!(opening, dec!(-30), "the first pass derives -30 for the leg");

        ensure_path(&pool, "Expenses:Travel").await;
        let planned = plan(&svcs, &docs).await;
        run(&svcs, &docs).await;

        let closing = engine
            .balance_for(&bank, "AUD")
            .await
            .expect("the balance")
            .value();
        assert_eq!(
            closing,
            dec!(-50),
            "appending the sibling moves the account"
        );
        let movement = closing.checked_sub(opening).expect("a small difference");
        assert_eq!(
            bucket(&planned, "Assets:Bank").and_then(|held| held.get("AUD")),
            Some(movement),
            "the plan must report the movement, not the whole balance"
        );
    }

    /// The residual is per-commodity, so an elided leg beside siblings in two
    /// commodities absorbs a bucket in each rather than a single scalar.
    #[sqlx::test(migrations = "./migrations")]
    async fn an_elided_legs_residual_is_per_commodity(pool: SqlitePool) {
        ensure_path(&pool, "Assets:Bank").await;
        ensure_path(&pool, "Expenses:Food").await;
        ensure_path(&pool, "Expenses:Travel").await;
        let svcs = services(&pool).await;
        let docs = vec![raw_with(
            "TRIP",
            vec![
                coded_leg("Expenses:Food", dec!(30), "AUD"),
                coded_leg("Expenses:Travel", dec!(20), "USD"),
                leg("Assets:Bank", None),
            ],
        )];

        let planned = plan(&svcs, &docs).await;

        let bank = bucket(&planned, "Assets:Bank").expect("the elided leg's account");
        assert_eq!(bank.get("AUD"), Some(dec!(-30)));
        assert_eq!(bank.get("USD"), Some(dec!(-20)));
    }

    /// An account touched in two commodities holds a bucket for each rather
    /// than collapsing them into one figure.
    #[sqlx::test(migrations = "./migrations")]
    async fn an_account_touched_twice_holds_a_bucket_per_commodity(pool: SqlitePool) {
        ensure_path(&pool, "Assets:Bank").await;
        let svcs = services(&pool).await;
        let docs = vec![
            raw_with("ONE", vec![coded_leg("Assets:Bank", dec!(-5), "AUD")]),
            raw_with("TWO", vec![coded_leg("Assets:Bank", dec!(-7), "USD")]),
        ];

        let planned = plan(&svcs, &docs).await;

        let bank = bucket(&planned, "Assets:Bank").expect("the account posts");
        assert_eq!(bank.get("AUD"), Some(dec!(-5)));
        assert_eq!(bank.get("USD"), Some(dec!(-7)));
    }

    /// An account whose legs cancel out was still touched. It must keep an empty
    /// bucket, so a report can distinguish it from an account the run never
    /// names at all.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_zero_netting_account_keeps_an_empty_bucket(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let docs = vec![raw("IN", 5_i64), raw("OUT", -5_i64)];

        let planned = plan(&svcs, &docs).await;

        assert_eq!(
            bucket(&planned, "Assets:Bank"),
            Some(&Balances::new()),
            "the account is touched, and nets to nothing"
        );
        assert_eq!(
            bucket(&planned, "Expenses:Food"),
            None,
            "an account no leg names holds no bucket at all"
        );
    }

    /// A plan with every count zero and every list empty.
    fn empty_plan() -> ImportPlan {
        ImportPlan {
            new_transactions: 0,
            attached_postings: 0,
            skipped_postings: 0,
            unresolved_account_postings: 0,
            unresolved_commodity_postings: 0,
            other_skipped_postings: 0,
            skipped_rejected: 0,
            unresolved_accounts: Vec::new(),
            unresolved_commodities: Vec::new(),
            would_create_tags: Vec::new(),
            would_create_accounts: Vec::new(),
            declared: Vec::new(),
            account_totals: Vec::new(),
            charged_by_cause: Vec::new(),
            diagnostics: Vec::new(),
            warnings: Vec::new(),
            balance_checks: Vec::new(),
            rows: Vec::new(),
            metadata_fill: None,
            sources: Vec::new(),
        }
    }

    #[test]
    fn a_plan_with_nothing_skipped_is_clean() {
        let plan = ImportPlan {
            new_transactions: 3,
            ..empty_plan()
        };
        assert_eq!(plan.blockers(), []);
        assert!(plan.is_clean());
    }

    #[test]
    fn unresolved_accounts_block() {
        let plan = ImportPlan {
            unresolved_account_postings: 2,
            skipped_postings: 2,
            unresolved_accounts: vec!["Expenses:Food:Cafes".to_owned()],
            charged_by_cause: vec![(SkipCause::UnresolvedAccount, 2)],
            ..empty_plan()
        };
        assert_eq!(
            plan.blockers(),
            vec![Blocker::UnresolvedAccounts(vec![
                "Expenses:Food:Cafes".to_owned()
            ])]
        );
        assert!(!plan.is_clean());
    }

    #[test]
    fn unresolved_commodities_block() {
        let plan = ImportPlan {
            unresolved_commodity_postings: 1,
            skipped_postings: 1,
            unresolved_commodities: vec!["XYZ".to_owned()],
            charged_by_cause: vec![(SkipCause::UnresolvedCommodity, 1)],
            ..empty_plan()
        };
        assert_eq!(
            plan.blockers(),
            vec![Blocker::UnresolvedCommodities(vec!["XYZ".to_owned()])]
        );
    }

    #[test]
    fn other_skips_block_and_exclude_the_two_named_causes() {
        let plan = ImportPlan {
            unresolved_account_postings: 1,
            other_skipped_postings: 3,
            skipped_postings: 4,
            unresolved_accounts: vec!["Assets:Nowhere".to_owned()],
            charged_by_cause: vec![
                (SkipCause::UnresolvedAccount, 1),
                (SkipCause::AmbiguousResidual, 3),
            ],
            ..empty_plan()
        };
        assert_eq!(
            plan.blockers(),
            vec![
                Blocker::UnresolvedAccounts(vec!["Assets:Nowhere".to_owned()]),
                Blocker::OtherSkips(vec![(SkipCause::AmbiguousResidual, 3)]),
            ]
        );
    }

    #[test]
    fn a_failed_source_blocks_ahead_of_every_skip() {
        let plan = ImportPlan {
            new_transactions: 5,
            unresolved_account_postings: 1,
            skipped_postings: 1,
            unresolved_accounts: vec!["Expenses:Food".to_owned()],
            charged_by_cause: vec![(SkipCause::UnresolvedAccount, 1)],
            sources: vec![
                SourceOutcome::parsed("2025-06.csv", 5),
                SourceOutcome::failed("2025-07.csv", "bad date in row 1"),
            ],
            ..empty_plan()
        };
        assert_eq!(
            plan.blockers(),
            vec![
                Blocker::UnreadableFiles(vec![(
                    "2025-07.csv".to_owned(),
                    "bad date in row 1".to_owned()
                )]),
                Blocker::UnresolvedAccounts(vec!["Expenses:Food".to_owned()]),
            ]
        );
    }

    #[test]
    fn sources_that_all_parse_do_not_block() {
        let plan = ImportPlan {
            new_transactions: 5,
            sources: vec![SourceOutcome::parsed("2025-06.csv", 5)],
            ..empty_plan()
        };
        assert!(plan.is_clean());
    }

    #[test]
    fn a_zero_charge_cause_does_not_block() {
        // A malformed tag is noted but costs no posting; it must not gate.
        let plan = ImportPlan {
            charged_by_cause: vec![(SkipCause::MalformedTag, 0)],
            ..empty_plan()
        };
        assert!(plan.is_clean());
    }

    #[test]
    fn warnings_never_block() {
        let plan = ImportPlan {
            new_transactions: 1,
            warnings: vec![Warning::PostingIntoArchivedAccount {
                account_id: AccountId::new(),
                account_path: "Assets:Old".to_owned(),
            }],
            ..empty_plan()
        };
        assert!(plan.is_clean());
    }

    #[test]
    fn blocker_kind_label_and_items_render_each_variant() {
        let unreadable =
            Blocker::UnreadableFiles(vec![("a.csv".to_owned(), "no header".to_owned())]);
        assert_eq!(unreadable.kind(), "unreadable_files");
        assert_eq!(unreadable.label(), "unreadable file");
        assert_eq!(unreadable.items(), vec!["a.csv: no header".to_owned()]);

        let account = Blocker::UnresolvedAccounts(vec!["A:B".to_owned()]);
        assert_eq!(account.kind(), "unresolved_account");
        assert_eq!(account.label(), "unresolved account");
        assert_eq!(account.items(), vec!["A:B".to_owned()]);

        let commodity = Blocker::UnresolvedCommodities(vec!["XYZ".to_owned()]);
        assert_eq!(commodity.kind(), "unresolved_commodity");
        assert_eq!(commodity.label(), "unresolved commodity");
        assert_eq!(commodity.items(), vec!["XYZ".to_owned()]);

        let other = Blocker::OtherSkips(vec![(SkipCause::AmbiguousResidual, 3)]);
        assert_eq!(other.kind(), "other_skips");
        assert_eq!(other.label(), "other skips");
        assert_eq!(other.items(), vec!["ambiguous residual ×3".to_owned()]);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn releasing_a_deleted_transaction_lets_it_return(pool: SqlitePool) {
        let (_bank, food) = two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let document = raw_with(
            "COFFEE",
            vec![
                leg("Expenses:Food", Some(50)),
                leg("Assets:Bank", Some(-50)),
            ],
        );
        run(&svcs, core::slice::from_ref(&document)).await;
        let owner: TransactionId = owner_of_posting(&pool, &food).await.parse().expect("id");
        svcs.transactions
            .delete(&owner, DeleteMode::KeepProvenance)
            .await
            .expect("delete");

        let rejected = svcs.sources.rejected(None).await.expect("list");
        let [
            RejectedRow::Transaction {
                deleted_transaction_id,
                legs,
            },
        ] = rejected.as_slice()
        else {
            panic!("one rejected transaction expected, got {rejected:?}");
        };
        assert_eq!(*deleted_transaction_id, owner);
        assert_eq!(legs.len(), 2);

        let released = svcs
            .sources
            .release(&[ReleaseTarget::Transaction(owner.clone())])
            .await
            .expect("release");
        assert_eq!(released, 2);
        let again = run(&svcs, &[document]).await;
        assert_eq!(again.new_transactions, 1);
        assert_eq!(posting_count(&pool).await, 2);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn releasing_a_deleted_leg_reattaches_it(pool: SqlitePool) {
        let (_bank, food) = two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let document = raw_with(
            "COFFEE",
            vec![
                leg("Expenses:Food", Some(50)),
                leg("Assets:Bank", Some(-50)),
            ],
        );
        run(&svcs, core::slice::from_ref(&document)).await;
        drop_leg_except(&svcs, &pool, &food).await;

        let rejected = svcs.sources.rejected(None).await.expect("list");
        let [RejectedRow::Leg { leg, .. }] = rejected.as_slice() else {
            panic!("one rejected leg expected, got {rejected:?}");
        };
        svcs.sources
            .release(&[ReleaseTarget::Leg(leg.reference.clone())])
            .await
            .expect("release");

        let again = run(&svcs, &[document]).await;
        assert_eq!(again.attached_postings, 1);
        assert_eq!(again.new_transactions, 0);
        assert_eq!(posting_count(&pool).await, 2);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn identical_rows_release_one_at_a_time(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let row = || {
            raw_with(
                "COFFEE",
                vec![
                    leg("Expenses:Food", Some(50)),
                    leg("Assets:Bank", Some(-50)),
                ],
            )
        };
        let document = [row(), row()];
        run(&svcs, &document).await;
        let first: TransactionId = sqlx::query_scalar(
            "SELECT transaction_id FROM transaction_sources WHERE occurrence = 1 LIMIT 1",
        )
        .fetch_one(&pool)
        .await
        .map(|s: String| s.parse().expect("id"))
        .expect("occurrence 1");
        svcs.transactions
            .delete(&first, DeleteMode::KeepProvenance)
            .await
            .expect("delete");

        let skipped = run(&svcs, &document).await;
        assert_eq!(skipped.new_transactions, 0);
        assert_eq!(skipped.skipped_rejected, 2);
        assert_eq!(tx_count(&pool).await, 1);

        svcs.sources
            .release(&[ReleaseTarget::Transaction(first)])
            .await
            .expect("release");
        let back = run(&svcs, &document).await;
        assert_eq!(back.new_transactions, 1);
        assert_eq!(tx_count(&pool).await, 2);
    }

    // MARK: Row fates

    /// `raw` stamped with `location`, so its diagnostics are told apart from
    /// every other row's.
    fn located(mut raw: RawTransaction, location: &str) -> RawTransaction {
        raw.source_location = Some(SourceLocation::builder().display(location).build());
        raw
    }

    /// The run that leaves the ledger each fate needs: `ALREADY` whole,
    /// `ATTACH` and `STILLMISSING` each short a leg, `CONFLICT`'s two legs on
    /// separate transactions, and `LOOKALIKE` whole on an account its later
    /// namesake does not name.
    fn fate_seed() -> Vec<RawTransaction> {
        vec![
            raw_with(
                "ALREADY",
                vec![leg("Expenses:Food", Some(7)), leg("Assets:Bank", Some(-7))],
            ),
            raw_with(
                "ATTACH",
                vec![leg("Expenses:Food", Some(8)), leg("Assets:Gift", Some(-8))],
            ),
            raw_with(
                "STILLMISSING",
                vec![
                    leg("Expenses:Food", Some(11)),
                    leg("Expenses:Nowhere", Some(-11)),
                ],
            ),
            raw_with("CONFLICT", vec![leg("Expenses:Food", Some(9))]),
            raw_with("CONFLICT", vec![leg("Assets:Bank", Some(-9))]),
            raw_with(
                "LOOKALIKE",
                vec![leg("Expenses:Food", Some(6)), leg("Assets:Bank", None)],
            ),
        ]
    }

    /// One document transaction per fate, each at its own location.
    fn fate_documents() -> Vec<RawTransaction> {
        [
            raw_with(
                "CREATE",
                vec![leg("Expenses:Food", Some(5)), leg("Assets:Bank", Some(-5))],
            ),
            raw_with(
                "ALREADY",
                vec![leg("Expenses:Food", Some(7)), leg("Assets:Bank", Some(-7))],
            ),
            raw_with(
                "ATTACH",
                vec![leg("Expenses:Food", Some(8)), leg("Assets:Gift", Some(-8))],
            ),
            raw_with(
                "STILLMISSING",
                vec![
                    leg("Expenses:Food", Some(11)),
                    leg("Expenses:Nowhere", Some(-11)),
                ],
            ),
            raw_with(
                "CONFLICT",
                vec![
                    leg("Expenses:Food", Some(9)),
                    leg("Assets:Bank", Some(-9)),
                    leg("Assets:Cash", Some(1)),
                ],
            ),
            raw_with(
                "LOOKALIKE",
                vec![leg("Expenses:Food", Some(6)), leg("Assets:Cash", None)],
            ),
            raw_with(
                "PARTIAL",
                vec![
                    leg("Assets:Bank", Some(-4)),
                    leg("Expenses:Nowhere", Some(4)),
                ],
            ),
            raw_with(
                "TWOELIDED",
                vec![leg("Assets:Bank", None), leg("Expenses:Food", None)],
            ),
            raw_with("ALLMISSING", vec![leg("Expenses:Nowhere", Some(3))]),
            raw_with("PENDING", vec![leg("Assets:Bank", None)]),
        ]
        .into_iter()
        .enumerate()
        .map(|(row, raw)| located(raw, &format!("fates.csv row {row}")))
        .collect()
    }

    /// Plans [`fate_documents`] over a fresh on-disk ledger that already holds
    /// [`fate_seed`], with `Assets:Gift` created between the two runs.
    async fn planned_fates() -> (tempfile::TempDir, SqlitePool, ImportPlan) {
        let dir = tempfile::tempdir().expect("tempdir");
        let pool = crate::open_db_at(&dir.path().join("db.sqlite"))
            .await
            .expect("open db");
        let (bank, _food) = two_account_tree(&pool).await;
        sibling_of(&pool, &bank, "Cash", AccountType::Asset).await;
        let svcs = services(&pool).await;
        run(&svcs, &fate_seed()).await;
        sibling_of(&pool, &bank, "Gift", AccountType::Asset).await;
        let planned = plan(&svcs, &fate_documents()).await;
        (dir, pool, planned)
    }

    /// The planned row described `description`.
    fn row_named<'plan>(planned: &'plan ImportPlan, description: &str) -> &'plan PlannedRow {
        planned
            .rows
            .iter()
            .find(|row| row.description == description)
            .expect("the row is planned")
    }

    /// Names `fate` for a case table: the variant, and a skip's cause.
    fn fate_label(fate: &RowFate) -> String {
        match fate {
            RowFate::Create => "create".to_owned(),
            RowFate::Attach { .. } => "attach".to_owned(),
            RowFate::AlreadyImported { .. } => "already imported".to_owned(),
            RowFate::Conflict { owners } => format!("conflict ×{}", owners.len()),
            RowFate::Skipped(cause) => format!("skipped: {}", cause.label()),
            RowFate::Rejected { .. } => "rejected".to_owned(),
        }
    }

    /// The ids of the stored transactions described `description`, sorted.
    async fn transaction_ids(pool: &SqlitePool, description: &str) -> Vec<String> {
        sqlx::query_scalar("SELECT id FROM transactions WHERE description = ? ORDER BY id")
            .bind(description)
            .fetch_all(pool)
            .await
            .expect("transaction ids")
    }

    #[rstest]
    #[case::create("CREATE", "create", vec![LegFate::New, LegFate::New])]
    #[case::already_imported("ALREADY", "already imported", vec![LegFate::Stored, LegFate::Stored])]
    #[case::attach("ATTACH", "attach", vec![LegFate::Stored, LegFate::New])]
    #[case::already_imported_short_a_leg(
        "STILLMISSING",
        "already imported",
        vec![LegFate::Stored, LegFate::Skipped(SkipCause::UnresolvedAccount)]
    )]
    #[case::conflict(
        "CONFLICT",
        "conflict ×2",
        vec![LegFate::Stored, LegFate::Stored, LegFate::Skipped(SkipCause::MultiOwnerConflict)]
    )]
    #[case::failed_corroboration(
        "LOOKALIKE",
        "skipped: failed corroboration",
        vec![LegFate::Stored, LegFate::Skipped(SkipCause::FailedCorroboration)]
    )]
    #[case::partial_create(
        "PARTIAL",
        "create",
        vec![LegFate::New, LegFate::Skipped(SkipCause::UnresolvedAccount)]
    )]
    #[case::ambiguous_residual(
        "TWOELIDED",
        "skipped: ambiguous residual",
        vec![LegFate::Skipped(SkipCause::AmbiguousResidual); 2]
    )]
    #[case::every_leg_unresolved(
        "ALLMISSING",
        "skipped: unresolved account",
        vec![LegFate::Skipped(SkipCause::UnresolvedAccount)]
    )]
    #[case::undetermined_residual(
        "PENDING",
        "skipped: undetermined residual",
        vec![LegFate::Skipped(SkipCause::UndeterminedResidual)]
    )]
    #[tokio::test]
    async fn each_row_reports_its_fate_and_its_legs(
        #[case] description: &str,
        #[case] fate: &str,
        #[case] legs: Vec<LegFate>,
    ) {
        let (_dir, _pool, planned) = planned_fates().await;

        let row = row_named(&planned, description);

        assert_eq!(fate_label(&row.fate), fate);
        assert_eq!(
            row.legs.iter().map(|leg| leg.fate).collect::<Vec<_>>(),
            legs
        );
    }

    #[tokio::test]
    async fn fates_follow_the_document_one_row_per_transaction() {
        let (_dir, _pool, planned) = planned_fates().await;
        let documents = fate_documents();

        assert_eq!(
            planned
                .rows
                .iter()
                .map(|row| (row.location.as_str(), row.description.as_str()))
                .collect::<Vec<_>>(),
            documents
                .iter()
                .map(|raw| (location_of(raw), raw.description.as_str()))
                .collect::<Vec<_>>()
        );
        let partial = row_named(&planned, "PARTIAL");
        assert_eq!(partial.date, date(2025, 6, 27));
        assert_eq!(
            partial
                .legs
                .iter()
                .map(|leg| (leg.account.as_str(), leg.amount.clone()))
                .collect::<Vec<_>>(),
            vec![
                (
                    "Assets:Bank",
                    Some(Amount::new(
                        Decimal::from(-4_i64),
                        CommodityCode::new("AUD")
                    ))
                ),
                (
                    "Expenses:Nowhere",
                    Some(Amount::new(Decimal::from(4_i64), CommodityCode::new("AUD")))
                ),
            ],
            "a leg carries the path and amount the document states, resolved or not"
        );
    }

    #[tokio::test]
    async fn fates_name_the_transactions_they_meet() {
        let (_dir, pool, planned) = planned_fates().await;

        let owner = |description: &str| match &row_named(&planned, description).fate {
            RowFate::Attach { owner } | RowFate::AlreadyImported { owner } => owner.to_string(),
            other @ (RowFate::Create
            | RowFate::Conflict { .. }
            | RowFate::Skipped(_)
            | RowFate::Rejected { .. }) => {
                panic!("{description} has no single owner: {other:?}")
            }
        };
        assert_eq!(
            vec![owner("ALREADY")],
            transaction_ids(&pool, "ALREADY").await
        );
        assert_eq!(
            vec![owner("ATTACH")],
            transaction_ids(&pool, "ATTACH").await
        );

        let RowFate::Conflict { owners } = &row_named(&planned, "CONFLICT").fate else {
            panic!("CONFLICT must conflict");
        };
        let mut named: Vec<String> = owners.iter().map(ToString::to_string).collect();
        named.sort();
        assert_eq!(named, transaction_ids(&pool, "CONFLICT").await);
    }

    #[rstest]
    #[case::create("CREATE", vec![])]
    #[case::partial_create("PARTIAL", vec![SkipCause::UnresolvedAccount])]
    #[case::conflict("CONFLICT", vec![SkipCause::MultiOwnerConflict])]
    #[case::failed_corroboration("LOOKALIKE", vec![SkipCause::FailedCorroboration])]
    #[case::ambiguous_residual("TWOELIDED", vec![SkipCause::AmbiguousResidual])]
    #[case::undetermined_residual("PENDING", vec![SkipCause::UndeterminedResidual])]
    #[tokio::test]
    async fn fate_diagnostics_belong_to_the_row_they_were_raised_on(
        #[case] description: &str,
        #[case] causes: Vec<SkipCause>,
    ) {
        let (_dir, _pool, planned) = planned_fates().await;

        let row = row_named(&planned, description);

        assert_eq!(
            row.diagnostics.iter().map(|d| d.cause).collect::<Vec<_>>(),
            causes
        );
        assert!(
            row.diagnostics.iter().all(|d| d.location == row.location),
            "{:?}",
            row.diagnostics
        );
    }

    #[tokio::test]
    async fn fates_agree_with_the_counts() {
        let (_dir, _pool, planned) = planned_fates().await;

        let creates = planned
            .rows
            .iter()
            .filter(|row| row.fate == RowFate::Create)
            .count();
        let attached = planned
            .rows
            .iter()
            .filter(|row| matches!(row.fate, RowFate::Attach { .. }))
            .flat_map(|row| &row.legs)
            .filter(|leg| leg.fate == LegFate::New)
            .count();
        let skipped = planned
            .rows
            .iter()
            .flat_map(|row| &row.legs)
            .filter(|leg| matches!(leg.fate, LegFate::Skipped(_)))
            .count();
        let claimed: usize = planned.rows.iter().map(|row| row.diagnostics.len()).sum();

        assert_eq!(creates, planned.new_transactions);
        assert_eq!(attached, planned.attached_postings);
        assert_eq!(skipped, planned.skipped_postings);
        assert_eq!(claimed, planned.diagnostics.len());
        assert_eq!(planned.unmatched_diagnostics(), Vec::<&Diagnostic>::new());
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_deleted_transaction_plans_as_rejected(pool: SqlitePool) {
        let (_bank, food) = two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        run(&svcs, &[coffee()]).await;
        let owner: TransactionId = owner_of_posting(&pool, &food).await.parse().expect("id");
        svcs.transactions
            .delete(&owner, DeleteMode::KeepProvenance)
            .await
            .expect("delete");

        let planned = plan(&svcs, &[coffee()]).await;

        let row = row_named(&planned, "COFFEE");
        assert_eq!(
            row.fate,
            RowFate::Rejected {
                deleted: owner.clone()
            }
        );
        assert_eq!(
            row.legs.iter().map(|leg| leg.fate).collect::<Vec<_>>(),
            vec![LegFate::Rejected; 2]
        );
        assert!(
            row.legs.iter().all(|leg| leg.tombstone.is_none()),
            "a deleted transaction releases whole, never by leg"
        );

        svcs.sources
            .release(&[ReleaseTarget::Transaction(owner)])
            .await
            .expect("release the reported transaction");
        let again = plan(&svcs, &[coffee()]).await;
        assert_eq!(row_named(&again, "COFFEE").fate, RowFate::Create);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_rejected_row_plans_its_unresolved_leg_as_rejected(pool: SqlitePool) {
        let svcs = services(&pool).await;
        reject_coffee_with_an_unresolved_leg(&svcs, &pool).await;

        let planned = plan(&svcs, &[coffee()]).await;

        let row = row_named(&planned, "COFFEE");
        assert!(
            matches!(row.fate, RowFate::Rejected { .. }),
            "{:?}",
            row.fate
        );
        assert_eq!(
            row.legs.iter().map(|leg| leg.fate).collect::<Vec<_>>(),
            vec![LegFate::Rejected; 2]
        );
        assert_eq!(row.diagnostics, []);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_deleted_leg_plans_as_rejected_beside_its_stored_sibling(pool: SqlitePool) {
        let (_bank, food) = two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        run(&svcs, &[coffee()]).await;
        drop_leg_except(&svcs, &pool, &food).await;

        let planned = plan(&svcs, &[coffee()]).await;

        let row = row_named(&planned, "COFFEE");
        assert!(
            matches!(row.fate, RowFate::AlreadyImported { .. }),
            "{:?}",
            row.fate
        );
        assert_eq!(
            row.legs.iter().map(|leg| leg.fate).collect::<Vec<_>>(),
            vec![LegFate::Stored, LegFate::Rejected]
        );
        let [kept, deleted] = row.legs.as_slice() else {
            panic!("two legs expected");
        };
        assert_eq!(kept.tombstone, None);
        let tombstone = deleted
            .tombstone
            .clone()
            .expect("the deleted leg's tombstone");

        svcs.sources
            .release(&[ReleaseTarget::Leg(tombstone)])
            .await
            .expect("release the reported tombstone");
        let again = plan(&svcs, &[coffee()]).await;
        assert!(
            matches!(row_named(&again, "COFFEE").fate, RowFate::Attach { .. }),
            "{:?}",
            row_named(&again, "COFFEE").fate
        );
    }

    /// A malformed tag named by two rows is diagnosed once, against the first;
    /// a declaration's diagnostic belongs to no row.
    #[sqlx::test(migrations = "./migrations")]
    async fn fate_diagnostics_by_location_attach_once(pool: SqlitePool) {
        two_account_tree(&pool).await;
        let svcs = services(&pool).await;
        let tagged = |description: &str, row: usize| {
            let mut raw = located(
                raw_with(description, vec![leg("Assets:Bank", Some(-3))]),
                &format!("tags.csv row {row}"),
            );
            raw.tags = vec!["person::alpha".to_owned()];
            raw
        };
        let decls = [
            open_decl("Assets:Bank:Checking", date(2019, 4, 1), &[]),
            open_decl("Assets:Bank:Checking", date(2019, 3, 1), &[]),
        ];

        let planned =
            plan_declared(&svcs, &decls, &[tagged("FIRST", 0), tagged("SECOND", 1)]).await;

        let first = row_named(&planned, "FIRST");
        assert_eq!(
            first
                .diagnostics
                .iter()
                .map(|d| d.cause)
                .collect::<Vec<_>>(),
            vec![SkipCause::MalformedTag]
        );
        assert_eq!(row_named(&planned, "SECOND").diagnostics, []);
        assert_eq!(
            planned
                .unmatched_diagnostics()
                .iter()
                .map(|d| d.cause)
                .collect::<Vec<_>>(),
            vec![SkipCause::IgnoredDeclaration]
        );
        assert_eq!(planned.diagnostics.len(), 2, "the plan keeps the full list");
    }
}
