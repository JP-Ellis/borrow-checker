//! Transfer resolution: merge/unmerge two single-posting transactions and
//! suggest candidate transfer pairs.

use std::collections::HashSet;

use bc_models::AccountId;
use bc_models::AccountType;
use bc_models::Amount;
use bc_models::SourceRefId;
use bc_models::Transaction;
use bc_models::TransactionId;
use jiff::Unit;
use jiff::civil::Date;
use sqlx::SqlitePool;

use crate::BcError;
use crate::BcResult;
use crate::Warned;
use crate::Warning;

/// Merges, unmerges, and suggests transfer pairs.
#[non_exhaustive]
#[derive(Debug, Clone)]
pub struct Service {
    /// SQLite connection pool.
    pool: SqlitePool,
}

/// The survivor's pre-merge state, captured by a [`crate::Event::TransactionsMerged`]
/// and restored by [`Service::unmerge`].
struct SurvivorSnapshot {
    /// Survivor's value date before the merge.
    date: jiff::civil::Date,
    /// Survivor's transaction-level tags before the merge.
    tags: Vec<bc_models::TagId>,
    /// Survivor's metadata before the merge.
    metadata: bc_models::Metadata,
    /// Survivor's reconciliation state before the merge.
    reconciliation: bc_models::Reconciliation,
    /// Whether the merge was asked to flag its result.
    flagged: bool,
}

