//! Money rules shared by the browser's display and its amount fields.

use core::cmp::Ordering;

use bc_api::Amount;
use bc_api::CommodityInfo;
use bc_query::currency::MarkerError;
use bc_query::currency::resolve_marker;
use bc_query::currency::split_marked_amount;
use rust_decimal::Decimal;
use rust_decimal::RoundingStrategy;
use rust_decimal::prelude::ToPrimitive as _;
#[cfg(target_arch = "wasm32")]
use serde::Deserialize;
#[cfg(target_arch = "wasm32")]
use tsify::Tsify;

// MARK: Display

/// Formatting metadata resolved for a single currency code.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(target_arch = "wasm32", derive(Deserialize, Tsify))]
#[expect(
    clippy::exhaustive_structs,
    reason = "each user interface builds one from a commodity"
)]
pub struct DisplayMeta {
    /// Canonical code (e.g. `"AUD"`).
    pub code: String,
    /// Display symbol; falls back to the code when none is recorded.
    pub symbol: String,
    /// Minor-unit digits.
    pub decimals: u8,
    /// Whether this is an ISO 4217 currency.
    pub is_iso: bool,
    /// Whether the symbol follows the amount.
    pub symbol_after: bool,
}

/// The sign `value` shows once rounded to `decimals` places.
///
/// Rounds half away from zero, as `Intl.NumberFormat` does, so a value
/// that displays as zero carries no sign.
#[must_use = "returns the sign `value` shows once rounded"]
pub fn display_sign(value: &Decimal, decimals: u8) -> Ordering {
    value
        .round_dp_with_strategy(u32::from(decimals), RoundingStrategy::MidpointAwayFromZero)
        .cmp(&Decimal::ZERO)
}

/// The ACTUAL cell in percent mode: core's paced `ratio` as an integer
/// percentage, or an en dash when core sent none.
#[must_use = "returns the percentage label without rendering it"]
#[expect(
    clippy::arithmetic_side_effects,
    reason = "ratio is bounded by budget magnitudes; the product cannot overflow"
)]
pub fn format_percent(ratio: Option<Decimal>) -> String {
    ratio.map_or_else(
        || "\u{2013}".into(),
        |r| {
            let pct = (r * Decimal::from(100_u32)).round().to_i64().unwrap_or(0);
            format!("{pct}%")
        },
    )
}

// MARK: Ratios

/// `part` as a proportion of `whole`, or `None` when `whole` is zero or the
/// quotient exceeds [`Decimal`]'s range.
#[must_use = "returns the ratio; both operands are unchanged"]
pub fn ratio(part: Decimal, whole: Decimal) -> Option<Decimal> {
    part.checked_div(whole)
}

/// [`ratio`] as a float, for a CSS width or position only.
///
/// The division happens on the decimals, so no money value becomes a float.
#[must_use = "returns the ratio; both operands are unchanged"]
pub fn fraction(part: Decimal, whole: Decimal) -> Option<f64> {
    ratio(part, whole)?.to_f64()
}

// MARK: Parsing

/// Guesses the marker a caller was attempting when [`split_marked_amount`]
/// gives up entirely (`MarkerError::Missing`): the run of non-numeric
/// characters leading the (optionally signed) input, if any.
///
/// `split_marked_amount` only accepts a glued marker immediately followed by
/// a number, so a *registered* marker typed alone (`"AAPL"`, mid-edit, no
/// amount yet) falls through to `Missing` exactly like a *genuinely
/// unregistered* one (`"X$6.37"`) — this only extracts the candidate text;
/// [`parse_marked_amount`] then runs it back through [`resolve_marker`] to
/// tell the two apart. A bare number (`6.37`, `,5`) has no such prefix.
#[must_use = "returns the marker text without resolving it"]
pub fn leading_marker_guess(input: &str) -> Option<&str> {
    let trimmed = input.trim();
    let unsigned = trimmed.trim_prefix(['-', '+']);
    let end = unsigned
        .char_indices()
        .find(|&(_, c)| c.is_ascii_digit() || matches!(c, '.' | ','))
        .map_or(unsigned.len(), |(i, _)| i);
    #[expect(
        clippy::string_slice,
        reason = "`end` is a char boundary: either `unsigned.len()` or the byte index of an ASCII digit, dot or comma"
    )]
    let prefix = unsigned[..end].trim();
    if prefix.is_empty() {
        None
    } else {
        Some(prefix)
    }
}

