//! The transaction editor's arithmetic: what each leg's text reads as, and
//! what the draft balances to.
//!
//! [`settle`] answers both at once, so the hints under the typing and the
//! amounts that are saved come from one reading.

use bc_api::Amount;
use bc_api::CommodityInfo;
use bc_api::Cost;
use bc_api::Quote;
use bc_query::currency::MarkerError;
use bc_query::currency::split_marked_amount;
use rust_decimal::Decimal;
#[cfg(target_arch = "wasm32")]
use serde::Serialize;
#[cfg(target_arch = "wasm32")]
use tsify::Tsify;

use crate::cost::lift_cost_block;
use crate::money::leading_marker_guess;
use crate::money::parse_marked_amount;

/// One leg of a draft, as the editor holds it.
#[derive(Clone, Debug)]
#[expect(
    clippy::exhaustive_structs,
    reason = "each user interface builds one from its row"
)]
pub struct Leg<'a> {
    /// The amount box's text; blank leaves the amount to be inferred.
    pub amount: &'a str,
    /// The currency of a number typed without a marker; blank requires one.
    pub currency: &'a str,
    /// The cost basis, or why its editor's text is not one.
    pub cost: Result<Option<Cost>, String>,
}

/// What one leg reads as.
///
/// `weight` is what a stated leg counts for in the balance, and is `null` when
/// it overflows. `units` is what an invalid leg's amount box reads as when only
/// the cost is at fault. It is for display and must not be saved.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(target_arch = "wasm32", derive(Serialize, Tsify))]
#[cfg_attr(
    target_arch = "wasm32",
    serde(tag = "state", rename_all = "snake_case")
)]
#[expect(
    clippy::exhaustive_enums,
    reason = "each user interface matches every state"
)]
pub enum SettledLeg {
    /// The amount box is blank, so the leg takes what balances the others.
    Elided {
        /// The cost basis, if any.
        #[cfg_attr(target_arch = "wasm32", tsify(type = "Cost | null"))]
        cost: Option<Cost>,
    },
    /// Every field reads.
    Stated {
        /// The units.
        #[cfg_attr(target_arch = "wasm32", tsify(type = "Amount"))]
        amount: Amount,
        /// The price typed after `@` or `@@`, if any.
        #[cfg_attr(target_arch = "wasm32", tsify(type = "Quote | null"))]
        price: Option<Quote>,
        /// The cost basis, if any.
        #[cfg_attr(target_arch = "wasm32", tsify(type = "Cost | null"))]
        cost: Option<Cost>,
        /// What the leg counts for in the balance: its cost, else its price,
        /// else its units. `null` when that overflows.
        #[cfg_attr(target_arch = "wasm32", tsify(type = "Amount | null"))]
        weight: Option<Amount>,
    },
    /// A field does not read, so the leg cannot be saved.
    Invalid {
        /// The field at fault. A cost is reported before an amount.
        field: LegField,
        /// The reason, worded for the user.
        error: String,
        /// The units, when only the cost is at fault. For display only.
        #[cfg_attr(target_arch = "wasm32", tsify(type = "Amount | null"))]
        units: Option<Amount>,
    },
}

impl SettledLeg {
    /// The units typed, or `None` when there are none or they do not read.
    #[must_use = "returns the leg's units and changes nothing"]
    pub fn units(&self) -> Option<&Amount> {
        match self {
            Self::Elided { .. } => None,
            Self::Stated { amount, .. } => Some(amount),
            Self::Invalid { units, .. } => units.as_ref(),
        }
    }
}

/// A text field of a leg.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(target_arch = "wasm32", derive(Serialize, Tsify))]
#[cfg_attr(target_arch = "wasm32", serde(rename_all = "snake_case"))]
#[expect(
    clippy::exhaustive_enums,
    reason = "each user interface matches every field"
)]
pub enum LegField {
    /// The amount box, which also holds the price.
    Amount,
    /// The cost editor.
    Cost,
}

