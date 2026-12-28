//! Names the currency of each acquisition cost stored without one.
//!
//! Such a cost is in its account's default commodity, or in the display
//! currency when the account names none. Only the configuration holds the
//! display currency, so this runs in Rust each time a ledger opens, after the
//! migrations. It changes nothing once every cost has its currency.

use bc_models::CommodityCode;
use sqlx::SqlitePool;

use crate::BcResult;
use crate::CommodityResolver;
use crate::CommodityService;

/// The currency of the costs on the account whose ID is the named column. `?1`
/// is the display currency.
macro_rules! currency_of {
    ($account:literal) => {
        concat!(
            "coalesce((SELECT c.code FROM account_commodities ac \
                       JOIN commodities c ON c.id = ac.commodity_id \
                       WHERE ac.account_id = ",
            $account,
            " ORDER BY ac.position LIMIT 1), ?1)"
        )
    };
}

/// Rewrites the bare cost at a path of an `AccountAcquisitionChanged` payload
/// as an amount.
macro_rules! rewrite_event {
    ($path:literal) => {
        concat!(
            "UPDATE events SET payload = json_set(payload, '",
            $path,
            "', json_object('value', json_extract(payload, '",
            $path,
            "'), 'commodity', ",
            currency_of!("events.aggregate_id"),
            ")) WHERE kind = 'AccountAcquisitionChanged' AND json_type(payload, '",
            $path,
            "') = 'text'"
        )
    };
}

/// Gives every acquisition cost stored without a currency its currency, on the
/// accounts and in the event log.
///
/// # Arguments
///
/// * `pool` - The ledger, with every migration applied.
/// * `fallback` - The configured display currency, for a cost on an account
///   that names no commodity. Its registered spelling is stored.
///
/// # Errors
///
/// Returns [`crate::BcError`] if the registry cannot be read or a write fails.
/// Nothing is then changed.
pub(crate) async fn complete(pool: &SqlitePool, fallback: &CommodityCode) -> BcResult<()> {
    // Read first, so that opening a complete ledger takes no write lock.
    let incomplete: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM accounts \
                        WHERE acquisition_cost IS NOT NULL \
                          AND acquisition_cost_commodity IS NULL) \
             OR EXISTS (SELECT 1 FROM events \
                        WHERE kind = 'AccountAcquisitionChanged' \
                          AND 'text' IN (json_type(payload, '$.from.cost'), \
                                         json_type(payload, '$.to.cost')))",
    )
    .fetch_one(pool)
    .await?;
    if !incomplete {
        return Ok(());
    }

    let registry = CommodityResolver::load(&CommodityService::new(pool.clone())).await?;
    let code = registry.resolve(fallback).unwrap_or_else(|| {
        tracing::warn!(%fallback, "the display currency is not registered");
        fallback.as_str()
    });

    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let accounts = sqlx::query(concat!(
        "UPDATE accounts SET acquisition_cost_commodity = ",
        currency_of!("accounts.id"),
        " WHERE acquisition_cost IS NOT NULL AND acquisition_cost_commodity IS NULL"
    ))
    .bind(code)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    for statement in [rewrite_event!("$.from.cost"), rewrite_event!("$.to.cost")] {
        sqlx::query(statement).bind(code).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    tracing::info!(accounts, "named the currency of stored acquisition costs");
    Ok(())
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use std::path::Path;

    use pretty_assertions::assert_eq;
    use sqlx::SqlitePool;
    use sqlx::migrate::Migrator;
    use sqlx::sqlite::SqliteConnectOptions;

    /// The migration that adds `accounts.acquisition_cost_commodity`.
    const VERSION: i64 = 202_612_281_400;

    /// Creates a ledger as it stood before [`VERSION`], holding a house on an
    /// account whose default is USD, a boat on one that names no commodity, a
    /// jar with no cost, and one event that changed the cost of each asset.
    async fn seed(path: &Path) {
        let opts = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true);
        let pool = SqlitePool::connect_with(opts).await.expect("create");
        let earlier = crate::db::MIGRATOR
            .iter()
            .filter(|migration| migration.version < VERSION)
            .cloned()
            .collect();
        Migrator::with_migrations(earlier)
            .run(&pool)
            .await
            .expect("the earlier migrations");
        sqlx::raw_sql(
            r#"
            INSERT INTO commodities (id, code, symbol, decimals, is_iso, symbol_after) VALUES
                ('commodity_01h455vb4pex5vsknk084sn02q', 'AUD', 'A$', 2, 1, 0),
                ('commodity_01h455vb4pex5vsknk084sn02r', 'USD', 'US$', 2, 1, 0);
            INSERT INTO accounts (id, name, account_type, created_at, acquisition_cost) VALUES
                ('house', 'House', 'asset', '2030-01-01T00:00:00Z', '500000.10'),
                ('boat', 'Boat', 'asset', '2030-01-01T00:00:00Z', '12000'),
                ('jar', 'Jar', 'asset', '2030-01-01T00:00:00Z', NULL);
            INSERT INTO account_commodities (account_id, commodity_id, position) VALUES
                ('house', 'commodity_01h455vb4pex5vsknk084sn02q', 1),
                ('house', 'commodity_01h455vb4pex5vsknk084sn02r', 0);
            INSERT INTO events (id, kind, aggregate_id, payload, created_at) VALUES
                ('e1', 'AccountAcquisitionChanged', 'house',
                 '{"from":{"cost":"1.50"},"to":{"cost":"500000.10"}}', '2030-01-01T00:00:00Z'),
                ('e2', 'AccountAcquisitionChanged', 'boat',
                 '{"from":{"cost":null},"to":{"cost":"12000"}}', '2030-01-01T00:00:00Z');
            "#,
        )
        .execute(&pool)
        .await
        .expect("seed");
        pool.close().await;
    }

    /// Opens the ledger at `path` under `display`, and returns its costs and
    /// its event payloads.
    async fn opened(
        path: &Path,
        display: &str,
    ) -> (Vec<(String, Option<String>, Option<String>)>, Vec<String>) {
        let policy = crate::BackupPolicy::new(path.with_extension("backups"), None, None, false);
        let pool = crate::open_db_with_backup(path, &policy, &display.into())
            .await
            .expect("open");
        let costs = sqlx::query_as(
            "SELECT id, acquisition_cost, acquisition_cost_commodity FROM accounts ORDER BY id",
        )
        .fetch_all(&pool)
        .await
        .expect("costs");
        let payloads = sqlx::query_scalar("SELECT payload FROM events ORDER BY seq")
            .fetch_all(&pool)
            .await
            .expect("payloads");
        pool.close().await;
        (costs, payloads)
    }

    #[tokio::test]
    async fn a_stored_cost_takes_its_accounts_default_or_the_display_currency_once() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("db.sqlite");
        seed(&path).await;

        let first = opened(&path, "aud").await;

        let cost = |id: &str, value: &str, code: &str| {
            (id.to_owned(), Some(value.to_owned()), Some(code.to_owned()))
        };
        let expected = (
            vec![
                cost("boat", "12000", "AUD"),
                cost("house", "500000.10", "USD"),
                ("jar".to_owned(), None, None),
            ],
            vec![
                r#"{"from":{"cost":{"value":"1.50","commodity":"USD"}},"to":{"cost":{"value":"500000.10","commodity":"USD"}}}"#.to_owned(),
                r#"{"from":{"cost":null},"to":{"cost":{"value":"12000","commodity":"AUD"}}}"#.to_owned(),
            ],
        );
        assert_eq!(first, expected);
        assert_eq!(opened(&path, "USD").await, expected);
    }
}