impl Service {
    /// Creates a new transfer service.
    ///
    /// # Arguments
    ///
    /// * `pool` - A SQLite connection pool.
    #[inline]
    #[must_use = "constructs a transfer service without touching the database"]
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// Merges `absorbed_id` into `survivor_id`.
    ///
    /// Moves the absorbed transaction's single posting and its source references
    /// onto the survivor, unions tags/dates, sets the survivor date to the
    /// earlier of the two, then deletes the absorbed transaction. Records a
    /// self-contained [`crate::Event::TransactionsMerged`] so the merge can be
    /// reversed by [`Service::unmerge`]. The survivor's reversals are rebuilt
    /// to match. All writes share one DB transaction.
    ///
    /// The two postings need not be equal and opposite: "warn, don't block"
    /// means a pair that leaves a residual still merges, and the residual
    /// comes back as a [`Warning::UnbalancedMerge`] rather than blocking the
    /// write. A later `transaction edit --add` can balance it. A survivor that
    /// takes the absorbed transaction's earlier date comes back as a
    /// [`Warning::MergeMovedDate`]. Both legs are then checked against their
    /// accounts at the merged date, as an edit checks them.
    ///
    /// # Arguments
    ///
    /// * `survivor_id` - The transaction that survives (its ID and user fields persist).
    /// * `absorbed_id` - The transaction fused into the survivor.
    /// * `flag` - Marks the survivor `Flagged`, whatever state the two were in.
    ///   Otherwise it keeps the more settled of the two states.
    ///
    /// # Returns
    ///
    /// The warnings the merge raised.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::NotFound`] if either transaction is missing,
    /// [`BcError::InvalidInput`] if either is a reversal or `absorbed_id` has
    /// one,
    /// [`BcError::NotMergeable`] if the pair fails a hard merge precondition
    /// (self-merge, a leg with other than one posting, a posting with no
    /// concrete amount, differing commodities, or a zero amount), or
    /// [`BcError`] on a database failure.
    #[inline]
    #[expect(
        clippy::too_many_lines,
        reason = "one cohesive atomic merge: validate, snapshot, and mutate five projection tables"
    )]
    pub async fn merge(
        &self,
        survivor_id: &TransactionId,
        absorbed_id: &TransactionId,
        flag: bool,
    ) -> BcResult<Warned<()>> {
        if survivor_id == absorbed_id {
            return Err(BcError::NotMergeable {
                reason: "cannot merge a transaction with itself".to_owned(),
            });
        }
        let txs = crate::TransactionService::new(self.pool.clone());
        let srcs = crate::SourceService::new(self.pool.clone());

        let survivor = txs.find_by_id(survivor_id).await?;
        let absorbed = txs.find_by_id(absorbed_id).await?;
        let unbalanced = check_mergeable(&survivor, &absorbed)?;

        let absorbed_posting =
            absorbed
                .postings()
                .first()
                .ok_or_else(|| BcError::NotMergeable {
                    reason: "absorbed has no posting".to_owned(),
                })?;
        let survivor_posting_count = i64::try_from(survivor.postings().len())
            .map_err(|_err| BcError::BadData("posting count exceeds i64".into()))?;

        let absorbed_refs = srcs.list_for_transaction(absorbed_id).await?;
        let source_ref_ids: Vec<SourceRefId> =
            absorbed_refs.iter().map(|r| r.id().clone()).collect();

        let new_date = survivor.date().min(absorbed.date());
        let moved_date = (new_date != survivor.date()).then(|| Warning::MergeMovedDate {
            from: survivor.date(),
            to: new_date,
        });
        let new_reconciliation =
            merged_reconciliation(survivor.reconciliation(), absorbed.reconciliation(), flag);

        let snapshot = crate::events::AbsorbedTransaction {
            id: absorbed_id.clone(),
            date: absorbed.date(),
            description: absorbed.description().to_owned(),
            reconciliation: absorbed.reconciliation(),
            created_at: *absorbed.created_at(),
            tag_ids: absorbed.tag_ids().to_vec(),
            metadata: absorbed.metadata().clone(),
            posting_id: absorbed_posting.id().clone(),
            // `check_mergeable` guarantees the absorbed transaction has exactly one
            // posting, and postings are positioned by enumeration index, so the
            // lone posting is always at position 0.
            posting_position: 0,
            source_ref_ids,
        };
        let event = crate::Event::TransactionsMerged {
            survivor_id: survivor_id.clone(),
            absorbed: snapshot,
            survivor_date_before: survivor.date(),
            survivor_tags_before: survivor.tag_ids().to_vec(),
            survivor_metadata_before: survivor.metadata().clone(),
            survivor_reconciliation_before: survivor.reconciliation(),
            flagged: flag,
        };

        let survivor_str = survivor_id.to_string();
        let absorbed_str = absorbed_id.to_string();
        let mut db_tx = self.pool.begin().await?;
        refuse_reversal_link(&mut db_tx, survivor_id, absorbed_id).await?;

        // The mergeability checks above ran on separate connections before this
        // transaction began. Re-assert inside it that both legs still hold exactly
        // one posting, so two concurrent merges into the same survivor cannot both
        // proceed and leave it with a duplicated posting.
        let survivor_now: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM postings WHERE transaction_id = ?")
                .bind(&survivor_str)
                .fetch_one(&mut *db_tx)
                .await?;
        let absorbed_now: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM postings WHERE transaction_id = ?")
                .bind(&absorbed_str)
                .fetch_one(&mut *db_tx)
                .await?;
        if survivor_now != survivor_posting_count || absorbed_now != 1 {
            return Err(BcError::NotMergeable {
                reason: "a concurrent change altered the postings; retry the merge".to_owned(),
            });
        }

        crate::events::insert_event(&event, &mut db_tx).await?;

        // Repoint the absorbed transaction's source refs onto the survivor.
        sqlx::query("UPDATE transaction_sources SET transaction_id = ? WHERE transaction_id = ?")
            .bind(&survivor_str)
            .bind(&absorbed_str)
            .execute(&mut *db_tx)
            .await?;

        // Move the absorbed posting onto the survivor at the next free position.
        sqlx::query(
            "UPDATE postings SET transaction_id = ?, position = ? WHERE transaction_id = ?",
        )
        .bind(&survivor_str)
        .bind(survivor_posting_count)
        .bind(&absorbed_str)
        .execute(&mut *db_tx)
        .await?;

        // Union the absorbed transaction's tags onto the survivor.
        sqlx::query(
            "INSERT OR IGNORE INTO transaction_tags (transaction_id, tag_id) \
             SELECT ?, tag_id FROM transaction_tags WHERE transaction_id = ?",
        )
        .bind(&survivor_str)
        .bind(&absorbed_str)
        .execute(&mut *db_tx)
        .await?;

        // Union the metadata by concatenation, dropping only exact duplicates.
        // Repeated keys are legal, so a key both legs carry is simply two
        // entries; the survivor's rows are rewritten so `position` stays
        // contiguous across the joined list.
        crate::metadata::replace(
            &mut db_tx,
            crate::metadata::Owner::Transaction,
            &survivor_str,
            &crate::metadata::union(survivor.metadata(), absorbed.metadata()),
        )
        .await?;

        // Update the survivor header: earliest date, merged reconciliation.
        sqlx::query("UPDATE transactions SET date = ?, reconciliation = ? WHERE id = ?")
            .bind(new_date.to_string())
            .bind(crate::db::to_db_str(new_reconciliation)?)
            .bind(&survivor_str)
            .execute(&mut *db_tx)
            .await?;

        // Remove the absorbed transaction's now-orphaned child rows, then itself.
        // (postings + transaction_sources were repointed above; posting_tags and
        // posting_metadata follow the moved posting; transaction_tags and
        // transaction_metadata do not cascade.)
        sqlx::query("DELETE FROM transaction_tags WHERE transaction_id = ?")
            .bind(&absorbed_str)
            .execute(&mut *db_tx)
            .await?;
        crate::metadata::delete_for(
            &mut db_tx,
            crate::metadata::Owner::Transaction,
            &absorbed_str,
        )
        .await?;
        sqlx::query("DELETE FROM transactions WHERE id = ?")
            .bind(&absorbed_str)
            .execute(&mut *db_tx)
            .await?;

        crate::reversal::refresh_reversals(&mut db_tx, survivor_id).await?;
        let merged = crate::TransactionService::find_in(&mut db_tx, survivor_id).await?;
        let account_warnings =
            crate::warning::check_postings(&mut db_tx, merged.date(), merged.postings()).await?;
        db_tx.commit().await?;
        Ok(Warned::new(
            (),
            unbalanced
                .into_iter()
                .chain(moved_date)
                .chain(account_warnings)
                .collect(),
        ))
    }

    /// Reverses the most recent un-reversed merge on `survivor_id`.
    ///
    /// Recreates the absorbed transaction with its original ID and moves its
    /// posting and source references back. The survivor is reverted only where the
    /// merge changed it: the tags and metadata entries the merge added are removed
    /// (edits made while merged are preserved), and its date/reconciliation are
    /// restored only if they still hold the values the merge wrote. The
    /// survivor's reversals are rebuilt to match. Records a
    /// [`crate::Event::TransactionUnmerged`].
    ///
    /// The absorbed leg is moved back as it stands, so an edit to that posting
    /// while merged would be restored in place of the original. Unmerge refuses
    /// once that posting has been edited or removed.
    ///
    /// # Arguments
    ///
    /// * `survivor_id` - The transaction a prior merge fused into.
    ///
    /// # Returns
    ///
    /// The ID of the restored (absorbed) transaction.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::NotMerged`] if `survivor_id` has no un-reversed merge,
    /// [`BcError::NotUnmergeable`] if the absorbed posting was edited or removed
    /// since that merge, or [`BcError`] on a database failure.
    #[inline]
    #[expect(
        clippy::too_many_lines,
        reason = "one cohesive atomic unmerge: replay history, recreate the absorbed row, and restore five projection tables"
    )]
    pub async fn unmerge(&self, survivor_id: &TransactionId) -> BcResult<TransactionId> {
        let store = crate::SqliteEventStore::new(self.pool.clone());
        let records = store.replay_for(&survivor_id.to_string()).await?;

        let Some(ActiveMerge {
            absorbed,
            before: snapshot,
            index: merge_index,
        }) = active_merges(&records)?.pop()
        else {
            return Err(BcError::NotMerged(survivor_id.clone()));
        };
        if let Some(kind) = posting_edit_since(&records, merge_index, &absorbed.posting_id)? {
            return Err(BcError::NotUnmergeable {
                reason: format!(
                    "absorbed posting {} has a {kind} event since the merge",
                    absorbed.posting_id
                ),
            });
        }

        let survivor_str = survivor_id.to_string();
        let absorbed_str = absorbed.id.to_string();
        let posting_position = i64::from(absorbed.posting_position);

        let survivor_metadata_now = crate::metadata::load_for(
            &self.pool,
            crate::metadata::Owner::Transaction,
            &[survivor_str.as_str()],
        )
        .await?
        .remove(&survivor_str)
        .unwrap_or_default();

        let unmerged = crate::Event::TransactionUnmerged {
            survivor_id: survivor_id.clone(),
            absorbed_id: absorbed.id.clone(),
        };

        let mut db_tx = self.pool.begin().await?;
        crate::events::insert_event(&unmerged, &mut db_tx).await?;

        // Recreate the absorbed transaction header with its original id.
        sqlx::query(
            "INSERT INTO transactions (id, date, description, reconciliation, created_at) \
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(&absorbed_str)
        .bind(absorbed.date.to_string())
        .bind(&absorbed.description)
        .bind(crate::db::to_db_str(absorbed.reconciliation)?)
        .bind(absorbed.created_at.to_string())
        .execute(&mut *db_tx)
        .await?;

        // Restore the absorbed transaction's own tags and dates. The recreated
        // absorbed row's child tables are empty (plain `INSERT` above), and
        // `absorbed.tag_ids` came from a real `transaction_tags` snapshot
        // (composite PK `(transaction_id, tag_id)`), so it cannot contain
        // duplicates — a plain `INSERT` here can never collide.
        for tag_id in &absorbed.tag_ids {
            sqlx::query("INSERT INTO transaction_tags (transaction_id, tag_id) VALUES (?, ?)")
                .bind(&absorbed_str)
                .bind(tag_id.to_string())
                .execute(&mut *db_tx)
                .await?;
        }
        crate::metadata::insert(
            &mut db_tx,
            crate::metadata::Owner::Transaction,
            &absorbed_str,
            &absorbed.metadata,
        )
        .await?;

        // Reverse only what the merge added to the survivor, so edits made while
        // merged survive. The merge unioned the absorbed leg's tags onto the
        // survivor (`INSERT OR IGNORE`), so the rows it introduced are exactly the
        // absorbed tags that were absent from the survivor's pre-merge snapshot;
        // remove those and leave everything else (original + intervening edits).
        for tag_id in &absorbed.tag_ids {
            if snapshot.tags.contains(tag_id) {
                continue;
            }
            sqlx::query("DELETE FROM transaction_tags WHERE transaction_id = ? AND tag_id = ?")
                .bind(&survivor_str)
                .bind(tag_id.to_string())
                .execute(&mut *db_tx)
                .await?;
        }
        // Metadata is rewritten wholesale rather than deleted row by row: a
        // repeated key gives a single `DELETE` no unambiguous target, and
        // `position` has to stay contiguous across what remains. The list
        // written back is the current one minus the merge's contribution, so an
        // entry added while merged is kept.
        crate::metadata::replace(
            &mut db_tx,
            crate::metadata::Owner::Transaction,
            &survivor_str,
            &crate::metadata::subtract_merged(
                &survivor_metadata_now,
                &snapshot.metadata,
                &absorbed.metadata,
            ),
        )
        .await?;

        // Move the posting and source refs back to the absorbed transaction.
        // A missing row is checked here as well as in the event log, as a
        // backstop for any path that writes the projection without a
        // per-posting event.
        let moved = sqlx::query(
            "UPDATE postings SET transaction_id = ?, position = ? \
             WHERE id = ? AND transaction_id = ?",
        )
        .bind(&absorbed_str)
        .bind(posting_position)
        .bind(absorbed.posting_id.to_string())
        .bind(&survivor_str)
        .execute(&mut *db_tx)
        .await?;
        if moved.rows_affected() != 1 {
            return Err(BcError::NotUnmergeable {
                reason: format!(
                    "absorbed posting {} is no longer on the transaction",
                    absorbed.posting_id
                ),
            });
        }
        for ref_id in &absorbed.source_ref_ids {
            sqlx::query("UPDATE transaction_sources SET transaction_id = ? WHERE id = ?")
                .bind(&absorbed_str)
                .bind(ref_id.to_string())
                .execute(&mut *db_tx)
                .await?;
        }

        // Restore the survivor's pre-merge date and reconciliation, but only if the
        // field still holds the value the merge wrote — otherwise the user changed
        // it while merged and that edit must be preserved. The guarded `WHERE`
        // makes each restore a no-op when the current value has moved on.
        let merged_date = snapshot.date.min(absorbed.date);
        sqlx::query("UPDATE transactions SET date = ? WHERE id = ? AND date = ?")
            .bind(snapshot.date.to_string())
            .bind(&survivor_str)
            .bind(merged_date.to_string())
            .execute(&mut *db_tx)
            .await?;
        let written_reconciliation = merged_reconciliation(
            snapshot.reconciliation,
            absorbed.reconciliation,
            snapshot.flagged,
        );
        sqlx::query(
            "UPDATE transactions SET reconciliation = ? WHERE id = ? AND reconciliation = ?",
        )
        .bind(crate::db::to_db_str(snapshot.reconciliation)?)
        .bind(&survivor_str)
        .bind(crate::db::to_db_str(written_reconciliation)?)
        .execute(&mut *db_tx)
        .await?;

        crate::reversal::refresh_reversals(&mut db_tx, survivor_id).await?;
        db_tx.commit().await?;
        Ok(absorbed.id)
    }

    /// Suggests candidate transfer pairs among single-posting transactions.
    ///
    /// Loads every transaction with exactly one concrete posting and pairs them
    /// via `match_transfers`. Already-merged transactions (two or more
    /// postings) are naturally excluded. So are a reversal and its original,
    /// which cancel out.
    ///
    /// Money leaving a liability for an asset is proposed only when the ledger
    /// already holds a transfer in that direction between the same two
    /// accounts. Otherwise it is usually a card purchase that equals an
    /// unrelated deposit.
    ///
    /// # Returns
    ///
    /// Proposed transfer pairs for user confirmation.
    ///
    /// # Errors
    ///
    /// Returns [`BcError`] on a database or data-parse failure.
    #[inline]
    pub async fn suggest_transfers(&self) -> BcResult<Vec<TransferSuggestion>> {
        let rows: Vec<CandidateRow> = sqlx::query_as(
            "SELECT t.id, p.account_id, a.name AS account_name, a.account_type, t.description, p.amount, p.commodity, t.date \
             FROM transactions t \
             JOIN postings p ON p.transaction_id = t.id \
             JOIN accounts a ON a.id = p.account_id \
             WHERE t.id IN (SELECT transaction_id FROM postings GROUP BY transaction_id HAVING COUNT(*) = 1) \
               AND p.amount IS NOT NULL AND p.commodity IS NOT NULL \
               AND t.reverses IS NULL \
               AND NOT EXISTS (SELECT 1 FROM transactions r WHERE r.reverses = t.id) \
             ORDER BY t.date, t.id",
        )
        .fetch_all(&self.pool)
        .await?;

        let mut candidates = Vec::with_capacity(rows.len());
        for row in rows {
            let id = row
                .id
                .parse::<TransactionId>()
                .map_err(|e: bc_models::IdParseError| BcError::BadData(e.to_string()))?;
            let account = row
                .account_id
                .parse::<AccountId>()
                .map_err(|e: bc_models::IdParseError| BcError::BadData(e.to_string()))?;
            let value = row
                .amount
                .parse::<rust_decimal::Decimal>()
                .map_err(|e| BcError::BadData(e.to_string()))?;
            let date = row
                .date
                .parse::<Date>()
                .map_err(|e| BcError::BadData(e.to_string()))?;
            candidates.push(Candidate {
                id,
                account,
                account_name: row.account_name,
                account_type: crate::db::from_db_str(&row.account_type)?,
                amount: Amount::new(value, bc_models::CommodityCode::new(row.commodity)),
                date,
                narration: row.description,
            });
        }
        let known_draws = self.known_draws().await?;
        Ok(match_transfers(&candidates, &known_draws))
    }

    /// Returns the `(liability, asset)` account pairs that a two-posting
    /// transaction already moves money between, in that direction.
    ///
    /// A reversal does not count: reversing a card payment moves money from the
    /// card to the bank.
    async fn known_draws(&self) -> BcResult<HashSet<(AccountId, AccountId)>> {
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT DISTINCT d.account_id, c.account_id \
             FROM transactions t \
             JOIN postings d ON d.transaction_id = t.id \
             JOIN postings c ON c.transaction_id = t.id AND c.id <> d.id \
             JOIN accounts da ON da.id = d.account_id \
             JOIN accounts ca ON ca.id = c.account_id \
             WHERE t.reverses IS NULL \
               AND da.account_type = ? AND ca.account_type = ? \
               AND (d.amount IS NULL OR d.amount LIKE '-%') \
               AND (c.amount IS NULL OR c.amount NOT LIKE '-%') \
               AND (SELECT COUNT(*) FROM postings p WHERE p.transaction_id = t.id) = 2",
        )
        .bind(crate::db::to_db_str(AccountType::Liability)?)
        .bind(crate::db::to_db_str(AccountType::Asset)?)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|(liability, asset)| Ok((liability.parse()?, asset.parse()?)))
            .collect::<Result<_, bc_models::IdParseError>>()
            .map_err(|e| BcError::BadData(e.to_string()))
    }
}