/// What a draft balances to.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(target_arch = "wasm32", derive(Serialize, Tsify))]
#[cfg_attr(
    target_arch = "wasm32",
    serde(tag = "state", rename_all = "snake_case")
)]
#[expect(
    clippy::exhaustive_enums,
    reason = "each user interface matches every state"
)]
pub enum BalanceState {
    /// The stated legs net to zero. An elided leg, if there is one, takes
    /// nothing.
    Balanced,
    /// One leg is elided and takes `remainder`.
    Inferred {
        /// What the elided leg takes, one amount per commodity in first-seen
        /// order. Never empty and never holds a zero.
        #[cfg_attr(target_arch = "wasm32", tsify(type = "Amount[]"))]
        remainder: Vec<Amount>,
    },
    /// Every leg is stated and they do not net to zero. It saves with a warning.
    Unbalanced {
        /// The non-zero net per commodity (positive means a surplus), in
        /// first-seen order. Never empty and never holds a zero.
        #[cfg_attr(target_arch = "wasm32", tsify(type = "Amount[]"))]
        delta: Vec<Amount>,
    },
    /// Two or more legs are elided, so none can be inferred. It cannot be saved.
    Ambiguous,
    /// A leg does not read, or its weight overflows. It cannot be saved.
    Invalid,
    /// No leg states an amount. It cannot be saved.
    Empty,
}

/// A draft's legs as they read, and their balance.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(target_arch = "wasm32", derive(Serialize, Tsify))]
#[non_exhaustive]
pub struct Settled {
    /// One entry per leg, in the order given.
    pub legs: Vec<SettledLeg>,
    /// What the legs balance to.
    pub balance: BalanceState,
}

/// Returns whether amount-box text leaves the amount to be inferred.
#[must_use = "returns whether the amount is left to be inferred"]
pub fn is_elided(amount: &str) -> bool {
    amount.trim().is_empty()
}

/// The amount-box text of a stored amount and price, which [`settle`] reads
/// back: `USD 4.00 @@ AUD 6.37`.
#[must_use = "returns the text without displaying it"]
pub fn amount_text(amount: &Amount, price: Option<&Quote>) -> String {
    let units = format!("{} {}", amount.currency_code, amount.value);
    let Some(quote) = price else {
        return units;
    };
    let marker = if quote.is_total() { "@@" } else { "@" };
    let per = quote.amount();
    format!("{units} {marker} {} {}", per.currency_code, per.value)
}

