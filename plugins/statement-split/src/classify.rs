//! What a transaction does to the card.

use std::collections::HashMap;

use bc_sdk::Decimal;
use bc_sdk::report::AccountType;
use bc_sdk::report::Posting;
use bc_sdk::report::Transaction;

use crate::config::Config;

/// What a transaction is to the statement it falls on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Something an owner answers for, a refund or a credit included.
    Purchase,
    /// A repayment drawn at least partly from the funding account.
    Payment,
    /// A repayment from an asset or liability outside the funding account.
    OutsidePayment,
}

/// A transaction with a leg on the card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Classified<'a> {
    /// The transaction.
    pub transaction: &'a Transaction,
    /// What the transaction is.
    pub kind: Kind,
    /// The debt the card legs add, negative for a credit.
    pub card_amount: Decimal,
    /// The card's postings in the report's commodity. Never empty.
    pub card_legs: Vec<&'a Posting>,
    /// The card's postings that `card_amount` leaves out: in another commodity,
    /// with no amount, or too large to add.
    pub foreign_card_legs: Vec<&'a Posting>,
    /// A purchase that reduces the debt and has no posting off the card.
    pub bare_credit: bool,
    /// A purchase or a credit that changes the debt and has postings off the
    /// card, none of them on an income or expense account.
    pub no_expense_leg: bool,
}

