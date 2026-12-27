//! Display windows over a [`Period`]: where one starts and ends, how to step
//! it, and its label.

use bc_api::Period;
use jiff::Span;
use jiff::civil::Date;
#[cfg(target_arch = "wasm32")]
use serde::Deserialize;
#[cfg(target_arch = "wasm32")]
use tsify::Tsify;

// MARK: Private helpers

/// Returns the start of the period that contains `date`, per
/// [`Period::period_start_on_or_before`].
fn period_start(period: &Period, date: Date) -> Date {
    period.period_start_on_or_before(date)
}

/// Returns the last day of the financial year that starts on `fy_start`.
fn fy_last_day(fy_start: Date, start_month: u8, start_day: u8) -> Date {
    let fy = Period::FinancialYear {
        start_month,
        start_day,
    };
    fy.advance(fy_start).saturating_sub(Span::new().days(1_i64))
}

/// Returns the number of whole months elapsed from `from` to `to` (non-negative).
#[expect(
    clippy::arithmetic_side_effects,
    reason = "year/month differences on valid calendar dates; max range is bounded by real-world FY offsets"
)]
fn months_between(from: Date, to: Date) -> i32 {
    let year_diff = i32::from(to.year()) - i32::from(from.year());
    let month_diff = i32::from(to.month()) - i32::from(from.month());
    // If the day has not yet reached the anchor day, we haven't completed the month.
    let day_adj = if to.day() < from.day() { -1_i32 } else { 0_i32 };
    (year_diff * 12_i32 + month_diff + day_adj).max(0_i32)
    // NOTE: year_diff * 12 cannot realistically overflow i32 for any valid calendar dates
    // since we only compare dates within financial year boundaries.
}

// MARK: Public API

/// Returns the start date of the period window that contains `date`.
///
/// This is the inverse anchor of [`window_label`]: given any date, it returns
/// the first day of the enclosing window for `period`.
///
/// # Arguments
///
/// * `period` - The period granularity.
/// * `date` - Any date within the desired window.
///
/// # Returns
///
/// The first day of the window containing `date`.
///
/// # Example
///
/// ```
/// use bc_api::Period;
/// use bc_wasm::period::window_containing;
/// use jiff::civil::Date;
/// let d = Date::constant(2026, 6, 15);
/// assert_eq!(window_containing(&Period::Monthly, d), Date::constant(2026, 6, 1));
/// ```
#[must_use = "returns the window's start date; `date` is unchanged"]
#[inline]
pub fn window_containing(period: &Period, date: Date) -> Date {
    period_start(period, date)
}

