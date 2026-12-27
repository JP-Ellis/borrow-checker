//! Budget period types with embedded anchor data and jiff computation methods.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]

use jiff::civil::Date;
use serde::Deserialize;
use serde::Serialize;
use ts_rs::TS;

/// Error returned when constructing a validated [`Period`] variant.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum BuildError {
    /// A `Custom` period requires a positive total duration; all of `days`,
    /// `weeks`, and `months` were either `None` or `Some(0)`.
    #[error("custom period must specify a positive duration via days, weeks, or months")]
    CustomNoDuration,
    /// `start_month` must be 1–12.
    #[error("invalid month {0}: must be 1–12")]
    InvalidMonth(u8),
    /// `start_day` must be 1–28.
    ///
    /// The upper bound is 28 (not 31) so the date is valid for **every** month,
    /// including February in non-leap years. This allows `start_month` and
    /// `start_day` to be validated independently without cross-field logic.
    #[error("invalid day {0}: must be 1–28")]
    InvalidDay(u8),
}

/// A recurring budget period.
///
/// Deserialisation validates through the constructors, so a decoded value
/// never carries an out-of-range month or day, or a zero-length `Custom`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
#[serde(rename_all = "snake_case", tag = "type", try_from = "RawPeriod")]
pub enum Period {
    /// Every calendar day.
    Daily,
    /// Every 7 days.
    Weekly,
    /// Every 14 days, anchored to a specific date.
    ///
    /// `anchor` is any date within the desired fortnightly cycle;
    /// arithmetic uses distance-from-anchor modulo 14.
    #[serde(alias = "biweekly")]
    Fortnightly {
        /// Any date within the cycle; defines the phase.
        #[ts(type = "string")]
        anchor: Date,
    },
    /// Calendar month.
    Monthly,
    /// Calendar quarter (Jan/Apr/Jul/Oct).
    Quarterly,
    /// Financial year with configurable start.
    FinancialYear {
        /// 1-based month (1–12).
        start_month: u8,
        /// 1-based day of month (1–28).
        ///
        /// Capped at 28 to remain valid for every month (including February in
        /// non-leap years), avoiding cross-field validation of `(month, day)`.
        start_day: u8,
    },
    /// Financial quarter aligned to a configurable financial year start.
    ///
    /// Q1 is the first 3 months of the financial year, Q2 the next 3, and
    /// so on.
    ///
    /// # Example
    ///
    /// ```
    /// use bc_period::Period;
    /// let fq = Period::financial_quarter(7, 1)?;
    /// // FY26Q1 (AU): 2026-07-01 to 2026-10-01
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    FinancialQuarter {
        /// 1-based month (1–12). See [`BuildError::InvalidMonth`].
        start_month: u8,
        /// 1-based day of month (1–28). See [`BuildError::InvalidDay`].
        ///
        /// Capped at 28 to remain valid for every month (including February
        /// in non-leap years), avoiding cross-field validation of
        /// `(month, day)`.
        start_day: u8,
    },
    /// Calendar year (1 January).
    CalendarYear,
    /// Arbitrary duration; at least one field is `Some`.
    ///
    /// **Iteration semantics:** `Custom` has no fixed anchor date, so
    /// `period_start_on_or_before` returns the queried date itself as the period
    /// start. This means `range_containing(d)` always returns `[d, d + duration)`,
    /// and `iter_from(d)` yields periods starting exactly at each successive
    /// boundary from `d`. Callers should supply a consistent start date (e.g.
    /// the date of the first transaction) to obtain meaningful non-overlapping
    /// periods.
    Custom {
        /// Days component.
        days: Option<u32>,
        /// Weeks component.
        weeks: Option<u32>,
        /// Months component.
        months: Option<u32>,
    },
}

/// Unvalidated mirror of [`Period`] that `Period` deserialises through.
///
/// Its serde attributes must match `Period`'s exactly.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
#[cfg_attr(
    not(test),
    expect(
        clippy::missing_docs_in_private_items,
        reason = "field-for-field mirror of the documented `Period` variants"
    )
)]
enum RawPeriod {
    Daily,
    Weekly,
    #[serde(alias = "biweekly")]
    Fortnightly {
        anchor: Date,
    },
    Monthly,
    Quarterly,
    FinancialYear {
        start_month: u8,
        start_day: u8,
    },
    FinancialQuarter {
        start_month: u8,
        start_day: u8,
    },
    CalendarYear,
    Custom {
        days: Option<u32>,
        weeks: Option<u32>,
        months: Option<u32>,
    },
}

