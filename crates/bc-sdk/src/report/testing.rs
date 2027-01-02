//! A fake ledger for a report plugin's own unit tests.

use std::collections::HashMap;

use crate::Date;
use crate::report::Account;
use crate::report::DatedBalance;
use crate::report::Ledger;
use crate::report::LedgerError;
use crate::report::Settings;
use crate::report::Transaction;

/// A [`Ledger`] that answers with what a test registered.
///
/// It does not evaluate the query language: a query returns the transactions
/// registered under the same string. Reading an unregistered query or balance
/// is an error naming it. Accounts and tags are empty until registered.
///
/// # Example
///
/// ```rust
/// use bc_sdk::Date;
/// use bc_sdk::report::Ledger as _;
/// use bc_sdk::report::Settings;
/// use bc_sdk::report::testing::MemoryLedger;
///
/// let settings = Settings::builder()
///     .today(Date::new(2026, 8, 15))
///     .display_commodity("AUD")
///     .financial_year_start_month(7)
///     .financial_year_start_day(1)
///     .build();
/// let ledger = MemoryLedger::new(settings).with_query("tag:alex", vec![]);
/// assert_eq!(ledger.transactions("tag:alex"), Ok(vec![]));
/// ```
#[derive(Debug, Clone)]
pub struct MemoryLedger {
    /// What [`Ledger::settings`] returns.
    settings: Settings,
    /// Transactions by query string.
    queries: HashMap<String, Vec<Transaction>>,
    /// What [`Ledger::accounts`] returns.
    accounts: Vec<Account>,
    /// Balances by account path and `subtree` flag.
    balances: HashMap<(String, bool), Vec<DatedBalance>>,
    /// What [`Ledger::tags`] returns.
    tags: Vec<String>,
}

impl MemoryLedger {
    /// A ledger that holds `settings` and nothing else.
    #[inline]
    #[must_use = "constructs a ledger without reading it"]
    pub fn new(settings: Settings) -> Self {
        Self {
            settings,
            queries: HashMap::new(),
            accounts: Vec::new(),
            balances: HashMap::new(),
            tags: Vec::new(),
        }
    }

    /// Answers `query` with `transactions`.
    #[inline]
    #[must_use = "returns the ledger with the query registered"]
    pub fn with_query(mut self, query: &str, transactions: Vec<Transaction>) -> Self {
        self.queries.insert(query.to_owned(), transactions);
        self
    }

    /// Holds `accounts`, in place of any registered before.
    #[inline]
    #[must_use = "returns the ledger with the accounts registered"]
    pub fn with_accounts(mut self, accounts: Vec<Account>) -> Self {
        self.accounts = accounts;
        self
    }

    /// Answers a read of `account` with the same `subtree` flag from
    /// `balances`, which needs an entry for every date the report asks for.
    #[inline]
    #[must_use = "returns the ledger with the balances registered"]
    pub fn with_balances(
        mut self,
        account: &str,
        subtree: bool,
        balances: Vec<DatedBalance>,
    ) -> Self {
        self.balances
            .insert((account.to_owned(), subtree), balances);
        self
    }

    /// Holds `tags`, in place of any registered before.
    #[inline]
    #[must_use = "returns the ledger with the tags registered"]
    pub fn with_tags(mut self, tags: Vec<String>) -> Self {
        self.tags = tags;
        self
    }
}

impl Ledger for MemoryLedger {
    #[inline]
    fn transactions(&self, query: &str) -> Result<Vec<Transaction>, LedgerError> {
        self.queries.get(query).cloned().ok_or_else(|| {
            LedgerError::Other(format!(
                "MemoryLedger: no result registered for query `{query}`"
            ))
        })
    }

    #[inline]
    fn accounts(&self) -> Result<Vec<Account>, LedgerError> {
        Ok(self.accounts.clone())
    }