/// Returns a human-readable label for the period window that begins at `start`.
///
/// # Arguments
///
/// * `period` - The period granularity.
/// * `start` - The first day of the display window.
///
/// # Returns
///
/// A formatted label string, for example:
/// - `"June 2026"` for monthly
/// - `"w24 2026 (9–15 Jun)"` for weekly (ISO week, Mon–Sun range, month shown once at end)
/// - `"Q2 2026"` for quarterly
/// - `"2026"` for calendar year
/// - `"FY 2025–26"` for financial year
/// - `"FQ1 2026/27"` for financial quarter
/// - `"1–14 Jun 2026"` or `"29 Jun – 12 Jul 2026"` for fortnightly
///
/// # Example
///
/// ```
/// use bc_api::Period;
/// use bc_wasm::period::window_label;
/// use jiff::civil::Date;
/// let d = Date::constant(2026, 6, 1);
/// assert_eq!(window_label(&Period::Monthly, d), "June 2026");
/// ```
#[must_use = "returns the window's label without displaying it"]
#[inline]
#[expect(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    clippy::modulo_arithmetic,
    reason = "year rem 100 for two-digit display is safe for CE years; quarter arithmetic on months 1-12"
)]
pub fn window_label(period: &Period, start: Date) -> String {
    match period {
        Period::Daily => {
            format!(
                "{} {} {}",
                start.day(),
                month_abbr(start.month()),
                start.year()
            )
        }
        Period::Weekly => {
            let end_inclusive = start.saturating_add(Span::new().days(6_i64));
            let iso_week = start.iso_week_date().week();
            let year = start.iso_week_date().year();
            // Show month once at the end; omit start month only when both days share it.
            let start_label =
                if start.month() == end_inclusive.month() && start.year() == end_inclusive.year() {
                    format!("{}", start.day())
                } else {
                    format!("{} {}", start.day(), month_abbr(start.month()))
                };
            let end_label = format!(
                "{} {}",
                end_inclusive.day(),
                month_abbr(end_inclusive.month())
            );
            format!("w{iso_week:02} {year} ({start_label}–{end_label})")
        }
        Period::Fortnightly { .. } => {
            let end_inclusive = start.saturating_add(Span::new().days(13_i64));
            fortnightly_label(start, end_inclusive)
        }
        Period::Monthly => {
            format!("{} {}", month_name(start.month()), start.year())
        }
        Period::Quarterly => {
            let q = (start.month() - 1_i8) / 3_i8 + 1_i8;
            format!("Q{q} {}", start.year())
        }
        Period::CalendarYear => {
            format!("{}", start.year())
        }
        Period::FinancialYear {
            start_month,
            start_day,
        } => {
            let last = fy_last_day(start, *start_month, *start_day);
            let start_year = start.year();
            if start_year == last.year() {
                format!("FY {start_year}")
            } else {
                let end_year = last.year() % 100_i16;
                format!("FY {start_year}–{end_year:02}")
            }
        }
        Period::FinancialQuarter {
            start_month,
            start_day,
        } => {
            let fy = Period::FinancialYear {
                start_month: *start_month,
                start_day: *start_day,
            }
            .period_start_on_or_before(start);
            let q = months_between(fy, start) / 3 + 1;
            let last = fy_last_day(fy, *start_month, *start_day);
            let fy_start_year = fy.year();
            if fy_start_year == last.year() {
                format!("FQ{q} {fy_start_year}")
            } else {
                let fy_end_year = last.year() % 100_i16;
                format!("FQ{q} {fy_start_year}/{fy_end_year:02}")
            }
        }
        // Custom and future variants: fall back to ISO date of window start.
        Period::Custom { .. } | &_ => format!("{start}"),
    }
}

/// Steps the display window one period in the requested direction, returning
/// the new window start date.
///
/// # Arguments
///
/// * `period` - The period granularity.
/// * `current_start` - The first day of the current display window.
/// * `forward` - `true` to advance by one period; `false` to go back.
///
/// # Returns
///
/// The start date of the adjacent period.
///
/// # Example
///
/// ```
/// use bc_api::Period;
/// use bc_wasm::period::step_window;
/// use jiff::civil::Date;
/// let june = Date::constant(2026, 6, 1);
/// assert_eq!(step_window(&Period::Monthly, june, true), Date::constant(2026, 7, 1));
/// assert_eq!(step_window(&Period::Monthly, june, false), Date::constant(2026, 5, 1));
/// ```
#[must_use = "returns the new window start; the current one is unchanged"]
#[inline]
pub fn step_window(period: &Period, current_start: Date, forward: bool) -> Date {
    if forward {
        period.advance(current_start)
    } else {
        let day_before = current_start.saturating_sub(Span::new().days(1_i64));
        period_start(period, day_before)
    }
}

/// Returns `true` when `date` falls outside the window that starts at
/// `window_start` for the given `period`.
///
/// A date is inside the window when its enclosing window start (per
/// [`window_containing`]) equals `window_start`; otherwise it is outside.
///
/// # Arguments
///
/// * `period` - The period granularity defining window boundaries.
/// * `window_start` - The first day of the currently-displayed window.
/// * `date` - The date to test.
///
/// # Returns
///
/// `true` if `date` is not within the window beginning at `window_start`.
#[must_use = "returns whether `date` lies outside the window"]
#[inline]
pub fn is_outside_window(
    period: &Period,
    window_start: jiff::civil::Date,
    date: jiff::civil::Date,
) -> bool {
    window_containing(period, date) != window_start
}

// MARK: DisplayWindow

/// The register's display window: every transaction, or one calendar period.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(target_arch = "wasm32", derive(Deserialize, Tsify))]
#[cfg_attr(target_arch = "wasm32", serde(tag = "kind", rename_all = "snake_case"))]
#[expect(
    clippy::exhaustive_enums,
    reason = "each user interface matches both windows"
)]
pub enum DisplayWindow {
    /// No date bound; the whole ledger.
    AllTime,
    /// The period of `period` granularity that begins at `start`.
    Period {
        /// Granularity.
        #[cfg_attr(target_arch = "wasm32", tsify(type = "Period"))]
        period: Period,
        /// First day of the window.
        #[cfg_attr(target_arch = "wasm32", tsify(type = "IsoDate"))]
        start: Date,
    },
}