impl TryFrom<RawPeriod> for Period {
    type Error = BuildError;

    #[inline]
    fn try_from(raw: RawPeriod) -> Result<Self, Self::Error> {
        match raw {
            RawPeriod::Daily => Ok(Self::Daily),
            RawPeriod::Weekly => Ok(Self::Weekly),
            RawPeriod::Fortnightly { anchor } => Ok(Self::Fortnightly { anchor }),
            RawPeriod::Monthly => Ok(Self::Monthly),
            RawPeriod::Quarterly => Ok(Self::Quarterly),
            RawPeriod::CalendarYear => Ok(Self::CalendarYear),
            RawPeriod::FinancialYear {
                start_month,
                start_day,
            } => Self::financial_year(start_month, start_day),
            RawPeriod::FinancialQuarter {
                start_month,
                start_day,
            } => Self::financial_quarter(start_month, start_day),
            RawPeriod::Custom {
                days,
                weeks,
                months,
            } => Self::custom(days, weeks, months),
        }
    }
}

impl Period {
    /// Returns a compact human-readable label for this period.
    ///
    /// `Custom` lists its non-zero components, months first, as in
    /// `"every 1 month 15 days"`.
    #[must_use = "returns a new label string describing the period"]
    #[inline]
    pub fn label(&self) -> String {
        match self {
            Self::Daily => "daily".to_owned(),
            Self::Weekly => "weekly".to_owned(),
            Self::Fortnightly { .. } => "fortnightly".to_owned(),
            Self::Monthly => "monthly".to_owned(),
            Self::Quarterly => "quarterly".to_owned(),
            Self::CalendarYear => "calendar year".to_owned(),
            Self::FinancialYear { .. } => "financial year".to_owned(),
            Self::FinancialQuarter { .. } => "financial quarter".to_owned(),
            Self::Custom {
                days,
                weeks,
                months,
            } => {
                let parts: Vec<String> = [(months, "month"), (weeks, "week"), (days, "day")]
                    .into_iter()
                    .filter_map(|(count, unit)| {
                        let n = (*count)?;
                        (n != 0).then(|| format!("{n} {unit}{}", if n == 1 { "" } else { "s" }))
                    })
                    .collect();
                format!("every {}", parts.join(" "))
            }
        }
    }

    /// Constructs a validated `Custom` period.
    ///
    /// # Errors
    ///
    /// Returns [`BuildError::CustomNoDuration`] if the total duration is zero
    /// (i.e. all three components are `None` or `Some(0)`).
    #[inline]
    pub fn custom(
        days: Option<u32>,
        weeks: Option<u32>,
        months: Option<u32>,
    ) -> Result<Self, BuildError> {
        if days.unwrap_or(0) == 0 && weeks.unwrap_or(0) == 0 && months.unwrap_or(0) == 0 {
            return Err(BuildError::CustomNoDuration);
        }
        Ok(Self::Custom {
            days,
            weeks,
            months,
        })
    }

    /// Constructs a validated `FinancialYear` period.
    ///
    /// # Errors
    ///
    /// Returns [`BuildError::InvalidMonth`] if `start_month` is outside 1–12.
    /// Returns [`BuildError::InvalidDay`] if `start_day` is outside 1–28.
    /// The day is capped at 28 (rather than the calendar maximum) so that the
    /// start date is valid in every month, including February in non-leap years.
    #[inline]
    pub fn financial_year(start_month: u8, start_day: u8) -> Result<Self, BuildError> {
        if !(1..=12).contains(&start_month) {
            return Err(BuildError::InvalidMonth(start_month));
        }
        if !(1..=28).contains(&start_day) {
            return Err(BuildError::InvalidDay(start_day));
        }
        Ok(Self::FinancialYear {
            start_month,
            start_day,
        })
    }

