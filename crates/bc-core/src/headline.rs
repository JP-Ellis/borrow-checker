//! The amounts and price a register row leads with.

use bc_models::AccountId;
use bc_models::Amount;
use bc_models::AmountError;
use bc_models::Quote;
use bc_models::Transaction;

use crate::residual::Residual;
use crate::residual::residual_of_postings;

/// What a transaction moved on a set of accounts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Headline {
    /// The net of the accounts' legs, one entry per commodity in the order
    /// each first appears. A commodity whose legs cancel keeps a zero entry.
    /// Empty when no leg on the accounts carries an amount.
    pub amounts: Vec<Amount>,
    /// The price of the only leg behind `amounts`, if there is exactly one
    /// and it carries a price.
    pub price: Option<Quote>,
}

impl Headline {
    /// Nets the legs of `tx` on `scope`, per commodity.
    ///
    /// An elided leg takes its residual. It takes nothing when the residual
    /// is not attributable to it.
    ///
    /// # Arguments
    ///
    /// * `tx` - The transaction.
    /// * `scope` - The viewed account, or its subtree with roll-up on.
    ///
    /// # Errors
    ///
    /// Returns [`AmountError::Overflow`] if a commodity's net exceeds
    /// [`rust_decimal::Decimal`]'s range.
    pub(crate) fn of(tx: &Transaction, scope: &[AccountId]) -> Result<Self, AmountError> {
        let residual: Vec<Amount> = match residual_of_postings(tx.postings()) {
            Ok(Residual::Attributable(balances)) => balances
                .iter()
                .map(|(code, value)| Amount::new(value, code))
                .collect(),
            Ok(Residual::NotElided | Residual::Ambiguous) | Err(_) => Vec::new(),
        };
        let mut amounts: Vec<Amount> = Vec::new();
        let mut prices = Vec::new();
        for posting in tx
            .postings()
            .iter()
            .filter(|p| scope.contains(p.account_id()))
        {
            let carried = posting
                .amount()
                .map_or(residual.as_slice(), core::slice::from_ref);
            if carried.is_empty() {
                continue;
            }
            prices.push(posting.price());
            for amount in carried {
                add(&mut amounts, amount)?;
            }
        }
        let price = match *prices.as_slice() {
            [only] => only.cloned(),
            _ => None,
        };
        Ok(Self { amounts, price })
    }
}

