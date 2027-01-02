//! Discarding an import batch: undoing one import run.
//!
//! A discarded batch is a run that never happened. Every reference it wrote is
//! hard-deleted — freeing its `(account_id, fingerprint, occurrence)` slot, the
//! opposite of the tombstone a deleted leg leaves — every posting it created
//! goes with them, every transaction left holding no postings goes too, and
//! every tag it created goes unless something else has since named it: a
//! membership added by hand or by a later run, a budget filter, or a child tag
//! that stays. A tag the user renamed but never applied is not recognised as
//! curated and goes with the run. Only a posting the run *adopted* survives,
//! losing its provenance.
//!
//! The run's account declarations are taken back the same way. Every account
//! it created goes unless something else has since named it, and every field
//! it filled on an existing account is cleared unless the user has since
//! changed it.
//!
//! The work is driven by the reference rows, never by the batch's recorded
//! counts, so a run that aborted before recording anything discards exactly as
//! correctly as one that completed.
//!
//! An orphan the batch wrote, left behind when the user deleted its whole
//! transaction, is freed along with the batch's tombstones.
//!
//! A batch a later run built on is refused. When a later, undiscarded batch
//! owns a live leg on a transaction this batch owns a live leg on, removing
//! this batch's leg would leave the later one describing money from nowhere;
//! the error names the later batches, newest first, which is the order to
//! discard them in. A later run that merely *adopted* one of this batch's
//! legs is no dependant: its reference becomes a tombstone, which the outcome
//! reports.
//!
//! The run's edits are taken back too. A transaction it edited is restored to
//! its state before the run, but only while it still equals the state the run
//! left it in, reconciliation included; one changed, reconciled or deleted
//! since is left as it is, and so are the legs the run added to it, which
//! merely lose their provenance. A transaction it deleted is restored with its
//! own IDs, and its source references reattach. A later apply that edited a
//! transaction this batch created or edited is a dependant too.
//!
//! An import run edits only by filling metadata (see
//! [`crate::import::fill`]). Its discard removes the entries it added that are
//! certainly still there, whatever else has changed since. Such a fill
//! therefore blocks nothing but the discard of an apply that edited the
//! same transaction, which restores that transaction whole.

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::collections::HashSet;
use std::path::Path;
use std::path::PathBuf;

use bc_models::ImportBatchId;
use bc_models::Transaction;
use bc_models::TransactionId;
use jiff::Timestamp;
use sqlx::SqlitePool;

use crate::BcError;
use crate::BcResult;
use crate::DeleteMode;
use crate::TransactionService;
use crate::events::insert_event;
use crate::import::fill;
use crate::roundtrip::apply::APPLY;
use crate::roundtrip::plan::unchanged_since;
use crate::transaction::parse_stored_id;

/// What a discard removed.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// The batch that was discarded.
    pub batch_id: ImportBatchId,
    /// Postings deleted because the run had created them.
    pub removed_postings: usize,
    /// Transactions deleted because the discard left them with no postings,
    /// and the reversals of those transactions.
    pub removed_transactions: usize,
    /// References removed from postings the run adopted rather than created.
    /// Those postings still stand.
    pub detached_adopted: usize,
    /// Tombstoned references removed, freeing their occurrence slots. An
    /// orphan of a deleted transaction counts here too: it names no posting
    /// either.
    pub freed_tombstones: usize,
    /// Any other reference that went with a deleted transaction: one this
    /// batch did not own, whether it belonged to another run or was attached
    /// with no batch at all (via the public `SourceService::attach`).
    pub other_batch_references_removed: usize,
    /// Any other reference left naming a posting this discard deleted, whose
    /// transaction survived. It becomes a tombstone rather than going away, so
    /// unlike [`Self::other_batch_references_removed`] it keeps its slot.
    pub other_batch_references_tombstoned: usize,
    /// Of [`Self::removed_postings`], those whose account, amount or commodity
    /// no longer matched the reference describing them — the user had edited
    /// them.
    pub edited_postings: usize,
    /// Of [`Self::removed_postings`], those in a transaction the user had
    /// reconciled against a statement.
    pub reconciled_postings: usize,
    /// Of [`Self::removed_postings`], those in a transaction the user had
    /// flagged for review. Counted apart from [`Self::reconciled_postings`]:
    /// losing a flag and losing a statement confirmation are different losses.
    pub flagged_postings: usize,
    /// Tags the run created that nothing else names, deleted with it.
    pub removed_tags: usize,
    /// Tags the run created that have since been applied elsewhere — by hand,
    /// by a later run, as a budget filter, or as the parent of a kept tag —
    /// and therefore stay.
    pub kept_tags: usize,
    /// Accounts the run created that nothing else names, deleted with it.
    pub removed_accounts: usize,
    /// Accounts the run created that something else has since come to name —
    /// a posting, a child account, a later run's fill, or any other row
    /// pointing at the account — and therefore stay as they are.
    pub kept_accounts: usize,
    /// Fields the run filled on existing accounts that still held its value,
    /// cleared back to empty. A field changed since the run keeps the change.
    pub reverted_fields: usize,
    /// Transactions the run edited that still stood as it left them, restored
    /// to their state before it.
    pub reverted_edits: usize,
    /// Transactions the run edited that someone has since changed, reconciled
    /// or deleted, left as they are.
    pub kept_edits: usize,
    /// Postings the run added to the [`Self::kept_edits`], which stay with
    /// them, losing their provenance.
    pub kept_added_postings: usize,
    /// Transactions the run deleted, restored with their own IDs and source
    /// references.
    pub restored_transactions: usize,
}

/// A later batch that owns legs on a batch's transactions, or edited or
/// deleted one the batch created or edited, blocking its discard.
///
/// Re-exported from the crate root as [`crate::DiscardDependant`].
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dependant {
    /// The later batch.
    pub batch_id: ImportBatchId,
    /// Its importer, for the diagnostic.
    pub importer: String,
    /// When it started; later than the blocked batch by construction.
    pub started_at: Timestamp,
    /// Live postings it owns on the blocked batch's transactions; zero when
    /// it only edited or deleted them.
    pub postings: usize,
    /// Distinct transactions of the blocked batch that it owns those legs on.
    pub transactions: usize,
    /// Distinct transactions of the blocked batch that it edited or deleted,
    /// whether or not it also owns legs on them.
    pub edited: usize,
}

/// One discard: what it did, when, and the backup taken before it.
///
/// Re-exported from the crate root as [`crate::DiscardRecord`].
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// What the discard removed.
    pub outcome: Outcome,
    /// When the batch was discarded.
    pub discarded_at: Timestamp,
    /// The backup taken just before the discard, when one was.
    pub snapshot: Option<PathBuf>,
}

/// Discards an import batch.
///
/// # Arguments
///
/// * `pool` - A SQLite connection pool connected to the BorrowChecker database.
/// * `id` - The batch to discard.
/// * `snapshot` - The backup the caller took first, recorded on the event;
///   `None` when it took none.
///
/// # Returns
///
/// The [`Record`] of the discard, as [`records`] reads it back.
///
/// # Errors
///
/// Returns [`BcError::NotFound`] if no batch with that ID exists,
/// [`BcError::InvalidInput`] if it has already been discarded,
/// [`BcError::DiscardBlocked`] if a later batch owns legs on its transactions
/// or edited or deleted one it created or edited,
/// [`BcError::BadData`] if a count exceeds `u64`, a stored timestamp will not
/// parse or a recorded commodity list is not a JSON list of strings, and
/// [`BcError::Database`] on any query failure.
pub(crate) async fn discard(
    pool: &SqlitePool,
    id: &ImportBatchId,
    snapshot: Option<&Path>,
) -> BcResult<Record> {
    let mut db_tx = pool.begin().await?;
    let outcome = undo(&mut db_tx, &TransactionService::new(pool.clone()), id).await?;

    let discarded_at = Timestamp::now();
    sqlx::query("UPDATE import_batches SET discarded_at = ? WHERE id = ?")
        .bind(discarded_at.to_string())
        .bind(id.to_string())
        .execute(&mut *db_tx)
        .await?;

    insert_event(&event_for(&outcome, snapshot)?, &mut db_tx).await?;
    db_tx.commit().await?;

    tracing::info!(
        batch_id = %id,
        removed_postings = outcome.removed_postings,
        removed_transactions = outcome.removed_transactions,
        detached_adopted = outcome.detached_adopted,
        freed_tombstones = outcome.freed_tombstones,
        other_batch_references_removed = outcome.other_batch_references_removed,
        other_batch_references_tombstoned = outcome.other_batch_references_tombstoned,
        edited_postings = outcome.edited_postings,
        reconciled_postings = outcome.reconciled_postings,
        flagged_postings = outcome.flagged_postings,
        removed_tags = outcome.removed_tags,
        kept_tags = outcome.kept_tags,
        removed_accounts = outcome.removed_accounts,
        kept_accounts = outcome.kept_accounts,
        reverted_fields = outcome.reverted_fields,
        reverted_edits = outcome.reverted_edits,
        kept_edits = outcome.kept_edits,
        kept_added_postings = outcome.kept_added_postings,
        restored_transactions = outcome.restored_transactions,
        "import batch discarded"
    );
    Ok(Record {
        outcome,
        discarded_at,
        snapshot: snapshot.map(Path::to_path_buf),
    })
}

/// Reports what [`discard`] would do to a batch, and does none of it.
///
/// Runs the discard's own body in a transaction it rolls back. The outcome
/// is therefore the one a discard started now would report, and every
/// refusal matches [`discard`]'s.
///
/// # Arguments
///
/// * `pool` - A SQLite connection pool connected to the BorrowChecker database.
/// * `id` - The batch to preview.
///
/// # Returns
///
/// The [`Outcome`] the discard would report.
///
/// # Errors
///
/// As [`discard`].
pub(crate) async fn preview(pool: &SqlitePool, id: &ImportBatchId) -> BcResult<Outcome> {
    let mut db_tx = pool.begin().await?;
    let outcome = undo(&mut db_tx, &TransactionService::new(pool.clone()), id).await?;
    db_tx.rollback().await?;
    Ok(outcome)
}

/// The body [`discard`] and [`preview`] share: every deletion and reversal a
/// discard makes, without marking the batch or appending the event.
///
/// # Arguments
///
/// * `db_tx` - The open transaction the work runs in.
/// * `transactions` - Writes the restored transactions.
/// * `id` - The batch to undo.
///
/// # Returns
///
/// What the work removed.
///
/// # Errors
///
/// As [`discard`].
async fn undo(
    db_tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    transactions: &TransactionService,
    id: &ImportBatchId,
) -> BcResult<Outcome> {
    let id_str = id.to_string();

    ensure_discardable(db_tx, id).await?;
    let recorded = Recorded::read(db_tx, &id_str).await?;
    // Before the plan, so the legs the run added to a kept edit are detached
    // rather than deleted with the run's own postings.
    let detached = detach_kept(db_tx, &id_str, &recorded.kept).await?;
    let mut plan = Plan::read(db_tx, &id_str).await?;
    plan.detached_adopted = plan.detached_adopted.saturating_add(detached.adopted);
    plan.freed_tombstones = plan.freed_tombstones.saturating_add(detached.tombstones);
    // Before the restore: reverting an edit deletes the legs the run added to
    // it, and `ON DELETE SET NULL` would blank another reference on one of
    // them before it could be found.
    let collateral = collateral_references(&mut *db_tx, &id_str, &plan.owned_postings).await?;
    // Restoring an edit drops the legs the run added to it, which the plan
    // has already counted as removed postings.
    recorded.restore(db_tx, transactions).await?;

    let conn: &mut sqlx::SqliteConnection = db_tx;
    // Counted while the rows still exist: each compares a posting against the
    // reference describing it, and the references are about to be deleted.
    let edits = count_edits(&mut *conn, &id_str).await?;

    // Free the slots first. Deleting the postings first would only make the
    // ON DELETE SET NULL clause churn rows that are about to vanish.
    sqlx::query("DELETE FROM transaction_sources WHERE import_batch_id = ?")
        .bind(&id_str)
        .execute(&mut *conn)
        .await?;

    delete_postings(&mut *conn, &plan.owned_postings).await?;
    let swept = sweep_empty_transactions(&mut *conn, &plan.touched).await?;
    renumber_positions(&mut *conn, &swept.survivors).await?;
    // Before the tags, so a tag that reached a reversal only through a removed
    // leg no longer counts as named.
    refresh_survivors(&mut *conn, &swept.survivors).await?;
    // After the postings and transactions, so a membership that went with them
    // no longer counts as naming the tag.
    let reversed = reverse_tags(&mut *conn, &id_str).await?;
    // After the postings and tags, for the same reason: a posting or tag
    // membership that went with the run no longer counts as naming an account.
    let accounts = reverse_accounts(&mut *conn, &id_str).await?;
    sqlx::query("DELETE FROM import_batch_edits WHERE import_batch_id = ?")
        .bind(&id_str)
        .execute(&mut *conn)
        .await?;

    let reverted_fills = recorded.fills.iter().filter(|fill| fill.complete).count();
    Ok(Outcome {
        batch_id: id.clone(),
        removed_postings: plan.owned_postings.len(),
        removed_transactions: swept.removed_transactions,
        detached_adopted: plan.detached_adopted,
        freed_tombstones: plan.freed_tombstones,
        other_batch_references_removed: swept.other_batch_references_removed,
        other_batch_references_tombstoned: count_surviving(&mut *conn, &collateral).await?,
        edited_postings: edits.edited,
        reconciled_postings: edits.reconciled,
        flagged_postings: edits.flagged,
        removed_tags: reversed.removed,
        kept_tags: reversed.kept,
        removed_accounts: accounts.removed,
        kept_accounts: accounts.kept,
        reverted_fields: accounts.reverted_fields,
        reverted_edits: recorded.revert.len().saturating_add(reverted_fills),
        kept_edits: recorded
            .kept
            .len()
            .saturating_add(recorded.fills.len().saturating_sub(reverted_fills))
            .saturating_add(recorded.gone_fills),
        kept_added_postings: detached.added,
        restored_transactions: recorded.deleted.len(),
    })
}

/// Checks that a batch exists, has not already been discarded, and has no
/// later batch built on it.
///
/// A batch that does not exist cannot be discarded, and one already discarded
/// must not be discarded again: the second run would find no references and
/// silently report having removed nothing. One a later run added legs to is
/// refused so that run's legs are not left without their funding side, and
/// one a later run edited is refused so that run's edit is taken back first;
/// see the module doc.
///
/// # Arguments
///
/// * `conn` - An open SQLite connection or transaction.
/// * `id` - The batch being discarded, both for the lookup and the error
///   messages. Taking one value rather than an ID and a pre-rendered string
///   leaves no way for the row checked and the batch named to disagree.
///
/// # Errors
///
/// Returns [`BcError::NotFound`] if no batch with that ID exists,
/// [`BcError::InvalidInput`] if it has already been discarded,
/// [`BcError::DiscardBlocked`] if a later batch owns legs on its transactions
/// or edited or deleted one it created or edited,
/// [`BcError::BadData`] if a stored timestamp or ID will not parse, and
/// [`BcError::Database`] on query failure.
pub(crate) async fn ensure_discardable(
    conn: &mut sqlx::SqliteConnection,
    id: &ImportBatchId,
) -> BcResult<()> {
    let id_str = id.to_string();
    let existing: Option<(Option<String>, String)> =
        sqlx::query_as("SELECT discarded_at, started_at FROM import_batches WHERE id = ?")
            .bind(&id_str)
            .fetch_optional(&mut *conn)
            .await?;
    let started_at = match existing {
        None => return Err(BcError::NotFound(format!("import batch {id}"))),
        Some((Some(_), _)) => return Err(already_discarded_error(id)),
        Some((None, raw)) => parse_timestamp(&raw)?,
    };

    let dependants = dependants(conn, &id_str, started_at).await?;
    if dependants.is_empty() {
        Ok(())
    } else {
        Err(BcError::DiscardBlocked {
            batch: id.clone(),
            dependants,
        })
    }
}