    /// Constructs a validated `FinancialQuarter` period.
    ///
    /// # Arguments
    ///
    /// * `start_month` - 1-based month (1–12) of the financial year start.
    /// * `start_day` - 1-based day (1–28) of the financial year start.
    ///
    /// # Returns
    ///
    /// A `FinancialQuarter` period anchored to the given financial year start.
    ///
    /// # Errors
    ///
    /// Returns [`BuildError::InvalidMonth`] if `start_month` is outside 1–12.
    /// Returns [`BuildError::InvalidDay`] if `start_day` is outside 1–28.
    /// The day is capped at 28 (rather than the calendar maximum) so that
    /// the start date is valid in every month, including February in
    /// non-leap years.
    ///
    /// # Example
    ///
    /// ```
    /// use bc_period::Period;
    /// let fq = Period::financial_quarter(7, 1)?;
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    #[inline]
    pub fn financial_quarter(start_month: u8, start_day: u8) -> Result<Self, BuildError> {
        if !(1..=12).contains(&start_month) {
            return Err(BuildError::InvalidMonth(start_month));
        }
        if !(1..=28).contains(&start_day) {
            return Err(BuildError::InvalidDay(start_day));
        }
        Ok(Self::FinancialQuarter {
            start_month,
            start_day,
        })
    }

    /// Returns the `[start, end)` date range of the period containing `date`.
    #[inline]
    #[must_use = "returns the `[start, end)` range of the period holding `date`"]
    pub fn range_containing(&self, date: Date) -> (Date, Date) {
        let start = self.period_start_on_or_before(date);
        let end = self.advance(start);
        (start, end)
    }

    /// Returns the start date of the next period after `date`.
    #[inline]
    #[must_use = "returns the next period's start; `date` is not modified"]
    pub fn next_after(&self, date: Date) -> Date {
        self.advance(self.period_start_on_or_before(date))
    }

