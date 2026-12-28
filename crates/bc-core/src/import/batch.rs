//! Import batch provenance: one record per import run.

use std::path::Path;

use bc_models::AccountId;
use bc_models::CommodityId;
use bc_models::ImportBatchId;
use bc_models::PostingId;
use bc_models::ProfileId;
use bc_models::SourceRefId;
use bc_models::TagId;
use bc_models::Transaction;
use bc_models::TransactionId;
use jiff::Timestamp;
use jiff::civil::Date;
use sqlx::SqlitePool;

use crate::BcError;
use crate::BcResult;
use crate::DiscardOutcome;
use crate::DiscardRecord;
use crate::import::discard;

/// A record of one import run.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportBatch {
    /// Unique identifier for this run.
    pub id: ImportBatchId,
    /// The profile that drove the run, if it was profile-driven.
    pub profile_id: Option<ProfileId>,
    /// Stable identifier of the importer used.
    pub importer: String,
    /// When the run started.
    pub started_at: Timestamp,
    /// When the run completed, or `None` if it never did.
    pub finished_at: Option<Timestamp>,
    /// When the run was discarded, or `None` if it still stands.
    pub discarded_at: Option<Timestamp>,
    /// What the run did, or `None` if it never completed.
    ///
    /// An aborted run leaves rows behind that its counts would not account
    /// for, so there is no honest total to report. `None` forces a reader to
    /// say what it does about that rather than spending zeros as a result.
    pub counts: Option<Counts>,
}

/// The final tallies of one import run, as [`Service::close`] records them.
///
/// Skips are carried by cause rather than as one total, so a report can
/// attribute each number: an unresolved account path and an unregistered
/// commodity code are both actionable (create the account, or register the
/// commodity, and re-run), everything else was warned about individually.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    /// Transactions created by the run.
    pub new_transactions: usize,
    /// Postings attached to transactions an earlier run created.
    pub attached_postings: usize,
    /// Postings skipped because their account path named no existing account.
    pub unresolved_account_postings: usize,
    /// Postings skipped because their commodity code named no registered commodity.
    pub unresolved_commodity_postings: usize,
    /// Postings skipped for any other reason.
    pub other_skipped_postings: usize,
}

impl Counts {
    /// Returns the total postings skipped, whatever the cause.
    ///
    /// # Returns
    ///
    /// The sum of [`Self::unresolved_account_postings`],
    /// [`Self::unresolved_commodity_postings`] and
    /// [`Self::other_skipped_postings`], saturating rather than overflowing.
    #[must_use = "returns the total count of skipped postings"]
    #[inline]
    pub fn skipped(&self) -> usize {
        self.unresolved_account_postings
            .saturating_add(self.unresolved_commodity_postings)
            .saturating_add(self.other_skipped_postings)
    }
}

/// What an import run did to one account, as [`Service::record_accounts`]
/// stores it.
///
/// For an existing account, each `Some` field is a value the run filled from
/// empty. A created account's row can carry fields too, when the run later
/// filled or closed the account it minted; a discard ignores them, because the
/// account goes with its fields, or is kept whole.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, bon::Builder)]
pub struct AccountRecord {
    /// The account the run touched.
    pub account_id: AccountId,
    /// Whether the run minted this account.
    #[builder(default)]
    pub created: bool,
    /// The opening date the run filled, if it did.
    pub opened_on: Option<Date>,
    /// The closing date the run filled, if it did.
    pub closed_on: Option<Date>,
    /// The commodity list the run filled, if it did.
    pub commodities: Option<Vec<CommodityId>>,
}

/// Service recording import batch provenance.
#[non_exhaustive]
#[derive(Debug, Clone)]
pub struct Service {
    /// The SQLite connection pool.
    pool: SqlitePool,
}