/// Splits a marked amount into its number text and canonical currency code.
///
/// # Errors
///
/// A message naming the missing, unknown or ambiguous marker.
fn split_marker(currencies: &[CommodityInfo], input: &str) -> Result<(String, String), String> {
    split_marked_amount(currencies, input).map_err(|e| match e {
        MarkerError::Missing => {
            // `split_marked_amount` gave up on the whole input, not just a
            // marker — check whether it merely lacks an amount (a registered
            // marker typed alone) before naming a bad marker.
            match leading_marker_guess(input).map(|m| resolve_marker(currencies, m)) {
                Some(Err(MarkerError::Unknown(m))) => format!("unknown currency '{m}'"),
                None | Some(Ok(_) | Err(MarkerError::Missing | MarkerError::Ambiguous(_))) => {
                    "amount needs a currency (e.g. A$100)".to_owned()
                }
            }
        }
        MarkerError::Unknown(m) => format!("unknown currency '{m}'"),
        MarkerError::Ambiguous(m) => format!("ambiguous currency '{m}'"),
    })
}

/// Whether `c` separates digit groups: a comma, or any whitespace.
fn is_separator(c: char) -> bool {
    c == ',' || c.is_whitespace()
}

/// `number` without its comma or whitespace grouping.
///
/// Grouping uses one separator throughout the whole part: a first group of one
/// to three digits that does not start with zero, then groups of two or three,
/// then a last group of three. Both `1,234,567` and `12,34,567` are grouped.
///
/// Text holding anything other than digits, separators, dots and a leading sign
/// keeps its separators, so that it does not parse.
///
/// # Errors
///
/// A request for a decimal point when a separator cannot be grouping, as in
/// `1,50` and `1.234,50`.
fn ungrouped(number: &str) -> Result<String, String> {
    let trimmed = number.trim();
    let unsigned = trimmed.trim_prefix(['-', '+']);
    let sign = trimmed.strip_suffix(unsigned).unwrap_or_default();
    let digits = unsigned.trim_start();
    if !digits
        .chars()
        .all(|c| c.is_ascii_digit() || c == '.' || is_separator(c))
    {
        return Ok(trimmed.to_owned());
    }
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let is_grouped = whole
        .chars()
        .find(|c| is_separator(*c))
        .is_none_or(|separator| {
            let groups: Vec<&str> = whole.split(separator).collect();
            match groups.as_slice() {
                [first, middle @ .., last] => {
                    !groups.iter().any(|group| group.contains(is_separator))
                        && matches!(first.len(), 1..=3)
                        && !first.starts_with('0')
                        && middle.iter().all(|group| matches!(group.len(), 2 | 3))
                        && last.len() == 3
                }
                _ => false,
            }
        });
    if !is_grouped || fraction.contains(is_separator) {
        return Err("amount needs a decimal point (e.g. 1.50)".to_owned());
    }
    let plain = digits.chars().filter(|c| !is_separator(*c));
    Ok(sign.chars().chain(plain).collect())
}

/// Parses an [`ungrouped`] plain number.
///
/// # Errors
///
/// `empty amount`, or the decimal parse failure.
fn parse_literal(number: &str) -> Result<Decimal, String> {
    if number.is_empty() {
        return Err("empty amount".to_owned());
    }
    number.parse::<Decimal>().map_err(|e| e.to_string())
}

/// Parses one marked amount into `(value, canonical_code)`.
///
/// Shared by the amount box (units and price) and the cost chip's basis, so
/// every field that takes a marked amount reports the same messages.
///
/// # Arguments
///
/// * `currencies` - The set of known commodities used to resolve markers.
/// * `input` - The raw text, e.g. `A$105` or `AUD 105`.
///
/// # Returns
///
/// The value and the canonical currency code.
///
/// # Errors
///
/// A message naming the missing, unknown or ambiguous marker, a request for a
/// decimal point, `empty amount`, or the decimal parse failure.
pub fn parse_marked_amount(
    currencies: &[CommodityInfo],
    input: &str,
) -> Result<(Decimal, String), String> {
    let (number, code) = split_marker(currencies, input)?;
    Ok((parse_literal(&ungrouped(&number)?)?, code))
}

