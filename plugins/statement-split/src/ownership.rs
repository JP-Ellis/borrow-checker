//! Who answers for a purchase.

use std::collections::BTreeSet;

use bc_sdk::Decimal;
use bc_sdk::report::Posting;

use crate::classify::Classified;
use crate::config::Config;
use crate::config::Owner;

/// Who takes a share of a purchase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnerRef {
    /// The owner at this index of the config's `owners`.
    Named(usize),
    /// Nobody, because the tags name owners that contradict each other.
    Conflict,
}

/// Something a reader should know about how a purchase was attributed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnershipNote {
    /// The purchase was divided by its tagged postings.
    Shared,
    /// Some posting names an owner, but the postings do not divide the card
    /// amount or only some card legs name one. The default owner takes all of
    /// it.
    NotDivisible,
    /// The purchase has a posting in the funding account.
    TouchesFunding,
}

/// The attribution of one purchase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ownership {
    /// Each owner once, with what they take. Never empty.
    pub shares: Vec<(OwnerRef, Decimal)>,
    /// What a reader should know about the attribution.
    pub notes: Vec<OwnershipNote>,
}

/// Divides a purchase's card amount between owners. The shares always sum to
/// `card_amount`.
pub fn owners_of(purchase: &Classified<'_>, config: &Config, commodity: &str) -> Ownership {
    let transaction = purchase.transaction;
    let card_amount = purchase.card_amount;
    let default = index_of(config.default_owner(), config);

    let mut notes = Vec::new();
    if transaction
        .postings
        .iter()
        .any(|posting| config.in_funding(&posting.account))
    {
        notes.push(OwnershipNote::TouchesFunding);
    }

    let by_card_legs: Vec<BTreeSet<usize>> = purchase
        .card_legs
        .iter()
        .map(|posting| named_by(&posting.tags, config))
        .collect();
    let others: Vec<(&Posting, BTreeSet<usize>)> = transaction
        .postings
        .iter()
        .filter(|posting| {
            !purchase.card_legs.contains(posting) && !config.in_funding(&posting.account)
        })
        .map(|posting| (posting, named_by(&posting.tags, config)))
        .collect();

    // The card legs are the whole purchase, so an owner that every one of them
    // names is as good as named by the transaction.
    let on_card: BTreeSet<usize> = by_card_legs.iter().flatten().copied().collect();
    let mut by_transaction = named_by(&transaction.tags, config);
    if !by_transaction.is_empty() || by_card_legs.iter().all(|named| !named.is_empty()) {
        by_transaction.extend(&on_card);
    }

    let conflict = by_transaction.len() > 1
        || on_card.len() > 1
        || others.iter().any(|(_, named)| {
            named.len() > 1 || (!by_transaction.is_empty() && !named.is_subset(&by_transaction))
        });
    let shares = if conflict {
        vec![(OwnerRef::Conflict, card_amount)]
    } else if let Some(owner) = by_transaction.first() {
        vec![(OwnerRef::Named(*owner), card_amount)]
    } else if on_card.is_empty() && others.iter().all(|(_, named)| named.is_empty()) {
        vec![(OwnerRef::Named(default), card_amount)]
    } else if on_card.is_empty()
        && let Some(shares) = divide(card_amount, &others, default, commodity)
    {
        notes.push(OwnershipNote::Shared);
        shares
    } else {
        notes.push(OwnershipNote::NotDivisible);
        vec![(OwnerRef::Named(default), card_amount)]
    };
    Ownership { shares, notes }
}

/// Gives each posting's amount to the owner it names, or to `default`, or
/// returns `None` when the postings are not parts that make up `card_amount`.
fn divide(
    card_amount: Decimal,
    postings: &[(&Posting, BTreeSet<usize>)],
    default: usize,
    commodity: &str,
) -> Option<Vec<(OwnerRef, Decimal)>> {
    let mut shares: Vec<(OwnerRef, Decimal)> = Vec::new();
    let mut total = Decimal::ZERO;
    for (posting, named) in postings {
        let amount = posting
            .amount
            .as_ref()
            .filter(|amount| amount.commodity == commodity)?
            .value;
        if amount.is_zero() {
            continue;
        }
        if amount.is_sign_negative() != card_amount.is_sign_negative() {
            return None;
        }
        total = total.checked_add(amount)?;
        let owner = OwnerRef::Named(named.first().copied().unwrap_or(default));
        match shares.iter_mut().find(|(existing, _)| *existing == owner) {
            Some((_, share)) => *share += amount,
            None => shares.push((owner, amount)),
        }
    }
    (total == card_amount && !shares.is_empty()).then_some(shares)
}

/// The distinct owners that `tags` name.
fn named_by(tags: &[String], config: &Config) -> BTreeSet<usize> {
    tags.iter()
        .filter_map(|tag| config.owner_of_tag(tag))
        .map(|owner| index_of(owner, config))
        .collect()
}