impl Service {
    /// Creates a new [`Service`] with the given connection pool.
    ///
    /// # Arguments
    ///
    /// * `pool` - A SQLite connection pool connected to the BorrowChecker database.
    #[must_use = "constructs an import batch `Service` without touching the database"]
    #[inline]
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// Opens a new import batch and returns its ID.
    ///
    /// # Arguments
    ///
    /// * `profile_id` - The profile driving this run, if profile-driven.
    /// * `importer` - Stable identifier of the importer used for this run.
    ///
    /// # Returns
    ///
    /// The [`ImportBatchId`] of the newly opened batch.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Database`] on database insert failure.
    #[inline]
    pub async fn open(
        &self,
        profile_id: Option<&ProfileId>,
        importer: &str,
    ) -> BcResult<ImportBatchId> {
        insert_batch(&self.pool, profile_id, importer).await
    }

    /// Records the tags a run brought into existence, so a discard can take
    /// them back.
    ///
    /// # Arguments
    ///
    /// * `id` - The open batch.
    /// * `tags` - Every tag row the run inserted, ancestors included.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Database`] on insert failure.
    #[inline]
    pub async fn record_tags(&self, id: &ImportBatchId, tags: &[TagId]) -> BcResult<()> {
        if tags.is_empty() {
            return Ok(());
        }
        let mut db_tx = self.pool.begin().await?;
        for tag in tags {
            sqlx::query("INSERT INTO import_batch_tags (import_batch_id, tag_id) VALUES (?, ?)")
                .bind(id.to_string())
                .bind(tag.to_string())
                .execute(&mut *db_tx)
                .await?;
        }
        db_tx.commit().await?;
        Ok(())
    }

    /// Records the account declarations a run applied, so a discard can take
    /// them back.
    ///
    /// Records for the same `(batch, account)` merge: a field already stored
    /// is kept, a newly filled one is added, and `created` stays set once any
    /// call set it.
    ///
    /// Each call also stores how many events the account holds, replacing
    /// the count an earlier call stored. Call it after the write it records,
    /// so a discard reads any event beyond that count as an edit made since.
    ///
    /// # Arguments
    ///
    /// * `id` - The open batch.
    /// * `records` - One entry per account the run created or filled.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::BadData`] if the commodity list cannot be encoded.
    /// Returns [`BcError::Database`] on insert failure.
    #[inline]
    pub async fn record_accounts(
        &self,
        id: &ImportBatchId,
        records: &[AccountRecord],
    ) -> BcResult<()> {
        if records.is_empty() {
            return Ok(());
        }
        let mut db_tx = self.pool.begin().await?;
        for record in records {
            let commodities = record
                .commodities
                .as_ref()
                .map(|list| {
                    serde_json::to_string(&list.iter().map(ToString::to_string).collect::<Vec<_>>())
                        .map_err(|e| BcError::BadData(format!("commodity list: {e}")))
                })
                .transpose()?;
            // The event count is taken after the write it records, so the
            // run's own events never read as a later edit.
            sqlx::query(
                "INSERT INTO import_batch_accounts \
                     (import_batch_id, account_id, created, opened_on, closed_on, commodities, \
                      event_count) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, \
                         (SELECT COUNT(*) FROM events WHERE aggregate_id = ?2)) \
                 ON CONFLICT (import_batch_id, account_id) DO UPDATE SET \
                     created = MAX(created, excluded.created), \
                     opened_on = COALESCE(opened_on, excluded.opened_on), \
                     closed_on = COALESCE(closed_on, excluded.closed_on), \
                     commodities = COALESCE(commodities, excluded.commodities), \
                     event_count = excluded.event_count",
            )
            .bind(id.to_string())
            .bind(record.account_id.to_string())
            .bind(i64::from(record.created))
            .bind(record.opened_on.map(|d| d.to_string()))
            .bind(record.closed_on.map(|d| d.to_string()))
            .bind(commodities)
            .execute(&mut *db_tx)
            .await?;
        }
        db_tx.commit().await?;
        Ok(())
    }