/// Finds the later, undiscarded batches built on this one: those that own
/// live legs on transactions this batch owns live legs on, and those that
/// edited or deleted a transaction this batch created or edited.
///
/// A later import that filled metadata counts only against an apply that
/// edited the same transaction, whose discard needs it as that apply left it.
/// Every other discard works around a fill.
///
/// A transaction this batch created is one it owns a leg on, live or not;
/// a leg's transaction may since have been deleted, leaving the reference
/// an orphan.
///
/// The ordering runs in Rust rather than SQL: `started_at` is stored as text
/// with a fractional second only when it is non-zero, so `2026-01-01T00:00:00Z`
/// sorts *after* `2026-01-01T00:00:00.5Z` as a string.
///
/// # Arguments
///
/// * `conn` - An open SQLite connection or transaction.
/// * `id_str` - The batch's ID as stored.
/// * `started_at` - When that batch started; only batches started after it
///   count.
///
/// # Returns
///
/// The dependants, newest first.
///
/// # Errors
///
/// Returns [`BcError::Database`] on query failure and [`BcError::BadData`] if
/// a stored ID or timestamp will not parse.
async fn dependants(
    conn: &mut sqlx::SqliteConnection,
    id_str: &str,
    started_at: Timestamp,
) -> BcResult<Vec<Dependant>> {
    /// A later batch's legs and transactions, as found so far.
    struct Found {
        importer: String,
        started_at: String,
        postings: BTreeSet<String>,
        transactions: BTreeSet<String>,
        edited: BTreeSet<String>,
    }

    // Self-join on the transaction: a leg this batch owns beside a live leg
    // another live batch owns.
    let legs: Vec<(String, String, String, String, String)> = sqlx::query_as(
        "SELECT DISTINCT b.id, b.importer, b.started_at, theirs.id, theirs.transaction_id \
         FROM transaction_sources mine \
         JOIN transaction_sources theirs ON theirs.transaction_id = mine.transaction_id \
         JOIN import_batches b ON b.id = theirs.import_batch_id \
         WHERE mine.import_batch_id = ?1 \
           AND mine.owns_posting = 1 AND mine.posting_id IS NOT NULL \
           AND theirs.import_batch_id <> ?1 \
           AND theirs.owns_posting = 1 AND theirs.posting_id IS NOT NULL \
           AND b.discarded_at IS NULL",
    )
    .bind(id_str)
    .fetch_all(&mut *conn)
    .await?;
    let edits: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT b.id, b.importer, b.started_at, e.transaction_id \
         FROM import_batch_edits e \
         JOIN import_batches b ON b.id = e.import_batch_id \
         WHERE e.import_batch_id <> ?1 AND b.discarded_at IS NULL \
           AND ((b.importer = ?2 AND e.transaction_id IN ( \
                   SELECT COALESCE(transaction_id, deleted_transaction_id) \
                   FROM transaction_sources \
                   WHERE import_batch_id = ?1 AND owns_posting = 1)) \
                OR ((b.importer = ?2 \
                     OR (SELECT importer FROM import_batches WHERE id = ?1) = ?2) \
                    AND e.transaction_id IN ( \
                        SELECT transaction_id FROM import_batch_edits \
                        WHERE import_batch_id = ?1)))",
    )
    .bind(id_str)
    .bind(APPLY)
    .fetch_all(conn)
    .await?;

    let mut found: BTreeMap<String, Found> = BTreeMap::new();
    let rows = legs
        .into_iter()
        .map(|(batch, importer, started, leg, tx)| (batch, importer, started, Some(leg), tx))
        .chain(
            edits
                .into_iter()
                .map(|(batch, importer, started, tx)| (batch, importer, started, None, tx)),
        );
    for (batch, importer, started, leg, tx) in rows {
        let entry = found.entry(batch).or_insert_with(|| Found {
            importer,
            started_at: started,
            postings: BTreeSet::new(),
            transactions: BTreeSet::new(),
            edited: BTreeSet::new(),
        });
        if let Some(posting) = leg {
            entry.postings.insert(posting);
            entry.transactions.insert(tx);
        } else {
            entry.edited.insert(tx);
        }
    }

    let mut out = Vec::new();
    for (raw_id, entry) in found {
        let other_started = parse_timestamp(&entry.started_at)?;
        if other_started <= started_at {
            continue;
        }
        out.push(Dependant {
            batch_id: raw_id
                .parse::<ImportBatchId>()
                .map_err(|e| BcError::BadData(e.to_string()))?,
            importer: entry.importer,
            started_at: other_started,
            postings: entry.postings.len(),
            transactions: entry.transactions.len(),
            edited: entry.edited.len(),
        });
    }
    out.sort_by_key(|d| std::cmp::Reverse(d.started_at));
    Ok(out)
}

/// Parses a stored timestamp.
///
/// # Arguments
///
/// * `raw` - The column value.
///
/// # Returns
///
/// The timestamp.
///
/// # Errors
///
/// Returns [`BcError::BadData`] if it will not parse.
fn parse_timestamp(raw: &str) -> BcResult<Timestamp> {
    raw.parse::<Timestamp>()
        .map_err(|e| BcError::BadData(e.to_string()))
}

/// Builds the error for a batch that has already been discarded.
///
/// This is the single source of that error's text. [`ensure_discardable`] is
/// the only caller, so both the predicate (has this batch already been
/// discarded?) and its message live in core; nothing outside this crate
/// decides when the error fires. [`crate::ImportBatchService::ensure_discardable`]
/// exposes the same check as a cheap short-circuit `bc-cli`'s `execute_discard`
/// can run before it pays for a snapshot — [`ensure_discardable`] here remains
/// the authoritative guard, run again inside `discard`'s transaction.
///
/// # Arguments
///
/// * `id` - The batch that has already been discarded.
///
/// # Returns
///
/// A [`BcError::InvalidInput`] naming the batch.
#[must_use = "constructs the already-discarded error without raising it"]
fn already_discarded_error(id: &ImportBatchId) -> BcError {
    BcError::InvalidInput(format!("import batch {id} has already been discarded"))
}

/// What the batch's reference rows say the discard has to do.
struct Plan {
    /// Postings the run created, which go with their references.
    owned_postings: Vec<String>,
    /// References on postings the run adopted; those postings stay.
    detached_adopted: usize,
    /// References whose posting the user had already deleted, orphans
    /// included.
    freed_tombstones: usize,
    /// Every transaction the batch's references name, in a deterministic order.
    touched: BTreeSet<String>,
}

impl Plan {
    /// Reads a batch's references and sorts them into a [`Plan`].
    ///
    /// # Arguments
    ///
    /// * `conn` - An open SQLite connection or transaction.
    /// * `id_str` - The batch's ID as stored.
    ///
    /// # Returns
    ///
    /// The [`Plan`] describing what the discard must remove.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Database`] on query failure.
    async fn read(conn: &mut sqlx::SqliteConnection, id_str: &str) -> BcResult<Self> {
        let refs: Vec<(Option<String>, bool, Option<String>)> = sqlx::query_as(
            "SELECT posting_id, owns_posting, transaction_id \
             FROM transaction_sources WHERE import_batch_id = ?",
        )
        .bind(id_str)
        .fetch_all(conn)
        .await?;

        let mut plan = Self {
            owned_postings: Vec::new(),
            detached_adopted: 0,
            freed_tombstones: 0,
            touched: BTreeSet::new(),
        };
        for (posting_id, owns_posting, transaction_id) in refs {
            // An orphan's transaction is already gone: nothing to sweep or
            // renumber, only its slot to free.
            if let Some(live) = transaction_id {
                plan.touched.insert(live);
            }
            match posting_id {
                // A tombstone: the leg is already gone, only its slot remains.
                None => plan.freed_tombstones = plan.freed_tombstones.saturating_add(1),
                Some(posting) if owns_posting => plan.owned_postings.push(posting),
                Some(_) => plan.detached_adopted = plan.detached_adopted.saturating_add(1),
            }
        }
        Ok(plan)
    }
}

// MARK: Edits

/// Recorded `(source_ref_id, posting_id)` pairs, as stored.
type Links = Vec<(String, String)>;

/// The batch's edit records, sorted by what the discard does with each.
struct Recorded {
    /// Edited transactions still as the run left them: each one's stored
    /// state, its state before the run, and each source reference on a leg
    /// the run removed with the posting it named then.
    revert: Vec<(Transaction, Transaction, Links)>,
    /// Edited transactions changed or deleted since, and deleted reversals
    /// whose original is gone, which stay as they are.
    kept: Vec<String>,
    /// Deleted transactions as they stood before the run, with each source
    /// reference and the posting it named then.
    deleted: Vec<(Transaction, Links)>,
    /// The metadata an import run filled, to take back.
    fills: Vec<fill::Reversal>,
    /// Filled transactions that no longer exist.
    gone_fills: usize,
}

impl Recorded {
    /// Reads a batch's `import_batch_edits` rows and sorts them against the
    /// transactions as now stored.
    ///
    /// An apply's edit is reverted only while the stored transaction equals
    /// the state the run left it in: content, posting IDs and reconciliation.
    /// An import's fill is taken back entry by entry, where the event log
    /// shows that the entry is still the one it added.
    ///
    /// # Arguments
    ///
    /// * `conn` - An open SQLite connection or transaction.
    /// * `id_str` - The batch's ID as stored.
    ///
    /// # Returns
    ///
    /// The sorted records.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Serialisation`] if a recorded state will not decode,
    /// and [`BcError::Database`] or [`BcError::BadData`] if a stored
    /// transaction will not load.
    async fn read(conn: &mut sqlx::SqliteConnection, id_str: &str) -> BcResult<Self> {
        let rows: Vec<(String, Option<String>, String)> = sqlx::query_as(
            "SELECT before, after, source_links FROM import_batch_edits \
             WHERE import_batch_id = ? ORDER BY transaction_id",
        )
        .bind(id_str)
        .fetch_all(&mut *conn)
        .await?;

        let importer: Option<String> =
            sqlx::query_scalar("SELECT importer FROM import_batches WHERE id = ?")
                .bind(id_str)
                .fetch_optional(&mut *conn)
                .await?;
        let applied = importer.as_deref() == Some(APPLY);

        let mut out = Self {
            revert: Vec::new(),
            kept: Vec::new(),
            deleted: Vec::new(),
            fills: Vec::new(),
            gone_fills: 0,
        };
        let renamed = fill::renamed_keys(&mut *conn).await?;
        for (raw_before, raw_after, raw_links) in rows {
            let before: Transaction = serde_json::from_str(&raw_before)?;
            let links: Links = serde_json::from_str(&raw_links)?;
            let Some(after_json) = raw_after else {
                out.deleted.push((before, links));
                continue;
            };
            let after: Transaction = serde_json::from_str(&after_json)?;
            match TransactionService::find_in(&mut *conn, before.id()).await {
                Ok(current) if !applied => {
                    out.fills.push(
                        fill::Reversal::read(&mut *conn, &renamed, current, &before, &after_json)
                            .await?,
                    );
                }
                Err(BcError::NotFound(_)) if !applied => {
                    out.gone_fills = out.gone_fills.saturating_add(1);
                }
                Ok(current) if unchanged_since(&current, &after) => {
                    out.revert.push((current, before, links));
                }
                Ok(_) | Err(BcError::NotFound(_)) => out.kept.push(before.id().to_string()),
                Err(other) => return Err(other),
            }
        }

        // A reversal is derived from its original, so one whose original is
        // neither stored nor restored has nothing to mirror and stays deleted.
        let restored: HashSet<TransactionId> = out
            .deleted
            .iter()
            .map(|(before, _links)| before.id().clone())
            .collect();
        let mut deleted = Vec::with_capacity(out.deleted.len());
        for (before, links) in std::mem::take(&mut out.deleted) {
            let orphaned = match before.reverses() {
                Some(original) if !restored.contains(original) => {
                    let stored: Option<i64> =
                        sqlx::query_scalar("SELECT 1 FROM transactions WHERE id = ?")
                            .bind(original.to_string())
                            .fetch_optional(&mut *conn)
                            .await?;
                    stored.is_none()
                }
                _ => false,
            };
            if orphaned {
                out.kept.push(before.id().to_string());
            } else {
                deleted.push((before, links));
            }
        }
        out.deleted = deleted;
        Ok(out)
    }

    /// Takes back each fill, writes each reverted edit's state before the run,
    /// and re-inserts each deleted transaction with its source references
    /// reattached. A deleted reversal goes back after its original and is then rebuilt from it, as
    /// the original may have changed since the run.
    ///
    /// A revert replaces the projection with the earlier postings and IDs,
    /// then writes the earlier reconciliation unchecked: it is a state the
    /// transaction was recorded in. Both append the usual edit events.
    ///
    /// A revert re-inserts the legs the run removed, and the references on
    /// them name their postings again. A delete kept every reference of the
    /// transaction as an orphan, the live ones and the tombstones alike, so
    /// all of them reattach, and the live ones name their postings again.
    ///
    /// # Arguments
    ///
    /// * `db_tx` - The open transaction the discard runs in.
    /// * `transactions` - Writes the restored transactions.
    ///
    /// # Errors
    ///
    /// Returns [`BcError`] on database failure.
    async fn restore(
        &self,
        db_tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        transactions: &TransactionService,
    ) -> BcResult<()> {
        for fill in &self.fills {
            fill.write(db_tx).await?;
        }
        for (current, before, links) in &self.revert {
            // The warnings are advisory checks on `before`, a state the
            // ledger already held; the discard reports none of them.
            transactions.apply_edit(db_tx, current, before).await?;
            relink(db_tx, &before.id().to_string(), links).await?;
            let written = TransactionService::find_in(db_tx, before.id()).await?;
            TransactionService::set_reconciliation_in_tx(db_tx, &written, before.reconciliation())
                .await?;
        }
        // An original goes back before its reversals, which reference it.
        let (originals, reversals): (Vec<_>, Vec<_>) = self
            .deleted
            .iter()
            .partition(|(before, _links)| before.reverses().is_none());
        for (before, links) in originals.into_iter().chain(reversals) {
            transactions.create_in_tx(db_tx, before.clone()).await?;
            let id = before.id().to_string();
            sqlx::query(
                "UPDATE transaction_sources \
                 SET transaction_id = ?1, deleted_transaction_id = NULL \
                 WHERE deleted_transaction_id = ?1",
            )
            .bind(&id)
            .execute(&mut **db_tx)
            .await?;
            relink(db_tx, &id, links).await?;
        }
        let mut rebuilt: Vec<&TransactionId> = Vec::new();
        for original in self
            .deleted
            .iter()
            .filter_map(|(before, _links)| before.reverses())
        {
            if !rebuilt.contains(&original) {
                crate::reversal::refresh_reversals(db_tx, original).await?;
                rebuilt.push(original);
            }
        }
        Ok(())
    }
}

/// Points each recorded source reference on `transaction_id` back at the
/// posting it named before the run removed that posting.
///
/// # Arguments
///
/// * `db_tx` - The open transaction the discard runs in.
/// * `transaction_id` - The restored transaction, as stored.
/// * `links` - Each reference and the posting it named.
///
/// # Errors
///
/// Returns [`BcError::Database`] on update failure.
async fn relink(
    db_tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    transaction_id: &str,
    links: &[(String, String)],
) -> BcResult<()> {
    for (source, posting) in links {
        sqlx::query(
            "UPDATE transaction_sources SET posting_id = ? WHERE id = ? AND transaction_id = ?",
        )
        .bind(posting)
        .bind(source)
        .bind(transaction_id)
        .execute(&mut **db_tx)
        .await?;
    }
    Ok(())
}

/// The batch's references removed from kept edits.
struct Detached {
    /// Those naming a posting the run added, which stays.
    added: usize,
    /// Those naming a posting the run adopted, which stays.
    adopted: usize,
    /// Tombstones, whose slots are freed.
    tombstones: usize,
}

/// Removes the batch's references from each transaction a kept edit names.
///
/// The legs the run added to such a transaction stay with it, so they lose
/// their provenance instead of going with the run.
///
/// # Arguments
///
/// * `conn` - An open SQLite connection or transaction.
/// * `id_str` - The batch's ID as stored.
/// * `kept` - The transactions left as they are.
///
/// # Returns
///
/// How many references were removed, by kind.
///
/// # Errors
///
/// Returns [`BcError::Database`] on query or delete failure.
async fn detach_kept(
    conn: &mut sqlx::SqliteConnection,
    id_str: &str,
    kept: &[String],
) -> BcResult<Detached> {
    let mut out = Detached {
        added: 0,
        adopted: 0,
        tombstones: 0,
    };
    for transaction_id in kept {
        let (added, adopted, tombstones): (i64, i64, i64) = sqlx::query_as(
            "SELECT COALESCE(SUM(posting_id IS NOT NULL AND owns_posting = 1), 0), \
                    COALESCE(SUM(posting_id IS NOT NULL AND owns_posting = 0), 0), \
                    COUNT(*) - COUNT(posting_id) \
             FROM transaction_sources WHERE import_batch_id = ? AND transaction_id = ?",
        )
        .bind(id_str)
        .bind(transaction_id)
        .fetch_one(&mut *conn)
        .await?;
        sqlx::query(
            "DELETE FROM transaction_sources WHERE import_batch_id = ? AND transaction_id = ?",
        )
        .bind(id_str)
        .bind(transaction_id)
        .execute(&mut *conn)
        .await?;
        out.added = out.added.saturating_add(to_usize(added));
        out.adopted = out.adopted.saturating_add(to_usize(adopted));
        out.tombstones = out.tombstones.saturating_add(to_usize(tombstones));
    }
    Ok(out)
}

/// Curation the discard is about to destroy, counted per posting.
struct Edits {
    /// Postings that no longer agree with the reference describing them.
    edited: usize,
    /// Postings in a transaction reconciled against a statement.
    reconciled: usize,
    /// Postings in a transaction flagged for review.
    flagged: usize,
}

/// Counts the batch's own postings the user has since edited, reconciled or
/// flagged.
///
/// A posting is "edited" when it no longer agrees with the reference describing
/// it: the reference records what the document said and never moves, so a
/// corrected amount or a recategorisation shows up as a disagreement.
///
/// A NULL on the reference is not a disagreement. It means the document stated
/// no amount, and an elided leg is then given the document's residual at import
/// time — so a naive null-safe comparison reports every such leg as edited by a
/// user who never touched it. Only a reference that recorded a value can
/// evidence a change to it; `IS NOT` still catches a value the user has since
/// cleared.
///
/// Reconciled and flagged are counted apart. Both mean the user did something
/// deliberate to the transaction, but only the first means it was confirmed
/// against a statement, and the report says so in those words.
///
/// # Arguments
///
/// * `conn` - An open SQLite connection or transaction.
/// * `id_str` - The batch's ID as stored.
///
/// # Returns
///
/// The [`Edits`] the discard is about to destroy.
///
/// # Errors
///
/// Returns [`BcError::Database`] on query failure.
async fn count_edits(conn: &mut sqlx::SqliteConnection, id_str: &str) -> BcResult<Edits> {
    let edited: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM transaction_sources s \
         JOIN postings p ON p.id = s.posting_id \
         WHERE s.import_batch_id = ? AND s.owns_posting = 1 \
           AND (p.account_id <> s.account_id \
                OR (s.amount IS NOT NULL AND p.amount IS NOT s.amount) \
                OR (s.commodity IS NOT NULL AND p.commodity IS NOT s.commodity))",
    )
    .bind(id_str)
    .fetch_one(&mut *conn)
    .await?;

    let reconciled = count_by_reconciliation(&mut *conn, id_str, "reconciled").await?;
    let flagged = count_by_reconciliation(conn, id_str, "flagged").await?;

    Ok(Edits {
        edited: to_usize(edited),
        reconciled,
        flagged,
    })
}

/// Counts the batch's own postings sitting in a transaction in the given
/// reconciliation state.
///
/// # Arguments
///
/// * `conn` - An open SQLite connection or transaction.
/// * `id_str` - The batch's ID as stored.
/// * `state` - The stored `reconciliation` value to match.
///
/// # Returns
///
/// The number of the batch's own postings in that state.
///
/// # Errors
///
/// Returns [`BcError::Database`] on query failure.
async fn count_by_reconciliation(
    conn: &mut sqlx::SqliteConnection,
    id_str: &str,
    state: &str,
) -> BcResult<usize> {
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM transaction_sources s \
         JOIN postings p ON p.id = s.posting_id \
         JOIN transactions t ON t.id = p.transaction_id \
         WHERE s.import_batch_id = ? AND s.owns_posting = 1 \
           AND t.reconciliation = ?",
    )
    .bind(id_str)
    .bind(state)
    .fetch_one(conn)
    .await?;

    Ok(to_usize(count))
}