/// Parses the text of an amount field, whose number may be an expression.
///
/// Text with no currency marker takes `default_code`. The number is a literal
/// (`1,234.50`) or an expression [`bc_expr::evaluate`] accepts (`(90 / 4)`).
/// Commas in either must be grouping.
///
/// # Arguments
///
/// * `input` - The raw text, e.g. `A$105`, `105 AUD` or `42 * 3`.
/// * `default_code` - The currency of unmarked text, or `None` when a marker
///   is required.
/// * `currencies` - The set of known commodities used to resolve markers.
///
/// # Returns
///
/// The amount, with the marker's canonical currency code.
///
/// # Errors
///
/// A message for the user: a missing, unknown or ambiguous marker, a comma
/// or space that cannot be grouping, or a number that does not evaluate.
pub fn parse_amount(
    input: &str,
    default_code: Option<&str>,
    currencies: &[CommodityInfo],
) -> Result<Amount, String> {
    let is_unmarked = input.chars().all(|c| {
        c.is_ascii_digit()
            || c.is_whitespace()
            || matches!(c, '.' | ',' | '+' | '-' | '*' | '/' | '(' | ')')
    });
    let (number, code) = match default_code {
        Some(code) if is_unmarked => (input.to_owned(), code.to_owned()),
        _ => split_marker(currencies, input)?,
    };
    let compact: String = number.chars().filter(|c| !c.is_whitespace()).collect();
    let value = if compact.is_empty() || bc_expr::has_literal_shape(&compact) {
        parse_literal(&ungrouped(&number)?)?
    } else {
        // The evaluator drops any comma between two digits.
        for literal in number.split(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ','))) {
            ungrouped(literal)?;
        }
        bc_expr::evaluate(&number).map_err(|e| {
            if e.is_overflow() {
                "amount overflows".to_owned()
            } else {
                e.message().to_owned()
            }
        })?
    };
    Ok(Amount::new(value, code))
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal_macros::dec;

    use super::*;

    #[rstest]
    #[case::rounds_to_zero_below(dec!(-0.004), 2, Ordering::Equal)]
    #[case::rounds_to_zero_above(dec!(0.004), 2, Ordering::Equal)]
    #[case::midpoint_rounds_away(dec!(-0.005), 2, Ordering::Less)]
    #[case::whole_units(dec!(0.4), 0, Ordering::Equal)]
    #[case::positive(dec!(1.25), 2, Ordering::Greater)]
    #[case::negative(dec!(-1.25), 2, Ordering::Less)]
    #[case::zero(dec!(0), 2, Ordering::Equal)]
    fn sign_follows_the_rounded_value(
        #[case] value: Decimal,
        #[case] decimals: u8,
        #[case] expected: Ordering,
    ) {
        assert_eq!(display_sign(&value, decimals), expected);
    }

    #[rstest]
    #[case(Some(Decimal::new(9, 1)), "90%")]
    #[case(Some(Decimal::new(1005, 3)), "100%")]
    #[case(Some(Decimal::new(-5, 1)), "-50%")]
    #[case(None, "\u{2013}")]
    fn pct_reads_core_ratio(#[case] ratio: Option<Decimal>, #[case] expected: &str) {
        assert_eq!(format_percent(ratio), expected);
    }

    #[rstest]
    #[case::part_of_whole(dec!(30), dec!(120), Some(0.25_f64))]
    #[case::keeps_the_sign(dec!(-30), dec!(120), Some(-0.25_f64))]
    #[case::beyond_the_whole(dec!(300), dec!(200), Some(1.5_f64))]
    #[case::no_whole(dec!(5), dec!(0), None)]
    #[case::out_of_range(Decimal::MAX, dec!(0.01), None)]
    fn fraction_of_the_whole(
        #[case] part: Decimal,
        #[case] whole: Decimal,
        #[case] expected: Option<f64>,
    ) {
        assert_eq!(fraction(part, whole), expected);
    }

    fn currencies() -> Vec<CommodityInfo> {
        let commodity = |code: &str, symbol: &str| {
            CommodityInfo::new(code, code, Some(symbol.to_owned()), vec![], 2, true, false)
        };
        vec![
            commodity("AUD", "A$"),
            commodity("USD", "$"),
            commodity("NZD", "$"),
        ]
    }

    #[rstest]
    #[case::default_code("1,234.50", Some("USD"), dec!(1234.50), "USD")]
    #[case::default_code_space_grouping("-1 234.50", Some("USD"), dec!(-1234.50), "USD")]
    #[case::sign_then_space("- 1,234", Some("USD"), dec!(-1234), "USD")]
    #[case::plus_sign("+1,234", Some("USD"), dec!(1234), "USD")]
    #[case::comma_thousands("1,500", Some("USD"), dec!(1500), "USD")]
    #[case::millions("1,234,567.89", Some("USD"), dec!(1234567.89), "USD")]
    #[case::two_digit_groups("12,34,567.89", Some("USD"), dec!(1234567.89), "USD")]
    #[case::no_break_spaces("1\u{a0}234\u{a0}567.89", Some("USD"), dec!(1234567.89), "USD")]
    #[case::narrow_no_break_space("1\u{202f}234.50", Some("USD"), dec!(1234.50), "USD")]
    #[case::outer_whitespace(" 1,500\u{a0}", Some("USD"), dec!(1500), "USD")]
    #[case::ungrouped_leading_zero("0.500", Some("USD"), dec!(0.500), "USD")]
    #[case::space_after_the_symbol("A$ 1,500", None, dec!(1500), "AUD")]
    #[case::signed_symbol_then_space("-A$ 1,500", None, dec!(-1500), "AUD")]
    #[case::code_and_space_grouping("AUD 1 500", None, dec!(1500), "AUD")]
    #[case::space_grouping_and_code("1 500 AUD", None, dec!(1500), "AUD")]
    #[case::default_code_no_leading_zero(".5", Some("USD"), dec!(0.5), "USD")]
    #[case::default_code_expression("(90 / 4)", Some("USD"), dec!(22.5), "USD")]
    #[case::marker_beats_the_default("A$105", Some("USD"), dec!(105), "AUD")]
    #[case::trailing_marker("105 aud", None, dec!(105), "AUD")]
    #[case::marked_expression("AUD 42 * 3", None, dec!(126), "AUD")]
    #[case::grouped_expression("1,500 * 2", Some("USD"), dec!(3000), "USD")]
    fn parse_amount_reads(
        #[case] input: &str,
        #[case] default_code: Option<&str>,
        #[case] value: Decimal,
        #[case] code: &str,
    ) {
        assert_eq!(
            parse_amount(input, default_code, &currencies()),
            Ok(Amount::new(value, code))
        );
    }

    #[rstest]
    #[case::no_marker_or_default("100", None, "amount needs a currency (e.g. A$100)")]
    #[case::unknown_marker("X$5", Some("AUD"), "unknown currency 'X$'")]
    #[case::ambiguous_marker("$5", Some("AUD"), "ambiguous currency '$'")]
    #[case::empty(" ", Some("AUD"), "empty amount")]
    #[case::division_by_zero("1 / 0", Some("AUD"), "division by zero")]
    #[case::literal_overflow(
        "99999999999999999999999999999",
        Some("AUD"),
        "Invalid decimal: overflow from too many digits"
    )]
    #[case::expression_overflow(
        "99999999999999999999 * 99999999999999999999",
        Some("AUD"),
        "amount overflows"
    )]
    fn parse_amount_rejects(
        #[case] input: &str,
        #[case] default_code: Option<&str>,
        #[case] message: &str,
    ) {
        assert_eq!(
            parse_amount(input, default_code, &currencies()),
            Err(message.to_owned())
        );
    }

    #[rstest]
    #[case::one_decimal("1,5")]
    #[case::two_decimals("1,50")]
    #[case::four_digits("1,2345")]
    #[case::negative("-1,50")]
    #[case::dot_grouping("1.234,50")]
    #[case::space_grouping("1 234,50")]
    #[case::no_break_space_grouping("1\u{a0}234,50")]
    #[case::mixed_separators("1 234,567")]
    #[case::zero_whole_part("0,500")]
    #[case::long_first_group("1234,567")]
    #[case::short_middle_group("1,2,345")]
    #[case::doubled("1,,234")]
    #[case::comma_then_space("1, 234")]
    #[case::leading(",500")]
    #[case::trailing("1,500,")]
    #[case::alone(",")]
    #[case::after_the_point("1.234 5")]
    #[case::marked("A$1,50")]
    #[case::marked_with_a_space("AUD 1 50")]
    #[case::trailing_marker("1,50 AUD")]
    #[case::in_an_expression("(1,50 * 2)")]
    fn a_separator_that_is_not_grouping_asks_for_a_decimal_point(#[case] input: &str) {
        assert_eq!(
            parse_amount(input, Some("AUD"), &currencies()),
            Err("amount needs a decimal point (e.g. 1.50)".to_owned())
        );
    }
}