/// Where `owner` stands in the config's `owners`.
fn index_of(owner: &Owner, config: &Config) -> usize {
    config
        .owners
        .iter()
        .position(|candidate| candidate == owner)
        .expect("the owner comes from this config")
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;
    use crate::classify::classify;
    use crate::testing::Tx;
    use crate::testing::account_types;
    use crate::testing::config;
    use crate::testing::tx;

    fn decimal(text: &str) -> Decimal {
        text.parse().expect("the amount is a decimal")
    }

    /// A purchase that adds `card_amount` to the card, with no other leg yet.
    fn bought(card_amount: &str) -> Tx {
        tx((2026, 12, 3), "shop").leg("Liabilities:Card", &(-decimal(card_amount)).to_string())
    }

    /// The purchase's shares by owner label, and its notes.
    fn attributed(purchase: Tx) -> (Vec<(String, Decimal)>, Vec<OwnershipNote>) {
        let config = config();
        let transaction = purchase.build();
        let classified = classify(&transaction, &config, "AUD", &account_types(&transaction))
            .expect("the transaction has a card leg");
        let Ownership { shares, notes } = owners_of(&classified, &config, "AUD");

        assert_eq!(
            shares.iter().map(|(_, share)| share).sum::<Decimal>(),
            classified.card_amount,
            "the shares sum to the card amount"
        );
        let shares = shares
            .into_iter()
            .map(|(owner, share)| {
                let label = match owner {
                    OwnerRef::Named(index) => config.owners[index].label.clone(),
                    OwnerRef::Conflict => "Conflict".to_owned(),
                };
                (label, share)
            })
            .collect();
        (shares, notes)
    }

    fn shares(expected: &[(&str, &str)]) -> Vec<(String, Decimal)> {
        expected
            .iter()
            .map(|(label, share)| ((*label).to_owned(), decimal(share)))
            .collect()
    }

    #[rstest]
    #[case::untagged("200.00", &[], &[("Expenses:Food", "200.00", "")], &[("Joint", "200.00")], &[])]
    #[case::transaction_tag("30.00", &["alex"], &[("Expenses:Hair", "30.00", "")], &[("Alex", "30.00")], &[])]
    #[case::child_tag("40.00", &["alex:gift"], &[("Expenses:Gifts", "40.00", "")], &[("Alex", "40.00")], &[])]
    #[case::two_tags_one_owner("40.00", &["alex", "alex:gift"], &[("Expenses:Gifts", "40.00", "")], &[("Alex", "40.00")], &[])]
    #[case::uncategorised("8.00", &[], &[], &[("Joint", "8.00")], &[])]
    #[case::uncategorised_tagged("60.00", &["sam"], &[], &[("Sam", "60.00")], &[])]
    #[case::shared_by_legs(
        "400.00",
        &[],
        &[("Expenses:House", "346.00", ""), ("Expenses:House", "27.00", "alex"), ("Expenses:Office", "27.00", "sam")],
        &[("Joint", "346.00"), ("Alex", "27.00"), ("Sam", "27.00")],
        &[OwnershipNote::Shared]
    )]
    #[case::shared_by_legs_of_one_owner(
        "50.00",
        &[],
        &[("Expenses:Hair", "20.00", "alex"), ("Expenses:Food", "25.00", ""), ("Expenses:Gifts", "5.00", "alex:gift")],
        &[("Alex", "25.00"), ("Joint", "25.00")],
        &[OwnershipNote::Shared]
    )]
    #[case::shared_refund(
        "-50.00",
        &[],
        &[("Expenses:Hair", "-20.00", "alex"), ("Expenses:Food", "-30.00", "")],
        &[("Alex", "-20.00"), ("Joint", "-30.00")],
        &[OwnershipNote::Shared]
    )]
    #[case::shared_with_a_zero_leg(
        "30.00",
        &[],
        &[("Expenses:Hair", "30.00", "alex"), ("Expenses:Fees", "0.00", "")],
        &[("Alex", "30.00")],
        &[OwnershipNote::Shared]
    )]
    #[case::part_paid_elsewhere(
        "60.00",
        &[],
        &[("Expenses:Hair", "100.00", "alex"), ("Assets:Cash", "-40.00", "")],
        &[("Joint", "60.00")],
        &[OwnershipNote::NotDivisible]
    )]
    #[case::legs_short_of_card("30.00", &[], &[("Expenses:Hair", "20.00", "alex")], &[("Joint", "30.00")], &[OwnershipNote::NotDivisible])]
    #[case::nothing_to_divide("0.00", &[], &[("Expenses:Hair", "0.00", "alex")], &[("Joint", "0.00")], &[OwnershipNote::NotDivisible])]
    #[case::two_owners_on_transaction("50.00", &["alex", "sam"], &[("Expenses:Food", "50.00", "")], &[("Conflict", "50.00")], &[])]
    #[case::two_owners_on_posting("50.00", &[], &[("Expenses:Food", "50.00", "alex sam")], &[("Conflict", "50.00")], &[])]
    #[case::posting_disagrees_with_transaction("50.00", &["alex"], &[("Expenses:Food", "50.00", "sam")], &[("Conflict", "50.00")], &[])]
    #[case::posting_agrees_with_transaction("50.00", &["alex"], &[("Expenses:Food", "50.00", "alex")], &[("Alex", "50.00")], &[])]
    #[case::refund_to_owner("-60.00", &["sam"], &[("Expenses:Wax", "-60.00", "")], &[("Sam", "-60.00")], &[])]
    fn owners_of_a_purchase(
        #[case] card_amount: &str,
        #[case] tags: &[&str],
        #[case] legs: &[(&str, &str, &str)],
        #[case] expected: &[(&str, &str)],
        #[case] notes: &[OwnershipNote],
    ) {
        let tagged = tags
            .iter()
            .fold(bought(card_amount), |built, tag| built.tag(tag));
        let purchase = legs
            .iter()
            .fold(tagged, |built, (account, amount, leg_tags)| {
                leg_tags
                    .split_whitespace()
                    .fold(built.leg(account, amount), |leg, tag| leg.leg_tag(tag))
            });

        assert_eq!(attributed(purchase), (shares(expected), notes.to_vec()));
    }

    #[rstest]
    #[case::beside_an_untagged_leg(
        bought("30.00").leg_tag("alex").leg("Expenses:Hair", "30.00"),
        "Alex",
        &[]
    )]
    #[case::beside_a_leg_of_the_same_owner(
        bought("30.00").leg_tag("alex").leg("Expenses:Hair", "30.00").leg_tag("alex:gift"),
        "Alex",
        &[]
    )]
    #[case::beside_a_leg_of_another_owner(
        bought("30.00").leg_tag("sam").leg("Expenses:Hair", "30.00").leg_tag("alex"),
        "Conflict",
        &[]
    )]
    #[case::against_the_transaction(
        bought("30.00").leg_tag("sam").leg("Expenses:Hair", "30.00").tag("alex"),
        "Conflict",
        &[]
    )]
    #[case::on_every_card_leg(
        bought("29.00").leg_tag("alex").leg("Liabilities:Card", "-1.00").leg_tag("alex"),
        "Alex",
        &[]
    )]
    #[case::on_some_card_legs(
        bought("29.00").leg_tag("alex").leg("Liabilities:Card", "-1.00").leg("Expenses:Hair", "30.00"),
        "Joint",
        &[OwnershipNote::NotDivisible]
    )]
    #[case::on_card_legs_of_two_owners(
        bought("29.00").leg_tag("alex").leg("Liabilities:Card", "-1.00").leg_tag("sam"),
        "Conflict",
        &[]
    )]
    fn an_owner_tag_on_the_card_leg_speaks_for_the_purchase(
        #[case] purchase: Tx,
        #[case] owner: &str,
        #[case] notes: &[OwnershipNote],
    ) {
        assert_eq!(
            attributed(purchase),
            (shares(&[(owner, "30.00")]), notes.to_vec())
        );
    }

    #[test]
    fn a_purchase_with_a_funding_leg_is_noted() {
        let purchase = bought("30.00")
            .leg("Expenses:Hair", "30.00")
            .leg_tag("alex")
            .leg("Assets:Bank:Offset:Sam", "-10.00")
            .leg_tag("sam")
            .leg("Assets:Bank:Offset:Joint", "10.00");

        assert_eq!(
            attributed(purchase),
            (
                shares(&[("Alex", "30.00")]),
                vec![OwnershipNote::TouchesFunding, OwnershipNote::Shared]
            )
        );
    }

    #[rstest]
    #[case::in_another_commodity(
        bought("30.00").leg_in("Expenses:Hair", "30.00", "USD").leg_tag("alex")
    )]
    #[case::beside_legs_that_sum(
        bought("30.00")
            .leg("Expenses:Hair", "30.00")
            .leg_tag("alex")
            .leg_in("Expenses:Fees", "1.00", "USD")
    )]
    #[case::without_an_amount(
        bought("30.00")
            .leg("Expenses:Hair", "30.00")
            .leg_tag("alex")
            .leg_without_amount("Expenses:Fees")
    )]
    #[case::too_large_to_add(
        bought("30.00")
            .leg("Expenses:Hair", "79228162514264337593543950335")
            .leg_tag("alex")
            .leg("Expenses:Fees", "79228162514264337593543950335")
    )]
    fn legs_that_cannot_be_added_up_are_not_divisible(#[case] purchase: Tx) {
        assert_eq!(
            attributed(purchase),
            (
                shares(&[("Joint", "30.00")]),
                vec![OwnershipNote::NotDivisible]
            )
        );
    }
}
