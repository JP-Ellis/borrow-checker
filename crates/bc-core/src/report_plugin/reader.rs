//! Reads the ledger for a report plugin through the core services.

use std::collections::HashMap;

use bc_models::Account;
use bc_models::Amount;
use bc_models::CommodityCode;
use bc_models::CommodityId;
use bc_models::Metadata;
use bc_models::TagForest;
use bc_models::TagId;
use bc_models::Transaction;
use jiff::civil::Date;
use rust_decimal::Decimal;
use tokio::runtime::Handle;

use super::DatedBalance;
use super::LedgerAccount;
use super::LedgerError;
use super::LedgerPosting;
use super::LedgerSettings;
use super::LedgerTransaction;
use super::ReportLedger;
use crate::AccountPath;
use crate::AccountResolver;
use crate::AccountService;
use crate::BalanceEngine;
use crate::BcError;
use crate::BcResult;
use crate::CommodityService;
use crate::RawMetaEntry;
use crate::Resolution;
use crate::TagService;
use crate::TransactionService;
use crate::residual::Residual;
use crate::residual::residual_of_postings;
use crate::roundtrip::snapshot::account_path;
use crate::roundtrip::snapshot::raw_entry;
use crate::search::MatchedTransaction;

/// The [`ReportLedger`] over a database.
///
/// Every read blocks the calling thread on the runtime, so call it from a
/// thread outside the runtime, such as one of `tokio::task::spawn_blocking`.
/// A call from an async task panics.
#[derive(Debug, Clone)]
pub struct LedgerReader {
    /// The runtime the services run on.
    handle: Handle,
    /// Runs the queries.
    transactions: TransactionService,
    /// Lists the accounts.
    accounts: AccountService,
    /// Lists the tags.
    tags: TagService,
    /// Sums the balances.
    balances: BalanceEngine,
    /// The settings handed to the plugin.
    settings: LedgerSettings,
}

impl LedgerReader {
    /// Creates a reader over the services of one database.
    ///
    /// # Arguments
    ///
    /// * `handle` - The runtime the services run on.
    /// * `transactions` - Runs the queries.
    /// * `accounts` - Lists the accounts.
    /// * `tags` - Lists the tags.
    /// * `balances` - Sums the balances.
    /// * `settings` - The settings the plugin is given.
    #[inline]
    #[must_use = "constructs a reader without reading the ledger"]
    pub fn new(
        handle: Handle,
        transactions: TransactionService,
        accounts: AccountService,
        tags: TagService,
        balances: BalanceEngine,
        settings: LedgerSettings,
    ) -> Self {
        Self {
            handle,
            transactions,
            accounts,
            tags,
            balances,
            settings,
        }
    }

    /// Every tag's path, by id.
    async fn tag_paths(&self) -> BcResult<HashMap<TagId, String>> {
        let tags = self.tags.list().await?;
        let forest = TagForest::new(tags.clone());
        Ok(tags
            .iter()
            .filter_map(|tag| {
                let path = forest.path_of(tag.id())?;
                Some((tag.id().clone(), path.to_string()))
            })
            .collect())
    }

    /// Every commodity's code, by id.
    async fn commodity_codes(&self) -> BcResult<HashMap<CommodityId, CommodityCode>> {
        let commodities = CommodityService::new(self.transactions.pool().clone())
            .list_all()
            .await?;
        Ok(commodities
            .iter()
            .map(|commodity| (commodity.id().clone(), CommodityCode::new(commodity.code())))
            .collect())
    }

    /// Implements [`ReportLedger::transactions`].
    async fn read_transactions(&self, query: &str) -> BcResult<Vec<LedgerTransaction>> {
        let parsed = self.transactions.parse_query(query, None, None).await?;
        let mut matched = self.transactions.search(&parsed).await?;
        // The sort is stable, so transactions of one day keep the search order.
        matched.sort_by_key(|m| m.transaction.date());

        let paths = Paths {
            accounts: AccountResolver::load(&self.accounts).await?,
            tags: self.tag_paths().await?,
        };
        Ok(matched.iter().map(|m| paths.transaction(m)).collect())
    }