/// A merge that no unmerge has reversed.
struct ActiveMerge {
    /// The transaction it absorbed.
    absorbed: crate::events::AbsorbedTransaction,
    /// The survivor before it.
    before: SurvivorSnapshot,
    /// The position of its event in the survivor's trail.
    index: usize,
}

/// Returns the merges into a transaction that still stand, oldest first.
///
/// Unmerges pair with merges last in, first out, so the last entry is the one
/// an unmerge reverses.
///
/// # Arguments
///
/// * `records` - The survivor's events, in order.
///
/// # Errors
///
/// Returns [`BcError`] if a merge event's payload fails to deserialise.
fn active_merges(records: &[crate::EventRecord]) -> BcResult<Vec<ActiveMerge>> {
    let mut merges = Vec::new();
    for (index, record) in records.iter().enumerate() {
        match record.kind.as_str() {
            "TransactionsMerged" => {
                let event: crate::Event = serde_json::from_str(&record.payload)?;
                if let crate::Event::TransactionsMerged {
                    absorbed,
                    survivor_date_before,
                    survivor_tags_before,
                    survivor_metadata_before,
                    survivor_reconciliation_before,
                    flagged,
                    ..
                } = event
                {
                    merges.push(ActiveMerge {
                        absorbed,
                        before: SurvivorSnapshot {
                            date: survivor_date_before,
                            tags: survivor_tags_before,
                            metadata: survivor_metadata_before,
                            reconciliation: survivor_reconciliation_before,
                            flagged,
                        },
                        index,
                    });
                }
            }
            "TransactionUnmerged" => {
                merges.pop();
            }
            _ => {}
        }
    }
    Ok(merges)
}

/// Returns the postings that standing merges moved onto `survivor`.
///
/// # Arguments
///
/// * `conn` - The connection to read through.
/// * `survivor` - The transaction to look up.
///
/// # Returns
///
/// The absorbed postings; empty for a transaction that no merge fused into.
///
/// # Errors
///
/// Returns [`BcError`] on database failure or an unreadable merge event.
pub(crate) async fn absorbed_postings(
    conn: &mut sqlx::SqliteConnection,
    survivor: &TransactionId,
) -> BcResult<HashSet<bc_models::PostingId>> {
    let records: Vec<crate::EventRecord> = sqlx::query_as(
        "SELECT id, kind, aggregate_id, payload, created_at FROM events \
         WHERE aggregate_id = ? AND kind IN ('TransactionsMerged', 'TransactionUnmerged') \
         ORDER BY seq",
    )
    .bind(survivor.to_string())
    .fetch_all(conn)
    .await?;
    Ok(active_merges(&records)?
        .into_iter()
        .map(|merge| merge.absorbed.posting_id)
        .collect())
}

/// Returns the kind of the first posting event naming `posting_id` after
/// `records[merge_index]`, or `None` if the posting is untouched since.
///
/// # Errors
///
/// Returns [`BcError`] if a posting event's payload fails to deserialise.
fn posting_edit_since(
    records: &[crate::EventRecord],
    merge_index: usize,
    posting_id: &bc_models::PostingId,
) -> BcResult<Option<&'static str>> {
    for record in records.iter().skip(merge_index.saturating_add(1)) {
        if !record.kind.starts_with("Posting") {
            continue;
        }
        let event: crate::Event = serde_json::from_str(&record.payload)?;
        let (crate::Event::PostingRecategorised {
            posting_id: named, ..
        }
        | crate::Event::PostingAmountChanged {
            posting_id: named, ..
        }
        | crate::Event::PostingMetadataChanged {
            posting_id: named, ..
        }
        | crate::Event::PostingTagsChanged {
            posting_id: named, ..
        }
        | crate::Event::PostingSpreadChanged {
            posting_id: named, ..
        }
        | crate::Event::PostingAnnotationChanged {
            posting_id: named, ..
        }
        | crate::Event::PostingRemoved {
            posting_id: named, ..
        }) = &event
        else {
            continue;
        };
        if named == posting_id {
            return Ok(Some(event.kind()));
        }
    }
    Ok(None)
}

/// Refuses a merge that a reversal's rebuild from its original cannot follow.
///
/// A reversal on either side would be fused into another transaction, and a
/// reversal of the absorbed transaction would lose the original merge deletes.
/// The survivor may have reversals: the merge rebuilds them.
///
/// # Arguments
///
/// * `db_tx` - The merge's open database transaction.
/// * `survivor_id` - The transaction that survives.
/// * `absorbed_id` - The transaction the merge deletes.
///
/// # Errors
///
/// Returns [`BcError::InvalidInput`] naming the offending transaction, and
/// [`BcError`] on a database failure.
async fn refuse_reversal_link(
    db_tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    survivor_id: &TransactionId,
    absorbed_id: &TransactionId,
) -> BcResult<()> {
    for id in [survivor_id, absorbed_id] {
        if crate::reversal::original_of(db_tx, id).await?.is_some() {
            return Err(BcError::InvalidInput(format!(
                "{id} is a reversal and cannot be merged"
            )));
        }
    }
    let reversals: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM transactions WHERE reverses = ?")
        .bind(absorbed_id.to_string())
        .fetch_one(&mut **db_tx)
        .await?;
    if reversals > 0 {
        return Err(BcError::InvalidInput(format!(
            "{absorbed_id} has a reversal and cannot be merged"
        )));
    }
    Ok(())
}

/// Validates that two transactions may be merged.
///
/// Each must have exactly one concrete posting, and the two postings must
/// share a commodity and be non-zero. The postings need not be equal and
/// opposite: a pair that does not net to zero still merges ("warn, don't
/// block"), and the imbalance comes back as a [`Warning::UnbalancedMerge`].
///
/// # Arguments
///
/// * `survivor` - The transaction that will survive the merge.
/// * `absorbed` - The transaction that will be fused into the survivor.
///
/// # Returns
///
/// `Ok(Some(warning))` if the pair may be merged but leaves a residual,
/// `Ok(None)` if the pair may be merged and is equal and opposite.
///
/// # Errors
///
/// Returns [`BcError::NotMergeable`] describing the first failed precondition.
fn check_mergeable(survivor: &Transaction, absorbed: &Transaction) -> BcResult<Option<Warning>> {
    let reject = |reason: &str| {
        Err(BcError::NotMergeable {
            reason: reason.to_owned(),
        })
    };

    let (Some(a), Some(b)) = (survivor.postings().first(), absorbed.postings().first()) else {
        return reject("both transactions must have a posting");
    };
    if survivor.postings().len() != 1 || absorbed.postings().len() != 1 {
        return reject("each transaction must have exactly one posting");
    }
    let (Some(amount_a), Some(amount_b)) = (a.amount(), b.amount()) else {
        return reject("both postings must have a concrete amount");
    };
    if amount_a.commodity() != amount_b.commodity() {
        return reject("postings must share a commodity");
    }
    if amount_a.value().is_zero() || amount_b.value().is_zero() {
        return reject("posting amount must be non-zero");
    }
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "financial negation: Decimal is bounded by the type"
    )]
    let opposite = amount_a.value() == -amount_b.value();
    if opposite {
        return Ok(None);
    }
    Ok(Some(Warning::UnbalancedMerge {
        residual: amount_a.add_unchecked(amount_b),
    }))
}

/// Returns the reconciliation state a merge writes to the survivor.
///
/// # Arguments
///
/// * `survivor` - The survivor's state before the merge.
/// * `absorbed` - The absorbed transaction's state.
/// * `flag` - Whether the merge was asked to flag its result.
///
/// # Returns
///
/// `Flagged` if `flag` is set, and the more settled of the two states if not.
fn merged_reconciliation(
    survivor: bc_models::Reconciliation,
    absorbed: bc_models::Reconciliation,
    flag: bool,
) -> bc_models::Reconciliation {
    if flag {
        bc_models::Reconciliation::Flagged
    } else if reconciliation_rank(absorbed) > reconciliation_rank(survivor) {
        absorbed
    } else {
        survivor
    }
}

/// Ranks reconciliation states so a merge can keep the most-settled one.
fn reconciliation_rank(state: bc_models::Reconciliation) -> u8 {
    match state {
        bc_models::Reconciliation::Flagged => 1,
        bc_models::Reconciliation::Reconciled => 2,
        // Covers `Unreconciled` and any unrecognized future variant (the enum
        // is `#[non_exhaustive]`): least-settled, so it never wins over a
        // known, more-settled state.
        bc_models::Reconciliation::Unreconciled | _ => 0,
    }
}

