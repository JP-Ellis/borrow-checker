//! Applying a planned round trip to the database as one import batch.
//!
//! Each written transaction is one SQLite transaction: an edit commits with
//! its flag, the sources of its new legs and its edit record; a create with
//! the sources of its legs; a delete with its edit record. A run that stops
//! part-way leaves whole transactions written and its batch open, and every
//! written transaction is reachable from that batch for a discard.

use std::collections::HashMap;
use std::collections::HashSet;

use bc_models::AccountId;
use bc_models::ImportBatchId;
use bc_models::Posting;
use bc_models::PostingId;
use bc_models::Reconciliation;
use bc_models::SourceRef;
use bc_models::SourceRefId;
use bc_models::Transaction;
use bc_models::TransactionId;
use jiff::Timestamp;
use sqlx::SqlitePool;

use super::Action;
use super::ApplyPlan;
use super::PreflightError;
use super::Resolver;
use super::RoundTripService;
use super::Sidecar;
use super::SkipReason;
use super::database_id;
use super::plan;
use super::plan::unchanged_since;
use super::sidecar::VERSION;
use crate::BcError;
use crate::BcResult;
use crate::DeleteMode;
use crate::ImportBatchCounts;
use crate::ImportBatchService;
use crate::ImportOutput;
use crate::SlotHolder;
use crate::SourceService;
use crate::TransactionService;
use crate::import::batch::open_in_tx;
use crate::import::batch::record_edit_in_tx;

/// The importer an apply batch records, and the reference on every source
/// row apply writes. A bank row carries its own reference or none, so its
/// fingerprint never equals an apply leg's.
pub(crate) const APPLY: &str = "bc-apply";

/// What an apply run wrote, skipped and refused.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[expect(
    clippy::module_name_repetitions,
    reason = "the type is re-exported at `roundtrip` where the prefix is needed"
)]
#[non_exhaustive]
pub struct ApplyOutcome {
    /// The batch recording the run; `None` when it wrote nothing.
    pub batch_id: Option<ImportBatchId>,
    /// Transactions edited.
    pub edited: usize,
    /// Transactions created.
    pub created: usize,
    /// Transactions deleted.
    pub deleted: usize,
    /// Transactions left as they are, a create already applied included.
    pub skipped: usize,
    /// Transactions refused, in file order.
    pub refused: Vec<Refusal>,
    /// The plan's warnings, then the advisory warnings each write raised.
    pub warnings: Vec<String>,
}

/// One transaction apply left alone, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Refusal {
    /// The transaction's position among the file's transactions, which is
    /// also its action's position in the plan.
    pub index: usize,
    /// The transaction's handle, when it has one.
    pub handle: Option<String>,
    /// Why.
    pub reason: String,
}

impl Refusal {
    /// Creates a refusal of the file transaction at `index`.
    #[must_use = "constructs a refusal without recording it anywhere"]
    #[inline]
    pub fn new(index: usize, handle: Option<String>, reason: impl Into<String>) -> Self {
        Self {
            index,
            handle,
            reason: reason.into(),
        }
    }
}

/// The review state apply leaves on what it writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Review {
    /// Every edit and create ends `Flagged`.
    Flag,
    /// An edit keeps the stored state. A create is `Unreconciled`.
    Keep,
}

/// Why an apply run stopped, and the batch holding what it had written.
#[derive(Debug, thiserror::Error)]
#[error("{error}{}", taken_back_by(.batch.as_ref()))]
#[non_exhaustive]
pub struct Stopped {
    /// The batch left open with every transaction written before the stop;
    /// `None` when nothing was written.
    pub batch: Option<ImportBatchId>,
    /// Why the run stopped.
    #[source]
    pub error: Box<BcError>,
}

impl Stopped {
    /// Creates the error of a run that stopped.
    ///
    /// # Arguments
    ///
    /// * `batch` - The batch left open, if anything was written.
    /// * `error` - Why the run stopped.
    #[must_use = "constructs the error without returning it"]
    #[inline]
    pub fn new(batch: Option<ImportBatchId>, error: BcError) -> Self {
        Self {
            batch,
            error: Box::new(error),
        }
    }
}

/// How to undo what a stopped run wrote to `batch`; empty without one.
fn taken_back_by(batch: Option<&ImportBatchId>) -> String {
    batch.map_or_else(String::new, |id| {
        format!(
            "; apply stopped part-way, and `borrow-checker import discard {id}` takes back what \
             it wrote"
        )
    })
}

impl RoundTripService {
    /// Checks that `sidecar` belongs to this database.
    ///
    /// # Arguments
    ///
    /// * `sidecar` - The export's sidecar.
    ///
    /// # Returns
    ///
    /// `Ok(())`, or the [`PreflightError`] refusing a sidecar of another
    /// format version or from another database.
    ///
    /// # Errors
    ///
    /// Returns [`BcError`] on database failure.
    #[inline]
    pub async fn check_sidecar(&self, sidecar: &Sidecar) -> BcResult<Result<(), PreflightError>> {
        let mut problems = Vec::new();
        if sidecar.version != VERSION {
            problems.push(format!(
                "sidecar version {} is not supported; this build reads version {VERSION}",
                sidecar.version
            ));
        }
        if sidecar.database_id != database_id(&self.pool).await? {
            problems.push("the sidecar was written from another database".to_owned());
        }
        Ok(if problems.is_empty() {
            Ok(())
        } else {
            Err(PreflightError { problems })
        })
    }

    /// Plans applying `output`, an edited working file, against the stored
    /// state of the transactions `sidecar` exported.
    ///
    /// # Arguments
    ///
    /// * `output` - The parsed working file. Its commodity codes are stored as
    ///   stated, so the caller settles them against the registry first.
    /// * `sidecar` - The export's sidecar.
    ///
    /// # Returns
    ///
    /// The plan, or the [`PreflightError`] refusing the whole file. A sidecar
    /// of another format version or from another database is refused before
    /// the file is read. So is a file that names an account renamed or moved
    /// since export, or a descendant of one: it names accounts by their paths
    /// at export time, and a freed path may now name another account. A new
    /// transaction whose every leg an earlier apply already stored is planned
    /// as a skip, already applied, so a rerun of the same file plans no write;
    /// every other create carries its legs' positions among identical legs of
    /// the file's creates, counted past the slots of the transactions the file
    /// names by handle.
    ///
    /// # Errors
    ///
    /// Returns [`BcError`] on database or data failure.
    #[inline]
    pub async fn plan_file(
        &self,
        output: &ImportOutput,
        sidecar: &Sidecar,
    ) -> BcResult<Result<ApplyPlan, PreflightError>> {
        if let Err(refused) = self.check_sidecar(sidecar).await? {
            return Ok(Err(refused));
        }

        let resolver = Resolver::load(&self.pool).await?;
        let renamed = renamed_since(&self.pool, sidecar).await?;
        let mut current = HashMap::new();
        for entry in &sidecar.entries {
            let id = entry.transaction.id();
            match self.transactions.find_by_id(id).await {
                Ok(stored) => {
                    current.insert(id.clone(), stored);
                }
                Err(BcError::NotFound(_)) => {}
                Err(error) => return Err(error),
            }
        }
        let ids: Vec<&TransactionId> = current.keys().collect();
        let protected = protected_postings(&self.pool, &ids).await?;
        let exported = sidecar.entries.iter().map(|entry| &entry.transaction);
        let mut planned = match plan(output, sidecar, &resolver, &current, &protected) {
            Ok(planned) => planned,
            Err(mut refused) => {
                if let Some(problem) = renamed_problem(&resolver, &renamed, exported) {
                    refused.problems.insert(0, problem);
                }
                return Ok(Err(refused));
            }
        };
        let written = planned.actions.iter().filter_map(|action| match *action {
            Action::Edit { ref edited, .. } | Action::Create { ref edited, .. } => Some(edited),
            Action::Skip { .. } | Action::Delete { .. } | Action::Refuse { .. } => None,
        });
        if let Some(problem) = renamed_problem(&resolver, &renamed, exported.chain(written)) {
            return Ok(Err(PreflightError {
                problems: vec![problem],
            }));
        }
        let sources = SourceService::new(self.pool.clone());
        Slots::load(&sources, &planned.actions)
            .await?
            .settle(&mut planned.actions, sidecar);
        Ok(Ok(planned))
    }

    /// Applies `plan` as one import batch, importer `bc-apply`.
    ///
    /// Actions run in file order. An edit is written only while the stored
    /// transaction still equals its base, reconciliation included. `review`
    /// says which reconciliation it ends with. A create's legs take the
    /// positions the plan gave them while those slots are free. A delete
    /// keeps the transaction's source references as orphans. Each edit and
    /// delete records the transaction's state before and after against the
    /// batch. A transaction found stale, or refused by validation, is
    /// reported and the rest still applies. The batch opens with the first
    /// write, so a run that writes nothing, every write found stale, refused
    /// or already applied included, opens no batch.
    ///
    /// # Arguments
    ///
    /// * `plan` - The plan from [`Self::plan_file`].
    /// * `review` - Whether each edit and create ends flagged for review.
    ///
    /// # Returns
    ///
    /// What the run wrote, skipped and refused.
    ///
    /// # Errors
    ///
    /// Returns [`Stopped`] on database failure. Transactions already written
    /// stay written under the batch it names, which is left open.
    #[inline]
    pub async fn apply(&self, plan: ApplyPlan, review: Review) -> Result<ApplyOutcome, Stopped> {
        let ApplyPlan { actions, warnings } = plan;
        let mut outcome = ApplyOutcome {
            warnings,
            ..ApplyOutcome::default()
        };
        let sources = SourceService::new(self.pool.clone());
        let mut slots = Slots::load(&sources, &actions)
            .await
            .map_err(|error| Stopped::new(None, error))?;
        let mut run = Run {
            service: self,
            review,
            sources: &sources,
            slots: &mut slots,
            outcome: &mut outcome,
            attached: 0,
            batch: None,
            cascaded: HashSet::new(),
        };
        for (index, action) in actions.into_iter().enumerate() {
            if let Err(error) = run.step(index, action).await {
                return Err(Stopped::new(run.batch, error));
            }
        }
        let attached = run.attached;
        let batch = run.batch;

        if let Some(ref id) = batch {
            let closed = ImportBatchService::new(self.pool.clone())
                .close(
                    id,
                    ImportBatchCounts {
                        new_transactions: outcome.created,
                        attached_postings: attached,
                        ..ImportBatchCounts::default()
                    },
                )
                .await;
            if let Err(error) = closed {
                return Err(Stopped::new(batch, error));
            }
        }
        outcome.batch_id = batch;
        Ok(outcome)
    }
}

// MARK: Execution

/// One apply run in progress.
struct Run<'a> {
    /// The service whose pool and transactions the run writes through.
    service: &'a RoundTripService,
    /// The review state each write ends with.
    review: Review,
    /// Attaches the sources of apply's legs.
    sources: &'a SourceService,
    /// The occurrence slots of apply's fingerprints.
    slots: &'a mut Slots,
    /// The tallies so far.
    outcome: &'a mut ApplyOutcome,
    /// Legs added to existing transactions.
    attached: usize,
    /// The run's batch, once a write has committed under it.
    batch: Option<ImportBatchId>,
    /// Reversals the run deleted along with their originals.
    cascaded: HashSet<TransactionId>,
}

/// `tx`, a new transaction of the file, as unreconciled.
fn unreconciled(tx: &Transaction) -> Transaction {
    Transaction::builder()
        .id(tx.id().clone())
        .date(tx.date())
        .description(tx.description())
        .postings(tx.postings().to_vec())
        .reconciliation(Reconciliation::Unreconciled)
        .tag_ids(tx.tag_ids().to_vec())
        .metadata(tx.metadata().clone())
        .created_at(*tx.created_at())
        .build()
}

/// What one written transaction added to the run.
#[derive(Default)]
struct Written {
    /// Legs added to an existing transaction.
    attached: usize,
    /// Advisory warnings the write raised.
    warnings: Vec<crate::Warning>,
    /// The create was found stored at write time, or the delete's target
    /// went with its original earlier in the run, and nothing was written.
    already_applied: bool,
}

