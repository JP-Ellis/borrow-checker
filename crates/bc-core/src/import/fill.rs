//! Filling metadata on transactions an earlier run imported.
//!
//! A re-import recognises the rows it already stored and leaves them alone.
//! When a profile starts to state a metadata key after its rows were imported,
//! a run that is asked to fill adds that key to the transactions and legs
//! those rows made. A fill only adds entries. It never touches a key the
//! transaction or leg already holds, whatever its value, nor anything besides
//! metadata.
//!
//! Rows are matched by the occurrence slot of their source references. Two
//! identical rows differ only in that slot, so a key that identical rows state
//! with different values is not filled.

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::collections::HashSet;

use bc_models::ImportBatchId;
use bc_models::MetaEntry;
use bc_models::MetaKey;
use bc_models::MetaValue;
use bc_models::Metadata;
use bc_models::Posting;
use bc_models::PostingId;
use bc_models::Reconciliation;
use bc_models::Transaction;
use bc_models::TransactionId;
use sqlx::SqlitePool;

use crate::BcError;
use crate::BcResult;
use crate::Event;
use crate::TransactionService;
use crate::import::batch::record_edit_in_tx;
use crate::metadata;
use crate::metadata::Owner;
use crate::metadata::coerce::Coerced;
use crate::metadata::coerce::coerce;
use crate::roundtrip::snapshot::is_reserved;
use crate::transfer::absorbed_postings;

/// What a run did, or would do, with the metadata of rows already imported.
///
/// Every count is a number of transactions. A transaction counts once for each
/// key, its legs included, and one that gains the key anywhere counts as added.
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetadataFill {
    /// Transactions that gain at least one entry.
    pub transactions: usize,
    /// Of [`Self::transactions`], those already reconciled. They are filled
    /// like any other, and stay reconciled.
    pub reconciled: usize,
    /// What became of each key the rows state, sorted by key.
    pub keys: Vec<KeyFill>,
}

/// What a fill did with one metadata key.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyFill {
    /// The key.
    pub key: MetaKey,
    /// Transactions that gain it.
    pub added: usize,
    /// Transactions left alone because they hold it with the row's value.
    pub present: usize,
    /// Transactions left alone because they hold it with another value.
    pub differing: usize,
    /// Transactions whose row cannot be told apart from an identical one that
    /// states another value, or that the source no longer lists.
    pub ambiguous: usize,
    /// Transactions whose row was absorbed by a merge. Unmerging lets the
    /// next run fill them.
    pub merged: usize,
    /// Transactions whose row states the key although it is reserved for the
    /// export round trip.
    pub reserved: usize,
}

/// The entries one owner's part of a row states, and which of their keys
/// cannot be trusted to belong to it.
#[expect(
    clippy::field_scoped_visibility_modifiers,
    reason = "the run driver reads and builds this inside the crate"
)]
pub(crate) struct Stated {
    /// The leg stating them, or `None` for the row itself.
    pub(crate) posting: Option<PostingId>,
    /// The entries, in the order the source states them.
    pub(crate) entries: Metadata,
    /// The keys an identical row may own instead.
    pub(crate) ambiguous: HashSet<MetaKey>,
}

/// The entries a fill adds to one transaction and its legs.
#[derive(Debug, Default)]
pub(crate) struct Additions {
    /// Entries for the transaction.
    transaction: Metadata,
    /// Entries for its legs.
    postings: Vec<(PostingId, Metadata)>,
}

impl Additions {
    /// Returns whether there is nothing to add.
    pub(crate) fn is_empty(&self) -> bool {
        self.transaction.is_empty() && self.postings.is_empty()
    }
}

/// What a fill does with a key on one owner.
///
/// Several rows, or several legs, may reach different verdicts on one
/// transaction. The first in this order is the one counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Verdict {
    /// Adds it.
    Add,
    /// Keeps the value the owner holds, where the row states another.
    Differing,
    /// Skips it: an identical row may own it.
    Ambiguous,
    /// Skips it: a merge absorbed the row.
    Merged,
    /// Keeps the value the owner holds, which the row also states.
    Present,
    /// Skips it: the export round trip reserves it.
    Reserved,
}

/// What a fill decided for one row.
#[derive(Debug)]
pub(crate) struct Decision {
    /// The transaction the row was imported as.
    transaction: TransactionId,
    /// Whether it is reconciled.
    reconciled: bool,
    /// The entries to add.
    additions: Additions,
    /// Every verdict reached on each key, over the transaction and its legs.
    verdicts: BTreeSet<(MetaKey, Verdict)>,
}

/// Decides what a row adds to the transaction it was imported as.
///
/// A reversal gains nothing: it takes its metadata from its original.
///
/// # Arguments
///
/// * `stored` - The transaction as stored.
/// * `stated` - What the row states, for the transaction and for each of its
///   legs that an earlier run stored.
/// * `absorbed` - The postings that standing merges moved onto `stored`.
///
/// # Returns
///
/// The entries to add, with the verdict on every key.
fn decide(stored: &Transaction, stated: &[Stated], absorbed: &HashSet<PostingId>) -> Decision {
    let mut decision = Decision {
        transaction: stored.id().clone(),
        reconciled: stored.reconciliation() == Reconciliation::Reconciled,
        additions: Additions::default(),
        verdicts: BTreeSet::new(),
    };
    if stored.reverses().is_some() {
        return decision;
    }
    let merged = stated
        .iter()
        .filter_map(|part| part.posting.as_ref())
        .any(|posting| absorbed.contains(posting));
    for part in stated {
        let owner = match &part.posting {
            None => Some(stored.metadata()),
            Some(id) => stored
                .postings()
                .iter()
                .find(|posting| posting.id() == id)
                .map(Posting::metadata),
        };
        let Some(held) = owner else { continue };
        let mut added = Metadata::default();
        for entry in &part.entries {
            let key = entry.key();
            let verdict = if is_reserved(key) {
                Verdict::Reserved
            } else if held.get_first(key).is_some() {
                let same = held
                    .get_all(key)
                    .any(|value| stored_as(entry.value(), value));
                if same {
                    Verdict::Present
                } else {
                    Verdict::Differing
                }
            } else if merged {
                Verdict::Merged
            } else if part.ambiguous.contains(key) {
                Verdict::Ambiguous
            } else {
                added.push(entry.clone());
                Verdict::Add
            };
            decision.verdicts.insert((key.clone(), verdict));
        }
        match &part.posting {
            None => decision.additions.transaction = added,
            Some(_) if added.is_empty() => {}
            Some(id) => decision.additions.postings.push((id.clone(), added)),
        }
    }
    decision
}