/// A proposed transfer pair: two opposite legs likely to be the same movement.
#[non_exhaustive]
#[derive(Debug, Clone, serde::Serialize)]
pub struct TransferSuggestion {
    /// The outgoing (debit) leg.
    pub debit: TransactionId,
    /// The incoming (credit) leg.
    pub credit: TransactionId,
    /// The transfer magnitude (absolute value, credit side).
    pub amount: Amount,
    /// The debit leg's value date.
    pub date_debit: Date,
    /// The credit leg's value date.
    pub date_credit: Date,
    /// Display name of the debit leg's account.
    pub debit_account: String,
    /// Display name of the credit leg's account.
    pub credit_account: String,
    /// The debit leg's bank narration (its transaction description).
    pub debit_narration: String,
    /// The credit leg's bank narration (its transaction description).
    pub credit_narration: String,
}

impl TransferSuggestion {
    /// Returns the debit (outgoing) leg's transaction ID.
    #[must_use = "returns a copy of the outgoing leg's transaction ID"]
    #[inline]
    pub fn debit(&self) -> TransactionId {
        self.debit.clone()
    }

    /// Returns the credit (incoming) leg's transaction ID.
    #[must_use = "returns a copy of the incoming leg's transaction ID"]
    #[inline]
    pub fn credit(&self) -> TransactionId {
        self.credit.clone()
    }
}

/// A [`Candidate`] as stored.
#[derive(sqlx::FromRow)]
struct CandidateRow {
    /// The transaction ID.
    id: String,
    /// The lone posting's account ID.
    account_id: String,
    /// The display name of that account.
    account_name: String,
    /// The type of that account.
    account_type: String,
    /// The transaction's description.
    description: String,
    /// The lone posting's signed decimal amount.
    amount: String,
    /// The lone posting's commodity code.
    commodity: String,
    /// The transaction's value date.
    date: String,
}

/// A single-posting transaction considered as a merge candidate.
#[derive(Debug, Clone)]
struct Candidate {
    /// The transaction ID.
    id: TransactionId,
    /// The account the lone posting debits or credits.
    account: AccountId,
    /// The display name of that account.
    account_name: String,
    /// The type of that account.
    account_type: AccountType,
    /// The lone posting's signed amount.
    amount: Amount,
    /// The transaction's value date.
    date: Date,
    /// The transaction's bank narration (its description column).
    narration: String,
}

/// The most days between the two legs of a suggested transfer.
const MAX_DAYS_APART: u32 = 7;

/// Pairs candidates that look like the two legs of one transfer.
///
/// Two candidates pair when they debit and credit **different** accounts; their
/// amounts are equal in magnitude, opposite in sign, and share a commodity; and
/// their dates are within [`MAX_DAYS_APART`] of each other, in either order. A
/// card often shows a payment before the bank does. A pair that debits a
/// liability and credits an asset must also be in `known_draws`.
///
/// Each candidate is paired at most once, and the pairs with the closest dates
/// are taken first. Ties go to the debit dated on or before its credit, and then
/// to the caller's order.
///
/// # Arguments
///
/// * `candidates` - Single-posting transactions to consider, in a stable order.
/// * `known_draws` - The `(liability, asset)` account pairs to allow.
///
/// # Returns
///
/// One [`TransferSuggestion`] per chosen pair, in the order of its earliest
/// candidate.
#[must_use = "returns the suggested transfer pairs; nothing is linked"]
fn match_transfers(
    candidates: &[Candidate],
    known_draws: &HashSet<(AccountId, AccountId)>,
) -> Vec<TransferSuggestion> {
    let mut possible = Vec::new();
    for (i, a) in candidates.iter().enumerate() {
        for (j, b) in candidates.iter().enumerate().skip(i.saturating_add(1)) {
            let (debit, credit) = if a.amount.value().is_sign_negative() {
                (a, b)
            } else {
                (b, a)
            };
            if let Some(days) = days_apart(debit, credit, known_draws) {
                possible.push((days.unsigned_abs(), days < 0_i32, i, j, debit, credit));
            }
        }
    }
    possible
        .sort_unstable_by_key(|&(distance, credit_first, i, j, ..)| (distance, credit_first, i, j));

    let mut paired = HashSet::new();
    let mut chosen = Vec::new();
    for (_, _, i, j, debit, credit) in possible {
        if paired.contains(&i) || paired.contains(&j) {
            continue;
        }
        paired.extend([i, j]);
        chosen.push((i, debit, credit));
    }
    chosen.sort_unstable_by_key(|&(i, ..)| i);
    chosen
        .into_iter()
        .map(|(_, debit, credit)| TransferSuggestion {
            debit: debit.id.clone(),
            credit: credit.id.clone(),
            amount: credit.amount.clone(),
            date_debit: debit.date,
            date_credit: credit.date,
            debit_account: debit.account_name.clone(),
            credit_account: credit.account_name.clone(),
            debit_narration: debit.narration.clone(),
            credit_narration: credit.narration.clone(),
        })
        .collect()
}

