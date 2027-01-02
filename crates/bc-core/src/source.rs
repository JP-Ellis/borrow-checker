//! Source reference (import provenance) persistence and matching queries.

use std::collections::HashMap;
use std::collections::HashSet;

use bc_models::AccountId;
use bc_models::Amount;
use bc_models::CommodityCode;
use bc_models::PostingId;
use bc_models::ProfileId;
use bc_models::SourceRef;
use bc_models::SourceRefId;
use bc_models::TransactionId;
use jiff::Timestamp;
use jiff::civil::Date;
use sqlx::SqlitePool;

use crate::BcResult;
use crate::events::insert_event;

/// Raw `transaction_sources` row tuple, mirroring the `SELECT` column list.
///
/// The third element is `posting_id`, which is `None` for a tombstoned
/// reference — one whose posting the user has since deleted. The last is
/// `owns_posting`, stored as SQLite's 0/1 integer boolean.
type SourceRow = (
    String,
    String,
    Option<String>,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    i64,
    String,
    Option<String>,
    i64,
);

/// Raw row behind a [`StoredLeg`]: fingerprint, occurrence, live transaction,
/// deleted transaction, and whether the posting is gone.
type LegRow = (
    String,
    String,
    i64,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// Who holds an occurrence slot.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotHolder {
    /// A live posting on this transaction.
    Live(TransactionId),
    /// A leg the user deleted from this still-live transaction.
    Tombstone(TransactionId),
    /// A leg of this transaction, which the user deleted whole.
    Rejected(TransactionId),
}

impl SlotHolder {
    /// The live transaction behind the slot, if one still exists.
    ///
    /// # Returns
    ///
    /// The transaction for [`Self::Live`] and [`Self::Tombstone`]; `None` for
    /// [`Self::Rejected`], whose transaction is gone.
    #[inline]
    #[must_use = "returns the live transaction ID, or `None` for a rejected row"]
    pub const fn live_transaction(&self) -> Option<&TransactionId> {
        match self {
            Self::Live(id) | Self::Tombstone(id) => Some(id),
            Self::Rejected(_) => None,
        }
    }
}

/// A stored source reference, reduced to what import matching needs.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredLeg {
    /// The occurrence ordinal this reference occupies.
    pub occurrence: u32,
    /// What holds the slot: a live posting, a tombstone of a deleted leg, or
    /// an orphan of a deleted transaction.
    pub holder: SlotHolder,
    /// The reference's own id, which releases a leg tombstone.
    pub reference: SourceRefId,
    /// The posting the reference names; `None` once that posting is gone.
    pub posting: Option<PostingId>,
}

/// The provenance a stored posting carries, as its source document stated it.
///
/// Import matching compares these rather than the posting's current amount: a
/// reference records what the document said, so it is unchanged by a later edit
/// to the posting it names.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostingProvenance {
    /// The account the document booked this leg against.
    ///
    /// The reference's own account, not the posting's. An edit that
    /// recategorises the posting leaves this as the document stated it.
    pub account_id: AccountId,
    /// The dedup fingerprint the document determined.
    pub fingerprint: String,
    /// The occurrence ordinal within this posting's `(account, fingerprint)` group.
    pub occurrence: u32,
}

/// One rejected statement leg: a source reference with no live posting.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RejectedLeg {
    /// The reference to release.
    pub reference: SourceRefId,
    /// The account the statement row was on.
    pub account_id: AccountId,
    /// The statement row's date.
    pub date: Date,
    /// The statement row's narration.
    pub narration: String,
    /// The statement row's amount; `None` for an elided leg.
    pub amount: Option<Amount>,
}

/// A rejected statement row, as the user would release it.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::large_enum_variant,
    reason = "a rejected row is listed once per request; boxing the leg buys nothing"
)]
pub enum RejectedRow {
    /// A leg deleted from a transaction that still exists.
    Leg {
        /// The live transaction the leg was deleted from.
        transaction_id: TransactionId,
        /// The deleted leg.
        leg: RejectedLeg,
    },
    /// The references of a transaction deleted with its provenance kept.
    Transaction {
        /// The deleted transaction.
        deleted_transaction_id: TransactionId,
        /// Its references, in date then reference order.
        legs: Vec<RejectedLeg>,
    },
}

/// What [`Service::release`] frees.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReleaseTarget {
    /// One leg tombstone on a live transaction.
    Leg(SourceRefId),
    /// Every reference of a deleted transaction.
    Transaction(TransactionId),
}

impl core::str::FromStr for ReleaseTarget {
    type Err = crate::BcError;

    /// Parses a `source_ref_…` or `transaction_…` id.
    ///
    /// # Errors
    ///
    /// Returns [`crate::BcError::BadData`] when the text is neither id.
    #[inline]
    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        raw.parse::<SourceRefId>()
            .map(Self::Leg)
            .or_else(|_err| raw.parse::<TransactionId>().map(Self::Transaction))
            .map_err(|_err| {
                crate::BcError::BadData(format!(
                    "{raw} is neither a source_ref_… nor a transaction_… id"
                ))
            })
    }
}

/// How much import provenance a transaction carries.
///
/// A categorised statement line imports as two legs, one per account, so it
/// counts twice here.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProvenanceSummary {
    /// Imported legs on the transaction: one source reference each,
    /// tombstoned ones included.
    pub rows: usize,
    /// The distinct accounts they name, in the order of the transaction's
    /// postings. A tombstoned leg has no posting and sorts after the live
    /// ones, by reference id.
    pub account_ids: Vec<AccountId>,
}

/// Persists and queries [`SourceRef`] import-provenance records.
#[non_exhaustive]
#[derive(Debug, Clone)]
pub struct Service {
    /// SQLite connection pool.
    pool: SqlitePool,
}

impl Service {
    /// Creates a new source-reference service.
    ///
    /// # Arguments
    ///
    /// * `pool` - A SQLite connection pool.
    #[inline]
    #[must_use = "constructs a source-reference service without touching the database"]
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// Attaches a source reference to its transaction.
    ///
    /// Convenience wrapper around `Service::attach_in_tx` that owns a
    /// single-purpose database transaction.
    ///
    /// # Arguments
    ///
    /// * `source` - The fully-built [`SourceRef`] to persist.
    ///
    /// # Errors
    ///
    /// Returns [`crate::BcError::InvalidInput`] if `source.posting_id()` is
    /// `None`, or is not a posting of the target transaction on
    /// `source.account_id()`. Returns [`crate::BcError`] on event or row insert
    /// failure (including a `UNIQUE` violation if this
    /// `(account, fingerprint, occurrence)` already exists).
    #[inline]
    pub async fn attach(&self, source: &SourceRef) -> BcResult<()> {
        let mut db_tx = self.pool.begin().await?;
        self.attach_in_tx(&mut db_tx, source).await?;
        db_tx.commit().await?;
        Ok(())
    }