/// Deletes the given postings and their tag memberships.
///
/// `posting_tags` does not cascade from `postings`, so it goes explicitly.
/// sqlx cannot bind a list, so these run per ID, as elsewhere in the crate.
///
/// # Arguments
///
/// * `conn` - An open SQLite connection or transaction.
/// * `posting_ids` - The postings to delete.
///
/// # Errors
///
/// Returns [`BcError::Database`] on delete failure.
async fn delete_postings(
    conn: &mut sqlx::SqliteConnection,
    posting_ids: &[String],
) -> BcResult<()> {
    for posting_id in posting_ids {
        sqlx::query("DELETE FROM posting_tags WHERE posting_id = ?")
            .bind(posting_id)
            .execute(&mut *conn)
            .await?;
        sqlx::query("DELETE FROM posting_metadata WHERE posting_id = ?")
            .bind(posting_id)
            .execute(&mut *conn)
            .await?;
        sqlx::query("DELETE FROM postings WHERE id = ?")
            .bind(posting_id)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

/// Collects the references of other batches, or of none, still naming a
/// posting the discard is about to remove. Those on a swept transaction go
/// with it; the rest are still there afterwards, as tombstones.
///
/// Read before any posting goes, a restored edit's dropped legs included,
/// because afterwards `ON DELETE SET NULL` has blanked the link that
/// identifies them and they are indistinguishable from tombstones that were
/// already there.
///
/// # Arguments
///
/// * `conn` - An open SQLite connection or transaction.
/// * `id_str` - The batch being discarded, whose own references are left out.
/// * `posting_ids` - The postings about to be deleted.
///
/// # Returns
///
/// The IDs of those references.
///
/// # Errors
///
/// Returns [`BcError::Database`] on query failure.
async fn collateral_references(
    conn: &mut sqlx::SqliteConnection,
    id_str: &str,
    posting_ids: &[String],
) -> BcResult<Vec<String>> {
    let mut ids = Vec::new();
    for posting_id in posting_ids {
        let mut found: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM transaction_sources \
             WHERE posting_id = ? AND import_batch_id IS NOT ?",
        )
        .bind(posting_id)
        .bind(id_str)
        .fetch_all(&mut *conn)
        .await?;
        ids.append(&mut found);
    }
    Ok(ids)
}

/// Counts how many of the given references are still present.
///
/// Run after the sweep: one that outlived it sits on a surviving transaction
/// and is now a tombstone, where one that did not went with its transaction and
/// is already counted as removed.
///
/// # Arguments
///
/// * `conn` - An open SQLite connection or transaction.
/// * `reference_ids` - The references to look for.
///
/// # Returns
///
/// How many of them still exist.
///
/// # Errors
///
/// Returns [`BcError::Database`] on query failure.
async fn count_surviving(
    conn: &mut sqlx::SqliteConnection,
    reference_ids: &[String],
) -> BcResult<usize> {
    let mut surviving: usize = 0;
    for reference_id in reference_ids {
        let present: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM transaction_sources WHERE id = ?")
                .bind(reference_id)
                .fetch_one(&mut *conn)
                .await?;
        if present > 0 {
            surviving = surviving.saturating_add(1);
        }
    }
    Ok(surviving)
}

/// What the sweep did.
struct Swept {
    /// Transactions deleted for holding no postings.
    removed_transactions: usize,
    /// Other references that went with them.
    other_batch_references_removed: usize,
    /// Touched transactions that still stand.
    survivors: Vec<String>,
}

/// Deletes every named transaction that now holds no postings, and its
/// reversals.
///
/// # Arguments
///
/// * `conn` - An open SQLite connection or transaction.
/// * `transaction_ids` - The transactions the discard touched.
///
/// # Returns
///
/// What the sweep removed, and which of the touched transactions survived.
///
/// # Errors
///
/// Returns [`BcError::Database`] on query or delete failure.
async fn sweep_empty_transactions(
    conn: &mut sqlx::SqliteConnection,
    transaction_ids: &BTreeSet<String>,
) -> BcResult<Swept> {
    let mut removed_transactions: usize = 0;
    let mut other_batch_references_removed: usize = 0;
    let mut survivors: Vec<String> = Vec::new();

    for transaction_id in transaction_ids {
        let remaining: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM postings WHERE transaction_id = ?")
                .bind(transaction_id)
                .fetch_one(&mut *conn)
                .await?;
        if remaining > 0 {
            survivors.push(transaction_id.clone());
            continue;
        }

        // Counted after this batch's own references are gone, so it names
        // every other reference left on the transaction — another run's, or
        // one attached with no batch at all. Those cascade with the
        // transaction, freeing their slots too — correct, since the
        // transaction itself no longer exists to be duplicated.
        let collateral: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM transaction_sources WHERE transaction_id = ?")
                .bind(transaction_id)
                .fetch_one(&mut *conn)
                .await?;

        // A reversal of an emptied transaction goes with it.
        let id = parse_stored_id(transaction_id)?;
        for reversal in TransactionService::reversals_in(&mut *conn, &id).await? {
            TransactionService::delete_one(&mut *conn, &reversal, DeleteMode::ForgetProvenance)
                .await?;
            removed_transactions = removed_transactions.saturating_add(1);
        }

        // Only transaction_sources cascades; the rest must go by hand.
        sqlx::query("DELETE FROM transaction_tags WHERE transaction_id = ?")
            .bind(transaction_id)
            .execute(&mut *conn)
            .await?;
        sqlx::query("DELETE FROM transaction_metadata WHERE transaction_id = ?")
            .bind(transaction_id)
            .execute(&mut *conn)
            .await?;
        sqlx::query("DELETE FROM transactions WHERE id = ?")
            .bind(transaction_id)
            .execute(&mut *conn)
            .await?;

        removed_transactions = removed_transactions.saturating_add(1);
        other_batch_references_removed =
            other_batch_references_removed.saturating_add(to_usize(collateral));
    }

    Ok(Swept {
        removed_transactions,
        other_batch_references_removed,
        survivors,
    })
}

/// Closes the gaps a discard leaves in a surviving transaction's posting
/// positions.
///
/// Postings are numbered contiguously from zero everywhere else: the projection
/// renumbers on write, and `add_postings_in_tx` appends at `MAX(position) + 1`.
/// Discard is the first path that removes a posting from a transaction that
/// stays, so without this a later merge — which places its posting at the
/// survivor's posting *count* — would collide with an existing position and
/// leave the transaction's legs in an arbitrary order.
///
/// # Arguments
///
/// * `conn` - An open SQLite connection or transaction.
/// * `transaction_ids` - The transactions that survived the sweep.
///
/// # Errors
///
/// Returns [`BcError::Database`] on update failure.
async fn renumber_positions(
    conn: &mut sqlx::SqliteConnection,
    transaction_ids: &[String],
) -> BcResult<()> {
    for transaction_id in transaction_ids {
        sqlx::query(
            "UPDATE postings SET position = ( \
               SELECT COUNT(*) FROM postings AS earlier \
               WHERE earlier.transaction_id = postings.transaction_id \
                 AND earlier.position < postings.position \
             ) WHERE transaction_id = ?",
        )
        .bind(transaction_id)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Rebuilds the reversals of each surviving transaction the discard touched,
/// so they follow the legs it removed.
///
/// # Arguments
///
/// * `conn` - An open SQLite transaction.
/// * `transaction_ids` - The transactions that survived the sweep.
///
/// # Errors
///
/// Returns [`BcError::BadData`] if a stored ID will not parse, and
/// [`BcError`] on database failure.
async fn refresh_survivors(
    conn: &mut sqlx::SqliteConnection,
    transaction_ids: &[String],
) -> BcResult<()> {
    for transaction_id in transaction_ids {
        let id = parse_stored_id(transaction_id)?;
        crate::reversal::refresh_reversals(&mut *conn, &id).await?;
    }
    Ok(())
}

/// What reversing the batch's tags did.
struct Reversed {
    /// Tags deleted because nothing named them.
    removed: usize,
    /// Tags kept because something did.
    kept: usize,
}

/// Deletes the tags the run created that nothing now names, and forgets the
/// rest.
///
/// Walks the recorded tags deepest first, so a leaf is judged before its
/// parent and a kept leaf keeps its ancestors. "Named" means a posting,
/// transaction or account membership, a budget revision's filter, or a child
/// tag — one this run created and kept, or one anyone else created.
///
/// # Arguments
///
/// * `conn` - An open SQLite connection or transaction.
/// * `id_str` - The batch's ID as stored.
///
/// # Returns
///
/// How many tags went and how many stayed.
///
/// # Errors
///
/// Returns [`BcError::Database`] on query or delete failure.
async fn reverse_tags(conn: &mut sqlx::SqliteConnection, id_str: &str) -> BcResult<Reversed> {
    // Depth is the length of each recorded tag's parent chain; the recursion
    // stops at a root, whose parent join finds nothing.
    let recorded: Vec<(String, i64)> = sqlx::query_as(
        "WITH RECURSIVE chain(tag_id, ancestor_id, depth) AS ( \
             SELECT t.id, t.parent_id, 0 FROM tags t \
             JOIN import_batch_tags r ON r.tag_id = t.id \
             WHERE r.import_batch_id = ? \
           UNION ALL \
             SELECT chain.tag_id, t.parent_id, chain.depth + 1 \
             FROM chain JOIN tags t ON t.id = chain.ancestor_id \
         ) \
         SELECT tag_id, MAX(depth) AS depth FROM chain \
         GROUP BY tag_id ORDER BY depth DESC, tag_id",
    )
    .bind(id_str)
    .fetch_all(&mut *conn)
    .await?;

    let mut out = Reversed {
        removed: 0,
        kept: 0,
    };
    for (tag_id, _depth) in recorded {
        if is_named(&mut *conn, &tag_id).await? {
            out.kept = out.kept.saturating_add(1);
            continue;
        }
        sqlx::query("DELETE FROM tags WHERE id = ?")
            .bind(&tag_id)
            .execute(&mut *conn)
            .await?;
        out.removed = out.removed.saturating_add(1);
    }
    sqlx::query("DELETE FROM import_batch_tags WHERE import_batch_id = ?")
        .bind(id_str)
        .execute(conn)
        .await?;
    Ok(out)
}

/// Reports whether anything still names a tag.
///
/// # Arguments
///
/// * `conn` - An open SQLite connection or transaction.
/// * `tag_id` - The tag's ID as stored.
///
/// # Returns
///
/// `true` if a membership, a budget filter or a child tag names it.
///
/// # Errors
///
/// Returns [`BcError::Database`] on query failure.
async fn is_named(conn: &mut sqlx::SqliteConnection, tag_id: &str) -> BcResult<bool> {
    let named: i64 = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM posting_tags WHERE tag_id = ?1) \
              + EXISTS(SELECT 1 FROM transaction_tags WHERE tag_id = ?1) \
              + EXISTS(SELECT 1 FROM account_tags WHERE tag_id = ?1) \
              + EXISTS(SELECT 1 FROM budget_revisions WHERE tag_filter = ?1) \
              + EXISTS(SELECT 1 FROM tags WHERE parent_id = ?1)",
    )
    .bind(tag_id)
    .fetch_one(conn)
    .await?;
    Ok(named > 0)
}

/// What reversing the batch's account declarations did.
struct ReversedAccounts {
    /// Created accounts deleted because nothing named them.
    removed: usize,
    /// Created accounts kept because something did.
    kept: usize,
    /// Filled fields cleared because they still held the run's value.
    reverted_fields: usize,
}

/// One `import_batch_accounts` row.
#[derive(sqlx::FromRow)]
struct AccountRow {
    /// The account's ID as stored.
    account_id: String,
    /// Whether the run minted the account.
    created: bool,
    /// The opening date the run filled, as stored.
    opened_on: Option<String>,
    /// The closing date the run filled, as stored.
    closed_on: Option<String>,
    /// The JSON commodity id list the run filled.
    commodities: Option<String>,
    /// Events on the account when the run last wrote to it.
    event_count: i64,
}

/// Takes back the run's account declarations: deletes the accounts it created
/// that nothing now names, and clears the fields it filled that still hold its
/// value.
///
/// Created accounts are walked deepest first, so a created child is judged,
/// and possibly deleted, before its created parent. A kept child keeps its
/// ancestors, which it names as their child. A created account edited since
/// the run is kept too. A field the run set on a kept account stays.
///
/// Filled fields are walked shallowest first. A closing date is cleared only
/// while the parent is open, so a parent closed since the run keeps its child
/// closed, and a parent and child the run closed together both reopen.
///
/// # Arguments
///
/// * `conn` - An open SQLite connection or transaction.
/// * `id_str` - The batch's ID as stored.
///
/// # Returns
///
/// How many accounts went, how many stayed, and how many fields were cleared.
///
/// # Errors
///
/// Returns [`BcError::BadData`] if a recorded commodity list is not a JSON
/// list of strings, and [`BcError::Database`] on query, update or delete
/// failure.
async fn reverse_accounts(
    conn: &mut sqlx::SqliteConnection,
    id_str: &str,
) -> BcResult<ReversedAccounts> {
    // Depth is the length of each recorded account's parent chain; the
    // recursion stops at a root, whose parent join finds nothing. Each
    // account has one row per batch, so the bare columns beside MAX are
    // that row's.
    let rows: Vec<AccountRow> = sqlx::query_as(
        "WITH RECURSIVE chain(account_id, ancestor_id, depth) AS ( \
                 SELECT a.id, a.parent_id, 0 FROM accounts a \
                 JOIN import_batch_accounts r ON r.account_id = a.id \
                 WHERE r.import_batch_id = ?1 \
               UNION ALL \
                 SELECT chain.account_id, a.parent_id, chain.depth + 1 \
                 FROM chain JOIN accounts a ON a.id = chain.ancestor_id \
             ) \
             SELECT r.account_id, r.created, r.opened_on, r.closed_on, r.commodities, \
                    r.event_count, MAX(chain.depth) AS depth \
             FROM import_batch_accounts r \
             JOIN chain ON chain.account_id = r.account_id \
             WHERE r.import_batch_id = ?1 \
             GROUP BY r.account_id \
             ORDER BY depth DESC, r.account_id",
    )
    .bind(id_str)
    .fetch_all(&mut *conn)
    .await?;
    let (created, filled): (Vec<AccountRow>, Vec<AccountRow>) =
        rows.into_iter().partition(|row| row.created);

    let mut out = ReversedAccounts {
        removed: 0,
        kept: 0,
        reverted_fields: 0,
    };
    for row in created {
        if is_account_named(&mut *conn, &row.account_id, id_str, row.event_count).await? {
            out.kept = out.kept.saturating_add(1);
            continue;
        }
        sqlx::query("DELETE FROM account_commodities WHERE account_id = ?")
            .bind(&row.account_id)
            .execute(&mut *conn)
            .await?;
        sqlx::query("DELETE FROM accounts WHERE id = ?")
            .bind(&row.account_id)
            .execute(&mut *conn)
            .await?;
        out.removed = out.removed.saturating_add(1);
    }
    for row in filled.iter().rev() {
        let cleared = revert_fields(&mut *conn, row).await?;
        out.reverted_fields = out.reverted_fields.saturating_add(cleared);
    }

    sqlx::query("DELETE FROM import_batch_accounts WHERE import_batch_id = ?")
        .bind(id_str)
        .execute(conn)
        .await?;
    Ok(out)
}

/// Clears each field the run filled on an existing account, provided it still
/// holds the run's value.
///
/// # Arguments
///
/// * `conn` - An open SQLite connection or transaction.
/// * `row` - The run's record for the account.
///
/// # Returns
///
/// How many fields were cleared.
///
/// # Errors
///
/// Returns [`BcError::BadData`] if the recorded commodity list is not a JSON
/// list of strings, and [`BcError::Database`] on query or update failure.
async fn revert_fields(conn: &mut sqlx::SqliteConnection, row: &AccountRow) -> BcResult<usize> {
    let mut cleared: u64 = 0;
    if let Some(opened_on) = &row.opened_on {
        cleared = cleared.saturating_add(
            sqlx::query("UPDATE accounts SET opened_on = NULL WHERE id = ? AND opened_on = ?")
                .bind(&row.account_id)
                .bind(opened_on)
                .execute(&mut *conn)
                .await?
                .rows_affected(),
        );
    }
    if let Some(closed_on) = &row.closed_on {
        // An open account under a closed parent is a state `reopen` refuses to
        // create, so the discard refuses it too.
        cleared = cleared.saturating_add(
            sqlx::query(
                "UPDATE accounts SET closed_on = NULL \
                 WHERE id = ? AND closed_on = ? \
                   AND NOT EXISTS (SELECT 1 FROM accounts parent \
                                   WHERE parent.id = accounts.parent_id \
                                     AND parent.closed_on IS NOT NULL)",
            )
            .bind(&row.account_id)
            .bind(closed_on)
            .execute(&mut *conn)
            .await?
            .rows_affected(),
        );
    }
    if let Some(raw) = &row.commodities {
        let recorded: Vec<String> = serde_json::from_str(raw)
            .map_err(|e| BcError::BadData(format!("recorded commodity list '{raw}': {e}")))?;
        let stored: Vec<String> = sqlx::query_scalar(
            "SELECT commodity_id FROM account_commodities WHERE account_id = ? ORDER BY position",
        )
        .bind(&row.account_id)
        .fetch_all(&mut *conn)
        .await?;
        if stored == recorded {
            let deleted = sqlx::query("DELETE FROM account_commodities WHERE account_id = ?")
                .bind(&row.account_id)
                .execute(&mut *conn)
                .await?
                .rows_affected();
            if deleted > 0 {
                cleared = cleared.saturating_add(1);
            }
        }
    }
    Ok(usize::try_from(cleared).unwrap_or(usize::MAX))
}

/// Reports whether anything besides this batch's own record names an
/// account.
///
/// Every table with a column referencing `accounts(id)` is checked, plus
/// `balances`, whose `account_id` carries no foreign key.
/// `account_commodities` is not: it describes the account rather than naming
/// it, and goes with it.
///
/// Another batch's `import_batch_accounts` row names the account. A row exists
/// only for an account that batch created or filled, and no other batch can
/// have created an account this one did, so the row records a fill. Deleting
/// the account would cascade that row away, leaving that batch's discard
/// nothing to take back. A discarded batch has no rows left, so a re-import
/// after a discard records its accounts afresh and is never blocked by the
/// first run.
///
/// An account event appended after the run's own writes names it too: a
/// change to its kind, description, dates or commodities, or a close or
/// reopen, made by hand since the run. The batch's record holds the event
/// count after the run's last write to the account, taken as each write is
/// recorded, so it holds for a batch that never finished as for one that
/// did. Events are never deleted, so the count only grows. A discarded later
/// batch's fill leaves its event behind, so the account is then kept.
///
/// # Arguments
///
/// * `conn` - An open SQLite connection or transaction.
/// * `account_id` - The account's ID as stored.
/// * `id_str` - The batch being discarded, whose own record does not count.
/// * `event_count` - The account's event count the batch recorded.
///
/// # Returns
///
/// `true` if a posting, child account, account tag, asset valuation or
/// depreciation, loan terms or offset, budget, cached balance, transaction
/// source, metadata value, another batch's record or a later account event
/// names it.
///
/// # Errors
///
/// Returns [`BcError::Database`] on query failure.
async fn is_account_named(
    conn: &mut sqlx::SqliteConnection,
    account_id: &str,
    id_str: &str,
    event_count: i64,
) -> BcResult<bool> {
    let named: i64 = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM postings WHERE account_id = ?1) \
              + EXISTS(SELECT 1 FROM accounts WHERE parent_id = ?1) \
              + EXISTS(SELECT 1 FROM account_tags WHERE account_id = ?1) \
              + EXISTS(SELECT 1 FROM asset_valuations WHERE account_id = ?1) \
              + EXISTS(SELECT 1 FROM asset_depreciations WHERE account_id = ?1) \
              + EXISTS(SELECT 1 FROM loan_terms WHERE account_id = ?1) \
              + EXISTS(SELECT 1 FROM loan_offset_accounts WHERE account_id = ?1) \
              + EXISTS(SELECT 1 FROM budgets WHERE account_id = ?1) \
              + EXISTS(SELECT 1 FROM balances WHERE account_id = ?1) \
              + EXISTS(SELECT 1 FROM transaction_sources WHERE account_id = ?1) \
              + EXISTS(SELECT 1 FROM transaction_metadata WHERE value_account = ?1) \
              + EXISTS(SELECT 1 FROM posting_metadata WHERE value_account = ?1) \
              + EXISTS(SELECT 1 FROM import_batch_accounts \
                       WHERE account_id = ?1 AND import_batch_id <> ?2) \
              + ((SELECT COUNT(*) FROM events WHERE aggregate_id = ?1) > ?3)",
    )
    .bind(account_id)
    .bind(id_str)
    .bind(event_count)
    .fetch_one(conn)
    .await?;
    Ok(named > 0)
}