    /// Records a transaction a run edited or deleted, so a discard can
    /// restore it.
    ///
    /// # Arguments
    ///
    /// * `id` - The open batch.
    /// * `transaction_id` - The transaction edited or deleted.
    /// * `before` - The transaction as stored before the run touched it.
    /// * `after` - The transaction as the run left it; `None` for a delete.
    /// * `source_links` - Each source reference that named a posting the run
    ///   removed, with that posting: every live one for a delete, those on the
    ///   dropped legs for an edit.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Serialisation`] if a transaction cannot be encoded,
    /// and [`BcError::Database`] on insert failure, including a second record
    /// of one transaction in one batch.
    #[inline]
    pub async fn record_edit(
        &self,
        id: &ImportBatchId,
        transaction_id: &TransactionId,
        before: &Transaction,
        after: Option<&Transaction>,
        source_links: &[(SourceRefId, PostingId)],
    ) -> BcResult<()> {
        let mut db_tx = self.pool.begin().await?;
        record_edit_in_tx(&mut db_tx, id, transaction_id, before, after, source_links).await?;
        db_tx.commit().await?;
        Ok(())
    }

    /// Records the final counts for a completed import run and stamps its
    /// completion time.
    ///
    /// # Arguments
    ///
    /// * `id` - The batch to close.
    /// * `counts` - The run's final tallies.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::BadData`] if a count exceeds `i64::MAX`.
    /// Returns [`BcError::NotFound`] if no batch with that ID exists, or if it
    /// was discarded while the run was still going.
    /// Returns [`BcError::Database`] on database update failure.
    #[inline]
    pub async fn close(&self, id: &ImportBatchId, counts: Counts) -> BcResult<()> {
        let to_i64 = |value: usize| {
            i64::try_from(value).map_err(|_err| BcError::BadData("import count exceeds i64".into()))
        };
        let finished_at = Timestamp::now();

        // `discarded_at IS NULL` keeps a run that was discarded mid-flight from
        // recording an outcome over the top of the discard. The two would
        // otherwise both succeed, leaving a batch that claims to be discarded
        // and finished while the rows written after the discard still stand —
        // and no second discard can reach them.
        let result = sqlx::query(
            "UPDATE import_batches \
             SET finished_at = ?, new_transactions = ?, attached_postings = ?, \
                 unresolved_account_postings = ?, unresolved_commodity_postings = ?, \
                 other_skipped_postings = ? \
             WHERE id = ? AND discarded_at IS NULL",
        )
        .bind(finished_at.to_string())
        .bind(to_i64(counts.new_transactions)?)
        .bind(to_i64(counts.attached_postings)?)
        .bind(to_i64(counts.unresolved_account_postings)?)
        .bind(to_i64(counts.unresolved_commodity_postings)?)
        .bind(to_i64(counts.other_skipped_postings)?)
        .bind(id.to_string())
        .execute(&self.pool)
        .await?;

        if result.rows_affected() == 0 {
            return Err(BcError::NotFound(format!("import batch {id}")));
        }

        tracing::info!(
            batch_id = %id,
            new_transactions = counts.new_transactions,
            attached_postings = counts.attached_postings,
            skipped_postings = counts.skipped(),
            unresolved_account_postings = counts.unresolved_account_postings,
            unresolved_commodity_postings = counts.unresolved_commodity_postings,
            "import batch closed"
        );
        Ok(())
    }

