//! Conversions of what the host's `ledger` import answers.

use crate::__bindings::borrow_checker::sdk::types::MetaEntry as WitMetaEntry;
use crate::__report_bindings::borrow_checker::sdk::ledger as wit;
use crate::Amount;
use crate::Cost;
use crate::ExportError;
use crate::MetaEntry;
use crate::Quote;
use crate::report::Account;
use crate::report::AccountType;
use crate::report::DatedBalance;
use crate::report::LedgerError;
use crate::report::Posting;
use crate::report::Settings;
use crate::report::Transaction;

/// Converts a failure the host answers with.
pub(in crate::report) fn error(error: wit::LedgerError) -> LedgerError {
    match error {
        wit::LedgerError::InvalidQuery(message) => LedgerError::InvalidQuery(message),
        wit::LedgerError::UnknownAccount(path) => LedgerError::UnknownAccount(path),
        wit::LedgerError::Other(message) => LedgerError::Other(message),
    }
}

/// Restates the failure of a value conversion shared with the exporter.
fn malformed(error: ExportError) -> LedgerError {
    LedgerError::Other(match error {
        ExportError::Other(message) => message,
        other @ (ExportError::Unsupported | ExportError::Unspellable(_)) => other.to_string(),
    })
}

/// Converts a metadata list.
fn metadata(entries: Vec<WitMetaEntry>) -> Result<Vec<MetaEntry>, LedgerError> {
    entries
        .into_iter()
        .map(|entry| MetaEntry::try_from(entry).map_err(malformed))
        .collect()
}

/// Converts a posting.
fn posting(p: wit::Posting) -> Result<Posting, LedgerError> {
    Ok(Posting {
        id: p.id,
        account: p.account,
        amount: p
            .amount
            .map(Amount::try_from)
            .transpose()
            .map_err(malformed)?,
        derived: p.derived,
        tags: p.tags,
        metadata: metadata(p.metadata)?,
        price: p
            .price
            .map(Quote::try_from)
            .transpose()
            .map_err(malformed)?,
        cost: p.cost.map(Cost::try_from).transpose().map_err(malformed)?,
        spread_from: p.spread_from.map(Into::into),
        spread_until: p.spread_until.map(Into::into),
    })
}

/// Converts a transaction.
pub(in crate::report) fn transaction(t: wit::Transaction) -> Result<Transaction, LedgerError> {
    Ok(Transaction {
        id: t.id,
        date: t.date.into(),
        description: t.description,
        reconciliation: t.reconciliation.into(),
        tags: t.tags,
        metadata: metadata(t.metadata)?,
        reverses: t.reverses,
        postings: t
            .postings
            .into_iter()
            .map(posting)
            .collect::<Result<_, _>>()?,
        matched_postings: t.matched_postings,
    })
}

/// Converts an account.
pub(in crate::report) fn account(a: wit::Account) -> Account {
    Account {
        id: a.id,
        path: a.path,
        account_type: match a.account_type {
            wit::AccountType::Asset => AccountType::Asset,
            wit::AccountType::Liability => AccountType::Liability,
            wit::AccountType::Equity => AccountType::Equity,
            wit::AccountType::Income => AccountType::Income,
            wit::AccountType::Expense => AccountType::Expense,
        },
        tags: a.tags,
        commodities: a.commodities,
        opened_on: a.opened_on.map(Into::into),
        closed_on: a.closed_on.map(Into::into),
        archived: a.archived,
    }
}

/// Converts a dated balance.
pub(in crate::report) fn dated_balance(b: wit::DatedBalance) -> Result<DatedBalance, LedgerError> {
    Ok(DatedBalance {
        date: b.date.into(),
        amounts: b
            .amounts
            .into_iter()
            .map(|amount| Amount::try_from(amount).map_err(malformed))
            .collect::<Result<_, _>>()?,
    })
}