/// Converts a `COUNT(*)` result to a `usize`, saturating rather than failing.
///
/// # Arguments
///
/// * `value` - A row count, which SQLite never reports as negative.
///
/// # Returns
///
/// The count as a `usize`, or [`usize::MAX`] if it somehow does not fit.
fn to_usize(value: i64) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

/// Builds the audit event for a completed discard.
///
/// # Arguments
///
/// * `outcome` - What the discard removed.
/// * `snapshot` - The backup taken first, if any.
///
/// # Returns
///
/// The [`crate::Event::ImportBatchDiscarded`] to append.
///
/// # Errors
///
/// Returns [`BcError::BadData`] if a count exceeds `u64`.
fn event_for(outcome: &Outcome, snapshot: Option<&Path>) -> BcResult<crate::Event> {
    let to_u64 = |value: usize| {
        u64::try_from(value).map_err(|_err| BcError::BadData("discard count exceeds u64".into()))
    };
    Ok(crate::Event::ImportBatchDiscarded {
        batch_id: outcome.batch_id.clone(),
        removed_postings: to_u64(outcome.removed_postings)?,
        removed_transactions: to_u64(outcome.removed_transactions)?,
        detached_adopted: to_u64(outcome.detached_adopted)?,
        freed_tombstones: to_u64(outcome.freed_tombstones)?,
        other_batch_references_removed: to_u64(outcome.other_batch_references_removed)?,
        other_batch_references_tombstoned: to_u64(outcome.other_batch_references_tombstoned)?,
        edited_postings: to_u64(outcome.edited_postings)?,
        reconciled_postings: to_u64(outcome.reconciled_postings)?,
        flagged_postings: to_u64(outcome.flagged_postings)?,
        removed_tags: to_u64(outcome.removed_tags)?,
        kept_tags: to_u64(outcome.kept_tags)?,
        removed_accounts: to_u64(outcome.removed_accounts)?,
        kept_accounts: to_u64(outcome.kept_accounts)?,
        reverted_fields: to_u64(outcome.reverted_fields)?,
        reverted_edits: to_u64(outcome.reverted_edits)?,
        kept_edits: to_u64(outcome.kept_edits)?,
        kept_added_postings: to_u64(outcome.kept_added_postings)?,
        restored_transactions: to_u64(outcome.restored_transactions)?,
        snapshot: snapshot.map(|path| path.to_string_lossy().into_owned()),
    })
}

/// Reads every discard back from the event log, newest first.
///
/// # Arguments
///
/// * `pool` - A SQLite connection pool connected to the BorrowChecker database.
///
/// # Returns
///
/// One [`Record`] per `ImportBatchDiscarded` event, with the discard time
/// taken from the batch row.
///
/// # Errors
///
/// Returns [`BcError::Serialisation`] for an undecodable payload,
/// [`BcError::BadData`] for a payload of the wrong kind, a count beyond
/// `usize`, or a discarded batch with no discard time, and
/// [`BcError::Database`] on query failure.
pub(crate) async fn records(pool: &SqlitePool) -> BcResult<Vec<Record>> {
    let rows: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT e.payload, b.discarded_at FROM events e \
         JOIN import_batches b ON b.id = e.aggregate_id \
         WHERE e.kind = 'ImportBatchDiscarded' \
         ORDER BY e.seq DESC",
    )
    .fetch_all(pool)
    .await?;

    rows.into_iter()
        .map(|(payload, stored_at)| {
            let (outcome, snapshot) = outcome_of(serde_json::from_str(&payload)?)?;
            let discarded_at = stored_at.ok_or_else(|| {
                BcError::BadData(format!(
                    "import batch {} has a discard event but no discard time",
                    outcome.batch_id
                ))
            })?;
            Ok(Record {
                outcome,
                discarded_at: parse_timestamp(&discarded_at)?,
                snapshot: snapshot.map(PathBuf::from),
            })
        })
        .collect()
}