/// Adds `amount` to its commodity's entry in `nets`, or appends one.
fn add(nets: &mut Vec<Amount>, amount: &Amount) -> Result<(), AmountError> {
    match nets
        .iter_mut()
        .find(|net| net.commodity() == amount.commodity())
    {
        Some(net) => {
            let value = net
                .value()
                .checked_add(amount.value())
                .ok_or(AmountError::Overflow)?;
            *net = Amount::new(value, amount.commodity().clone());
        }
        None => nets.push(amount.clone()),
    }
    Ok(())
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_models::Posting;
    use bc_models::PostingId;
    use bc_models::Reconciliation;
    use bc_models::TransactionId;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;

    use super::*;

    /// One leg: its account's name, and its amount unless elided.
    type Leg = (
        &'static str,
        Option<(Decimal, &'static str)>,
        Option<Decimal>,
    );

    /// A stated leg without a price.
    const fn leg(account: &'static str, value: Decimal, code: &'static str) -> Leg {
        (account, Some((value, code)), None)
    }

    /// A stated USD leg with a total price in AUD.
    const fn priced(account: &'static str, value: Decimal, total: Decimal) -> Leg {
        (account, Some((value, "USD")), Some(total))
    }

    /// A leg whose amount is elided.
    const fn elided(account: &'static str) -> Leg {
        (account, None, None)
    }

    /// The headline of a transaction with `legs`, seen from `scope`.
    fn headline(legs: &[Leg], scope: &[&str]) -> Headline {
        let mut ids: Vec<(&str, AccountId)> = Vec::new();
        let mut id_of = |name: &'static str| {
            if let Some((_, id)) = ids.iter().find(|(held, _)| *held == name) {
                return id.clone();
            }
            let id = AccountId::new();
            ids.push((name, id.clone()));
            id
        };
        let postings = legs
            .iter()
            .map(|&(account, amount, total)| {
                Posting::builder()
                    .id(PostingId::new())
                    .account_id(id_of(account))
                    .maybe_amount(amount.map(|(value, code)| Amount::new(value, code)))
                    .maybe_price(total.map(total_aud))
                    .build()
            })
            .collect::<Vec<_>>();
        let tx = Transaction::builder()
            .id(TransactionId::new())
            .date(jiff::civil::date(2026, 4, 30))
            .description("")
            .postings(postings)
            .reconciliation(Reconciliation::Unreconciled)
            .created_at(jiff::Timestamp::UNIX_EPOCH)
            .build();
        let accounts: Vec<AccountId> = ids
            .into_iter()
            .filter(|(name, _)| scope.contains(name))
            .map(|(_, id)| id)
            .collect();
        Headline::of(&tx, &accounts).expect("in range")
    }

    /// A total price in AUD.
    fn total_aud(value: Decimal) -> Quote {
        Quote::Total(Amount::new(value, "AUD"))
    }

    #[rstest]
    #[case::one_leg(
        &[leg("checking", dec!(-84.20), "AUD"), leg("groceries", dec!(84.20), "AUD")],
        &["checking"],
        &[(dec!(-84.20), "AUD")],
    )]
    #[case::rolled_up_legs_net(
        &[
            leg("savings", dec!(-84.20), "AUD"),
            leg("holiday", dec!(20.00), "AUD"),
            leg("groceries", dec!(64.20), "AUD"),
        ],
        &["offset", "savings", "holiday"],
        &[(dec!(-64.20), "AUD")],
    )]
    #[case::each_commodity_nets_separately(
        &[
            leg("cash-aud", dec!(-100.00), "AUD"),
            leg("cash-usd", dec!(65.00), "USD"),
            leg("fees", dec!(1.00), "AUD"),
            leg("cash-aud", dec!(0.50), "AUD"),
        ],
        &["cash-aud", "cash-usd"],
        &[(dec!(-99.50), "AUD"), (dec!(65.00), "USD")],
    )]
    #[case::priced_fx_transfer_between_children_is_not_summed(
        &[leg("cash-aud", dec!(-6.37), "AUD"), priced("cash-usd", dec!(4.00), dec!(6.37))],
        &["cash-aud", "cash-usd"],
        &[(dec!(-6.37), "AUD"), (dec!(4.00), "USD")],
    )]
    #[case::transfer_between_children_nets_to_zero(
        &[leg("savings", dec!(-50.00), "AUD"), leg("holiday", dec!(50.00), "AUD")],
        &["savings", "holiday"],
        &[(dec!(0.00), "AUD")],
    )]
    #[case::elided_leg_takes_its_residual(
        &[leg("groceries", dec!(84.20), "AUD"), elided("checking")],
        &["checking"],
        &[(dec!(-84.20), "AUD")],
    )]
    #[case::elided_leg_takes_every_commodity(
        &[leg("groceries", dec!(6.37), "AUD"), leg("travel", dec!(4.00), "USD"), elided("checking")],
        &["checking"],
        &[(dec!(-6.37), "AUD"), (dec!(-4.00), "USD")],
    )]
    #[case::two_elided_legs_take_nothing(
        &[elided("checking"), elided("groceries")],
        &["checking"],
        &[],
    )]
    #[case::account_without_a_leg(
        &[leg("checking", dec!(-84.20), "AUD")],
        &["savings"],
        &[],
    )]
    fn amounts_net_the_scope_per_commodity(
        #[case] legs: &[Leg],
        #[case] scope: &[&str],
        #[case] nets: &[(Decimal, &str)],
    ) {
        let expected: Vec<Amount> = nets
            .iter()
            .map(|&(value, code)| Amount::new(value, code))
            .collect();
        assert_eq!(headline(legs, scope).amounts, expected);
    }

    #[rstest]
    #[case::one_priced_leg(
        &[priced("usd", dec!(4.00), dec!(6.37)), leg("aud", dec!(-6.37), "AUD")],
        &["usd"],
        Some(dec!(6.37)),
    )]
    #[case::the_unpriced_side(
        &[priced("usd", dec!(4.00), dec!(6.37)), leg("aud", dec!(-6.37), "AUD")],
        &["aud"],
        None,
    )]
    #[case::several_legs_sum(
        &[
            priced("usd", dec!(4.00), dec!(6.37)),
            priced("usd", dec!(1.00), dec!(1.59)),
            leg("aud", dec!(-7.96), "AUD"),
        ],
        &["usd"],
        None,
    )]
    #[case::an_elided_leg_shares_the_account(
        &[
            priced("usd", dec!(4.00), dec!(6.37)),
            elided("usd"),
            leg("aud", dec!(-7.37), "AUD"),
        ],
        &["usd"],
        None,
    )]
    fn price_shows_for_a_single_leg(
        #[case] legs: &[Leg],
        #[case] scope: &[&str],
        #[case] expected: Option<Decimal>,
    ) {
        assert_eq!(headline(legs, scope).price, expected.map(total_aud));
    }
}