impl DisplayWindow {
    /// Half-open `[from, until)` date bounds; both `None` for all time.
    #[must_use = "returns the window's half-open date bounds"]
    pub fn bounds(&self) -> (Option<Date>, Option<Date>) {
        match self {
            Self::AllTime => (None, None),
            Self::Period { period, start } => (Some(*start), Some(period.advance(*start))),
        }
    }

    /// `true` when `date` falls inside the window (always, for all time).
    #[must_use = "returns whether `date` falls inside the window"]
    pub fn contains(&self, date: Date) -> bool {
        match self {
            Self::AllTime => true,
            Self::Period { period, start } => !is_outside_window(period, *start, date),
        }
    }

    /// The calendar year the window lies in, or `None` when it spans two years
    /// or is all time. A date inside that year can omit its year.
    #[must_use = "returns the single calendar year of the window, if any"]
    pub fn year(&self) -> Option<i16> {
        match self {
            Self::AllTime => None,
            Self::Period { period, start } => {
                let last = period
                    .advance(*start)
                    .saturating_sub(Span::new().days(1_i64));
                (start.year() == last.year()).then_some(start.year())
            }
        }
    }

    /// Human-readable label: `"all time"` or the period's [`window_label`].
    #[must_use = "returns the window's label without displaying it"]
    pub fn label(&self) -> String {
        match self {
            Self::AllTime => "all time".to_owned(),
            Self::Period { period, start } => window_label(period, *start),
        }
    }

    /// The granularity, or `None` for all time.
    #[must_use = "returns the window's granularity, unless it is all time"]
    pub fn period(&self) -> Option<&Period> {
        match self {
            Self::AllTime => None,
            Self::Period { period, .. } => Some(period),
        }
    }

    /// The granularity to re-anchor on when `date` is not on screen: `None`
    /// for all time (everything is on screen) or when the period window
    /// already contains `date`.
    #[must_use = "returns the granularity to re-anchor on, without moving"]
    pub fn period_excluding(&self, date: Date) -> Option<&Period> {
        if self.contains(date) {
            return None;
        }
        self.period()
    }
}

// MARK: Formatting helpers

/// Returns the 3-letter month abbreviation (title case) for a 1-based month number.
fn month_abbr(month: i8) -> &'static str {
    match month {
        1_i8 => "Jan",
        2_i8 => "Feb",
        3_i8 => "Mar",
        4_i8 => "Apr",
        5_i8 => "May",
        6_i8 => "Jun",
        7_i8 => "Jul",
        8_i8 => "Aug",
        9_i8 => "Sep",
        10_i8 => "Oct",
        11_i8 => "Nov",
        12_i8 => "Dec",
        _ => "???",
    }
}

/// Returns the full English month name for a 1-based month number.
fn month_name(month: i8) -> &'static str {
    match month {
        1_i8 => "January",
        2_i8 => "February",
        3_i8 => "March",
        4_i8 => "April",
        5_i8 => "May",
        6_i8 => "June",
        7_i8 => "July",
        8_i8 => "August",
        9_i8 => "September",
        10_i8 => "October",
        11_i8 => "November",
        12_i8 => "December",
        _ => "???",
    }
}

