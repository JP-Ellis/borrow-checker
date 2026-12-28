//! Service for recording asset valuations and calculating depreciation.

use std::collections::BTreeMap;

use bc_models::AccountId;
use bc_models::Amount;
use bc_models::DepreciationId;
use bc_models::DepreciationPolicy;
use bc_models::PostingId;
use bc_models::Reconciliation;
use bc_models::TransactionId;
use bc_models::ValuationId;
use bc_models::ValuationSource;
use jiff::Timestamp;
use jiff::civil::Date;
use rust_decimal::Decimal;
use sqlx::SqlitePool;

use crate::BalanceEngine;
use crate::BcError;
use crate::BcResult;
use crate::Warned;
use crate::Warning;
use crate::account::require_asset;
use crate::account::stored_cost;
use crate::db::to_db_str;
use crate::events::Event;
use crate::events::insert_event;
use crate::metadata::account_path;

/// Service for recording asset valuations and calculating depreciation.
#[derive(Debug, Clone)]
pub struct Service {
    /// The SQLite connection pool.
    pool: SqlitePool,
}

/// Returns the inclusive number of days in the range `[from, to]`.
///
/// Both endpoints are counted, so the same date returns `1`. Returns `0`
/// when `to < from`.
///
/// # Arguments
///
/// * `from` - Start date (inclusive).
/// * `to` - End date (inclusive).
///
/// # Returns
///
/// Inclusive day count (`1` for same day), or `0` if `to < from`.
fn days_between(from: Date, to: Date) -> u32 {
    use jiff::Unit;
    let elapsed: i64 = match from.until((Unit::Day, to)) {
        Ok(s) => s.get_days().into(),
        Err(_) => return 0,
    };
    if elapsed < 0 {
        return 0;
    }
    // Both endpoints are inclusive: add 1 to the elapsed day difference.
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "elapsed + 1 is bounded; elapsed >= 0 checked above"
    )]
    #[expect(
        clippy::as_conversions,
        reason = "inclusive is min(elapsed+1, i64::from(u32::MAX)); fits u32"
    )]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "clamped to u32::MAX above; a loan term exceeding ~11.7 million years is not a practical concern"
    )]
    #[expect(
        clippy::cast_sign_loss,
        reason = "non-negative after the < 0 check above"
    )]
    {
        let inclusive = (elapsed + 1).min(i64::from(u32::MAX));
        inclusive as u32
    }
}

/// Subtracts the depreciation recorded for an asset from its cost.
///
/// # Arguments
///
/// * `conn` - An open connection, inside the caller's transaction.
/// * `account_id` - The asset account.
/// * `cost` - The account's acquisition cost.
///
/// # Returns
///
/// The book value in the cost's currency, and one
/// [`Warning::DepreciationInOtherCommodity`] per other currency that
/// depreciation is recorded in.
///
/// # Errors
///
/// Returns [`BcError::BadData`] if a stored amount does not parse or a sum
/// overflows, and [`BcError`] on database failure.
async fn less_depreciation(
    conn: &mut sqlx::SqliteConnection,
    account_id: &AccountId,
    cost: &Amount,
) -> BcResult<(Decimal, Vec<Warning>)> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT commodity, amount FROM asset_depreciations WHERE account_id = ?")
            .bind(account_id.to_string())
            .fetch_all(&mut *conn)
            .await?;
    let mut totals: BTreeMap<String, Decimal> = BTreeMap::new();
    for (commodity, raw) in rows {
        let amount = raw
            .parse::<Decimal>()
            .map_err(|e| BcError::BadData(format!("invalid depreciation amount '{raw}': {e}")))?;
        let total = totals.entry(commodity).or_default();
        *total = total
            .checked_add(amount)
            .ok_or_else(|| BcError::BadData("depreciation sum overflow".into()))?;
    }

    let cost_commodity = cost.commodity().as_str();
    let own = totals.remove(cost_commodity).unwrap_or_default();
    let book_value = cost
        .value()
        .checked_sub(own)
        .ok_or_else(|| BcError::BadData("book value underflow".into()))?;

    totals.retain(|_, total| !total.is_zero());
    if totals.is_empty() {
        return Ok((book_value, Vec::new()));
    }
    let account_path = account_path(conn, account_id)
        .await?
        .ok_or_else(|| BcError::NotFound(format!("account {account_id}")))?;
    let warnings = totals
        .into_iter()
        .map(|(commodity, total)| Warning::DepreciationInOtherCommodity {
            account_id: account_id.clone(),
            account_path: account_path.clone(),
            depreciated: Amount::new(total, commodity),
            cost_commodity: cost_commodity.to_owned(),
        })
        .collect();
    Ok((book_value, warnings))
}