    /// Finds an import batch by its ID.
    ///
    /// # Arguments
    ///
    /// * `id` - The [`ImportBatchId`] to look up.
    ///
    /// # Returns
    ///
    /// The [`ImportBatch`] if found.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::NotFound`] if no batch with that ID exists.
    /// Returns [`BcError::BadData`] if any stored value cannot be parsed.
    /// Returns [`BcError::Database`] on database query failure.
    #[inline]
    pub async fn find_by_id(&self, id: &ImportBatchId) -> BcResult<ImportBatch> {
        let row: Row = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM import_batches WHERE id = ?"
        )))
        .bind(id.to_string())
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| BcError::NotFound(format!("import batch {id}")))?;

        parse_row(row)
    }

    /// Lists every import batch, newest first.
    ///
    /// Discarded batches are included: the listing is the audit trail, and
    /// omitting them would make a repeated discard look like it did nothing.
    ///
    /// # Returns
    ///
    /// Every [`ImportBatch`] on record, ordered by start time descending.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::BadData`] if any stored value cannot be parsed.
    /// Returns [`BcError::Database`] on database query failure.
    #[inline]
    pub async fn list(&self) -> BcResult<Vec<ImportBatch>> {
        let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM import_batches ORDER BY started_at DESC"
        )))
        .fetch_all(&self.pool)
        .await?;

        rows.into_iter().map(parse_row).collect()
    }

    /// Checks that a batch exists and has not already been discarded, without
    /// doing any of the work discarding it would require.
    ///
    /// This is a cheap short-circuit for a caller that wants to reject a
    /// repeat (or unknown) discard before paying for something expensive on
    /// its way there — `bc-cli`'s `execute_discard` calls this before taking a
    /// pre-discard snapshot. It shares core's predicate and error message by
    /// construction, so the two cannot drift apart, but it is not itself the
    /// authoritative guard: [`Self::discard`] re-checks inside its own
    /// transaction, where the check and the work it gates cannot race.
    ///
    /// # Arguments
    ///
    /// * `id` - The batch to check.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::NotFound`] if no batch with that ID exists,
    /// [`BcError::InvalidInput`] if it has already been discarded,
    /// [`BcError::DiscardBlocked`] if a later batch owns legs on its
    /// transactions or edited or deleted one it created or edited, and [`BcError::Database`] on query failure.
    #[inline]
    pub async fn ensure_discardable(&self, id: &ImportBatchId) -> BcResult<()> {
        let mut conn = self.pool.acquire().await?;
        discard::ensure_discardable(&mut conn, id).await
    }

    /// Discards this batch: undoes the import run that produced it.
    ///
    /// Every reference the run wrote is deleted, freeing its dedup slot; every
    /// posting the run created goes with them; every transaction left with no
    /// postings is deleted. A posting the run merely adopted survives, losing
    /// only its provenance. See the `import::discard` module for the reasoning.
    ///
    /// # Arguments
    ///
    /// * `id` - The batch to discard.
    /// * `snapshot` - The backup the caller took first, recorded on the audit
    ///   event so a later reader can find the way back; `None` when it took
    ///   none.
    ///
    /// # Returns
    ///
    /// The [`DiscardRecord`] of the discard, which [`Self::discards`] then
    /// lists.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::NotFound`] if no batch with that ID exists,
    /// [`BcError::InvalidInput`] if it has already been discarded,
    /// [`BcError::DiscardBlocked`] if a later batch owns legs on its
    /// transactions or edited or deleted one it created or edited, [`BcError::BadData`] if a count exceeds `u64`, a stored
    /// timestamp will not parse or a recorded commodity list is not a JSON
    /// list of strings, and [`BcError::Database`] on database failure.
    #[inline]
    pub async fn discard(
        &self,
        id: &ImportBatchId,
        snapshot: Option<&Path>,
    ) -> BcResult<DiscardRecord> {
        discard::discard(&self.pool, id, snapshot).await
    }

    /// Lists every discard on record, newest first, each with its outcome,
    /// time and snapshot path, as its audit event recorded them.
    ///
    /// # Returns
    ///
    /// One [`DiscardRecord`] per discarded batch.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Serialisation`] or [`BcError::BadData`] for an event
    /// that does not decode to a discard, and [`BcError::Database`] on query
    /// failure.
    #[inline]
    pub async fn discards(&self) -> BcResult<Vec<DiscardRecord>> {
        discard::records(&self.pool).await
    }

    /// Reports what [`Self::discard`] would do to this batch, and writes
    /// nothing.
    ///
    /// The discard runs in a transaction that is rolled back, so the outcome
    /// is exact as of now. A write landing before the real discard can still
    /// change it.
    ///
    /// # Arguments
    ///
    /// * `id` - The batch to preview.
    ///
    /// # Returns
    ///
    /// The [`DiscardOutcome`] the discard would report.
    ///
    /// # Errors
    ///
    /// Exactly [`Self::discard`]'s: [`BcError::NotFound`],
    /// [`BcError::InvalidInput`] for a batch already discarded,
    /// [`BcError::DiscardBlocked`], [`BcError::BadData`], and
    /// [`BcError::Database`].
    #[inline]
    pub async fn preview_discard(&self, id: &ImportBatchId) -> BcResult<DiscardOutcome> {
        discard::preview(&self.pool, id).await
    }
}