/// Returns whether `held` is what storing `stated` under its key would give.
fn stored_as(stated: &MetaValue, held: &MetaValue) -> bool {
    match coerce(stated, held.ty()) {
        Coerced::Fits(fitted) => fitted == *held,
        Coerced::Mismatch => false,
    }
}

/// The running totals behind a [`MetadataFill`].
#[derive(Debug, Default)]
pub(crate) struct Tally {
    /// The transactions filled, and whether each is reconciled.
    filled: HashMap<TransactionId, bool>,
    /// For each key, the verdict that counts on each transaction.
    keys: BTreeMap<MetaKey, HashMap<TransactionId, Verdict>>,
}

impl Tally {
    /// Counts one row's decision.
    ///
    /// # Arguments
    ///
    /// * `decision` - What the fill decided.
    pub(crate) fn count(&mut self, decision: Decision) {
        for (key, verdict) in decision.verdicts {
            self.keys
                .entry(key)
                .or_default()
                .entry(decision.transaction.clone())
                .and_modify(|counted| *counted = verdict.min(*counted))
                .or_insert(verdict);
        }
        if !decision.additions.is_empty() {
            self.filled
                .insert(decision.transaction, decision.reconciled);
        }
    }
}

impl From<Tally> for MetadataFill {
    fn from(tally: Tally) -> Self {
        Self {
            transactions: tally.filled.len(),
            reconciled: tally.filled.values().filter(|held| **held).count(),
            keys: tally
                .keys
                .into_iter()
                .map(|(key, verdicts)| {
                    let count =
                        |wanted| verdicts.values().filter(|found| **found == wanted).count();
                    KeyFill {
                        key,
                        added: count(Verdict::Add),
                        present: count(Verdict::Present),
                        differing: count(Verdict::Differing),
                        ambiguous: count(Verdict::Ambiguous),
                        merged: count(Verdict::Merged),
                        reserved: count(Verdict::Reserved),
                    }
                })
                .collect(),
        }
    }
}

/// Decides what a row adds to a transaction, and writes nothing.
///
/// # Arguments
///
/// * `conn` - The connection to read through.
/// * `id` - The transaction to fill.
/// * `stated` - What the row states.
///
/// # Returns
///
/// The decision, with the transaction it was made on.
///
/// # Errors
///
/// Returns [`BcError::NotFound`] if the transaction is gone,
/// [`BcError::BadData`] if it holds none of the row's legs any more, and
/// [`BcError`] on database failure.
pub(crate) async fn plan(
    conn: &mut sqlx::SqliteConnection,
    id: &TransactionId,
    stated: &[Stated],
) -> BcResult<(Transaction, Decision)> {
    let stored = TransactionService::find_in(&mut *conn, id).await?;
    // A row whose legs an unmerge moved back belongs to another transaction. A
    // row that names no stored leg gained one in this run.
    let mut legs = stated.iter().filter_map(|part| part.posting.as_ref());
    let holds = |leg: &PostingId| stored.postings().iter().any(|held| held.id() == leg);
    if legs.clone().next().is_some() && !legs.any(holds) {
        return Err(BcError::BadData(format!("{id} no longer holds the row")));
    }
    let absorbed = absorbed_postings(conn, id).await?;
    let decision = decide(&stored, stated, &absorbed);
    Ok((stored, decision))
}

/// Adds the entries a row states and a transaction lacks.
///
/// The decision, the entries, the audit log and the batch's record share one
/// database transaction, so a key that appears meanwhile is left alone.
///
/// # Arguments
///
/// * `pool` - The pool to write through.
/// * `batch` - The batch of the filling run.
/// * `id` - The transaction to fill.
/// * `stated` - What the row states.
///
/// # Returns
///
/// The decision, as written.
///
/// # Errors
///
/// As [`plan`].
pub(crate) async fn write(
    pool: &SqlitePool,
    batch: &ImportBatchId,
    id: &TransactionId,
    stated: &[Stated],
) -> BcResult<Decision> {
    let mut db_tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let (before, decision) = plan(&mut db_tx, id, stated).await?;
    let additions = &decision.additions;
    if additions.is_empty() {
        return Ok(decision);
    }
    metadata::append(
        &mut db_tx,
        Owner::Transaction,
        &id.to_string(),
        &additions.transaction,
    )
    .await?;
    for (posting, entries) in &additions.postings {
        metadata::append(&mut db_tx, Owner::Posting, &posting.to_string(), entries).await?;
    }
    let after = TransactionService::record_metadata_change(&mut db_tx, &before).await?;
    record_edit_in_tx(&mut db_tx, batch, id, &before, Some(&after), &[]).await?;
    // The write lock is held, so the last event in the log is this fill's. A
    // discard follows the entries from there.
    sqlx::query(
        "UPDATE import_batch_edits \
         SET after = json_set(after, '$.fill_seq', (SELECT MAX(seq) FROM events)) \
         WHERE import_batch_id = ? AND transaction_id = ?",
    )
    .bind(batch.to_string())
    .bind(id.to_string())
    .execute(&mut *db_tx)
    .await?;
    db_tx.commit().await?;
    Ok(decision)
}

/// Reads the keys that a rename gave their name, each with the position of the
/// rename in the event log.
///
/// # Arguments
///
/// * `conn` - The connection to read through.
///
/// # Returns
///
/// The renames, oldest first.
///
/// # Errors
///
/// Returns [`BcError`] on database failure or an unreadable event.
pub(crate) async fn renamed_keys(
    conn: &mut sqlx::SqliteConnection,
) -> BcResult<Vec<(i64, MetaKey)>> {
    let rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT seq, payload FROM events WHERE kind = 'MetadataKeyRenamed' ORDER BY seq",
    )
    .fetch_all(conn)
    .await?;
    let mut renamed = Vec::with_capacity(rows.len());
    for (seq, payload) in rows {
        if let Event::MetadataKeyRenamed { to, .. } = serde_json::from_str(&payload)? {
            renamed.push((seq, to));
        }
    }
    Ok(renamed)
}

/// The part of a stored edit that only a fill writes, next to the fields of
/// the transaction after it.
#[derive(serde::Deserialize)]
struct Position {
    /// The position of the fill's last event in the event log.
    #[serde(default)]
    fill_seq: Option<i64>,
}