    /// Implements [`ReportLedger::accounts`].
    async fn read_accounts(&self) -> BcResult<Vec<LedgerAccount>> {
        let accounts = self.accounts.list_all().await?;
        let codes = self.commodity_codes().await?;
        let paths = Paths {
            accounts: AccountResolver::from_accounts(&accounts),
            tags: self.tag_paths().await?,
        };
        let mut records: Vec<LedgerAccount> = accounts
            .iter()
            .map(|account| {
                LedgerAccount::builder()
                    .id(account.id().clone())
                    .path(account_path(&paths.accounts, account.id()))
                    .account_type(account.account_type())
                    .tags(paths.tags(account.tag_ids()))
                    .commodities(listed_commodities([account], &codes))
                    .maybe_opened_on(account.opened_on())
                    .maybe_closed_on(account.closed_on())
                    .archived(!account.is_active())
                    .build()
            })
            .collect();
        records.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(records)
    }

    /// Implements [`ReportLedger::balances`]. `None` when no account has the
    /// path.
    async fn read_balances(
        &self,
        path: &str,
        dates: &[Date],
        subtree: bool,
    ) -> BcResult<Option<Vec<DatedBalance>>> {
        let Ok(parsed) = AccountPath::parse(path) else {
            return Ok(None);
        };
        let accounts = self.accounts.list_all().await?;
        let Resolution::Resolved { id, .. } =
            AccountResolver::from_accounts(&accounts).resolve(&parsed)
        else {
            return Ok(None);
        };
        let ids = if subtree {
            self.accounts.subtree_ids(&id).await?
        } else {
            vec![id]
        };
        let mut commodities = listed_commodities(
            ids.iter()
                .filter_map(|member| accounts.iter().find(|account| account.id() == member)),
            &self.commodity_codes().await?,
        );
        let (held, posted) = self.balances.balances_as_of(&ids, dates).await?;
        let unlisted: Vec<CommodityCode> = posted
            .into_iter()
            .map(CommodityCode::new)
            .filter(|code| !commodities.contains(code))
            .collect();
        commodities.extend(unlisted);
        Ok(Some(
            dates
                .iter()
                .zip(held)
                .map(|(date, balances)| {
                    let amounts = commodities
                        .iter()
                        .map(|code| {
                            let value = balances.get(code.as_str()).unwrap_or(Decimal::ZERO);
                            Amount::new(value, code.clone())
                        })
                        .collect();
                    DatedBalance::builder().date(*date).amounts(amounts).build()
                })
                .collect(),
        ))
    }
}

impl ReportLedger for LedgerReader {
    #[inline]
    fn transactions(&self, query: &str) -> Result<Vec<LedgerTransaction>, LedgerError> {
        self.handle
            .block_on(self.read_transactions(query))
            .map_err(ledger_error)
    }

    #[inline]
    fn accounts(&self) -> Result<Vec<LedgerAccount>, LedgerError> {
        self.handle
            .block_on(self.read_accounts())
            .map_err(ledger_error)
    }

    #[inline]
    fn balances(
        &self,
        account: &str,
        dates: &[Date],
        subtree: bool,
    ) -> Result<Vec<DatedBalance>, LedgerError> {
        self.handle
            .block_on(self.read_balances(account, dates, subtree))
            .map_err(ledger_error)?
            .ok_or_else(|| LedgerError::UnknownAccount(account.to_owned()))
    }

    #[inline]
    fn tags(&self) -> Result<Vec<String>, LedgerError> {
        let by_id = self
            .handle
            .block_on(self.tag_paths())
            .map_err(ledger_error)?;
        let mut paths: Vec<String> = by_id.into_values().collect();
        paths.sort_unstable();
        Ok(paths)
    }

    #[inline]
    fn settings(&self) -> LedgerSettings {
        self.settings.clone()
    }
}

/// The names of the accounts and tags that records refer to by id.
struct Paths {
    /// Account paths.
    accounts: AccountResolver,
    /// Tag paths.
    tags: HashMap<TagId, String>,
}

impl Paths {
    /// The paths of `ids`, in order.
    fn tags(&self, ids: &[TagId]) -> Vec<String> {
        ids.iter()
            .filter_map(|id| self.tags.get(id).cloned())
            .collect()
    }