impl Run<'_> {
    /// Carries out one action and tallies it.
    ///
    /// # Errors
    ///
    /// Returns [`BcError`] on a failure that is not one transaction's alone,
    /// such as a database failure.
    async fn step(&mut self, index: usize, action: Action) -> BcResult<()> {
        let (handle, label, result) = match action {
            Action::Skip { .. } => {
                self.outcome.skipped = self.outcome.skipped.saturating_add(1);
                return Ok(());
            }
            Action::Refuse { handle, reason } => {
                self.outcome
                    .refused
                    .push(Refusal::new(index, handle, reason));
                return Ok(());
            }
            Action::Edit {
                handle,
                base,
                edited,
            } => {
                let result = self.edit(&base, &edited).await;
                if result.is_ok() {
                    self.outcome.edited = self.outcome.edited.saturating_add(1);
                }
                (Some(handle.clone()), format!("`{handle}`"), result)
            }
            Action::Create {
                edited, positions, ..
            } => {
                let result = match self.review {
                    Review::Flag => self.create(&edited, &positions).await,
                    Review::Keep => self.create(&unreconciled(&edited), &positions).await,
                };
                match result {
                    Ok(Written {
                        already_applied: true,
                        ..
                    }) => self.outcome.skipped = self.outcome.skipped.saturating_add(1),
                    Ok(_) => self.outcome.created = self.outcome.created.saturating_add(1),
                    Err(_) => {}
                }
                let label = format!("new `{}` on {}", edited.description(), edited.date());
                (None, label, result)
            }
            Action::Delete { handle, base } => {
                let result = self.delete(&base).await;
                match result {
                    Ok(Written {
                        already_applied: true,
                        ..
                    }) => self.outcome.skipped = self.outcome.skipped.saturating_add(1),
                    Ok(_) => self.outcome.deleted = self.outcome.deleted.saturating_add(1),
                    Err(_) => {}
                }
                (Some(handle.clone()), format!("`{handle}`"), result)
            }
        };
        match result {
            Ok(written) => {
                self.attached = self.attached.saturating_add(written.attached);
                self.outcome.warnings.extend(
                    written
                        .warnings
                        .iter()
                        .map(|warning| format!("{label}: {warning}")),
                );
            }
            Err(error) => self
                .outcome
                .refused
                .push(Refusal::new(index, handle, refusal(error)?)),
        }
        Ok(())
    }

    /// Replaces `base` with `edited`, flags it if asked to, sources its new
    /// legs and records it with the sources of the legs it removed, in one
    /// database transaction.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Conflict`] when the stored transaction no longer
    /// equals `base`, reconciliation included, and [`BcError::NotFound`] when
    /// it is gone.
    async fn edit(&mut self, base: &Transaction, edited: &Transaction) -> BcResult<Written> {
        let new_legs: Vec<&Posting> = edited
            .postings()
            .iter()
            .filter(|leg| !base.postings().iter().any(|old| old.id() == leg.id()))
            .collect();
        let mut db_tx = self.service.pool.begin_with("BEGIN IMMEDIATE").await?;
        let before = TransactionService::find_in(&mut db_tx, base.id()).await?;
        if !unchanged_since(&before, base) {
            return Err(BcError::Conflict(base.id().to_string()));
        }
        let batch = &self.batch_in(&mut db_tx).await?;
        // A removed leg's references become tombstones; the links let a
        // discard name the leg again when it restores it.
        let removed: Vec<(SourceRefId, PostingId)> = live_links(&mut db_tx, base.id())
            .await?
            .into_iter()
            .filter(|(_, posting)| !edited.postings().iter().any(|leg| leg.id() == posting))
            .collect();
        let warned = self
            .service
            .transactions
            .edit_if_unchanged_in_tx(&mut db_tx, base, edited.clone())
            .await?;
        if self.review == Review::Flag {
            let written = TransactionService::find_in(&mut db_tx, base.id()).await?;
            TransactionService::reconcile_in_tx(&mut db_tx, &written, Reconciliation::Flagged)
                .await?;
        }
        for leg in &new_legs {
            let occurrence = self.slots.claim(edited, leg, None);
            self.sources
                .attach_in_tx(&mut db_tx, &source_ref(batch, edited, leg, occurrence))
                .await?;
        }
        let after = TransactionService::find_in(&mut db_tx, base.id()).await?;
        record_edit_in_tx(
            &mut db_tx,
            batch,
            base.id(),
            &before,
            Some(&after),
            &removed,
        )
        .await?;
        db_tx.commit().await?;
        self.batch = Some(batch.clone());
        Ok(Written {
            attached: new_legs.len(),
            warnings: warned.warnings,
            ..Written::default()
        })
    }

    /// Stores `edited` with a source on every leg, in one database
    /// transaction. Each leg takes its planned position as its occurrence
    /// while that slot is free.
    ///
    /// The plan's verdict is checked again inside the transaction: when every
    /// leg's planned slot is stored by now, as when a plan is applied twice or
    /// another writer applied the same file since planning, nothing is
    /// written and the create reports itself already applied.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::BadData`] when the transaction is unrepresentable.
    async fn create(&mut self, edited: &Transaction, positions: &[u32]) -> BcResult<Written> {
        let mut db_tx = self.service.pool.begin_with("BEGIN IMMEDIATE").await?;
        let mut held = Vec::with_capacity(edited.postings().len());
        for (leg, position) in edited.postings().iter().zip(positions) {
            let (account, fingerprint) = slot_key(edited, leg);
            let found: Option<i64> = sqlx::query_scalar(
                "SELECT 1 FROM transaction_sources \
                 WHERE account_id = ? AND fingerprint = ? AND occurrence = ?",
            )
            .bind(account)
            .bind(fingerprint)
            .bind(i64::from(*position))
            .fetch_optional(&mut *db_tx)
            .await?;
            held.push(found.is_some());
        }
        if held.len() == edited.postings().len() && stored_whole(&held) {
            return Ok(Written {
                already_applied: true,
                ..Written::default()
            });
        }
        let batch = &self.batch_in(&mut db_tx).await?;
        let warned = self
            .service
            .transactions
            .create_in_tx(&mut db_tx, edited.clone())
            .await?;
        for (index, leg) in edited.postings().iter().enumerate() {
            let occurrence = self.slots.claim(edited, leg, positions.get(index).copied());
            self.sources
                .attach_in_tx(&mut db_tx, &source_ref(batch, edited, leg, occurrence))
                .await?;
        }
        db_tx.commit().await?;
        self.batch = Some(batch.clone());
        Ok(Written {
            warnings: warned.warnings,
            ..Written::default()
        })
    }

    /// Deletes the stored transaction and its reversals, keeping their
    /// provenance, and records each with the posting each of its sources
    /// named, in one database transaction. A reversal the run already
    /// deleted with its original is left as it is.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Conflict`] when the stored transaction no longer
    /// equals `base`, and [`BcError::NotFound`] when it is gone.
    async fn delete(&mut self, base: &Transaction) -> BcResult<Written> {
        if self.cascaded.contains(base.id()) {
            return Ok(Written {
                already_applied: true,
                ..Written::default()
            });
        }
        let mut db_tx = self.service.pool.begin_with("BEGIN IMMEDIATE").await?;
        let before = TransactionService::find_in(&mut db_tx, base.id()).await?;
        if !unchanged_since(&before, base) {
            return Err(BcError::Conflict(base.id().to_string()));
        }
        let batch = self.batch_in(&mut db_tx).await?;
        let links = live_links(&mut db_tx, base.id()).await?;
        // The delete takes the reversals with it; each is recorded too, so a
        // discard restores it alongside its original.
        let mut reversals = Vec::new();
        for reversal in TransactionService::reversals_in(&mut db_tx, base.id()).await? {
            let reversal_links = live_links(&mut db_tx, reversal.id()).await?;
            reversals.push((reversal, reversal_links));
        }
        TransactionService::delete_in_tx(&mut db_tx, &before, DeleteMode::KeepProvenance).await?;
        record_edit_in_tx(&mut db_tx, &batch, base.id(), &before, None, &links).await?;
        for (reversal, reversal_links) in &reversals {
            record_edit_in_tx(
                &mut db_tx,
                &batch,
                reversal.id(),
                reversal,
                None,
                reversal_links,
            )
            .await?;
        }
        db_tx.commit().await?;
        self.batch = Some(batch);
        self.cascaded.extend(
            reversals
                .into_iter()
                .map(|(reversal, _)| reversal.id().clone()),
        );
        Ok(Written::default())
    }

    /// The run's batch, opened inside `db_tx` when no write has committed
    /// yet. A write that rolls back takes the new batch with it, and the
    /// next write opens one again.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Database`] on insert failure.
    async fn batch_in(
        &self,
        db_tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    ) -> BcResult<ImportBatchId> {
        match self.batch {
            Some(ref id) => Ok(id.clone()),
            None => open_in_tx(db_tx, None, APPLY).await,
        }
    }
}

/// Each source reference on `id` that names a posting, with that posting.
///
/// # Errors
///
/// Returns [`BcError::Database`] on query failure and [`BcError::BadData`] if
/// a stored ID will not parse.
async fn live_links(
    db_tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    id: &TransactionId,
) -> BcResult<Vec<(SourceRefId, PostingId)>> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT id, posting_id FROM transaction_sources \
         WHERE transaction_id = ? AND posting_id IS NOT NULL ORDER BY id",
    )
    .bind(id.to_string())
    .fetch_all(&mut **db_tx)
    .await?;
    rows.into_iter()
        .map(|(source, posting)| {
            Ok((
                source
                    .parse::<SourceRefId>()
                    .map_err(|e| BcError::BadData(e.to_string()))?,
                posting
                    .parse::<PostingId>()
                    .map_err(|e| BcError::BadData(e.to_string()))?,
            ))
        })
        .collect()
}

/// The reason a failed write refuses its transaction, or the error itself
/// when the failure is not that transaction's alone. A refused write was
/// rolled back whole.
///
/// # Errors
///
/// Returns `error` unless it is a stale base, a missing transaction or a
/// validation failure.
fn refusal(error: BcError) -> BcResult<String> {
    match error {
        BcError::Conflict(_) => Ok("changed since export".to_owned()),
        BcError::NotFound(_) => Ok("deleted since export".to_owned()),
        BcError::BadData(reason) | BcError::InvalidInput(reason) => Ok(reason),
        other @ (BcError::DatabaseInUse(_)
        | BcError::AlreadyArchived(_)
        | BcError::AlreadyClosed(_)
        | BcError::NotClosed(_)
        | BcError::NotArchived(_)
        | BcError::AccountConflict(_)
        | BcError::TagInUse(_)
        | BcError::MarkerConflict { .. }
        | BcError::CommodityInUse(_)
        | BcError::EmptyCommodityCode
        | BcError::NotMerged(_)
        | BcError::Query(_)
        | BcError::Io(_)
        | BcError::Database(_)
        | BcError::Serialisation(_)
        | BcError::Migration(_)
        | BcError::DiscardBlocked { .. }
        | BcError::InvalidAccountType { .. }
        | BcError::NotMergeable { .. }
        | BcError::NotUnmergeable { .. }) => Err(other),
    }
}

/// The source row apply writes for `leg` of `tx`.
fn source_ref(
    batch: &ImportBatchId,
    tx: &Transaction,
    leg: &Posting,
    occurrence: u32,
) -> SourceRef {
    SourceRef::builder()
        .id(SourceRefId::new())
        .transaction_id(tx.id().clone())
        .posting_id(Some(leg.id().clone()))
        .account_id(leg.account_id().clone())
        .date(tx.date())
        .narration(tx.description())
        .amount(leg.amount().cloned())
        .reference(Some(APPLY.to_owned()))
        .occurrence(occurrence)
        .import_batch_id(Some(batch.clone()))
        .owns_posting(true)
        .created_at(Timestamp::now())
        .build()
}

// MARK: Slots

/// A source row's dedup scope: account and fingerprint.
type SlotKey = (String, String);

/// Whether a create whose legs' planned slots are `held` was already
/// applied: it has legs and every one is stored. Planning and the write-time
/// check both decide through this.
fn stored_whole(held: &[bool]) -> bool {
    !held.is_empty() && held.iter().all(|&stored| stored)
}

/// The scope apply's source row for `leg` of `tx` occupies.
fn slot_key(tx: &Transaction, leg: &Posting) -> SlotKey {
    (
        leg.account_id().to_string(),
        SourceRef::compute_fingerprint(tx.date(), tx.description(), leg.amount(), Some(APPLY)),
    )
}

/// The occurrence slots of apply's fingerprints.
///
/// A create's legs take their position among identical legs of the file's
/// creates, counted over the slots no transaction the file names by handle
/// holds, as an import's rows do, and are written at that position while it
/// is free, so a rerun finds each one at the slot it took the first time.
/// A slot held by a handled transaction is that transaction's, whatever the
/// file now says of it, so it never stands for a create. Any other row, or a
/// leg whose position is taken, takes the slot after every one held or
/// planned. [`Slots::settle`] is the one place that decides whether an
/// earlier apply already stored a create.
struct Slots {
    /// Occurrences stored before the run, by scope, with the transaction
    /// each belongs to, a deleted one included.
    stored: HashMap<SlotKey, Vec<(u32, TransactionId)>>,
    /// Occurrences held now, by scope: those stored and those the run claimed.
    held: HashMap<SlotKey, HashSet<u32>>,
    /// Occurrences the plan's creates are to take, by scope. A row with no
    /// planned position steps past them, so it never takes a later create's
    /// slot and makes that create look applied.
    planned: HashMap<SlotKey, HashSet<u32>>,
}

impl Slots {
    /// Loads the stored slots on every account the plan writes a leg to, and
    /// the positions its creates carry.
    ///
    /// # Errors
    ///
    /// Returns [`BcError`] on query failure.
    async fn load(sources: &SourceService, actions: &[Action]) -> BcResult<Self> {
        let mut accounts: Vec<AccountId> = actions
            .iter()
            .filter_map(|action| match *action {
                Action::Edit { ref edited, .. } | Action::Create { ref edited, .. } => {
                    Some(edited.postings().iter().map(|leg| leg.account_id().clone()))
                }
                Action::Skip { .. } | Action::Delete { .. } | Action::Refuse { .. } => None,
            })
            .flatten()
            .collect();
        accounts.sort_by_key(ToString::to_string);
        accounts.dedup();
        let existing = sources.existing_legs(&accounts).await?;
        let stored: HashMap<SlotKey, Vec<(u32, TransactionId)>> = existing
            .into_iter()
            .map(|(key, rows)| {
                let owned = rows
                    .into_iter()
                    .map(|leg| {
                        let (SlotHolder::Live(id)
                        | SlotHolder::Tombstone(id)
                        | SlotHolder::Rejected(id)) = leg.holder;
                        (leg.occurrence, id)
                    })
                    .collect();
                (key, owned)
            })
            .collect();
        let held = stored
            .iter()
            .map(|(key, rows)| (key.clone(), rows.iter().map(|&(at, _)| at).collect()))
            .collect();
        let mut planned: HashMap<SlotKey, HashSet<u32>> = HashMap::new();
        for action in actions {
            if let Action::Create {
                ref edited,
                ref positions,
                ..
            } = *action
            {
                for (leg, &position) in edited.postings().iter().zip(positions) {
                    planned
                        .entry(slot_key(edited, leg))
                        .or_default()
                        .insert(position);
                }
            }
        }
        Ok(Self {
            stored,
            held,
            planned,
        })
    }