    /// Attaches a source reference within an already-open database transaction.
    ///
    /// Validates that the reference's account is one of the target transaction's
    /// posting accounts, appends a [`crate::Event::TransactionSourceAttached`],
    /// and inserts the projection row — all using `db_tx`, so an importer can
    /// bundle the source attach with the transaction create into one atomic
    /// unit. The caller owns `db_tx` and must commit it; nothing is durable until
    /// then.
    ///
    /// # Arguments
    ///
    /// * `db_tx` - An open SQLite transaction to write within.
    /// * `source` - The fully-built [`SourceRef`] to persist.
    ///
    /// # Errors
    ///
    /// Returns [`crate::BcError::InvalidInput`] if `source.posting_id()` is
    /// `None`, or is not a posting of the target transaction on
    /// `source.account_id()`. Returns [`crate::BcError`] on event or row insert
    /// failure (including a `UNIQUE` violation if this
    /// `(account, fingerprint, occurrence)` already exists).
    pub(crate) async fn attach_in_tx(
        &self,
        db_tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        source: &SourceRef,
    ) -> BcResult<()> {
        // A fresh reference must name a live posting. `None` is only ever the
        // tombstone left behind when an edit deletes the leg, never an input.
        let Some(posting_id) = source.posting_id() else {
            return Err(crate::BcError::InvalidInput(
                "a source reference must name the posting it came from".to_owned(),
            ));
        };

        // Provenance must point at a posting that belongs to the named
        // transaction and account, or dedup would be scoped to the wrong leg.
        let is_matching_posting: i64 = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM postings \
             WHERE id = ? AND transaction_id = ? AND account_id = ?)",
        )
        .bind(posting_id.to_string())
        .bind(source.transaction_id().to_string())
        .bind(source.account_id().to_string())
        .fetch_one(&mut **db_tx)
        .await?;
        if is_matching_posting == 0 {
            return Err(crate::BcError::InvalidInput(format!(
                "source posting {posting_id} is not a posting of transaction {} on account {}",
                source.transaction_id(),
                source.account_id()
            )));
        }

        let fingerprint = source.fingerprint();
        let event = crate::Event::TransactionSourceAttached {
            id: source.id().clone(),
            transaction_id: source.transaction_id().clone(),
            posting_id: posting_id.clone(),
            account_id: source.account_id().clone(),
            date: source.date(),
            narration: source.narration().to_owned(),
            amount: source.amount().cloned(),
            reference: source.reference().map(str::to_owned),
            occurrence: source.occurrence(),
        };

        insert_event(&event, db_tx).await?;

        sqlx::query(
            "INSERT INTO transaction_sources \
             (id, transaction_id, posting_id, account_id, date, narration, amount, commodity, \
              reference, occurrence, fingerprint, created_at, import_batch_id, owns_posting) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(source.id().to_string())
        .bind(source.transaction_id().to_string())
        .bind(posting_id.to_string())
        .bind(source.account_id().to_string())
        .bind(source.date().to_string())
        .bind(source.narration())
        .bind(source.amount().map(|a| a.value().to_string()))
        .bind(source.amount().map(|a| a.commodity().as_str().to_owned()))
        .bind(source.reference())
        .bind(i64::from(source.occurrence()))
        .bind(&fingerprint)
        .bind(source.created_at().to_string())
        .bind(source.import_batch_id().map(ToString::to_string))
        .bind(i64::from(source.owns_posting()))
        .execute(&mut **db_tx)
        .await?;

        Ok(())
    }

    /// Returns stored source legs for several accounts at once, keyed by
    /// `(account id, fingerprint)`.
    ///
    /// Import matching needs both halves of each stored leg: the occurrence, to
    /// decide whether a given slot is taken, and the owning transaction, so a
    /// later pass can attach a leg that an earlier pass could not resolve.
    ///
    /// Tombstoned references — those whose posting has been deleted — are
    /// included. Their slot is still claimed, so a re-import of the same
    /// document does not treat the deleted leg as missing and recreate it.
    ///
    /// Orphans — references kept after their whole transaction was deleted —
    /// are included too, as [`SlotHolder::Rejected`]. They hold their slot the
    /// same way, so a re-import does not rebuild the deleted transaction.
    ///
    /// # Arguments
    ///
    /// * `account_ids` - Accounts to load legs for. Duplicates are harmless.
    ///
    /// # Returns
    ///
    /// A map from `(account id string, fingerprint)` to the stored legs in that
    /// slot group. Absent keys mean nothing is stored for that pair.
    ///
    /// # Errors
    ///
    /// Returns [`crate::BcError`] on query failure or a malformed stored
    /// occurrence.
    #[inline]
    pub async fn existing_legs(
        &self,
        account_ids: &[AccountId],
    ) -> BcResult<HashMap<(String, String), Vec<StoredLeg>>> {
        let mut map: HashMap<(String, String), Vec<StoredLeg>> = HashMap::new();
        // Queried per account rather than with a dynamic IN list: sqlx cannot
        // bind a variable-length list, and an import touches few accounts
        // relative to the rows it writes.
        for account_id in account_ids {
            let rows: Vec<LegRow> = sqlx::query_as(
                "SELECT id, fingerprint, occurrence, transaction_id, deleted_transaction_id, \
                        posting_id \
                 FROM transaction_sources WHERE account_id = ?",
            )
            .bind(account_id.to_string())
            .fetch_all(&self.pool)
            .await?;

            for (raw_id, fingerprint, raw_occurrence, raw_live, raw_deleted, raw_posting) in rows {
                let occurrence = u32::try_from(raw_occurrence)
                    .map_err(|_err| crate::BcError::BadData("occurrence exceeds u32".into()))?;
                let parse = |raw: &str| {
                    raw.parse::<TransactionId>()
                        .map_err(|e: bc_models::IdParseError| {
                            crate::BcError::BadData(e.to_string())
                        })
                };
                let holder = match (raw_live, raw_deleted, raw_posting.is_none()) {
                    (Some(live), _, false) => SlotHolder::Live(parse(&live)?),
                    (Some(live), _, true) => SlotHolder::Tombstone(parse(&live)?),
                    (None, Some(deleted), _) => SlotHolder::Rejected(parse(&deleted)?),
                    (None, None, _) => {
                        return Err(crate::BcError::BadData(
                            "reference names no transaction".into(),
                        ));
                    }
                };
                let reference = raw_id
                    .parse::<SourceRefId>()
                    .map_err(|e| crate::BcError::BadData(e.to_string()))?;
                let posting = raw_posting
                    .map(|raw| {
                        raw.parse::<PostingId>()
                            .map_err(|e| crate::BcError::BadData(e.to_string()))
                    })
                    .transpose()?;
                map.entry((account_id.to_string(), fingerprint))
                    .or_default()
                    .push(StoredLeg {
                        occurrence,
                        holder,
                        reference,
                        posting,
                    });
            }
        }
        Ok(map)
    }

    /// Returns the references that runs of `profile` wrote and whose postings
    /// still exist.
    ///
    /// # Arguments
    ///
    /// * `profile` - The import profile.
    ///
    /// # Errors
    ///
    /// Returns [`crate::BcError`] on query failure or a malformed stored id.
    #[inline]
    pub async fn imported_by(&self, profile: &ProfileId) -> BcResult<HashSet<SourceRefId>> {
        let ids: Vec<String> = sqlx::query_scalar(
            "SELECT transaction_sources.id FROM transaction_sources \
             JOIN import_batches ON import_batches.id = transaction_sources.import_batch_id \
             WHERE import_batches.profile_id = ? AND transaction_sources.posting_id IS NOT NULL",
        )
        .bind(profile.to_string())
        .fetch_all(&self.pool)
        .await?;
        ids.iter().map(|id| parse_id(id)).collect()
    }

    /// Returns the provenance of each posting of `transaction_id` that has any,
    /// keyed by posting id.
    ///
    /// A posting absent from the map carries no provenance: the user added it by
    /// hand. That distinction is what lets an import tell a leg it wrote from a
    /// leg the user wrote, so it can adopt the latter instead of duplicating it.
    ///
    /// Tombstoned references are excluded — they name no posting, so they cannot
    /// describe one.
    ///
    /// # Arguments
    ///
    /// * `transaction_id` - The transaction whose postings to describe.
    ///
    /// # Returns
    ///
    /// A map from posting id to the provenance recorded for it.
    ///
    /// # Errors
    ///
    /// Returns [`crate::BcError`] on query failure or a malformed stored
    /// occurrence.
    #[inline]
    pub async fn provenance_by_posting(
        &self,
        transaction_id: &TransactionId,
    ) -> BcResult<HashMap<String, PostingProvenance>> {
        let rows: Vec<(String, String, String, i64)> = sqlx::query_as(
            "SELECT posting_id, account_id, fingerprint, occurrence FROM transaction_sources \
             WHERE transaction_id = ? AND posting_id IS NOT NULL",
        )
        .bind(transaction_id.to_string())
        .fetch_all(&self.pool)
        .await?;

        let mut map = HashMap::with_capacity(rows.len());
        for (posting_id, raw_account, fingerprint, raw_occurrence) in rows {
            let occurrence = u32::try_from(raw_occurrence)
                .map_err(|_err| crate::BcError::BadData("occurrence exceeds u32".into()))?;
            let account_id = raw_account
                .parse::<AccountId>()
                .map_err(|e: bc_models::IdParseError| crate::BcError::BadData(e.to_string()))?;
            map.insert(
                posting_id,
                PostingProvenance {
                    account_id,
                    fingerprint,
                    occurrence,
                },
            );
        }
        Ok(map)
    }

    /// Lists all source references attached to a transaction, in occurrence order.
    ///
    /// Ordered by `occurrence` (stable across imports) rather than `created_at`,
    /// whose sub-second ties within a single import batch would be unstable.
    ///
    /// # Arguments
    ///
    /// * `transaction_id` - The transaction whose references to list.
    ///
    /// # Errors
    ///
    /// Returns [`crate::BcError`] on query failure or malformed stored data.
    #[inline]
    pub async fn list_for_transaction(
        &self,
        transaction_id: &TransactionId,
    ) -> BcResult<Vec<SourceRef>> {
        let rows: Vec<SourceRow> = sqlx::query_as(
            "SELECT id, transaction_id, posting_id, account_id, date, narration, amount, \
                        commodity, reference, occurrence, created_at, import_batch_id, \
                        owns_posting \
                 FROM transaction_sources WHERE transaction_id = ? ORDER BY occurrence ASC",
        )
        .bind(transaction_id.to_string())
        .fetch_all(&self.pool)
        .await?;

        rows.into_iter().map(parse_source_row).collect()
    }

    /// Detaches (deletes) a source reference by ID.
    ///
    /// Appends a [`crate::Event::TransactionSourceDetached`] and deletes the row.
    /// For an orphan, the event names the deleted transaction it came from.
    ///
    /// # Arguments
    ///
    /// * `id` - The source reference to remove.
    ///
    /// # Errors
    ///
    /// Returns [`crate::BcError::NotFound`] if no such reference exists, or a
    /// database error on failure.
    #[inline]
    pub async fn detach(&self, id: &SourceRefId) -> BcResult<()> {
        let raw_transaction_id: Option<String> = sqlx::query_scalar(
            "SELECT COALESCE(transaction_id, deleted_transaction_id) \
             FROM transaction_sources WHERE id = ?",
        )
        .bind(id.to_string())
        .fetch_optional(&self.pool)
        .await?;
        let Some(found_transaction_id) = raw_transaction_id else {
            return Err(crate::BcError::NotFound(format!("source reference {id}")));
        };
        let transaction_id = found_transaction_id
            .parse::<TransactionId>()
            .map_err(|e: bc_models::IdParseError| crate::BcError::BadData(e.to_string()))?;

        let event = crate::Event::TransactionSourceDetached {
            id: id.clone(),
            transaction_id,
        };

        let mut db_tx = self.pool.begin().await?;
        insert_event(&event, &mut db_tx).await?;
        sqlx::query("DELETE FROM transaction_sources WHERE id = ?")
            .bind(id.to_string())
            .execute(&mut *db_tx)
            .await?;
        db_tx.commit().await?;
        Ok(())
    }

    /// Lists the statement rows the user rejected: leg tombstones on live
    /// transactions, and the references of transactions deleted with their
    /// provenance kept, grouped per deleted transaction.
    ///
    /// # Arguments
    ///
    /// * `account` - Only rows with a leg on this account, when given.
    ///
    /// # Returns
    ///
    /// The rejected rows, ordered by date, then reference id.
    ///
    /// # Errors
    ///
    /// Returns [`crate::BcError`] on query failure or malformed stored data.
    #[inline]
    pub async fn rejected(&self, account: Option<&AccountId>) -> BcResult<Vec<RejectedRow>> {
        let rows: Vec<RejectedRaw> = sqlx::query_as(
            "SELECT id, transaction_id, deleted_transaction_id, account_id, date, narration, \
                    amount, commodity \
             FROM transaction_sources WHERE posting_id IS NULL \
             ORDER BY date, id",
        )
        .fetch_all(&self.pool)
        .await?;

        let mut out: Vec<RejectedRow> = Vec::new();
        let mut groups: HashMap<String, usize> = HashMap::new();
        for (raw_id, raw_live, raw_deleted, raw_account, raw_date, narration, raw_amount, code) in
            rows
        {
            let leg = RejectedLeg {
                reference: parse_id(&raw_id)?,
                account_id: parse_id(&raw_account)?,
                date: raw_date
                    .parse::<Date>()
                    .map_err(|e| crate::BcError::BadData(e.to_string()))?,
                narration,
                amount: parse_amount(raw_amount, code)?,
            };
            match (raw_live, raw_deleted) {
                (Some(live), _) => out.push(RejectedRow::Leg {
                    transaction_id: parse_id(&live)?,
                    leg,
                }),
                (None, Some(deleted)) => {
                    if let Some(&index) = groups.get(&deleted) {
                        if let Some(RejectedRow::Transaction { legs, .. }) = out.get_mut(index) {
                            legs.push(leg);
                        }
                    } else {
                        groups.insert(deleted.clone(), out.len());
                        out.push(RejectedRow::Transaction {
                            deleted_transaction_id: parse_id(&deleted)?,
                            legs: vec![leg],
                        });
                    }
                }
                (None, None) => {
                    return Err(crate::BcError::BadData(
                        "reference names no transaction".into(),
                    ));
                }
            }
        }

        if let Some(wanted) = account {
            out.retain(|row| match row {
                RejectedRow::Leg { leg, .. } => leg.account_id == *wanted,
                RejectedRow::Transaction { legs, .. } => {
                    legs.iter().any(|leg| leg.account_id == *wanted)
                }
            });
        }
        Ok(out)
    }

    /// Releases rejected rows so the next import treats them as new.
    ///
    /// A leg tombstone releases singly, and the next import reattaches it. A
    /// deleted transaction releases whole, so the next import recreates the
    /// transaction rather than a fragment. All targets succeed or none does.
    ///
    /// # Arguments
    ///
    /// * `targets` - The legs and deleted transactions to release.
    ///
    /// # Returns
    ///
    /// The number of source references deleted.
    ///
    /// # Errors
    ///
    /// Returns [`crate::BcError::NotFound`] for an unknown reference or a
    /// transaction with nothing rejected, and [`crate::BcError::BadData`] for
    /// a live reference or an orphan named by its own id.
    #[inline]
    pub async fn release(&self, targets: &[ReleaseTarget]) -> BcResult<usize> {
        let mut db_tx = self.pool.begin().await?;
        let mut released = 0_usize;
        for target in targets {
            match target {
                ReleaseTarget::Leg(id) => {
                    let row: Option<(Option<String>, Option<String>, Option<String>)> =
                        sqlx::query_as(
                            "SELECT transaction_id, deleted_transaction_id, posting_id \
                             FROM transaction_sources WHERE id = ?",
                        )
                        .bind(id.to_string())
                        .fetch_optional(&mut *db_tx)
                        .await?;
                    let Some((owner, deleted, posting)) = row else {
                        return Err(crate::BcError::NotFound(format!("source reference {id}")));
                    };
                    if posting.is_some() {
                        return Err(crate::BcError::BadData(format!(
                            "source reference {id} names a live posting; only a deleted leg can \
                             be released"
                        )));
                    }
                    let Some(live_owner) = owner else {
                        let group = deleted.ok_or_else(|| {
                            crate::BcError::BadData(format!(
                                "source reference {id} has neither a transaction nor a deleted \
                                 transaction"
                            ))
                        })?;
                        return Err(crate::BcError::BadData(format!(
                            "source reference {id} belongs to deleted transaction {group}; \
                             release that id"
                        )));
                    };
                    let event = crate::Event::TransactionSourceDetached {
                        id: id.clone(),
                        transaction_id: parse_id(&live_owner)?,
                    };
                    insert_event(&event, &mut db_tx).await?;
                    sqlx::query("DELETE FROM transaction_sources WHERE id = ?")
                        .bind(id.to_string())
                        .execute(&mut *db_tx)
                        .await?;
                    released = released.saturating_add(1);
                }
                ReleaseTarget::Transaction(deleted) => {
                    let refs: Vec<String> = sqlx::query_scalar(
                        "SELECT id FROM transaction_sources WHERE deleted_transaction_id = ?",
                    )
                    .bind(deleted.to_string())
                    .fetch_all(&mut *db_tx)
                    .await?;
                    if refs.is_empty() {
                        return Err(crate::BcError::NotFound(format!(
                            "no rejected statement rows for transaction {deleted}"
                        )));
                    }
                    for raw in &refs {
                        let event = crate::Event::TransactionSourceDetached {
                            id: parse_id(raw)?,
                            transaction_id: deleted.clone(),
                        };
                        insert_event(&event, &mut db_tx).await?;
                    }
                    sqlx::query("DELETE FROM transaction_sources WHERE deleted_transaction_id = ?")
                        .bind(deleted.to_string())
                        .execute(&mut *db_tx)
                        .await?;
                    released = released.saturating_add(refs.len());
                }
            }
        }
        db_tx.commit().await?;
        Ok(released)
    }

    /// Summarises the import provenance a transaction carries, counting
    /// imported legs.
    ///
    /// # Arguments
    ///
    /// * `transaction_id` - The transaction to summarise. One with no
    ///   references, or that does not exist, summarises as zero imported legs.
    ///
    /// # Errors
    ///
    /// Returns [`crate::BcError`] on query failure or malformed stored data.
    #[inline]
    pub async fn summary(&self, transaction_id: &TransactionId) -> BcResult<ProvenanceSummary> {
        let rows: Vec<String> = sqlx::query_scalar(
            "SELECT ts.account_id FROM transaction_sources ts \
             LEFT JOIN postings p ON p.id = ts.posting_id \
             WHERE ts.transaction_id = ? \
             ORDER BY p.position IS NULL, p.position, ts.id",
        )
        .bind(transaction_id.to_string())
        .fetch_all(&self.pool)
        .await?;
        let mut account_ids: Vec<AccountId> = Vec::new();
        for raw in &rows {
            let account_id: AccountId = parse_id(raw)?;
            if !account_ids.contains(&account_id) {
                account_ids.push(account_id);
            }
        }
        Ok(ProvenanceSummary {
            rows: rows.len(),
            account_ids,
        })
    }
}

