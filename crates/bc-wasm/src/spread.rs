//! A posting's accrual spread: its label, and the dates a new one starts with.

use jiff::Span;
use jiff::civil::Date;
#[cfg(target_arch = "wasm32")]
use serde::Serialize;
#[cfg(target_arch = "wasm32")]
use tsify::Tsify;

/// The days a posting is spread over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(target_arch = "wasm32", derive(Serialize, Tsify))]
#[expect(clippy::exhaustive_structs, reason = "a pair of dates")]
pub struct Spread {
    /// The first day.
    #[cfg_attr(target_arch = "wasm32", tsify(type = "IsoDate"))]
    pub from: Date,
    /// The last day, inclusive.
    #[cfg_attr(target_arch = "wasm32", tsify(type = "IsoDate"))]
    pub until: Date,
}

impl Spread {
    /// Seeds a new spread: from the transaction date to three months later.
    #[must_use = "returns the default date range; no spread is set by this"]
    pub fn starting_on(tx_date: Date) -> Self {
        Self {
            from: tx_date,
            until: tx_date
                .checked_add(Span::new().months(3_i32))
                .unwrap_or(tx_date),
        }
    }

    /// The spread chip's text: `\u{21b3} 30 Sep 2026`, preceded by the first day
    /// unless the spread starts on the transaction date.
    #[must_use = "returns the label without displaying it"]
    pub fn label(&self, tx_date: Option<Date>) -> String {
        let until = human_date(self.until);
        if Some(self.from) == tx_date {
            format!("\u{21b3} {until}")
        } else {
            format!("{} \u{21b3} {until}", human_date(self.from))
        }
    }
}

/// Formats a date as `30 Sep 2026`.
fn human_date(date: Date) -> String {
    date.strftime("%-d %b %Y").to_string()
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    const D: fn(i16, i8, i8) -> Date = Date::constant;

    #[rstest]
    #[case::from_the_transaction_date(Some(D(2026, 7, 1)), "\u{21b3} 30 Sep 2026")]
    #[case::from_another_day(Some(D(2026, 6, 12)), "1 Jul 2026 \u{21b3} 30 Sep 2026")]
    #[case::no_transaction_date(None, "1 Jul 2026 \u{21b3} 30 Sep 2026")]
    fn label_names_the_first_day_only_when_it_differs(
        #[case] tx_date: Option<Date>,
        #[case] expected: &str,
    ) {
        let spread = Spread {
            from: D(2026, 7, 1),
            until: D(2026, 9, 30),
        };
        assert_eq!(spread.label(tx_date), expected);
    }

    #[test]
    fn default_is_three_months_from_tx_date() {
        assert_eq!(
            Spread::starting_on(D(2026, 6, 12)),
            Spread {
                from: D(2026, 6, 12),
                until: D(2026, 9, 12),
            }
        );
    }
}