    /// The entries of `metadata`, with account values as paths.
    fn metadata(&self, metadata: &Metadata) -> Vec<RawMetaEntry> {
        metadata
            .iter()
            .map(|entry| raw_entry(entry, &self.accounts))
            .collect()
    }

    /// The plugin's record of a matched transaction.
    fn transaction(&self, matched: &MatchedTransaction) -> LedgerTransaction {
        let transaction = &matched.transaction;
        let residual = sole_residual(transaction);
        let postings = transaction
            .postings()
            .iter()
            .map(|posting| {
                let derived = match posting.amount() {
                    Some(_) => None,
                    None => residual.clone(),
                };
                LedgerPosting::builder()
                    .id(posting.id().clone())
                    .account(account_path(&self.accounts, posting.account_id()))
                    .derived(derived.is_some())
                    .maybe_amount(posting.amount().cloned().or(derived))
                    .tags(self.tags(posting.tag_ids()))
                    .metadata(self.metadata(posting.metadata()))
                    .maybe_price(posting.price().cloned())
                    .maybe_cost(posting.cost().cloned())
                    .maybe_spread_from(posting.spread_from())
                    .maybe_spread_until(posting.spread_until())
                    .build()
            })
            .collect();
        LedgerTransaction::builder()
            .id(transaction.id().clone())
            .date(transaction.date())
            .description(transaction.description())
            .reconciliation(transaction.reconciliation())
            .tags(self.tags(transaction.tag_ids()))
            .metadata(self.metadata(transaction.metadata()))
            .maybe_reverses(transaction.reverses().cloned())
            .postings(postings)
            .matched_postings(
                transaction
                    .postings()
                    .iter()
                    .map(bc_models::Posting::id)
                    .filter(|id| matched.matched_postings.contains(*id))
                    .cloned()
                    .collect(),
            )
            .build()
    }
}

/// The amount the elided posting of `transaction` absorbs, when it is in one
/// commodity.
fn sole_residual(transaction: &Transaction) -> Option<Amount> {
    let Ok(Residual::Attributable(residual)) = residual_of_postings(transaction.postings()) else {
        return None;
    };
    let mut entries = residual.iter();
    let (code, value) = entries.next()?;
    entries.next().is_none().then(|| Amount::new(value, code))
}

/// The codes of the commodities `accounts` list, each once, in order of first
/// appearance.
fn listed_commodities<'a>(
    accounts: impl IntoIterator<Item = &'a Account>,
    codes: &HashMap<CommodityId, CommodityCode>,
) -> Vec<CommodityCode> {
    let mut listed: Vec<CommodityCode> = Vec::new();
    for code in accounts
        .into_iter()
        .flat_map(Account::commodities)
        .filter_map(|id| codes.get(id))
    {
        if !listed.contains(code) {
            listed.push(code.clone());
        }
    }
    listed
}