    #[inline]
    fn balances(
        &self,
        account: &str,
        dates: &[Date],
        subtree: bool,
    ) -> Result<Vec<DatedBalance>, LedgerError> {
        let registered = self
            .balances
            .get(&(account.to_owned(), subtree))
            .ok_or_else(|| {
                LedgerError::Other(format!(
                    "MemoryLedger: no balances registered for `{account}` (subtree: {subtree})"
                ))
            })?;
        dates
            .iter()
            .map(|date| {
                registered
                    .iter()
                    .find(|balance| balance.date == *date)
                    .cloned()
                    .ok_or_else(|| {
                        let Date { year, month, day } = date;
                        LedgerError::Other(format!(
                            "MemoryLedger: no balance registered for `{account}` on \
                             {year:04}-{month:02}-{day:02} (subtree: {subtree})"
                        ))
                    })
            })
            .collect()
    }

    #[inline]
    fn tags(&self) -> Result<Vec<String>, LedgerError> {
        Ok(self.tags.clone())
    }

    #[inline]
    fn settings(&self) -> Settings {
        self.settings.clone()
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal_macros::dec;

    use super::*;
    use crate::Amount;
    use crate::Reconciliation;
    use crate::report::Posting;

    fn settings() -> Settings {
        Settings::builder()
            .today(Date::new(2026, 8, 15))
            .display_commodity("AUD")
            .financial_year_start_month(7)
            .financial_year_start_day(1)
            .build()
    }

    fn purchase() -> Transaction {
        Transaction::builder()
            .id("transaction_1")
            .date(Date::new(2026, 8, 1))
            .description("Supermarket")
            .reconciliation(Reconciliation::Unreconciled)
            .postings(vec![
                Posting::builder()
                    .id("posting_1")
                    .account("Liabilities:Card")
                    .amount(Amount::new(dec!(-20.00), "AUD"))
                    .build(),
            ])
            .build()
    }

    fn balance(day: u8) -> DatedBalance {
        DatedBalance::builder()
            .date(Date::new(2026, 8, day))
            .amounts(vec![Amount::new(day.into(), "AUD")])
            .build()
    }

    #[test]
    fn a_registered_query_returns_its_transactions() {
        let ledger =
            MemoryLedger::new(settings()).with_query("account:=Liabilities:Card", vec![purchase()]);
        assert_eq!(
            ledger.transactions("account:=Liabilities:Card"),
            Ok(vec![purchase()])
        );
    }

    #[test]
    fn an_unregistered_query_is_an_error_naming_it() {
        let ledger = MemoryLedger::new(settings());
        assert_eq!(
            ledger.transactions("tag:alex"),
            Err(LedgerError::Other(
                "MemoryLedger: no result registered for query `tag:alex`".into()
            )),
        );
    }

    #[rstest]
    #[case::in_the_order_asked(true, &[3, 1], Ok(vec![balance(3), balance(1)]))]
    #[case::unregistered_date(true, &[1, 4], Err(
        "MemoryLedger: no balance registered for `Assets:Bank` on 2026-08-04 (subtree: true)"
    ))]
    #[case::unregistered_subtree(false, &[1], Err(
        "MemoryLedger: no balances registered for `Assets:Bank` (subtree: false)"
    ))]
    #[case::unregistered_without_dates(false, &[], Err(
        "MemoryLedger: no balances registered for `Assets:Bank` (subtree: false)"
    ))]
    fn balances_answer_the_dates_asked_for(
        #[case] subtree: bool,
        #[case] days: &[u8],
        #[case] expected: Result<Vec<DatedBalance>, &str>,
    ) {
        let ledger = MemoryLedger::new(settings()).with_balances(
            "Assets:Bank",
            true,
            vec![balance(1), balance(2), balance(3)],
        );
        let dates: Vec<Date> = days.iter().map(|day| Date::new(2026, 8, *day)).collect();
        assert_eq!(
            ledger.balances("Assets:Bank", &dates, subtree),
            expected.map_err(|message| LedgerError::Other(message.to_owned()))
        );
    }
}