/// Reads every leg of a draft and derives its balance.
///
/// Mirrors `bc_models::Transaction::balanced`: two or more elided legs are
/// ambiguous, one takes the remainder, and otherwise the legs must net to zero.
/// Totals are the per-commodity sums of each leg's weight, so a priced leg
/// lands in its price commodity.
///
/// # Arguments
///
/// * `legs` - The draft's legs.
/// * `currencies` - The set of known commodities used to resolve markers.
///
/// # Returns
///
/// Each leg as it reads, and the balance.
#[must_use = "returns the reading; the draft is unchanged"]
pub fn settle(legs: &[Leg<'_>], currencies: &[CommodityInfo]) -> Settled {
    let settled: Vec<SettledLeg> = legs.iter().map(|leg| settle_leg(leg, currencies)).collect();
    let elided = legs.iter().filter(|leg| is_elided(leg.amount)).count();
    let balance = balance(&settled, elided);
    Settled {
        legs: settled,
        balance,
    }
}

/// Reads one leg, as [`settle`] does.
///
/// # Arguments
///
/// * `leg` - The leg.
/// * `currencies` - The set of known commodities used to resolve markers.
#[must_use = "returns the reading; the draft is unchanged"]
pub fn settle_leg(leg: &Leg<'_>, currencies: &[CommodityInfo]) -> SettledLeg {
    let cost = match &leg.cost {
        Ok(cost) => cost.clone(),
        Err(error) => {
            return SettledLeg::Invalid {
                field: LegField::Cost,
                error: error.clone(),
                units: parse_box(leg, currencies)
                    .ok()
                    .map(|parsed| Amount::new(parsed.value, parsed.code)),
            };
        }
    };
    if is_elided(leg.amount) {
        return SettledLeg::Elided { cost };
    }
    match parse_box(leg, currencies) {
        Ok(ParsedLeg { value, code, price }) => {
            let amount = Amount::new(value, code);
            let weight = match cost.as_ref().map(|c| &c.basis).or(price.as_ref()) {
                Some(quote) => quote.weigh(value),
                None => Some(amount.clone()),
            };
            SettledLeg::Stated {
                amount,
                price,
                cost,
                weight,
            }
        }
        Err(error) => SettledLeg::Invalid {
            field: LegField::Amount,
            error,
            units: None,
        },
    }
}

/// Derives the balance of `legs`, of which `elided` have a blank amount box.
fn balance(legs: &[SettledLeg], elided: usize) -> BalanceState {
    if elided >= 2 {
        return BalanceState::Ambiguous;
    }
    // Per-commodity running totals in first-seen order, mirroring `Balances`.
    let mut totals: Vec<(&str, Decimal)> = Vec::new();
    for leg in legs {
        let w = match leg {
            SettledLeg::Elided { .. } => continue,
            SettledLeg::Stated {
                weight: Some(weight),
                ..
            } => weight,
            SettledLeg::Stated { weight: None, .. } | SettledLeg::Invalid { .. } => {
                return BalanceState::Invalid;
            }
        };
        match totals.iter_mut().find(|(c, _)| *c == w.currency_code) {
            Some((_, running)) => *running = running.saturating_add(w.value),
            None => totals.push((&w.currency_code, w.value)),
        }
    }
    if totals.is_empty() {
        return BalanceState::Empty;
    }
    let net = totals.into_iter().filter(|(_, v)| !v.is_zero());
    if elided == 1 {
        let remainder: Vec<Amount> = net
            .map(|(code, v)| Amount::new(Decimal::ZERO.saturating_sub(v), code))
            .collect();
        if remainder.is_empty() {
            BalanceState::Balanced
        } else {
            BalanceState::Inferred { remainder }
        }
    } else {
        let delta: Vec<Amount> = net.map(|(code, v)| Amount::new(v, code)).collect();
        if delta.is_empty() {
            BalanceState::Balanced
        } else {
            BalanceState::Unbalanced { delta }
        }
    }
}

// MARK: Amount box

/// Parses a leg's amount box, reading a bare number in the leg's currency.
///
/// A marker in the box wins. A box without one (`12.50`, `-5 @ A$3`) is read as
/// if prefixed with the leg's currency; a blank currency keeps [`parse_leg`]'s
/// missing-marker error.
///
/// # Errors
///
/// The [`parse_leg`] message.
fn parse_box(leg: &Leg<'_>, currencies: &[CommodityInfo]) -> Result<ParsedLeg, String> {
    let code = leg.currency.trim();
    let units = leg.amount.split('@').next().unwrap_or_default();
    let is_unmarked = split_marked_amount(currencies, units) == Err(MarkerError::Missing)
        && leading_marker_guess(leg.amount).is_none();
    if is_unmarked && !code.is_empty() {
        parse_leg(currencies, &format!("{code} {}", leg.amount.trim()))
    } else {
        parse_leg(currencies, leg.amount)
    }
}

/// A parsed amount box: units, their currency, and an optional price.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ParsedLeg {
    /// The units, signed.
    value: Decimal,
    /// Canonical currency code of the units.
    code: String,
    /// Price annotation (`@` per unit, `@@` total), if typed.
    price: Option<Quote>,
}

