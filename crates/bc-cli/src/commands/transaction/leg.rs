//! Text form of a posting leg in messages and `transaction list`, in
//! Beancount form: `2 AAPL {105 AUD, 2024-03-01, "lot-a"} @ 150 AUD`.

use bc_api::Amount;
use bc_api::Cost;
use bc_api::Quote;

/// Renders a leg in Beancount form: `4.00 USD @@ 6.37 AUD`,
/// `2 AAPL {105 AUD, 2024-03-01, "lot-a"} @ 150 AUD`.
///
/// # Arguments
///
/// * `amount` - The leg's stated amount.
/// * `cost` - Its cost basis, if any.
/// * `price` - Its price, if any.
#[must_use = "returns the leg's Beancount text without printing it"]
pub fn render_leg(amount: &Amount, cost: Option<&Cost>, price: Option<&Quote>) -> String {
    let mut out = render_amount(amount);
    if let Some(lot) = cost {
        let mut parts = vec![render_amount(lot.basis.amount())];
        parts.extend(lot.date.map(|date| date.to_string()));
        parts.extend(lot.label.as_ref().map(|label| format!("\"{label}\"")));
        let (open, close) = if lot.basis.is_total() {
            ("{{", "}}")
        } else {
            ("{", "}")
        };
        out = format!("{out} {open}{}{close}", parts.join(", "));
    }
    if let Some(quote) = price {
        let marker = if quote.is_total() { "@@" } else { "@" };
        out = format!("{out} {marker} {}", render_amount(quote.amount()));
    }
    out
}

/// `VALUE CODE`, as `tx list` has always printed an amount.
fn render_amount(amount: &Amount) -> String {
    format!("{} {}", amount.value, amount.currency_code)
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_api::Amount;
    use bc_api::Cost;
    use bc_api::Quote;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;

    use super::render_leg;

    fn aud(value: Decimal) -> Amount {
        Amount::new(value, "AUD")
    }

    #[rstest]
    #[case::bare(aud(dec!(50.00)), None, None, "50.00 AUD")]
    #[case::total_price(
        Amount::new(dec!(4.00), "USD"),
        None,
        Some(Quote::Total(aud(dec!(6.37)))),
        "4.00 USD @@ 6.37 AUD"
    )]
    #[case::lot_and_price(
        Amount::new(dec!(2), "AAPL"),
        Some(Cost::new(
            Quote::PerUnit(aud(dec!(105))),
            Some(date(2024, 3, 1)),
            Some("lot-a".to_owned()),
        )),
        Some(Quote::PerUnit(aud(dec!(150)))),
        "2 AAPL {105 AUD, 2024-03-01, \"lot-a\"} @ 150 AUD"
    )]
    #[case::total_cost(
        Amount::new(dec!(2), "AAPL"),
        Some(Cost::new(Quote::Total(aud(dec!(210))), None, None)),
        None,
        "2 AAPL {{210 AUD}}"
    )]
    fn renders_in_beancount_form(
        #[case] amount: Amount,
        #[case] cost: Option<Cost>,
        #[case] price: Option<Quote>,
        #[case] expected: &str,
    ) {
        assert_eq!(render_leg(&amount, cost.as_ref(), price.as_ref()), expected);
    }
}