/// Returns how many entries of `metadata` have the key and value of `entry`.
fn copies(metadata: &Metadata, entry: &MetaEntry) -> usize {
    metadata
        .get_all(entry.key())
        .filter(|value| *value == entry.value())
        .count()
}

/// What happened to a transaction and its metadata keys after a fill.
struct Since {
    /// The events that changed the transaction's metadata, or may have
    /// replaced it.
    events: Vec<Event>,
    /// The keys that a rename gave their name.
    renamed: Vec<MetaKey>,
}

impl Since {
    /// Reads what happened to a transaction after a fill.
    ///
    /// # Arguments
    ///
    /// * `conn` - The connection to read through.
    /// * `id` - The filled transaction.
    /// * `seq` - The position of the fill's last event.
    /// * `renamed` - Every key rename, as [`renamed_keys`] returns them.
    ///
    /// # Errors
    ///
    /// Returns [`BcError`] on database failure or an unreadable event.
    async fn read(
        conn: &mut sqlx::SqliteConnection,
        id: &TransactionId,
        seq: i64,
        renamed: &[(i64, MetaKey)],
    ) -> BcResult<Self> {
        let payloads: Vec<String> = sqlx::query_scalar(
            "SELECT payload FROM events WHERE aggregate_id = ? AND seq > ? \
             AND kind IN ('TransactionMetadataChanged', 'PostingMetadataChanged', \
                          'PostingAdded', 'PostingRemoved', 'TransactionsMerged') ORDER BY seq",
        )
        .bind(id.to_string())
        .bind(seq)
        .fetch_all(conn)
        .await?;
        Ok(Self {
            events: payloads
                .iter()
                .map(|payload| serde_json::from_str(payload))
                .collect::<Result<_, _>>()?,
            renamed: renamed
                .iter()
                .filter(|(at, _)| *at > seq)
                .map(|(_, key)| key.clone())
                .collect(),
        })
    }

    /// Returns whether the copies of `entry` in `now` are the ones the fill
    /// added.
    ///
    /// They are while every later edit found and left as many, the leg was
    /// never removed, no merge absorbed an equal entry, of which it keeps one,
    /// and no other key was renamed to this one.
    ///
    /// # Arguments
    ///
    /// * `posting` - The filled leg, or `None` for the transaction.
    /// * `entry` - An entry the fill added.
    /// * `filled` - The owner's metadata as the fill left it.
    /// * `now` - The owner's metadata as stored.
    fn left_alone(
        &self,
        posting: Option<&PostingId>,
        entry: &MetaEntry,
        filled: &Metadata,
        now: &Metadata,
    ) -> bool {
        let added = copies(filled, entry);
        let intact = |metadata: &Metadata| copies(metadata, entry) == added;
        intact(now)
            && !self.renamed.contains(entry.key())
            && self.events.iter().all(|event| match posting {
                None => {
                    if let Event::TransactionMetadataChanged { before, after, .. } = event {
                        intact(before) && intact(after)
                    } else if let Event::TransactionsMerged {
                        absorbed,
                        survivor_metadata_before,
                        ..
                    } = event
                    {
                        intact(survivor_metadata_before) && copies(&absorbed.metadata, entry) == 0
                    } else {
                        true
                    }
                }
                Some(leg) => {
                    if let Event::PostingMetadataChanged {
                        posting_id,
                        before,
                        after,
                        ..
                    } = event
                    {
                        posting_id != leg || (intact(before) && intact(after))
                    } else if let Event::PostingAdded { posting_id, .. }
                    | Event::PostingRemoved { posting_id, .. } = event
                    {
                        posting_id != leg
                    } else {
                        true
                    }
                }
            })
    }
}

/// A fill of one transaction that a discard takes back.
#[expect(
    clippy::field_scoped_visibility_modifiers,
    reason = "the discard reads this inside the crate"
)]
pub(crate) struct Reversal {
    /// The transaction as now stored.
    current: Transaction,
    /// Each owner that loses entries, by its stored id, with what it keeps.
    remaining: Vec<(Owner, String, Metadata)>,
    /// Whether every entry the fill added is still there to take back.
    pub(crate) complete: bool,
}

impl Reversal {
    /// Finds the entries a fill added that are certainly still there.
    ///
    /// An entry that was changed or removed since stays as it is, even where
    /// an equal one was added again. See [`Since::left_alone`].
    ///
    /// # Arguments
    ///
    /// * `conn` - The connection to read events through.
    /// * `renamed` - Every key rename, as [`renamed_keys`] returns them.
    /// * `current` - The transaction as now stored.
    /// * `before` - The transaction before the fill.
    /// * `after_json` - The transaction after it, as [`write`] recorded it.
    ///
    /// # Returns
    ///
    /// The reversal, which writes nothing until [`Self::write`].
    ///
    /// # Errors
    ///
    /// Returns [`BcError`] on database failure or an unreadable event.
    pub(crate) async fn read(
        conn: &mut sqlx::SqliteConnection,
        renamed: &[(i64, MetaKey)],
        current: Transaction,
        before: &Transaction,
        after_json: &str,
    ) -> BcResult<Self> {
        let after: Transaction = serde_json::from_str(after_json)?;
        let position: Position = serde_json::from_str(after_json)?;
        let since = match position.fill_seq {
            Some(seq) => Some(Since::read(conn, current.id(), seq, renamed).await?),
            None => None,
        };
        let leg = |tx: &Transaction, id: &PostingId| {
            tx.postings()
                .iter()
                .find(|posting| posting.id() == id)
                .map(|posting| posting.metadata().clone())
        };
        let mut owners = vec![(
            None,
            Some(current.metadata().clone()),
            before.metadata().clone(),
            after.metadata(),
        )];
        owners.extend(after.postings().iter().map(|posting| {
            let id = posting.id();
            (
                Some(id),
                leg(&current, id),
                leg(before, id).unwrap_or_default(),
                posting.metadata(),
            )
        }));

        let mut remaining = Vec::new();
        let mut complete = true;
        for (posting, now, earlier, later) in owners {
            // A fill adds only keys its target lacked.
            let added: Vec<&MetaEntry> = later
                .iter()
                .filter(|entry| earlier.get_first(entry.key()).is_none())
                .collect();
            if added.is_empty() {
                continue;
            }
            let (Some(held), Some(events)) = (now, &since) else {
                complete = false;
                continue;
            };
            let (own, lost): (Vec<&MetaEntry>, Vec<&MetaEntry>) = added
                .into_iter()
                .partition(|entry| events.left_alone(posting, entry, later, &held));
            complete &= lost.is_empty();
            if own.is_empty() {
                continue;
            }
            let kept = held
                .iter()
                .filter(|entry| {
                    !own.iter()
                        .any(|gone| gone.key() == entry.key() && gone.value() == entry.value())
                })
                .cloned()
                .collect();
            remaining.push(match posting {
                None => (Owner::Transaction, current.id().to_string(), kept),
                Some(id) => (Owner::Posting, id.to_string(), kept),
            });
        }
        Ok(Self {
            current,
            remaining,
            complete,
        })
    }