/// Works out what `transaction` does to the card, or `None` when it has no
/// card leg in `commodity`.
///
/// An account that `account_types` does not hold is taken as neither an asset
/// nor a liability.
pub fn classify<'a>(
    transaction: &'a Transaction,
    config: &Config,
    commodity: &str,
    account_types: &HashMap<&str, AccountType>,
) -> Option<Classified<'a>> {
    let (on_card, off_card): (Vec<&Posting>, Vec<&Posting>) = transaction
        .postings
        .iter()
        .partition(|posting| posting.account == config.account);
    let mut balance = Decimal::ZERO;
    let (card_legs, foreign_card_legs): (Vec<&Posting>, Vec<&Posting>) =
        on_card.into_iter().partition(|posting| {
            let sum = posting
                .amount
                .as_ref()
                .filter(|amount| amount.commodity == commodity)
                .and_then(|amount| balance.checked_add(amount.value));
            balance = sum.unwrap_or(balance);
            sum.is_some()
        });
    if card_legs.is_empty() {
        return None;
    }
    let card_amount = Decimal::ZERO - balance;

    let is_credit = card_amount < Decimal::ZERO;
    let bare_credit = is_credit && off_card.is_empty();
    let kind = if !is_credit || bare_credit {
        Kind::Purchase
    } else if off_card
        .iter()
        .any(|posting| config.in_funding(&posting.account))
    {
        Kind::Payment
    } else if off_card.iter().all(|posting| {
        matches!(
            account_types.get(posting.account.as_str()),
            Some(AccountType::Asset | AccountType::Liability)
        )
    }) {
        Kind::OutsidePayment
    } else {
        Kind::Purchase
    };

    let no_expense_leg = kind == Kind::Purchase
        && !card_amount.is_zero()
        && !off_card.is_empty()
        && !off_card.iter().any(|posting| {
            matches!(
                account_types.get(posting.account.as_str()),
                Some(AccountType::Income | AccountType::Expense)
            )
        });

    Some(Classified {
        transaction,
        kind,
        card_amount,
        card_legs,
        foreign_card_legs,
        bare_credit,
        no_expense_leg,
    })
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;
    use crate::testing::Tx;
    use crate::testing::account_types;
    use crate::testing::config;
    use crate::testing::tx;

    fn bought() -> Tx {
        tx((2026, 12, 3), "haircut")
    }

    fn classified(transaction: &Transaction) -> Option<Classified<'_>> {
        classify(transaction, &config(), "AUD", &account_types(transaction))
    }

    #[rstest]
    #[case::purchase(&[("Liabilities:Card", "-30.00"), ("Expenses:Hair", "30.00")], Kind::Purchase, "30.00")]
    #[case::refund(&[("Liabilities:Card", "12.00"), ("Expenses:Food", "-12.00")], Kind::Purchase, "-12.00")]
    #[case::uncategorised(&[("Liabilities:Card", "-8.00")], Kind::Purchase, "8.00")]
    #[case::payment(
        &[("Liabilities:Card", "475.00"), ("Assets:Bank:Offset:Alex", "-55.00"), ("Assets:Bank:Offset:Joint", "-420.00")],
        Kind::Payment,
        "-475.00"
    )]
    #[case::outside_payment(&[("Liabilities:Card", "100.00"), ("Assets:Cash", "-100.00")], Kind::OutsidePayment, "-100.00")]
    #[case::credit_partly_from_income(
        &[("Liabilities:Card", "100.00"), ("Assets:Cash", "-90.00"), ("Income:Rewards", "-10.00")],
        Kind::Purchase,
        "-100.00"
    )]
    #[case::two_card_legs(
        &[("Liabilities:Card", "-30.00"), ("Liabilities:Card", "-0.90"), ("Expenses:Hair", "30.90")],
        Kind::Purchase,
        "30.90"
    )]
    #[case::purchase_with_a_funding_leg(
        &[("Liabilities:Card", "-30.00"), ("Assets:Bank:Offset:Alex", "30.00")],
        Kind::Purchase,
        "30.00"
    )]
    #[case::card_legs_that_cancel(&[("Liabilities:Card", "-5.00"), ("Liabilities:Card", "5.00")], Kind::Purchase, "0")]
    fn classify_by_legs(
        #[case] legs: &[(&str, &str)],
        #[case] kind: Kind,
        #[case] card_amount: &str,
    ) {
        let transaction = legs
            .iter()
            .fold(bought(), |built, (account, amount)| {
                built.leg(account, amount)
            })
            .build();

        let found = classified(&transaction).expect("the transaction has a card leg");

        assert_eq!(
            (found.kind, found.card_amount, found.bare_credit),
            (
                kind,
                card_amount.parse().expect("the amount is a decimal"),
                false
            )
        );
    }

    #[rstest]
    #[case::alone(bought().leg("Liabilities:Card", "50.00"))]
    #[case::beside_a_foreign_card_leg(
        bought().leg("Liabilities:Card", "50.00").leg_in("Liabilities:Card", "-33.00", "USD")
    )]
    fn a_credit_with_no_other_leg_is_a_bare_credit(#[case] transaction: Tx) {
        let transaction = transaction.build();

        let found = classified(&transaction).expect("the transaction has a card leg");

        assert_eq!((found.kind, found.bare_credit), (Kind::Purchase, true));
    }

    #[rstest]
    #[case::transfer(&[("Liabilities:Card", "-30.00"), ("Assets:Cash", "30.00")], true)]
    #[case::opening_balance(&[("Liabilities:Card", "-30.00"), ("Equity:Opening", "30.00")], true)]
    #[case::partly_from_elsewhere(
        &[("Liabilities:Card", "-30.00"), ("Assets:Cash", "-10.00"), ("Expenses:Hair", "40.00")],
        false
    )]
    #[case::against_income(&[("Liabilities:Card", "-30.00"), ("Income:Rewards", "30.00")], false)]
    #[case::uncategorised(&[("Liabilities:Card", "-30.00")], false)]
    #[case::opening_credit(&[("Liabilities:Card", "30.00"), ("Equity:Opening", "-30.00")], true)]
    #[case::refund(&[("Liabilities:Card", "30.00"), ("Expenses:Hair", "-30.00")], false)]
    #[case::bare_credit(&[("Liabilities:Card", "30.00")], false)]
    #[case::repayment(&[("Liabilities:Card", "30.00"), ("Assets:Cash", "-30.00")], false)]
    #[case::payment(
        &[("Liabilities:Card", "30.00"), ("Assets:Bank:Offset", "-20.00"), ("Equity:Opening", "-10.00")],
        false
    )]
    fn a_purchase_with_legs_but_none_of_expense_or_income_is_marked(
        #[case] legs: &[(&str, &str)],
        #[case] marked: bool,
    ) {
        let transaction = legs
            .iter()
            .fold(bought(), |built, (account, amount)| {
                built.leg(account, amount)
            })
            .build();

        let found = classified(&transaction).expect("the transaction has a card leg");

        assert_eq!(found.no_expense_leg, marked);
    }

    #[rstest]
    #[case::no_legs(bought())]
    #[case::beneath_the_card(bought().leg("Liabilities:Card:Spare", "-30.00"))]
    #[case::card_leg_in_another_commodity(bought().leg_in("Liabilities:Card", "-30.00", "USD"))]
    #[case::card_leg_without_an_amount(bought().leg_without_amount("Liabilities:Card"))]
    fn a_transaction_without_a_card_leg_is_not_classified(#[case] transaction: Tx) {
        assert_eq!(classified(&transaction.build()), None);
    }

    #[test]
    fn a_card_leg_in_another_commodity_is_set_aside() {
        let transaction = bought()
            .leg("Liabilities:Card", "-30.00")
            .leg_in("Liabilities:Card", "-7.00", "USD")
            .leg_without_amount("Liabilities:Card")
            .leg("Expenses:Hair", "30.00")
            .build();

        let found = classified(&transaction).expect("the transaction has a card leg");

        assert_eq!(found.card_amount, Decimal::from(30));
        assert_eq!(found.card_legs, [&transaction.postings[0]]);
        assert_eq!(
            found.foreign_card_legs,
            [&transaction.postings[1], &transaction.postings[2]]
        );
    }

    #[test]
    fn a_card_leg_too_large_to_add_is_set_aside() {
        let transaction = bought()
            .leg("Liabilities:Card", "-79228162514264337593543950335")
            .leg("Liabilities:Card", "-79228162514264337593543950335")
            .build();

        let found = classified(&transaction).expect("the transaction has a card leg");

        assert_eq!(found.card_amount, Decimal::MAX);
        assert_eq!(found.foreign_card_legs, [&transaction.postings[1]]);
    }
}
