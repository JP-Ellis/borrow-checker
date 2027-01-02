//! Which statement a date falls on.

use bc_sdk::Date;

/// A statement, named by its close date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Statement {
    /// The last day the statement covers.
    pub close: Date,
}

impl Statement {
    /// The statement holding `date`: the one of the first close on or after it.
    pub fn containing(date: Date, close_day: u8) -> Self {
        let this_month = Self::closing_in(date.year, date.month, close_day);
        if date <= this_month.close {
            this_month
        } else {
            this_month.next(close_day)
        }
    }

    /// The statement a `YYYY-MM` label names, or `None` when the text is not a
    /// month.
    pub fn from_label(label: &str, close_day: u8) -> Option<Self> {
        let (year, month) = label.split_once('-')?;
        let digits = |text: &str, len: usize| {
            text.len() == len && text.bytes().all(|byte| byte.is_ascii_digit())
        };
        if !digits(year, 4) || !digits(month, 2) {
            return None;
        }
        let month = month.parse().ok().filter(|m| (1..=12).contains(m))?;
        Some(Self::closing_in(year.parse().ok()?, month, close_day))
    }

    /// The month of the close, as `YYYY-MM`.
    pub fn label(&self) -> String {
        format!("{:04}-{:02}", self.close.year, self.close.month)
    }

    /// Whether [`Statement::from_label`] reads the label back, which holds four
    /// digits for the year.
    pub fn has_label(&self) -> bool {
        (0..=9999).contains(&self.close.year)
    }

    /// The first day the statement covers.
    pub fn open(&self, close_day: u8) -> Date {
        next_day(self.previous(close_day).close)
    }

    /// The statement after this one.
    pub fn next(&self, close_day: u8) -> Self {
        let (year, month) = match self.close.month {
            12 => (self.close.year + 1, 1),
            month => (self.close.year, month + 1),
        };
        Self::closing_in(year, month, close_day)
    }

    /// The statement before this one.
    pub fn previous(&self, close_day: u8) -> Self {
        let (year, month) = match self.close.month {
            1 => (self.close.year - 1, 12),
            month => (self.close.year, month - 1),
        };
        Self::closing_in(year, month, close_day)
    }

    /// The statement that closes in `month`, on its last day when the month is
    /// shorter than `close_day`.
    fn closing_in(year: i32, month: u8, close_day: u8) -> Self {
        let day = close_day.min(days_in_month(year, month));
        Self {
            close: Date::new(year, month, day),
        }
    }
}

/// Every statement from the one holding `first` to the one holding `last`,
/// oldest first.
pub fn statements_between(first: Date, last: Date, close_day: u8) -> Vec<Statement> {
    let end = Statement::containing(last, close_day);
    std::iter::successors(Some(Statement::containing(first, close_day)), |statement| {
        Some(statement.next(close_day))
    })
    .take_while(|statement| *statement <= end)
    .collect()
}

/// The number of days in `month` of `year`.
fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 31,
    }
}

/// The day after `date`.
fn next_day(date: Date) -> Date {
    if date.day < days_in_month(date.year, date.month) {
        Date::new(date.year, date.month, date.day + 1)
    } else if date.month < 12 {
        Date::new(date.year, date.month + 1, 1)
    } else {
        Date::new(date.year + 1, 1, 1)
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    fn date((year, month, day): (i32, u8, u8)) -> Date {
        Date::new(year, month, day)
    }

    /// Every day of `year`, in order.
    fn days_of(year: i32) -> impl Iterator<Item = Date> {
        (1..=12).flat_map(move |month| {
            (1..=31).filter_map(move |day| Date::try_new(year, month, day).ok())
        })
    }

    #[rstest]
    #[case::mid_cycle((2026, 12, 3), 15, (2026, 12, 15))]
    #[case::on_the_close((2026, 12, 15), 15, (2026, 12, 15))]
    #[case::day_after_close((2026, 12, 16), 15, (2027, 1, 15))]
    #[case::close_31_in_february((2027, 2, 10), 31, (2027, 2, 28))]
    #[case::close_31_in_leap_february((2028, 2, 10), 31, (2028, 2, 29))]
    #[case::close_30_last_day_of_february((2027, 2, 28), 30, (2027, 2, 28))]
    #[case::close_30_first_of_march((2027, 3, 1), 30, (2027, 3, 30))]
    #[case::close_31_in_february_2100((2100, 2, 10), 31, (2100, 2, 28))]
    fn containing_finds_the_first_close_on_or_after(
        #[case] on: (i32, u8, u8),
        #[case] close_day: u8,
        #[case] close: (i32, u8, u8),
    ) {
        assert_eq!(
            Statement::containing(date(on), close_day).close,
            date(close)
        );
    }

    #[test]
    fn a_statement_opens_the_day_after_the_previous_close() {
        let statement = Statement::containing(date((2026, 12, 15)), 15);

        assert_eq!(statement.open(15), date((2026, 11, 16)));
    }

    #[test]
    fn with_close_31_march_opens_on_the_first() {
        let statement = Statement::containing(date((2027, 3, 31)), 31);

        assert_eq!(statement.open(31), date((2027, 3, 1)));
    }

    #[rstest]
    fn every_day_of_two_years_is_in_exactly_one_statement(
        #[values(1, 15, 28, 29, 30, 31)] close_day: u8,
    ) {
        let mut before = None;
        for day in days_of(2027).chain(days_of(2028)) {
            let statement = Statement::containing(day, close_day);

            assert!(before <= Some(statement), "{day:?} goes back");
            assert!(
                statement.open(close_day) <= day && day <= statement.close,
                "{day:?} is outside {statement:?}"
            );
            before = Some(statement);
        }
    }

    #[test]
    fn labels_round_trip() {
        let statement = Statement::containing(date((2027, 2, 1)), 31);

        assert_eq!(statement.label(), "2027-02");
        assert_eq!(Statement::from_label("2027-02", 31), Some(statement));
    }

    #[rstest]
    #[case::month_13("2026-13")]
    #[case::month_zero("2026-00")]
    #[case::one_digit_month("2026-1")]
    #[case::signed_month("2026-+1")]
    #[case::words("soon")]
    fn from_label_refuses_what_is_not_a_month(#[case] label: &str) {
        assert_eq!(Statement::from_label(label, 15), None);
    }

    #[test]
    fn statements_between_is_inclusive_and_ordered() {
        let labels: Vec<String> = statements_between(date((2026, 11, 20)), date((2027, 1, 2)), 15)
            .iter()
            .map(Statement::label)
            .collect();

        assert_eq!(labels, ["2026-12", "2027-01"]);
    }
}