/// Raw row behind a [`RejectedLeg`]: reference, live transaction, deleted
/// transaction, account, date, narration, amount value and commodity.
type RejectedRaw = (
    String,
    Option<String>,
    Option<String>,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
);

/// Parses a stored typed id.
///
/// # Errors
///
/// Returns [`crate::BcError::BadData`] when the text is not a valid id.
fn parse_id<T>(raw: &str) -> BcResult<T>
where
    T: core::str::FromStr<Err = bc_models::IdParseError>,
{
    raw.parse::<T>()
        .map_err(|e: bc_models::IdParseError| crate::BcError::BadData(e.to_string()))
}

/// Combines a stored amount value and commodity.
///
/// Both NULL is an elided leg. A half-populated pair is malformed, not elided:
/// reading it as elided would recompute a fingerprint that no longer matches
/// the stored key.
///
/// # Errors
///
/// Returns [`crate::BcError::BadData`] on a malformed decimal or a half pair.
fn parse_amount(
    stored_value: Option<String>,
    stored_code: Option<String>,
) -> BcResult<Option<Amount>> {
    match (stored_value, stored_code) {
        (Some(raw_value), Some(code)) => {
            let value = raw_value
                .parse::<rust_decimal::Decimal>()
                .map_err(|e| crate::BcError::BadData(e.to_string()))?;
            Ok(Some(Amount::new(value, CommodityCode::new(&code))))
        }
        (None, None) => Ok(None),
        (Some(_), None) | (None, Some(_)) => Err(crate::BcError::BadData(
            "source reference has an amount without a commodity, or the reverse".into(),
        )),
    }
}