/// Returns the days from `debit` to `credit`, or `None` if the two cannot be one
/// transfer. Negative when the credit is dated first.
fn days_apart(
    debit: &Candidate,
    credit: &Candidate,
    known_draws: &HashSet<(AccountId, AccountId)>,
) -> Option<i32> {
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "financial negation: Decimal is bounded by the type"
    )]
    let opposite = debit.amount.value() == -credit.amount.value();
    // A charge and its refund in one account are opposite, but are no transfer.
    if !opposite
        || credit.amount.value().is_zero()
        || debit.account == credit.account
        || debit.amount.commodity() != credit.amount.commodity()
    {
        return None;
    }
    let days = debit.date.until((Unit::Day, credit.date)).ok()?.get_days();
    if days.unsigned_abs() > MAX_DAYS_APART {
        return None;
    }
    let is_draw =
        debit.account_type == AccountType::Liability && credit.account_type == AccountType::Asset;
    if is_draw && !known_draws.contains(&(debit.account.clone(), credit.account.clone())) {
        return None;
    }
    Some(days)
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_models::Amount;
    use bc_models::CommodityCode;
    use bc_models::Posting;
    use bc_models::PostingId;
    use bc_models::Reconciliation;
    use bc_models::Transaction;
    use bc_models::TransactionId;
    use jiff::Timestamp;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rust_decimal::Decimal;

    use super::*;

    fn tx(_account: &str, amount: i64, commodity: &str) -> Transaction {
        Transaction::builder()
            .id(TransactionId::new())
            .date(date(2025, 6, 27))
            .description("row")
            .postings(vec![
                Posting::builder()
                    .id(PostingId::new())
                    .account_id(bc_models::AccountId::new())
                    .amount(Amount::new(
                        Decimal::from(amount),
                        CommodityCode::new(commodity),
                    ))
                    .build(),
            ])
            .reconciliation(Reconciliation::Reconciled)
            .created_at(Timestamp::now())
            .build()
    }

    #[test]
    fn accepts_equal_opposite_same_commodity() {
        let warning = check_mergeable(&tx("a", -100, "AUD"), &tx("b", 100, "AUD"))
            .expect("should be mergeable");
        assert_eq!(
            warning, None,
            "an equal-and-opposite pair raises no warning"
        );
    }

    #[test]
    fn warns_on_same_sign() {
        let warning = check_mergeable(&tx("a", -100, "AUD"), &tx("b", -100, "AUD"))
            .expect("should still merge")
            .expect("should warn about the residual");
        assert_eq!(
            warning,
            Warning::UnbalancedMerge {
                residual: Amount::new(Decimal::from(-200_i32), CommodityCode::new("AUD")),
            }
        );
    }

    #[test]
    fn warns_on_unequal_magnitude() {
        let warning = check_mergeable(&tx("a", -100, "AUD"), &tx("b", 90, "AUD"))
            .expect("should still merge")
            .expect("should warn about the residual");
        assert_eq!(
            warning,
            Warning::UnbalancedMerge {
                residual: Amount::new(Decimal::from(-10_i32), CommodityCode::new("AUD")),
            }
        );
    }

    #[test]
    fn rejects_different_commodity() {
        assert!(matches!(
            check_mergeable(&tx("a", -100, "AUD"), &tx("b", 100, "USD")),
            Err(BcError::NotMergeable { .. })
        ));
    }

    #[test]
    fn rejects_zero_amount() {
        assert!(matches!(
            check_mergeable(&tx("a", 0, "AUD"), &tx("b", 0, "AUD")),
            Err(BcError::NotMergeable { .. })
        ));
    }

    #[test]
    fn rejects_zero_amount_on_absorbed_leg() {
        assert!(matches!(
            check_mergeable(&tx("a", -100, "AUD"), &tx("b", 0, "AUD")),
            Err(BcError::NotMergeable { .. })
        ));
    }

    #[test]
    fn rejects_zero_amount_on_survivor_leg() {
        assert!(matches!(
            check_mergeable(&tx("a", 0, "AUD"), &tx("b", 100, "AUD")),
            Err(BcError::NotMergeable { .. })
        ));
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod db_tests {
    use bc_models::AccountId;
    use bc_models::AccountType;
    use bc_models::Amount;
    use bc_models::CommodityCode;
    use bc_models::MetaEntry;
    use bc_models::MetaKey;
    use bc_models::MetaValue;
    use bc_models::Metadata;
    use bc_models::Posting;
    use bc_models::PostingId;
    use bc_models::Reconciliation;
    use bc_models::SourceRef;
    use bc_models::SourceRefId;
    use bc_models::TagId;
    use bc_models::Transaction;
    use bc_models::TransactionId;
    use jiff::Timestamp;
    use jiff::civil::Date;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rust_decimal::Decimal;
    use sqlx::SqlitePool;

    use super::*;
    use crate::RawPosting;
    use crate::RawTransaction;

    async fn account(pool: &SqlitePool, name: &str) -> AccountId {
        account_of(pool, name, AccountType::Asset).await
    }

    async fn account_of(pool: &SqlitePool, name: &str, account_type: AccountType) -> AccountId {
        crate::AccountService::new(pool.clone())
            .create()
            .name(name)
            .account_type(account_type)
            .call()
            .await
            .expect("create account")
    }

    /// Creates a single-posting transaction on `acct` for `amount`, with a
    /// source ref scoped to `acct`, and returns its ID.
    async fn leg(pool: &SqlitePool, acct: &AccountId, amount: i64, when: Date) -> TransactionId {
        leg_with(
            pool,
            acct,
            amount,
            when,
            Reconciliation::Reconciled,
            vec![],
            Metadata::default(),
        )
        .await
    }

    /// Builds a metadata key, for tests that know their literal is valid.
    fn meta_key(name: &str) -> MetaKey {
        MetaKey::new(name).expect("key should be valid")
    }

    /// Reads one transaction's metadata as `(key, value_text)` in display
    /// order, so a test can assert on repeats and ordering together.
    async fn survivor_metadata(pool: &SqlitePool, id: &TransactionId) -> Vec<(String, String)> {
        sqlx::query_as(
            "SELECT key, value_text FROM transaction_metadata \
             WHERE transaction_id = ? ORDER BY position",
        )
        .bind(id.to_string())
        .fetch_all(pool)
        .await
        .expect("read metadata")
    }

    /// Like [`leg`], but lets the caller control the reconciliation state,
    /// tags, and metadata attached to the transaction at creation time.
    async fn leg_with(
        pool: &SqlitePool,
        acct: &AccountId,
        amount: i64,
        when: Date,
        reconciliation: Reconciliation,
        tag_ids: Vec<TagId>,
        metadata: Metadata,
    ) -> TransactionId {
        let money = Amount::new(Decimal::from(amount), CommodityCode::new("AUD"));
        let tx_id = TransactionId::new();
        let posting_id = PostingId::new();
        let tx = Transaction::builder()
            .id(tx_id.clone())
            .date(when)
            .description("TRANSFER")
            .postings(vec![
                Posting::builder()
                    .id(posting_id.clone())
                    .account_id(acct.clone())
                    .amount(money.clone())
                    .build(),
            ])
            .reconciliation(reconciliation)
            .tag_ids(tag_ids)
            .metadata(metadata)
            .created_at(Timestamp::now())
            .build();
        crate::TransactionService::new(pool.clone())
            .create(tx)
            .await
            .expect("create leg");
        let source = SourceRef::builder()
            .id(SourceRefId::new())
            .transaction_id(tx_id.clone())
            .posting_id(Some(posting_id))
            .account_id(acct.clone())
            .date(when)
            .narration("TRANSFER")
            .amount(Some(money))
            .occurrence(0)
            .owns_posting(false)
            .created_at(Timestamp::now())
            .build();
        crate::SourceService::new(pool.clone())
            .attach(&source)
            .await
            .expect("attach source");
        tx_id
    }

    async fn posting_count(pool: &SqlitePool, tx: &TransactionId) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM postings WHERE transaction_id = ?")
            .bind(tx.to_string())
            .fetch_one(pool)
            .await
            .expect("count postings")
    }

    async fn tx_exists(pool: &SqlitePool, tx: &TransactionId) -> bool {
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM transactions WHERE id = ?")
            .bind(tx.to_string())
            .fetch_one(pool)
            .await
            .expect("count tx");
        n == 1
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn merge_fuses_legs_and_preserves_refs(pool: SqlitePool) {
        let savings = account(&pool, "Savings").await;
        let mortgage = account(&pool, "Mortgage").await;
        let debit = leg(&pool, &savings, -100, date(2025, 6, 26)).await;
        let credit = leg(&pool, &mortgage, 100, date(2025, 6, 27)).await;

        let svc = Service::new(pool.clone());
        svc.merge(&debit, &credit, false).await.expect("merge");

        // Survivor now holds both postings; absorbed is gone.
        assert_eq!(posting_count(&pool, &debit).await, 2);
        assert!(!tx_exists(&pool, &credit).await, "absorbed tx deleted");

        // Both source refs now hang off the survivor.
        let refs = crate::SourceService::new(pool.clone())
            .list_for_transaction(&debit)
            .await
            .expect("list refs");
        assert_eq!(refs.len(), 2);

        // Survivor date is the earliest (the debit date).
        let survivor_date: String =
            sqlx::query_scalar("SELECT date FROM transactions WHERE id = ?")
                .bind(debit.to_string())
                .fetch_one(&pool)
                .await
                .expect("date");
        assert_eq!(survivor_date, "2025-06-26");

        // A TransactionsMerged event was recorded against the survivor.
        let store = crate::SqliteEventStore::new(pool.clone());
        let events = store.replay_for(&debit.to_string()).await.expect("replay");
        assert!(events.iter().any(|e| e.kind == "TransactionsMerged"));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn merge_unequal_pair_persists_with_warning(pool: SqlitePool) {
        let savings = account(&pool, "Savings").await;
        let mortgage = account(&pool, "Mortgage").await;
        let a = leg(&pool, &savings, -100, date(2025, 6, 26)).await;
        let b = leg(&pool, &mortgage, 90, date(2025, 6, 27)).await;
        let svc = Service::new(pool.clone());

        let warned = svc
            .merge(&a, &b, false)
            .await
            .expect("unequal pair still merges");
        assert_eq!(
            warned.warnings,
            vec![Warning::UnbalancedMerge {
                residual: Amount::new(Decimal::from(-10_i32), CommodityCode::new("AUD")),
            }]
        );

        // The merge itself still went ahead: survivor holds both postings,
        // absorbed is gone.
        assert_eq!(posting_count(&pool, &a).await, 2);
        assert!(!tx_exists(&pool, &b).await, "absorbed tx deleted");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_merge_warns_only_when_it_moves_the_survivors_date(pool: SqlitePool) {
        let savings = account(&pool, "Savings").await;
        let mortgage = account(&pool, "Mortgage").await;
        let (early, late) = (date(2025, 6, 26), date(2025, 6, 27));
        let svc = Service::new(pool.clone());
        let txs = crate::TransactionService::new(pool.clone());

        for ((debit, credit), survivor_date, absorbed_date, expected) in [
            ((-100, 100), early, late, vec![]),
            ((-200, 200), early, early, vec![]),
            (
                (-300, 300),
                late,
                early,
                vec![Warning::MergeMovedDate {
                    from: late,
                    to: early,
                }],
            ),
        ] {
            let survivor = leg(&pool, &savings, debit, survivor_date).await;
            let absorbed = leg(&pool, &mortgage, credit, absorbed_date).await;
            let warned = svc.merge(&survivor, &absorbed, false).await.expect("merge");
            assert_eq!(warned.warnings, expected);
            let stored = txs.find_by_id(&survivor).await.expect("find survivor");
            assert_eq!(stored.date(), early);
        }
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_merge_that_moves_a_leg_before_its_account_opened_warns(pool: SqlitePool) {
        let savings = account(&pool, "Savings").await;
        let mortgage = account(&pool, "Mortgage").await;
        let (early, late) = (date(2025, 6, 26), date(2025, 6, 27));
        crate::AccountService::new(pool.clone())
            .set_opened_on(&savings, Some(late))
            .await
            .expect("set opened_on");
        let survivor = leg(&pool, &savings, -100, late).await;
        let absorbed = leg(&pool, &mortgage, 100, early).await;

        let warned = Service::new(pool)
            .merge(&survivor, &absorbed, false)
            .await
            .expect("merge");

        assert_eq!(
            warned.warnings,
            vec![
                Warning::MergeMovedDate {
                    from: late,
                    to: early,
                },
                Warning::PostingBeforeAccountOpened {
                    account_id: savings,
                    account_path: "Savings".to_owned(),
                    date: early,
                    opened_on: late,
                },
            ]
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_flagged_merge_flags_the_survivor_until_unmerged(pool: SqlitePool) {
        let savings = account(&pool, "Savings").await;
        let mortgage = account(&pool, "Mortgage").await;
        let svc = Service::new(pool.clone());
        let txs = crate::TransactionService::new(pool.clone());

        for ((debit, credit), before) in [
            ((-100, 100), Reconciliation::Unreconciled),
            ((-200, 200), Reconciliation::Reconciled),
        ] {
            let mut ids = Vec::new();
            for (acct, amount) in [(&savings, debit), (&mortgage, credit)] {
                ids.push(
                    leg_with(
                        &pool,
                        acct,
                        amount,
                        date(2025, 6, 26),
                        before,
                        vec![],
                        Metadata::default(),
                    )
                    .await,
                );
            }
            let [survivor, absorbed] = ids.as_slice() else {
                panic!("two legs");
            };

            svc.merge(survivor, absorbed, true).await.expect("merge");
            let merged = txs.find_by_id(survivor).await.expect("find survivor");
            assert_eq!(merged.reconciliation(), Reconciliation::Flagged);

            svc.unmerge(survivor).await.expect("unmerge");
            for id in [survivor, absorbed] {
                let restored = txs.find_by_id(id).await.expect("find restored");
                assert_eq!(restored.reconciliation(), before);
            }
        }
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn unmerge_restores_unequal_merge_exactly(pool: SqlitePool) {
        let savings = account(&pool, "Savings").await;
        let mortgage = account(&pool, "Mortgage").await;
        let a = leg(&pool, &savings, -100, date(2025, 6, 26)).await;
        let b = leg(&pool, &mortgage, 90, date(2025, 6, 27)).await;
        let svc = Service::new(pool.clone());

        svc.merge(&a, &b, false)
            .await
            .expect("unequal pair still merges");
        let restored = svc.unmerge(&a).await.expect("unmerge");
        assert_eq!(restored, b, "the original absorbed id is restored");

        // Both transactions are back to a single posting each.
        assert_eq!(posting_count(&pool, &a).await, 1);
        assert_eq!(posting_count(&pool, &b).await, 1);
        assert!(tx_exists(&pool, &b).await, "absorbed tx recreated");

        // Each posting is restored to its exact pre-merge account and amount.
        let txs = crate::TransactionService::new(pool.clone());
        let restored_a = txs.find_by_id(&a).await.expect("find survivor");
        let survivor_posting = restored_a.postings().first().expect("survivor posting");
        assert_eq!(survivor_posting.account_id(), &savings);
        assert_eq!(
            survivor_posting.amount(),
            Some(&Amount::new(
                Decimal::from(-100_i32),
                CommodityCode::new("AUD")
            ))
        );

        let restored_b = txs.find_by_id(&b).await.expect("find absorbed");
        let absorbed_posting = restored_b.postings().first().expect("absorbed posting");
        assert_eq!(absorbed_posting.account_id(), &mortgage);
        assert_eq!(
            absorbed_posting.amount(),
            Some(&Amount::new(
                Decimal::from(90_i32),
                CommodityCode::new("AUD")
            ))
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn reimport_after_merge_is_noop(pool: SqlitePool) {
        let savings = account(&pool, "Savings").await;
        let mortgage = account(&pool, "Mortgage").await;
        let debit = leg(&pool, &savings, -100, date(2025, 6, 26)).await;
        let credit = leg(&pool, &mortgage, 100, date(2025, 6, 27)).await;
        Service::new(pool.clone())
            .merge(&debit, &credit, false)
            .await
            .expect("merge");

        // Re-importing the Mortgage statement row finds its (moved) source ref and skips.
        let txs = crate::TransactionService::new(pool.clone());
        let srcs = crate::SourceService::new(pool.clone());
        let accts = crate::AccountService::new(pool.clone());
        let batches = crate::ImportBatchService::new(pool.clone());
        let commodities = crate::CommodityService::new(pool.clone());
        commodities
            .seed_defaults()
            .await
            .expect("seed the default commodities");
        let raw = RawTransaction::builder()
            .date(date(2025, 6, 27))
            .description("TRANSFER")
            .postings(vec![
                RawPosting::builder()
                    .account("Mortgage")
                    .maybe_amount(Some(Amount::new(
                        Decimal::from(100_i64),
                        CommodityCode::new("AUD"),
                    )))
                    .build(),
            ])
            .build();
        let tags = crate::TagService::new(pool.clone());
        let outcome = crate::execute_import(
            &txs,
            &srcs,
            &accts,
            &commodities,
            &tags,
            &batches,
            None,
            "test",
            &[],
            &[raw],
            false,
        )
        .await
        .expect("reimport");
        // Without these two, the assertion below would pass just as well if the
        // account path had failed to resolve and the leg had been silently
        // skipped — proving nothing about the moved reference.
        assert!(
            outcome.unresolved_accounts.is_empty(),
            "the Mortgage path must resolve, or the dedup claim is vacuous"
        );
        assert_eq!(outcome.skipped_postings, 0, "the leg reached the matcher");
        assert_eq!(
            outcome.new_transactions, 0,
            "the moved ref still dedups the mortgage leg"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn merge_keeps_most_settled_reconciliation(pool: SqlitePool) {
        let savings = account(&pool, "Savings").await;
        let mortgage = account(&pool, "Mortgage").await;
        let debit = leg_with(
            &pool,
            &savings,
            -100,
            date(2025, 6, 26),
            Reconciliation::Unreconciled,
            vec![],
            Metadata::default(),
        )
        .await;
        let credit = leg_with(
            &pool,
            &mortgage,
            100,
            date(2025, 6, 27),
            Reconciliation::Reconciled,
            vec![],
            Metadata::default(),
        )
        .await;

        Service::new(pool.clone())
            .merge(&debit, &credit, false)
            .await
            .expect("merge");

        let survivor_reconciliation: String =
            sqlx::query_scalar("SELECT reconciliation FROM transactions WHERE id = ?")
                .bind(debit.to_string())
                .fetch_one(&pool)
                .await
                .expect("reconciliation");
        assert_eq!(
            survivor_reconciliation, "reconciled",
            "survivor keeps the most-settled reconciliation state"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn unmerge_restores_survivor_reconciliation(pool: SqlitePool) {
        let savings = account(&pool, "Savings").await;
        let mortgage = account(&pool, "Mortgage").await;
        let debit = leg_with(
            &pool,
            &savings,
            -100,
            date(2025, 6, 26),
            Reconciliation::Unreconciled,
            vec![],
            Metadata::default(),
        )
        .await;
        let credit = leg_with(
            &pool,
            &mortgage,
            100,
            date(2025, 6, 27),
            Reconciliation::Reconciled,
            vec![],
            Metadata::default(),
        )
        .await;

        let svc = Service::new(pool.clone());
        svc.merge(&debit, &credit, false).await.expect("merge");

        let merged_reconciliation: String =
            sqlx::query_scalar("SELECT reconciliation FROM transactions WHERE id = ?")
                .bind(debit.to_string())
                .fetch_one(&pool)
                .await
                .expect("reconciliation after merge");
        assert_eq!(
            merged_reconciliation, "reconciled",
            "merge keeps the most-settled reconciliation state"
        );

        svc.unmerge(&debit).await.expect("unmerge");

        let restored_reconciliation: String =
            sqlx::query_scalar("SELECT reconciliation FROM transactions WHERE id = ?")
                .bind(debit.to_string())
                .fetch_one(&pool)
                .await
                .expect("reconciliation after unmerge");
        assert_eq!(
            restored_reconciliation, "unreconciled",
            "unmerge restores the survivor's exact pre-merge reconciliation state"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn merge_unions_tags_and_dates_without_pk_collision(pool: SqlitePool) {
        let savings = account(&pool, "Savings").await;
        let mortgage = account(&pool, "Mortgage").await;

        let tag_svc = crate::TagService::new(pool.clone());
        let shared_tag = tag_svc
            .create_path(&"shared".parse().expect("valid tag path"))
            .await
            .expect("create shared tag");
        let debit_only_tag = tag_svc
            .create_path(&"debit-only".parse().expect("valid tag path"))
            .await
            .expect("create debit-only tag");
        let credit_only_tag = tag_svc
            .create_path(&"credit-only".parse().expect("valid tag path"))
            .await
            .expect("create credit-only tag");

        // Both legs carry an entry under the SAME key with DIFFERENT values.
        // Metadata permits repeats, so the union keeps both rather than
        // reconciling them: a key on both legs is simply two entries.
        let debit = leg_with(
            &pool,
            &savings,
            -100,
            date(2025, 6, 26),
            Reconciliation::Reconciled,
            vec![shared_tag.clone(), debit_only_tag.clone()],
            Metadata::new(vec![MetaEntry::new(
                meta_key("value_date"),
                MetaValue::Date(date(2025, 6, 20)),
            )]),
        )
        .await;
        let credit = leg_with(
            &pool,
            &mortgage,
            100,
            date(2025, 6, 27),
            Reconciliation::Reconciled,
            vec![shared_tag.clone(), credit_only_tag.clone()],
            Metadata::new(vec![MetaEntry::new(
                meta_key("value_date"),
                MetaValue::Date(date(2025, 6, 21)),
            )]),
        )
        .await;

        Service::new(pool.clone())
            .merge(&debit, &credit, false)
            .await
            .expect("merge should succeed despite the shared value_date label");

        let mut survivor_tags: Vec<String> =
            sqlx::query_scalar("SELECT tag_id FROM transaction_tags WHERE transaction_id = ?")
                .bind(debit.to_string())
                .fetch_all(&pool)
                .await
                .expect("survivor tags");
        survivor_tags.sort();
        let mut expected_tags = vec![
            shared_tag.to_string(),
            debit_only_tag.to_string(),
            credit_only_tag.to_string(),
        ];
        expected_tags.sort();
        assert_eq!(
            survivor_tags, expected_tags,
            "survivor ends with the unioned tags, shared tag not duplicated"
        );

        assert_eq!(
            survivor_metadata(&pool, &debit).await,
            vec![
                ("value_date".to_owned(), "2025-06-20".to_owned()),
                ("value_date".to_owned(), "2025-06-21".to_owned()),
            ],
            "both legs' entries survive the union, in survivor-then-absorbed order"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn merge_then_unmerge_restores_state(pool: SqlitePool) {
        let savings = account(&pool, "Savings").await;
        let mortgage = account(&pool, "Mortgage").await;
        let debit = leg(&pool, &savings, -100, date(2025, 6, 26)).await;
        let credit = leg(&pool, &mortgage, 100, date(2025, 6, 27)).await;

        let svc = Service::new(pool.clone());
        svc.merge(&debit, &credit, false).await.expect("merge");
        let restored = svc.unmerge(&debit).await.expect("unmerge");
        assert_eq!(restored, credit, "the original absorbed id is restored");

        // Both transactions are back to a single posting each.
        assert_eq!(posting_count(&pool, &debit).await, 1);
        assert_eq!(posting_count(&pool, &credit).await, 1);
        assert!(tx_exists(&pool, &credit).await, "absorbed tx recreated");

        // The survivor's date is restored to its pre-merge value.
        let survivor_date: String =
            sqlx::query_scalar("SELECT date FROM transactions WHERE id = ?")
                .bind(debit.to_string())
                .fetch_one(&pool)
                .await
                .expect("date");
        assert_eq!(survivor_date, "2025-06-26");

        // Each transaction owns exactly its own source ref again.
        let srcs = crate::SourceService::new(pool.clone());
        assert_eq!(srcs.list_for_transaction(&debit).await.expect("d").len(), 1);
        assert_eq!(
            srcs.list_for_transaction(&credit).await.expect("c").len(),
            1
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn unmerge_restores_exact_pre_merge_tags_and_metadata(pool: SqlitePool) {
        let savings = account(&pool, "Savings").await;
        let mortgage = account(&pool, "Mortgage").await;

        let tag_svc = crate::TagService::new(pool.clone());
        let shared_tag = tag_svc
            .create_path(&"shared".parse().expect("valid tag path"))
            .await
            .expect("create shared tag");
        let debit_only_tag = tag_svc
            .create_path(&"debit-only".parse().expect("valid tag path"))
            .await
            .expect("create debit-only tag");
        let credit_only_tag = tag_svc
            .create_path(&"credit-only".parse().expect("valid tag path"))
            .await
            .expect("create credit-only tag");

        // Each leg carries a distinct tag, a shared tag, and an extra date
        // under the SAME label but a DIFFERENT value, so the round-trip can
        // distinguish "restored correctly" from "coincidentally overlapped".
        let debit = leg_with(
            &pool,
            &savings,
            -100,
            date(2025, 6, 26),
            Reconciliation::Reconciled,
            vec![shared_tag.clone(), debit_only_tag.clone()],
            Metadata::new(vec![MetaEntry::new(
                meta_key("value_date"),
                MetaValue::Date(date(2025, 6, 20)),
            )]),
        )
        .await;
        let credit = leg_with(
            &pool,
            &mortgage,
            100,
            date(2025, 6, 27),
            Reconciliation::Reconciled,
            vec![shared_tag.clone(), credit_only_tag.clone()],
            Metadata::new(vec![MetaEntry::new(
                meta_key("value_date"),
                MetaValue::Date(date(2025, 6, 21)),
            )]),
        )
        .await;

        let svc = Service::new(pool.clone());
        svc.merge(&debit, &credit, false).await.expect("merge");
        let restored = svc.unmerge(&debit).await.expect("unmerge");
        assert_eq!(restored, credit, "the original absorbed id is restored");

        let mut survivor_tags: Vec<String> =
            sqlx::query_scalar("SELECT tag_id FROM transaction_tags WHERE transaction_id = ?")
                .bind(debit.to_string())
                .fetch_all(&pool)
                .await
                .expect("survivor tags");
        survivor_tags.sort();
        let mut expected_survivor_tags = vec![shared_tag.to_string(), debit_only_tag.to_string()];
        expected_survivor_tags.sort();
        assert_eq!(
            survivor_tags, expected_survivor_tags,
            "survivor's tags are restored to exactly its pre-merge set"
        );

        assert_eq!(
            survivor_metadata(&pool, &debit).await,
            vec![("value_date".to_owned(), "2025-06-20".to_owned())],
            "survivor's metadata is restored to exactly its pre-merge list, \
             not the absorbed's overlapping-key value"
        );

        let mut absorbed_tags: Vec<String> =
            sqlx::query_scalar("SELECT tag_id FROM transaction_tags WHERE transaction_id = ?")
                .bind(credit.to_string())
                .fetch_all(&pool)
                .await
                .expect("absorbed tags");
        absorbed_tags.sort();
        let mut expected_absorbed_tags = vec![shared_tag.to_string(), credit_only_tag.to_string()];
        expected_absorbed_tags.sort();
        assert_eq!(
            absorbed_tags, expected_absorbed_tags,
            "absorbed's tags are restored to exactly its pre-merge set"
        );

        assert_eq!(
            survivor_metadata(&pool, &credit).await,
            vec![("value_date".to_owned(), "2025-06-21".to_owned())],
            "absorbed's metadata is restored to exactly its pre-merge list"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn unmerge_preserves_edits_made_while_merged(pool: SqlitePool) {
        let savings = account(&pool, "Savings").await;
        let mortgage = account(&pool, "Mortgage").await;

        let tag_svc = crate::TagService::new(pool.clone());
        let debit_tag = tag_svc
            .create_path(&"debit-only".parse().expect("valid tag path"))
            .await
            .expect("create debit tag");
        let credit_tag = tag_svc
            .create_path(&"credit-only".parse().expect("valid tag path"))
            .await
            .expect("create credit tag");
        let reviewed_tag = tag_svc
            .create_path(&"reviewed".parse().expect("valid tag path"))
            .await
            .expect("create reviewed tag");

        let debit = leg_with(
            &pool,
            &savings,
            -100,
            date(2025, 6, 26),
            Reconciliation::Unreconciled,
            vec![debit_tag.clone()],
            Metadata::default(),
        )
        .await;
        let credit = leg_with(
            &pool,
            &mortgage,
            100,
            date(2025, 6, 27),
            Reconciliation::Unreconciled,
            vec![credit_tag.clone()],
            Metadata::default(),
        )
        .await;

        let svc = Service::new(pool.clone());
        svc.merge(&debit, &credit, false).await.expect("merge");

        // Simulate the user editing the survivor while it is merged: add a new tag
        // and re-date it (the merge had set the date to the 6-26 debit date).
        sqlx::query("INSERT INTO transaction_tags (transaction_id, tag_id) VALUES (?, ?)")
            .bind(debit.to_string())
            .bind(reviewed_tag.to_string())
            .execute(&pool)
            .await
            .expect("add intervening tag");
        sqlx::query("UPDATE transactions SET date = ? WHERE id = ?")
            .bind("2025-07-01")
            .bind(debit.to_string())
            .execute(&pool)
            .await
            .expect("re-date survivor");

        svc.unmerge(&debit).await.expect("unmerge");

        let mut survivor_tags: Vec<String> =
            sqlx::query_scalar("SELECT tag_id FROM transaction_tags WHERE transaction_id = ?")
                .bind(debit.to_string())
                .fetch_all(&pool)
                .await
                .expect("survivor tags");
        survivor_tags.sort();
        let mut expected = vec![debit_tag.to_string(), reviewed_tag.to_string()];
        expected.sort();
        assert_eq!(
            survivor_tags, expected,
            "unmerge removes the merge-added tag but keeps the survivor's own tag \
             and the tag added while merged"
        );

        let survivor_date: String =
            sqlx::query_scalar("SELECT date FROM transactions WHERE id = ?")
                .bind(debit.to_string())
                .fetch_one(&pool)
                .await
                .expect("survivor date");
        assert_eq!(
            survivor_date, "2025-07-01",
            "unmerge preserves a date the user changed while merged"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn unmerge_preserves_metadata_added_while_merged(pool: SqlitePool) {
        let savings = account(&pool, "Savings").await;
        let mortgage = account(&pool, "Mortgage").await;

        let debit = leg_with(
            &pool,
            &savings,
            -100,
            date(2025, 6, 26),
            Reconciliation::Unreconciled,
            vec![],
            Metadata::new(vec![MetaEntry::new(
                meta_key("value_date"),
                MetaValue::Date(date(2025, 6, 20)),
            )]),
        )
        .await;
        let credit = leg_with(
            &pool,
            &mortgage,
            100,
            date(2025, 6, 27),
            Reconciliation::Unreconciled,
            vec![],
            Metadata::new(vec![MetaEntry::new(
                meta_key("invoice"),
                MetaValue::Text("INV-001".to_owned()),
            )]),
        )
        .await;

        let svc = Service::new(pool.clone());
        svc.merge(&debit, &credit, false).await.expect("merge");

        // Simulate the user annotating the survivor while it is merged.
        sqlx::query("INSERT INTO metadata_keys (key, value_type, created_at) VALUES (?, ?, ?)")
            .bind("note")
            .bind("text")
            .bind("2025-06-28T00:00:00Z")
            .execute(&pool)
            .await
            .expect("register key");
        sqlx::query(
            "INSERT INTO transaction_metadata (transaction_id, key, position, value_text) \
             VALUES (?, ?, ?, ?)",
        )
        .bind(debit.to_string())
        .bind("note")
        .bind(2_i64)
        .bind("checked against the statement")
        .execute(&pool)
        .await
        .expect("add intervening metadata");

        svc.unmerge(&debit).await.expect("unmerge");

        assert_eq!(
            survivor_metadata(&pool, &debit).await,
            vec![
                ("value_date".to_owned(), "2025-06-20".to_owned()),
                (
                    "note".to_owned(),
                    "checked against the statement".to_owned()
                ),
            ],
            "unmerge drops the entry the merge added but keeps the survivor's own \
             entry and the one added while merged"
        );
        assert_eq!(
            survivor_metadata(&pool, &credit).await,
            vec![("invoice".to_owned(), "INV-001".to_owned())],
            "the absorbed transaction gets its own entry back"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn unmerge_without_history_errors(pool: SqlitePool) {
        let savings = account(&pool, "Savings").await;
        let lone = leg(&pool, &savings, -100, date(2025, 6, 26)).await;
        assert!(matches!(
            Service::new(pool.clone()).unmerge(&lone).await,
            Err(crate::BcError::NotMerged(_))
        ));
    }

    /// Rebuilds `tx` with `postings` in place of its own.
    fn with_postings(tx: &Transaction, postings: Vec<Posting>) -> Transaction {
        Transaction::builder()
            .id(tx.id().clone())
            .date(tx.date())
            .description(tx.description().to_owned())
            .metadata(tx.metadata().clone())
            .postings(postings)
            .tag_ids(tx.tag_ids().to_vec())
            .reconciliation(tx.reconciliation())
            .created_at(*tx.created_at())
            .build()
    }

    /// Merges a -100/+100 pair and returns the survivor, its own posting and
    /// the absorbed posting, as they stand after the merge.
    async fn merged_pair(pool: &SqlitePool) -> (Transaction, Posting, Posting) {
        let savings = account(pool, "Savings").await;
        let mortgage = account(pool, "Mortgage").await;
        let debit = leg(pool, &savings, -100, date(2025, 6, 26)).await;
        let credit = leg(pool, &mortgage, 100, date(2025, 6, 27)).await;
        Service::new(pool.clone())
            .merge(&debit, &credit, false)
            .await
            .expect("merge");
        let survivor = crate::TransactionService::new(pool.clone())
            .find_by_id(&debit)
            .await
            .expect("survivor");
        let own = survivor
            .postings()
            .iter()
            .find(|p| p.account_id() == &savings)
            .expect("survivor's own leg")
            .clone();
        let absorbed = survivor
            .postings()
            .iter()
            .find(|p| p.account_id() == &mortgage)
            .expect("absorbed leg")
            .clone();
        (survivor, own, absorbed)
    }

    /// Asserts `unmerge` refuses and leaves the survivor merged.
    async fn assert_unmerge_refused(pool: &SqlitePool, survivor: &TransactionId) {
        let result = Service::new(pool.clone()).unmerge(survivor).await;
        assert!(
            matches!(result, Err(crate::BcError::NotUnmergeable { .. })),
            "got: {result:?}"
        );
        let unmerged: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM events WHERE kind = 'TransactionUnmerged'")
                .fetch_one(pool)
                .await
                .expect("count unmerge events");
        assert_eq!(unmerged, 0, "a refused unmerge records no event");
        let transactions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM transactions")
            .fetch_one(pool)
            .await
            .expect("count transactions");
        assert_eq!(transactions, 1, "the absorbed transaction is not recreated");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn unmerge_refuses_after_the_absorbed_leg_is_removed(pool: SqlitePool) {
        let (survivor, own, _absorbed) = merged_pair(&pool).await;
        crate::TransactionService::new(pool.clone())
            .edit(with_postings(&survivor, vec![own]))
            .await
            .expect("edit");
        assert_unmerge_refused(&pool, survivor.id()).await;
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn unmerge_refuses_after_the_absorbed_leg_is_changed(pool: SqlitePool) {
        let (survivor, own, absorbed) = merged_pair(&pool).await;
        let changed = Posting::builder()
            .id(absorbed.id().clone())
            .account_id(absorbed.account_id().clone())
            .amount(Amount::new(
                Decimal::from(90_i64),
                CommodityCode::new("AUD"),
            ))
            .build();
        crate::TransactionService::new(pool.clone())
            .edit(with_postings(&survivor, vec![own, changed]))
            .await
            .expect("edit");
        assert_unmerge_refused(&pool, survivor.id()).await;
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn unmerge_refuses_after_the_absorbed_leg_is_retagged(pool: SqlitePool) {
        let (survivor, own, absorbed) = merged_pair(&pool).await;
        let tag = crate::TagService::new(pool.clone())
            .create_path(&"person:a".parse().expect("tag path"))
            .await
            .expect("tag");
        let retagged = Posting::builder()
            .id(absorbed.id().clone())
            .account_id(absorbed.account_id().clone())
            .maybe_amount(absorbed.amount().cloned())
            .tag_ids(vec![tag])
            .build();
        crate::TransactionService::new(pool.clone())
            .edit(with_postings(&survivor, vec![own, retagged]))
            .await
            .expect("edit");
        assert_unmerge_refused(&pool, survivor.id()).await;
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn unmerge_allows_an_edit_to_the_survivors_own_leg(pool: SqlitePool) {
        let (survivor, own, absorbed) = merged_pair(&pool).await;
        let changed = Posting::builder()
            .id(own.id().clone())
            .account_id(own.account_id().clone())
            .amount(Amount::new(
                Decimal::from(-90_i64),
                CommodityCode::new("AUD"),
            ))
            .build();
        crate::TransactionService::new(pool.clone())
            .edit(with_postings(&survivor, vec![changed, absorbed]))
            .await
            .expect("edit");
        Service::new(pool.clone())
            .unmerge(survivor.id())
            .await
            .expect("unmerge");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn suggest_finds_the_pair(pool: SqlitePool) {
        let savings = account(&pool, "Savings").await;
        let mortgage = account(&pool, "Mortgage").await;
        let debit = leg(&pool, &savings, -100, date(2025, 6, 26)).await;
        let credit = leg(&pool, &mortgage, 100, date(2025, 6, 27)).await;

        let suggestions = Service::new(pool.clone())
            .suggest_transfers()
            .await
            .expect("suggest");
        assert_eq!(suggestions.len(), 1);
        let s = suggestions.first().expect("one");
        assert_eq!(s.debit(), debit);
        assert_eq!(s.credit(), credit);
        assert_eq!(s.debit_account, "Savings");
        assert_eq!(s.credit_account, "Mortgage");
        assert_eq!(s.debit_narration, "TRANSFER");
        assert_eq!(s.credit_narration, "TRANSFER");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn suggests_liability_to_asset_once_the_ledger_holds_one(pool: SqlitePool) {
        let transfers = Service::new(pool.clone());
        let loan = account_of(&pool, "Loan", AccountType::Liability).await;
        let bank = account(&pool, "Bank").await;
        let first_out = leg(&pool, &loan, -500, date(2025, 3, 3)).await;
        let first_in = leg(&pool, &bank, 500, date(2025, 3, 4)).await;
        let next_out = leg(&pool, &loan, -700, date(2025, 6, 2)).await;
        let next_in = leg(&pool, &bank, 700, date(2025, 6, 3)).await;
        assert_eq!(suggested(&transfers).await, vec![]);

        transfers
            .merge(&first_out, &first_in, false)
            .await
            .expect("merge");

        assert_eq!(suggested(&transfers).await, vec![(next_out, next_in)]);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_reversed_card_payment_is_not_a_known_transfer(pool: SqlitePool) {
        let transfers = Service::new(pool.clone());
        let card = account_of(&pool, "Card", AccountType::Liability).await;
        let bank = account(&pool, "Bank").await;
        let paid = leg(&pool, &bank, -500, date(2025, 3, 3)).await;
        let received = leg(&pool, &card, 500, date(2025, 3, 3)).await;
        transfers
            .merge(&paid, &received, false)
            .await
            .expect("merge");
        crate::TransactionService::new(pool.clone())
            .reverse(&paid)
            .await
            .expect("reverse");

        leg(&pool, &card, -700, date(2025, 6, 2)).await;
        leg(&pool, &bank, 700, date(2025, 6, 3)).await;

        assert_eq!(suggested(&transfers).await, vec![]);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_reversed_leg_and_its_reversal_are_not_suggested(pool: SqlitePool) {
        let transfers = Service::new(pool.clone());
        let savings = account(&pool, "Savings").await;
        let bank = account(&pool, "Bank").await;
        let reversed = leg(&pool, &savings, -100, date(2025, 6, 2)).await;
        crate::TransactionService::new(pool.clone())
            .reverse(&reversed)
            .await
            .expect("reverse");
        leg(&pool, &bank, 100, date(2025, 6, 2)).await;
        leg(&pool, &bank, -100, date(2025, 6, 2)).await;

        assert_eq!(suggested(&transfers).await, vec![]);
    }

    /// The suggested pairs, as `(debit, credit)`.
    async fn suggested(transfers: &Service) -> Vec<(TransactionId, TransactionId)> {
        transfers
            .suggest_transfers()
            .await
            .expect("suggest")
            .iter()
            .map(|s| (s.debit(), s.credit()))
            .collect()
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod suggest_tests {
    use std::collections::HashSet;

    use bc_models::AccountType;
    use bc_models::Amount;
    use bc_models::CommodityCode;
    use bc_models::TransactionId;
    use jiff::civil::Date;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal::Decimal;

    use super::Candidate;
    use super::match_transfers;

    /// The matched pairs, as `(debit, credit)`.
    fn matched(candidates: &[Candidate]) -> Vec<(TransactionId, TransactionId)> {
        match_transfers(candidates, &HashSet::new())
            .iter()
            .map(|s| (s.debit(), s.credit()))
            .collect()
    }

    fn cand(amount: i64, when: (i16, i8, i8)) -> Candidate {
        // Each candidate lands in its own account so opposite-sign pairs are
        // treated as cross-account transfers unless a test shares an account.
        cand_in(amount, when, bc_models::AccountId::new())
    }

    fn cand_in(amount: i64, when: (i16, i8, i8), account: bc_models::AccountId) -> Candidate {
        Candidate {
            id: TransactionId::new(),
            account,
            account_name: "Account".to_owned(),
            account_type: AccountType::Asset,
            amount: Amount::new(Decimal::from(amount), CommodityCode::new("AUD")),
            date: date(when.0, when.1, when.2),
            narration: "TRANSFER".to_owned(),
        }
    }

    #[rstest]
    #[case::credit_eight_days_before(date(2025, 6, 7), false)]
    #[case::credit_seven_days_before(date(2025, 6, 8), true)]
    #[case::same_day(date(2025, 6, 15), true)]
    #[case::credit_seven_days_after(date(2025, 6, 22), true)]
    #[case::credit_eight_days_after(date(2025, 6, 23), false)]
    fn pairs_within_seven_days_either_way(#[case] credited: Date, #[case] pairs: bool) {
        let debit = cand(-100, (2025, 6, 15));
        let credit = Candidate {
            date: credited,
            ..cand(100, (2025, 6, 15))
        };
        let expected = if pairs {
            vec![(debit.id.clone(), credit.id.clone())]
        } else {
            vec![]
        };
        assert_eq!(matched(&[debit, credit]), expected);
    }

    #[test]
    fn prefers_the_closest_dates() {
        let unrelated = cand(-100, (2025, 6, 10));
        let debit = cand(-100, (2025, 6, 14));
        let credit = cand(100, (2025, 6, 15));
        let expected = vec![(debit.id.clone(), credit.id.clone())];
        assert_eq!(matched(&[unrelated, debit, credit]), expected);
    }

    #[test]
    fn skips_same_sign_or_unequal() {
        assert_eq!(
            matched(&[cand(-100, (2025, 6, 26)), cand(-100, (2025, 6, 27))]),
            vec![]
        );
        assert_eq!(
            matched(&[cand(-100, (2025, 6, 26)), cand(90, (2025, 6, 27))]),
            vec![]
        );
    }

    #[test]
    fn skips_opposite_legs_in_the_same_account() {
        // A charge and its refund within one account are equal-and-opposite but
        // are not a transfer between accounts.
        let account = bc_models::AccountId::new();
        let out = matched(&[
            cand_in(-100, (2025, 6, 26), account.clone()),
            cand_in(100, (2025, 6, 27), account),
        ]);
        assert_eq!(out, vec![]);
    }

    #[test]
    fn pairs_each_leg_at_most_once() {
        // Two identical debits and two identical credits, all in-window: greedy
        // one-to-one matching yields two suggestions, not the four an all-pairs
        // matcher would emit.
        let out = matched(&[
            cand(-100, (2025, 6, 26)),
            cand(-100, (2025, 6, 26)),
            cand(100, (2025, 6, 27)),
            cand(100, (2025, 6, 27)),
        ]);
        assert_eq!(out.len(), 2);
        let debits: HashSet<_> = out.iter().map(|(debit, _)| debit).collect();
        let credits: HashSet<_> = out.iter().map(|(_, credit)| credit).collect();
        assert_eq!(debits.len(), 2, "each debit used once");
        assert_eq!(credits.len(), 2, "each credit used once");
    }
}