    /// Removes the entries and records the change in the audit log.
    ///
    /// # Arguments
    ///
    /// * `db_tx` - The open transaction the discard runs in.
    ///
    /// # Errors
    ///
    /// Returns [`crate::BcError`] on database failure.
    pub(crate) async fn write(
        &self,
        db_tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    ) -> BcResult<()> {
        if self.remaining.is_empty() {
            return Ok(());
        }
        for (owner, id, kept) in &self.remaining {
            metadata::replace(db_tx, *owner, id, kept).await?;
        }
        TransactionService::record_metadata_change(db_tx, &self.current).await?;
        Ok(())
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_models::AccountId;
    use bc_models::Amount;
    use bc_models::CommodityCode;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;

    use super::*;
    use crate::AccountPath;
    use crate::DiscardOutcome;
    use crate::ImportOutcome;
    use crate::PathSpec;
    use crate::RawMetaEntry;
    use crate::RawPosting;
    use crate::RawTransaction;

    const BANK: &str = "Assets:Bank";
    const FOOD: &str = "Expenses:Food";
    const SAVINGS: &str = "Assets:Savings";

    /// A ledger with [`BANK`], [`FOOD`] and [`SAVINGS`].
    struct Ledger {
        pool: SqlitePool,
        transactions: crate::TransactionService,
        sources: crate::SourceService,
        accounts: crate::AccountService,
        commodities: crate::CommodityService,
        tags: crate::TagService,
        batches: crate::ImportBatchService,
    }

    impl Ledger {
        async fn new(pool: &SqlitePool) -> Self {
            let ledger = Self {
                pool: pool.clone(),
                transactions: crate::TransactionService::new(pool.clone()),
                sources: crate::SourceService::new(pool.clone()),
                accounts: crate::AccountService::new(pool.clone()),
                commodities: crate::CommodityService::new(pool.clone()),
                tags: crate::TagService::new(pool.clone()),
                batches: crate::ImportBatchService::new(pool.clone()),
            };
            ledger.commodities.seed_defaults().await.expect("seed");
            for path in [BANK, FOOD, SAVINGS] {
                ledger.account(path).await;
            }
            ledger
        }

        /// Creates the account at `path`.
        async fn account(&self, path: &str) -> AccountId {
            self.accounts
                .create_path(
                    &PathSpec::builder()
                        .path(AccountPath::parse(path).expect("a valid path"))
                        .build(),
                )
                .await
                .expect("create the account")
        }

        async fn import(&self, rows: &[RawTransaction], fill: bool) -> ImportOutcome {
            crate::execute_import(
                &self.transactions,
                &self.sources,
                &self.accounts,
                &self.commodities,
                &self.tags,
                &self.batches,
                None,
                "test",
                &[],
                rows,
                fill,
            )
            .await
            .expect("import")
        }

        /// Imports `rows` with a fill, checking that the dry run predicts it.
        async fn fill(&self, rows: &[RawTransaction]) -> (ImportBatchId, MetadataFill) {
            let plan = crate::plan_import(
                &self.transactions,
                &self.sources,
                &self.accounts,
                &self.commodities,
                &self.tags,
                &self.batches,
                None,
                "test",
                &[],
                rows,
                true,
            )
            .await
            .expect("plan");
            let outcome = self.import(rows, true).await;
            assert_eq!(plan.metadata_fill, outcome.metadata_fill);
            (outcome.batch_id, outcome.metadata_fill.expect("a fill"))
        }

        async fn discard(&self, batch: &ImportBatchId) -> DiscardOutcome {
            self.batches
                .discard(batch, None)
                .await
                .expect("discard")
                .outcome
        }

        /// The transaction described `description`.
        async fn find(&self, description: &str) -> TransactionId {
            let id: String = self
                .scalar(
                    "SELECT id FROM transactions WHERE description = ?",
                    description,
                )
                .await;
            id.parse().expect("a transaction id")
        }

        /// Runs a query that binds `value` and yields one text.
        async fn scalar(&self, sql: &'static str, value: &str) -> String {
            sqlx::query_scalar(sql)
                .bind(value)
                .fetch_one(&self.pool)
                .await
                .expect("query")
        }

        async fn execute(&self, sql: &'static str, value: &str) {
            sqlx::query(sql)
                .bind(value)
                .execute(&self.pool)
                .await
                .expect("statement");
        }

        /// Adds an entry to a transaction by hand.
        async fn annotate(&self, id: &TransactionId, key: &str, value: &str) {
            let mut db_tx = self.pool.begin().await.expect("begin");
            crate::metadata::insert(
                &mut db_tx,
                crate::metadata::Owner::Transaction,
                &id.to_string(),
                &bc_models::Metadata::new(vec![bc_models::MetaEntry::new(
                    meta_key(key),
                    MetaValue::Text(value.to_owned()),
                )]),
            )
            .await
            .expect("annotate");
            db_tx.commit().await.expect("commit");
        }

        /// Replaces the entries of a transaction and of its first leg, as an
        /// edit does.
        async fn edit(&self, id: &TransactionId, own: &[(&str, &str)], leg: &[(&str, &str)]) {
            let stored = self.transactions.find_by_id(id).await.expect("stored");
            let mut postings = stored.postings().to_vec();
            let first = postings.first_mut().expect("a leg");
            *first = Posting::builder()
                .id(first.id().clone())
                .account_id(first.account_id().clone())
                .maybe_amount(first.amount().cloned())
                .metadata(held(leg))
                .build();
            self.replace(&stored, held(own), postings).await;
        }

        /// Replaces the entries and the legs of a transaction, as an edit does.
        async fn replace(&self, stored: &Transaction, own: Metadata, postings: Vec<Posting>) {
            let edited = Transaction::builder()
                .id(stored.id().clone())
                .date(stored.date())
                .description(stored.description())
                .metadata(own)
                .postings(postings)
                .reconciliation(stored.reconciliation())
                .created_at(*stored.created_at())
                .build();
            self.transactions.edit(edited).await.expect("edit");
        }

        /// Every stored entry as `owner key=value`, where a leg's owner is its
        /// account and a transaction's is its description. A flagged value
        /// ends in `!`.
        async fn metadata(&self) -> Vec<String> {
            sqlx::query_scalar(
                "SELECT t.description || ' ' || m.key || '=' || m.value_text \
                        || CASE WHEN m.mismatched THEN '!' ELSE '' END AS line \
                 FROM transaction_metadata m JOIN transactions t ON t.id = m.transaction_id \
                 UNION ALL \
                 SELECT a.name || ' ' || m.key || '=' || m.value_text \
                        || CASE WHEN m.mismatched THEN '!' ELSE '' END \
                 FROM posting_metadata m JOIN postings p ON p.id = m.posting_id \
                 JOIN accounts a ON a.id = p.account_id \
                 ORDER BY line",
            )
            .fetch_all(&self.pool)
            .await
            .expect("metadata")
        }

        /// Everything a fill must leave alone, rendered.
        async fn rest(&self) -> Vec<String> {
            sqlx::query_scalar(
                "SELECT json_array(id, date, description, reconciliation, created_at, reverses) \
                     AS line FROM transactions \
                 UNION ALL SELECT json_array(id, transaction_id, account_id, amount, commodity, \
                     position, price_value, cost_value, spread_from, spread_until) FROM postings \
                 UNION ALL SELECT json_array(transaction_id, tag_id) FROM transaction_tags \
                 UNION ALL SELECT json_array(posting_id, tag_id) FROM posting_tags \
                 UNION ALL SELECT json_array(id, transaction_id, posting_id, account_id, \
                     fingerprint, occurrence, import_batch_id, owns_posting) \
                     FROM transaction_sources \
                 ORDER BY line",
            )
            .fetch_all(&self.pool)
            .await
            .expect("ledger")
        }

        async fn events(&self) -> i64 {
            sqlx::query_scalar("SELECT COUNT(*) FROM events")
                .fetch_one(&self.pool)
                .await
                .expect("events")
        }
    }

    fn meta_key(key: &str) -> MetaKey {
        MetaKey::new(key).expect("a valid key")
    }

    fn entry(key: &str, value: MetaValue) -> RawMetaEntry {
        RawMetaEntry::resolved(meta_key(key), value)
    }

    fn texts(entries: &[(&str, &str)]) -> Vec<RawMetaEntry> {
        entries
            .iter()
            .map(|&(key, value)| entry(key, MetaValue::Text(value.to_owned())))
            .collect()
    }

    /// Text entries as a transaction holds them.
    fn held(entries: &[(&str, &str)]) -> Metadata {
        entries
            .iter()
            .map(|&(key, value)| MetaEntry::new(meta_key(key), MetaValue::Text(value.to_owned())))
            .collect()
    }

    fn leg(account: &str, amount: i64, metadata: &[(&str, &str)]) -> RawPosting {
        RawPosting::builder()
            .account(account)
            .maybe_amount(Some(Amount::new(
                Decimal::from(amount),
                CommodityCode::new("AUD"),
            )))
            .metadata(texts(metadata))
            .build()
    }

    fn row(
        description: &str,
        metadata: Vec<RawMetaEntry>,
        legs: Vec<RawPosting>,
    ) -> RawTransaction {
        RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description(description)
            .metadata(metadata)
            .postings(legs)
            .build()
    }

    /// A single-leg row on [`BANK`].
    fn bank_row(description: &str, metadata: &[(&str, &str)]) -> RawTransaction {
        row(description, texts(metadata), vec![leg(BANK, -5, &[])])
    }

    /// Each key's counts, as `key added/present/differing/ambiguous/merged/reserved`.
    fn counts(fill: &MetadataFill) -> Vec<String> {
        fill.keys
            .iter()
            .map(|key| {
                format!(
                    "{} {}/{}/{}/{}/{}/{}",
                    key.key,
                    key.added,
                    key.present,
                    key.differing,
                    key.ambiguous,
                    key.merged,
                    key.reserved
                )
            })
            .collect()
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_fill_adds_missing_keys_and_changes_nothing_else(pool: SqlitePool) {
        let ledger = Ledger::new(&pool).await;
        let rows = |tx: &[(&str, &str)], bank: &[(&str, &str)]| {
            vec![
                row(
                    "Lunch",
                    texts(tx),
                    vec![leg(BANK, -5, bank), leg(FOOD, 5, &[])],
                ),
                bank_row("Dinner", tx),
            ]
        };
        ledger.import(&rows(&[], &[]), false).await;
        ledger
            .annotate(&ledger.find("Lunch").await, "payee", "Corner store")
            .await;
        // The user recategorised the leg, which its reference survives.
        ledger
            .execute(
                "UPDATE postings SET account_id = (SELECT id FROM accounts WHERE name = 'Savings') \
                 WHERE account_id = (SELECT id FROM accounts WHERE name = ?)",
                "Food",
            )
            .await;
        let (rest, metadata) = (ledger.rest().await, ledger.metadata().await);
        let stated = rows(
            &[("payee", "Supermarket"), ("card", "1111")],
            &[("terminal", "7")],
        );

        let plain = ledger.import(&stated, false).await;
        assert_eq!(plain.metadata_fill, None);
        assert_eq!(ledger.metadata().await, metadata);

        let (_, fill) = ledger.fill(&stated).await;
        assert_eq!(fill.transactions, 2);
        assert_eq!(
            counts(&fill),
            [
                "card 2/0/0/0/0/0",
                "payee 1/0/1/0/0/0",
                "terminal 1/0/0/0/0/0"
            ]
        );
        let filled = ledger.metadata().await;
        assert_eq!(
            filled,
            [
                "Bank terminal=7",
                "Dinner card=1111",
                "Dinner payee=Supermarket",
                "Lunch card=1111",
                "Lunch payee=Corner store",
            ]
        );
        assert_eq!(ledger.rest().await, rest);
        let trail = ledger
            .transactions
            .audit_trail(&ledger.find("Lunch").await)
            .await
            .expect("audit trail");
        let kinds: Vec<&str> = trail.iter().rev().take(2).map(|(_, e)| e.kind()).collect();
        assert_eq!(
            kinds,
            ["PostingMetadataChanged", "TransactionMetadataChanged"]
        );

        let events = ledger.events().await;
        let (_, again) = ledger.fill(&stated).await;
        assert_eq!(again.transactions, 0);
        assert_eq!(ledger.events().await, events);
        assert_eq!(
            (ledger.metadata().await, ledger.rest().await),
            (filled, rest)
        );
    }

    /// Two stored rows differ in nothing but their occurrence.
    #[rstest]
    #[case::other_values(&["1111", "2222"], "card 0/0/0/2/0/0")]
    #[case::one_value(&["1111", "1111"], "card 2/0/0/0/0/0")]
    #[case::one_row_left(&["1111"], "card 0/0/0/1/0/0")]
    #[case::one_row_silent(&["1111", ""], "card 0/0/0/1/0/0")]
    #[sqlx::test(migrations = "./migrations")]
    async fn identical_rows_fill_only_what_they_agree_on(
        #[ignore] pool: SqlitePool,
        #[case] cards: &[&str],
        #[case] expected: &str,
    ) {
        let ledger = Ledger::new(&pool).await;
        let bare = bank_row("Coffee", &[]);
        ledger.import(&[bare.clone(), bare], false).await;
        let rows: Vec<RawTransaction> = cards
            .iter()
            .map(|&card| {
                if card.is_empty() {
                    bank_row("Coffee", &[])
                } else {
                    bank_row("Coffee", &[("card", card)])
                }
            })
            .collect();

        let (_, fill) = ledger.fill(&rows).await;

        assert_eq!(counts(&fill), [expected]);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_merged_transaction_fills_from_the_side_that_survived(pool: SqlitePool) {
        let ledger = Ledger::new(&pool).await;
        let rows = |out: &[(&str, &str)], back: &[(&str, &str)]| {
            [
                row("Out", texts(out), vec![leg(BANK, -50, &[])]),
                row("In", texts(back), vec![leg(SAVINGS, 50, back)]),
            ]
        };
        ledger.import(&rows(&[], &[]), false).await;
        let survivor = ledger.find("Out").await;
        let absorbed = ledger.find("In").await;
        let transfers = crate::TransferService::new(pool.clone());
        transfers
            .merge(&survivor, &absorbed, false)
            .await
            .expect("merge");
        let stated = rows(&[("card", "1111")], &[("receipt", "9")]);

        let (_, fill) = ledger.fill(&stated).await;
        assert_eq!(counts(&fill), ["card 1/0/0/0/0/0", "receipt 0/0/0/0/1/0"]);
        assert_eq!(ledger.metadata().await, ["Out card=1111"]);

        transfers.unmerge(&survivor).await.expect("unmerge");
        ledger.fill(&stated).await;
        assert_eq!(
            ledger.metadata().await,
            ["In receipt=9", "Out card=1111", "Savings receipt=9"]
        );
    }

    /// The dry run must count as the real run does, whichever side comes first.
    #[rstest]
    #[case::survivor_first("Out", "In")]
    #[case::absorbed_first("In", "Out")]
    #[sqlx::test(migrations = "./migrations")]
    async fn both_sides_of_a_merge_count_as_one_transaction(
        #[ignore] pool: SqlitePool,
        #[case] survivor: &str,
        #[case] absorbed: &str,
    ) {
        let ledger = Ledger::new(&pool).await;
        let rows = |stated: &[(&str, &str)]| {
            [
                row("Out", texts(stated), vec![leg(BANK, -50, &[])]),
                row("In", texts(stated), vec![leg(SAVINGS, 50, &[])]),
            ]
        };
        ledger.import(&rows(&[]), false).await;
        crate::TransferService::new(pool.clone())
            .merge(
                &ledger.find(survivor).await,
                &ledger.find(absorbed).await,
                false,
            )
            .await
            .expect("merge");

        let (_, fill) = ledger.fill(&rows(&[("card", "1111")])).await;

        assert_eq!(fill.transactions, 1);
        assert_eq!(counts(&fill), ["card 1/0/0/0/0/0"]);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_deleted_leg_is_not_filled(pool: SqlitePool) {
        let ledger = Ledger::new(&pool).await;
        let rows = |stated: &[(&str, &str)]| {
            [
                row(
                    "Lunch",
                    vec![],
                    vec![leg(BANK, -5, stated), leg(FOOD, 5, stated)],
                ),
                row("Dinner", texts(stated), vec![leg(SAVINGS, -7, stated)]),
            ]
        };
        ledger.import(&rows(&[]), false).await;
        for account in ["Food", "Savings"] {
            ledger
                .execute(
                    "DELETE FROM postings WHERE account_id = \
                     (SELECT id FROM accounts WHERE name = ?)",
                    account,
                )
                .await;
        }

        ledger.fill(&rows(&[("card", "1111")])).await;

        assert_eq!(ledger.metadata().await, ["Bank card=1111"]);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_reconciled_transaction_and_its_reversal_follow_the_fill(pool: SqlitePool) {
        let ledger = Ledger::new(&pool).await;
        let rows = |stated: &[(&str, &str)]| {
            [row(
                "Lunch",
                texts(stated),
                vec![leg(BANK, -5, &[]), leg(FOOD, 5, &[])],
            )]
        };
        ledger.import(&rows(&[]), false).await;
        let original = ledger.find("Lunch").await;
        ledger
            .transactions
            .reconcile(&original, Reconciliation::Reconciled)
            .await
            .expect("reconcile");
        let reversal = ledger
            .transactions
            .reverse(&original)
            .await
            .expect("reverse");

        let (_, fill) = ledger.fill(&rows(&[("card", "1111")])).await;

        assert_eq!((fill.transactions, fill.reconciled), (1, 1));
        for (id, state) in [
            (&original, Reconciliation::Reconciled),
            (&reversal, Reconciliation::Unreconciled),
        ] {
            let stored = ledger.transactions.find_by_id(id).await.expect("stored");
            assert_eq!(
                stored.metadata().get_first_text(&meta_key("card")),
                Some("1111")
            );
            assert_eq!(stored.reconciliation(), state);
        }
    }

    /// `invoice` is registered as a number by another row.
    #[rstest]
    #[case::fits(vec![entry("invoice", MetaValue::Text("12".to_owned()))], &["invoice=12"])]
    #[case::does_not_fit(vec![entry("invoice", MetaValue::Boolean(true))], &["invoice=true!"])]
    #[case::repeated(texts(&[("card", "1111"), ("card", "2222")]), &["card=1111", "card=2222"])]
    #[case::reserved(texts(&[("bc", "x"), ("bc-tags", "y")]), &[])]
    #[sqlx::test(migrations = "./migrations")]
    async fn a_filled_value_is_stored_as_an_import_stores_it(
        #[ignore] pool: SqlitePool,
        #[case] stated: Vec<RawMetaEntry>,
        #[case] expected: &[&str],
    ) {
        let ledger = Ledger::new(&pool).await;
        let number = entry("invoice", MetaValue::Number(dec!(1)));
        let other = row("Other", vec![number], vec![leg(BANK, -9, &[])]);
        ledger
            .import(&[other, bank_row("Coffee", &[])], false)
            .await;

        let coffee = row("Coffee", stated, vec![leg(BANK, -5, &[])]);
        ledger.fill(std::slice::from_ref(&coffee)).await;

        let mut wanted: Vec<String> = expected.iter().map(|e| format!("Coffee {e}")).collect();
        wanted.push("Other invoice=1".to_owned());
        assert_eq!(ledger.metadata().await, wanted);
    }

    /// The leg that attaches brings its own metadata, and the transaction is
    /// filled in the same run.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_row_that_gains_a_leg_is_filled_once(pool: SqlitePool) {
        let ledger = Ledger::new(&pool).await;
        let rows = |stated: &[(&str, &str)]| {
            [row(
                "Rent",
                texts(stated),
                vec![leg(BANK, -5, stated), leg("Expenses:Rent", 5, stated)],
            )]
        };
        ledger.import(&rows(&[]), false).await;
        ledger.account("Expenses:Rent").await;
        let stated = rows(&[("card", "1111")]);

        let (batch, _) = ledger.fill(&stated).await;
        let expected = ["Bank card=1111", "Rent card=1111", "Rent card=1111"];
        assert_eq!(ledger.metadata().await, expected);
        let events = ledger.events().await;
        ledger.fill(&stated).await;
        assert_eq!(ledger.events().await, events);

        let outcome = ledger.discard(&batch).await;
        assert_eq!((outcome.removed_postings, outcome.reverted_edits), (1, 1));
        assert_eq!(ledger.metadata().await, Vec::<String>::new());
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_discard_takes_back_what_the_fill_added(pool: SqlitePool) {
        let ledger = Ledger::new(&pool).await;
        let rows =
            |stated: &[(&str, &str)]| [bank_row("Lunch", stated), bank_row("Dinner", stated)];
        ledger
            .import(&rows(&[("payee", "Supermarket")]), false)
            .await;
        let (first, _) = ledger
            .fill(&rows(&[("payee", "Supermarket"), ("card", "1111")]))
            .await;
        let (second, _) = ledger
            .fill(&rows(&[("card", "1111"), ("terminal", "7")]))
            .await;
        // Changes since the fill survive its discard: another note, a
        // description, and a value the user replaced.
        let lunch = ledger.find("Lunch").await;
        ledger.annotate(&lunch, "note", "mine").await;
        ledger
            .execute(
                "UPDATE transaction_metadata SET value_text = '3333' WHERE key = 'card' \
                 AND transaction_id = (SELECT id FROM transactions WHERE description = ?)",
                "Dinner",
            )
            .await;
        let rest = ledger.rest().await;

        let outcome = ledger.discard(&first).await;

        assert_eq!((outcome.reverted_edits, outcome.kept_edits), (1, 1));
        assert_eq!(
            ledger.metadata().await,
            [
                "Dinner card=3333",
                "Dinner payee=Supermarket",
                "Dinner terminal=7",
                "Lunch note=mine",
                "Lunch payee=Supermarket",
                "Lunch terminal=7",
            ]
        );
        assert_eq!(ledger.rest().await, rest);
        ledger.discard(&second).await;
    }

    /// What happened to a filled `card=1111` before its discard.
    #[derive(Debug, Clone, Copy)]
    enum Meanwhile {
        /// The user deleted it, and typed it again.
        Retyped,
        /// The same, where the clock places the retyping in the run and the
        /// fill before it.
        RetypedAfterClockStep,
        /// The user removed the leg holding it, and added the leg again under
        /// its old ID.
        LegAddedAgain,
        /// The user deleted it, and another run filled it.
        FilledAgain,
        /// A merge absorbed an equal entry that the user had typed.
        AbsorbedEqual,
        /// The user renamed its key, and another key took the old name.
        KeyReplaced,
    }

    #[rstest]
    #[case::retyped(Meanwhile::Retyped)]
    #[case::retyped_after_clock_step(Meanwhile::RetypedAfterClockStep)]
    #[case::leg_added_again(Meanwhile::LegAddedAgain)]
    #[case::filled_again(Meanwhile::FilledAgain)]
    #[case::absorbed_equal(Meanwhile::AbsorbedEqual)]
    #[case::key_replaced(Meanwhile::KeyReplaced)]
    #[sqlx::test(migrations = "./migrations")]
    async fn a_discard_keeps_an_equal_entry_the_fill_did_not_add(
        #[ignore] pool: SqlitePool,
        #[case] meanwhile: Meanwhile,
    ) {
        let ledger = Ledger::new(&pool).await;
        let card = &[("card", "1111")][..];
        let rows = |own, leg_states| {
            [
                row("Out", texts(own), vec![leg(BANK, -50, leg_states)]),
                row("In", vec![], vec![leg(SAVINGS, 50, &[])]),
            ]
        };
        ledger.import(&rows(&[], &[]), false).await;
        let (out, back) = (ledger.find("Out").await, ledger.find("In").await);
        ledger.edit(&back, card, &[]).await;
        let purpose = &[("purpose", "1111")][..];
        let (stated, leg_states) = match meanwhile {
            Meanwhile::KeyReplaced => {
                ledger.edit(&out, purpose, &[]).await;
                (card, &[][..])
            }
            Meanwhile::AbsorbedEqual => (card, &[][..]),
            Meanwhile::LegAddedAgain => (&[][..], card),
            Meanwhile::Retyped | Meanwhile::RetypedAfterClockStep | Meanwhile::FilledAgain => {
                (card, card)
            }
        };
        let (fill, _) = ledger.fill(&rows(stated, leg_states)).await;

        match meanwhile {
            Meanwhile::Retyped => {
                ledger.edit(&out, &[], &[]).await;
                ledger.edit(&out, card, card).await;
            }
            Meanwhile::RetypedAfterClockStep => {
                ledger
                    .execute(
                        "UPDATE import_batches SET finished_at = '2999-01-01T00:00:00Z', \
                         started_at = (SELECT created_at FROM events ORDER BY seq DESC LIMIT 1) \
                         WHERE id = ?",
                        &fill.to_string(),
                    )
                    .await;
                ledger.edit(&out, &[], &[]).await;
                ledger.edit(&out, card, card).await;
            }
            Meanwhile::LegAddedAgain => {
                let stored = ledger.transactions.find_by_id(&out).await.expect("stored");
                let removed = stored.postings().first().expect("a leg");
                let other = Posting::builder()
                    .id(PostingId::new())
                    .account_id(removed.account_id().clone())
                    .maybe_amount(removed.amount().cloned())
                    .build();
                for postings in [vec![other], stored.postings().to_vec()] {
                    ledger
                        .replace(&stored, stored.metadata().clone(), postings)
                        .await;
                }
            }
            Meanwhile::FilledAgain => {
                ledger.edit(&out, &[], &[]).await;
                ledger.fill(&rows(stated, leg_states)).await;
            }
            Meanwhile::AbsorbedEqual => {
                crate::TransferService::new(pool.clone())
                    .merge(&out, &back, false)
                    .await
                    .expect("merge");
            }
            Meanwhile::KeyReplaced => {
                let keys = crate::MetadataService::new(pool.clone());
                for (from, to) in [("card", "pan"), ("purpose", "card")] {
                    keys.rename(&meta_key(from), &meta_key(to))
                        .await
                        .expect("rename");
                }
            }
        }
        let metadata = ledger.metadata().await;

        let outcome = ledger.discard(&fill).await;

        assert_eq!((outcome.reverted_edits, outcome.kept_edits), (0, 1));
        assert_eq!(ledger.metadata().await, metadata);
    }

    /// The user types the key after the run read the transaction.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_key_added_during_the_run_is_left_alone(pool: SqlitePool) {
        let ledger = Ledger::new(&pool).await;
        ledger.import(&[bank_row("Lunch", &[])], false).await;
        let lunch = ledger.find("Lunch").await;
        let batch = ledger.batches.open(None, "test").await.expect("open");
        let stated = [Stated {
            posting: None,
            entries: held(&[("card", "1111")]),
            ambiguous: HashSet::new(),
        }];
        ledger.edit(&lunch, &[("card", "2222")], &[]).await;

        let decision = write(&pool, &batch, &lunch, &stated).await.expect("write");

        let mut tally = Tally::default();
        tally.count(decision);
        assert_eq!(counts(&tally.into()), ["card 0/0/1/0/0/0"]);
        assert_eq!(ledger.metadata().await, ["Lunch card=2222"]);
    }

    /// The run read the row as merged, and the user unmerged it since.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_row_unmerged_during_the_run_does_not_fill_the_survivor(pool: SqlitePool) {
        let ledger = Ledger::new(&pool).await;
        ledger
            .import(
                &[
                    row("Out", vec![], vec![leg(BANK, -50, &[])]),
                    row("In", vec![], vec![leg(SAVINGS, 50, &[])]),
                ],
                false,
            )
            .await;
        let (out, back) = (ledger.find("Out").await, ledger.find("In").await);
        let absorbed = ledger.transactions.find_by_id(&back).await.expect("stored");
        let leg_id = absorbed.postings().first().expect("a leg").id().clone();
        let stated = [None, Some(leg_id)].map(|posting| Stated {
            posting,
            entries: held(&[("card", "1111")]),
            ambiguous: HashSet::new(),
        });
        let batch = ledger.batches.open(None, "test").await.expect("open");
        let transfers = crate::TransferService::new(pool.clone());
        transfers.merge(&out, &back, false).await.expect("merge");
        transfers.unmerge(&out).await.expect("unmerge");

        let written = write(&pool, &batch, &out, &stated).await;

        assert_eq!(ledger.metadata().await, Vec::<String>::new());
        assert!(matches!(written, Err(BcError::BadData(_))));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_transaction_deleted_during_the_run_is_skipped(pool: SqlitePool) {
        let ledger = Ledger::new(&pool).await;
        let rows = |stated: &[(&str, &str)]| {
            ["Lunch", "Dinner", "Supper"].map(|description| bank_row(description, stated))
        };
        ledger.import(&rows(&[]), false).await;
        // Filling the first row deletes the second one.
        sqlx::raw_sql(
            "CREATE TRIGGER race AFTER INSERT ON transaction_metadata BEGIN \
                 DELETE FROM transaction_sources WHERE transaction_id = \
                     (SELECT id FROM transactions WHERE description = 'Dinner'); \
                 DELETE FROM postings WHERE transaction_id = \
                     (SELECT id FROM transactions WHERE description = 'Dinner'); \
                 DELETE FROM transactions WHERE description = 'Dinner'; \
             END",
        )
        .execute(&pool)
        .await
        .expect("trigger");

        let outcome = ledger.import(&rows(&[("card", "1111")]), true).await;

        assert_eq!(outcome.metadata_fill.expect("a fill").transactions, 2);
        assert_eq!(
            ledger.metadata().await,
            ["Lunch card=1111", "Supper card=1111"]
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_fill_does_not_block_discarding_the_original_import(pool: SqlitePool) {
        let ledger = Ledger::new(&pool).await;
        let original = ledger
            .import(&[bank_row("Lunch", &[])], false)
            .await
            .batch_id;
        let (fill, _) = ledger.fill(&[bank_row("Lunch", &[("card", "1111")])]).await;

        assert_eq!(ledger.discard(&original).await.removed_transactions, 1);
        assert_eq!(ledger.discard(&fill).await.kept_edits, 1);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_fill_on_an_applied_edit_is_discarded_first(pool: SqlitePool) {
        let ledger = Ledger::new(&pool).await;
        ledger.import(&[bank_row("Lunch", &[])], false).await;
        let lunch = ledger.find("Lunch").await;
        let apply = ledger.batches.open(None, "bc-apply").await.expect("open");
        let before = ledger.transactions.find_by_id(&lunch).await.expect("lunch");
        ledger.annotate(&lunch, "note", "mine").await;
        let after = ledger.transactions.find_by_id(&lunch).await.expect("lunch");
        ledger
            .batches
            .record_edit(&apply, &lunch, &before, Some(&after), &[])
            .await
            .expect("record");
        let (fill, _) = ledger.fill(&[bank_row("Lunch", &[("card", "1111")])]).await;

        let refused = ledger.batches.discard(&apply, None).await;
        assert!(matches!(
            refused,
            Err(crate::BcError::DiscardBlocked { .. })
        ));
        ledger.discard(&fill).await;
        assert_eq!(ledger.discard(&apply).await.reverted_edits, 1);
        assert_eq!(ledger.metadata().await, Vec::<String>::new());
    }
}