    /// Gives each create in `actions` its legs' positions among identical
    /// legs of the file's creates, in file order, and turns a create whose
    /// every leg an earlier apply stored at those positions into a skip.
    ///
    /// Positions count over the slots that no transaction `sidecar` lists
    /// under a handle in `actions` holds. A create stays handle-less across
    /// a rerun of its file and so keeps its position; a transaction the file
    /// names, as one an earlier apply created and a re-export since gave a
    /// handle, keeps its slots out of the count.
    fn settle(&self, actions: &mut [Action], sidecar: &Sidecar) {
        let named: HashSet<&TransactionId> = actions
            .iter()
            .filter_map(|action| match *action {
                Action::Skip {
                    handle: Some(ref handle),
                    ..
                }
                | Action::Refuse {
                    handle: Some(ref handle),
                    ..
                }
                | Action::Edit { ref handle, .. }
                | Action::Delete { ref handle, .. } => sidecar.entry(handle),
                Action::Skip { handle: None, .. }
                | Action::Refuse { handle: None, .. }
                | Action::Create { .. } => None,
            })
            .map(|entry| entry.transaction.id())
            .collect();
        let claimed: HashMap<&SlotKey, HashSet<u32>> = self
            .stored
            .iter()
            .map(|(key, legs)| {
                let theirs = legs
                    .iter()
                    .filter(|&(_, id)| named.contains(id))
                    .map(|&(at, _)| at)
                    .collect();
                (key, theirs)
            })
            .collect();
        let mut next: HashMap<SlotKey, u32> = HashMap::new();
        for action in actions.iter_mut() {
            let Action::Create {
                ref edited,
                ref mut positions,
                ..
            } = *action
            else {
                continue;
            };
            let mut held = Vec::with_capacity(edited.postings().len());
            let mut at = Vec::with_capacity(edited.postings().len());
            for leg in edited.postings() {
                let key = slot_key(edited, leg);
                let taken = claimed.get(&key);
                let cursor = next.entry(key.clone()).or_insert(0);
                let mut position = *cursor;
                while taken.is_some_and(|slots| slots.contains(&position)) {
                    position = position.saturating_add(1);
                }
                *cursor = position.saturating_add(1);
                held.push(
                    self.stored
                        .get(&key)
                        .is_some_and(|legs| legs.iter().any(|&(slot, _)| slot == position)),
                );
                at.push(position);
            }
            if stored_whole(&held) {
                *action = Action::Skip {
                    handle: None,
                    reason: SkipReason::AlreadyApplied,
                };
            } else {
                *positions = at;
            }
        }
    }

    /// Claims an occurrence for `leg` of `tx`: `preferred` when it is free,
    /// otherwise the slot after every one held or planned.
    fn claim(&mut self, tx: &Transaction, leg: &Posting, preferred: Option<u32>) -> u32 {
        let key = slot_key(tx, leg);
        let planned = self.planned.get(&key);
        let held = self.held.entry(key).or_default();
        let at = match preferred {
            Some(position) if !held.contains(&position) => position,
            Some(_) | None => held
                .iter()
                .chain(planned.into_iter().flatten())
                .max()
                .map_or(0, |&last| last.saturating_add(1)),
        };
        held.insert(at);
        at
    }
}

// MARK: Loading

/// Every posting of `ids` that carries a live source reference other than
/// apply's own.
///
/// Apply's legs are drafts whose source rows exist only to dedupe a rerun,
/// so a later apply may re-categorise or remove them. A posting with any
/// other live source stays protected.
///
/// # Errors
///
/// Returns [`BcError`] on query failure or an unparsable stored ID.
async fn protected_postings(
    pool: &SqlitePool,
    ids: &[&TransactionId],
) -> BcResult<HashSet<PostingId>> {
    let ids_json = serde_json::to_string(&ids.iter().map(ToString::to_string).collect::<Vec<_>>())?;
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT posting_id FROM transaction_sources \
         WHERE posting_id IS NOT NULL \
           AND reference IS NOT ? \
           AND transaction_id IN (SELECT value FROM json_each(?))",
    )
    .bind(APPLY)
    .bind(ids_json)
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|raw| {
            raw.parse::<PostingId>()
                .map_err(|e| BcError::BadData(e.to_string()))
        })
        .collect()
}

/// The refusal for a file whose accounts a rename or move has re-pathed.
///
/// An account is re-pathed when it, or one of its ancestors, is in
/// `renamed`: renaming an ancestor changes a descendant's path without an
/// event of the descendant's own. Paths are compared as they stand now.
///
/// # Arguments
///
/// * `resolver` - The ledger's accounts as they stand now.
/// * `renamed` - The accounts renamed or moved since export.
/// * `stated` - The transactions whose legs the file names: the exported
///   ones and the ones the plan would write.
///
/// # Returns
///
/// The problem naming each renamed or moved account, by current path, whose
/// subtree holds an account a leg of `stated` posts to; `None` when there is
/// none.
fn renamed_problem<'t>(
    resolver: &Resolver,
    renamed: &HashSet<AccountId>,
    stated: impl Iterator<Item = &'t Transaction>,
) -> Option<String> {
    if renamed.is_empty() {
        return None;
    }
    let accounts: HashSet<&AccountId> = stated
        .flat_map(|tx| tx.postings().iter().map(Posting::account_id))
        .collect();
    let mut names: Vec<String> = renamed
        .iter()
        .filter(|&id| {
            accounts
                .iter()
                .any(|account| resolver.is_within(account, id))
        })
        .map(|id| {
            resolver
                .account_path(id)
                .map_or_else(|| id.to_string(), str::to_owned)
        })
        .collect();
    if names.is_empty() {
        return None;
    }
    names.sort();
    Some(format!(
        "accounts were renamed or moved since this file was exported ({}); export again",
        names.join(", ")
    ))
}