/// Recovers the [`Outcome`] and snapshot path an `ImportBatchDiscarded`
/// event records. The inverse of [`event_for`].
///
/// # Arguments
///
/// * `event` - The decoded event.
///
/// # Returns
///
/// The outcome and the recorded snapshot path.
///
/// # Errors
///
/// Returns [`BcError::BadData`] for any other event kind, or a count that
/// does not fit `usize`.
fn outcome_of(event: crate::Event) -> BcResult<(Outcome, Option<String>)> {
    let crate::Event::ImportBatchDiscarded {
        batch_id,
        removed_postings,
        removed_transactions,
        detached_adopted,
        freed_tombstones,
        other_batch_references_removed,
        other_batch_references_tombstoned,
        edited_postings,
        reconciled_postings,
        flagged_postings,
        removed_tags,
        kept_tags,
        removed_accounts,
        kept_accounts,
        reverted_fields,
        reverted_edits,
        kept_edits,
        kept_added_postings,
        restored_transactions,
        snapshot,
    } = event
    else {
        return Err(BcError::BadData(
            "an ImportBatchDiscarded row holds another event".to_owned(),
        ));
    };
    let from_u64 = |value: u64| {
        usize::try_from(value)
            .map_err(|_err| BcError::BadData("discard count exceeds usize".to_owned()))
    };
    Ok((
        Outcome {
            batch_id,
            removed_postings: from_u64(removed_postings)?,
            removed_transactions: from_u64(removed_transactions)?,
            detached_adopted: from_u64(detached_adopted)?,
            freed_tombstones: from_u64(freed_tombstones)?,
            other_batch_references_removed: from_u64(other_batch_references_removed)?,
            other_batch_references_tombstoned: from_u64(other_batch_references_tombstoned)?,
            edited_postings: from_u64(edited_postings)?,
            reconciled_postings: from_u64(reconciled_postings)?,
            flagged_postings: from_u64(flagged_postings)?,
            removed_tags: from_u64(removed_tags)?,
            kept_tags: from_u64(kept_tags)?,
            removed_accounts: from_u64(removed_accounts)?,
            kept_accounts: from_u64(kept_accounts)?,
            reverted_fields: from_u64(reverted_fields)?,
            reverted_edits: from_u64(reverted_edits)?,
            kept_edits: from_u64(kept_edits)?,
            kept_added_postings: from_u64(kept_added_postings)?,
            restored_transactions: from_u64(restored_transactions)?,
        },
        snapshot,
    ))
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_models::AccountId;
    use bc_models::AccountType;
    use bc_models::Amount;
    use bc_models::CommodityCode;
    use bc_models::CommodityId;
    use bc_models::ImportBatchId;
    use bc_models::PostingId;
    use bc_models::SourceRef;
    use bc_models::SourceRefId;
    use bc_models::TagId;
    use bc_models::TagPath;
    use bc_models::TransactionId;
    use jiff::Timestamp;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal::Decimal;
    use sqlx::SqlitePool;

    use super::Outcome;
    use crate::AccountClose;
    use crate::AccountOpen;
    use crate::AccountPath;
    use crate::AccountResolver;
    use crate::BcError;
    use crate::Declaration;
    use crate::ImportBatchService;
    use crate::PathSpec;
    use crate::RawPosting;
    use crate::RawTransaction;
    use crate::Resolution;
    use crate::SourceLocation;
    use crate::account::Cascade;

    /// Creates a top-level account and returns its ID.
    async fn account(pool: &SqlitePool, name: &str) -> AccountId {
        crate::AccountService::new(pool.clone())
            .create()
            .name(name)
            .account_type(AccountType::Asset)
            .call()
            .await
            .expect("create account")
    }

    /// Inserts an unreconciled transaction with one posting on `account_id`.
    ///
    /// Unreconciled deliberately: `make_tx` in `source.rs` builds a reconciled
    /// one, which would make every discard here report a reconciled posting.
    async fn transaction_with_posting(
        pool: &SqlitePool,
        account_id: &AccountId,
    ) -> (TransactionId, PostingId) {
        let posting_id = PostingId::new();
        let tx = bc_models::Transaction::builder()
            .id(TransactionId::new())
            .date(date(2026, 1, 15))
            .description("ACME")
            .postings(vec![
                bc_models::Posting::builder()
                    .id(posting_id.clone())
                    .account_id(account_id.clone())
                    .amount(Amount::new(
                        Decimal::from(50_i32),
                        CommodityCode::new("AUD"),
                    ))
                    .build(),
            ])
            .reconciliation(bc_models::Reconciliation::Unreconciled)
            .created_at(Timestamp::now())
            .build();
        let id = tx.id().clone();
        crate::TransactionService::new(pool.clone())
            .create(tx)
            .await
            .expect("create tx");
        (id, posting_id)
    }

    /// Appends a posting on `account_id` to an existing transaction.
    ///
    /// Carries the same 50 AUD `attach` records, so a reference pointing at it
    /// reads as unedited. The resulting transaction is unbalanced, which this
    /// codebase permits — `transaction_with_posting` is already one-sided.
    async fn add_posting(
        pool: &SqlitePool,
        transaction_id: &TransactionId,
        account_id: &AccountId,
    ) -> PostingId {
        let posting_id = PostingId::new();
        let posting = bc_models::Posting::builder()
            .id(posting_id.clone())
            .account_id(account_id.clone())
            .amount(Amount::new(
                Decimal::from(50_i32),
                CommodityCode::new("AUD"),
            ))
            .build();
        let transactions = crate::TransactionService::new(pool.clone());
        let mut db_tx = pool.begin().await.expect("begin");
        transactions
            .add_postings_in_tx(&mut db_tx, transaction_id, date(2026, 1, 15), &[posting])
            .await
            .expect("add posting");
        db_tx.commit().await.expect("commit");
        posting_id
    }

    /// Attaches a reference owned by `batch`, pointing at `posting_id`.
    async fn attach(
        pool: &SqlitePool,
        batch: &ImportBatchId,
        transaction_id: &TransactionId,
        posting_id: &PostingId,
        account_id: &AccountId,
        owns_posting: bool,
    ) -> SourceRefId {
        attach_at(
            pool,
            batch,
            transaction_id,
            posting_id,
            account_id,
            owns_posting,
            0,
        )
        .await
    }

    /// Attaches a reference owned by `batch`, pointing at `posting_id`, at a
    /// specific `occurrence` — for tests that need a second reference to share
    /// an account and fingerprint without colliding on the dedup slot.
    async fn attach_at(
        pool: &SqlitePool,
        batch: &ImportBatchId,
        transaction_id: &TransactionId,
        posting_id: &PostingId,
        account_id: &AccountId,
        owns_posting: bool,
        occurrence: u32,
    ) -> SourceRefId {
        let id = SourceRefId::new();
        let source = SourceRef::builder()
            .id(id.clone())
            .transaction_id(transaction_id.clone())
            .posting_id(Some(posting_id.clone()))
            .account_id(account_id.clone())
            .date(date(2026, 1, 15))
            .narration("ACME")
            .amount(Some(Amount::new(
                Decimal::from(50_i32),
                CommodityCode::new("AUD"),
            )))
            .reference(None)
            .occurrence(occurrence)
            .import_batch_id(Some(batch.clone()))
            .owns_posting(owns_posting)
            .created_at(Timestamp::now())
            .build();
        crate::SourceService::new(pool.clone())
            .attach(&source)
            .await
            .expect("attach");
        id
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_owned_posting_and_its_empty_transaction_are_removed(pool: SqlitePool) {
        let batches = ImportBatchService::new(pool.clone());
        let batch = batches.open(None, "csv").await.expect("open");
        let acct = account(&pool, "Checking").await;
        let (tx, posting) = transaction_with_posting(&pool, &acct).await;
        attach(&pool, &batch, &tx, &posting, &acct, true).await;

        let outcome = batches
            .discard(&batch, None)
            .await
            .expect("discard")
            .outcome;

        assert_eq!(outcome.removed_postings, 1);
        assert_eq!(outcome.removed_transactions, 1);
        assert_eq!(outcome.detached_adopted, 0);
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM transaction_sources").await,
            0
        );
        assert_eq!(count(&pool, "SELECT COUNT(*) FROM postings").await, 0);
        assert_eq!(count(&pool, "SELECT COUNT(*) FROM transactions").await, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_emptied_transaction_takes_its_reversal_with_it(pool: SqlitePool) {
        let batches = ImportBatchService::new(pool.clone());
        let batch = batches.open(None, "csv").await.expect("open");
        let acct = account(&pool, "Checking").await;
        let (tx, posting) = transaction_with_posting(&pool, &acct).await;
        attach(&pool, &batch, &tx, &posting, &acct, true).await;
        crate::TransactionService::new(pool.clone())
            .reverse(&tx)
            .await
            .expect("reverse");

        let outcome = batches
            .discard(&batch, None)
            .await
            .expect("discard")
            .outcome;

        assert_eq!(outcome.removed_transactions, 2);
        assert_eq!(count(&pool, "SELECT COUNT(*) FROM postings").await, 0);
        assert_eq!(count(&pool, "SELECT COUNT(*) FROM transactions").await, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_removed_leg_leaves_the_reversal_too(pool: SqlitePool) {
        let batches = ImportBatchService::new(pool.clone());
        let batch = batches.open(None, "csv").await.expect("open");
        let acct = account(&pool, "Checking").await;
        let other = account(&pool, "Groceries").await;
        let (tx, _posting) = transaction_with_posting(&pool, &acct).await;
        let transactions = crate::TransactionService::new(pool.clone());
        let reversal = transactions.reverse(&tx).await.expect("reverse");
        let added = add_posting(&pool, &tx, &other).await;
        attach(&pool, &batch, &tx, &added, &other, true).await;
        assert_eq!(
            transactions
                .find_by_id(&reversal)
                .await
                .expect("reversal")
                .postings()
                .len(),
            2
        );

        batches.discard(&batch, None).await.expect("discard");

        let rebuilt = transactions.find_by_id(&reversal).await.expect("reversal");
        let accounts: Vec<&AccountId> = rebuilt
            .postings()
            .iter()
            .map(bc_models::Posting::account_id)
            .collect();
        assert_eq!(accounts, vec![&acct]);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_adopted_posting_survives_with_its_transaction(pool: SqlitePool) {
        let batches = ImportBatchService::new(pool.clone());
        let batch = batches.open(None, "csv").await.expect("open");
        let acct = account(&pool, "Checking").await;
        let (tx, posting) = transaction_with_posting(&pool, &acct).await;
        attach(&pool, &batch, &tx, &posting, &acct, false).await;

        let outcome = batches
            .discard(&batch, None)
            .await
            .expect("discard")
            .outcome;

        assert_eq!(outcome.removed_postings, 0);
        assert_eq!(outcome.removed_transactions, 0);
        assert_eq!(outcome.detached_adopted, 1);
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM postings").await,
            1,
            "the posting was the user's; only its provenance was the run's"
        );
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM transaction_sources").await,
            0
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_transaction_keeping_a_posting_is_not_removed(pool: SqlitePool) {
        let batches = ImportBatchService::new(pool.clone());
        let first = batches.open(None, "csv").await.expect("open first");
        let second = batches.open(None, "csv").await.expect("open second");
        let acct = account(&pool, "Checking").await;
        let other = account(&pool, "Groceries").await;
        let (tx, posting) = transaction_with_posting(&pool, &acct).await;
        attach(&pool, &first, &tx, &posting, &acct, true).await;
        let second_posting = add_posting(&pool, &tx, &other).await;
        attach(&pool, &second, &tx, &second_posting, &other, true).await;

        let outcome = batches
            .discard(&second, None)
            .await
            .expect("discard")
            .outcome;

        assert_eq!(outcome.removed_postings, 1);
        assert_eq!(
            outcome.removed_transactions, 0,
            "the first run's leg still holds the transaction up"
        );
        assert_eq!(count(&pool, "SELECT COUNT(*) FROM postings").await, 1);
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM transaction_sources").await,
            1,
            "the first run's provenance is untouched"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_tombstone_is_removed_and_counted(pool: SqlitePool) {
        let batches = ImportBatchService::new(pool.clone());
        let batch = batches.open(None, "csv").await.expect("open");
        let acct = account(&pool, "Checking").await;
        let (tx, posting) = transaction_with_posting(&pool, &acct).await;
        let ref_id = attach(&pool, &batch, &tx, &posting, &acct, true).await;
        // Tombstone it the way an edit does: clear the posting link.
        sqlx::query("UPDATE transaction_sources SET posting_id = NULL WHERE id = ?")
            .bind(ref_id.to_string())
            .execute(&pool)
            .await
            .expect("tombstone");

        let outcome = batches
            .discard(&batch, None)
            .await
            .expect("discard")
            .outcome;

        assert_eq!(outcome.freed_tombstones, 1);
        assert_eq!(outcome.removed_postings, 0, "the posting was already gone");
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM transaction_sources").await,
            0
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_deleted_transaction_takes_another_runs_references_with_it(pool: SqlitePool) {
        let batches = ImportBatchService::new(pool.clone());
        let first = batches.open(None, "csv").await.expect("open first");
        let second = batches.open(None, "csv").await.expect("open second");
        let acct = account(&pool, "Checking").await;
        let other = account(&pool, "Groceries").await;
        let (tx, posting) = transaction_with_posting(&pool, &acct).await;
        let stale = attach(&pool, &first, &tx, &posting, &acct, true).await;
        // The second run's leg is added while the first still stands: appending
        // to a transaction with no postings is refused.
        let second_posting = add_posting(&pool, &tx, &other).await;
        attach(&pool, &second, &tx, &second_posting, &other, true).await;
        // The first run's own leg was then deleted by the user, leaving a
        // tombstone, so only the second run's leg holds the transaction up.
        sqlx::query("UPDATE transaction_sources SET posting_id = NULL WHERE id = ?")
            .bind(stale.to_string())
            .execute(&pool)
            .await
            .expect("tombstone");
        sqlx::query("DELETE FROM postings WHERE id = ?")
            .bind(posting.to_string())
            .execute(&pool)
            .await
            .expect("delete posting");

        let outcome = batches
            .discard(&second, None)
            .await
            .expect("discard")
            .outcome;

        assert_eq!(outcome.removed_transactions, 1);
        assert_eq!(
            outcome.other_batch_references_removed, 1,
            "the first run's tombstone went with the transaction"
        );
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM transaction_sources").await,
            0
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_surviving_transactions_other_batch_reference_is_tombstoned(pool: SqlitePool) {
        let batches = ImportBatchService::new(pool.clone());
        // The run whose own leg holds the transaction up is opened first: a
        // discard is refused when a *later* run owns a leg on its transaction.
        let second = batches.open(None, "csv").await.expect("open second");
        let first = batches.open(None, "csv").await.expect("open first");
        let acct = account(&pool, "Checking").await;
        let other = account(&pool, "Groceries").await;
        let (tx, posting) = transaction_with_posting(&pool, &acct).await;
        attach(&pool, &first, &tx, &posting, &acct, true).await;
        // The second run's own leg keeps the transaction alive on its own.
        let second_posting = add_posting(&pool, &tx, &other).await;
        attach(&pool, &second, &tx, &second_posting, &other, true).await;
        // The second run also adopted the first run's leg — a reference to the
        // same posting, but not owning it. A distinct occurrence, since the
        // first run's own reference already holds slot 0 on this fingerprint.
        let adopted_ref = attach_at(&pool, &second, &tx, &posting, &acct, false, 1).await;

        let outcome = batches
            .discard(&first, None)
            .await
            .expect("discard")
            .outcome;

        assert_eq!(outcome.removed_postings, 1, "the first run's own leg goes");
        assert_eq!(
            outcome.removed_transactions, 0,
            "the second run's own leg still holds the transaction up"
        );
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM transaction_sources").await,
            2,
            "both of the second run's references remain"
        );
        let tombstoned_posting: Option<String> =
            sqlx::query_scalar("SELECT posting_id FROM transaction_sources WHERE id = ?")
                .bind(adopted_ref.to_string())
                .fetch_one(&pool)
                .await
                .expect("fetch adopted reference");
        assert_eq!(
            tombstoned_posting, None,
            "deleting the posting it named tombstones the adopted reference, \
             it does not delete the reference row"
        );
        assert_eq!(
            outcome.other_batch_references_tombstoned, 1,
            "another batch's reference lost its posting; the report has to say so, \
             since the transaction surviving means nothing else reveals it"
        );
        assert_eq!(
            outcome.other_batch_references_removed, 0,
            "nothing was swept, so nothing was removed with a transaction"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_swept_transactions_other_batch_reference_is_not_double_counted(pool: SqlitePool) {
        // The same collateral reference, but on a transaction that empties.
        // It goes with the transaction, so it belongs to `..._removed` and
        // must not also appear in `..._tombstoned`.
        let batches = ImportBatchService::new(pool.clone());
        let first = batches.open(None, "csv").await.expect("open first");
        let second = batches.open(None, "csv").await.expect("open second");
        let acct = account(&pool, "Checking").await;
        let (tx, posting) = transaction_with_posting(&pool, &acct).await;
        attach(&pool, &first, &tx, &posting, &acct, true).await;
        attach_at(&pool, &second, &tx, &posting, &acct, false, 1).await;

        let outcome = batches
            .discard(&first, None)
            .await
            .expect("discard")
            .outcome;

        assert_eq!(outcome.removed_transactions, 1, "nothing held it up");
        assert_eq!(outcome.other_batch_references_removed, 1);
        assert_eq!(
            outcome.other_batch_references_tombstoned, 0,
            "a reference counted as removed must not be counted as tombstoned too"
        );
    }

    /// Hands out occurrence slots, so every reference a test attaches to one
    /// account can share a fingerprint without colliding.
    struct Slots(u32);

    impl Slots {
        /// Returns the next unused slot.
        fn next(&mut self) -> u32 {
            let slot = self.0;
            self.0 = self.0.checked_add(1).expect("small test");
            slot
        }
    }

    /// Builds a transaction holding `count` postings on `acct`, each attached
    /// to `batch` as a posting that batch created.
    async fn owned_transaction(
        pool: &SqlitePool,
        batch: &ImportBatchId,
        acct: &AccountId,
        count: usize,
        slots: &mut Slots,
    ) -> (TransactionId, Vec<PostingId>) {
        let (tx, first) = transaction_with_posting(pool, acct).await;
        let mut postings = vec![first];
        for _ in 1..count {
            postings.push(add_posting(pool, &tx, acct).await);
        }
        for posting in &postings {
            attach_at(pool, batch, &tx, posting, acct, true, slots.next()).await;
        }
        (tx, postings)
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn the_discard_event_carries_every_count(pool: SqlitePool) {
        // Asserts the payload, not just that an event exists. `event_for` maps
        // nine same-typed counts by hand, and a transposed pair would report
        // the wrong numbers forever in the only durable record of an
        // irreversible operation. Every count is made pairwise distinct, so no
        // swap can hide behind two fields that happen to agree.
        let batches = ImportBatchService::new(pool.clone());
        let batch = batches.open(None, "csv").await.expect("open");
        let other = batches.open(None, "ofx").await.expect("open other");
        let acct = account(&pool, "Checking").await;
        let elsewhere = account(&pool, "Savings").await;
        let mut slots = Slots(0);

        // Two owned postings, reconciled: reconciled_postings = 2.
        let (reconciled_tx, _) = owned_transaction(&pool, &batch, &acct, 2, &mut slots).await;
        sqlx::query("UPDATE transactions SET reconciliation = 'reconciled' WHERE id = ?")
            .bind(reconciled_tx.to_string())
            .execute(&pool)
            .await
            .expect("reconcile");

        // Four owned postings, flagged: flagged_postings = 4.
        let (flagged_tx, _) = owned_transaction(&pool, &batch, &acct, 4, &mut slots).await;
        sqlx::query("UPDATE transactions SET reconciliation = 'flagged' WHERE id = ?")
            .bind(flagged_tx.to_string())
            .execute(&pool)
            .await
            .expect("flag");

        // One owned posting carrying five of the other batch's adoptions. The
        // transaction empties, so all five go with it:
        // other_batch_references_removed = 5.
        let (swept_tx, swept) = owned_transaction(&pool, &batch, &acct, 1, &mut slots).await;
        let swept_posting = swept.first().expect("one posting");
        for _ in 0..5_u32 {
            attach_at(
                &pool,
                &other,
                &swept_tx,
                swept_posting,
                &acct,
                false,
                slots.next(),
            )
            .await;
        }

        // Seven owned postings, each adopted by the other batch, on a
        // transaction an eighth unreferenced posting keeps alive:
        // other_batch_references_tombstoned = 7.
        let (surviving_tx, surviving) =
            owned_transaction(&pool, &batch, &acct, 7, &mut slots).await;
        for posting in &surviving {
            attach_at(
                &pool,
                &other,
                &surviving_tx,
                posting,
                &acct,
                false,
                slots.next(),
            )
            .await;
        }
        add_posting(&pool, &surviving_tx, &acct).await;

        // One reference on a posting the batch did not create: detached_adopted = 1.
        let (adopted_tx, adopted_posting) = transaction_with_posting(&pool, &acct).await;
        attach_at(
            &pool,
            &batch,
            &adopted_tx,
            &adopted_posting,
            &acct,
            false,
            slots.next(),
        )
        .await;

        // Six of the batch's own references, already orphaned by the user
        // deleting those legs: freed_tombstones = 6. The postings stay, so the
        // transaction survives and contributes nothing else.
        let (tombstoned_tx, tombstoned) =
            owned_transaction(&pool, &batch, &acct, 6, &mut slots).await;
        sqlx::query("UPDATE transaction_sources SET posting_id = NULL WHERE transaction_id = ?")
            .bind(tombstoned_tx.to_string())
            .execute(&pool)
            .await
            .expect("tombstone");
        assert_eq!(tombstoned.len(), 6, "six legs were orphaned");

        // The eight postings the user recategorised — the swept one and the
        // seven surviving-collateral ones: edited_postings = 8.
        for posting in core::iter::once(swept_posting).chain(surviving.iter()) {
            sqlx::query("UPDATE postings SET account_id = ? WHERE id = ?")
                .bind(elsewhere.to_string())
                .bind(posting.to_string())
                .execute(&pool)
                .await
                .expect("recategorise");
        }

        // Two tags the run minted, one of them since applied by hand:
        // removed_tags = 1, kept_tags = 1.
        let minted = tags_for(&pool, &batch, &["gifts", "travel"]).await;
        tag_account(&pool, &acct, minted.ids.get("travel").expect("travel")).await;

        let outcome = batches
            .discard(&batch, None)
            .await
            .expect("discard")
            .outcome;

        let payload: String =
            sqlx::query_scalar("SELECT payload FROM events WHERE kind = 'ImportBatchDiscarded'")
                .fetch_one(&pool)
                .await
                .expect("query event payload");
        let event: crate::Event = serde_json::from_str(&payload).expect("decode payload");

        let crate::Event::ImportBatchDiscarded {
            batch_id,
            removed_postings,
            removed_transactions,
            detached_adopted,
            freed_tombstones,
            other_batch_references_removed,
            other_batch_references_tombstoned,
            edited_postings,
            reconciled_postings,
            flagged_postings,
            removed_tags,
            kept_tags,
            removed_accounts,
            kept_accounts,
            reverted_fields,
            reverted_edits,
            kept_edits,
            kept_added_postings,
            restored_transactions,
            snapshot,
        } = event
        else {
            panic!("the discard appended an event of the wrong kind");
        };

        assert_eq!(batch_id, batch);
        assert_eq!(detached_adopted, 1, "one adopted reference");
        assert_eq!(reconciled_postings, 2, "two postings in the reconciled run");
        assert_eq!(
            removed_transactions, 3,
            "the reconciled, flagged and swept transactions all emptied"
        );
        assert_eq!(flagged_postings, 4, "four postings in the flagged run");
        assert_eq!(
            other_batch_references_removed, 5,
            "five adoptions rode the swept transaction down"
        );
        assert_eq!(freed_tombstones, 6, "six references were already orphaned");
        assert_eq!(
            other_batch_references_tombstoned, 7,
            "seven adoptions outlived their postings on a surviving transaction"
        );
        assert_eq!(edited_postings, 8, "eight postings were recategorised");
        assert_eq!(
            removed_postings, 14,
            "2 reconciled + 4 flagged + 1 swept + 7 surviving-collateral"
        );
        assert_eq!(removed_tags, 1, "the unused tag went with the run");
        assert_eq!(kept_tags, 1, "the tag applied by hand stayed");
        assert_eq!(
            (removed_accounts, kept_accounts, reverted_fields),
            (0, 0, 0),
            "the batch declared nothing"
        );
        assert_eq!(
            (
                reverted_edits,
                kept_edits,
                kept_added_postings,
                restored_transactions
            ),
            (0, 0, 0, 0),
            "the batch edited and deleted nothing"
        );
        assert_eq!(snapshot, None, "this discard took no snapshot");

        // The same nine values via the outcome, so a mapping that is
        // self-consistently wrong in both surfaces still cannot pass.
        assert_eq!(
            usize::try_from(removed_postings).expect("fits"),
            outcome.removed_postings
        );
        assert_eq!(
            usize::try_from(removed_transactions).expect("fits"),
            outcome.removed_transactions
        );
        assert_eq!(
            usize::try_from(detached_adopted).expect("fits"),
            outcome.detached_adopted
        );
        assert_eq!(
            usize::try_from(freed_tombstones).expect("fits"),
            outcome.freed_tombstones
        );
        assert_eq!(
            usize::try_from(other_batch_references_removed).expect("fits"),
            outcome.other_batch_references_removed
        );
        assert_eq!(
            usize::try_from(other_batch_references_tombstoned).expect("fits"),
            outcome.other_batch_references_tombstoned
        );
        assert_eq!(
            usize::try_from(edited_postings).expect("fits"),
            outcome.edited_postings
        );
        assert_eq!(
            usize::try_from(reconciled_postings).expect("fits"),
            outcome.reconciled_postings
        );
        assert_eq!(
            usize::try_from(flagged_postings).expect("fits"),
            outcome.flagged_postings
        );
        assert_eq!(
            usize::try_from(removed_tags).expect("fits"),
            outcome.removed_tags
        );
        assert_eq!(usize::try_from(kept_tags).expect("fits"), outcome.kept_tags);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_edited_posting_is_removed_and_counted(pool: SqlitePool) {
        let batches = ImportBatchService::new(pool.clone());
        let batch = batches.open(None, "csv").await.expect("open");
        let acct = account(&pool, "Checking").await;
        let elsewhere = account(&pool, "Savings").await;
        let (tx, posting) = transaction_with_posting(&pool, &acct).await;
        attach(&pool, &batch, &tx, &posting, &acct, true).await;
        // The user recategorises the leg. The reference keeps the account the
        // document named, so the two now disagree.
        sqlx::query("UPDATE postings SET account_id = ? WHERE id = ?")
            .bind(elsewhere.to_string())
            .bind(posting.to_string())
            .execute(&pool)
            .await
            .expect("recategorise");

        let outcome = batches
            .discard(&batch, None)
            .await
            .expect("discard")
            .outcome;

        assert_eq!(
            outcome.removed_postings, 1,
            "an edit does not save a posting the run created"
        );
        assert_eq!(outcome.edited_postings, 1);
        assert_eq!(outcome.reconciled_postings, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_reconciled_posting_is_removed_and_counted(pool: SqlitePool) {
        let batches = ImportBatchService::new(pool.clone());
        let batch = batches.open(None, "csv").await.expect("open");
        let acct = account(&pool, "Checking").await;
        let (tx, posting) = transaction_with_posting(&pool, &acct).await;
        attach(&pool, &batch, &tx, &posting, &acct, true).await;
        sqlx::query("UPDATE transactions SET reconciliation = 'reconciled' WHERE id = ?")
            .bind(tx.to_string())
            .execute(&pool)
            .await
            .expect("reconcile");

        let outcome = batches
            .discard(&batch, None)
            .await
            .expect("discard")
            .outcome;

        assert_eq!(outcome.removed_postings, 1);
        assert_eq!(outcome.reconciled_postings, 1);
        assert_eq!(
            outcome.edited_postings, 0,
            "reconciling changes no value the reference records"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_posting_whose_amount_changed_is_counted_as_edited(pool: SqlitePool) {
        // The edit predicate is a three-way disjunction and only its
        // account_id arm was exercised. Correcting an amount is the more
        // common edit to an imported row than recategorising it.
        let batches = ImportBatchService::new(pool.clone());
        let batch = batches.open(None, "csv").await.expect("open");
        let acct = account(&pool, "Checking").await;
        let (tx, posting) = transaction_with_posting(&pool, &acct).await;
        attach(&pool, &batch, &tx, &posting, &acct, true).await;
        sqlx::query("UPDATE postings SET amount = '55' WHERE id = ?")
            .bind(posting.to_string())
            .execute(&pool)
            .await
            .expect("correct the amount");

        let outcome = batches
            .discard(&batch, None)
            .await
            .expect("discard")
            .outcome;

        assert_eq!(
            outcome.edited_postings, 1,
            "a corrected amount is an edit the user is about to lose"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_materialised_residual_is_not_mistaken_for_an_edit(pool: SqlitePool) {
        // An elided leg records no amount on its reference and is given the
        // document's residual on its posting, so the two legitimately differ
        // from the moment of import. A null-safe comparison alone reports
        // every such leg as edited by a user who never touched it.
        let batches = ImportBatchService::new(pool.clone());
        let batch = batches.open(None, "csv").await.expect("open");
        let acct = account(&pool, "Checking").await;
        let (tx, posting) = transaction_with_posting(&pool, &acct).await;
        let reference = attach(&pool, &batch, &tx, &posting, &acct, true).await;
        // As `import_exec` writes an elided leg: the posting carries the
        // residual, the reference fingerprints the empty amount.
        sqlx::query("UPDATE transaction_sources SET amount = NULL, commodity = NULL WHERE id = ?")
            .bind(reference.to_string())
            .execute(&pool)
            .await
            .expect("elide the reference amount");

        let outcome = batches
            .discard(&batch, None)
            .await
            .expect("discard")
            .outcome;

        assert_eq!(outcome.removed_postings, 1);
        assert_eq!(
            outcome.edited_postings, 0,
            "the import itself wrote this difference; the user changed nothing"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_tagged_posting_and_its_tagged_transaction_are_removed(pool: SqlitePool) {
        // posting_tags, transaction_tags and the two metadata tables do not cascade
        // from the rows discard deletes, so each needs its own DELETE. Without
        // them a discard of anything the user had tagged aborts on a foreign
        // key violation instead of running.
        let batches = ImportBatchService::new(pool.clone());
        let batch = batches.open(None, "csv").await.expect("open");
        let acct = account(&pool, "Checking").await;
        let (tx, posting) = transaction_with_posting(&pool, &acct).await;
        attach(&pool, &batch, &tx, &posting, &acct, true).await;

        let tag = crate::TagService::new(pool.clone())
            .create_path(&bc_models::TagPath::new(["groceries"]).expect("valid tag path"))
            .await
            .expect("create tag");
        sqlx::query("INSERT INTO posting_tags (posting_id, tag_id) VALUES (?, ?)")
            .bind(posting.to_string())
            .bind(tag.to_string())
            .execute(&pool)
            .await
            .expect("tag the posting");
        sqlx::query("INSERT INTO transaction_tags (transaction_id, tag_id) VALUES (?, ?)")
            .bind(tx.to_string())
            .bind(tag.to_string())
            .execute(&pool)
            .await
            .expect("tag the transaction");
        sqlx::query("INSERT INTO metadata_keys (key, value_type, created_at) VALUES (?, ?, ?)")
            .bind("settled")
            .bind("date")
            .bind("2026-01-15T00:00:00Z")
            .execute(&pool)
            .await
            .expect("register the key");
        sqlx::query(
            "INSERT INTO transaction_metadata (transaction_id, key, position, value_text) \
             VALUES (?, ?, 0, ?)",
        )
        .bind(tx.to_string())
        .bind("settled")
        .bind("2026-01-16")
        .execute(&pool)
        .await
        .expect("annotate the transaction");

        let outcome = batches
            .discard(&batch, None)
            .await
            .expect("a tagged batch discards")
            .outcome;

        assert_eq!(outcome.removed_postings, 1);
        assert_eq!(outcome.removed_transactions, 1);
        assert_eq!(count(&pool, "SELECT COUNT(*) FROM posting_tags").await, 0);
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM transaction_tags").await,
            0
        );
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM transaction_metadata").await,
            0
        );
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM tags").await,
            1,
            "the tag itself is not the batch's to delete"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_surviving_transactions_positions_are_left_contiguous(pool: SqlitePool) {
        // Every other writer keeps positions contiguous from zero, and
        // `TransferService::merge` places its posting at the survivor's
        // posting *count* — so a gap left here would collide with an existing
        // position and scramble the leg order on the next merge.
        let batches = ImportBatchService::new(pool.clone());
        let batch = batches.open(None, "csv").await.expect("open");
        let acct = account(&pool, "Checking").await;
        let (tx, first) = transaction_with_posting(&pool, &acct).await;
        let second = add_posting(&pool, &tx, &acct).await;
        let third = add_posting(&pool, &tx, &acct).await;
        // Discard the middle leg only, which is the one that leaves a gap.
        attach(&pool, &batch, &tx, &second, &acct, true).await;

        let outcome = batches
            .discard(&batch, None)
            .await
            .expect("discard")
            .outcome;

        assert_eq!(outcome.removed_transactions, 0, "two legs still stand");
        let positions: Vec<i64> = sqlx::query_scalar(
            "SELECT position FROM postings WHERE transaction_id = ? ORDER BY position",
        )
        .bind(tx.to_string())
        .fetch_all(&pool)
        .await
        .expect("read positions");
        assert_eq!(
            positions,
            vec![0, 1],
            "the gap the removed leg left must be closed, not preserved"
        );
        let surviving: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM postings WHERE transaction_id = ? ORDER BY position",
        )
        .bind(tx.to_string())
        .fetch_all(&pool)
        .await
        .expect("read survivors");
        assert_eq!(
            surviving,
            vec![first.to_string(), third.to_string()],
            "renumbering must preserve the surviving legs' relative order"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_untouched_posting_counts_as_neither(pool: SqlitePool) {
        let batches = ImportBatchService::new(pool.clone());
        let batch = batches.open(None, "csv").await.expect("open");
        let acct = account(&pool, "Checking").await;
        let (tx, posting) = transaction_with_posting(&pool, &acct).await;
        attach(&pool, &batch, &tx, &posting, &acct, true).await;

        let outcome = batches
            .discard(&batch, None)
            .await
            .expect("discard")
            .outcome;

        assert_eq!(outcome.edited_postings, 0);
        assert_eq!(outcome.reconciled_postings, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_incomplete_batch_discards_from_its_rows(pool: SqlitePool) {
        let batches = ImportBatchService::new(pool.clone());
        let batch = batches.open(None, "csv").await.expect("open");
        let acct = account(&pool, "Checking").await;
        let (tx, posting) = transaction_with_posting(&pool, &acct).await;
        attach(&pool, &batch, &tx, &posting, &acct, true).await;
        // Never closed: the counts say nothing, the rows say everything.

        let outcome = batches
            .discard(&batch, None)
            .await
            .expect("discard")
            .outcome;

        assert_eq!(outcome.removed_postings, 1);
        let record = batches.find_by_id(&batch).await.expect("find");
        assert!(record.discarded_at.is_some());
        assert_eq!(record.counts, None);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn discarding_twice_is_refused(pool: SqlitePool) {
        let batches = ImportBatchService::new(pool.clone());
        let batch = batches.open(None, "csv").await.expect("open");
        batches.discard(&batch, None).await.expect("first discard");

        let result = batches.discard(&batch, None).await;

        assert!(matches!(result, Err(crate::BcError::InvalidInput(_))));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn discarding_an_unknown_batch_is_not_found(pool: SqlitePool) {
        let batches = ImportBatchService::new(pool.clone());
        let result = batches.discard(&ImportBatchId::new(), None).await;
        assert!(matches!(result, Err(crate::BcError::NotFound(_))));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_discard_appends_one_event(pool: SqlitePool) {
        let batches = ImportBatchService::new(pool.clone());
        let batch = batches.open(None, "csv").await.expect("open");
        let acct = account(&pool, "Checking").await;
        let (tx, posting) = transaction_with_posting(&pool, &acct).await;
        attach(&pool, &batch, &tx, &posting, &acct, true).await;

        batches.discard(&batch, None).await.expect("discard");

        let kinds: Vec<String> =
            sqlx::query_scalar("SELECT kind FROM events WHERE kind = 'ImportBatchDiscarded'")
                .fetch_all(&pool)
                .await
                .expect("query events");
        assert_eq!(
            kinds.len(),
            1,
            "one event describes the whole discard, not one per row"
        );
    }

    /// Counts rows for a `SELECT COUNT(*)` query.
    /// Attaches a reference with no batch at all, as the public
    /// `SourceService::attach` does for a hand-recorded provenance.
    async fn attach_unbatched(
        pool: &SqlitePool,
        transaction_id: &TransactionId,
        posting_id: &PostingId,
        account_id: &AccountId,
    ) {
        let source = SourceRef::builder()
            .id(SourceRefId::new())
            .transaction_id(transaction_id.clone())
            .posting_id(Some(posting_id.clone()))
            .account_id(account_id.clone())
            .date(date(2026, 1, 15))
            .narration("ACME")
            .amount(Some(Amount::new(
                Decimal::from(50_i32),
                CommodityCode::new("AUD"),
            )))
            .reference(None)
            .occurrence(0)
            .import_batch_id(None)
            .owns_posting(true)
            .created_at(Timestamp::now())
            .build();
        crate::SourceService::new(pool.clone())
            .attach(&source)
            .await
            .expect("attach");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_batch_a_later_batch_built_on_cannot_be_discarded(pool: SqlitePool) {
        let batches = ImportBatchService::new(pool.clone());
        let older = batches.open(None, "csv").await.expect("open older");
        let newer = batches.open(None, "ledger").await.expect("open newer");
        let acct = account(&pool, "Checking").await;
        let other = account(&pool, "Groceries").await;
        let (tx, posting) = transaction_with_posting(&pool, &acct).await;
        attach(&pool, &older, &tx, &posting, &acct, true).await;
        let counter = add_posting(&pool, &tx, &other).await;
        attach(&pool, &newer, &tx, &counter, &other, true).await;

        let err = batches.discard(&older, None).await.expect_err("blocked");

        let BcError::DiscardBlocked { batch, dependants } = err else {
            panic!("expected DiscardBlocked, got {err:?}");
        };
        assert_eq!(batch, older);
        let [dependant] = dependants.as_slice() else {
            panic!("expected one dependant, got {dependants:?}");
        };
        assert_eq!(dependant.batch_id, newer);
        assert_eq!(dependant.importer, "ledger");
        assert_eq!(dependant.postings, 1);
        assert_eq!(dependant.transactions, 1);
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM postings").await,
            2,
            "a refused discard touches nothing"
        );
        assert_eq!(
            count(
                &pool,
                "SELECT COUNT(*) FROM import_batches WHERE discarded_at IS NOT NULL"
            )
            .await,
            0
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn dependants_are_listed_newest_first_with_their_counts(pool: SqlitePool) {
        let batches = ImportBatchService::new(pool.clone());
        let oldest = batches.open(None, "csv").await.expect("open oldest");
        let middle = batches.open(None, "csv").await.expect("open middle");
        let newest = batches.open(None, "ledger").await.expect("open newest");
        let acct = account(&pool, "Checking").await;
        let other = account(&pool, "Groceries").await;
        let mut slots = Slots(0);
        // Two transactions the oldest run owns, each with two of its legs, so
        // the self-join has a duplicate to collapse.
        let (tx_a, _) = owned_transaction(&pool, &oldest, &acct, 2, &mut slots).await;
        let (tx_b, _) = owned_transaction(&pool, &oldest, &acct, 2, &mut slots).await;
        // The middle run adds one leg to each; the newest adds one to the first.
        let middle_a = add_posting(&pool, &tx_a, &other).await;
        attach_at(&pool, &middle, &tx_a, &middle_a, &other, true, 0).await;
        let middle_b = add_posting(&pool, &tx_b, &other).await;
        attach_at(&pool, &middle, &tx_b, &middle_b, &other, true, 1).await;
        let newest_a = add_posting(&pool, &tx_a, &other).await;
        attach_at(&pool, &newest, &tx_a, &newest_a, &other, true, 2).await;

        let err = batches.discard(&oldest, None).await.expect_err("blocked");

        let BcError::DiscardBlocked { dependants, .. } = err else {
            panic!("expected DiscardBlocked, got {err:?}");
        };
        let ids: Vec<&ImportBatchId> = dependants.iter().map(|d| &d.batch_id).collect();
        assert_eq!(
            ids,
            vec![&newest, &middle],
            "newest first: the order to discard in"
        );
        let counts: Vec<(usize, usize)> = dependants
            .iter()
            .map(|d| (d.postings, d.transactions))
            .collect();
        assert_eq!(
            counts,
            vec![(1, 1), (2, 2)],
            "each of the oldest run's two legs per transaction must not double the count"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn the_service_short_circuit_reports_the_same_block(pool: SqlitePool) {
        let batches = ImportBatchService::new(pool.clone());
        let older = batches.open(None, "csv").await.expect("open older");
        let newer = batches.open(None, "csv").await.expect("open newer");
        let acct = account(&pool, "Checking").await;
        let other = account(&pool, "Groceries").await;
        let (tx, posting) = transaction_with_posting(&pool, &acct).await;
        attach(&pool, &older, &tx, &posting, &acct, true).await;
        let counter = add_posting(&pool, &tx, &other).await;
        attach(&pool, &newer, &tx, &counter, &other, true).await;

        let err = batches
            .ensure_discardable(&older)
            .await
            .expect_err("blocked");

        assert!(
            matches!(err, BcError::DiscardBlocked { .. }),
            "the pre-snapshot check must refuse exactly what discard refuses, got {err:?}"
        );
    }

    /// A shape in which another reference sits on this batch's transaction
    /// without depending on it, so the discard must go ahead.
    #[derive(Clone, Copy, Debug)]
    enum Harmless {
        /// The other batch is older: this batch's legs were the counter-legs.
        OtherIsOlder,
        /// The other batch adopted this batch's leg rather than owning one.
        OtherAdopted,
        /// The other batch's leg was deleted by the user, leaving a tombstone.
        OtherTombstoned,
        /// The other reference was attached by hand, with no batch.
        OtherHasNoBatch,
        /// The other batch was already discarded.
        OtherDiscarded,
        /// This batch only adopted its leg, so the discard removes no posting.
        ThisOnlyAdopted,
    }

    /// Builds `shape` around one transaction, returning the batch under test.
    async fn harmless_shape(pool: &SqlitePool, shape: Harmless) -> ImportBatchId {
        let batches = ImportBatchService::new(pool.clone());
        let (this, other_batch) = if matches!(shape, Harmless::OtherIsOlder) {
            let other = batches.open(None, "csv").await.expect("open other");
            let this = batches.open(None, "csv").await.expect("open this");
            (this, other)
        } else {
            let this = batches.open(None, "csv").await.expect("open this");
            let other = batches.open(None, "csv").await.expect("open other");
            (this, other)
        };
        let acct = account(pool, "Checking").await;
        let other_acct = account(pool, "Groceries").await;
        let (tx, posting) = transaction_with_posting(pool, &acct).await;
        let this_owns = !matches!(shape, Harmless::ThisOnlyAdopted);
        attach(pool, &this, &tx, &posting, &acct, this_owns).await;

        match shape {
            Harmless::OtherIsOlder | Harmless::OtherDiscarded | Harmless::ThisOnlyAdopted => {
                let counter = add_posting(pool, &tx, &other_acct).await;
                attach(pool, &other_batch, &tx, &counter, &other_acct, true).await;
            }
            Harmless::OtherAdopted => {
                attach_at(pool, &other_batch, &tx, &posting, &acct, false, 1).await;
            }
            Harmless::OtherTombstoned => {
                let counter = add_posting(pool, &tx, &other_acct).await;
                let reference = attach(pool, &other_batch, &tx, &counter, &other_acct, true).await;
                sqlx::query("UPDATE transaction_sources SET posting_id = NULL WHERE id = ?")
                    .bind(reference.to_string())
                    .execute(pool)
                    .await
                    .expect("tombstone");
                sqlx::query("DELETE FROM postings WHERE id = ?")
                    .bind(counter.to_string())
                    .execute(pool)
                    .await
                    .expect("delete posting");
            }
            Harmless::OtherHasNoBatch => {
                let counter = add_posting(pool, &tx, &other_acct).await;
                attach_unbatched(pool, &tx, &counter, &other_acct).await;
            }
        }
        if matches!(shape, Harmless::OtherDiscarded) {
            batches
                .discard(&other_batch, None)
                .await
                .expect("discard other");
        }

        this
    }

    /// Builds `shape` around one transaction and discards the batch under test.
    async fn discard_harmless_shape(pool: &SqlitePool, shape: Harmless) -> Outcome {
        let this = harmless_shape(pool, shape).await;
        ImportBatchService::new(pool.clone())
            .discard(&this, None)
            .await
            .expect("not blocked")
            .outcome
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_older_batch_on_the_transaction_does_not_block(pool: SqlitePool) {
        let outcome = discard_harmless_shape(&pool, Harmless::OtherIsOlder).await;
        assert_eq!(outcome.removed_postings, 1);
        assert_eq!(outcome.removed_transactions, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_later_batch_that_only_adopted_does_not_block(pool: SqlitePool) {
        let outcome = discard_harmless_shape(&pool, Harmless::OtherAdopted).await;
        assert_eq!(outcome.other_batch_references_removed, 1);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_later_batchs_tombstone_does_not_block(pool: SqlitePool) {
        let outcome = discard_harmless_shape(&pool, Harmless::OtherTombstoned).await;
        assert_eq!(outcome.removed_transactions, 1);
        assert_eq!(outcome.other_batch_references_removed, 1);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_hand_attached_reference_does_not_block(pool: SqlitePool) {
        let outcome = discard_harmless_shape(&pool, Harmless::OtherHasNoBatch).await;
        assert_eq!(outcome.removed_postings, 1);
        assert_eq!(outcome.removed_transactions, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_already_discarded_later_batch_does_not_block(pool: SqlitePool) {
        let outcome = discard_harmless_shape(&pool, Harmless::OtherDiscarded).await;
        assert_eq!(outcome.removed_postings, 1);
        assert_eq!(outcome.removed_transactions, 1);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_batch_that_only_adopted_is_not_blocked(pool: SqlitePool) {
        let outcome = discard_harmless_shape(&pool, Harmless::ThisOnlyAdopted).await;
        assert_eq!(outcome.detached_adopted, 1);
        assert_eq!(outcome.removed_postings, 0);
    }

    /// Creates `paths` through the tag service and records every minted row
    /// against `batch`, the way `Commit::ensure_tags` does.
    async fn tags_for(
        pool: &SqlitePool,
        batch: &ImportBatchId,
        paths: &[&str],
    ) -> crate::CreatedTags {
        let parsed: Vec<TagPath> = paths.iter().map(|p| p.parse().expect("path")).collect();
        let created = crate::TagService::new(pool.clone())
            .create_paths(&parsed)
            .await
            .expect("create tags");
        ImportBatchService::new(pool.clone())
            .record_tags(batch, &created.minted)
            .await
            .expect("record tags");
        created
    }

    /// Applies `tag` to `account` by hand.
    async fn tag_account(pool: &SqlitePool, account: &AccountId, tag: &TagId) {
        sqlx::query("INSERT INTO account_tags (account_id, tag_id) VALUES (?, ?)")
            .bind(account.to_string())
            .bind(tag.to_string())
            .execute(pool)
            .await
            .expect("tag account");
    }

    /// Opens a batch owning one leg on one transaction, so a discard has
    /// something to remove besides its tags.
    async fn batch_with_a_leg(pool: &SqlitePool) -> (ImportBatchId, AccountId, TransactionId) {
        let batch = ImportBatchService::new(pool.clone())
            .open(None, "csv")
            .await
            .expect("open");
        let acct = account(pool, "Checking").await;
        let (tx, posting) = transaction_with_posting(pool, &acct).await;
        attach(pool, &batch, &tx, &posting, &acct, true).await;
        (batch, acct, tx)
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_unused_tag_and_its_minted_ancestor_go_with_the_batch(pool: SqlitePool) {
        let (batch, _, _) = batch_with_a_leg(&pool).await;
        tags_for(&pool, &batch, &["food:groceries"]).await;

        let outcome = ImportBatchService::new(pool.clone())
            .discard(&batch, None)
            .await
            .expect("discard")
            .outcome;

        assert_eq!(outcome.removed_tags, 2, "food and food:groceries");
        assert_eq!(outcome.kept_tags, 0);
        assert_eq!(count(&pool, "SELECT COUNT(*) FROM tags").await, 0);
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM import_batch_tags").await,
            0,
            "the batch's record is dropped with the discard"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_ancestor_with_a_surviving_child_is_kept(pool: SqlitePool) {
        let (batch, _, _) = batch_with_a_leg(&pool).await;
        tags_for(&pool, &batch, &["food:groceries"]).await;
        // A sibling created by hand afterwards, under the run's ancestor.
        crate::TagService::new(pool.clone())
            .create_path(&"food:dining".parse().expect("path"))
            .await
            .expect("create by hand");

        let outcome = ImportBatchService::new(pool.clone())
            .discard(&batch, None)
            .await
            .expect("discard")
            .outcome;

        assert_eq!(outcome.removed_tags, 1, "food:groceries");
        assert_eq!(outcome.kept_tags, 1, "food still has a child");
        assert_eq!(count(&pool, "SELECT COUNT(*) FROM tags").await, 2);
    }

    /// Where a tag the run created has since been applied by hand.
    #[derive(Clone, Copy, Debug)]
    enum Applied {
        Posting,
        Transaction,
        Account,
        BudgetFilter,
    }

    /// Mints `food:groceries` on a batch and applies the leaf as `applied`
    /// outside the batch, returning the batch.
    async fn leaf_applied(pool: &SqlitePool, applied: Applied) -> ImportBatchId {
        let (batch, acct, _) = batch_with_a_leg(pool).await;
        let minted = tags_for(pool, &batch, &["food:groceries"]).await;
        let leaf = minted.ids.get("food:groceries").expect("leaf").to_string();
        match applied {
            Applied::Posting => {
                // A posting outside the batch, so the discard does not take
                // the membership with it.
                let elsewhere = account(pool, "Savings").await;
                let (_, posting) = transaction_with_posting(pool, &elsewhere).await;
                sqlx::query("INSERT INTO posting_tags (posting_id, tag_id) VALUES (?, ?)")
                    .bind(posting.to_string())
                    .bind(&leaf)
                    .execute(pool)
                    .await
                    .expect("tag posting");
            }
            Applied::Transaction => {
                let elsewhere = account(pool, "Savings").await;
                let (tx, _) = transaction_with_posting(pool, &elsewhere).await;
                sqlx::query("INSERT INTO transaction_tags (transaction_id, tag_id) VALUES (?, ?)")
                    .bind(tx.to_string())
                    .bind(&leaf)
                    .execute(pool)
                    .await
                    .expect("tag transaction");
            }
            Applied::Account => {
                tag_account(pool, &acct, minted.ids.get("food:groceries").expect("leaf")).await;
            }
            Applied::BudgetFilter => {
                sqlx::query("INSERT INTO budgets (id, account_id, created_at) VALUES (?, ?, ?)")
                    .bind("budget_1")
                    .bind(acct.to_string())
                    .bind(Timestamp::now().to_string())
                    .execute(pool)
                    .await
                    .expect("budget");
                sqlx::query(
                    "INSERT INTO budget_revisions \
                     (id, budget_id, effective_from, period, rollover, intent, tag_filter, \
                      created_at) \
                     VALUES (?, ?, ?, ?, ?, 'limit', ?, ?)",
                )
                .bind("budget_revision_1")
                .bind("budget_1")
                .bind("2026-01-01")
                .bind("\"monthly\"")
                .bind("reset_to_zero")
                .bind(&leaf)
                .bind(Timestamp::now().to_string())
                .execute(pool)
                .await
                .expect("revision");
            }
        }

        batch
    }

    /// Mints `food:groceries` on a batch, applies the leaf as `applied`
    /// outside the batch, and discards.
    async fn discard_with_leaf_applied(pool: &SqlitePool, applied: Applied) -> Outcome {
        let batch = leaf_applied(pool, applied).await;
        ImportBatchService::new(pool.clone())
            .discard(&batch, None)
            .await
            .expect("discard")
            .outcome
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_tag_applied_to_a_posting_by_hand_is_kept(pool: SqlitePool) {
        let outcome = discard_with_leaf_applied(&pool, Applied::Posting).await;
        assert_eq!(outcome.kept_tags, 2, "the leaf, and the ancestor it keeps");
        assert_eq!(outcome.removed_tags, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_tag_applied_to_a_transaction_by_hand_is_kept(pool: SqlitePool) {
        let outcome = discard_with_leaf_applied(&pool, Applied::Transaction).await;
        assert_eq!(outcome.kept_tags, 2);
        assert_eq!(outcome.removed_tags, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_tag_applied_to_an_account_by_hand_is_kept(pool: SqlitePool) {
        let outcome = discard_with_leaf_applied(&pool, Applied::Account).await;
        assert_eq!(outcome.kept_tags, 2);
        assert_eq!(outcome.removed_tags, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_tag_used_as_a_budget_filter_is_kept(pool: SqlitePool) {
        let outcome = discard_with_leaf_applied(&pool, Applied::BudgetFilter).await;
        assert_eq!(outcome.kept_tags, 2);
        assert_eq!(outcome.removed_tags, 0);
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM budget_revisions").await,
            1
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_tag_a_later_batch_reused_is_kept(pool: SqlitePool) {
        let (older, _, _) = batch_with_a_leg(&pool).await;
        let minted = tags_for(&pool, &older, &["food:groceries"]).await;
        // The later run names the same path, mints nothing, and tags its own
        // leg — on a transaction of its own, so it is no dependant of the
        // older run.
        let batches = ImportBatchService::new(pool.clone());
        let newer = batches.open(None, "csv").await.expect("open newer");
        let reused = tags_for(&pool, &newer, &["food:groceries"]).await;
        assert!(reused.minted.is_empty(), "nothing new to mint");
        let elsewhere = account(&pool, "Savings").await;
        let (tx, posting) = transaction_with_posting(&pool, &elsewhere).await;
        attach_at(&pool, &newer, &tx, &posting, &elsewhere, true, 1).await;
        sqlx::query("INSERT INTO posting_tags (posting_id, tag_id) VALUES (?, ?)")
            .bind(posting.to_string())
            .bind(minted.ids.get("food:groceries").expect("leaf").to_string())
            .execute(&pool)
            .await
            .expect("tag posting");

        let outcome = batches
            .discard(&older, None)
            .await
            .expect("discard")
            .outcome;

        assert_eq!(outcome.kept_tags, 2);
        assert_eq!(outcome.removed_tags, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_tag_deleted_by_hand_before_the_discard_is_a_no_op(pool: SqlitePool) {
        let (batch, _, _) = batch_with_a_leg(&pool).await;
        let minted = tags_for(&pool, &batch, &["food:groceries"]).await;
        let root = minted.minted.first().expect("root").clone();
        crate::TagService::new(pool.clone())
            .delete(&root)
            .await
            .expect("delete by hand");

        let outcome = ImportBatchService::new(pool.clone())
            .discard(&batch, None)
            .await
            .expect("discard")
            .outcome;

        assert_eq!(outcome.removed_tags, 0);
        assert_eq!(outcome.kept_tags, 0);
    }

    async fn count(pool: &SqlitePool, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql)
            .fetch_one(pool)
            .await
            .expect("count")
    }

    // MARK: Declarations

    /// The services an import run needs, over one pool.
    struct Importer {
        pool: SqlitePool,
        transactions: crate::TransactionService,
        sources: crate::SourceService,
        accounts: crate::AccountService,
        commodities: crate::CommodityService,
        tags: crate::TagService,
        batches: ImportBatchService,
    }

    impl Importer {
        /// Builds the services with the default commodities seeded, so a
        /// declared `AUD` resolves.
        async fn new(pool: &SqlitePool) -> Self {
            let commodities = crate::CommodityService::new(pool.clone());
            commodities.seed_defaults().await.expect("seed commodities");
            Self {
                pool: pool.clone(),
                transactions: crate::TransactionService::new(pool.clone()),
                sources: crate::SourceService::new(pool.clone()),
                accounts: crate::AccountService::new(pool.clone()),
                commodities,
                tags: crate::TagService::new(pool.clone()),
                batches: ImportBatchService::new(pool.clone()),
            }
        }

        /// Runs an import of `decls` and `raws`, returning its batch.
        async fn run(&self, decls: &[Declaration], raws: &[RawTransaction]) -> ImportBatchId {
            crate::execute_import(
                &self.transactions,
                &self.sources,
                &self.accounts,
                &self.commodities,
                &self.tags,
                &self.batches,
                None,
                "test",
                decls,
                raws,
                false,
            )
            .await
            .expect("import")
            .batch_id
        }

        /// Discards `batch`.
        async fn discard(&self, batch: &ImportBatchId) -> Outcome {
            self.batches
                .discard(batch, None)
                .await
                .expect("discard")
                .outcome
        }

        /// Stores `path` by hand, with no opening date and no commodities.
        async fn store(&self, path: &str) -> AccountId {
            self.accounts
                .create_path(
                    &PathSpec::builder()
                        .path(AccountPath::parse(path).expect("a valid path"))
                        .build(),
                )
                .await
                .expect("store the account")
        }

        /// The id stored at `path`, if any.
        async fn id_at(&self, path: &str) -> Option<AccountId> {
            let resolver = AccountResolver::load(&self.accounts)
                .await
                .expect("load the account tree");
            let Resolution::Resolved { id, .. } =
                resolver.resolve(&AccountPath::parse(path).expect("a valid path"))
            else {
                return None;
            };
            Some(id)
        }

        /// The stored account at `path`.
        async fn account_at(&self, path: &str) -> bc_models::Account {
            let id = self.id_at(path).await.expect("the account is stored");
            self.accounts.find_by_id(&id).await.expect("the account")
        }

        /// The id of the seeded commodity coded `code`.
        async fn commodity(&self, code: &str) -> CommodityId {
            self.commodities
                .list_all()
                .await
                .expect("list commodities")
                .into_iter()
                .find(|commodity| commodity.code() == code)
                .map(|commodity| commodity.id().clone())
                .expect("a seeded commodity")
        }

        /// Every stored account id, sorted.
        async fn account_ids(&self) -> Vec<String> {
            sqlx::query_scalar("SELECT id FROM accounts ORDER BY id")
                .fetch_all(&self.pool)
                .await
                .expect("list account ids")
        }
    }

    /// The location every fixture declaration reports.
    fn location() -> SourceLocation {
        SourceLocation::builder()
            .display("ledger.beancount")
            .build()
    }

    /// An `open` of `path` on 2026-01-01, declaring `codes`.
    fn open(path: &str, codes: &[&str]) -> Declaration {
        Declaration::Open(
            AccountOpen::builder()
                .date(date(2026, 1, 1))
                .account(path)
                .commodities(codes.iter().map(|code| (*code).to_owned()).collect())
                .source_location(location())
                .build(),
        )
    }

    /// A `close` of `path` on 2026-06-30.
    fn close(path: &str) -> Declaration {
        Declaration::Close(
            AccountClose::builder()
                .date(date(2026, 6, 30))
                .account(path)
                .source_location(location())
                .build(),
        )
    }

    /// A one-leg 50 AUD row on `Assets:Bank:Checking`.
    fn checking_row(description: &str) -> RawTransaction {
        RawTransaction::builder()
            .date(date(2026, 2, 1))
            .description(description)
            .postings(vec![
                RawPosting::builder()
                    .account("Assets:Bank:Checking")
                    .amount(Amount::new(
                        Decimal::from(50_i32),
                        CommodityCode::new("AUD"),
                    ))
                    .build(),
            ])
            .build()
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn discard_removes_created_accounts_and_ancestors(pool: SqlitePool) {
        let imp = Importer::new(&pool).await;
        let before = imp.account_ids().await;
        let batch = imp
            .run(
                &[open("Assets:Bank:Checking", &["AUD"])],
                &[checking_row("ACME")],
            )
            .await;
        assert_eq!(
            imp.account_ids().await.len(),
            before.len().checked_add(3).expect("fits"),
        );

        let outcome = imp.discard(&batch).await;

        assert_eq!(outcome.removed_accounts, 3, "Assets, Bank and Checking");
        assert_eq!(outcome.kept_accounts, 0);
        assert_eq!(outcome.reverted_fields, 0);
        assert_eq!(imp.account_ids().await, before);
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM account_commodities").await,
            0
        );
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM import_batch_accounts").await,
            0,
            "the batch's record is dropped with the discard"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn discard_keeps_account_a_later_batch_posted_into(pool: SqlitePool) {
        let imp = Importer::new(&pool).await;
        imp.store("Assets:Bank").await;
        let first = imp.run(&[open("Assets:Bank:Checking", &[])], &[]).await;
        imp.run(&[], &[checking_row("ACME")]).await;

        let outcome = imp.discard(&first).await;

        assert_eq!(outcome.kept_accounts, 1);
        assert_eq!(outcome.removed_accounts, 0);
        assert!(imp.id_at("Assets:Bank:Checking").await.is_some());
        assert_eq!(count(&pool, "SELECT COUNT(*) FROM postings").await, 1);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn discard_keeps_account_a_later_batch_filled(pool: SqlitePool) {
        let imp = Importer::new(&pool).await;
        imp.store("Assets:Bank").await;
        let first = imp.run(&[open("Assets:Bank:Checking", &[])], &[]).await;
        imp.run(&[close("Assets:Bank:Checking")], &[]).await;

        let outcome = imp.discard(&first).await;

        assert_eq!(outcome.kept_accounts, 1);
        assert_eq!(outcome.removed_accounts, 0);
        assert_eq!(
            imp.account_at("Assets:Bank:Checking").await.closed_on(),
            Some(date(2026, 6, 30)),
            "the later run's close stands"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn discard_keeps_account_given_a_child_by_hand(pool: SqlitePool) {
        let imp = Importer::new(&pool).await;
        imp.store("Assets:Bank").await;
        let batch = imp.run(&[open("Assets:Bank:Checking", &[])], &[]).await;
        imp.store("Assets:Bank:Checking:Joint").await;

        let outcome = imp.discard(&batch).await;

        assert_eq!(outcome.kept_accounts, 1);
        assert_eq!(outcome.removed_accounts, 0);
        assert!(imp.id_at("Assets:Bank:Checking:Joint").await.is_some());
    }

    /// A change made by hand to an account a run created.
    #[derive(Clone, Copy, Debug)]
    enum Edit {
        OpenedOn,
        Commodities,
        Close,
        Archive,
    }

    /// Applies `edit` to the account `id` through the account service.
    async fn edit_by_hand(imp: &Importer, id: &AccountId, edit: Edit) {
        match edit {
            Edit::OpenedOn => imp
                .accounts
                .set_opened_on(id, Some(date(2025, 7, 1)))
                .await
                .expect("edit the opening date"),
            Edit::Commodities => {
                let usd = imp.commodity("USD").await;
                imp.accounts
                    .set_commodities(id, &[usd])
                    .await
                    .expect("edit the commodity list");
            }
            Edit::Close => imp
                .accounts
                .close(id, date(2026, 7, 31), Cascade::Reject)
                .await
                .expect("close by hand"),
            Edit::Archive => imp
                .accounts
                .archive(id, Cascade::Reject)
                .await
                .expect("archive by hand"),
        }
    }

    /// Creates `Assets:Bank:Checking` under a stored `Assets:Bank` in one run
    /// and applies `edit` by hand, returning the run's batch.
    async fn edited_after_run(pool: &SqlitePool, edit: Edit) -> (Importer, ImportBatchId) {
        let imp = Importer::new(pool).await;
        imp.store("Assets:Bank").await;
        let batch = imp
            .run(&[open("Assets:Bank:Checking", &["AUD"])], &[])
            .await;
        let id = imp
            .id_at("Assets:Bank:Checking")
            .await
            .expect("the run created it");
        edit_by_hand(&imp, &id, edit).await;
        (imp, batch)
    }

    /// Creates `Assets:Bank:Checking` under a stored `Assets:Bank` in one run,
    /// applies `edit` by hand, and discards the run.
    async fn discard_after_edit(pool: &SqlitePool, edit: Edit) -> (Importer, Outcome) {
        let (imp, batch) = edited_after_run(pool, edit).await;
        let outcome = imp.discard(&batch).await;
        (imp, outcome)
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn discard_keeps_a_created_account_whose_opening_date_changed(pool: SqlitePool) {
        let (imp, outcome) = discard_after_edit(&pool, Edit::OpenedOn).await;
        assert_eq!((outcome.kept_accounts, outcome.removed_accounts), (1, 0));
        assert_eq!(
            imp.account_at("Assets:Bank:Checking").await.opened_on(),
            Some(date(2025, 7, 1))
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn discard_keeps_a_created_account_whose_commodities_changed(pool: SqlitePool) {
        let (imp, outcome) = discard_after_edit(&pool, Edit::Commodities).await;
        assert_eq!((outcome.kept_accounts, outcome.removed_accounts), (1, 0));
        assert_eq!(
            imp.account_at("Assets:Bank:Checking").await.commodities(),
            [imp.commodity("USD").await].as_slice()
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn discard_keeps_a_created_account_closed_by_hand(pool: SqlitePool) {
        let (imp, outcome) = discard_after_edit(&pool, Edit::Close).await;
        assert_eq!((outcome.kept_accounts, outcome.removed_accounts), (1, 0));
        assert_eq!(
            imp.account_at("Assets:Bank:Checking").await.closed_on(),
            Some(date(2026, 7, 31))
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn discard_keeps_a_created_account_archived_by_hand(pool: SqlitePool) {
        let (imp, outcome) = discard_after_edit(&pool, Edit::Archive).await;
        assert_eq!((outcome.kept_accounts, outcome.removed_accounts), (1, 0));
        assert!(
            imp.account_at("Assets:Bank:Checking")
                .await
                .archived_at()
                .is_some()
        );
    }

    /// The run's own close of an account it created is its own write, not a
    /// later edit, so the account still goes.
    #[sqlx::test(migrations = "./migrations")]
    async fn discard_removes_a_created_account_the_run_also_closed(pool: SqlitePool) {
        let imp = Importer::new(&pool).await;
        imp.store("Assets:Bank").await;
        let batch = imp
            .run(
                &[
                    open("Assets:Bank:Checking", &["AUD"]),
                    close("Assets:Bank:Checking"),
                ],
                &[],
            )
            .await;
        assert!(
            imp.account_at("Assets:Bank:Checking")
                .await
                .closed_on()
                .is_some(),
            "the fixture must close the account, or the removal proves nothing"
        );

        let outcome = imp.discard(&batch).await;

        assert_eq!((outcome.kept_accounts, outcome.removed_accounts), (0, 1));
        assert_eq!(imp.id_at("Assets:Bank:Checking").await, None);
    }

    /// A batch that never finished, having recorded the account it created;
    /// `edited` edits that account by hand afterwards.
    async fn unfinished(pool: &SqlitePool, edited: bool) -> (Importer, ImportBatchId) {
        let imp = Importer::new(pool).await;
        let batch = imp.batches.open(None, "test").await.expect("open batch");
        let id = imp.store("Assets:Cash").await;
        imp.batches
            .record_accounts(
                &batch,
                &[crate::ImportBatchAccountRecord::builder()
                    .account_id(id.clone())
                    .created(true)
                    .build()],
            )
            .await
            .expect("record the created account");
        if edited {
            edit_by_hand(&imp, &id, Edit::OpenedOn).await;
        }
        (imp, batch)
    }

    /// A batch that never finished records each account as it writes it, so
    /// its discard tells an edit made since from the run's own writes.
    async fn discard_unfinished(pool: &SqlitePool, edited: bool) -> (Importer, Outcome) {
        let (imp, batch) = unfinished(pool, edited).await;
        let outcome = imp.discard(&batch).await;
        (imp, outcome)
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_unfinished_batch_keeps_a_created_account_edited_since(pool: SqlitePool) {
        let (imp, outcome) = discard_unfinished(&pool, true).await;
        assert_eq!((outcome.kept_accounts, outcome.removed_accounts), (1, 0));
        assert!(imp.id_at("Assets:Cash").await.is_some());
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_unfinished_batch_removes_a_created_account_left_alone(pool: SqlitePool) {
        let (imp, outcome) = discard_unfinished(&pool, false).await;
        assert_eq!((outcome.kept_accounts, outcome.removed_accounts), (0, 1));
        assert_eq!(imp.id_at("Assets:Cash").await, None);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn discard_clears_filled_fields(pool: SqlitePool) {
        let imp = Importer::new(&pool).await;
        imp.store("Assets:Bank:Checking").await;
        let batch = imp
            .run(
                &[
                    open("Assets:Bank:Checking", &["AUD"]),
                    close("Assets:Bank:Checking"),
                ],
                &[],
            )
            .await;
        let filled = imp.account_at("Assets:Bank:Checking").await;
        assert_eq!(filled.opened_on(), Some(date(2026, 1, 1)));
        assert_eq!(filled.closed_on(), Some(date(2026, 6, 30)));
        assert_eq!(filled.commodities().len(), 1);

        let outcome = imp.discard(&batch).await;

        assert_eq!(outcome.reverted_fields, 3);
        assert_eq!(outcome.removed_accounts, 0);
        assert_eq!(outcome.kept_accounts, 0);
        let cleared = imp.account_at("Assets:Bank:Checking").await;
        assert_eq!(cleared.opened_on(), None);
        assert_eq!(cleared.closed_on(), None);
        assert_eq!(cleared.commodities(), <&[CommodityId]>::default());
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn discard_keeps_fields_edited_after_the_run(pool: SqlitePool) {
        let imp = Importer::new(&pool).await;
        let id = imp.store("Assets:Bank:Checking").await;
        let batch = imp
            .run(&[open("Assets:Bank:Checking", &["AUD"])], &[])
            .await;
        let edited = vec![imp.commodity("AUD").await, imp.commodity("USD").await];
        imp.accounts
            .set_opened_on(&id, Some(date(2025, 7, 1)))
            .await
            .expect("edit the opening date");
        imp.accounts
            .set_commodities(&id, &edited)
            .await
            .expect("edit the commodity list");

        let outcome = imp.discard(&batch).await;

        assert_eq!(outcome.reverted_fields, 0);
        let kept = imp.account_at("Assets:Bank:Checking").await;
        assert_eq!(kept.opened_on(), Some(date(2025, 7, 1)));
        assert_eq!(kept.commodities(), edited.as_slice());
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_child_under_a_parent_closed_since_stays_closed(pool: SqlitePool) {
        let imp = Importer::new(&pool).await;
        imp.store("Assets:Bank:Checking").await;
        let batch = imp.run(&[close("Assets:Bank:Checking")], &[]).await;
        let bank = imp.id_at("Assets:Bank").await.expect("Assets:Bank");
        imp.accounts
            .close(&bank, date(2026, 7, 31), Cascade::Reject)
            .await
            .expect("close the parent by hand");

        let outcome = imp.discard(&batch).await;

        assert_eq!(outcome.reverted_fields, 0);
        assert_eq!(
            imp.account_at("Assets:Bank:Checking").await.closed_on(),
            Some(date(2026, 6, 30)),
            "reopening would leave an open account under a closed parent"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_parent_and_child_closed_by_one_run_both_reopen(pool: SqlitePool) {
        let imp = Importer::new(&pool).await;
        imp.store("Assets:Bank:Checking").await;
        let batch = imp
            .run(&[close("Assets:Bank:Checking"), close("Assets:Bank")], &[])
            .await;
        assert!(imp.account_at("Assets:Bank").await.closed_on().is_some());

        let outcome = imp.discard(&batch).await;

        assert_eq!(outcome.reverted_fields, 2);
        assert_eq!(imp.account_at("Assets:Bank").await.closed_on(), None);
        assert_eq!(
            imp.account_at("Assets:Bank:Checking").await.closed_on(),
            None
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn reimport_after_discard_records_again(pool: SqlitePool) {
        let imp = Importer::new(&pool).await;
        let before = imp.account_ids().await;
        let decls = [open("Assets:Bank:Checking", &["AUD"])];
        let rows = [checking_row("ACME")];

        let first = imp.run(&decls, &rows).await;
        assert_eq!(imp.discard(&first).await.removed_accounts, 3);
        assert_eq!(imp.account_ids().await, before);

        let second = imp.run(&decls, &rows).await;
        let recorded: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM import_batch_accounts \
             WHERE import_batch_id = ? AND created = 1",
        )
        .bind(second.to_string())
        .fetch_one(&pool)
        .await
        .expect("count recorded accounts");
        assert_eq!(
            recorded, 3,
            "the recreated accounts belong to the new batch"
        );

        let outcome = imp.discard(&second).await;
        assert_eq!(outcome.removed_accounts, 3);
        assert_eq!(outcome.kept_accounts, 0);
        assert_eq!(imp.account_ids().await, before);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn the_discard_event_carries_the_account_counts(pool: SqlitePool) {
        // Distinct counts, so a transposed pair in `event_for` cannot hide:
        // three accounts removed, two kept, one field reverted.
        let imp = Importer::new(&pool).await;
        imp.store("Assets:Savings").await;
        let batch = imp
            .run(
                &[
                    open("Liabilities:Card:Visa", &[]),
                    open("Expenses:Food", &[]),
                    open("Assets:Savings", &[]),
                ],
                &[],
            )
            .await;
        let food = imp.id_at("Expenses:Food").await.expect("Expenses:Food");
        transaction_with_posting(&pool, &food).await;

        let outcome = imp.discard(&batch).await;

        let payload: String =
            sqlx::query_scalar("SELECT payload FROM events WHERE kind = 'ImportBatchDiscarded'")
                .fetch_one(&pool)
                .await
                .expect("query event payload");
        let crate::Event::ImportBatchDiscarded {
            removed_accounts,
            kept_accounts,
            reverted_fields,
            ..
        } = serde_json::from_str(&payload).expect("decode payload")
        else {
            panic!("the discard appended an event of the wrong kind");
        };
        assert_eq!(removed_accounts, 3, "Liabilities, Card and Visa");
        assert_eq!(kept_accounts, 2, "Food has a posting; Expenses has Food");
        assert_eq!(reverted_fields, 1, "Savings' opening date");
        assert_eq!(
            usize::try_from(removed_accounts).expect("fits"),
            outcome.removed_accounts
        );
        assert_eq!(
            usize::try_from(kept_accounts).expect("fits"),
            outcome.kept_accounts
        );
        assert_eq!(
            usize::try_from(reverted_fields).expect("fits"),
            outcome.reverted_fields
        );
    }

    // MARK: Preview

    /// A fresh on-disk database, for case tables `sqlx::test` cannot drive.
    async fn fresh_pool() -> (tempfile::TempDir, SqlitePool) {
        let dir = tempfile::tempdir().expect("tempdir");
        let pool = crate::open_db_at(&dir.path().join("db.sqlite"))
            .await
            .expect("open db");
        (dir, pool)
    }

    /// Every table's rows as JSON, each table in a fixed order, so two dumps
    /// compare equal exactly when the database holds the same data.
    async fn dump(pool: &SqlitePool) -> Vec<(String, String)> {
        let tables: Vec<String> = sqlx::query_scalar(
            "SELECT name FROM sqlite_master WHERE type = 'table' \
             AND name NOT LIKE 'sqlite_%' AND name <> '_sqlx_migrations' ORDER BY name",
        )
        .fetch_all(pool)
        .await
        .expect("list tables");
        let mut out = Vec::with_capacity(tables.len());
        for table in tables {
            let columns: Vec<String> =
                sqlx::query_scalar("SELECT name FROM pragma_table_info(?) ORDER BY cid")
                    .bind(&table)
                    .fetch_all(pool)
                    .await
                    .expect("list columns");
            let list = columns
                .iter()
                .map(|column| format!("\"{column}\""))
                .collect::<Vec<_>>()
                .join(", ");
            let rows: String = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT json_group_array(json_array({list})) \
                 FROM (SELECT * FROM \"{table}\" ORDER BY {list})"
            )))
            .fetch_one(pool)
            .await
            .expect("dump table");
            out.push((table, rows));
        }
        out
    }

    /// Previews `batch`'s discard and checks that the preview wrote nothing.
    /// Then discards for real and checks that the two outcomes agree.
    async fn assert_preview_predicts_discard(pool: &SqlitePool, batch: &ImportBatchId) {
        let batches = ImportBatchService::new(pool.clone());
        let before = dump(pool).await;

        let previewed = batches.preview_discard(batch).await.expect("preview");

        assert_eq!(
            dump(pool).await,
            before,
            "a preview must leave the database exactly as it found it"
        );
        let discarded = batches.discard(batch, None).await.expect("discard").outcome;
        assert_eq!(previewed, discarded);
    }

    #[rstest]
    #[tokio::test]
    async fn a_preview_predicts_each_harmless_shape(
        #[values(
            Harmless::OtherIsOlder,
            Harmless::OtherAdopted,
            Harmless::OtherTombstoned,
            Harmless::OtherHasNoBatch,
            Harmless::OtherDiscarded,
            Harmless::ThisOnlyAdopted
        )]
        shape: Harmless,
    ) {
        let (_dir, pool) = fresh_pool().await;
        let batch = harmless_shape(&pool, shape).await;
        assert_preview_predicts_discard(&pool, &batch).await;
    }

    #[rstest]
    #[tokio::test]
    async fn a_preview_predicts_each_kept_tag(
        #[values(
            Applied::Posting,
            Applied::Transaction,
            Applied::Account,
            Applied::BudgetFilter
        )]
        applied: Applied,
    ) {
        let (_dir, pool) = fresh_pool().await;
        let batch = leaf_applied(&pool, applied).await;
        assert_preview_predicts_discard(&pool, &batch).await;
    }

    #[rstest]
    #[tokio::test]
    async fn a_preview_predicts_each_hand_edit(
        #[values(Edit::OpenedOn, Edit::Commodities, Edit::Close, Edit::Archive)] edit: Edit,
    ) {
        let (_dir, pool) = fresh_pool().await;
        let (_imp, batch) = edited_after_run(&pool, edit).await;
        assert_preview_predicts_discard(&pool, &batch).await;
    }

    #[rstest]
    #[tokio::test]
    async fn a_preview_predicts_an_unfinished_batch(#[values(true, false)] edited: bool) {
        let (_dir, pool) = fresh_pool().await;
        let (_imp, batch) = unfinished(&pool, edited).await;
        assert_preview_predicts_discard(&pool, &batch).await;
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_preview_refuses_what_discard_refuses(pool: SqlitePool) {
        let batches = ImportBatchService::new(pool.clone());
        let older = batches.open(None, "csv").await.expect("open older");
        let newer = batches.open(None, "ledger").await.expect("open newer");
        let acct = account(&pool, "Checking").await;
        let other = account(&pool, "Groceries").await;
        let (tx, posting) = transaction_with_posting(&pool, &acct).await;
        attach(&pool, &older, &tx, &posting, &acct, true).await;
        let counter = add_posting(&pool, &tx, &other).await;
        attach(&pool, &newer, &tx, &counter, &other, true).await;
        let gone = batches.open(None, "ofx").await.expect("open gone");
        batches.discard(&gone, None).await.expect("discard gone");

        let unknown = ImportBatchId::new();
        for id in [&unknown, &older, &gone] {
            let previewed = batches.preview_discard(id).await.expect_err("refused");
            let discarded = batches.discard(id, None).await.expect_err("refused");
            assert_eq!(previewed.to_string(), discarded.to_string());
            assert_eq!(
                core::mem::discriminant(&previewed),
                core::mem::discriminant(&discarded)
            );
        }
        assert!(matches!(
            batches.preview_discard(&older).await,
            Err(BcError::DiscardBlocked { .. })
        ));
    }

    // MARK: Discard records

    #[sqlx::test(migrations = "./migrations")]
    async fn discards_reads_back_each_discard_with_its_snapshot(pool: SqlitePool) {
        let batches = ImportBatchService::new(pool.clone());
        let first = batches.open(None, "csv").await.expect("open first");
        let second = batches.open(None, "ofx").await.expect("open second");
        let acct = account(&pool, "Checking").await;
        let (tx, posting) = transaction_with_posting(&pool, &acct).await;
        attach(&pool, &first, &tx, &posting, &acct, true).await;
        let snapshot = std::path::Path::new("/backups/ledger.pre-discard.sqlite");

        let first_outcome = batches
            .discard(&first, Some(snapshot))
            .await
            .expect("discard first")
            .outcome;
        let second_outcome = batches
            .discard(&second, None)
            .await
            .expect("discard second")
            .outcome;

        let records = batches.discards().await.expect("discards");
        let [newest, oldest] = records.as_slice() else {
            panic!("two discards, got {records:?}");
        };
        assert_eq!(newest.outcome, second_outcome);
        assert_eq!(newest.snapshot, None);
        assert_eq!(oldest.outcome, first_outcome);
        assert_eq!(oldest.snapshot.as_deref(), Some(snapshot));
        assert_eq!(
            Some(oldest.discarded_at),
            batches.find_by_id(&first).await.expect("find").discarded_at,
            "the record's time is the batch's own discard time"
        );
    }

    /// A discard event written before the event carried `snapshot` has no
    /// such key; it still reads back, with no snapshot.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_discard_event_without_a_snapshot_key_reads_back(pool: SqlitePool) {
        let batches = ImportBatchService::new(pool.clone());
        let batch = batches.open(None, "csv").await.expect("open");
        let acct = account(&pool, "Checking").await;
        let (tx, posting) = transaction_with_posting(&pool, &acct).await;
        attach(&pool, &batch, &tx, &posting, &acct, true).await;
        let snapshot = std::path::Path::new("/backups/ledger.pre-discard.sqlite");
        let outcome = batches
            .discard(&batch, Some(snapshot))
            .await
            .expect("discard")
            .outcome;
        let stripped = sqlx::query(
            "UPDATE events SET payload = json_remove(payload, '$.snapshot') \
             WHERE kind = 'ImportBatchDiscarded' AND payload ->> '$.snapshot' IS NOT NULL",
        )
        .execute(&pool)
        .await
        .expect("strip the snapshot key");
        assert_eq!(stripped.rows_affected(), 1, "the fixture must hold the key");

        let records = batches.discards().await.expect("discards");

        let [record] = records.as_slice() else {
            panic!("one discard, got {records:?}");
        };
        assert_eq!(record.outcome, outcome);
        assert_eq!(record.snapshot, None);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_preview_records_no_discard(pool: SqlitePool) {
        let batches = ImportBatchService::new(pool.clone());
        let batch = batches.open(None, "csv").await.expect("open");

        batches.preview_discard(&batch).await.expect("preview");

        assert_eq!(batches.discards().await.expect("discards"), []);
        assert_eq!(
            batches.find_by_id(&batch).await.expect("find").discarded_at,
            None
        );
    }
}