/// Builds a fortnightly label of the form `"D–D Mon YYYY"` (same-month) or
/// `"D Mon – D Mon YYYY"` (month boundary within same year) or
/// `"D Mon YYYY – D Mon YYYY"` (year boundary).
fn fortnightly_label(start: Date, end_inclusive: Date) -> String {
    if start.month() == end_inclusive.month() && start.year() == end_inclusive.year() {
        format!(
            "{}–{} {} {}",
            start.day(),
            end_inclusive.day(),
            month_abbr(start.month()),
            start.year()
        )
    } else if start.year() == end_inclusive.year() {
        format!(
            "{} {} – {} {} {}",
            start.day(),
            month_abbr(start.month()),
            end_inclusive.day(),
            month_abbr(end_inclusive.month()),
            start.year()
        )
    } else {
        format!(
            "{} {} {} – {} {} {}",
            start.day(),
            month_abbr(start.month()),
            start.year(),
            end_inclusive.day(),
            month_abbr(end_inclusive.month()),
            end_inclusive.year()
        )
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    // MARK: period_start

    #[rstest]
    // 2026-06-15 is a Monday — already the start of its week.
    #[case(Date::constant(2026, 6, 15), Date::constant(2026, 6, 15))]
    // Wednesday — go back to Monday.
    #[case(Date::constant(2026, 6, 17), Date::constant(2026, 6, 15))]
    // Sunday — go back to Monday.
    #[case(Date::constant(2026, 6, 21), Date::constant(2026, 6, 15))]
    fn period_start_weekly(#[case] input: Date, #[case] expected: Date) {
        assert_eq!(period_start(&Period::Weekly, input), expected);
    }

    #[rstest]
    // The anchor itself starts a fortnight.
    #[case(Date::constant(2026, 3, 2), Date::constant(2026, 3, 2))]
    // +7 days from anchor — still the same fortnight.
    #[case(Date::constant(2026, 3, 9), Date::constant(2026, 3, 2))]
    // +14 days — start of the next fortnight.
    #[case(Date::constant(2026, 3, 16), Date::constant(2026, 3, 16))]
    // +13 days — last day of the first fortnight.
    #[case(Date::constant(2026, 3, 15), Date::constant(2026, 3, 2))]
    // Before the anchor — phase carries backwards.
    #[case(Date::constant(2026, 3, 1), Date::constant(2026, 2, 16))]
    fn period_start_fortnightly(#[case] input: Date, #[case] expected: Date) {
        assert_eq!(
            period_start(
                &Period::Fortnightly {
                    anchor: Date::constant(2026, 3, 2)
                },
                input
            ),
            expected
        );
    }

    #[rstest]
    #[case(Date::constant(2026, 6, 15), Date::constant(2026, 6, 1))]
    #[case(Date::constant(2026, 6, 1), Date::constant(2026, 6, 1))]
    #[case(Date::constant(2026, 6, 30), Date::constant(2026, 6, 1))]
    fn period_start_monthly(#[case] input: Date, #[case] expected: Date) {
        assert_eq!(period_start(&Period::Monthly, input), expected);
    }

    #[rstest]
    #[case(Date::constant(2026, 1, 1), Date::constant(2026, 1, 1))]
    #[case(Date::constant(2026, 3, 31), Date::constant(2026, 1, 1))]
    #[case(Date::constant(2026, 4, 1), Date::constant(2026, 4, 1))]
    #[case(Date::constant(2026, 6, 15), Date::constant(2026, 4, 1))]
    #[case(Date::constant(2026, 7, 1), Date::constant(2026, 7, 1))]
    #[case(Date::constant(2026, 10, 1), Date::constant(2026, 10, 1))]
    #[case(Date::constant(2026, 12, 31), Date::constant(2026, 10, 1))]
    fn period_start_quarterly(#[case] input: Date, #[case] expected: Date) {
        assert_eq!(period_start(&Period::Quarterly, input), expected);
    }

    #[rstest]
    #[case(Date::constant(2026, 1, 1), Date::constant(2026, 1, 1))]
    #[case(Date::constant(2026, 6, 15), Date::constant(2026, 1, 1))]
    #[case(Date::constant(2026, 12, 31), Date::constant(2026, 1, 1))]
    fn period_start_calendar_year(#[case] input: Date, #[case] expected: Date) {
        assert_eq!(period_start(&Period::CalendarYear, input), expected);
    }

    #[rstest]
    // Australian FY: starts 1 July.
    #[case(Date::constant(2026, 6, 30), Date::constant(2025, 7, 1))]
    #[case(Date::constant(2026, 7, 1), Date::constant(2026, 7, 1))]
    #[case(Date::constant(2027, 6, 30), Date::constant(2026, 7, 1))]
    fn period_start_financial_year(#[case] input: Date, #[case] expected: Date) {
        assert_eq!(
            period_start(
                &Period::FinancialYear {
                    start_month: 7,
                    start_day: 1,
                },
                input
            ),
            expected
        );
    }

    // MARK: window_label

    #[rstest]
    #[case(Period::Monthly, Date::constant(2026, 6, 1), "June 2026")]
    #[case(Period::Monthly, Date::constant(2026, 1, 1), "January 2026")]
    #[case(Period::Monthly, Date::constant(2026, 12, 1), "December 2026")]
    fn window_label_monthly(#[case] period: Period, #[case] start: Date, #[case] expected: &str) {
        assert_eq!(window_label(&period, start), expected);
    }

    #[rstest]
    // w24 2026: 2026-06-08 Mon to 2026-06-14 Sun (same month — month shown at end).
    #[case(Date::constant(2026, 6, 8), "w24 2026 (8–14 Jun)")]
    // w26 2026: 2026-06-22 Mon to 2026-06-28 Sun (same month).
    #[case(Date::constant(2026, 6, 22), "w26 2026 (22–28 Jun)")]
    // w27 2026: 2026-06-29 Mon to 2026-07-05 Sun (crosses month boundary).
    #[case(Date::constant(2026, 6, 29), "w27 2026 (29 Jun–5 Jul)")]
    fn window_label_weekly(#[case] start: Date, #[case] expected: &str) {
        assert_eq!(window_label(&Period::Weekly, start), expected);
    }

    #[rstest]
    #[case(Period::Quarterly, Date::constant(2026, 1, 1), "Q1 2026")]
    #[case(Period::Quarterly, Date::constant(2026, 4, 1), "Q2 2026")]
    #[case(Period::Quarterly, Date::constant(2026, 7, 1), "Q3 2026")]
    #[case(Period::Quarterly, Date::constant(2026, 10, 1), "Q4 2026")]
    fn window_label_quarterly(#[case] period: Period, #[case] start: Date, #[case] expected: &str) {
        assert_eq!(window_label(&period, start), expected);
    }

    #[test]
    fn window_label_calendar_year() {
        assert_eq!(
            window_label(&Period::CalendarYear, Date::constant(2026, 1, 1)),
            "2026"
        );
    }

    #[rstest]
    // Australian FY 2025-26: starts 2025-07-01, ends 2026-06-30.
    #[case(Date::constant(2025, 7, 1), "FY 2025–26")]
    #[case(Date::constant(2026, 7, 1), "FY 2026–27")]
    fn window_label_financial_year(#[case] start: Date, #[case] expected: &str) {
        assert_eq!(
            window_label(
                &Period::FinancialYear {
                    start_month: 7,
                    start_day: 1,
                },
                start
            ),
            expected
        );
    }

    #[rstest]
    /* January FY (e.g. US calendar FY): start_month=1. */
    #[case(Date::constant(2026, 1, 1), "FY 2026")]
    #[case(Date::constant(2025, 1, 1), "FY 2025")]
    fn window_label_financial_year_january(#[case] start: Date, #[case] expected: &str) {
        assert_eq!(
            window_label(
                &Period::FinancialYear {
                    start_month: 1,
                    start_day: 1,
                },
                start,
            ),
            expected
        );
    }

    #[rstest]
    /* Labels use "FY YYYY–YY" format regardless of FY start month — no month range shown. */
    /* Jul start (Australian): 2025-07-01 → FY 2025–26 */
    #[case(7, Date::constant(2025, 7, 1), "FY 2025–26")]
    /* Jan start (calendar FY): 2026-01-01 → FY 2026 (never touches 2027) */
    #[case(1, Date::constant(2026, 1, 1), "FY 2026")]
    /* Apr start: 2026-04-01 → FY 2026–27 */
    #[case(4, Date::constant(2026, 4, 1), "FY 2026–27")]
    fn window_label_financial_year_variants(
        #[case] start_month: u8,
        #[case] start: Date,
        #[case] expected: &str,
    ) {
        assert_eq!(
            window_label(
                &Period::FinancialYear {
                    start_month,
                    start_day: 1,
                },
                start,
            ),
            expected
        );
    }

    #[rstest]
    // Aus FY starting Jul 1: FQ1=Jul–Sep, FQ2=Oct–Dec, FQ3=Jan–Mar, FQ4=Apr–Jun.
    #[case(Date::constant(2026, 7, 1), "FQ1 2026/27")]
    #[case(Date::constant(2026, 10, 1), "FQ2 2026/27")]
    #[case(Date::constant(2027, 1, 1), "FQ3 2026/27")]
    #[case(Date::constant(2027, 4, 1), "FQ4 2026/27")]
    fn window_label_financial_quarter(#[case] start: Date, #[case] expected: &str) {
        assert_eq!(
            window_label(
                &Period::FinancialQuarter {
                    start_month: 7,
                    start_day: 1,
                },
                start
            ),
            expected
        );
    }

    #[rstest]
    // 2026-06-08 to 2026-06-21 — same month (7 fortnights after the anchor).
    #[case(Date::constant(2026, 6, 8), "8–21 Jun 2026")]
    // 2026-06-22 to 2026-07-05 — crosses a month boundary.
    #[case(Date::constant(2026, 6, 22), "22 Jun – 5 Jul 2026")]
    fn window_label_fortnightly(#[case] start: Date, #[case] expected: &str) {
        assert_eq!(
            window_label(
                &Period::Fortnightly {
                    anchor: Date::constant(2026, 3, 2)
                },
                start
            ),
            expected
        );
    }

    // MARK: step_window

    #[rstest]
    #[case(Date::constant(2026, 6, 1), true, Date::constant(2026, 7, 1))]
    #[case(Date::constant(2026, 6, 1), false, Date::constant(2026, 5, 1))]
    #[case(Date::constant(2026, 1, 1), false, Date::constant(2025, 12, 1))]
    #[case(Date::constant(2026, 12, 1), true, Date::constant(2027, 1, 1))]
    fn step_window_monthly(#[case] start: Date, #[case] forward: bool, #[case] expected: Date) {
        assert_eq!(step_window(&Period::Monthly, start, forward), expected);
    }

    #[rstest]
    #[case(Date::constant(2026, 6, 15), true, Date::constant(2026, 6, 22))]
    #[case(Date::constant(2026, 6, 15), false, Date::constant(2026, 6, 8))]
    fn step_window_weekly(#[case] start: Date, #[case] forward: bool, #[case] expected: Date) {
        assert_eq!(step_window(&Period::Weekly, start, forward), expected);
    }

    #[rstest]
    #[case(Date::constant(2026, 1, 1), true, Date::constant(2026, 4, 1))]
    #[case(Date::constant(2026, 4, 1), false, Date::constant(2026, 1, 1))]
    fn step_window_quarterly(#[case] start: Date, #[case] forward: bool, #[case] expected: Date) {
        assert_eq!(step_window(&Period::Quarterly, start, forward), expected);
    }

    #[rstest]
    #[case(Date::constant(2026, 1, 1), true, Date::constant(2027, 1, 1))]
    #[case(Date::constant(2026, 1, 1), false, Date::constant(2025, 1, 1))]
    fn step_window_calendar_year(
        #[case] start: Date,
        #[case] forward: bool,
        #[case] expected: Date,
    ) {
        assert_eq!(step_window(&Period::CalendarYear, start, forward), expected);
    }

    #[rstest]
    // Australian FY.
    #[case(Date::constant(2025, 7, 1), true, Date::constant(2026, 7, 1))]
    #[case(Date::constant(2026, 7, 1), false, Date::constant(2025, 7, 1))]
    fn step_window_financial_year(
        #[case] start: Date,
        #[case] forward: bool,
        #[case] expected: Date,
    ) {
        assert_eq!(
            step_window(
                &Period::FinancialYear {
                    start_month: 7,
                    start_day: 1,
                },
                start,
                forward
            ),
            expected
        );
    }

    #[rstest]
    /* January FY (e.g. US calendar FY): FY2026 = Jan 2026–Dec 2026. */
    #[case(Date::constant(2026, 1, 1), true, Date::constant(2027, 1, 1))]
    #[case(Date::constant(2027, 1, 1), false, Date::constant(2026, 1, 1))]
    fn step_window_financial_year_january(
        #[case] start: Date,
        #[case] forward: bool,
        #[case] expected: Date,
    ) {
        assert_eq!(
            step_window(
                &Period::FinancialYear {
                    start_month: 1,
                    start_day: 1,
                },
                start,
                forward
            ),
            expected
        );
    }

    #[rstest]
    /* January FQ: Q1 Jan, Q2 Apr, Q3 Jul, Q4 Oct. */
    #[case(Date::constant(2026, 1, 1), true, Date::constant(2026, 4, 1))]
    #[case(Date::constant(2026, 4, 1), true, Date::constant(2026, 7, 1))]
    #[case(Date::constant(2026, 7, 1), true, Date::constant(2026, 10, 1))]
    #[case(Date::constant(2026, 10, 1), true, Date::constant(2027, 1, 1))]
    /* Cross-FY-boundary backward: FQ1 Jan 2026 → FQ4 Oct 2025. */
    #[case(Date::constant(2026, 1, 1), false, Date::constant(2025, 10, 1))]
    fn step_window_financial_quarter_january(
        #[case] start: Date,
        #[case] forward: bool,
        #[case] expected: Date,
    ) {
        assert_eq!(
            step_window(
                &Period::FinancialQuarter {
                    start_month: 1,
                    start_day: 1,
                },
                start,
                forward
            ),
            expected
        );
    }

    #[rstest]
    #[case(Date::constant(2026, 7, 1), true, Date::constant(2026, 10, 1))]
    #[case(Date::constant(2026, 10, 1), true, Date::constant(2027, 1, 1))]
    #[case(Date::constant(2027, 1, 1), false, Date::constant(2026, 10, 1))]
    /* Cross-FY-boundary backward: FQ1 Jul 2026 → FQ4 Apr 2026 (same year). */
    #[case(Date::constant(2026, 7, 1), false, Date::constant(2026, 4, 1))]
    fn step_window_financial_quarter(
        #[case] start: Date,
        #[case] forward: bool,
        #[case] expected: Date,
    ) {
        assert_eq!(
            step_window(
                &Period::FinancialQuarter {
                    start_month: 7,
                    start_day: 1,
                },
                start,
                forward
            ),
            expected
        );
    }

    #[rstest]
    // 2026-06-08 is 7 fortnights after the anchor 2026-03-02.
    #[case(Date::constant(2026, 6, 8), true, Date::constant(2026, 6, 22))]
    #[case(Date::constant(2026, 6, 8), false, Date::constant(2026, 5, 25))]
    fn step_window_fortnightly(#[case] start: Date, #[case] forward: bool, #[case] expected: Date) {
        assert_eq!(
            step_window(
                &Period::Fortnightly {
                    anchor: Date::constant(2026, 3, 2)
                },
                start,
                forward
            ),
            expected
        );
    }

    #[test]
    fn fortnight_window_follows_the_period_anchor() {
        let p = Period::Fortnightly {
            anchor: Date::constant(2026, 3, 2),
        };
        assert_eq!(
            window_containing(&p, Date::constant(2026, 3, 20)),
            Date::constant(2026, 3, 16)
        );
    }

    #[rstest]
    #[case::jan_fy(
        1,
        1,
        Date::constant(2026, 5, 10),
        Date::constant(2026, 1, 1),
        "FY 2026"
    )]
    #[case::jul_fy(
        7,
        1,
        Date::constant(2026, 5, 10),
        Date::constant(2025, 7, 1),
        "FY 2025–26"
    )]
    fn fy_window_follows_the_period_start(
        #[case] start_month: u8,
        #[case] start_day: u8,
        #[case] on: Date,
        #[case] start: Date,
        #[case] label: &str,
    ) {
        let p = Period::FinancialYear {
            start_month,
            start_day,
        };
        assert_eq!(window_containing(&p, on), start);
        assert_eq!(window_label(&p, start), label);
    }

    #[test]
    fn fq_label_with_january_fy_start() {
        let p = Period::FinancialQuarter {
            start_month: 1,
            start_day: 1,
        };
        let start = window_containing(&p, Date::constant(2026, 5, 10));
        assert_eq!(start, Date::constant(2026, 4, 1));
        insta::assert_snapshot!(window_label(&p, start), @"FQ2 2026");
    }

    // MARK: window_containing

    #[rstest]
    #[case(
        Period::Monthly,
        Date::constant(2026, 6, 15),
        Date::constant(2026, 6, 1)
    )]
    #[case(
        Period::Quarterly,
        Date::constant(2026, 6, 15),
        Date::constant(2026, 4, 1)
    )]
    #[case(
        Period::CalendarYear,
        Date::constant(2026, 6, 15),
        Date::constant(2026, 1, 1)
    )]
    #[case(
        Period::Weekly,
        Date::constant(2026, 6, 17),
        Date::constant(2026, 6, 15)
    )]
    fn window_containing_snaps_to_window_start(
        #[case] period: Period,
        #[case] input: Date,
        #[case] expected: Date,
    ) {
        assert_eq!(window_containing(&period, input), expected);
    }

    // MARK: DisplayWindow::year

    #[rstest]
    #[case::all_time(DisplayWindow::AllTime, None)]
    #[case::month(
        DisplayWindow::Period { period: Period::Monthly, start: Date::constant(2025, 12, 1) },
        Some(2025)
    )]
    #[case::calendar_year(
        DisplayWindow::Period { period: Period::CalendarYear, start: Date::constant(2025, 1, 1) },
        Some(2025)
    )]
    #[case::week_across_new_year(
        DisplayWindow::Period { period: Period::Weekly, start: Date::constant(2025, 12, 29) },
        None
    )]
    #[case::financial_year(
        DisplayWindow::Period {
            period: Period::FinancialYear { start_month: 7, start_day: 1 },
            start: Date::constant(2025, 7, 1),
        },
        None
    )]
    fn display_window_year_is_set_only_within_one_calendar_year(
        #[case] window: DisplayWindow,
        #[case] expected: Option<i16>,
    ) {
        assert_eq!(window.year(), expected);
    }

    // MARK: is_outside_window

    #[rstest]
    // Monthly window starting 2026-06-01.
    #[case(Date::constant(2026, 6, 1), Date::constant(2026, 6, 15), false)] /* inside */
    #[case(Date::constant(2026, 6, 1), Date::constant(2026, 6, 1), false)] /* first day inside */
    #[case(Date::constant(2026, 6, 1), Date::constant(2026, 6, 30), false)] /* last day inside */
    #[case(Date::constant(2026, 6, 1), Date::constant(2026, 5, 31), true)] /* day before */
    #[case(Date::constant(2026, 6, 1), Date::constant(2026, 7, 1), true)] /* day after (exclusive end) */
    fn is_outside_window_monthly(
        #[case] window_start: Date,
        #[case] date: Date,
        #[case] expected: bool,
    ) {
        assert_eq!(
            is_outside_window(&Period::Monthly, window_start, date),
            expected
        );
    }

    #[rstest]
    // Calendar-year window starting 2025-01-01.
    #[case(Date::constant(2025, 1, 1), Date::constant(2025, 12, 31), false)] /* inside */
    #[case(Date::constant(2025, 1, 1), Date::constant(2026, 1, 1), true)] /* next year */
    #[case(Date::constant(2025, 1, 1), Date::constant(2024, 12, 31), true)] /* prev year */
    fn is_outside_window_calendar_year(
        #[case] window_start: Date,
        #[case] date: Date,
        #[case] expected: bool,
    ) {
        assert_eq!(
            is_outside_window(&Period::CalendarYear, window_start, date),
            expected
        );
    }

    // MARK: DisplayWindow

    #[test]
    fn all_time_has_no_bounds_and_contains_everything() {
        let w = DisplayWindow::AllTime;
        assert_eq!(w.bounds(), (None, None));
        assert!(w.contains(Date::constant(1990, 1, 1)));
        assert_eq!(w.label(), "all time");
        assert_eq!(w.period(), None);
    }

    #[test]
    fn period_window_bounds_are_half_open() {
        let w = DisplayWindow::Period {
            period: Period::Monthly,
            start: Date::constant(2026, 6, 1),
        };
        assert_eq!(
            w.bounds(),
            (
                Some(Date::constant(2026, 6, 1)),
                Some(Date::constant(2026, 7, 1))
            )
        );
        assert!(w.contains(Date::constant(2026, 6, 30)));
        assert!(!w.contains(Date::constant(2026, 7, 1)));
        assert_eq!(w.label(), "June 2026");
        assert_eq!(w.period(), Some(&Period::Monthly));
    }

    #[test]
    fn all_time_never_excludes_a_date() {
        let w = DisplayWindow::AllTime;
        assert_eq!(w.period_excluding(Date::constant(1990, 1, 1)), None);
        assert_eq!(w.period_excluding(Date::constant(2099, 12, 31)), None);
    }

    #[test]
    fn period_window_excludes_dates_outside_its_half_open_range() {
        let w = DisplayWindow::Period {
            period: Period::Monthly,
            start: Date::constant(2026, 6, 1),
        };
        assert_eq!(w.period_excluding(Date::constant(2026, 6, 1)), None);
        assert_eq!(w.period_excluding(Date::constant(2026, 6, 30)), None);
        assert_eq!(
            w.period_excluding(Date::constant(2026, 5, 31)),
            Some(&Period::Monthly)
        );
        assert_eq!(
            w.period_excluding(Date::constant(2026, 7, 1)),
            Some(&Period::Monthly)
        );
    }
}