/// Describes a failed read to the plugin.
fn ledger_error(error: BcError) -> LedgerError {
    let BcError::Query(problems) = error else {
        return LedgerError::Other(error.to_string());
    };
    let messages: Vec<String> = problems.into_iter().map(|p| p.message).collect();
    LedgerError::InvalidQuery(messages.join("; "))
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_models::AccountId;
    use bc_models::AccountType;
    use bc_models::Commodity;
    use bc_models::MetaEntry;
    use bc_models::MetaKey;
    use bc_models::MetaValue;
    use bc_models::Posting;
    use bc_models::PostingId;
    use bc_models::Reconciliation;
    use bc_models::TagPath;
    use bc_models::TransactionId;
    use jiff::Timestamp;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rust_decimal_macros::dec;
    use sqlx::SqlitePool;

    use super::*;
    use crate::Cascade;
    use crate::PathSpec;

    fn leg(account: &AccountId, amount: Option<Decimal>) -> Posting {
        Posting::builder()
            .id(PostingId::new())
            .account_id(account.clone())
            .maybe_amount(amount.map(|value| Amount::new(value, "AUD")))
            .build()
    }

    /// The id of the seeded account at `path`.
    async fn account_id(reader: &LedgerReader, path: &str) -> AccountId {
        let resolver = AccountResolver::load(&reader.accounts)
            .await
            .expect("load accounts");
        let parsed = AccountPath::parse(path).expect("a valid path");
        let Resolution::Resolved { id, .. } = resolver.resolve(&parsed) else {
            panic!("{path} is seeded");
        };
        id
    }

    /// Adds a transaction of `card` amounts against an elided food leg.
    async fn post_card(reader: &LedgerReader, day: Date, card: &[(Decimal, &str)]) {
        let card_id = account_id(reader, "Liabilities:Card").await;
        let food_id = account_id(reader, "Expenses:Food").await;
        let mut legs: Vec<Posting> = card
            .iter()
            .map(|&(value, code)| {
                Posting::builder()
                    .id(PostingId::new())
                    .account_id(card_id.clone())
                    .amount(Amount::new(value, code))
                    .build()
            })
            .collect();
        legs.push(leg(&food_id, None));
        reader
            .transactions
            .create(
                Transaction::builder()
                    .id(TransactionId::new())
                    .date(day)
                    .description("Example Airport Kiosk")
                    .reconciliation(Reconciliation::Unreconciled)
                    .postings(legs)
                    .created_at(Timestamp::now())
                    .build(),
            )
            .await
            .expect("create transaction");
    }

    /// Two card purchases and an archived account, and a reader over them.
    async fn seeded(pool: &SqlitePool) -> LedgerReader {
        let transactions = TransactionService::new(pool.clone());
        let accounts = AccountService::new(pool.clone());
        let tags = TagService::new(pool.clone());

        let aud = CommodityService::new(pool.clone())
            .create(&Commodity::builder().code("AUD").decimals(2).build())
            .await
            .expect("create commodity");
        let tag = |path: &str| path.parse::<TagPath>().expect("a valid tag path");
        let alex = tags.create_path(&tag("alex")).await.expect("create tag");
        let offset = tags
            .create_path(&tag("bank:offset"))
            .await
            .expect("create tag");

        let account = async |path: &str, tag_ids: Vec<TagId>| {
            accounts
                .create_path(
                    &PathSpec::builder()
                        .path(AccountPath::parse(path).expect("a valid path"))
                        .commodity_ids(vec![aud.id().clone()])
                        .tag_ids(tag_ids)
                        .build(),
                )
                .await
                .expect("create account")
        };
        let bank = account("Assets:Bank", vec![offset]).await;
        let card = account("Liabilities:Card", vec![]).await;
        let food = account("Expenses:Food", vec![]).await;
        accounts
            .archive(&bank, Cascade::Reject)
            .await
            .expect("archive account");

        let purchase = |day: Date, tag_ids: Vec<TagId>, metadata: Metadata, legs: Vec<Posting>| {
            Transaction::builder()
                .id(TransactionId::new())
                .date(day)
                .description("Example Grocer")
                .reconciliation(Reconciliation::Unreconciled)
                .tag_ids(tag_ids)
                .metadata(metadata)
                .postings(legs)
                .created_at(Timestamp::now())
                .build()
        };
        for transaction in [
            purchase(
                date(2026, 12, 3),
                vec![alex],
                Metadata::new(vec![MetaEntry::new(
                    MetaKey::new("repaid-from").expect("a valid key"),
                    MetaValue::Account(bank),
                )]),
                vec![leg(&card, Some(dec!(-30.00))), leg(&food, None)],
            ),
            purchase(
                date(2026, 12, 5),
                vec![],
                Metadata::default(),
                vec![
                    leg(&card, Some(dec!(-12.50))),
                    leg(&food, Some(dec!(12.50))),
                ],
            ),
        ] {
            transactions
                .create(transaction)
                .await
                .expect("create transaction");
        }

        LedgerReader::new(
            Handle::current(),
            transactions,
            accounts,
            tags,
            BalanceEngine::new(pool.clone()),
            LedgerSettings::builder()
                .today(date(2026, 12, 31))
                .display_commodity(CommodityCode::new("AUD"))
                .financial_year_start_month(7)
                .financial_year_start_day(1)
                .build(),
        )
    }

    /// Runs `read` against the seeded ledger on a thread that may block.
    async fn on_seeded<T>(
        pool: &SqlitePool,
        read: impl FnOnce(&LedgerReader) -> Result<T, LedgerError> + Send + 'static,
    ) -> Result<T, LedgerError>
    where
        T: Send + 'static,
    {
        on_reader(seeded(pool).await, read).await
    }

    /// Runs `read` against `reader` on a thread that may block.
    async fn on_reader<T>(
        reader: LedgerReader,
        read: impl FnOnce(&LedgerReader) -> Result<T, LedgerError> + Send + 'static,
    ) -> Result<T, LedgerError>
    where
        T: Send + 'static,
    {
        tokio::task::spawn_blocking(move || read(&reader))
            .await
            .expect("the read does not panic")
    }

    const CARD: &str = "account:=Liabilities:Card";

    #[sqlx::test(migrations = "./migrations")]
    async fn a_query_returns_matching_transactions_oldest_first(pool: SqlitePool) {
        let found = on_seeded(&pool, |ledger| ledger.transactions(CARD))
            .await
            .expect("the query runs");
        assert_eq!(
            found.iter().map(|t| t.date).collect::<Vec<_>>(),
            vec![date(2026, 12, 3), date(2026, 12, 5)]
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_elided_leg_carries_its_derived_amount(pool: SqlitePool) {
        let found = on_seeded(&pool, |ledger| ledger.transactions("date:2026-12-03"))
            .await
            .expect("the query runs");
        let legs: Vec<_> = found
            .iter()
            .flat_map(|t| &t.postings)
            .map(|p| (p.account.as_str(), p.amount.clone(), p.derived))
            .collect();
        assert_eq!(
            legs,
            vec![
                (
                    "Liabilities:Card",
                    Some(Amount::new(dec!(-30.00), "AUD")),
                    false
                ),
                ("Expenses:Food", Some(Amount::new(dec!(30.00), "AUD")), true),
            ]
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn matched_postings_name_the_legs_the_query_held_on(pool: SqlitePool) {
        let found = on_seeded(&pool, |ledger| ledger.transactions(CARD))
            .await
            .expect("the query runs");
        for transaction in &found {
            let card: Vec<PostingId> = transaction
                .postings
                .iter()
                .filter(|p| p.account == "Liabilities:Card")
                .map(|p| p.id.clone())
                .collect();
            assert_eq!(transaction.matched_postings, card);
        }
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_query_that_does_not_parse_is_invalid_query(pool: SqlitePool) {
        let error = on_seeded(&pool, |ledger| ledger.transactions("account:>x"))
            .await
            .expect_err("the query is refused");
        assert!(
            matches!(error, LedgerError::InvalidQuery(ref message) if !message.is_empty()),
            "{error:?}"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_elided_leg_over_two_commodities_has_no_amount(pool: SqlitePool) {
        let reader = seeded(&pool).await;
        post_card(
            &reader,
            date(2026, 12, 7),
            &[(dec!(-20.00), "USD"), (dec!(-5.00), "AUD")],
        )
        .await;

        let found = on_reader(reader, |ledger| ledger.transactions("date:2026-12-07"))
            .await
            .expect("the query runs");
        let food: Vec<_> = found
            .iter()
            .flat_map(|t| &t.postings)
            .filter(|p| p.account == "Expenses:Food")
            .map(|p| (p.amount.clone(), p.derived))
            .collect();
        assert_eq!(food, vec![(None, false)]);
    }

    fn aud_on(day: Date, value: Decimal) -> DatedBalance {
        DatedBalance::builder()
            .date(day)
            .amounts(vec![Amount::new(value, "AUD")])
            .build()
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn balances_answer_each_date_in_order(pool: SqlitePool) {
        let days = [date(2026, 12, 4), date(2026, 12, 2)];
        let balances = on_seeded(&pool, move |ledger| {
            ledger.balances("Liabilities:Card", &days, false)
        })
        .await;
        assert_eq!(
            balances,
            Ok(vec![
                aud_on(date(2026, 12, 4), dec!(-30.00)),
                aud_on(date(2026, 12, 2), dec!(0.00)),
            ])
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn balances_on_unsorted_and_repeated_dates_match_each_date_alone(pool: SqlitePool) {
        let reader = seeded(&pool).await;
        // The card's AUD balance is zero from the 7th until the 9th.
        for (day, value) in [(7, dec!(42.50)), (9, dec!(-8.00))] {
            post_card(&reader, date(2026, 12, day), &[(value, "AUD")]).await;
        }
        let days = [9, 4, 31, 3, 7, 4, 2, 5, 9].map(|day| date(2026, 12, day));
        let card = account_id(&reader, "Liabilities:Card").await;
        let mut expected = Vec::new();
        for day in days {
            let alone = reader.balances.balance_as_of(&card, "AUD", day).await;
            expected.push(aud_on(day, alone.expect("a balance").value()));
        }

        let balances = on_reader(reader, move |ledger| {
            ledger.balances("Liabilities:Card", &days, false)
        })
        .await;

        assert_eq!(balances, Ok(expected));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_balance_counts_an_elided_leg(pool: SqlitePool) {
        let day = date(2026, 12, 5);
        let balances = on_seeded(&pool, move |ledger| {
            ledger.balances("Expenses:Food", &[day], false)
        })
        .await;
        assert_eq!(balances, Ok(vec![aud_on(day, dec!(42.50))]));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_subtree_balance_adds_descendants(pool: SqlitePool) {
        let day = date(2026, 12, 5);
        let balances = on_seeded(&pool, move |ledger| {
            ledger.balances("Liabilities", &[day], true)
        })
        .await;
        assert_eq!(balances, Ok(vec![aud_on(day, dec!(-42.50))]));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_balance_includes_commodities_the_account_does_not_list(pool: SqlitePool) {
        let reader = seeded(&pool).await;
        for (day, value, code) in [
            (date(2026, 12, 4), dec!(-20.00), "USD"),
            (date(2026, 12, 4), dec!(-5.00), "CHF"),
            (date(2026, 12, 5), dec!(5.00), "CHF"),
        ] {
            post_card(&reader, day, &[(value, code)]).await;
        }

        let days = [date(2026, 12, 5), date(2026, 12, 3)];
        let balances = on_reader(reader, move |ledger| {
            ledger.balances("Liabilities:Card", &days, false)
        })
        .await;
        let on = |day: Date, aud: Decimal, usd: Decimal| {
            DatedBalance::builder()
                .date(day)
                .amounts(vec![
                    Amount::new(aud, "AUD"),
                    Amount::new(dec!(0), "CHF"),
                    Amount::new(usd, "USD"),
                ])
                .build()
        };
        assert_eq!(
            balances,
            Ok(vec![
                on(date(2026, 12, 5), dec!(-42.50), dec!(-20.00)),
                on(date(2026, 12, 3), dec!(-30.00), dec!(0)),
            ])
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_unknown_account_is_named(pool: SqlitePool) {
        let balances = on_seeded(&pool, |ledger| {
            ledger.balances("Assets:Nope", &[date(2026, 12, 5)], false)
        })
        .await;
        assert_eq!(
            balances,
            Err(LedgerError::UnknownAccount("Assets:Nope".into()))
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn accounts_and_tags_cross_as_colon_paths(pool: SqlitePool) {
        let (accounts, tags, tagged) = on_seeded(&pool, |ledger| {
            Ok((
                ledger.accounts()?,
                ledger.tags()?,
                ledger.transactions("tag:alex")?,
            ))
        })
        .await
        .expect("the reads succeed");

        assert_eq!(
            accounts.iter().map(|a| a.path.as_str()).collect::<Vec<_>>(),
            vec![
                "Assets",
                "Assets:Bank",
                "Expenses",
                "Expenses:Food",
                "Liabilities",
                "Liabilities:Card",
            ]
        );
        let bank = accounts.get(1).expect("Assets:Bank");
        assert_eq!(
            bank,
            &LedgerAccount::builder()
                .id(bank.id.clone())
                .path("Assets:Bank")
                .account_type(AccountType::Asset)
                .tags(vec!["bank:offset".into()])
                .commodities(vec![CommodityCode::new("AUD")])
                .archived(true)
                .build()
        );
        assert_eq!(tags, vec!["alex", "bank", "bank:offset"]);
        assert_eq!(
            tagged
                .iter()
                .map(|t| (t.tags.clone(), t.metadata.clone()))
                .collect::<Vec<_>>(),
            vec![(
                vec!["alex".to_owned()],
                vec![RawMetaEntry::account_path(
                    MetaKey::new("repaid-from").expect("a valid key"),
                    "Assets:Bank"
                )]
            )]
        );
    }
}