/// Converts the settings.
pub(in crate::report) fn settings(s: wit::LedgerSettings) -> Settings {
    Settings {
        today: s.today.into(),
        display_commodity: s.display_commodity,
        financial_year_start_month: s.financial_year_start_month,
        financial_year_start_day: s.financial_year_start_day,
        fortnightly_anchor: s.fortnightly_anchor.map(Into::into),
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal_macros::dec;

    use super::*;
    use crate::__bindings::borrow_checker::sdk::types::Amount as WitAmount;
    use crate::__bindings::borrow_checker::sdk::types::Cost as WitCost;
    use crate::__bindings::borrow_checker::sdk::types::Quote as WitQuote;
    use crate::__bindings::borrow_checker::sdk::types::Reconciliation as WitReconciliation;
    use crate::Date;
    use crate::Reconciliation;

    fn wit_amount(value: &str, commodity: &str) -> WitAmount {
        WitAmount {
            value: value.into(),
            commodity: commodity.into(),
        }
    }

    fn wire(value: &str) -> wit::Transaction {
        wit::Transaction {
            id: "transaction_2".into(),
            date: Date::new(2026, 8, 1).into(),
            description: "Refund".into(),
            reconciliation: WitReconciliation::Flagged,
            tags: vec!["person:alex".into()],
            metadata: vec![MetaEntry::text("payee", "Supermarket").into()],
            reverses: Some("transaction_1".into()),
            postings: vec![wit::Posting {
                id: "posting_1".into(),
                account: "Liabilities:Card".into(),
                amount: Some(wit_amount(value, "AUD")),
                derived: true,
                tags: vec![],
                metadata: vec![],
                price: Some(WitQuote::PerUnit(wit_amount("1.50", "USD"))),
                cost: Some(WitCost {
                    basis: WitQuote::Total(wit_amount("25.00", "EUR")),
                    date: Some(Date::new(2026, 7, 30).into()),
                    label: Some("lot-a".into()),
                }),
                spread_from: Some(Date::new(2026, 8, 1).into()),
                spread_until: Some(Date::new(2026, 8, 31).into()),
            }],
            matched_postings: vec!["posting_1".into()],
        }
    }

    #[test]
    fn a_transaction_converts_from_the_wire() {
        assert_eq!(
            transaction(wire("20.00")),
            Ok(Transaction::builder()
                .id("transaction_2")
                .date(Date::new(2026, 8, 1))
                .description("Refund")
                .reconciliation(Reconciliation::Flagged)
                .tags(vec!["person:alex".into()])
                .metadata(vec![MetaEntry::text("payee", "Supermarket")])
                .reverses("transaction_1")
                .postings(vec![
                    Posting::builder()
                        .id("posting_1")
                        .account("Liabilities:Card")
                        .amount(Amount::new(dec!(20.00), "AUD"))
                        .derived(true)
                        .price(Quote::PerUnit(Amount::new(dec!(1.50), "USD")))
                        .cost(
                            Cost::builder()
                                .basis(Quote::Total(Amount::new(dec!(25.00), "EUR")))
                                .date(Date::new(2026, 7, 30))
                                .label("lot-a")
                                .build(),
                        )
                        .spread_from(Date::new(2026, 8, 1))
                        .spread_until(Date::new(2026, 8, 31))
                        .build(),
                ])
                .matched_postings(vec!["posting_1".into()])
                .build())
        );
    }

    #[test]
    fn a_malformed_amount_is_an_error_naming_it() {
        assert!(matches!(
            transaction(wire("twenty")),
            Err(LedgerError::Other(message)) if message.starts_with("`twenty` is not a decimal")
        ));
    }

    #[test]
    fn a_dated_balance_converts_from_the_wire() {
        let wire = wit::DatedBalance {
            date: Date::new(2026, 8, 31).into(),
            amounts: vec![wit_amount("20.00", "AUD"), wit_amount("3", "USD")],
        };
        assert_eq!(
            dated_balance(wire),
            Ok(DatedBalance::builder()
                .date(Date::new(2026, 8, 31))
                .amounts(vec![
                    Amount::new(dec!(20.00), "AUD"),
                    Amount::new(dec!(3), "USD"),
                ])
                .build())
        );
    }

    #[rstest]
    #[case::invalid_query(
        wit::LedgerError::InvalidQuery("q".into()),
        LedgerError::InvalidQuery("q".into())
    )]
    #[case::unknown_account(
        wit::LedgerError::UnknownAccount("a".into()),
        LedgerError::UnknownAccount("a".into())
    )]
    #[case::other(wit::LedgerError::Other("o".into()), LedgerError::Other("o".into()))]
    fn a_failure_converts_from_the_wire(
        #[case] wire: wit::LedgerError,
        #[case] expected: LedgerError,
    ) {
        assert_eq!(error(wire), expected);
    }

    #[test]
    fn an_account_converts_from_the_wire() {
        let wire = wit::Account {
            id: "account_1".into(),
            path: "Assets:Bank:Offset".into(),
            account_type: wit::AccountType::Asset,
            tags: vec!["person:alex".into()],
            commodities: vec!["AUD".into()],
            opened_on: Some(Date::new(2025, 1, 2).into()),
            closed_on: Some(Date::new(2026, 3, 4).into()),
            archived: true,
        };
        assert_eq!(
            account(wire),
            Account::builder()
                .id("account_1")
                .path("Assets:Bank:Offset")
                .account_type(AccountType::Asset)
                .tags(vec!["person:alex".into()])
                .commodities(vec!["AUD".into()])
                .opened_on(Date::new(2025, 1, 2))
                .closed_on(Date::new(2026, 3, 4))
                .archived(true)
                .build()
        );
    }

    #[test]
    fn settings_convert_from_the_wire() {
        let wire = wit::LedgerSettings {
            today: Date::new(2026, 8, 15).into(),
            display_commodity: "AUD".into(),
            financial_year_start_month: 7,
            financial_year_start_day: 1,
            fortnightly_anchor: Some(Date::new(2026, 1, 5).into()),
        };
        assert_eq!(
            settings(wire),
            Settings::builder()
                .today(Date::new(2026, 8, 15))
                .display_commodity("AUD")
                .financial_year_start_month(7)
                .financial_year_start_day(1)
                .fortnightly_anchor(Date::new(2026, 1, 5))
                .build()
        );
    }
}