/// Parses a `transaction_sources` row tuple into a [`SourceRef`].
///
/// # Errors
///
/// Returns [`crate::BcError::BadData`] if any stored ID, date, amount, or count is malformed.
fn parse_source_row(row: SourceRow) -> BcResult<SourceRef> {
    let (
        raw_id,
        raw_tx,
        raw_posting,
        raw_acct,
        raw_date,
        narration,
        raw_amount,
        commodity,
        reference,
        raw_occurrence,
        raw_created,
        raw_import_batch_id,
        raw_owns_posting,
    ) = row;

    let id = raw_id
        .parse::<SourceRefId>()
        .map_err(|e: bc_models::IdParseError| crate::BcError::BadData(e.to_string()))?;
    let transaction_id = raw_tx
        .parse::<TransactionId>()
        .map_err(|e: bc_models::IdParseError| crate::BcError::BadData(e.to_string()))?;
    // A NULL posting_id is a tombstone, not malformed data: the reference
    // outlived the leg it describes.
    let posting_id = raw_posting
        .map(|raw| {
            raw.parse::<PostingId>()
                .map_err(|e: bc_models::IdParseError| crate::BcError::BadData(e.to_string()))
        })
        .transpose()?;
    let account_id = raw_acct
        .parse::<AccountId>()
        .map_err(|e: bc_models::IdParseError| crate::BcError::BadData(e.to_string()))?;
    let date = raw_date
        .parse::<Date>()
        .map_err(|e| crate::BcError::BadData(e.to_string()))?;
    let amount = parse_amount(raw_amount, commodity)?;
    let occurrence = u32::try_from(raw_occurrence)
        .map_err(|_err| crate::BcError::BadData("occurrence exceeds u32".into()))?;
    let created_at = raw_created
        .parse::<Timestamp>()
        .map_err(|e| crate::BcError::BadData(e.to_string()))?;
    let import_batch_id = raw_import_batch_id
        .map(|raw| {
            raw.parse::<bc_models::ImportBatchId>()
                .map_err(|e: bc_models::IdParseError| crate::BcError::BadData(e.to_string()))
        })
        .transpose()?;

    let with_reference = SourceRef::builder()
        .id(id)
        .transaction_id(transaction_id)
        .posting_id(posting_id)
        .account_id(account_id)
        .date(date)
        .narration(narration)
        .amount(amount)
        .occurrence(occurrence)
        .import_batch_id(import_batch_id)
        .owns_posting(raw_owns_posting != 0)
        .created_at(created_at)
        .reference(reference);
    Ok(with_reference.build())
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_models::AccountType;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal::Decimal;

    use super::*;
    use crate::DeleteMode;

    async fn make_account(pool: &SqlitePool) -> AccountId {
        crate::AccountService::new(pool.clone())
            .create()
            .name("Bank")
            .account_type(AccountType::Asset)
            .call()
            .await
            .expect("create account")
    }

    /// Creates a root account with a caller-supplied name.
    ///
    /// Used when a test needs more than one distinct root account in the same
    /// database: `make_account`'s fixed "Bank" name would collide with
    /// `idx_accounts_sibling_unique` on a second call.
    async fn make_account_named(pool: &SqlitePool, name: &str) -> AccountId {
        crate::AccountService::new(pool.clone())
            .create()
            .name(name)
            .account_type(AccountType::Asset)
            .call()
            .await
            .expect("create account")
    }

    /// Creates a two-legged transaction and returns its ID and the posting
    /// ID of the leg on `account`.
    ///
    /// The counter account is given a fresh unique name each call (rather than a
    /// fixed "Counter"), so calling this twice in one test — to build two distinct
    /// transactions — does not collide with the sibling-unique index on `accounts`.
    async fn make_tx(pool: &SqlitePool, account: &AccountId) -> (TransactionId, PostingId) {
        let counter = crate::AccountService::new(pool.clone())
            .create()
            .name(&format!("Counter-{}", AccountId::new()))
            .account_type(AccountType::Asset)
            .call()
            .await
            .expect("create counter");
        let posting_id = PostingId::new();
        let tx = bc_models::Transaction::builder()
            .id(TransactionId::new())
            .date(date(2025, 6, 27))
            .description("row")
            .postings(vec![
                bc_models::Posting::builder()
                    .id(posting_id.clone())
                    .account_id(account.clone())
                    .amount(Amount::new(
                        Decimal::from(100_i32),
                        CommodityCode::new("AUD"),
                    ))
                    .build(),
                bc_models::Posting::builder()
                    .id(bc_models::PostingId::new())
                    .account_id(counter)
                    .amount(Amount::new(
                        Decimal::from(-100_i32),
                        CommodityCode::new("AUD"),
                    ))
                    .build(),
            ])
            .reconciliation(bc_models::Reconciliation::Reconciled)
            .created_at(Timestamp::now())
            .build();
        let id = tx.id().clone();
        crate::TransactionService::new(pool.clone())
            .create(tx)
            .await
            .expect("create tx");
        (id, posting_id)
    }

    fn source(
        tx: &TransactionId,
        posting: &PostingId,
        account: &AccountId,
        occurrence: u32,
    ) -> SourceRef {
        SourceRef::builder()
            .id(SourceRefId::new())
            .transaction_id(tx.clone())
            .posting_id(Some(posting.clone()))
            .account_id(account.clone())
            .date(date(2025, 6, 27))
            .narration("ACME")
            .amount(Some(Amount::new(
                Decimal::from(100_i32),
                CommodityCode::new("AUD"),
            )))
            .occurrence(occurrence)
            .import_batch_id(None)
            .owns_posting(false)
            .created_at(Timestamp::now())
            .build()
    }

    /// The stored occurrence ordinals for one `(account, fingerprint)`, sorted.
    fn occurrences_at(
        legs: &HashMap<(String, String), Vec<StoredLeg>>,
        account: &AccountId,
        fingerprint: &str,
    ) -> Vec<u32> {
        let mut found: Vec<u32> = legs
            .get(&(account.to_string(), fingerprint.to_owned()))
            .map_or_default(|stored| stored.iter().map(|leg| leg.occurrence).collect());
        found.sort_unstable();
        found
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn attach_then_count_and_list(pool: SqlitePool) {
        let account = make_account(&pool).await;
        let (tx, posting) = make_tx(&pool, &account).await;
        let svc = Service::new(pool.clone());

        svc.attach(&source(&tx, &posting, &account, 0))
            .await
            .expect("attach");

        let fp = SourceRef::compute_fingerprint(
            jiff::civil::date(2025, 6, 27),
            "ACME",
            Some(&Amount::new(
                Decimal::from(100_i32),
                CommodityCode::new("AUD"),
            )),
            None,
        );
        let legs = svc
            .existing_legs(core::slice::from_ref(&account))
            .await
            .expect("existing_legs");
        assert_eq!(
            occurrences_at(&legs, &account, &fp),
            vec![0_u32],
            "the attached reference claims occurrence 0"
        );

        let listed = svc.list_for_transaction(&tx).await.expect("list");
        assert_eq!(listed.len(), 1);
        assert_eq!(
            listed.first().expect("one source ref").account_id(),
            &account
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn detach_removes_the_ref(pool: SqlitePool) {
        let account = make_account(&pool).await;
        let (tx, posting) = make_tx(&pool, &account).await;
        let svc = Service::new(pool.clone());
        let sr = source(&tx, &posting, &account, 0);
        let id = sr.id().clone();
        svc.attach(&sr).await.expect("attach");

        svc.detach(&id).await.expect("detach");

        assert!(
            svc.list_for_transaction(&tx)
                .await
                .expect("list")
                .is_empty()
        );
    }

    /// A transaction carrying one attached reference, returning both ids.
    async fn transaction_with_reference(pool: &SqlitePool) -> (TransactionId, SourceRefId) {
        let account = make_account(pool).await;
        let (tx, posting) = make_tx(pool, &account).await;
        let sr = source(&tx, &posting, &account, 0);
        let id = sr.id().clone();
        Service::new(pool.clone())
            .attach(&sr)
            .await
            .expect("attach");
        (tx, id)
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn detach_of_an_orphan_records_its_deleted_transaction(pool: SqlitePool) {
        let (tx_id, reference) = transaction_with_reference(&pool).await;
        crate::TransactionService::new(pool.clone())
            .delete(&tx_id, DeleteMode::KeepProvenance)
            .await
            .expect("delete");

        Service::new(pool.clone())
            .detach(&reference)
            .await
            .expect("detach");

        let aggregate: String = sqlx::query_scalar(
            "SELECT aggregate_id FROM events WHERE kind = 'TransactionSourceDetached'",
        )
        .fetch_one(&pool)
        .await
        .expect("event");
        assert_eq!(aggregate, tx_id.to_string());
        let remaining: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM transaction_sources")
            .fetch_one(&pool)
            .await
            .expect("count");
        assert_eq!(remaining, 0, "the orphan is gone");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn existing_legs_reports_an_orphan_as_rejected(pool: SqlitePool) {
        let account = make_account(&pool).await;
        let (tx, posting) = make_tx(&pool, &account).await;
        let svc = Service::new(pool.clone());
        svc.attach(&source(&tx, &posting, &account, 0))
            .await
            .expect("attach");
        crate::TransactionService::new(pool.clone())
            .delete(&tx, DeleteMode::KeepProvenance)
            .await
            .expect("delete");

        let legs = svc
            .existing_legs(core::slice::from_ref(&account))
            .await
            .expect("existing_legs");

        let holders: Vec<SlotHolder> = legs
            .values()
            .flatten()
            .map(|leg| leg.holder.clone())
            .collect();
        assert_eq!(holders, vec![SlotHolder::Rejected(tx)]);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn attach_rejects_non_posting_account(pool: SqlitePool) {
        let account = make_account(&pool).await;
        let (tx, posting) = make_tx(&pool, &account).await;
        // A third account that is NOT a posting account of `tx`.
        let stranger = crate::AccountService::new(pool.clone())
            .create()
            .name("Stranger")
            .account_type(AccountType::Asset)
            .call()
            .await
            .expect("create stranger");
        let svc = Service::new(pool.clone());

        let result = svc.attach(&source(&tx, &posting, &stranger, 0)).await;
        assert!(
            matches!(result, Err(crate::BcError::InvalidInput(_))),
            "attaching to a non-posting account must be rejected, got {result:?}"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn attach_rejects_posting_from_a_different_transaction(pool: SqlitePool) {
        let account = make_account(&pool).await;
        let (tx, _posting) = make_tx(&pool, &account).await;
        // A second, unrelated transaction that also posts to `account`. Matching
        // accounts is not enough: the reference names a posting, and that posting
        // must belong to the reference's own transaction.
        let (_other_tx, other_posting) = make_tx(&pool, &account).await;
        let svc = Service::new(pool.clone());

        let result = svc.attach(&source(&tx, &other_posting, &account, 0)).await;
        assert!(
            matches!(result, Err(crate::BcError::InvalidInput(_))),
            "attaching a posting from a different transaction must be rejected, got {result:?}"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn detach_then_reattach_same_occurrence_succeeds(pool: SqlitePool) {
        let account = make_account(&pool).await;
        let (tx, posting) = make_tx(&pool, &account).await;
        let svc = Service::new(pool.clone());

        // Three identical references at occurrences 0, 1, 2.
        let occ1 = source(&tx, &posting, &account, 1);
        let occ1_id = occ1.id().clone();
        svc.attach(&source(&tx, &posting, &account, 0))
            .await
            .expect("attach 0");
        svc.attach(&occ1).await.expect("attach 1");
        svc.attach(&source(&tx, &posting, &account, 2))
            .await
            .expect("attach 2");

        // Detach the middle one, leaving a gap in the stored slots.
        svc.detach(&occ1_id).await.expect("detach 1");

        let fp = SourceRef::compute_fingerprint(
            date(2025, 6, 27),
            "ACME",
            Some(&Amount::new(
                Decimal::from(100_i32),
                CommodityCode::new("AUD"),
            )),
            None,
        );
        let legs = svc
            .existing_legs(core::slice::from_ref(&account))
            .await
            .expect("existing_legs");
        assert_eq!(
            occurrences_at(&legs, &account, &fp),
            vec![0_u32, 2],
            "detaching the middle reference leaves a gap in the stored slots"
        );

        // Re-attaching occurrence 1 (fresh id) must succeed — its slot is free,
        // so the UNIQUE (account, fingerprint, occurrence) key is not violated.
        svc.attach(&source(&tx, &posting, &account, 1))
            .await
            .expect("re-attach occurrence 1 after detach");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn existing_legs_reports_the_owning_transaction(pool: SqlitePool) {
        let account = make_account(&pool).await;
        let (tx, posting_id) = make_tx(&pool, &account).await;
        let svc = Service::new(pool.clone());

        let amount = Amount::new(Decimal::from(-5_i64), CommodityCode::new("AUD"));
        let source = SourceRef::builder()
            .id(SourceRefId::new())
            .transaction_id(tx.clone())
            .posting_id(Some(posting_id))
            .account_id(account.clone())
            .date(date(2025, 6, 27))
            .narration("COFFEE")
            .amount(Some(amount.clone()))
            .reference(None)
            .occurrence(0)
            .import_batch_id(None)
            .owns_posting(false)
            .created_at(Timestamp::now())
            .build();
        svc.attach(&source).await.expect("attach");

        let legs = svc
            .existing_legs(core::slice::from_ref(&account))
            .await
            .expect("existing_legs");

        let fingerprint =
            SourceRef::compute_fingerprint(date(2025, 6, 27), "COFFEE", Some(&amount), None);
        let stored = legs
            .get(&(account.to_string(), fingerprint))
            .expect("leg present");
        assert_eq!(stored.len(), 1);
        let leg = stored.first().expect("leg present");
        assert_eq!(leg.occurrence, 0);
        assert_eq!(
            leg.holder,
            SlotHolder::Live(tx),
            "the owning transaction is what lets a later pass attach a missing leg"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn existing_legs_is_empty_for_untouched_accounts(pool: SqlitePool) {
        let account = make_account(&pool).await;
        let svc = Service::new(pool.clone());
        let legs = svc.existing_legs(&[account]).await.expect("existing_legs");
        assert!(legs.is_empty());
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn existing_legs_groups_multiple_occurrences_of_one_fingerprint(pool: SqlitePool) {
        let account = make_account(&pool).await;
        // Two distinct transactions, each contributing one leg to `account` with
        // the same date/narration/amount — i.e. the same fingerprint — at
        // different occurrences, the way two genuinely identical charges land
        // in one account.
        let (tx_a, posting_a) = make_tx(&pool, &account).await;
        let (tx_b, posting_b) = make_tx(&pool, &account).await;
        let svc = Service::new(pool.clone());

        let amount = Amount::new(Decimal::from(-5_i64), CommodityCode::new("AUD"));
        let build = |tx: &TransactionId, posting: &PostingId, occurrence: u32| {
            SourceRef::builder()
                .id(SourceRefId::new())
                .transaction_id(tx.clone())
                .posting_id(Some(posting.clone()))
                .account_id(account.clone())
                .date(date(2025, 6, 27))
                .narration("COFFEE")
                .amount(Some(amount.clone()))
                .reference(None)
                .occurrence(occurrence)
                .import_batch_id(None)
                .owns_posting(false)
                .created_at(Timestamp::now())
                .build()
        };
        svc.attach(&build(&tx_a, &posting_a, 0))
            .await
            .expect("attach occurrence 0");
        svc.attach(&build(&tx_b, &posting_b, 1))
            .await
            .expect("attach occurrence 1");

        let legs = svc
            .existing_legs(core::slice::from_ref(&account))
            .await
            .expect("existing_legs");

        let fingerprint =
            SourceRef::compute_fingerprint(date(2025, 6, 27), "COFFEE", Some(&amount), None);
        let mut stored = legs
            .get(&(account.to_string(), fingerprint))
            .expect("both legs present")
            .clone();
        stored.sort_by_key(|leg| leg.occurrence);

        assert_eq!(
            stored.len(),
            2,
            "both occurrences of the shared fingerprint must be kept, not overwritten"
        );
        let first = stored.first().expect("first leg present");
        let second = stored.get(1).expect("second leg present");
        assert_eq!(first.occurrence, 0);
        assert_eq!(first.holder, SlotHolder::Live(tx_a));
        assert_eq!(second.occurrence, 1);
        assert_eq!(second.holder, SlotHolder::Live(tx_b));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn existing_legs_keeps_accounts_in_separate_buckets(pool: SqlitePool) {
        let account_a = make_account_named(&pool, "Bank A").await;
        let account_b = make_account_named(&pool, "Bank B").await;
        let (tx_a, posting_a) = make_tx(&pool, &account_a).await;
        let (tx_b, posting_b) = make_tx(&pool, &account_b).await;
        let svc = Service::new(pool.clone());

        // Same date/narration/amount on both accounts, so the fingerprint half
        // of the key is identical — only the account should disambiguate them.
        let amount = Amount::new(Decimal::from(-5_i64), CommodityCode::new("AUD"));
        let build = |account: &AccountId, tx: &TransactionId, posting: &PostingId| {
            SourceRef::builder()
                .id(SourceRefId::new())
                .transaction_id(tx.clone())
                .posting_id(Some(posting.clone()))
                .account_id(account.clone())
                .date(date(2025, 6, 27))
                .narration("COFFEE")
                .amount(Some(amount.clone()))
                .reference(None)
                .occurrence(0)
                .import_batch_id(None)
                .owns_posting(false)
                .created_at(Timestamp::now())
                .build()
        };
        svc.attach(&build(&account_a, &tx_a, &posting_a))
            .await
            .expect("attach to account A");
        svc.attach(&build(&account_b, &tx_b, &posting_b))
            .await
            .expect("attach to account B");

        let legs = svc
            .existing_legs(&[account_a.clone(), account_b.clone()])
            .await
            .expect("existing_legs");

        let fingerprint =
            SourceRef::compute_fingerprint(date(2025, 6, 27), "COFFEE", Some(&amount), None);

        let legs_a = legs
            .get(&(account_a.to_string(), fingerprint.clone()))
            .expect("account A's leg present");
        assert_eq!(legs_a.len(), 1);
        assert_eq!(
            legs_a.first().expect("account A's leg present").holder,
            SlotHolder::Live(tx_a)
        );

        let legs_b = legs
            .get(&(account_b.to_string(), fingerprint))
            .expect("account B's leg present");
        assert_eq!(legs_b.len(), 1);
        assert_eq!(
            legs_b.first().expect("account B's leg present").holder,
            SlotHolder::Live(tx_b)
        );

        assert_eq!(
            legs.len(),
            2,
            "each account's leg must occupy its own key, not a shared one"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn ownership_round_trips_through_the_projection(pool: SqlitePool) {
        let account = make_account(&pool).await;
        let (tx, posting) = make_tx(&pool, &account).await;
        let svc = Service::new(pool.clone());

        let owned = SourceRef::builder()
            .id(SourceRefId::new())
            .transaction_id(tx.clone())
            .posting_id(Some(posting.clone()))
            .account_id(account.clone())
            .date(date(2025, 6, 27))
            .narration("ACME")
            .amount(Some(Amount::new(
                Decimal::from(100_i32),
                CommodityCode::new("AUD"),
            )))
            .occurrence(0)
            .import_batch_id(None)
            .owns_posting(true)
            .created_at(Timestamp::now())
            .build();
        svc.attach(&owned).await.expect("attach");

        let stored = svc.list_for_transaction(&tx).await.expect("list");
        assert_eq!(stored.len(), 1);
        assert!(
            stored.first().expect("one source ref").owns_posting(),
            "a reference whose posting the import created must read back as owning it"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_reference_defaults_to_not_owning_its_posting(pool: SqlitePool) {
        let account = make_account(&pool).await;
        let (tx, posting) = make_tx(&pool, &account).await;
        let svc = Service::new(pool.clone());

        // `source` never sets ownership, standing in for every caller outside an
        // import: they attached provenance to a posting that already existed.
        svc.attach(&source(&tx, &posting, &account, 0))
            .await
            .expect("attach");

        let stored = svc.list_for_transaction(&tx).await.expect("list");
        assert!(
            !stored.first().expect("one source ref").owns_posting(),
            "provenance attached outside an import created no posting"
        );
    }

    /// Number of stored source references.
    async fn count_sources(pool: &SqlitePool) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM transaction_sources")
            .fetch_one(pool)
            .await
            .expect("count")
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn release_refuses_live_provenance(pool: SqlitePool) {
        let (tx_id, reference) = transaction_with_reference(&pool).await;
        let svc = Service::new(pool.clone());

        let whole = svc.release(&[ReleaseTarget::Transaction(tx_id)]).await;
        assert!(
            matches!(whole, Err(crate::BcError::NotFound(_))),
            "{whole:?}"
        );
        let leg = svc.release(&[ReleaseTarget::Leg(reference)]).await;
        assert!(matches!(leg, Err(crate::BcError::BadData(_))), "{leg:?}");
        assert_eq!(count_sources(&pool).await, 1, "nothing was released");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn release_of_an_orphan_leg_names_its_group(pool: SqlitePool) {
        let (tx_id, reference) = transaction_with_reference(&pool).await;
        crate::TransactionService::new(pool.clone())
            .delete(&tx_id, DeleteMode::KeepProvenance)
            .await
            .expect("delete");

        let err = Service::new(pool)
            .release(&[ReleaseTarget::Leg(reference)])
            .await
            .expect_err("an orphan releases with its group");
        assert!(err.to_string().contains(&tx_id.to_string()), "{err}");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn release_is_all_or_nothing(pool: SqlitePool) {
        let (tx_id, _) = transaction_with_reference(&pool).await;
        crate::TransactionService::new(pool.clone())
            .delete(&tx_id, DeleteMode::KeepProvenance)
            .await
            .expect("delete");

        let result = Service::new(pool.clone())
            .release(&[
                ReleaseTarget::Transaction(tx_id),
                ReleaseTarget::Transaction(TransactionId::new()),
            ])
            .await;
        result.expect_err("the unknown target fails the batch");
        assert_eq!(
            count_sources(&pool).await,
            1,
            "the valid target rolled back too"
        );
    }

    #[rstest]
    #[case::source_ref(SourceRefId::new().to_string(), true)]
    #[case::transaction(TransactionId::new().to_string(), false)]
    fn release_targets_parse_by_prefix(#[case] raw: String, #[case] is_leg: bool) {
        let target: ReleaseTarget = raw.parse().expect("parse");
        assert_eq!(matches!(target, ReleaseTarget::Leg(_)), is_leg);
    }

    #[test]
    fn an_unknown_prefix_is_bad_data() {
        let raw = AccountId::new().to_string();
        let err = raw.parse::<ReleaseTarget>().expect_err("prefix");
        assert!(matches!(err, crate::BcError::BadData(_)));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn summary_counts_live_and_tombstoned_references(pool: SqlitePool) {
        let (tx_id, reference) = transaction_with_reference(&pool).await;
        sqlx::query("UPDATE transaction_sources SET posting_id = NULL WHERE id = ?")
            .bind(reference.to_string())
            .execute(&pool)
            .await
            .expect("tombstone");

        let summary = Service::new(pool).summary(&tx_id).await.expect("summary");
        assert_eq!(summary.rows, 1);
        assert_eq!(summary.account_ids.len(), 1);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn summary_lists_accounts_in_posting_order(pool: SqlitePool) {
        let account = make_account(&pool).await;
        let (tx_id, _) = make_tx(&pool, &account).await;
        let legs: Vec<(String, String)> = sqlx::query_as(
            "SELECT id, account_id FROM postings WHERE transaction_id = ? ORDER BY position",
        )
        .bind(tx_id.to_string())
        .fetch_all(&pool)
        .await
        .expect("postings");
        let svc = Service::new(pool.clone());
        // Attach the last posting first so insertion order disagrees with
        // posting order, and both references share occurrence 0.
        for (posting, owner) in legs.iter().rev() {
            let posting_id: PostingId = parse_id(posting).expect("posting id");
            let account_id: AccountId = parse_id(owner).expect("account id");
            svc.attach(&source(&tx_id, &posting_id, &account_id, 0))
                .await
                .expect("attach");
        }

        let summary = svc.summary(&tx_id).await.expect("summary");

        let expected: Vec<AccountId> = legs
            .iter()
            .map(|(_, owner)| parse_id(owner).expect("account id"))
            .collect();
        assert_eq!(summary.account_ids, expected);
    }
}