/// The accounts renamed or moved since `sidecar`'s export, each once.
///
/// An event counts when its `seq` is above the sidecar's watermark, or its
/// `created_at` is after `exported_at`. The `seq` test catches a rename that
/// was stamped before the export but committed after its reads. The time
/// test catches a rename made after a restore to an older backup, whose
/// `seq` values start again below the watermark. Times are compared as
/// [`Timestamp`]s, since RFC 3339 text with varying fractional digits does
/// not sort as time does.
///
/// # Errors
///
/// Returns [`BcError`] on query failure, and [`BcError::BadData`] on an
/// unparsable stored ID or event time.
async fn renamed_since(pool: &SqlitePool, sidecar: &Sidecar) -> BcResult<HashSet<AccountId>> {
    let rows: Vec<(String, i64, String)> = sqlx::query_as(
        "SELECT aggregate_id, seq, created_at FROM events \
         WHERE kind IN ('AccountRenamed', 'AccountMoved')",
    )
    .fetch_all(pool)
    .await?;
    let mut renamed = HashSet::new();
    for (id, seq, created_at) in rows {
        let at: Timestamp = created_at
            .parse()
            .map_err(|e: jiff::Error| BcError::BadData(e.to_string()))?;
        if seq > sidecar.event_watermark || at > sidecar.exported_at {
            renamed.insert(
                id.parse::<AccountId>()
                    .map_err(|e| BcError::BadData(e.to_string()))?,
            );
        }
    }
    Ok(renamed)
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_models::AccountId;
    use bc_models::Amount;
    use bc_models::LedgerId;
    use bc_models::Posting;
    use bc_models::PostingId;
    use bc_models::Reconciliation;
    use bc_models::Transaction;
    use bc_models::TransactionId;
    use jiff::SignedDuration;
    use jiff::Timestamp;
    use jiff::civil::Date;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;
    use serde_json::Value;
    use sqlx::SqlitePool;

    use super::*;
    use crate::AccountPatch;
    use crate::AccountPath;
    use crate::AccountService;
    use crate::CommodityService;
    use crate::Directive;
    use crate::ImportBatchService;
    use crate::NativeTransaction;
    use crate::PathSpec;
    use crate::RawPosting;
    use crate::RawTransaction;
    use crate::SourceService;
    use crate::TagService;
    use crate::TransactionService;
    use crate::execute_import;
    use crate::export::Level;
    use crate::search::TransactionQuery;

    // MARK: Fixtures

    /// The accounts every test books against.
    struct Ledger {
        bank: AccountId,
        food: AccountId,
        fees: AccountId,
    }

    async fn account(pool: &SqlitePool, path: &str) -> AccountId {
        AccountService::new(pool.clone())
            .create_path(
                &PathSpec::builder()
                    .path(AccountPath::parse(path).expect("path"))
                    .build(),
            )
            .await
            .expect("account")
    }

    async fn ledger(pool: &SqlitePool) -> Ledger {
        CommodityService::new(pool.clone())
            .seed_defaults()
            .await
            .expect("seed commodities");
        Ledger {
            bank: account(pool, "Assets:Bank").await,
            food: account(pool, "Expenses:Food").await,
            fees: account(pool, "Expenses:Fees").await,
        }
    }

    fn day() -> Date {
        date(2026, 3, 4)
    }

    fn aud(value: Decimal) -> Amount {
        Amount::new(value, "AUD")
    }

    fn leg(account: &AccountId, value: Decimal) -> Posting {
        Posting::builder()
            .id(PostingId::new())
            .account_id(account.clone())
            .amount(aud(value))
            .build()
    }

    /// Stores a 50 grocery purchase from the bank.
    async fn purchase(pool: &SqlitePool, l: &Ledger) -> TransactionId {
        purchase_as(pool, l, TransactionId::new(), day()).await
    }

    /// Stores a [`purchase`] under `id` on `on`.
    async fn purchase_as(
        pool: &SqlitePool,
        l: &Ledger,
        id: TransactionId,
        on: Date,
    ) -> TransactionId {
        let tx = Transaction::builder()
            .id(id)
            .date(on)
            .description("Woolworths")
            .postings(vec![leg(&l.bank, dec!(-50.00)), leg(&l.food, dec!(50.00))])
            .reconciliation(Reconciliation::Unreconciled)
            .created_at(Timestamp::now())
            .build();
        TransactionService::new(pool.clone())
            .create(tx)
            .await
            .expect("create")
            .value
    }

    async fn sidecar(pool: &SqlitePool) -> Sidecar {
        RoundTripService::new(pool.clone())
            .export(&TransactionQuery::default(), Level::Working)
            .await
            .expect("export")
            .sidecar
            .expect("a working export has a sidecar")
    }

    fn handle(sidecar: &Sidecar, id: &TransactionId) -> String {
        sidecar
            .entries
            .iter()
            .find(|entry| entry.transaction.id() == id)
            .map(|entry| entry.handle.clone())
            .expect("exported")
    }

    /// A file transaction on [`day`].
    fn raw(handle: Option<&str>, description: &str, legs: &[(&str, Decimal)]) -> RawTransaction {
        RawTransaction::builder()
            .date(day())
            .description(description)
            .postings(
                legs.iter()
                    .map(|&(account, value)| {
                        RawPosting::builder()
                            .account(account)
                            .amount(aud(value))
                            .build()
                    })
                    .collect(),
            )
            .native(
                NativeTransaction::builder()
                    .maybe_handle(handle.map(str::to_owned))
                    .build(),
            )
            .build()
    }

    fn output(raws: Vec<RawTransaction>) -> ImportOutput {
        ImportOutput::from(
            raws.into_iter()
                .map(Directive::Transaction)
                .collect::<Vec<_>>(),
        )
    }

    async fn run(pool: &SqlitePool, raws: Vec<RawTransaction>, sidecar: &Sidecar) -> ApplyOutcome {
        let svc = RoundTripService::new(pool.clone());
        let plan = svc
            .plan_file(&output(raws), sidecar)
            .await
            .expect("plans")
            .expect("passes pre-flight");
        svc.apply(plan, Review::Flag).await.expect("applies")
    }

    async fn find(pool: &SqlitePool, id: &TransactionId) -> Transaction {
        TransactionService::new(pool.clone())
            .find_by_id(id)
            .await
            .expect("stored")
    }

    async fn count(pool: &SqlitePool, table: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM {table}")))
            .fetch_one(pool)
            .await
            .expect("count")
    }

    /// A `transaction_sources` row: posting, reference, batch, owns, occurrence.
    type SourceRow = (Option<String>, Option<String>, Option<String>, i64, i64);

    async fn sources_of(pool: &SqlitePool, id: &TransactionId) -> Vec<SourceRow> {
        sqlx::query_as(
            "SELECT posting_id, reference, import_batch_id, owns_posting, occurrence \
             FROM transaction_sources WHERE transaction_id = ? ORDER BY posting_id",
        )
        .bind(id.to_string())
        .fetch_all(pool)
        .await
        .expect("sources")
    }

    /// An `import_batch_edits` row: before, after and links, as JSON.
    async fn edit_record(
        pool: &SqlitePool,
        batch: &ImportBatchId,
        id: &TransactionId,
    ) -> (Value, Option<Value>, Value) {
        let (before, after, links): (String, Option<String>, String) = sqlx::query_as(
            "SELECT before, after, source_links FROM import_batch_edits \
             WHERE import_batch_id = ? AND transaction_id = ?",
        )
        .bind(batch.to_string())
        .bind(id.to_string())
        .fetch_one(pool)
        .await
        .expect("edit recorded");
        let parse = |text: &str| serde_json::from_str::<Value>(text).expect("json");
        (parse(&before), after.as_deref().map(parse), parse(&links))
    }

    fn json(tx: &Transaction) -> Value {
        serde_json::to_value(tx).expect("encode")
    }

    fn posting_ids(tx: &Transaction) -> Vec<PostingId> {
        tx.postings().iter().map(|p| p.id().clone()).collect()
    }

    /// The edit every edit test makes: food down to 45, a 5 fee added.
    fn split_fee(handle: &str) -> RawTransaction {
        raw(
            Some(handle),
            "Woolworths",
            &[
                ("Assets:Bank", dec!(-50.00)),
                ("Expenses:Food", dec!(45.00)),
                ("Expenses:Fees", dec!(5.00)),
            ],
        )
    }

    fn coles() -> RawTransaction {
        raw(
            None,
            "Coles",
            &[
                ("Assets:Bank", dec!(-12.00)),
                ("Expenses:Food", dec!(12.00)),
            ],
        )
    }

    /// Imports a 50 grocery purchase as a bank statement would, with a
    /// source on each leg, and returns it.
    async fn import_woolworths(pool: &SqlitePool) -> Transaction {
        let statement_row = RawTransaction::builder()
            .date(day())
            .description("Woolworths")
            .postings(vec![
                RawPosting::builder()
                    .account("Assets:Bank")
                    .amount(aud(dec!(-50.00)))
                    .build(),
                RawPosting::builder()
                    .account("Expenses:Food")
                    .amount(aud(dec!(50.00)))
                    .build(),
            ])
            .build();
        execute_import(
            &TransactionService::new(pool.clone()),
            &SourceService::new(pool.clone()),
            &AccountService::new(pool.clone()),
            &CommodityService::new(pool.clone()),
            &TagService::new(pool.clone()),
            &ImportBatchService::new(pool.clone()),
            None,
            "csv",
            &[],
            &[statement_row],
            false,
        )
        .await
        .expect("import");
        let all = TransactionService::new(pool.clone())
            .list()
            .await
            .expect("list");
        all.first().cloned().expect("imported")
    }

    // MARK: Edit

    #[sqlx::test(migrations = "./migrations")]
    async fn apply_edits_flags_and_records_before_after(pool: SqlitePool) {
        let l = ledger(&pool).await;
        let id = purchase(&pool, &l).await;
        let original = find(&pool, &id).await;
        let sidecar = sidecar(&pool).await;

        let outcome = run(&pool, vec![split_fee(&handle(&sidecar, &id))], &sidecar).await;

        assert_eq!(outcome.edited, 1);
        assert_eq!(outcome.refused, vec![]);
        let batch = outcome.batch_id.clone().expect("a batch");
        let stored = find(&pool, &id).await;
        assert_eq!(stored.reconciliation(), Reconciliation::Flagged);
        let ids = posting_ids(&stored);
        assert_eq!(ids.get(..2), Some(posting_ids(&original).as_slice()));
        let fee = stored.postings().get(2).expect("fee leg");
        assert_eq!(fee.account_id(), &l.fees);

        let (before, after, links) = edit_record(&pool, &batch, &id).await;
        assert_eq!(before, json(&original));
        assert_eq!(after, Some(json(&stored)));
        assert_eq!(links, serde_json::json!([]));

        assert_eq!(
            sources_of(&pool, &id).await,
            vec![(
                Some(fee.id().to_string()),
                Some("bc-apply".to_owned()),
                Some(batch.to_string()),
                1,
                0,
            )]
        );
        let closed = ImportBatchService::new(pool.clone())
            .find_by_id(&batch)
            .await
            .expect("batch");
        assert_eq!(closed.importer, "bc-apply");
        let counts = closed.counts.expect("closed");
        assert_eq!(counts.new_transactions, 0);
        assert_eq!(counts.attached_postings, 1);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_run_that_does_not_flag_keeps_the_state_and_a_rerun_writes_nothing(pool: SqlitePool) {
        let l = ledger(&pool).await;
        let id = purchase(&pool, &l).await;
        let transactions = TransactionService::new(pool.clone());
        transactions
            .reconcile(&id, Reconciliation::Reconciled)
            .await
            .expect("reconciles");
        let sidecar = sidecar(&pool).await;
        let svc = RoundTripService::new(pool.clone());
        let mut runs = Vec::new();
        let mut stored = Vec::new();
        for _ in 0..2_u8 {
            let file = output(vec![split_fee(&handle(&sidecar, &id)), coles()]);
            let plan = svc
                .plan_file(&file, &sidecar)
                .await
                .expect("plans")
                .expect("passes pre-flight");
            let outcome = svc.apply(plan, Review::Keep).await.expect("applies");
            runs.push((outcome.edited, outcome.created, outcome.skipped));
            stored.push(
                serde_json::to_value(transactions.list().await.expect("list")).expect("encode"),
            );
        }

        assert_eq!(runs, [(1, 1, 0), (0, 0, 2)]);
        assert_eq!(stored.first(), stored.last());
        let all = transactions.list().await.expect("list");
        let state = |description: &str| {
            all.iter()
                .find(|tx| tx.description() == description)
                .map(Transaction::reconciliation)
        };
        assert_eq!(state("Woolworths"), Some(Reconciliation::Reconciled));
        assert_eq!(state("Coles"), Some(Reconciliation::Unreconciled));
    }

    // MARK: Create

    #[sqlx::test(migrations = "./migrations")]
    async fn apply_creates_with_bc_apply_sources(pool: SqlitePool) {
        ledger(&pool).await;
        let sidecar = sidecar(&pool).await;

        let outcome = run(&pool, vec![coles()], &sidecar).await;

        assert_eq!(outcome.created, 1);
        let batch = outcome.batch_id.clone().expect("a batch");
        let all = TransactionService::new(pool.clone())
            .list()
            .await
            .expect("list");
        let [created] = all.as_slice() else {
            panic!("one transaction: {all:#?}");
        };
        assert_eq!(created.description(), "Coles");
        assert_eq!(created.reconciliation(), Reconciliation::Flagged);
        let mut expected: Vec<SourceRow> = created
            .postings()
            .iter()
            .map(|p| {
                (
                    Some(p.id().to_string()),
                    Some("bc-apply".to_owned()),
                    Some(batch.to_string()),
                    1,
                    0,
                )
            })
            .collect();
        expected.sort();
        assert_eq!(sources_of(&pool, created.id()).await, expected);
        let counts = ImportBatchService::new(pool.clone())
            .find_by_id(&batch)
            .await
            .expect("batch")
            .counts
            .expect("closed");
        assert_eq!(counts.new_transactions, 1);
        assert_eq!(count(&pool, "import_batch_edits").await, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn rerun_creates_nothing_new(pool: SqlitePool) {
        let l = ledger(&pool).await;
        let id = purchase(&pool, &l).await;
        let sidecar = sidecar(&pool).await;
        let h = handle(&sidecar, &id);

        let first = run(&pool, vec![split_fee(&h), coles(), coles()], &sidecar).await;
        assert_eq!((first.edited, first.created), (1, 2));
        let transactions = count(&pool, "transactions").await;
        let sources = count(&pool, "transaction_sources").await;

        let second = run(&pool, vec![split_fee(&h), coles(), coles()], &sidecar).await;

        assert_eq!(
            second,
            ApplyOutcome {
                skipped: 3,
                ..ApplyOutcome::default()
            }
        );
        assert_eq!(count(&pool, "transactions").await, transactions);
        assert_eq!(count(&pool, "transaction_sources").await, sources);
        assert_eq!(count(&pool, "import_batches").await, 1);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn rerun_plans_stored_creates_as_skips(pool: SqlitePool) {
        ledger(&pool).await;
        let sidecar = sidecar(&pool).await;
        run(&pool, vec![coles()], &sidecar).await;

        let plan = RoundTripService::new(pool.clone())
            .plan_file(&output(vec![coles(), coles()]), &sidecar)
            .await
            .expect("plans")
            .expect("passes pre-flight");

        let [first, second] = plan.actions.as_slice() else {
            panic!("expected two actions, got {:#?}", plan.actions);
        };
        assert!(
            matches!(
                *first,
                Action::Skip {
                    handle: None,
                    reason: SkipReason::AlreadyApplied
                }
            ),
            "{first:#?}"
        );
        let Action::Create { ref positions, .. } = *second else {
            panic!("expected a create, got {second:#?}");
        };
        assert_eq!(positions, &vec![1, 1]);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn unwritable_create_is_refused_at_its_file_position(pool: SqlitePool) {
        ledger(&pool).await;
        let sidecar = sidecar(&pool).await;
        let elided = |account: &str| RawPosting::builder().account(account).build();
        let unwritable = RawTransaction::builder()
            .date(day())
            .description("Two elided legs")
            .postings(vec![elided("Assets:Bank"), elided("Expenses:Food")])
            .build();

        let outcome = run(&pool, vec![coles(), unwritable], &sidecar).await;

        assert_eq!(outcome.created, 1);
        let [ref refusal] = *outcome.refused.as_slice() else {
            panic!("expected one refusal, got {:#?}", outcome.refused);
        };
        assert_eq!((refusal.index, refusal.handle.as_deref()), (1, None));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn applying_one_plan_twice_creates_once(pool: SqlitePool) {
        ledger(&pool).await;
        let sidecar = sidecar(&pool).await;
        let svc = RoundTripService::new(pool.clone());
        let plan = svc
            .plan_file(&output(vec![coles(), coles()]), &sidecar)
            .await
            .expect("plans")
            .expect("passes pre-flight");

        let first = svc
            .apply(plan.clone(), Review::Flag)
            .await
            .expect("applies");
        let transactions = count(&pool, "transactions").await;
        let sources = count(&pool, "transaction_sources").await;
        let second = svc.apply(plan, Review::Flag).await.expect("applies again");

        assert_eq!((first.created, first.skipped), (2, 0));
        assert_eq!((second.created, second.skipped), (0, 2));
        assert_eq!(second.refused, vec![]);
        assert_eq!(count(&pool, "transactions").await, transactions);
        assert_eq!(count(&pool, "transaction_sources").await, sources);
    }

    /// Two plans of one file made before either applies, as two writers
    /// would make them: the second finds the first's creates stored.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_plan_overtaken_by_another_apply_creates_nothing(pool: SqlitePool) {
        ledger(&pool).await;
        let sidecar = sidecar(&pool).await;
        let svc = RoundTripService::new(pool.clone());
        let plan = || async {
            svc.plan_file(&output(vec![coles(), coles()]), &sidecar)
                .await
                .expect("plans")
                .expect("passes pre-flight")
        };
        let (first_plan, second_plan) = (plan().await, plan().await);

        let first = svc.apply(first_plan, Review::Flag).await.expect("applies");
        let transactions = count(&pool, "transactions").await;
        let sources = count(&pool, "transaction_sources").await;
        let second = svc
            .apply(second_plan, Review::Flag)
            .await
            .expect("applies again");

        assert_eq!((first.created, first.skipped), (2, 0));
        assert_eq!((second.created, second.skipped), (0, 2));
        assert_eq!(second.refused, vec![]);
        assert_eq!(count(&pool, "transactions").await, transactions);
        assert_eq!(count(&pool, "transaction_sources").await, sources);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn freed_slot_is_refilled_once(pool: SqlitePool) {
        let l = ledger(&pool).await;
        let empty = sidecar(&pool).await;
        assert_eq!(run(&pool, vec![coles(), coles()], &empty).await.created, 2);
        let (first,): (String,) = sqlx::query_as(
            "SELECT transaction_id FROM transaction_sources \
             WHERE account_id = ? AND occurrence = 0",
        )
        .bind(l.bank.to_string())
        .fetch_one(&pool)
        .await
        .expect("slot 0");
        TransactionService::new(pool.clone())
            .delete(
                &first.parse().expect("transaction id"),
                DeleteMode::ForgetProvenance,
            )
            .await
            .expect("delete, freeing slot 0");
        assert_eq!(count(&pool, "transactions").await, 1);

        let refill = run(&pool, vec![coles(), coles()], &empty).await;
        let rerun = run(&pool, vec![coles(), coles()], &empty).await;

        assert_eq!((refill.created, refill.skipped), (1, 1));
        assert_eq!((rerun.created, rerun.skipped), (0, 2));
        assert_eq!(count(&pool, "transactions").await, 2);
        let mut occurrences: Vec<i64> =
            sqlx::query_scalar("SELECT occurrence FROM transaction_sources WHERE account_id = ?")
                .bind(l.bank.to_string())
                .fetch_all(&pool)
                .await
                .expect("occurrences");
        occurrences.sort_unstable();
        assert_eq!(occurrences, vec![0, 1]);
    }

    /// A 4.50 coffee from the bank, as a file line under `handle`.
    fn coffee(handle: Option<&str>) -> RawTransaction {
        raw(
            handle,
            "Cafe",
            &[("Assets:Bank", dec!(-4.50)), ("Expenses:Food", dec!(4.50))],
        )
    }

    /// The one stored transaction other than `known`.
    async fn other_than(pool: &SqlitePool, known: &TransactionId) -> TransactionId {
        let all = TransactionService::new(pool.clone())
            .list()
            .await
            .expect("list");
        let [ref first, ref second] = *all.as_slice() else {
            panic!("two transactions: {all:#?}");
        };
        if first.id() == known {
            second.id().clone()
        } else {
            first.id().clone()
        }
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_re_exported_create_leaves_a_new_twin_to_be_created(pool: SqlitePool) {
        ledger(&pool).await;
        let empty = sidecar(&pool).await;
        assert_eq!(run(&pool, vec![coffee(None)], &empty).await.created, 1);
        let all = TransactionService::new(pool.clone())
            .list()
            .await
            .expect("list");
        let first = all.first().map(|tx| tx.id().clone()).expect("created");
        let exported = sidecar(&pool).await;
        let file = || vec![coffee(Some(&handle(&exported, &first))), coffee(None)];

        let twin = run(&pool, file(), &exported).await;
        let rerun = run(&pool, file(), &exported).await;
        let again = run(&pool, file(), &exported).await;

        assert_eq!((twin.created, twin.skipped), (1, 1));
        assert_eq!((rerun.created, rerun.skipped), (0, 2));
        assert_eq!((again.created, again.skipped), (0, 2));
        assert_eq!(count(&pool, "transactions").await, 2);
        let second = other_than(&pool, &first).await;
        let occurrences =
            |rows: Vec<SourceRow>| -> Vec<i64> { rows.into_iter().map(|(.., at)| at).collect() };
        assert_eq!(occurrences(sources_of(&pool, &first).await), vec![0, 0]);
        assert_eq!(occurrences(sources_of(&pool, &second).await), vec![1, 1]);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_unexported_rerun_still_creates_once(pool: SqlitePool) {
        ledger(&pool).await;
        let empty = sidecar(&pool).await;

        let first = run(&pool, vec![coffee(None), coffee(None)], &empty).await;
        let second = run(&pool, vec![coffee(None), coffee(None)], &empty).await;
        let third = run(&pool, vec![coffee(None), coffee(None)], &empty).await;

        assert_eq!((first.created, first.skipped), (2, 0));
        assert_eq!((second.created, second.skipped), (0, 2));
        assert_eq!((third.created, third.skipped), (0, 2));
        assert_eq!(count(&pool, "transactions").await, 2);
    }

    /// An edit adding legs identical to a later create's must not take the
    /// slots the plan gave that create, or the write-time check would find
    /// them stored and skip a create the plan reported.
    #[sqlx::test(migrations = "./migrations")]
    async fn an_edit_leaves_a_planned_create_its_slots(pool: SqlitePool) {
        let l = ledger(&pool).await;
        let stored = Transaction::builder()
            .id(TransactionId::new())
            .date(day())
            .description("Cafe")
            .postings(vec![leg(&l.bank, dec!(-4.50)), leg(&l.food, dec!(4.50))])
            .reconciliation(Reconciliation::Unreconciled)
            .created_at(Timestamp::now())
            .build();
        let id = TransactionService::new(pool.clone())
            .create(stored)
            .await
            .expect("create")
            .value;
        let exported = sidecar(&pool).await;
        let doubled = raw(
            Some(&handle(&exported, &id)),
            "Cafe",
            &[
                ("Assets:Bank", dec!(-4.50)),
                ("Expenses:Food", dec!(4.50)),
                ("Assets:Bank", dec!(-4.50)),
                ("Expenses:Food", dec!(4.50)),
            ],
        );
        let file = || vec![doubled.clone(), coffee(None)];

        let svc = RoundTripService::new(pool.clone());
        let plan = svc
            .plan_file(&output(file()), &exported)
            .await
            .expect("plans")
            .expect("passes pre-flight");
        assert!(
            matches!(
                plan.actions.as_slice(),
                [Action::Edit { .. }, Action::Create { .. }]
            ),
            "{plan:#?}"
        );
        let first = svc.apply(plan, Review::Flag).await.expect("applies");
        let rerun = run(&pool, file(), &exported).await;

        assert_eq!((first.edited, first.created, first.skipped), (1, 1, 0));
        assert_eq!((rerun.created, rerun.skipped), (0, 2));
        assert_eq!(count(&pool, "transactions").await, 2);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn rerun_after_partial_refuses_only_the_stale_one(pool: SqlitePool) {
        let l = ledger(&pool).await;
        let fresh = purchase(&pool, &l).await;
        let stale = purchase(&pool, &l).await;
        let sidecar = sidecar(&pool).await;
        let (fresh_h, stale_h) = (handle(&sidecar, &fresh), handle(&sidecar, &stale));
        let raws = || vec![split_fee(&fresh_h), split_fee(&stale_h)];

        let svc = RoundTripService::new(pool.clone());
        let plan = svc
            .plan_file(&output(raws()), &sidecar)
            .await
            .expect("plans")
            .expect("passes pre-flight");
        let before_ui = find(&pool, &stale).await;
        let ui_edit = Transaction::builder()
            .id(stale.clone())
            .date(day())
            .description("Woolworths")
            .postings(vec![
                before_ui.postings().first().cloned().expect("bank leg"),
                leg(&l.food, dec!(49.00)),
            ])
            .reconciliation(Reconciliation::Unreconciled)
            .created_at(*before_ui.created_at())
            .build();
        TransactionService::new(pool.clone())
            .edit(ui_edit)
            .await
            .expect("edit in the UI");
        let after_ui = find(&pool, &stale).await;

        let first = svc.apply(plan, Review::Flag).await.expect("applies");
        assert_eq!(first.edited, 1);
        assert_eq!(
            first.refused,
            vec![Refusal::new(
                1,
                Some(stale_h.clone()),
                "changed since export"
            )]
        );
        assert_eq!(json(&find(&pool, &stale).await), json(&after_ui));
        assert_eq!(
            find(&pool, &fresh).await.reconciliation(),
            Reconciliation::Flagged
        );

        let second = run(&pool, raws(), &sidecar).await;
        assert_eq!(
            second,
            ApplyOutcome {
                skipped: 1,
                refused: vec![Refusal::new(1, Some(stale_h), "changed since export")],
                ..ApplyOutcome::default()
            }
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn delete_of_a_transaction_changed_since_planning_is_refused(pool: SqlitePool) {
        let l = ledger(&pool).await;
        let id = purchase(&pool, &l).await;
        let sidecar = sidecar(&pool).await;
        let svc = RoundTripService::new(pool.clone());
        let plan = svc
            .plan_file(
                &output(vec![marked_deleted(&handle(&sidecar, &id))]),
                &sidecar,
            )
            .await
            .expect("plans")
            .expect("passes pre-flight");
        assert!(
            matches!(plan.actions.as_slice(), [Action::Delete { .. }]),
            "{plan:#?}"
        );
        TransactionService::new(pool.clone())
            .edit(with_description(
                &find(&pool, &id).await,
                "Woolworths Metro",
            ))
            .await
            .expect("edit in the UI");
        let tweaked = find(&pool, &id).await;

        let outcome = svc.apply(plan, Review::Flag).await.expect("applies");

        assert_eq!(outcome.deleted, 0);
        assert_eq!(
            outcome.refused,
            vec![Refusal::new(
                0,
                Some(handle(&sidecar, &id)),
                "changed since export"
            )]
        );
        assert_eq!(json(&find(&pool, &id).await), json(&tweaked));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn edit_of_a_transaction_reconciled_since_planning_is_refused(pool: SqlitePool) {
        let l = ledger(&pool).await;
        let id = purchase(&pool, &l).await;
        let sidecar = sidecar(&pool).await;
        let h = handle(&sidecar, &id);
        let svc = RoundTripService::new(pool.clone());
        let plan = svc
            .plan_file(&output(vec![split_fee(&h)]), &sidecar)
            .await
            .expect("plans")
            .expect("passes pre-flight");
        assert!(
            matches!(plan.actions.as_slice(), [Action::Edit { .. }]),
            "{plan:#?}"
        );
        TransactionService::new(pool.clone())
            .reconcile(&id, Reconciliation::Reconciled)
            .await
            .expect("reconcile");
        let reconciled = find(&pool, &id).await;

        let outcome = svc.apply(plan, Review::Flag).await.expect("applies");

        assert_eq!(outcome.edited, 0);
        assert_eq!(
            outcome.refused,
            vec![Refusal::new(0, Some(h), "changed since export")]
        );
        assert_eq!(json(&find(&pool, &id).await), json(&reconciled));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_stopped_run_names_the_batch_that_holds_its_writes(pool: SqlitePool) {
        let l = ledger(&pool).await;
        let id = purchase(&pool, &l).await;
        let sidecar = sidecar(&pool).await;
        let before = find(&pool, &id).await;
        sqlx::query(
            "CREATE TRIGGER fail_create BEFORE INSERT ON transactions \
             BEGIN SELECT RAISE(ABORT, 'disk full'); END",
        )
        .execute(&pool)
        .await
        .expect("trigger");
        let svc = RoundTripService::new(pool.clone());
        let plan = svc
            .plan_file(
                &output(vec![split_fee(&handle(&sidecar, &id)), coles()]),
                &sidecar,
            )
            .await
            .expect("plans")
            .expect("passes pre-flight");

        let stopped = svc
            .apply(plan, Review::Flag)
            .await
            .expect_err("the create fails");

        let batch = stopped.batch.clone().expect("the edit opened a batch");
        assert!(
            stopped.to_string().ends_with(&format!(
                "`borrow-checker import discard {batch}` takes back what it wrote"
            )),
            "{stopped}"
        );
        let (recorded, _, _) = edit_record(&pool, &batch, &id).await;
        assert_eq!(recorded, json(&before));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn bank_import_does_not_dedupe_against_apply_leg(pool: SqlitePool) {
        ledger(&pool).await;
        let sidecar = sidecar(&pool).await;
        let applied = run(&pool, vec![coles()], &sidecar).await;
        assert_eq!(applied.created, 1);

        let statement_row = RawTransaction::builder()
            .date(day())
            .description("Coles")
            .postings(vec![
                RawPosting::builder()
                    .account("Assets:Bank")
                    .amount(aud(dec!(-12.00)))
                    .build(),
                RawPosting::builder()
                    .account("Expenses:Food")
                    .amount(aud(dec!(12.00)))
                    .build(),
            ])
            .build();
        let imported = execute_import(
            &TransactionService::new(pool.clone()),
            &SourceService::new(pool.clone()),
            &AccountService::new(pool.clone()),
            &CommodityService::new(pool.clone()),
            &TagService::new(pool.clone()),
            &ImportBatchService::new(pool.clone()),
            None,
            "csv",
            &[],
            &[statement_row],
            false,
        )
        .await
        .expect("import");

        assert_eq!(imported.new_transactions, 1);
        assert_eq!(count(&pool, "transactions").await, 2);
    }

    // MARK: Protection

    #[sqlx::test(migrations = "./migrations")]
    async fn apply_leg_is_not_protected(pool: SqlitePool) {
        let l = ledger(&pool).await;
        let empty = sidecar(&pool).await;
        assert_eq!(run(&pool, vec![coles()], &empty).await.created, 1);
        let all = TransactionService::new(pool.clone())
            .list()
            .await
            .expect("list");
        let created = all.first().cloned().expect("created");
        let draft = created.postings().get(1).cloned().expect("food leg");
        assert_eq!(draft.account_id(), &l.food);
        let (source_id,): (String,) =
            sqlx::query_as("SELECT id FROM transaction_sources WHERE posting_id = ?")
                .bind(draft.id().to_string())
                .fetch_one(&pool)
                .await
                .expect("draft source");
        let sidecar = sidecar(&pool).await;
        let recategorised = raw(
            Some(&handle(&sidecar, created.id())),
            "Coles",
            &[
                ("Assets:Bank", dec!(-12.00)),
                ("Expenses:Fees", dec!(12.00)),
            ],
        );

        let svc = RoundTripService::new(pool.clone());
        let plan = svc
            .plan_file(&output(vec![recategorised]), &sidecar)
            .await
            .expect("plans")
            .expect("passes pre-flight");
        assert!(
            matches!(plan.actions.as_slice(), [Action::Edit { .. }]),
            "{plan:#?}"
        );
        let outcome = svc.apply(plan, Review::Flag).await.expect("applies");

        assert_eq!(outcome.edited, 1);
        let stored = find(&pool, created.id()).await;
        assert_eq!(posting_ids(&stored), posting_ids(&created));
        assert_eq!(
            stored.postings().get(1).map(Posting::account_id),
            Some(&l.fees)
        );
        let (posting, account): (Option<String>, String) =
            sqlx::query_as("SELECT posting_id, account_id FROM transaction_sources WHERE id = ?")
                .bind(&source_id)
                .fetch_one(&pool)
                .await
                .expect("the draft source survives");
        assert_eq!(
            (posting, account),
            (Some(draft.id().to_string()), l.food.to_string()),
            "the re-categorised leg keeps its posting, so its source stays live"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn statement_leg_stays_protected(pool: SqlitePool) {
        ledger(&pool).await;
        let original = import_woolworths(&pool).await;
        let sidecar = sidecar(&pool).await;
        let changed = raw(
            Some(&handle(&sidecar, original.id())),
            "Woolworths",
            &[
                ("Assets:Bank", dec!(-55.00)),
                ("Expenses:Food", dec!(55.00)),
            ],
        );

        let plan = RoundTripService::new(pool.clone())
            .plan_file(&output(vec![changed]), &sidecar)
            .await
            .expect("plans")
            .expect("passes pre-flight");

        let [Action::Refuse { reason, .. }] = plan.actions.as_slice() else {
            panic!("expected a refusal: {plan:#?}");
        };
        assert_eq!(
            reason,
            "statement leg changed or removed: Assets:Bank -50.00 AUD"
        );
    }

    // MARK: Delete

    #[sqlx::test(migrations = "./migrations")]
    async fn delete_keeps_provenance_and_records_links(pool: SqlitePool) {
        ledger(&pool).await;
        let original = import_woolworths(&pool).await;
        let id = original.id().clone();
        let mut links: Vec<(String, String)> = sqlx::query_as(
            "SELECT id, posting_id FROM transaction_sources WHERE transaction_id = ?",
        )
        .bind(id.to_string())
        .fetch_all(&pool)
        .await
        .expect("links");
        links.sort();
        assert_eq!(links.len(), 2);
        let sidecar = sidecar(&pool).await;
        let mut marked = raw(
            Some(&handle(&sidecar, &id)),
            "Woolworths",
            &[
                ("Assets:Bank", dec!(-50.00)),
                ("Expenses:Food", dec!(50.00)),
            ],
        );
        if let Some(native) = marked.native.as_mut() {
            native.delete = true;
        }

        let outcome = run(&pool, vec![marked], &sidecar).await;

        assert_eq!(outcome.deleted, 1);
        let batch = outcome.batch_id.clone().expect("a batch");
        assert!(matches!(
            TransactionService::new(pool.clone()).find_by_id(&id).await,
            Err(BcError::NotFound(_))
        ));
        let kept: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM transaction_sources \
             WHERE deleted_transaction_id = ? AND transaction_id IS NULL",
        )
        .bind(id.to_string())
        .fetch_one(&pool)
        .await
        .expect("orphans");
        assert_eq!(kept, 2);
        let (before, after, raw_links) = edit_record(&pool, &batch, &id).await;
        assert_eq!(before, json(&original));
        assert_eq!(after, None);
        let mut recorded: Vec<(String, String)> = serde_json::from_value(raw_links).expect("pairs");
        recorded.sort();
        assert_eq!(recorded, links);
    }

    // MARK: Whole file

    #[sqlx::test(migrations = "./migrations")]
    async fn wrong_database_refused(pool: SqlitePool) {
        ledger(&pool).await;
        let mut sidecar = sidecar(&pool).await;
        sidecar.database_id = LedgerId::new().to_string();

        let refused = RoundTripService::new(pool.clone())
            .plan_file(&output(vec![coles()]), &sidecar)
            .await
            .expect("plans")
            .expect_err("refused");

        assert_eq!(
            refused.problems,
            vec!["the sidecar was written from another database".to_owned()]
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn unsupported_sidecar_version_refused(pool: SqlitePool) {
        ledger(&pool).await;
        let mut sidecar = sidecar(&pool).await;
        sidecar.version = 2;

        let refused = RoundTripService::new(pool.clone())
            .plan_file(&output(vec![coles()]), &sidecar)
            .await
            .expect("plans")
            .expect_err("refused");

        assert_eq!(
            refused.problems,
            vec!["sidecar version 2 is not supported; this build reads version 1".to_owned()]
        );
    }

    /// Stores a 20 cash purchase from `Assets:Cash`, exports it, then renames
    /// `Assets:Cash` to `Assets:Wallet` and opens a new `Assets:Cash`.
    ///
    /// Returns the exported purchase, the sidecar, and the file transaction
    /// that repeats the purchase unchanged under the export's paths.
    async fn export_then_rename_cash(pool: &SqlitePool) -> (Transaction, Sidecar, RawTransaction) {
        let l = ledger(pool).await;
        let cash = account(pool, "Assets:Cash").await;
        let tx = Transaction::builder()
            .id(TransactionId::new())
            .date(day())
            .description("Corner shop")
            .postings(vec![leg(&cash, dec!(-20.00)), leg(&l.food, dec!(20.00))])
            .reconciliation(Reconciliation::Unreconciled)
            .created_at(Timestamp::now())
            .build();
        let id = TransactionService::new(pool.clone())
            .create(tx)
            .await
            .expect("create")
            .value;
        let original = find(pool, &id).await;
        let sidecar = sidecar(pool).await;
        let unchanged = raw(
            Some(&handle(&sidecar, &id)),
            "Corner shop",
            &[
                ("Assets:Cash", dec!(-20.00)),
                ("Expenses:Food", dec!(20.00)),
            ],
        );

        let accounts = AccountService::new(pool.clone());
        let events = accounts.event_count(&cash).await.expect("count");
        accounts
            .update(
                &cash,
                events,
                AccountPatch::builder().name("Wallet".to_owned()).build(),
            )
            .await
            .expect("rename");
        account(pool, "Assets:Cash").await;
        (original, sidecar, unchanged)
    }

    /// The problems refusing a file exported before the `Assets:Cash` rename.
    fn renamed_cash() -> Vec<String> {
        vec![
            "accounts were renamed or moved since this file was exported (Assets:Wallet); \
             export again"
                .to_owned(),
        ]
    }

    /// Plans `raws` against `sidecar` and applies the plan when pre-flight
    /// passes, as `transaction apply` does.
    ///
    /// Returns what the run wrote, or the problems refusing the file.
    async fn plan_and_apply(
        pool: &SqlitePool,
        raws: Vec<RawTransaction>,
        sidecar: &Sidecar,
    ) -> Result<ApplyOutcome, Vec<String>> {
        let svc = RoundTripService::new(pool.clone());
        match svc.plan_file(&output(raws), sidecar).await.expect("plans") {
            Ok(plan) => Ok(svc.apply(plan, Review::Flag).await.expect("applies")),
            Err(refused) => Err(refused.problems),
        }
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn apply_refuses_after_account_rename(pool: SqlitePool) {
        let (original, sidecar, unchanged) = export_then_rename_cash(&pool).await;

        let result = plan_and_apply(&pool, vec![unchanged], &sidecar).await;

        assert_eq!(json(&find(&pool, original.id()).await), json(&original));
        assert_eq!(count(&pool, "import_batches").await, 0);
        assert_eq!(result, Err(renamed_cash()));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn apply_ignores_renames_before_export(pool: SqlitePool) {
        let (_, _, _) = export_then_rename_cash(&pool).await;
        let sidecar = sidecar(&pool).await;

        let wallet = raw(
            None,
            "Newsagent",
            &[
                ("Assets:Wallet", dec!(-12.00)),
                ("Expenses:Food", dec!(12.00)),
            ],
        );

        let outcome = run(&pool, vec![wallet], &sidecar).await;

        assert_eq!(outcome.created, 1);
        assert_eq!(outcome.refused, vec![]);
    }

    /// Applies `patch` to `id` at its current event count.
    async fn relocate(pool: &SqlitePool, id: &AccountId, patch: AccountPatch) {
        let accounts = AccountService::new(pool.clone());
        let events = accounts.event_count(id).await.expect("count");
        accounts.update(id, events, patch).await.expect("update");
    }

    /// Stores a 20 purchase from the account at `path` and exports it.
    ///
    /// Returns the account, the sidecar, and the file transaction that
    /// repeats the purchase unchanged under the export's paths.
    async fn export_purchase_from(
        pool: &SqlitePool,
        path: &str,
    ) -> (AccountId, Sidecar, RawTransaction) {
        let l = ledger(pool).await;
        let from = account(pool, path).await;
        let tx = Transaction::builder()
            .id(TransactionId::new())
            .date(day())
            .description("Corner shop")
            .postings(vec![leg(&from, dec!(-20.00)), leg(&l.food, dec!(20.00))])
            .reconciliation(Reconciliation::Unreconciled)
            .created_at(Timestamp::now())
            .build();
        let id = TransactionService::new(pool.clone())
            .create(tx)
            .await
            .expect("create")
            .value;
        let sidecar = sidecar(pool).await;
        let unchanged = raw(
            Some(&handle(&sidecar, &id)),
            "Corner shop",
            &[(path, dec!(-20.00)), ("Expenses:Food", dec!(20.00))],
        );
        (from, sidecar, unchanged)
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn apply_ignores_a_rename_the_file_does_not_name(pool: SqlitePool) {
        let (_, sidecar, unchanged) = export_purchase_from(&pool, "Assets:Cash").await;
        let fees = account(&pool, "Expenses:Fees").await;
        relocate(
            &pool,
            &fees,
            AccountPatch::builder().name("Charges".to_owned()).build(),
        )
        .await;

        let outcome = run(&pool, vec![unchanged, coles()], &sidecar).await;

        assert_eq!(outcome.created, 1);
        assert_eq!(outcome.skipped, 1);
        assert_eq!(outcome.refused, vec![]);
    }

    /// The file's leg resolves to a new `Assets:Purse:Coins`; the exported
    /// transaction still posts to the old one, now `Assets:Pouch:Coins`.
    #[sqlx::test(migrations = "./migrations")]
    async fn apply_refuses_after_an_ancestor_rename(pool: SqlitePool) {
        let (_, sidecar, unchanged) = export_purchase_from(&pool, "Assets:Purse:Coins").await;
        let purse = account(&pool, "Assets:Purse").await;
        relocate(
            &pool,
            &purse,
            AccountPatch::builder().name("Pouch".to_owned()).build(),
        )
        .await;
        account(&pool, "Assets:Purse:Coins").await;

        let result = plan_and_apply(&pool, vec![unchanged], &sidecar).await;

        assert_eq!(
            result,
            Err(vec![
                "accounts were renamed or moved since this file was exported (Assets:Pouch); \
                 export again"
                    .to_owned()
            ])
        );
    }

    /// The file's leg resolves to a new `Assets:Cash`; the exported
    /// transaction still posts to the moved one.
    #[sqlx::test(migrations = "./migrations")]
    async fn apply_refuses_after_an_account_move(pool: SqlitePool) {
        let (cash, sidecar, unchanged) = export_purchase_from(&pool, "Assets:Cash").await;
        let savings = account(&pool, "Assets:Savings").await;
        relocate(
            &pool,
            &cash,
            AccountPatch::builder().parent(Some(savings)).build(),
        )
        .await;
        account(&pool, "Assets:Cash").await;

        let result = plan_and_apply(&pool, vec![unchanged], &sidecar).await;

        assert_eq!(
            result,
            Err(vec![
                "accounts were renamed or moved since this file was exported \
                 (Assets:Savings:Cash); export again"
                    .to_owned()
            ])
        );
    }

    /// A rename stamps its event when it inserts it, so one that inserts
    /// before an export starts and commits after the export's reads carries
    /// an earlier time than the sidecar. Its `seq` is still above the
    /// watermark.
    #[sqlx::test(migrations = "./migrations")]
    async fn apply_refuses_a_rename_stamped_before_export(pool: SqlitePool) {
        let (_, sidecar, unchanged) = export_then_rename_cash(&pool).await;
        let before = sidecar
            .exported_at
            .checked_sub(SignedDuration::from_secs(60))
            .expect("a minute before export");
        sqlx::query("UPDATE events SET created_at = ? WHERE kind = 'AccountRenamed'")
            .bind(before.to_string())
            .execute(&pool)
            .await
            .expect("backdate the rename");

        let result = plan_and_apply(&pool, vec![unchanged], &sidecar).await;

        assert_eq!(result, Err(renamed_cash()));
    }

    /// `VACUUM` may renumber a table's rowids to close gaps. A gap below the
    /// watermark would then pull a later rename down onto it; `seq` keeps its
    /// values. The gap is made by removing an earlier event, which the
    /// append-only log never does itself.
    #[sqlx::test(migrations = "./migrations")]
    async fn apply_refuses_a_rename_after_a_vacuum(pool: SqlitePool) {
        let (cash, sidecar, unchanged) = export_purchase_from(&pool, "Assets:Cash").await;
        sqlx::query("DELETE FROM events WHERE seq = (SELECT min(seq) FROM events)")
            .execute(&pool)
            .await
            .expect("open a gap below the watermark");
        relocate(
            &pool,
            &cash,
            AccountPatch::builder().name("Wallet".to_owned()).build(),
        )
        .await;
        account(&pool, "Assets:Cash").await;
        sqlx::query("VACUUM").execute(&pool).await.expect("vacuum");

        let result = plan_and_apply(&pool, vec![unchanged], &sidecar).await;

        assert_eq!(result, Err(renamed_cash()));
    }

    /// Restoring an older backup under the same ledger id drops the newest
    /// events, so a later rename takes a `seq` at or below an old sidecar's
    /// watermark. Its time is still after the export.
    #[sqlx::test(migrations = "./migrations")]
    async fn apply_refuses_a_rename_after_a_restore(pool: SqlitePool) {
        let (cash, sidecar, unchanged) = export_purchase_from(&pool, "Assets:Cash").await;
        sqlx::query("DELETE FROM events WHERE seq > ? - 3")
            .bind(sidecar.event_watermark)
            .execute(&pool)
            .await
            .expect("drop the events an older backup lacks");
        relocate(
            &pool,
            &cash,
            AccountPatch::builder().name("Wallet".to_owned()).build(),
        )
        .await;
        account(&pool, "Assets:Cash").await;
        let rename: i64 =
            sqlx::query_scalar("SELECT seq FROM events WHERE kind = 'AccountRenamed'")
                .fetch_one(&pool)
                .await
                .expect("rename seq");
        assert!(
            rename <= sidecar.event_watermark,
            "the rename must sit at or below the watermark for this test to hold"
        );

        let result = plan_and_apply(&pool, vec![unchanged], &sidecar).await;

        assert_eq!(result, Err(renamed_cash()));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn no_op_opens_no_batch(pool: SqlitePool) {
        let l = ledger(&pool).await;
        let id = purchase(&pool, &l).await;
        let sidecar = sidecar(&pool).await;
        let unchanged = raw(
            Some(&handle(&sidecar, &id)),
            "Woolworths",
            &[
                ("Assets:Bank", dec!(-50.00)),
                ("Expenses:Food", dec!(50.00)),
            ],
        );

        let outcome = run(&pool, vec![unchanged], &sidecar).await;

        assert_eq!(
            outcome,
            ApplyOutcome {
                skipped: 1,
                ..ApplyOutcome::default()
            }
        );
        assert_eq!(count(&pool, "import_batches").await, 0);
        assert_eq!(
            find(&pool, &id).await.reconciliation(),
            Reconciliation::Unreconciled
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_run_that_writes_nothing_at_write_time_opens_no_batch(pool: SqlitePool) {
        let l = ledger(&pool).await;
        let id = purchase(&pool, &l).await;
        let sidecar = sidecar(&pool).await;
        let h = handle(&sidecar, &id);
        let svc = RoundTripService::new(pool.clone());
        let plan = svc
            .plan_file(&output(vec![split_fee(&h), coles()]), &sidecar)
            .await
            .expect("plans")
            .expect("passes pre-flight");
        let first = svc
            .apply(plan.clone(), Review::Flag)
            .await
            .expect("applies");
        assert_eq!((first.edited, first.created), (1, 1));

        let second = svc.apply(plan, Review::Flag).await.expect("applies again");

        assert_eq!(
            second,
            ApplyOutcome {
                skipped: 1,
                refused: vec![Refusal::new(0, Some(h), "changed since export")],
                ..ApplyOutcome::default()
            }
        );
        assert_eq!(count(&pool, "import_batches").await, 1);
    }

    // MARK: Discard

    /// The purchase exported as `handle`, marked for deletion.
    fn marked_deleted(handle: &str) -> RawTransaction {
        let mut marked = raw(
            Some(handle),
            "Woolworths",
            &[
                ("Assets:Bank", dec!(-50.00)),
                ("Expenses:Food", dec!(50.00)),
            ],
        );
        if let Some(native) = marked.native.as_mut() {
            native.delete = true;
        }
        marked
    }

    /// Rebuilds `tx` with a new description, keeping everything else.
    fn with_description(tx: &Transaction, description: &str) -> Transaction {
        Transaction::builder()
            .id(tx.id().clone())
            .date(tx.date())
            .description(description.to_owned())
            .postings(tx.postings().to_vec())
            .reconciliation(tx.reconciliation())
            .tag_ids(tx.tag_ids().to_vec())
            .metadata(tx.metadata().clone())
            .created_at(*tx.created_at())
            .build()
    }

    async fn discard(pool: &SqlitePool, batch: &ImportBatchId) -> crate::DiscardOutcome {
        ImportBatchService::new(pool.clone())
            .discard(batch, None)
            .await
            .expect("discards")
            .outcome
    }

    /// A `transaction_sources` row: id, transaction, deleted transaction,
    /// posting.
    type Provenance = (String, Option<String>, Option<String>, Option<String>);

    async fn provenance(pool: &SqlitePool) -> Vec<Provenance> {
        sqlx::query_as(
            "SELECT id, transaction_id, deleted_transaction_id, posting_id \
             FROM transaction_sources ORDER BY id",
        )
        .fetch_all(pool)
        .await
        .expect("sources")
    }

    /// The Woolworths statement row [`import_woolworths`] imports, imported
    /// again.
    async fn reimport_woolworths(pool: &SqlitePool) -> crate::ImportOutcome {
        let statement_row = RawTransaction::builder()
            .date(day())
            .description("Woolworths")
            .postings(vec![
                RawPosting::builder()
                    .account("Assets:Bank")
                    .amount(aud(dec!(-50.00)))
                    .build(),
                RawPosting::builder()
                    .account("Expenses:Food")
                    .amount(aud(dec!(50.00)))
                    .build(),
            ])
            .build();
        execute_import(
            &TransactionService::new(pool.clone()),
            &SourceService::new(pool.clone()),
            &AccountService::new(pool.clone()),
            &CommodityService::new(pool.clone()),
            &TagService::new(pool.clone()),
            &ImportBatchService::new(pool.clone()),
            None,
            "csv",
            &[],
            &[statement_row],
            false,
        )
        .await
        .expect("import")
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn discard_reverts_an_untouched_edit(pool: SqlitePool) {
        let l = ledger(&pool).await;
        let id = purchase(&pool, &l).await;
        TransactionService::new(pool.clone())
            .reconcile(&id, Reconciliation::Reconciled)
            .await
            .expect("reconcile");
        let original = find(&pool, &id).await;
        let sidecar = sidecar(&pool).await;
        let applied = run(&pool, vec![split_fee(&handle(&sidecar, &id))], &sidecar).await;
        assert_eq!(applied.edited, 1);

        let outcome = discard(&pool, &applied.batch_id.expect("a batch")).await;

        assert_eq!(outcome.reverted_edits, 1);
        assert_eq!(outcome.kept_edits, 0);
        assert_eq!(outcome.restored_transactions, 0);
        assert_eq!(outcome.removed_postings, 1, "the fee leg apply added");
        assert_eq!(outcome.removed_transactions, 0);
        let restored = find(&pool, &id).await;
        assert_eq!(json(&restored), json(&original));
        assert_eq!(posting_ids(&restored), posting_ids(&original));
        assert_eq!(restored.reconciliation(), Reconciliation::Reconciled);
        assert_eq!(sources_of(&pool, &id).await, vec![]);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn discard_keeps_an_edit_reconciled_since(pool: SqlitePool) {
        let l = ledger(&pool).await;
        let id = purchase(&pool, &l).await;
        let sidecar = sidecar(&pool).await;
        let applied = run(&pool, vec![split_fee(&handle(&sidecar, &id))], &sidecar).await;
        TransactionService::new(pool.clone())
            .reconcile(&id, Reconciliation::Reconciled)
            .await
            .expect("reconcile");
        let reviewed = find(&pool, &id).await;

        let outcome = discard(&pool, &applied.batch_id.expect("a batch")).await;

        assert_eq!(outcome.reverted_edits, 0);
        assert_eq!(outcome.kept_edits, 1);
        assert_eq!(outcome.removed_postings, 0);
        assert_eq!(
            outcome.kept_added_postings, 1,
            "the fee leg stays, unsourced"
        );
        assert_eq!(outcome.detached_adopted, 0);
        assert_eq!(json(&find(&pool, &id).await), json(&reviewed));
        assert_eq!(sources_of(&pool, &id).await, vec![]);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn discard_keeps_an_edit_tweaked_since(pool: SqlitePool) {
        let l = ledger(&pool).await;
        let id = purchase(&pool, &l).await;
        let sidecar = sidecar(&pool).await;
        let applied = run(&pool, vec![split_fee(&handle(&sidecar, &id))], &sidecar).await;
        TransactionService::new(pool.clone())
            .edit(with_description(
                &find(&pool, &id).await,
                "Woolworths Metro",
            ))
            .await
            .expect("tweak");
        let tweaked = find(&pool, &id).await;

        let outcome = discard(&pool, &applied.batch_id.expect("a batch")).await;

        assert_eq!(outcome.reverted_edits, 0);
        assert_eq!(outcome.kept_edits, 1);
        assert_eq!(outcome.removed_postings, 0);
        assert_eq!(json(&find(&pool, &id).await), json(&tweaked));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn discard_restores_a_deleted_transaction_with_provenance(pool: SqlitePool) {
        let l = ledger(&pool).await;
        let original = import_woolworths(&pool).await;
        let id = original.id().clone();
        // A leg the statement held and the user since removed: a tombstone,
        // which the delete moves along with the live references.
        sqlx::query(
            "INSERT INTO transaction_sources \
                 (id, transaction_id, posting_id, account_id, date, narration, amount, \
                  commodity, occurrence, fingerprint, created_at) \
             VALUES (?, ?, NULL, ?, '2026-03-04', 'Woolworths', '-1.00', 'AUD', 0, \
                     'removed-leg', '2026-03-04T00:00:00Z')",
        )
        .bind(SourceRefId::new().to_string())
        .bind(id.to_string())
        .bind(l.bank.to_string())
        .execute(&pool)
        .await
        .expect("tombstone");
        let sourced = provenance(&pool).await;
        assert_eq!(sourced.len(), 3);
        let sidecar = sidecar(&pool).await;
        let applied = run(
            &pool,
            vec![marked_deleted(&handle(&sidecar, &id))],
            &sidecar,
        )
        .await;
        assert_eq!(applied.deleted, 1);

        let outcome = discard(&pool, &applied.batch_id.expect("a batch")).await;

        assert_eq!(outcome.restored_transactions, 1);
        assert_eq!(outcome.reverted_edits, 0);
        assert_eq!(outcome.kept_edits, 0);
        assert_eq!(json(&find(&pool, &id).await), json(&original));
        assert_eq!(provenance(&pool).await, sourced);

        let again = reimport_woolworths(&pool).await;
        assert_eq!(again.new_transactions, 0);
        assert_eq!(count(&pool, "transactions").await, 1);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn discarding_a_batch_restores_an_original_and_its_reversal(pool: SqlitePool) {
        let l = ledger(&pool).await;
        let id = purchase(&pool, &l).await;
        let svc = TransactionService::new(pool.clone());
        let reversal_id = svc.reverse(&id).await.expect("reverse");
        let original = find(&pool, &id).await;
        let reversal = find(&pool, &reversal_id).await;
        let sidecar = sidecar(&pool).await;
        let applied = run(
            &pool,
            vec![marked_deleted(&handle(&sidecar, &id))],
            &sidecar,
        )
        .await;
        assert_eq!(applied.deleted, 1);
        assert!(matches!(
            svc.find_by_id(&reversal_id).await,
            Err(BcError::NotFound(_))
        ));

        let outcome = discard(&pool, &applied.batch_id.expect("a batch")).await;

        assert_eq!(outcome.restored_transactions, 2);
        assert_eq!(json(&find(&pool, &id).await), json(&original));
        assert_eq!(json(&find(&pool, &reversal_id).await), json(&reversal));
    }

    /// Deletes the reversal of a fresh purchase through `transaction apply`.
    ///
    /// # Returns
    ///
    /// The purchase, its reversal and the apply's batch.
    async fn reversal_deleted_by_apply(
        pool: &SqlitePool,
        l: &Ledger,
    ) -> (TransactionId, TransactionId, ImportBatchId) {
        let id = purchase(pool, l).await;
        let reversal_id = TransactionService::new(pool.clone())
            .reverse(&id)
            .await
            .expect("reverse");
        let sidecar = sidecar(pool).await;
        let applied = run(
            pool,
            vec![marked_deleted(&handle(&sidecar, &reversal_id))],
            &sidecar,
        )
        .await;
        assert_eq!(applied.deleted, 1);
        (id, reversal_id, applied.batch_id.expect("a batch"))
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_restored_reversal_follows_an_original_edited_since(pool: SqlitePool) {
        let l = ledger(&pool).await;
        let (id, reversal_id, batch) = reversal_deleted_by_apply(&pool, &l).await;
        let stored = find(&pool, &id).await;
        let raised = Transaction::builder()
            .id(id.clone())
            .date(stored.date())
            .description(stored.description().to_owned())
            .postings(vec![leg(&l.bank, dec!(-60.00)), leg(&l.food, dec!(60.00))])
            .reconciliation(stored.reconciliation())
            .created_at(*stored.created_at())
            .build();
        TransactionService::new(pool.clone())
            .edit(raised)
            .await
            .expect("edit");

        let outcome = discard(&pool, &batch).await;

        assert_eq!(outcome.restored_transactions, 1);
        let amounts: Vec<Decimal> = find(&pool, &reversal_id)
            .await
            .postings()
            .iter()
            .map(|p| p.amount().expect("concrete").value())
            .collect();
        assert_eq!(amounts, [dec!(60.00), dec!(-60.00)]);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_reversal_whose_original_is_gone_stays_deleted(pool: SqlitePool) {
        let l = ledger(&pool).await;
        let (id, reversal_id, batch) = reversal_deleted_by_apply(&pool, &l).await;
        TransactionService::new(pool.clone())
            .delete(&id, DeleteMode::KeepProvenance)
            .await
            .expect("delete");

        let outcome = discard(&pool, &batch).await;

        assert_eq!(outcome.restored_transactions, 0);
        assert_eq!(outcome.kept_edits, 1);
        assert!(matches!(
            TransactionService::new(pool.clone())
                .find_by_id(&reversal_id)
                .await,
            Err(BcError::NotFound(_))
        ));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn apply_refuses_an_edited_reversal_and_applies_its_original(pool: SqlitePool) {
        let l = ledger(&pool).await;
        let id = purchase(&pool, &l).await;
        let reversal_id = TransactionService::new(pool.clone())
            .reverse(&id)
            .await
            .expect("reverse");
        let sidecar = sidecar(&pool).await;
        let reversal_handle = handle(&sidecar, &reversal_id);
        let applied = run(
            &pool,
            vec![
                raw(
                    Some(&reversal_handle),
                    "Reversal of Woolworths",
                    &[
                        ("Assets:Bank", dec!(70.00)),
                        ("Expenses:Food", dec!(-70.00)),
                    ],
                ),
                raw(
                    Some(&handle(&sidecar, &id)),
                    "Woolworths",
                    &[
                        ("Assets:Bank", dec!(-80.00)),
                        ("Expenses:Food", dec!(80.00)),
                    ],
                ),
            ],
            &sidecar,
        )
        .await;

        assert_eq!(applied.edited, 1);
        assert_eq!(
            applied.refused,
            vec![Refusal::new(
                0,
                Some(reversal_handle),
                format!("{reversal_id} is a reversal; edit the original {id}"),
            )]
        );
        let amounts = |tx: &Transaction| -> Vec<Decimal> {
            tx.postings()
                .iter()
                .map(|p| p.amount().expect("concrete").value())
                .collect()
        };
        assert_eq!(
            amounts(&find(&pool, &id).await),
            [dec!(-80.00), dec!(80.00)]
        );
        assert_eq!(
            amounts(&find(&pool, &reversal_id).await),
            [dec!(80.00), dec!(-80.00)]
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_renamed_reversal_is_refused_as_any_renamed_transaction_is(pool: SqlitePool) {
        let l = ledger(&pool).await;
        let id = purchase(&pool, &l).await;
        let reversal_id = TransactionService::new(pool.clone())
            .reverse(&id)
            .await
            .expect("reverse");
        let sidecar = sidecar(&pool).await;
        let reversal_handle = handle(&sidecar, &reversal_id);
        let original_handle = handle(&sidecar, &id);

        let applied = run(
            &pool,
            vec![
                raw(
                    Some(&reversal_handle),
                    "Refund of Woolworths",
                    &[
                        ("Assets:Bank", dec!(50.00)),
                        ("Expenses:Food", dec!(-50.00)),
                    ],
                ),
                raw(
                    Some(&original_handle),
                    "Woolworths Metro",
                    &[
                        ("Assets:Bank", dec!(-50.00)),
                        ("Expenses:Food", dec!(50.00)),
                    ],
                ),
            ],
            &sidecar,
        )
        .await;

        let reason = "description is not editable; use metadata";
        assert_eq!(
            applied.refused,
            vec![
                Refusal::new(0, Some(reversal_handle), reason),
                Refusal::new(1, Some(original_handle), reason),
            ]
        );
        assert_eq!(
            find(&pool, &reversal_id).await.description(),
            "Reversal of Woolworths"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn deleting_an_original_and_its_reversal_skips_the_cascaded_reversal(pool: SqlitePool) {
        let l = ledger(&pool).await;
        let id = purchase(&pool, &l).await;
        let svc = TransactionService::new(pool.clone());
        let reversal_id = svc.reverse(&id).await.expect("reverse");
        let sidecar = sidecar(&pool).await;
        let mut reversal_deleted = raw(
            Some(&handle(&sidecar, &reversal_id)),
            "Reversal of Woolworths",
            &[
                ("Assets:Bank", dec!(50.00)),
                ("Expenses:Food", dec!(-50.00)),
            ],
        );
        if let Some(native) = reversal_deleted.native.as_mut() {
            native.delete = true;
        }

        let applied = run(
            &pool,
            vec![marked_deleted(&handle(&sidecar, &id)), reversal_deleted],
            &sidecar,
        )
        .await;

        assert_eq!(applied.refused, Vec::<Refusal>::new());
        assert_eq!(applied.deleted, 1);
        assert_eq!(applied.skipped, 1);
        assert_eq!(count(&pool, "transactions").await, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn discard_deletes_created_transactions(pool: SqlitePool) {
        ledger(&pool).await;
        let sidecar = sidecar(&pool).await;
        let applied = run(&pool, vec![coles()], &sidecar).await;
        assert_eq!(applied.created, 1);

        let outcome = discard(&pool, &applied.batch_id.expect("a batch")).await;

        assert_eq!(outcome.removed_transactions, 1);
        assert_eq!(outcome.removed_postings, 2);
        assert_eq!(outcome.reverted_edits, 0);
        assert_eq!(outcome.restored_transactions, 0);
        assert_eq!(count(&pool, "transactions").await, 0);
        assert_eq!(count(&pool, "transaction_sources").await, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn discarding_a_dropped_leg_edit_restores_its_provenance(pool: SqlitePool) {
        ledger(&pool).await;
        let first_sidecar = sidecar(&pool).await;
        let drafted = raw(
            None,
            "Coles",
            &[
                ("Assets:Bank", dec!(-12.00)),
                ("Expenses:Food", dec!(10.00)),
                ("Expenses:Fees", dec!(2.00)),
            ],
        );
        let first = run(&pool, vec![drafted], &first_sidecar)
            .await
            .batch_id
            .expect("first batch");
        let id = TransactionService::new(pool.clone())
            .list()
            .await
            .expect("list")
            .first()
            .map(|tx| tx.id().clone())
            .expect("created");
        let second_sidecar = sidecar(&pool).await;
        let without_fee = raw(
            Some(&handle(&second_sidecar, &id)),
            "Coles",
            &[
                ("Assets:Bank", dec!(-12.00)),
                ("Expenses:Food", dec!(10.00)),
            ],
        );
        let second = run(&pool, vec![without_fee], &second_sidecar)
            .await
            .batch_id
            .expect("second batch");
        assert_eq!(find(&pool, &id).await.postings().len(), 2);

        assert_eq!(discard(&pool, &second).await.reverted_edits, 1);
        assert_eq!(find(&pool, &id).await.postings().len(), 3);
        let outcome = discard(&pool, &first).await;

        assert_eq!(outcome.removed_postings, 3);
        assert_eq!(outcome.removed_transactions, 1);
        assert_eq!(count(&pool, "transactions").await, 0);
        assert_eq!(count(&pool, "transaction_sources").await, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn discard_reports_a_reference_on_a_leg_the_revert_drops(pool: SqlitePool) {
        let l = ledger(&pool).await;
        let id = purchase(&pool, &l).await;
        let sidecar = sidecar(&pool).await;
        let applied = run(&pool, vec![split_fee(&handle(&sidecar, &id))], &sidecar).await;
        let batch = applied.batch_id.expect("a batch");
        let (fee, account): (String, String) = sqlx::query_as(
            "SELECT s.posting_id, s.account_id FROM transaction_sources s \
             WHERE s.import_batch_id = ? AND s.owns_posting = 1",
        )
        .bind(batch.to_string())
        .fetch_one(&pool)
        .await
        .expect("the fee leg apply added");
        // A statement line later adopted the fee leg, attached with no batch.
        let adopted = SourceRefId::new().to_string();
        sqlx::query(
            "INSERT INTO transaction_sources \
                 (id, transaction_id, posting_id, account_id, date, narration, amount, \
                  commodity, occurrence, fingerprint, owns_posting, created_at) \
             VALUES (?, ?, ?, ?, '2026-03-04', 'Card fee', '5.00', 'AUD', 0, \
                     'statement-fee', 0, '2026-03-05T00:00:00Z')",
        )
        .bind(&adopted)
        .bind(id.to_string())
        .bind(&fee)
        .bind(&account)
        .execute(&pool)
        .await
        .expect("adopt the fee leg");

        let outcome = discard(&pool, &batch).await;

        assert_eq!(outcome.reverted_edits, 1);
        assert_eq!(outcome.removed_postings, 1, "the fee leg apply added");
        assert_eq!(outcome.other_batch_references_tombstoned, 1);
        let left: Vec<Provenance> = provenance(&pool).await;
        assert_eq!(left, vec![(adopted, Some(id.to_string()), None, None)]);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn later_apply_blocks_earlier_apply_discard(pool: SqlitePool) {
        let l = ledger(&pool).await;
        let id = purchase(&pool, &l).await;
        let original = find(&pool, &id).await;
        let first_sidecar = sidecar(&pool).await;
        let first = run(
            &pool,
            vec![split_fee(&handle(&first_sidecar, &id))],
            &first_sidecar,
        )
        .await
        .batch_id
        .expect("first batch");
        let second_sidecar = sidecar(&pool).await;
        // Moves money between the legs and adds none, so only the edit
        // record ties the second batch to the first.
        let refee = raw(
            Some(&handle(&second_sidecar, &id)),
            "Woolworths",
            &[
                ("Assets:Bank", dec!(-50.00)),
                ("Expenses:Food", dec!(40.00)),
                ("Expenses:Fees", dec!(10.00)),
            ],
        );
        let second_run = run(&pool, vec![refee], &second_sidecar).await;
        assert_eq!(second_run.refused, vec![]);
        let second = second_run.batch_id.expect("second batch");

        let blocked = ImportBatchService::new(pool.clone())
            .discard(&first, None)
            .await;

        let Err(BcError::DiscardBlocked { dependants, .. }) = blocked else {
            panic!("expected DiscardBlocked, got {blocked:?}");
        };
        let named: Vec<&ImportBatchId> = dependants.iter().map(|d| &d.batch_id).collect();
        assert_eq!(named, vec![&second]);
        assert_eq!(
            dependants
                .first()
                .map(|d| (d.postings, d.transactions, d.edited)),
            Some((0, 0, 1))
        );

        assert_eq!(discard(&pool, &second).await.reverted_edits, 1);
        assert_eq!(discard(&pool, &first).await.reverted_edits, 1);
        assert_eq!(json(&find(&pool, &id).await), json(&original));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn later_apply_delete_blocks_earlier_apply_discard(pool: SqlitePool) {
        ledger(&pool).await;
        let first_sidecar = sidecar(&pool).await;
        let first = run(&pool, vec![coles()], &first_sidecar)
            .await
            .batch_id
            .expect("first batch");
        let id = TransactionService::new(pool.clone())
            .list()
            .await
            .expect("list")
            .first()
            .map(|tx| tx.id().clone())
            .expect("created");
        let second_sidecar = sidecar(&pool).await;
        let mut doomed = coles();
        doomed.native = Some(
            NativeTransaction::builder()
                .handle(handle(&second_sidecar, &id))
                .delete(true)
                .build(),
        );
        let second_run = run(&pool, vec![doomed], &second_sidecar).await;
        assert_eq!(second_run.deleted, 1);
        let second = second_run.batch_id.expect("second batch");
        // The first batch's references now name the transaction only as
        // deleted, which is the branch the dependant check must follow.
        let live: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM transaction_sources \
             WHERE import_batch_id = ? AND transaction_id IS NOT NULL",
        )
        .bind(first.to_string())
        .fetch_one(&pool)
        .await
        .expect("count");
        assert_eq!(live, 0);

        let blocked = ImportBatchService::new(pool.clone())
            .discard(&first, None)
            .await;

        let Err(BcError::DiscardBlocked { dependants, .. }) = blocked else {
            panic!("expected DiscardBlocked, got {blocked:?}");
        };
        let named: Vec<(&ImportBatchId, usize, usize)> = dependants
            .iter()
            .map(|d| (&d.batch_id, d.postings, d.edited))
            .collect();
        assert_eq!(named, vec![(&second, 0, 1)]);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn statement_import_discard_blocked_by_apply_legs(pool: SqlitePool) {
        ledger(&pool).await;
        let imported = import_woolworths(&pool).await;
        let raw_statement: String = sqlx::query_scalar(
            "SELECT import_batch_id FROM transaction_sources WHERE transaction_id = ? LIMIT 1",
        )
        .bind(imported.id().to_string())
        .fetch_one(&pool)
        .await
        .expect("statement batch");
        let statement = raw_statement.parse::<ImportBatchId>().expect("batch id");
        let sidecar = sidecar(&pool).await;
        // The statement's legs stay as imported; apply adds a fee pair.
        let with_fee = raw(
            Some(&handle(&sidecar, imported.id())),
            "Woolworths",
            &[
                ("Assets:Bank", dec!(-50.00)),
                ("Expenses:Food", dec!(50.00)),
                ("Expenses:Fees", dec!(5.00)),
                ("Assets:Bank", dec!(-5.00)),
            ],
        );
        let apply = run(&pool, vec![with_fee], &sidecar)
            .await
            .batch_id
            .expect("apply batch");

        let blocked = ImportBatchService::new(pool.clone())
            .discard(&statement, None)
            .await;

        let Err(BcError::DiscardBlocked { dependants, .. }) = blocked else {
            panic!("expected DiscardBlocked, got {blocked:?}");
        };
        let named: Vec<(&ImportBatchId, usize, usize, usize)> = dependants
            .iter()
            .map(|d| (&d.batch_id, d.postings, d.transactions, d.edited))
            .collect();
        assert_eq!(named, vec![(&apply, 2, 1, 1)]);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn preview_matches_discard_counts(pool: SqlitePool) {
        let l = ledger(&pool).await;
        let untouched = purchase(&pool, &l).await;
        let tweaked = purchase(&pool, &l).await;
        let doomed = purchase(&pool, &l).await;
        let sidecar = sidecar(&pool).await;
        let applied = run(
            &pool,
            vec![
                split_fee(&handle(&sidecar, &untouched)),
                split_fee(&handle(&sidecar, &tweaked)),
                marked_deleted(&handle(&sidecar, &doomed)),
                coles(),
            ],
            &sidecar,
        )
        .await;
        assert_eq!(
            (applied.edited, applied.deleted, applied.created),
            (2, 1, 1)
        );
        TransactionService::new(pool.clone())
            .edit(with_description(
                &find(&pool, &tweaked).await,
                "Woolworths Metro",
            ))
            .await
            .expect("tweak");
        let batch = applied.batch_id.expect("a batch");
        let untouched_after = json(&find(&pool, &untouched).await);

        let previewed = ImportBatchService::new(pool.clone())
            .preview_discard(&batch)
            .await
            .expect("previews");

        assert_eq!(json(&find(&pool, &untouched).await), untouched_after);
        assert_eq!(count(&pool, "transactions").await, 3);
        let discarded = discard(&pool, &batch).await;
        assert_eq!(previewed, discarded);
        assert_eq!(
            (
                discarded.reverted_edits,
                discarded.kept_edits,
                discarded.restored_transactions,
                discarded.removed_transactions,
            ),
            (1, 1, 1, 1)
        );
        assert_eq!(count(&pool, "transactions").await, 3);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_handle_names_one_transaction_in_the_whole_ledger(pool: SqlitePool) {
        let l = ledger(&pool).await;
        let march: TransactionId = "transaction_01h455vb4pex5vsknk084xs02q"
            .parse()
            .expect("id");
        let april: TransactionId = "transaction_01h455vb4pex5vsknk084ys02q"
            .parse()
            .expect("id");
        purchase_as(&pool, &l, march.clone(), day()).await;
        purchase_as(&pool, &l, april, date(2026, 4, 4)).await;

        let march_only = RoundTripService::new(pool.clone())
            .export(
                &TransactionQuery {
                    date_until: Some(date(2026, 3, 31)),
                    ..TransactionQuery::default()
                },
                Level::Working,
            )
            .await
            .expect("export")
            .sidecar
            .expect("a working export has a sidecar");

        assert_eq!(march_only.entries.len(), 1);
        assert_eq!(handle(&march_only, &march), "xs02q");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_file_with_a_shorter_handle_than_exports_write_still_applies(pool: SqlitePool) {
        let l = ledger(&pool).await;
        let id = purchase(&pool, &l).await;
        let mut sidecar = sidecar(&pool).await;
        for entry in &mut sidecar.entries {
            entry.handle = "02q".to_owned();
        }

        let outcome = run(&pool, vec![split_fee("02q")], &sidecar).await;

        assert_eq!(outcome.edited, 1);
        assert_eq!(find(&pool, &id).await.postings().len(), 3);
    }
}
