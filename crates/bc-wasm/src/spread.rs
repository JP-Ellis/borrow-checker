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
    /// Seeds a new spread of three months, the first day being the transaction
    /// date.
    ///
    /// The last day is the day before the same day three months later. When that
    /// month is too short to have the same day, it is the last of the month.
    #[must_use = "returns the default date range; no spread is set by this"]
    pub fn starting_on(tx_date: Date) -> Self {
        let until = tx_date
            .checked_add(Span::new().months(3_i32))
            .and_then(|end| {
                if end.day() == tx_date.day() {
                    end.yesterday()
                } else {
                    Ok(end)
                }
            })
            .unwrap_or(tx_date);
        Self {
            from: tx_date,
            until,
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

    #[rstest]
    #[case::mid_month(D(2026, 6, 12), D(2026, 9, 11))]
    #[case::first_of_the_month(D(2026, 7, 1), D(2026, 9, 30))]
    #[case::last_day_that_february_has(D(2026, 11, 28), D(2027, 2, 27))]
    #[case::day_missing_from_february(D(2026, 11, 30), D(2027, 2, 28))]
    #[case::day_missing_from_a_leap_february(D(2027, 11, 30), D(2028, 2, 29))]
    #[case::day_missing_from_november(D(2026, 8, 31), D(2026, 11, 30))]
    #[case::month_ends_that_match(D(2026, 12, 31), D(2027, 3, 30))]
    #[case::end_of_february(D(2027, 2, 28), D(2027, 5, 27))]
    fn default_covers_three_months(#[case] from: Date, #[case] until: Date) {
        assert_eq!(Spread::starting_on(from), Spread { from, until });
    }
}