/// Parses the amount box: a marked amount, then optionally `@@` or `@` and
/// a second marked amount.
///
/// Requires a resolvable currency marker on each amount (`$100`, `AUD 100`,
/// `100 AUD`); a bare number is an error. The numeric parts may carry
/// comma or space grouping. A cost block is never accepted here — the cost chip
/// is its only editor.
///
/// # Arguments
///
/// * `currencies` - The set of known commodities to match against.
/// * `input` - The raw amount-box text.
///
/// # Returns
///
/// The parsed units and price.
///
/// # Errors
///
/// Returns a human-readable message when a marker is missing/unknown/ambiguous,
/// a number does not parse, the price is negative or missing after `@`, the
/// text holds a cost block (naming what is wrong with a malformed one), or
/// anything follows the price.
fn parse_leg(currencies: &[CommodityInfo], input: &str) -> Result<ParsedLeg, String> {
    if let Some(lifted) = lift_cost_block(input) {
        // A well-formed block is lifted into the chip as it is typed, so one
        // that reaches here is malformed, or sits in a buffer seeded with it.
        return Err(lifted
            .err()
            .unwrap_or_else(|| "set the cost with the { cost chip".to_owned()));
    }
    let (units_text, price_part) = match input.split_once("@@") {
        Some((u, rest)) => (u, Some((true, rest))),
        None => match input.split_once('@') {
            Some((u, rest)) => (u, Some((false, rest))),
            None => (input, None),
        },
    };
    let (value, code) = parse_marked_amount(currencies, units_text)?;
    let price = match price_part {
        None => None,
        Some((is_total, rest)) => {
            if rest.trim().is_empty() {
                return Err("price needs an amount (e.g. @ A$300)".to_owned());
            }
            if let Some(at) = rest.find('@') {
                #[expect(
                    clippy::string_slice,
                    reason = "`at` is the byte index of an ASCII '@'"
                )]
                let tail = rest[at..].trim();
                return Err(format!("unexpected '{tail}' after the price"));
            }
            let (p_value, p_code) = parse_marked_amount(currencies, rest)?;
            if p_value.is_sign_negative() {
                return Err("negative price not allowed".to_owned());
            }
            let amount = Amount::new(p_value, p_code);
            Some(if is_total {
                Quote::Total(amount)
            } else {
                Quote::PerUnit(amount)
            })
        }
    };
    Ok(ParsedLeg { value, code, price })
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    fn commodity(code: &str, symbol: Option<&str>, decimals: u8, is_iso: bool) -> CommodityInfo {
        CommodityInfo::new(
            code,
            code,
            symbol.map(str::to_owned),
            vec![],
            decimals,
            is_iso,
            false,
        )
    }

    fn registry() -> Vec<CommodityInfo> {
        vec![commodity("AUD", Some("A$"), 2, true)]
    }

    fn registry_multi() -> Vec<CommodityInfo> {
        let mut r = registry();
        r.push(commodity("USD", Some("US$"), 2, true));
        r
    }

    /// Adds a non-ISO commodity with no symbol.
    fn registry_shares() -> Vec<CommodityInfo> {
        let mut r = registry();
        r.push(commodity("AAPL", None, 0, false));
        r
    }

    fn leg<'a>(amount: &'a str, currency: &'a str) -> Leg<'a> {
        Leg {
            amount,
            currency,
            cost: Ok(None),
        }
    }

    fn costed<'a>(amount: &'a str, currency: &'a str, cost: Cost) -> Leg<'a> {
        Leg {
            cost: Ok(Some(cost)),
            ..leg(amount, currency)
        }
    }

    fn aud(cents: i64) -> Amount {
        Amount::new(Decimal::new(cents, 2), "AUD")
    }

    fn per_unit_aud(cents: i64) -> Quote {
        Quote::PerUnit(aud(cents))
    }

    fn weight(leg: &Leg<'_>) -> Option<Amount> {
        match settle_leg(leg, &registry_shares()) {
            SettledLeg::Stated { weight, .. } => weight,
            SettledLeg::Elided { .. } | SettledLeg::Invalid { .. } => None,
        }
    }

    #[test]
    fn a_priced_costed_split_settles_its_legs_and_its_elided_leg() {
        let cost = Cost::new(per_unit_aud(10_500), None, None);
        let settled = settle(
            &[
                costed("AAPL -20 @ A$1,150.00", "AAPL", cost.clone()),
                leg("23,000.00", "AUD"),
                leg("A$9.95", "AUD"),
                leg("", "AUD"),
            ],
            &registry_shares(),
        );
        assert_eq!(
            settled,
            Settled {
                legs: vec![
                    SettledLeg::Stated {
                        amount: Amount::new(Decimal::new(-20, 0), "AAPL"),
                        price: Some(per_unit_aud(115_000)),
                        cost: Some(cost),
                        weight: Some(aud(-210_000)),
                    },
                    SettledLeg::Stated {
                        amount: aud(2_300_000),
                        price: None,
                        cost: None,
                        weight: Some(aud(2_300_000)),
                    },
                    SettledLeg::Stated {
                        amount: aud(995),
                        price: None,
                        cost: None,
                        weight: Some(aud(995)),
                    },
                    SettledLeg::Elided { cost: None },
                ],
                balance: BalanceState::Inferred {
                    remainder: vec![aud(-2_090_995)]
                },
            }
        );
    }

    #[rstest]
    #[case::glued_marker("A$1,234.50")]
    #[case::code("AUD 1,234.50")]
    #[case::trailing_code("1,234.50 AUD")]
    #[case::bare("1,234.50")]
    #[case::bare_with_spaces("1 234.50")]
    #[case::bare_with_no_break_space("1\u{a0}234.50")]
    fn a_pasted_thousands_separator_keeps_the_value(#[case] text: &str) {
        let settled = settle_leg(&leg(text, "AUD"), &registry());
        assert_eq!(settled.units(), Some(&aud(123_450)));
    }

    #[rstest]
    #[case::formatted_negative("\u{2212}A$1,234.50")]
    #[case::bare_formatted_negative("\u{2212}1,234.50")]
    #[case::separator_alone(",")]
    #[case::marker_alone("A$")]
    #[case::price_alone("@ A$3")]
    fn text_without_a_readable_number_is_an_error(#[case] text: &str) {
        let settled = settle(&[leg(text, "AUD"), leg("A$5", "AUD")], &registry());
        assert!(
            matches!(
                settled.legs.first(),
                Some(SettledLeg::Invalid {
                    field: LegField::Amount,
                    units: None,
                    ..
                })
            ),
            "{settled:?}"
        );
        assert_eq!(settled.balance, BalanceState::Invalid);
    }

    #[rstest]
    #[case::bare("1,50")]
    #[case::bare_leading_comma(",50")]
    #[case::marked("A$1,50")]
    #[case::price("AAPL 2 @ A$1,50")]
    #[case::price_of_bare_units("2 @ A$1,50")]
    fn a_decimal_comma_is_refused_and_an_elided_leg_infers_nothing(#[case] text: &str) {
        let settled = settle(
            &[leg(text, "AUD"), leg("A$5", "AUD"), leg("", "AUD")],
            &registry_shares(),
        );
        assert_eq!(
            settled,
            Settled {
                legs: vec![
                    SettledLeg::Invalid {
                        field: LegField::Amount,
                        error: "amount needs a decimal point (e.g. 1.50)".to_owned(),
                        units: None,
                    },
                    SettledLeg::Stated {
                        amount: aud(500),
                        price: None,
                        cost: None,
                        weight: Some(aud(500)),
                    },
                    SettledLeg::Elided { cost: None },
                ],
                balance: BalanceState::Invalid,
            }
        );
    }

    #[rstest]
    #[case::one(&["", "A$-5"], BalanceState::Inferred { remainder: vec![aud(500)] })]
    #[case::blank_space(&["  ", "A$-5"], BalanceState::Inferred { remainder: vec![aud(500)] })]
    #[case::a_second(&["", ""], BalanceState::Ambiguous)]
    #[case::the_only(&[""], BalanceState::Empty)]
    fn a_cleared_amount_is_elided_and_the_balance_says_so(
        #[case] amounts: &[&str],
        #[case] expected: BalanceState,
    ) {
        let legs: Vec<Leg<'_>> = amounts.iter().map(|text| leg(text, "AUD")).collect();
        let settled = settle(&legs, &registry());
        assert_eq!(
            settled.legs.first(),
            Some(&SettledLeg::Elided { cost: None })
        );
        assert_eq!(settled.balance, expected);
    }

    #[rstest]
    #[case::cost(
        "AAPL 2",
        Some(10_500),
        Some(Amount::new(Decimal::new(21_000, 2), "AUD"))
    )]
    #[case::price("AAPL -2 @ A$150", None, Some(Amount::new(Decimal::new(-300, 0), "AUD")))]
    #[case::units("AAPL 2", None, Some(Amount::new(Decimal::TWO, "AAPL")))]
    #[case::elided("", Some(10_500), None)]
    fn leg_weight_prefers_cost_then_price_then_units(
        #[case] amount: &str,
        #[case] cost_cents: Option<i64>,
        #[case] expected: Option<Amount>,
    ) {
        let mut input = leg(amount, "AAPL");
        input.cost = Ok(cost_cents.map(|cents| Cost::new(per_unit_aud(cents), None, None)));
        assert_eq!(weight(&input), expected);
    }

    #[test]
    fn an_unreadable_cost_invalidates_a_leg_whose_amount_reads() {
        let error = "unknown currency 'X$'".to_owned();
        let bad = Leg {
            cost: Err(error.clone()),
            ..leg("AUD 1.00", "AUD")
        };
        let settled = settle(&[bad, leg("AUD -1.00", "AUD")], &registry());
        assert_eq!(
            settled.legs.first(),
            Some(&SettledLeg::Invalid {
                field: LegField::Cost,
                error,
                units: Some(aud(100)),
            })
        );
        assert_eq!(settled.balance, BalanceState::Invalid);
    }

    #[rstest]
    #[case::plain(None, "USD 4.00")]
    #[case::per_unit(Some(per_unit_aud(159)), "USD 4.00 @ AUD 1.59")]
    #[case::total(Some(Quote::Total(aud(637))), "USD 4.00 @@ AUD 6.37")]
    fn amount_text_reads_back(#[case] price: Option<Quote>, #[case] text: &str) {
        let units = Amount::new(Decimal::new(400, 2), "USD");
        assert_eq!(amount_text(&units, price.as_ref()), text);
        let parsed = parse_leg(&registry_multi(), text).expect("parses");
        assert_eq!(
            (Amount::new(parsed.value, parsed.code), parsed.price),
            (units, price)
        );
    }

    #[rstest]
    #[case::bare_takes_the_leg_currency("12.50", "AUD", Ok((Decimal::new(1250, 2), "AUD")))]
    #[case::bare_negative("-5", "AUD", Ok((Decimal::new(-5, 0), "AUD")))]
    #[case::marker_wins("US$5", "AUD", Ok((Decimal::new(5, 0), "USD")))]
    #[case::empty_currency_still_errors("12.50", "", Err("amount needs a currency (e.g. A$100)"))]
    #[case::unknown_marker_keeps_its_error("X$5", "AUD", Err("unknown currency 'X$'"))]
    fn parse_box_falls_back_to_the_leg_currency(
        #[case] amount: &str,
        #[case] currency: &str,
        #[case] expected: Result<(Decimal, &str), &str>,
    ) {
        let parsed =
            parse_box(&leg(amount, currency), &registry_multi()).map(|l| (l.value, l.code));
        assert_eq!(
            parsed,
            expected
                .map(|(v, c)| (v, c.to_owned()))
                .map_err(ToOwned::to_owned)
        );
    }

    #[test]
    #[expect(
        clippy::assertions_on_result_states,
        reason = "unwrap_err is banned in tests by config; is_err is the correct check here"
    )]
    fn parse_amount_handles_sign_commas_spaces() {
        assert_eq!(
            parse_leg(&registry(), "AUD -1,234.50").map(|l| l.value),
            Ok(Decimal::new(-123_450, 2))
        );
        assert_eq!(
            parse_leg(&registry(), "AUD 8420.00").map(|l| l.value),
            Ok(Decimal::new(842_000, 2))
        );
        assert!(parse_leg(&registry(), "").is_err());
        assert!(parse_leg(&registry(), "abc").is_err());
    }

    #[test]
    #[expect(
        clippy::assertions_on_result_states,
        reason = "is_err is the correct check for the missing-marker case"
    )]
    fn parse_amount_requires_marker() {
        assert!(parse_leg(&registry(), "100").is_err());
        assert_eq!(
            parse_leg(&registry(), "A$100").map(|l| (l.value, l.code)),
            Ok((Decimal::new(100, 0), "AUD".to_owned()))
        );
    }

    #[test]
    fn parse_leg_plain_amount_has_no_price() {
        let leg = parse_leg(&registry(), "AUD -1,234.50").expect("parses");
        assert_eq!(leg.value, Decimal::new(-123_450, 2));
        assert_eq!(leg.code, "AUD");
        assert_eq!(leg.price, None);
    }

    #[test]
    fn parse_leg_reads_a_total_price() {
        let leg = parse_leg(&registry_multi(), "US$4.00 @@ A$6.37").expect("parses");
        assert_eq!(leg.code, "USD");
        assert_eq!(
            leg.price,
            Some(Quote::Total(Amount::new(Decimal::new(637, 2), "AUD")))
        );
    }

    #[test]
    fn parse_leg_reads_a_per_unit_price() {
        let leg = parse_leg(&registry_multi(), "USD 4.00 @ AUD 1.59").expect("parses");
        assert_eq!(leg.price, Some(per_unit_aud(159)));
    }

    #[rstest]
    #[case::negative_price("US$4.00 @@ A$-6.37", "negative price not allowed")]
    #[case::missing_price_total("US$4.00 @@", "price needs an amount (e.g. @ A$300)")]
    #[case::missing_price_unit("US$4.00 @ ", "price needs an amount (e.g. @ A$300)")]
    #[case::cost_block("AAPL 2 {A$105}", "set the cost with the { cost chip")]
    #[case::unclosed_cost_block("AAPL 2 {A$105", "cost block needs a closing }")]
    #[case::two_prices("US$4.00 @ A$1.59 @ A$2", "unexpected '@ A$2' after the price")]
    #[case::unknown_price_marker("US$4.00 @@ X$6.37", "unknown currency 'X$'")]
    #[case::bare_price("US$4.00 @@ 6.37", "amount needs a currency (e.g. A$100)")]
    fn parse_leg_errors(#[case] input: &str, #[case] message: &str) {
        assert_eq!(parse_leg(&registry_multi(), input), Err(message.to_owned()));
    }

    #[test]
    fn parse_leg_registered_marker_alone_is_missing_amount_not_unknown() {
        // "AAPL" typed alone (mid-edit, no number yet) is a registered marker,
        // unlike the genuinely unregistered "X$" in `case::unknown_price_marker`
        // above — both fall through `split_marked_amount` to the same
        // `MarkerError::Missing`, but only the unregistered one should be
        // reported as an unknown currency.
        assert_eq!(
            parse_leg(&registry_shares(), "AAPL"),
            Err("amount needs a currency (e.g. A$100)".to_owned())
        );
    }

    #[test]
    fn balance_fx_shape_weighs_at_price() {
        let s = settle(
            &[leg("US$4.00 @@ A$6.37", "USD"), leg("A$-6.37", "AUD")],
            &registry_multi(),
        )
        .balance;
        assert_eq!(s, BalanceState::Balanced);
    }

    #[test]
    fn balance_crypto_shape_infers_gains_in_price_commodity() {
        let mut r = registry();
        r.push(CommodityInfo::new(
            "c8",
            "ETH",
            None,
            vec![],
            8,
            false,
            true,
        ));
        let s = settle(
            &[
                leg("ETH -2 @ A$300", "ETH"),
                leg("A$500", "AUD"),
                leg("", "AUD"),
            ],
            &r,
        )
        .balance;
        assert_eq!(
            s,
            BalanceState::Inferred {
                remainder: vec![Amount::new(Decimal::new(100, 0), "AUD")]
            }
        );
    }

    #[test]
    fn balance_sale_weighs_at_cost_not_price() {
        let r = registry_shares();
        let s = settle(
            &[
                costed(
                    "AAPL -2 @ A$150",
                    "AAPL",
                    Cost::new(per_unit_aud(10_500), None, None),
                ),
                leg("A$300", "AUD"),
                leg("", "AUD"),
            ],
            &r,
        )
        .balance;
        assert_eq!(
            s,
            BalanceState::Inferred {
                remainder: vec![Amount::new(Decimal::new(-90, 0), "AUD")]
            }
        );
    }

    #[test]
    fn balance_overflowing_weight_is_invalid() {
        let r = registry_shares();
        let huge = costed(
            "AAPL 2",
            "AAPL",
            Cost::new(Quote::PerUnit(Amount::new(Decimal::MAX, "AUD")), None, None),
        );
        assert_eq!(settle(&[huge], &r).balance, BalanceState::Invalid);
    }

    #[test]
    fn balance_zero_sum_is_balanced() {
        let s = settle(
            &[leg("AUD -84.20", "AUD"), leg("AUD 84.20", "AUD")],
            &registry(),
        )
        .balance;
        assert_eq!(s, BalanceState::Balanced);
    }

    #[test]
    fn balance_single_elided_infers_remainder() {
        let s = settle(&[leg("AUD -84.20", "AUD"), leg("", "AUD")], &registry()).balance;
        assert_eq!(
            s,
            BalanceState::Inferred {
                remainder: vec![Amount::new(Decimal::new(84_20, 2), "AUD")]
            }
        );
    }

    #[test]
    fn balance_nonzero_sum_is_unbalanced() {
        let s = settle(
            &[leg("AUD -84.20", "AUD"), leg("AUD 80.00", "AUD")],
            &registry(),
        )
        .balance;
        assert_eq!(
            s,
            BalanceState::Unbalanced {
                delta: vec![Amount::new(Decimal::new(-4_20, 2), "AUD")]
            }
        );
    }

    #[test]
    fn balance_unparsable_amount_is_invalid() {
        let s = settle(&[leg("xx", "AUD"), leg("AUD 1.00", "AUD")], &registry()).balance;
        assert_eq!(s, BalanceState::Invalid);
    }

    #[test]
    fn balance_multi_commodity_infers_one_remainder_per_commodity() {
        let s = settle(
            &[
                leg("AUD 84.20", "AUD"),
                leg("USD 10.00", "USD"),
                leg("", "AUD"),
            ],
            &registry_multi(),
        )
        .balance;
        assert_eq!(
            s,
            BalanceState::Inferred {
                remainder: vec![
                    Amount::new(Decimal::new(-84_20, 2), "AUD"),
                    Amount::new(Decimal::new(-10_00, 2), "USD"),
                ]
            },
            "each commodity's residual is derived independently, never summed"
        );
    }

    #[test]
    fn balance_multi_commodity_unbalanced_keeps_commodities_apart() {
        let s = settle(
            &[leg("AUD 84.20", "AUD"), leg("USD 10.00", "USD")],
            &registry_multi(),
        )
        .balance;
        assert_eq!(
            s,
            BalanceState::Unbalanced {
                delta: vec![
                    Amount::new(Decimal::new(84_20, 2), "AUD"),
                    Amount::new(Decimal::new(10_00, 2), "USD"),
                ]
            }
        );
    }

    #[test]
    fn balance_drops_commodities_that_cancel_to_zero() {
        let s = settle(
            &[
                leg("AUD 84.20", "AUD"),
                leg("AUD -84.20", "AUD"),
                leg("USD 10.00", "USD"),
                leg("", "AUD"),
            ],
            &registry_multi(),
        )
        .balance;
        assert_eq!(
            s,
            BalanceState::Inferred {
                remainder: vec![Amount::new(Decimal::new(-10_00, 2), "USD")]
            },
            "AUD nets to zero and is omitted; only USD remains outstanding"
        );
    }
}