/// Opens a new import batch within an open database transaction, as
/// [`Service::open`] does. The caller owns the commit, so a rolled-back
/// write leaves no batch behind.
///
/// # Errors
///
/// As for [`Service::open`].
pub(crate) async fn open_in_tx(
    db_tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    profile_id: Option<&ProfileId>,
    importer: &str,
) -> BcResult<ImportBatchId> {
    insert_batch(&mut **db_tx, profile_id, importer).await
}

/// Inserts a new open batch through `executor` and returns its ID.
///
/// # Errors
///
/// Returns [`BcError::Database`] on insert failure.
async fn insert_batch<'e, E>(
    executor: E,
    profile_id: Option<&ProfileId>,
    importer: &str,
) -> BcResult<ImportBatchId>
where
    E: sqlx::SqliteExecutor<'e>,
{
    let id = ImportBatchId::new();
    let started_at = Timestamp::now();

    sqlx::query(
        "INSERT INTO import_batches (id, profile_id, importer, started_at) \
         VALUES (?, ?, ?, ?)",
    )
    .bind(id.to_string())
    .bind(profile_id.map(ToString::to_string))
    .bind(importer)
    .bind(started_at.to_string())
    .execute(executor)
    .await?;

    tracing::info!(batch_id = %id, %importer, "import batch opened");
    Ok(id)
}