impl Service {
    /// Creates a new [`Service`] with the given connection pool.
    #[must_use = "constructs an asset `Service` without touching the database"]
    #[inline]
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// Records a point-in-time market value for an asset account.
    ///
    /// Atomically:
    /// 1. Appends an [`Event::AssetValuationRecorded`] to the event log.
    /// 2. Inserts a row into `asset_valuations`.
    /// 3. When the gap between `market_value` and the account's posting balance
    ///    in `commodity` as of `recorded_at` is non-zero, inserts a
    ///    double-entry transaction dated `recorded_at`:
    ///    - `account_id` receives `+gap`
    ///    - `counterpart_id` receives `-gap`
    ///
    /// A valuation in a commodity the account has never held posts its full value.
    ///
    /// # Arguments
    ///
    /// * `account_id` - The account being valued.
    /// * `market_value` - Assessed market value (positive).
    /// * `commodity` - Commodity of the valuation (e.g. `"AUD"`).
    /// * `source` - Authority for this valuation.
    /// * `recorded_at` - Business date of the assessment.
    /// * `counterpart_id` - Account taking the opposite posting of the gap.
    ///
    /// # Returns
    ///
    /// The [`ValuationId`] of the newly created record, with a
    /// [`Warning::LaterValuationExists`] when the account already has a
    /// valuation in `commodity` dated after `recorded_at`, and one
    /// [`Warning::OtherCommodityHeld`] per other commodity the account holds
    /// as of `recorded_at`.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::NotFound`] when `account_id` does not exist,
    /// [`BcError::InvalidAccountType`] when it is not an asset account,
    /// [`BcError::BadData`] when `market_value` is not positive or
    /// `counterpart_id` equals `account_id`, and [`BcError`] on event append,
    /// serialisation, or database failure.
    #[expect(
        clippy::too_many_lines,
        reason = "record_valuation inherently spans event logging, projection insert, and double-entry transaction; refactoring into helpers would obscure the atomic operation"
    )]
    #[inline]
    pub async fn record_valuation(
        &self,
        account_id: &AccountId,
        market_value: Decimal,
        commodity: &str,
        source: ValuationSource,
        recorded_at: Date,
        counterpart_id: &AccountId,
    ) -> BcResult<Warned<ValuationId>> {
        let path = account_path(&mut *self.pool.acquire().await?, account_id)
            .await?
            .ok_or_else(|| BcError::NotFound(format!("account {account_id}")))?;
        require_asset(&self.pool, account_id, "record asset valuation").await?;

        if market_value <= Decimal::ZERO {
            return Err(BcError::BadData("market_value must be positive".into()));
        }
        if counterpart_id == account_id {
            return Err(BcError::BadData(
                "valuation counterpart must differ from the valued account".into(),
            ));
        }

        let held = BalanceEngine::new(self.pool.clone())
            .balance_as_of(account_id, commodity, recorded_at)
            .await?;
        let change = market_value
            .checked_sub(held.value())
            .ok_or_else(|| BcError::BadData("valuation gap overflows Decimal".into()))?;

        let later: Option<String> = sqlx::query_scalar(
            "SELECT MIN(recorded_at) FROM asset_valuations \
             WHERE account_id = ? AND commodity = ? AND recorded_at > ?",
        )
        .bind(account_id.to_string())
        .bind(commodity)
        .bind(recorded_at.to_string())
        .fetch_one(&self.pool)
        .await?;
        let mut warnings: Vec<Warning> = later
            .map(|raw| {
                raw.parse::<Date>()
                    .map_err(|e| BcError::BadData(format!("invalid recorded_at '{raw}': {e}")))
            })
            .transpose()?
            .map(|next| Warning::LaterValuationExists {
                account_id: account_id.clone(),
                account_path: path.clone(),
                later: next,
            })
            .into_iter()
            .collect();

        let others: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT commodity FROM postings \
             WHERE account_id = ? AND commodity IS NOT NULL AND commodity != ? \
             ORDER BY commodity",
        )
        .bind(account_id.to_string())
        .bind(commodity)
        .fetch_all(&self.pool)
        .await?;
        let engine = BalanceEngine::new(self.pool.clone());
        for other in others {
            let balance = engine
                .balance_as_of(account_id, &other, recorded_at)
                .await?;
            if !balance.value().is_zero() {
                warnings.push(Warning::OtherCommodityHeld {
                    account_id: account_id.clone(),
                    account_path: path.clone(),
                    commodity: other,
                });
            }
        }

        let id = ValuationId::new();
        let now = Timestamp::now();
        let source_str = to_db_str(source)?;

        let event = Event::AssetValuationRecorded {
            id: id.clone(),
            account_id: account_id.clone(),
            market_value,
            commodity: commodity.to_owned(),
            source,
            recorded_at,
        };

        let mut tx = self.pool.begin().await?;

        insert_event(&event, &mut tx).await?;

        sqlx::query(
            "INSERT INTO asset_valuations \
             (id, account_id, market_value, commodity, source, recorded_at, created_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(id.to_string())
        .bind(account_id.to_string())
        .bind(market_value.to_string())
        .bind(commodity)
        .bind(&source_str)
        .bind(recorded_at.to_string())
        .bind(now.to_string())
        .execute(&mut *tx)
        .await?;

        // Post the gap against the counterpart when it is nonzero.
        if !change.is_zero() {
            let tx_id = TransactionId::new();
            let reconciliation_str = to_db_str(Reconciliation::Reconciled)?;

            let event_tx = Event::TransactionCreated { id: tx_id.clone() };
            insert_event(&event_tx, &mut tx).await?;

            sqlx::query(
                "INSERT INTO transactions \
                     (id, date, description, reconciliation, created_at) \
                     VALUES (?, ?, ?, ?, ?)",
            )
            .bind(tx_id.to_string())
            .bind(recorded_at.to_string())
            .bind("Asset valuation recorded")
            .bind(&reconciliation_str)
            .bind(now.to_string())
            .execute(&mut *tx)
            .await?;

            // Asset posting: +change
            let asset_posting_id = PostingId::new();
            sqlx::query(
                "INSERT INTO postings \
                (id, transaction_id, account_id, amount, commodity, position) \
                VALUES (?, ?, ?, ?, ?, 0)",
            )
            .bind(asset_posting_id.to_string())
            .bind(tx_id.to_string())
            .bind(account_id.to_string())
            .bind(change.to_string())
            .bind(commodity)
            .execute(&mut *tx)
            .await?;

            // Counterpart posting: -change
            let counterpart_posting_id = PostingId::new();
            #[expect(
                clippy::arithmetic_side_effects,
                reason = "negating a well-bounded delta value; overflow is not possible in practice"
            )]
            let neg_change = -change;
            sqlx::query(
                "INSERT INTO postings \
                (id, transaction_id, account_id, amount, commodity, position) \
                VALUES (?, ?, ?, ?, ?, 1)",
            )
            .bind(counterpart_posting_id.to_string())
            .bind(tx_id.to_string())
            .bind(counterpart_id.to_string())
            .bind(neg_change.to_string())
            .bind(commodity)
            .execute(&mut *tx)
            .await?;
        }

        tx.commit().await?;
        tracing::info!(
            account_id = %account_id,
            valuation_id = %id,
            %market_value,
            %commodity,
            "asset valuation recorded"
        );
        Ok(Warned::new(id, warnings))
    }

    /// Returns the most recent valuation for `account_id` in whatever commodity
    /// it was recorded.
    ///
    /// Returns `None` if no valuations have been recorded.
    ///
    /// Rows are ordered by `recorded_at DESC` (business date), then `created_at DESC`
    /// (insertion order) to break ties.
    ///
    /// # Arguments
    ///
    /// * `account_id` - The account whose valuation is queried.
    ///
    /// # Errors
    ///
    /// Returns [`BcError`] on database or data parse failure.
    #[inline]
    pub async fn latest_valuation(&self, account_id: &AccountId) -> BcResult<Option<Amount>> {
        let row: Option<(String, String)> = sqlx::query_as(
            "SELECT market_value, commodity \
             FROM asset_valuations \
             WHERE account_id = ? \
             ORDER BY recorded_at DESC, created_at DESC \
             LIMIT 1",
        )
        .bind(account_id.to_string())
        .fetch_optional(&self.pool)
        .await?;

        row.map(|(raw, commodity)| {
            let value = raw
                .parse::<Decimal>()
                .map_err(|e| BcError::BadData(format!("invalid market_value '{raw}': {e}")))?;
            Ok(Amount::new(value, commodity))
        })
        .transpose()
    }

    /// Returns the book value for `account_id`, in the currency of its cost.
    ///
    /// `book_value = acquisition_cost - SUM(asset_depreciations.amount)`, over
    /// the depreciation recorded in the cost's currency.
    ///
    /// # Arguments
    ///
    /// * `account_id` - The account whose book value is queried.
    ///
    /// # Returns
    ///
    /// The book value, or `None` if the account has no `acquisition_cost`, with
    /// one [`Warning::DepreciationInOtherCommodity`] per other currency that
    /// depreciation is recorded in.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::NotFound`] when `account_id` does not exist, and
    /// [`BcError`] on database or data parse failure.
    #[inline]
    pub async fn book_value(&self, account_id: &AccountId) -> BcResult<Warned<Option<Amount>>> {
        // Use a read transaction for a consistent snapshot across the queries.
        let mut tx = self.pool.begin().await?;

        let row: Option<(Option<String>, Option<String>)> = sqlx::query_as(
            "SELECT acquisition_cost, acquisition_cost_commodity FROM accounts WHERE id = ?",
        )
        .bind(account_id.to_string())
        .fetch_optional(&mut *tx)
        .await?;
        let (value, commodity) = row.ok_or_else(|| BcError::NotFound(account_id.to_string()))?;
        let Some(cost) = stored_cost(value.as_deref(), commodity)? else {
            return Ok(Warned::clean(None));
        };
        let (book_value, warnings) = less_depreciation(&mut tx, account_id, &cost).await?;
        tx.commit().await?;
        Ok(Warned::new(
            Some(Amount::new(book_value, cost.commodity().as_str())),
            warnings,
        ))
    }

    /// Calculates and records depreciation for `account_id` up to `as_of`, in
    /// the currency of its cost.
    ///
    /// The depreciation period runs from the last recorded depreciation end date
    /// (or `acquisition_date` if none) up to `as_of` (inclusive). Depreciation
    /// recorded in another currency does not move that start.
    /// The computed depreciation amount is clamped to `[0, book_value]` before recording,
    /// so book value cannot go negative.
    ///
    /// Atomically:
    /// 1. Appends a [`Event::DepreciationCalculated`] to the event log.
    /// 2. Inserts a row into `asset_depreciations`.
    /// 3. Inserts a double-entry transaction:
    ///    - `expense_account_id` receives `+amount` (depreciation expense)
    ///    - `account_id` (asset) receives `-amount` (asset value reduced)
    ///
    /// # Arguments
    ///
    /// * `account_id` - The account to depreciate.
    /// * `as_of` - End of the depreciation period (inclusive).
    /// * `expense_account_id` - The expense account to debit.
    ///
    /// # Returns
    ///
    /// One [`Warning::DepreciationInOtherCommodity`] per other currency that
    /// depreciation is recorded in.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::InvalidAccountType`] if `account_id` is not an asset account.
    /// Returns [`BcError::BadData`] if `acquisition_cost`, `acquisition_date`, or
    /// `depreciation_policy` are not set, or if `as_of` is before the period start.
    /// Returns [`BcError`] on event append, serialisation, or database insert failure.
    #[expect(
        clippy::too_many_lines,
        reason = "depreciation recording inherently spans event logging, projection insert, and double-entry transaction; refactoring into helpers would obscure the atomic operation"
    )]
    #[inline]
    pub async fn record_depreciation(
        &self,
        account_id: &AccountId,
        as_of: Date,
        expense_account_id: &AccountId,
    ) -> BcResult<Warned<()>> {
        require_asset(&self.pool, account_id, "record depreciation").await?;
        let acct_svc = crate::account::Service::new(self.pool.clone());
        let account = acct_svc.find_by_id(account_id).await?;

        let cost = account.acquisition_cost().ok_or_else(|| {
            BcError::BadData(
                "account is missing acquisition_cost — set it when creating the account".into(),
            )
        })?;
        let commodity = cost.commodity().as_str();

        let acquisition_date = account.acquisition_date().ok_or_else(|| {
            BcError::BadData(
                "account is missing acquisition_date — set it when creating the account".into(),
            )
        })?;

        let policy = account.depreciation_policy().ok_or_else(|| {
            BcError::BadData(
                "account is missing depreciation_policy — set it when creating the account".into(),
            )
        })?;

        if matches!(policy, DepreciationPolicy::None) {
            return Err(BcError::BadData(
                "depreciation is disabled for this account (policy is None)".into(),
            ));
        }

        let mut db_tx = self.pool.begin().await?;

        // Determine period start: last recorded depreciation end or acquisition_date.
        // Read inside the transaction to avoid TOCTOU races.
        let last_end: Option<String> = sqlx::query_scalar(
            "SELECT period_end FROM asset_depreciations \
             WHERE account_id = ? AND commodity = ? \
             ORDER BY period_end DESC \
             LIMIT 1",
        )
        .bind(account_id.to_string())
        .bind(commodity)
        .fetch_optional(&mut *db_tx)
        .await?;

        let period_start = match last_end {
            Some(s) => {
                let end = s
                    .parse::<Date>()
                    .map_err(|e| BcError::BadData(format!("invalid period_end '{s}': {e}")))?;
                // Period starts the day after the last recorded end.
                end.tomorrow()
                    .map_err(|e| BcError::BadData(format!("date overflow after {end}: {e}")))?
            }
            None => acquisition_date,
        };

        if as_of < period_start {
            return Err(BcError::BadData(
                "as_of date must not be before the depreciation period start".into(),
            ));
        }

        // Compute book value within the transaction for a consistent snapshot.
        let (book_val, warnings) = less_depreciation(&mut db_tx, account_id, cost).await?;

        let days = days_between(period_start, as_of);

        let divisor = "365.25"
            .parse::<Decimal>()
            .map_err(|e| BcError::BadData(format!("cannot parse 365.25: {e}")))?;

        let days_decimal = Decimal::from(days);
        let amount = match policy {
            DepreciationPolicy::None => {
                unreachable!("DepreciationPolicy::None filtered by the guard above")
            }
            DepreciationPolicy::StraightLine { annual_rate } => {
                let daily = cost
                    .value()
                    .checked_mul(*annual_rate)
                    .and_then(|v: Decimal| v.checked_div(divisor))
                    .ok_or_else(|| BcError::BadData("straight-line daily rate overflow".into()))?;
                daily
                    .checked_mul(days_decimal)
                    .ok_or_else(|| BcError::BadData("straight-line depreciation overflow".into()))?
            }
            DepreciationPolicy::DecliningBalance { annual_rate } => {
                let daily = book_val
                    .checked_mul(*annual_rate)
                    .and_then(|v: Decimal| v.checked_div(divisor))
                    .ok_or_else(|| {
                        BcError::BadData("declining-balance daily rate overflow".into())
                    })?;
                daily.checked_mul(days_decimal).ok_or_else(|| {
                    BcError::BadData("declining-balance depreciation overflow".into())
                })?
            }
            _ => {
                return Err(BcError::BadData(
                    "unknown depreciation policy variant".into(),
                ));
            }
        };

        // Clamp: never record more than the remaining book value, and never go negative
        // (e.g. from a negative annual_rate).
        let amount_clamped = amount.min(book_val).max(Decimal::ZERO);

        if amount != amount_clamped {
            tracing::warn!(
                %account_id,
                computed_amount = %amount,
                clamped_amount = %amount_clamped,
                "depreciation amount clamped to book value"
            );
        }

        let depr_id = DepreciationId::new();
        let now = Timestamp::now();
        let reconciliation_str = to_db_str(Reconciliation::Reconciled)?;

        let event = Event::DepreciationCalculated {
            id: depr_id.clone(),
            account_id: account_id.clone(),
            amount: amount_clamped,
            commodity: commodity.to_owned(),
            period_start,
            period_end: as_of,
        };

        insert_event(&event, &mut db_tx).await?;

        sqlx::query(
            "INSERT INTO asset_depreciations \
             (id, account_id, amount, commodity, period_start, period_end, created_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(depr_id.to_string())
        .bind(account_id.to_string())
        .bind(amount_clamped.to_string())
        .bind(commodity)
        .bind(period_start.to_string())
        .bind(as_of.to_string())
        .bind(now.to_string())
        .execute(&mut *db_tx)
        .await?;

        // Double-entry: expense account gets +amount_clamped, asset account gets -amount_clamped.
        let tx_id = TransactionId::new();
        let event_tx = Event::TransactionCreated { id: tx_id.clone() };
        insert_event(&event_tx, &mut db_tx).await?;

        sqlx::query(
            "INSERT INTO transactions \
             (id, date, description, reconciliation, created_at) \
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(tx_id.to_string())
        .bind(as_of.to_string())
        .bind("Depreciation expense")
        .bind(&reconciliation_str)
        .bind(now.to_string())
        .execute(&mut *db_tx)
        .await?;

        // Expense posting: +amount_clamped (debit)
        let expense_posting_id = PostingId::new();
        sqlx::query(
            "INSERT INTO postings \
             (id, transaction_id, account_id, amount, commodity, position) \
             VALUES (?, ?, ?, ?, ?, 0)",
        )
        .bind(expense_posting_id.to_string())
        .bind(tx_id.to_string())
        .bind(expense_account_id.to_string())
        .bind(amount_clamped.to_string())
        .bind(commodity)
        .execute(&mut *db_tx)
        .await?;

        // Asset posting: -amount_clamped (credit — asset value reduced)
        let asset_posting_id = PostingId::new();
        #[expect(
            clippy::arithmetic_side_effects,
            reason = "negating a computed depreciation amount; overflow is not possible in practice"
        )]
        let neg_amount = -amount_clamped;
        sqlx::query(
            "INSERT INTO postings \
             (id, transaction_id, account_id, amount, commodity, position) \
             VALUES (?, ?, ?, ?, ?, 1)",
        )
        .bind(asset_posting_id.to_string())
        .bind(tx_id.to_string())
        .bind(account_id.to_string())
        .bind(neg_amount.to_string())
        .bind(commodity)
        .execute(&mut *db_tx)
        .await?;

        db_tx.commit().await?;
        tracing::info!(
            account_id = %account_id,
            depreciation_id = %depr_id,
            amount = %amount_clamped,
            %commodity,
            %period_start,
            period_end = %as_of,
            "depreciation recorded"
        );
        Ok(Warned::new((), warnings))
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_models::AccountId;
    use bc_models::AccountType;
    use bc_models::ValuationSource;
    use jiff::civil::Date;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;
    use sqlx::SqlitePool;

    /// Creates an account of `account_type` named `name`.
    async fn make_account(pool: &SqlitePool, name: &str, account_type: AccountType) -> AccountId {
        crate::AccountService::new(pool.clone())
            .create()
            .name(name)
            .account_type(account_type)
            .call()
            .await
            .expect("create account")
    }

    /// Posts `amount` AUD into `asset` on `date`, funded from a fresh `Savings` account.
    async fn purchase(pool: &SqlitePool, asset: &AccountId, amount: Decimal, date: &str) {
        let savings = make_account(pool, "Savings", AccountType::Asset).await;
        sqlx::query("INSERT INTO transactions (id, date, description, reconciliation, created_at) VALUES ('tx_buy', ?, 'Purchase', 'reconciled', '2024-01-10T00:00:00Z')")
            .bind(date)
            .execute(pool)
            .await
            .expect("insert transaction");
        sqlx::query("INSERT INTO postings (id, transaction_id, account_id, amount, commodity, position) VALUES ('p_buy_a', 'tx_buy', ?, ?, 'AUD', 0)")
            .bind(asset.to_string())
            .bind(amount.to_string())
            .execute(pool)
            .await
            .expect("insert asset posting");
        sqlx::query("INSERT INTO postings (id, transaction_id, account_id, amount, commodity, position) VALUES ('p_buy_b', 'tx_buy', ?, ?, 'AUD', 1)")
            .bind(savings.to_string())
            .bind(
                Decimal::ZERO
                    .checked_sub(amount)
                    .expect("negation is in range")
                    .to_string(),
            )
            .execute(pool)
            .await
            .expect("insert funding posting");
    }

    /// Counts the rows in `transactions`.
    async fn transaction_count(pool: &SqlitePool) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM transactions")
            .fetch_one(pool)
            .await
            .expect("count transactions")
    }

    /// Records a valuation of `value` in `commodity`, asserting it succeeds.
    async fn value(
        pool: &SqlitePool,
        asset: &AccountId,
        counterpart: &AccountId,
        value: Decimal,
        commodity: &str,
        on: Date,
    ) -> crate::Warned<bc_models::ValuationId> {
        super::Service::new(pool.clone())
            .record_valuation(
                asset,
                value,
                commodity,
                ValuationSource::ManualEstimate,
                on,
                counterpart,
            )
            .await
            .expect("record valuation")
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn first_valuation_posts_gap_against_purchase(pool: SqlitePool) {
        let asset = make_account(&pool, "House", AccountType::Asset).await;
        let cpt = make_account(&pool, "Revaluation", AccountType::Expense).await;
        purchase(&pool, &asset, dec!(30_000), "2024-01-10").await;

        value(&pool, &asset, &cpt, dec!(24_000), "AUD", date(2025, 1, 10)).await;

        let engine = crate::BalanceEngine::new(pool.clone());
        assert_eq!(
            engine
                .balance_for(&asset, "AUD")
                .await
                .expect("asset")
                .value(),
            dec!(24_000)
        );
        assert_eq!(
            engine.balance_for(&cpt, "AUD").await.expect("cpt").value(),
            dec!(6_000)
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn valuation_in_new_commodity_posts_full_value(pool: SqlitePool) {
        let asset = make_account(&pool, "House", AccountType::Asset).await;
        let cpt = make_account(&pool, "Revaluation", AccountType::Expense).await;

        value(&pool, &asset, &cpt, dec!(500), "USD", date(2025, 1, 10)).await;

        let balance = crate::BalanceEngine::new(pool.clone())
            .balance_for(&asset, "USD")
            .await
            .expect("asset");
        assert_eq!(balance.value(), dec!(500));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn valuation_equal_to_balance_posts_nothing(pool: SqlitePool) {
        let asset = make_account(&pool, "House", AccountType::Asset).await;
        let cpt = make_account(&pool, "Revaluation", AccountType::Expense).await;
        purchase(&pool, &asset, dec!(30_000), "2024-01-10").await;
        let before = transaction_count(&pool).await;

        value(&pool, &asset, &cpt, dec!(30_000), "AUD", date(2025, 1, 10)).await;

        assert_eq!(transaction_count(&pool).await, before);
        let latest = super::Service::new(pool.clone())
            .latest_valuation(&asset)
            .await
            .expect("latest");
        assert_eq!(latest, Some(bc_models::Amount::new(dec!(30_000), "AUD")));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn valuation_counterpart_must_differ(pool: SqlitePool) {
        let asset = make_account(&pool, "House", AccountType::Asset).await;

        let result = super::Service::new(pool.clone())
            .record_valuation(
                &asset,
                dec!(1_000),
                "AUD",
                ValuationSource::ManualEstimate,
                date(2025, 1, 10),
                &asset,
            )
            .await;

        assert!(
            matches!(result, Err(crate::BcError::BadData(_))),
            "expected BadData, got {result:?}"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn backdated_valuation_measures_against_balance_as_of(pool: SqlitePool) {
        let asset = make_account(&pool, "House", AccountType::Asset).await;
        let cpt = make_account(&pool, "Revaluation", AccountType::Expense).await;
        purchase(&pool, &asset, dec!(30_000), "2024-01-10").await;
        let first = value(&pool, &asset, &cpt, dec!(28_000), "AUD", date(2025, 6, 1)).await;
        assert_eq!(first.warnings, vec![]);

        let backdated = value(&pool, &asset, &cpt, dec!(29_000), "AUD", date(2024, 6, 1)).await;

        let later_warnings: Vec<_> = backdated
            .warnings
            .iter()
            .filter_map(|w| {
                if let crate::Warning::LaterValuationExists { later, .. } = *w {
                    Some(later)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(later_warnings, vec![date(2025, 6, 1)]);
        assert_eq!(backdated.warnings.len(), 1);
        // 29_000 against the 30_000 balance on 2024-06-01 posts -1_000.
        let posted: String = sqlx::query_scalar(
            "SELECT p.amount FROM postings p JOIN transactions t ON t.id = p.transaction_id \
             WHERE p.account_id = ? AND t.date = '2024-06-01'",
        )
        .bind(asset.to_string())
        .fetch_one(&pool)
        .await
        .expect("posted amount");
        assert_eq!(posted.parse::<Decimal>().expect("decimal"), dec!(-1_000));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_valuation_with_no_later_one_carries_no_warning(pool: SqlitePool) {
        let asset = make_account(&pool, "House", AccountType::Asset).await;
        let cpt = make_account(&pool, "Revaluation", AccountType::Expense).await;

        let warned = value(&pool, &asset, &cpt, dec!(500), "AUD", date(2025, 1, 10)).await;

        assert_eq!(warned.warnings, vec![]);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn valuation_on_any_asset_account_is_allowed(pool: SqlitePool) {
        let deposit = make_account(&pool, "Savings", AccountType::Asset).await;
        let cpt = make_account(&pool, "Revaluation", AccountType::Expense).await;

        let result = super::Service::new(pool.clone())
            .record_valuation(
                &deposit,
                dec!(1_000),
                "AUD",
                ValuationSource::ManualEstimate,
                date(2026, 1, 1),
                &cpt,
            )
            .await;

        assert!(result.is_ok(), "expected Ok, got {result:?}");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn valuation_on_a_liability_fails_and_posts_nothing(pool: SqlitePool) {
        let liability = make_account(&pool, "Loan", AccountType::Liability).await;
        let cpt = make_account(&pool, "Revaluation", AccountType::Expense).await;

        let result = super::Service::new(pool.clone())
            .record_valuation(
                &liability,
                dec!(1_000),
                "AUD",
                ValuationSource::ManualEstimate,
                date(2026, 1, 1),
                &cpt,
            )
            .await;

        assert!(
            matches!(
                result,
                Err(crate::BcError::InvalidAccountType {
                    operation: "record asset valuation",
                    account_type: AccountType::Liability,
                    ..
                })
            ),
            "expected InvalidAccountType, got {result:?}"
        );
        assert_eq!(transaction_count(&pool).await, 0);
        let valuations: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM asset_valuations")
            .fetch_one(&pool)
            .await
            .expect("count valuations");
        assert_eq!(valuations, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn valuation_in_another_commodity_warns_about_the_held_one(pool: SqlitePool) {
        let asset = make_account(&pool, "House", AccountType::Asset).await;
        let cpt = make_account(&pool, "Revaluation", AccountType::Expense).await;
        purchase(&pool, &asset, dec!(30_000), "2024-01-10").await;

        let warned = value(&pool, &asset, &cpt, dec!(500), "USD", date(2025, 1, 10)).await;

        assert_eq!(
            warned.warnings,
            vec![crate::Warning::OtherCommodityHeld {
                account_id: asset.clone(),
                account_path: "House".to_owned(),
                commodity: "AUD".to_owned(),
            }]
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn valuation_in_the_held_commodity_carries_no_commodity_warning(pool: SqlitePool) {
        let asset = make_account(&pool, "House", AccountType::Asset).await;
        let cpt = make_account(&pool, "Revaluation", AccountType::Expense).await;
        purchase(&pool, &asset, dec!(30_000), "2024-01-10").await;

        let warned = value(&pool, &asset, &cpt, dec!(24_000), "AUD", date(2025, 1, 10)).await;

        assert_eq!(warned.warnings, vec![]);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn latest_valuation_returns_most_recent(pool: SqlitePool) {
        let asset = make_account(&pool, "House", AccountType::Asset).await;
        let cpt = make_account(&pool, "Revaluation", AccountType::Expense).await;
        value(&pool, &asset, &cpt, dec!(500_000), "AUD", date(2024, 1, 1)).await;
        value(&pool, &asset, &cpt, dec!(650_000), "AUD", date(2025, 6, 1)).await;

        let latest = super::Service::new(pool.clone())
            .latest_valuation(&asset)
            .await
            .expect("query");
        assert_eq!(latest, Some(bc_models::Amount::new(dec!(650_000), "AUD")));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn latest_valuation_ignores_commodity(pool: SqlitePool) {
        let asset = make_account(&pool, "House", AccountType::Asset).await;
        let cpt = make_account(&pool, "Revaluation", AccountType::Expense).await;
        value(&pool, &asset, &cpt, dec!(500_000), "AUD", date(2024, 1, 1)).await;
        value(&pool, &asset, &cpt, dec!(300_000), "USD", date(2025, 6, 1)).await;

        let latest = super::Service::new(pool.clone())
            .latest_valuation(&asset)
            .await
            .expect("query");
        assert_eq!(latest, Some(bc_models::Amount::new(dec!(300_000), "USD")));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn latest_valuation_none_when_no_valuations(pool: SqlitePool) {
        let asset = make_account(&pool, "House", AccountType::Asset).await;
        let latest = super::Service::new(pool.clone())
            .latest_valuation(&asset)
            .await
            .expect("query");
        assert_eq!(latest, None);
    }

    /// A second valuation posts only the change since the running balance.
    #[sqlx::test(migrations = "./migrations")]
    async fn second_valuation_posts_only_the_change(pool: SqlitePool) {
        let asset = make_account(&pool, "House", AccountType::Asset).await;
        let cpt = make_account(&pool, "Revaluation", AccountType::Expense).await;
        value(&pool, &asset, &cpt, dec!(700_000), "AUD", date(2026, 3, 31)).await;
        value(&pool, &asset, &cpt, dec!(750_000), "AUD", date(2026, 6, 30)).await;

        let engine = crate::BalanceEngine::new(pool.clone());
        assert_eq!(
            engine
                .balance_for(&asset, "AUD")
                .await
                .expect("asset")
                .value(),
            dec!(750_000)
        );
        assert_eq!(
            engine.balance_for(&cpt, "AUD").await.expect("cpt").value(),
            dec!(-750_000)
        );
    }

    /// Depreciation amount is clamped to `[0, book_value]`.
    ///
    /// A 100% annual `StraightLine` rate over 2 years computes `amount ≈ 2000`,
    /// which exceeds the `1000` acquisition cost.  After clamping the recorded
    /// amount must equal `1000` (the full book value), leaving book value at `0`.
    #[sqlx::test(migrations = "./migrations")]
    async fn record_depreciation_clamps_to_book_value(pool: SqlitePool) {
        let asset_id = crate::AccountService::new(pool.clone())
            .create()
            .name("Widget")
            .account_type(AccountType::Asset)
            .acquisition_date(jiff::civil::date(2020, 1, 1))
            .acquisition_cost(&bc_models::Amount::new(dec!(1_000), "AUD"))
            .depreciation_policy(&bc_models::DepreciationPolicy::StraightLine {
                annual_rate: dec!(1.0),
            })
            .call()
            .await
            .expect("create asset account");

        let expense_id = crate::AccountService::new(pool.clone())
            .create()
            .name("Depreciation")
            .account_type(AccountType::Expense)
            .call()
            .await
            .expect("create expense account");

        let svc = super::Service::new(pool.clone());

        // 2-year period: StraightLine at 100%/yr × 730 days ≈ 2 × acquisition_cost.
        // The clamp must cap this at acquisition_cost (1_000).
        svc.record_depreciation(&asset_id, jiff::civil::date(2022, 1, 1), &expense_id)
            .await
            .expect("record_depreciation should succeed even when amount exceeds book value");

        let bv = svc
            .book_value(&asset_id)
            .await
            .expect("book_value query")
            .into_inner()
            .expect("book_value should be Some after depreciation");
        assert_eq!(bv, bc_models::Amount::new(Decimal::ZERO, "AUD"));
    }

    /// Depreciation reads the acquisition details on any asset account.
    #[sqlx::test(migrations = "./migrations")]
    async fn depreciation_reads_the_acquisition_details(pool: SqlitePool) {
        let asset_id = crate::AccountService::new(pool.clone())
            .create()
            .name("Widget")
            .account_type(AccountType::Asset)
            .acquisition_date(jiff::civil::date(2020, 1, 1))
            .acquisition_cost(&bc_models::Amount::new(dec!(1_000), "AUD"))
            .depreciation_policy(&bc_models::DepreciationPolicy::StraightLine {
                annual_rate: dec!(0.1),
            })
            .call()
            .await
            .expect("create asset account");
        let expense_id = crate::AccountService::new(pool.clone())
            .create()
            .name("Depreciation")
            .account_type(AccountType::Expense)
            .call()
            .await
            .expect("create expense account");

        let svc = super::Service::new(pool.clone());
        svc.record_depreciation(&asset_id, jiff::civil::date(2021, 1, 1), &expense_id)
            .await
            .expect("depreciation does not look at the account type");
    }

    /// Depreciation refuses an account that is not an asset.
    #[rstest]
    #[case::liability(AccountType::Liability)]
    #[case::expense(AccountType::Expense)]
    #[sqlx::test(migrations = "./migrations")]
    async fn depreciation_on_a_non_asset_account_fails(
        #[case] account_type: AccountType,
        #[ignore] pool: SqlitePool,
    ) {
        let account_id = crate::AccountService::new(pool.clone())
            .create()
            .name("Widget")
            .account_type(account_type)
            .acquisition_date(jiff::civil::date(2020, 1, 1))
            .acquisition_cost(&bc_models::Amount::new(dec!(1_000), "AUD"))
            .depreciation_policy(&bc_models::DepreciationPolicy::StraightLine {
                annual_rate: dec!(0.1),
            })
            .call()
            .await
            .expect("create account");
        let expense_id = make_account(&pool, "Depreciation", AccountType::Expense).await;

        let result = super::Service::new(pool.clone())
            .record_depreciation(&account_id, jiff::civil::date(2021, 1, 1), &expense_id)
            .await;

        assert!(
            matches!(
                result,
                Err(crate::BcError::InvalidAccountType {
                    operation: "record depreciation",
                    ..
                })
            ),
            "expected InvalidAccountType, got {result:?}"
        );
        assert_eq!(transaction_count(&pool).await, 0);
    }

    /// A negative `annual_rate` produces a negative computed amount, which must be
    /// floored to zero by the clamp so that book value is unchanged.
    #[sqlx::test(migrations = "./migrations")]
    async fn record_depreciation_zero_floors_negative_rate(pool: SqlitePool) {
        let asset_id = crate::AccountService::new(pool.clone())
            .create()
            .name("Widget")
            .account_type(AccountType::Asset)
            .acquisition_date(jiff::civil::date(2020, 1, 1))
            .acquisition_cost(&bc_models::Amount::new(dec!(1_000), "AUD"))
            .depreciation_policy(&bc_models::DepreciationPolicy::StraightLine {
                annual_rate: Decimal::new(-1, 1), // -0.1 = -10%
            })
            .call()
            .await
            .expect("create asset account");

        let expense_id = crate::AccountService::new(pool.clone())
            .create()
            .name("Depreciation")
            .account_type(AccountType::Expense)
            .call()
            .await
            .expect("create expense account");

        let svc = super::Service::new(pool.clone());

        // 1-year period: StraightLine at -10%/yr produces a negative amount.
        // The clamp must floor this to 0, leaving book value unchanged at 1_000.
        svc.record_depreciation(&asset_id, jiff::civil::date(2021, 1, 1), &expense_id)
            .await
            .expect("record_depreciation should succeed even with a negative rate");

        let bv = svc
            .book_value(&asset_id)
            .await
            .expect("book_value query")
            .into_inner()
            .expect("book_value should be Some after depreciation");
        assert_eq!(bv, bc_models::Amount::new(dec!(1_000), "AUD"));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn depreciation_in_another_currency_is_reported_and_left_out(pool: SqlitePool) {
        let car = crate::AccountService::new(pool.clone())
            .create()
            .name("Car")
            .account_type(AccountType::Asset)
            .acquisition_date(date(2030, 1, 1))
            .acquisition_cost(&bc_models::Amount::new(dec!(12_000), "AUD"))
            .depreciation_policy(&bc_models::DepreciationPolicy::StraightLine {
                annual_rate: dec!(0.25),
            })
            .call()
            .await
            .expect("car");
        let expense = make_account(&pool, "Depreciation", AccountType::Expense).await;
        for (id, amount) in [("d1", "3000"), ("d2", "0.50")] {
            sqlx::query(
                "INSERT INTO asset_depreciations \
                 (id, account_id, amount, commodity, period_start, period_end, created_at) \
                 VALUES (?, ?, ?, 'USD', '2030-01-01', '2030-12-31', '2031-01-01T00:00:00Z')",
            )
            .bind(id)
            .bind(car.to_string())
            .bind(amount)
            .execute(&pool)
            .await
            .expect("depreciation in USD");
        }
        let svc = super::Service::new(pool.clone());
        let left_out = vec![crate::Warning::DepreciationInOtherCommodity {
            account_id: car.clone(),
            account_path: "Car".to_owned(),
            depreciated: bc_models::Amount::new(dec!(3000.50), "USD"),
            cost_commodity: "AUD".to_owned(),
        }];

        assert_eq!(
            svc.book_value(&car).await.expect("book value"),
            crate::Warned::new(
                Some(bc_models::Amount::new(dec!(12_000), "AUD")),
                left_out.clone()
            )
        );
        let recorded = svc
            .record_depreciation(&car, date(2030, 12, 31), &expense)
            .await
            .expect("depreciate");
        assert_eq!(recorded.warnings, left_out);
        let start: String = sqlx::query_scalar(
            "SELECT period_start FROM asset_depreciations WHERE commodity = 'AUD'",
        )
        .fetch_one(&pool)
        .await
        .expect("one depreciation in the cost's currency");
        assert_eq!(start, "2030-01-01");
    }
}