    /// Yields the start date of each period from `start` onwards.
    ///
    /// Returns a `'static` iterator because all variant data (`Date`, `u8`, `u32`)
    /// is `Copy` and captured by value; no borrow of `self` escapes.
    #[inline]
    pub fn iter_from(&self, start: Date) -> impl Iterator<Item = Date> + 'static {
        let period = self.clone();
        let mut current = period.period_start_on_or_before(start);
        if current < start {
            current = period.advance(current);
        }
        core::iter::from_fn(move || {
            let result = current;
            current = period.advance(current);
            Some(result)
        })
    }

    /// Returns the first day of the period that contains `date`.
    ///
    /// `Daily` returns `date`. So does `Custom`, which has no fixed phase.
    ///
    /// # Panics
    ///
    /// Panics for a `FinancialYear` or `FinancialQuarter` built by literal with
    /// a month outside 1–12 or a day outside 1–28. The constructors and
    /// deserialisation validate both.
    #[inline]
    #[must_use = "returns the containing period's start; `date` is not modified"]
    #[expect(
        clippy::too_many_lines,
        reason = "match arms for each variant are clear and self-contained; extracting would obscure the logic"
    )]
    pub fn period_start_on_or_before(&self, date: Date) -> Date {
        match self {
            Self::Weekly => {
                // Start of ISO week: to_monday_one_offset() returns i8 with Monday=1, Sunday=7.
                // Subtract (offset - 1) days to reach Monday.
                #[expect(
                    clippy::arithmetic_side_effects,
                    reason = "to_monday_one_offset() returns 1–7; subtracting 1 is always in range [0, 6]"
                )]
                let dow = i64::from(date.weekday().to_monday_one_offset()) - 1;
                date.saturating_sub(jiff::Span::new().days(dow))
            }
            Self::Fortnightly { anchor } => {
                // get_days() returns i32; cast to i64 for rem_euclid arithmetic.
                #[expect(
                    clippy::arithmetic_side_effects,
                    reason = "Date - Date returns a Span; get_days() is i32 and i64::from is safe"
                )]
                let diff = i64::from((date - *anchor).get_days());
                // rem_euclid guarantees a non-negative result in [0, 13]
                let phase = diff.rem_euclid(14);
                date.saturating_sub(jiff::Span::new().days(phase))
            }
            Self::Monthly => {
                #[expect(
                    clippy::expect_used,
                    reason = "year and month are taken from an existing valid Date; day=1 is always valid"
                )]
                let d = Date::new(date.year(), date.month(), 1)
                    .expect("year and month from existing date are always valid");
                d
            }
            Self::Quarterly => {
                #[expect(
                    clippy::arithmetic_side_effects,
                    reason = "month is 1–12; the arithmetic maps it to the quarter start 1, 4, 7, or 10"
                )]
                #[expect(
                    clippy::integer_division,
                    reason = "integer division by 3 is intentional: maps months to quarters"
                )]
                #[expect(
                    clippy::integer_division_remainder_used,
                    reason = "integer division by 3 is intentional: maps months to quarters"
                )]
                let q_month = ((i16::from(date.month()) - 1) / 3) * 3 + 1;
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "q_month is always 1, 4, 7, or 10 — fits in i8"
                )]
                #[expect(
                    clippy::as_conversions,
                    reason = "q_month is bounded to 1, 4, 7, or 10 by construction; cast is safe"
                )]
                let q_month_i8 = q_month as i8;
                #[expect(
                    clippy::expect_used,
                    reason = "quarter start is always 1, 4, 7, or 10 with day=1; always a valid date"
                )]
                let d = Date::new(date.year(), q_month_i8, 1)
                    .expect("quarter start month is always valid");
                d
            }
            Self::FinancialYear {
                start_month,
                start_day,
            } => {
                #[expect(
                    clippy::cast_possible_wrap,
                    reason = "start_month is validated to 1–12 at construction; fits in i8"
                )]
                #[expect(
                    clippy::as_conversions,
                    reason = "start_month is validated to 1–12 at construction; cast is safe"
                )]
                let sm = *start_month as i8;
                #[expect(
                    clippy::cast_possible_wrap,
                    reason = "start_day is validated to 1–28 at construction; fits in i8"
                )]
                #[expect(
                    clippy::as_conversions,
                    reason = "start_day is validated to 1–28 at construction; cast is safe"
                )]
                let sd = *start_day as i8;
                #[expect(
                    clippy::expect_used,
                    reason = "month/day were validated at construction of FinancialYear"
                )]
                let this_year = Date::new(date.year(), sm, sd)
                    .expect("FinancialYear was validated at construction");
                if date >= this_year {
                    this_year
                } else {
                    #[expect(
                        clippy::arithmetic_side_effects,
                        reason = "subtracting 1 from a valid i16 year is safe for any realistic year"
                    )]
                    #[expect(
                        clippy::expect_used,
                        reason = "prior year with validated month/day is always a valid date"
                    )]
                    Date::new(date.year() - 1, sm, sd).expect("prior year FY start is valid")
                }
            }
            Self::CalendarYear => {
                #[expect(
                    clippy::expect_used,
                    reason = "January 1 of any year is always a valid date"
                )]
                let d = Date::new(date.year(), 1, 1).expect("Jan 1 is always valid");
                d
            }
            Self::Custom { .. } => {
                // Custom has no anchor; treat date as-is (period start = date itself)
                date
            }
            Self::Daily => date,
            Self::FinancialQuarter {
                start_month,
                start_day,
            } => {
                #[expect(
                    clippy::cast_possible_wrap,
                    reason = "start_month is validated to 1–12 at construction; fits in i8"
                )]
                #[expect(
                    clippy::as_conversions,
                    reason = "start_month is validated to 1–12 at construction; cast is safe"
                )]
                let sm = *start_month as i8;
                #[expect(
                    clippy::cast_possible_wrap,
                    reason = "start_day is validated to 1–28 at construction; fits in i8"
                )]
                #[expect(
                    clippy::as_conversions,
                    reason = "start_day is validated to 1–28 at construction; cast is safe"
                )]
                let sd = *start_day as i8;
                #[expect(
                    clippy::expect_used,
                    reason = "month/day were validated at construction of FinancialQuarter"
                )]
                let this_year = Date::new(date.year(), sm, sd)
                    .expect("FinancialQuarter was validated at construction");
                let fy_start = if date >= this_year {
                    this_year
                } else {
                    #[expect(
                        clippy::arithmetic_side_effects,
                        reason = "subtracting 1 from a valid i16 year is safe for any realistic year"
                    )]
                    #[expect(
                        clippy::expect_used,
                        reason = "prior year with validated month/day is always a valid date"
                    )]
                    Date::new(date.year() - 1, sm, sd).expect("prior year FQ start is valid")
                };
                let q2 = fy_start.saturating_add(jiff::Span::new().months(3));
                let q3 = fy_start.saturating_add(jiff::Span::new().months(6));
                let q4 = fy_start.saturating_add(jiff::Span::new().months(9));
                if date >= q4 {
                    q4
                } else if date >= q3 {
                    q3
                } else if date >= q2 {
                    q2
                } else {
                    fy_start
                }
            }
        }
    }

    /// Advances a period start date by one period length.
    #[inline]
    #[must_use = "returns the advanced date and leaves `date` unmodified"]
    pub fn advance(&self, date: Date) -> Date {
        match self {
            Self::Daily => date.saturating_add(jiff::Span::new().days(1)),
            Self::Weekly => date.saturating_add(jiff::Span::new().weeks(1)),
            Self::Fortnightly { .. } => date.saturating_add(jiff::Span::new().weeks(2)),
            Self::Monthly => date.saturating_add(jiff::Span::new().months(1)),
            Self::Quarterly | Self::FinancialQuarter { .. } => {
                date.saturating_add(jiff::Span::new().months(3))
            }
            Self::FinancialYear { .. } | Self::CalendarYear => {
                date.saturating_add(jiff::Span::new().years(1))
            }
            Self::Custom {
                days,
                weeks,
                months,
            } => date.saturating_add(
                jiff::Span::new()
                    .days(i64::from(days.unwrap_or(0)))
                    .weeks(i64::from(weeks.unwrap_or(0)))
                    .months(i64::from(months.unwrap_or(0))),
            ),
        }
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use insta::assert_snapshot;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::daily(Period::Daily)]
    #[case::weekly(Period::Weekly)]
    #[case::fortnightly(Period::Fortnightly { anchor: date(2026, 3, 2) })]
    #[case::monthly(Period::Monthly)]
    #[case::quarterly(Period::Quarterly)]
    #[case::calendar_year(Period::CalendarYear)]
    #[case::fy(Period::FinancialYear { start_month: 1, start_day: 1 })]
    #[case::fq(Period::FinancialQuarter { start_month: 4, start_day: 6 })]
    #[case::custom(Period::Custom { days: Some(10), weeks: None, months: Some(1) })]
    fn serde_round_trip(#[case] period: Period) {
        let json = serde_json::to_string(&period).expect("serialise");
        assert_eq!(
            serde_json::from_str::<Period>(&json).expect("deserialise"),
            period
        );
    }

    #[test]
    fn wire_shape_of_every_variant() {
        let all = [
            Period::Daily,
            Period::Weekly,
            Period::Fortnightly {
                anchor: date(2026, 3, 2),
            },
            Period::Monthly,
            Period::Quarterly,
            Period::CalendarYear,
            Period::FinancialYear {
                start_month: 1,
                start_day: 1,
            },
            Period::FinancialQuarter {
                start_month: 4,
                start_day: 6,
            },
            Period::Custom {
                days: Some(10),
                weeks: None,
                months: Some(1),
            },
        ];
        let lines: Vec<String> = all
            .iter()
            .map(|p| serde_json::to_string(p).expect("serialise"))
            .collect();
        assert_snapshot!(lines.join("\n"));
    }

    #[test]
    fn fortnightly_requires_anchor() {
        let p = Period::Fortnightly {
            anchor: date(2026, 1, 1),
        };
        assert!(matches!(p, Period::Fortnightly { .. }));
    }

    #[test]
    #[expect(
        clippy::unwrap_used,
        reason = "unwrap/unwrap_err in tests is acceptable to assert the expected Ok/Err state"
    )]
    fn financial_year_constructor_validates_month() {
        _ = Period::financial_year(13, 1).unwrap_err();
        _ = Period::financial_year(0, 1).unwrap_err();
        _ = Period::financial_year(7, 1).unwrap();
    }

    #[test]
    #[expect(
        clippy::unwrap_used,
        reason = "unwrap/unwrap_err in tests is acceptable to assert the expected Ok/Err state"
    )]
    fn financial_year_constructor_validates_day() {
        _ = Period::financial_year(7, 0).unwrap_err();
        _ = Period::financial_year(7, 29).unwrap_err();
        _ = Period::financial_year(7, 28).unwrap();
    }

    #[test]
    #[expect(
        clippy::unwrap_used,
        reason = "unwrap/unwrap_err in tests is acceptable to assert the expected Ok/Err state"
    )]
    fn custom_constructor_rejects_all_none() {
        _ = Period::custom(None, None, None).unwrap_err();
        _ = Period::custom(Some(30), None, None).unwrap();
    }

    #[test]
    #[expect(
        clippy::unwrap_used,
        reason = "unwrap/unwrap_err in tests is acceptable to assert the expected Ok/Err state"
    )]
    fn custom_constructor_rejects_all_zero() {
        _ = Period::custom(Some(0), Some(0), Some(0)).unwrap_err();
        _ = Period::custom(Some(0), None, None).unwrap_err();
        _ = Period::custom(None, Some(0), Some(1)).unwrap();
    }

    #[test]
    fn range_containing_weekly() {
        // 2026-03-23 is a Monday; weekly range should start on Monday
        let (start, end) = Period::Weekly.range_containing(date(2026, 3, 23));
        assert!(start <= date(2026, 3, 23));
        assert!(date(2026, 3, 23) < end);
    }

    #[test]
    fn iter_from_yields_sequential_months() {
        let periods: Vec<_> = Period::Monthly
            .iter_from(date(2026, 1, 1))
            .take(3)
            .collect();
        #[expect(
            clippy::indexing_slicing,
            reason = "we just collected exactly 3 elements with .take(3); indices 0, 1, 2 are valid"
        )]
        {
            assert_eq!(periods[0], date(2026, 1, 1));
            assert_eq!(periods[1], date(2026, 2, 1));
            assert_eq!(periods[2], date(2026, 3, 1));
        }
    }

    #[test]
    fn period_variants_exist() {
        _ = (
            Period::Weekly,
            Period::Monthly,
            Period::Quarterly,
            Period::CalendarYear,
            Period::Daily,
        );
    }

    #[test]
    fn custom_period_days() {
        let p = Period::Custom {
            days: Some(30),
            weeks: None,
            months: None,
        };
        assert!(matches!(p, Period::Custom { days: Some(30), .. }));
    }

    #[test]
    #[expect(
        clippy::unwrap_used,
        reason = "unwrap/unwrap_err in tests is acceptable to assert the expected Ok/Err state"
    )]
    fn financial_quarter_constructor_validates_month() {
        _ = Period::financial_quarter(13, 1).unwrap_err();
        _ = Period::financial_quarter(0, 1).unwrap_err();
        _ = Period::financial_quarter(7, 1).unwrap();
    }

    #[test]
    #[expect(
        clippy::unwrap_used,
        reason = "unwrap/unwrap_err in tests is acceptable to assert the expected Ok/Err state"
    )]
    fn financial_quarter_constructor_validates_day() {
        _ = Period::financial_quarter(7, 0).unwrap_err();
        _ = Period::financial_quarter(7, 29).unwrap_err();
        _ = Period::financial_quarter(7, 28).unwrap();
    }

    #[test]
    #[expect(
        clippy::unwrap_used,
        reason = "unwrap is acceptable in tests to construct valid test fixtures"
    )]
    fn financial_quarter_au_boundaries() {
        let fq = Period::financial_quarter(7, 1).unwrap();

        // Q1: 2026-07-01 – 2026-09-30
        assert_eq!(
            fq.range_containing(date(2026, 7, 1)),
            (date(2026, 7, 1), date(2026, 10, 1))
        );
        assert_eq!(
            fq.range_containing(date(2026, 9, 30)),
            (date(2026, 7, 1), date(2026, 10, 1))
        );
        // Q2: 2026-10-01 – 2026-12-31
        assert_eq!(
            fq.range_containing(date(2026, 10, 1)),
            (date(2026, 10, 1), date(2027, 1, 1))
        );
        // Q3: 2027-01-01 – 2027-03-31
        assert_eq!(
            fq.range_containing(date(2027, 1, 1)),
            (date(2027, 1, 1), date(2027, 4, 1))
        );
        // Q4: 2027-04-01 – 2027-06-30
        assert_eq!(
            fq.range_containing(date(2027, 4, 1)),
            (date(2027, 4, 1), date(2027, 7, 1))
        );
        assert_eq!(
            fq.range_containing(date(2027, 6, 30)),
            (date(2027, 4, 1), date(2027, 7, 1))
        );
        // Date before FY start in the same calendar year falls into prior FY Q4
        assert_eq!(
            fq.range_containing(date(2026, 5, 15)),
            (date(2026, 4, 1), date(2026, 7, 1))
        );
    }

    #[test]
    #[expect(
        clippy::unwrap_used,
        reason = "unwrap is acceptable in tests to construct valid test fixtures"
    )]
    fn financial_quarter_iter_from_yields_sequential_quarters() {
        let fq = Period::financial_quarter(7, 1).unwrap();
        let quarters: Vec<_> = fq.iter_from(date(2026, 7, 1)).take(5).collect();
        #[expect(
            clippy::indexing_slicing,
            reason = "we just collected exactly 5 elements with .take(5); indices 0–4 are valid"
        )]
        {
            assert_eq!(quarters[0], date(2026, 7, 1));
            assert_eq!(quarters[1], date(2026, 10, 1));
            assert_eq!(quarters[2], date(2027, 1, 1));
            assert_eq!(quarters[3], date(2027, 4, 1));
            assert_eq!(quarters[4], date(2027, 7, 1));
        }
    }

    #[test]
    fn daily_serialises_as_type_daily() {
        let json = serde_json::to_string(&Period::Daily).expect("serialise");
        assert_eq!(json, r#"{"type":"daily"}"#);
        let back: Period = serde_json::from_str(&json).expect("deserialise");
        assert_eq!(back, Period::Daily);
    }

    #[test]
    fn range_containing_daily_is_the_day_itself() {
        let (start, end) = Period::Daily.range_containing(date(2026, 1, 31));
        assert_eq!(start, date(2026, 1, 31));
        assert_eq!(end, date(2026, 2, 1));
    }

    #[test]
    fn daily_advance_crosses_a_month_boundary() {
        assert_eq!(Period::Daily.advance(date(2026, 2, 28)), date(2026, 3, 1));
    }

    #[rstest]
    #[case::zero_custom(r#"{"type":"custom","days":0,"weeks":null,"months":null}"#)]
    #[case::empty_custom(r#"{"type":"custom","days":null,"weeks":null,"months":null}"#)]
    #[case::month_13(r#"{"type":"financial_year","start_month":13,"start_day":1}"#)]
    #[case::day_29(r#"{"type":"financial_quarter","start_month":7,"start_day":29}"#)]
    fn deserialise_rejects_invalid(#[case] json: &str) {
        serde_json::from_str::<Period>(json).expect_err("must be rejected");
    }

    #[test]
    fn deserialise_accepts_biweekly_alias() {
        let p: Period =
            serde_json::from_str(r#"{"type":"biweekly","anchor":"2026-03-02"}"#).expect("alias");
        assert_eq!(
            p,
            Period::Fortnightly {
                anchor: date(2026, 3, 2)
            }
        );
    }

    #[rstest]
    #[case::daily(Period::Daily, "daily")]
    #[case::weekly(Period::Weekly, "weekly")]
    #[case::fortnightly(Period::Fortnightly { anchor: date(2026, 3, 2) }, "fortnightly")]
    #[case::monthly(Period::Monthly, "monthly")]
    #[case::quarterly(Period::Quarterly, "quarterly")]
    #[case::calendar_year(Period::CalendarYear, "calendar year")]
    #[case::fy(Period::FinancialYear { start_month: 7, start_day: 1 }, "financial year")]
    #[case::fq(Period::FinancialQuarter { start_month: 7, start_day: 1 }, "financial quarter")]
    #[case::custom_days(Period::Custom { days: Some(10), weeks: None, months: None }, "every 10 days")]
    #[case::custom_weeks(Period::Custom { days: None, weeks: Some(2), months: None }, "every 2 weeks")]
    #[case::custom_mixed(Period::Custom { days: Some(15), weeks: None, months: Some(1) }, "every 1 month 15 days")]
    fn label_names_the_period(#[case] period: Period, #[case] expected: &str) {
        assert_eq!(period.label(), expected);
    }
}