/// Records an edited or deleted transaction within an open database
/// transaction, as [`Service::record_edit`] does. The caller owns the commit.
///
/// # Errors
///
/// As for [`Service::record_edit`].
pub(crate) async fn record_edit_in_tx(
    db_tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    id: &ImportBatchId,
    transaction_id: &TransactionId,
    before: &Transaction,
    after: Option<&Transaction>,
    source_links: &[(SourceRefId, PostingId)],
) -> BcResult<()> {
    let links: Vec<[String; 2]> = source_links
        .iter()
        .map(|(source, posting)| [source.to_string(), posting.to_string()])
        .collect();
    sqlx::query(
        "INSERT INTO import_batch_edits \
             (import_batch_id, transaction_id, before, after, source_links) \
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(id.to_string())
    .bind(transaction_id.to_string())
    .bind(serde_json::to_string(before)?)
    .bind(after.map(serde_json::to_string).transpose()?)
    .bind(serde_json::to_string(&links)?)
    .execute(&mut **db_tx)
    .await?;
    Ok(())
}

/// Raw `import_batches` row tuple, mirroring the `SELECT` column list.
type Row = (
    String,
    Option<String>,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
);

/// The `SELECT` column list shared by [`Service::find_by_id`] and
/// [`Service::list`], in [`Row`] order.
const COLUMNS: &str = "id, profile_id, importer, started_at, finished_at, discarded_at, \
                       new_transactions, attached_postings, unresolved_account_postings, \
                       unresolved_commodity_postings, other_skipped_postings";

/// Parses a raw `import_batches` row into an [`ImportBatch`].
///
/// # Arguments
///
/// * `row` - The raw row, in `SELECT` column order.
///
/// # Errors
///
/// Returns [`BcError::BadData`] if any ID or timestamp string is malformed, if
/// a stored count does not fit a `usize`, or if the outcome columns are partly
/// populated (which the table's `CHECK` should already prevent).
fn parse_row(row: Row) -> BcResult<ImportBatch> {
    let (
        raw_id,
        raw_profile_id,
        importer,
        raw_started_at,
        raw_finished_at,
        raw_discarded_at,
        new_transactions,
        attached_postings,
        unresolved_account_postings,
        unresolved_commodity_postings,
        other_skipped_postings,
    ) = row;

    let id = raw_id
        .parse::<ImportBatchId>()
        .map_err(|e: bc_models::IdParseError| BcError::BadData(e.to_string()))?;

    let profile_id = raw_profile_id
        .map(|raw| {
            raw.parse::<ProfileId>()
                .map_err(|e: bc_models::IdParseError| BcError::BadData(e.to_string()))
        })
        .transpose()?;

    let parse_ts = |raw: String| {
        raw.parse::<Timestamp>()
            .map_err(|e| BcError::BadData(e.to_string()))
    };
    let started_at = parse_ts(raw_started_at)?;
    let finished_at = raw_finished_at.map(parse_ts).transpose()?;
    let discarded_at = raw_discarded_at.map(parse_ts).transpose()?;

    // Negative on any target; also too large on a 32-bit one, hence the
    // range wording rather than a claim about the sign.
    let to_usize = |value: i64| {
        usize::try_from(value)
            .map_err(|_err| BcError::BadData(format!("import count {value} out of range")))
    };
    let counts = match (
        new_transactions,
        attached_postings,
        unresolved_account_postings,
        unresolved_commodity_postings,
        other_skipped_postings,
    ) {
        (Some(new), Some(attached), Some(unresolved), Some(unregistered), Some(other)) => {
            Some(Counts {
                new_transactions: to_usize(new)?,
                attached_postings: to_usize(attached)?,
                unresolved_account_postings: to_usize(unresolved)?,
                unresolved_commodity_postings: to_usize(unregistered)?,
                other_skipped_postings: to_usize(other)?,
            })
        }
        (None, None, None, None, None) => None,
        _ => {
            return Err(BcError::BadData(format!(
                "import batch {id} has a partly recorded outcome"
            )));
        }
    };

    Ok(ImportBatch {
        id,
        profile_id,
        importer,
        started_at,
        finished_at,
        discarded_at,
        counts,
    })
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use sqlx::SqlitePool;

    use super::*;

    async fn insert_account(pool: &SqlitePool, name: &str) -> AccountId {
        let id = AccountId::new();
        sqlx::query(
            "INSERT INTO accounts (id, name, account_type, created_at) \
             VALUES (?, ?, 'asset', '2026-01-01T00:00:00Z')",
        )
        .bind(id.to_string())
        .bind(name)
        .execute(pool)
        .await
        .expect("account insert");
        id
    }

    type StoredRow = (i64, Option<String>, Option<String>, Option<String>);

    async fn stored(pool: &SqlitePool, batch: &ImportBatchId, account: &AccountId) -> StoredRow {
        sqlx::query_as(
            "SELECT created, opened_on, closed_on, commodities FROM import_batch_accounts \
             WHERE import_batch_id = ? AND account_id = ?",
        )
        .bind(batch.to_string())
        .bind(account.to_string())
        .fetch_one(pool)
        .await
        .expect("recorded row")
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn record_accounts_merges_calls_for_the_same_account(pool: SqlitePool) {
        let svc = Service::new(pool.clone());
        let batch = svc.open(None, "ledger").await.expect("open batch");
        let created = insert_account(&pool, "Created").await;
        let filled = insert_account(&pool, "Filled").await;
        let open: Date = "2026-01-02".parse().expect("date");
        let close: Date = "2026-06-30".parse().expect("date");
        let aud = CommodityId::new();

        svc.record_accounts(&batch, &[])
            .await
            .expect("empty is a no-op");
        svc.record_accounts(
            &batch,
            &[
                AccountRecord::builder()
                    .account_id(created.clone())
                    .created(true)
                    .build(),
                AccountRecord::builder()
                    .account_id(filled.clone())
                    .opened_on(open)
                    .commodities(vec![aud.clone()])
                    .build(),
            ],
        )
        .await
        .expect("first call");
        svc.record_accounts(
            &batch,
            &[AccountRecord::builder()
                .account_id(filled.clone())
                .opened_on("2030-01-01".parse().expect("date"))
                .closed_on(close)
                .build()],
        )
        .await
        .expect("second call");

        assert_eq!(stored(&pool, &batch, &created).await, (1, None, None, None));
        assert_eq!(
            stored(&pool, &batch, &filled).await,
            (
                0,
                Some("2026-01-02".to_owned()),
                Some("2026-06-30".to_owned()),
                Some(format!("[\"{aud}\"]")),
            ),
            "earlier values stand, the newly filled closed_on is added"
        );

        svc.record_accounts(
            &batch,
            &[AccountRecord::builder()
                .account_id(filled.clone())
                .created(true)
                .build()],
        )
        .await
        .expect("third call");
        assert_eq!(
            stored(&pool, &batch, &filled).await.0,
            1,
            "created takes the max"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn record_edit_stores_both_states_and_the_links(pool: SqlitePool) {
        let svc = Service::new(pool.clone());
        let batch = svc.open(None, "bc-apply").await.expect("open batch");
        let before = Transaction::builder()
            .id(TransactionId::new())
            .date("2026-03-04".parse().expect("date"))
            .description("Woolworths")
            .reconciliation(bc_models::Reconciliation::Unreconciled)
            .created_at(Timestamp::UNIX_EPOCH)
            .build();
        let links = [(SourceRefId::new(), PostingId::new())];

        svc.record_edit(&batch, before.id(), &before, None, &links)
            .await
            .expect("record");

        let (raw_before, after, raw_links): (String, Option<String>, String) = sqlx::query_as(
            "SELECT before, after, source_links FROM import_batch_edits \
             WHERE import_batch_id = ? AND transaction_id = ?",
        )
        .bind(batch.to_string())
        .bind(before.id().to_string())
        .fetch_one(&pool)
        .await
        .expect("recorded row");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&raw_before).expect("json"),
            serde_json::to_value(&before).expect("encode")
        );
        assert_eq!(after, None);
        let [(source, posting)] = &links;
        assert_eq!(raw_links, format!("[[\"{source}\",\"{posting}\"]]"));
        assert!(
            svc.record_edit(&batch, before.id(), &before, None, &[])
                .await
                .is_err(),
            "one transaction is recorded once per batch"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_freshly_opened_batch_has_no_counts(pool: SqlitePool) {
        let svc = Service::new(pool.clone());
        let id = svc.open(None, "ledger").await.expect("open batch");

        let batch = svc.find_by_id(&id).await.expect("find batch");
        assert_eq!(
            batch.counts, None,
            "a run that has not completed has no outcome to report"
        );
        assert_eq!(batch.finished_at, None);
        assert_eq!(batch.discarded_at, None);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn closing_records_the_counts_and_the_finish(pool: SqlitePool) {
        let svc = Service::new(pool.clone());
        let id = svc.open(None, "csv").await.expect("open batch");

        svc.close(
            &id,
            Counts {
                new_transactions: 12,
                attached_postings: 3,
                unresolved_account_postings: 4,
                unresolved_commodity_postings: 2,
                other_skipped_postings: 1,
            },
        )
        .await
        .expect("close batch");

        let batch = svc.find_by_id(&id).await.expect("find batch");
        let counts = batch.counts.expect("a closed batch reports its counts");
        assert_eq!(counts.new_transactions, 12);
        assert_eq!(counts.attached_postings, 3);
        assert_eq!(counts.unresolved_account_postings, 4);
        assert_eq!(counts.unresolved_commodity_postings, 2);
        assert_eq!(counts.other_skipped_postings, 1);
        assert_eq!(counts.skipped(), 7, "the total is the sum of the causes");
        assert!(batch.finished_at.is_some());
    }

    #[sqlx::test(migrations = "./migrations")]
    #[expect(clippy::indexing_slicing, reason = "test with known length")]
    async fn list_returns_batches_newest_first(pool: SqlitePool) {
        let svc = Service::new(pool.clone());
        let first = svc.open(None, "csv").await.expect("open first");
        svc.close(&first, Counts::default()).await.expect("close");
        let second = svc.open(None, "ledger").await.expect("open second");

        let batches = svc.list().await.expect("list batches");
        assert_eq!(batches.len(), 2);
        assert_eq!(batches[0].id, second, "the newest run is listed first");
        assert_eq!(batches[1].id, first);
        assert_eq!(
            batches[0].counts, None,
            "the still-open run reports no counts"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn close_on_an_unknown_batch_is_not_found(pool: SqlitePool) {
        let svc = Service::new(pool.clone());
        let result = svc
            .close(&bc_models::ImportBatchId::new(), Counts::default())
            .await;
        assert!(matches!(result, Err(crate::BcError::NotFound(_))));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_half_recorded_outcome_is_rejected_by_the_database(pool: SqlitePool) {
        // The claim that a partly-recorded outcome is unrepresentable rests
        // entirely on the table's CHECK. Nothing else fails if a later schema
        // edit drops one of its five conjuncts, which would let an aborted run
        // resurface as one that imported some of what it did.
        let svc = Service::new(pool.clone());
        let id = svc.open(None, "csv").await.expect("open batch");

        for column in [
            "new_transactions",
            "attached_postings",
            "unresolved_account_postings",
            "unresolved_commodity_postings",
            "other_skipped_postings",
        ] {
            let result = sqlx::query(sqlx::AssertSqlSafe(format!(
                "UPDATE import_batches SET {column} = 1 WHERE id = ?"
            )))
            .bind(id.to_string())
            .execute(&pool)
            .await;
            assert!(
                result.is_err(),
                "{column} must not be recordable while finished_at is NULL"
            );
        }

        let orphan_finish = sqlx::query("UPDATE import_batches SET finished_at = ? WHERE id = ?")
            .bind(Timestamp::now().to_string())
            .bind(id.to_string())
            .execute(&pool)
            .await;
        assert!(
            orphan_finish.is_err(),
            "a run cannot finish without recording its counts either"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn closing_a_discarded_batch_is_refused(pool: SqlitePool) {
        // A run discarded while it was still going must not then record an
        // outcome over the top. Both writes succeeding would leave a batch
        // that reads as discarded *and* finished, while the rows it wrote
        // after the discard stand — and no second discard can reach them,
        // because the batch already counts as discarded.
        let svc = Service::new(pool.clone());
        let id = svc.open(None, "csv").await.expect("open batch");
        svc.discard(&id, None).await.expect("discard");

        let result = svc.close(&id, Counts::default()).await;

        assert!(
            matches!(result, Err(crate::BcError::NotFound(_))),
            "closing a discarded run must fail rather than overwrite the discard"
        );
        let batch = svc.find_by_id(&id).await.expect("find batch");
        assert!(batch.discarded_at.is_some(), "the discard still stands");
        assert_eq!(
            batch.counts, None,
            "no outcome was recorded over the discard"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_batch_records_its_profile(pool: SqlitePool) {
        let profiles = crate::ImportProfileService::new(pool.clone());
        let profile_id = profiles
            .create("Bank", "csv", crate::ImportConfig::default())
            .await
            .expect("create profile");

        let svc = Service::new(pool.clone());
        let id = svc
            .open(Some(&profile_id), "csv")
            .await
            .expect("open batch");
        let batch = svc.find_by_id(&id).await.expect("find batch");
        assert_eq!(batch.profile_id, Some(profile_id));
    }
}
