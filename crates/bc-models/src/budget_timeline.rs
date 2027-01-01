//! Pure revision-resolution and period-tiling logic for versioned budgets.

use jiff::civil::Date;

use crate::BudgetRevision;
use crate::Period;
use crate::RolloverPolicy;

/// A stretch of one budget period governed by one revision.
///
/// `start` is inclusive, `end` exclusive. Periods follow the calendar of the
/// revision's [`Period`], so a stretch is shorter than the full period when a
/// revision starts or ends inside it.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct ResolvedPeriod<'a> {
    /// Inclusive start.
    pub start: Date,
    /// Exclusive end.
    pub end: Date,
    /// Revision governing this stretch.
    pub revision: &'a BudgetRevision,
    /// `true` when this stretch belongs to the same budget period as the one
    /// before it, which an earlier revision governs.
    pub continues: bool,
}

/// Returns the revision governing `date` (greatest `effective_from <= date`).
///
/// # Arguments
///
/// * `revisions` - Revisions sorted ascending by `effective_from`.
/// * `date` - The date to resolve.
///
/// # Returns
///
/// The governing revision, or `None` if `date` precedes the earliest revision.
#[must_use = "returns the revision in force on `date` without applying it"]
#[inline]
pub fn governing_revision(revisions: &[BudgetRevision], date: Date) -> Option<&BudgetRevision> {
    revisions.iter().rev().find(|r| r.effective_from() <= date)
}

/// The full period of `rev` holding `date`, ignoring every other revision.
///
/// A [`Period::Custom`] has no calendar, so its periods count from the
/// revision's `effective_from`.
///
/// # Arguments
///
/// * `rev` - The revision whose period to find.
/// * `date` - A date on or after the revision's `effective_from`.
///
/// # Returns
///
/// The period's inclusive start and exclusive end.
fn full_period(rev: &BudgetRevision, date: Date) -> (Date, Date) {
    let period = rev.period();
    if !matches!(period, Period::Custom { .. }) {
        return period.range_containing(date);
    }
    let mut start = rev.effective_from();
    loop {
        let end = period.advance(start);
        if end > date {
            return (start, end);
        }
        start = end;
    }
}

/// Whether `rev` starts a new budget period on its `effective_from`.
///
/// # Arguments
///
/// * `prev` - The revision before `rev`.
/// * `rev` - The revision to test.
///
/// # Returns
///
/// `false` when `rev` keeps the calendar period of `prev` and takes effect
/// partway through it.
fn opens_period(prev: &BudgetRevision, rev: &BudgetRevision) -> bool {
    prev.period() != rev.period()
        || full_period(rev, rev.effective_from()).0 == rev.effective_from()
}

/// Returns the budget period holding `date`.
///
/// The period runs across every revision that keeps the same [`Period`]. A
/// revision to another one, or to a [`Period::Custom`], ends the period and
/// starts its own. The first revision's period keeps its calendar start, even
/// when the revision takes effect later.
///
/// # Arguments
///
/// * `revisions` - Revisions sorted ascending by `effective_from`.
/// * `date` - The date to resolve.
///
/// # Returns
///
/// The period's inclusive start and exclusive end, or `None` if `date`
/// precedes the earliest revision.
///
/// # Example
///
/// ```
/// use bc_models::{BudgetId, BudgetIntent, BudgetRevision, Period, RolloverPolicy, budget_period_containing};
/// use jiff::Timestamp;
/// use jiff::civil::date;
///
/// let rev = BudgetRevision::builder()
///     .budget_id(BudgetId::new())
///     .effective_from(date(2026, 3, 1))
///     .period(Period::CalendarYear)
///     .rollover(RolloverPolicy::ResetToZero)
///     .intent(BudgetIntent::Limit)
///     .created_at(Timestamp::now())
///     .build();
/// assert_eq!(
///     budget_period_containing(&[rev], date(2026, 6, 1)),
///     Some((date(2026, 1, 1), date(2027, 1, 1))),
/// );
/// ```
#[must_use = "returns the period's bounds; nothing is stored"]
#[inline]
pub fn budget_period_containing(revisions: &[BudgetRevision], date: Date) -> Option<(Date, Date)> {
    let started = revisions.partition_point(|r| r.effective_from() <= date);
    let (past, later) = revisions.split_at(started);
    let governing = past.last()?;
    let (mut start, mut end) = full_period(governing, date);

    for (prev, rev) in past.iter().zip(past.iter().skip(1)).rev() {
        if rev.effective_from() <= start {
            break;
        }
        if opens_period(prev, rev) {
            start = rev.effective_from();
            break;
        }
    }
    let mut prev = governing;
    for rev in later {
        if rev.effective_from() >= end {
            break;
        }
        if opens_period(prev, rev) {
            end = rev.effective_from();
            break;
        }
        prev = rev;
    }
    Some((start, end))
}

/// Snaps `date` forward to the next period-grid boundary of the revision that
/// governs it, leaving it unchanged when no revision precedes it.
///
/// The "relevant grid" is the revision with the greatest `effective_from <= date`
/// (ignoring `exclude`, so a revision being re-dated does not anchor on itself).
/// Boundaries are the starts of its calendar periods, or for a
/// [`Period::Custom`] the steps from its `effective_from`. The result is the
/// smallest such boundary `>= date`.
///
/// # Arguments
///
/// * `revisions` - Revisions sorted ascending by `effective_from`.
/// * `date` - The candidate effective date to snap.
/// * `exclude` - A revision id to ignore when choosing the governing grid (the
///   revision currently being amended), or `None`.
///
/// # Returns
///
/// The snapped boundary date, or `date` unchanged when no governing revision
/// precedes it.
///
/// # Example
///
/// ```
/// use bc_models::{BudgetId, BudgetIntent, BudgetRevision, Period, RolloverPolicy, snap_to_grid_boundary};
/// use jiff::Timestamp;
/// use jiff::civil::date;
///
/// let rev = BudgetRevision::builder()
///     .budget_id(BudgetId::new())
///     .effective_from(date(2026, 1, 5))
///     .period(Period::Weekly)
///     .rollover(RolloverPolicy::ResetToZero)
///     .intent(BudgetIntent::Limit)
///     .created_at(Timestamp::now())
///     .build();
/// assert_eq!(snap_to_grid_boundary(&[rev], date(2026, 1, 15), None), date(2026, 1, 19));
/// ```
#[must_use = "returns the snapped date; the `date` passed in is not updated"]
#[inline]
pub fn snap_to_grid_boundary(
    revisions: &[BudgetRevision],
    date: Date,
    exclude: Option<&crate::BudgetRevisionId>,
) -> Date {
    let governing = revisions
        .iter()
        .filter(|r| exclude != Some(r.id()))
        .filter(|r| r.effective_from() <= date)
        .max_by_key(|r| r.effective_from());
    let Some(rev) = governing else {
        return date;
    };
    let (start, end) = full_period(rev, date);
    if start == date { date } else { end }
}

/// Enumerates the revision-governed stretches of periods overlapping
/// `[from, to)`.
///
/// Each revision's periods follow its calendar. A period is cut where a
/// revision takes effect, and [`ResolvedPeriod::continues`] marks the later
/// part when both parts belong to one budget period.
///
/// # Arguments
///
/// * `revisions` - Revisions sorted ascending by `effective_from`.
/// * `from` - Inclusive window start.
/// * `to` - Exclusive window end.
///
/// # Returns
///
/// Resolved periods in chronological order. Empty if `from >= to` or no reign
/// overlaps the window.
#[must_use = "returns the resolved periods as a new `Vec`; nothing is stored"]
#[inline]
#[expect(
    clippy::elidable_lifetime_names,
    reason = "explicit 'a clarifies that ResolvedPeriod borrows from revisions"
)]
pub fn periods_overlapping<'a>(
    revisions: &'a [BudgetRevision],
    from: Date,
    to: Date,
) -> Vec<ResolvedPeriod<'a>> {
    let mut out = Vec::new();
    if from >= to {
        return out;
    }
    for (i, rev) in revisions.iter().enumerate() {
        let reign_start = rev.effective_from();
        let reign_end = revisions
            .get(i.saturating_add(1))
            .map(BudgetRevision::effective_from);
        if reign_start >= to {
            break;
        }
        if let Some(re) = reign_end
            && re <= from
        {
            continue;
        }
        let continues = i
            .checked_sub(1)
            .and_then(|before| revisions.get(before))
            .is_some_and(|prev| !opens_period(prev, rev));
        let mut cursor = reign_start;
        let mut natural_end = full_period(rev, cursor).1;
        loop {
            let p_end = reign_end.map_or(natural_end, |re| re.min(natural_end));
            if cursor < to && p_end > from {
                out.push(ResolvedPeriod {
                    start: cursor,
                    end: p_end,
                    revision: rev,
                    continues: continues && cursor == reign_start,
                });
            }
            if p_end >= to {
                break;
            }
            if let Some(re) = reign_end
                && p_end >= re
            {
                break;
            }
            cursor = p_end;
            natural_end = rev.period().advance(cursor);
        }
    }
    out
}

/// Returns the start of the earliest period whose surplus can carry into the
/// period beginning at `period_start`.
///
/// Walks resolved periods backward from `period_start`. Between two budget
/// periods, a surplus passes when neither side resets and the later one is not
/// a [`Period::Custom`]. Between two revisions of one budget period it always
/// passes, because the policy applies only where a period starts. In both
/// cases the two sides must name the same target commodity. A revision
/// boundary where either side is tracking-only counts as a commodity change,
/// including one between two tracking-only revisions, whose dominant
/// commodities may differ. Consecutive periods of one tracking-only revision
/// still chain. The walk ends at the first boundary that fails any rule.
///
/// # Arguments
///
/// * `revisions` - Revisions sorted ascending by `effective_from`.
/// * `period_start` - Start of the destination budget period, as
///   [`budget_period_containing`] returns it.
///
/// # Returns
///
/// `None` when no carry reaches `period_start`: the destination resets, has a
/// `Custom` period, is the first period of the timeline, or is preceded by a
/// resetting period. Rollover is zero in every such case.
#[must_use = "returns where the carry chain starts; no surplus is calculated"]
#[inline]
pub fn carry_chain_start(revisions: &[BudgetRevision], period_start: Date) -> Option<Date> {
    let mut fed = governing_revision(revisions, period_start)?;
    if !accepts_carry(fed) {
        return None;
    }
    let earliest = revisions.first()?.effective_from();
    let prior = periods_overlapping(revisions, earliest, period_start);
    let mut chain_start = None;
    let mut fed_continues = false;
    for prev in prior.iter().rev().filter(|p| p.end <= period_start) {
        let tracking_boundary = target_commodity(fed).is_none()
            && target_commodity(prev.revision).is_none()
            && !core::ptr::eq(prev.revision, fed);
        let policy_passes = fed_continues || (accepts_carry(fed) && carries(prev.revision));
        if !policy_passes
            || target_commodity(prev.revision) != target_commodity(fed)
            || tracking_boundary
        {
            break;
        }
        fed = prev.revision;
        fed_continues = prev.continues;
        chain_start = Some(prev.start);
    }
    chain_start
}

/// Whether a period under `rev` takes a surplus from the period before it.
fn accepts_carry(rev: &BudgetRevision) -> bool {
    carries(rev) && !matches!(rev.period(), Period::Custom { .. })
}

/// The commodity of `rev`'s target, or `None` when it is tracking-only.
fn target_commodity(rev: &BudgetRevision) -> Option<&crate::CommodityCode> {
    rev.target().map(crate::Amount::commodity)
}

/// Whether `rev`'s policy passes a surplus on (anything but `ResetToZero`).
fn carries(rev: &BudgetRevision) -> bool {
    !matches!(rev.rollover(), RolloverPolicy::ResetToZero)
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use jiff::Timestamp;
    use jiff::civil::Date;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use proptest::prelude::*;
    use rstest::rstest;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;

    use super::*;
    use crate::Amount;
    use crate::BudgetId;
    use crate::BudgetRevision;
    use crate::CommodityCode;
    use crate::Period;
    use crate::RolloverPolicy;

    fn rev(eff: Date, period: Period) -> BudgetRevision {
        BudgetRevision::builder()
            .budget_id(BudgetId::new())
            .effective_from(eff)
            .period(period)
            .rollover(RolloverPolicy::ResetToZero)
            .intent(crate::BudgetIntent::Limit)
            .created_at(Timestamp::now())
            .build()
    }

    fn rev_with(eff: Date, period: Period, rollover: RolloverPolicy) -> BudgetRevision {
        BudgetRevision::builder()
            .budget_id(BudgetId::new())
            .effective_from(eff)
            .period(period)
            .rollover(rollover)
            .intent(crate::BudgetIntent::Limit)
            .created_at(Timestamp::now())
            .build()
    }

    fn rev_targeting(eff: Date, amount: Decimal, commodity: &str) -> BudgetRevision {
        BudgetRevision::builder()
            .budget_id(BudgetId::new())
            .effective_from(eff)
            .target(Amount::new(amount, CommodityCode::new(commodity)))
            .period(Period::Monthly)
            .rollover(RolloverPolicy::CarryForward)
            .intent(crate::BudgetIntent::Limit)
            .created_at(Timestamp::now())
            .build()
    }

    fn ten_days() -> Period {
        Period::custom(Some(10), None, None).expect("ten days is a valid custom period")
    }

    #[test]
    #[expect(
        clippy::unwrap_used,
        reason = "unwrap in tests is acceptable to assert the expected Some state"
    )]
    fn governing_picks_greatest_effective_from_le_date() {
        let revs = vec![
            rev(date(2026, 1, 1), Period::Weekly),
            rev(date(2027, 1, 1), Period::Monthly),
        ];
        assert_eq!(
            governing_revision(&revs, date(2026, 6, 1))
                .unwrap()
                .period(),
            &Period::Weekly
        );
        assert_eq!(
            governing_revision(&revs, date(2027, 6, 1))
                .unwrap()
                .period(),
            &Period::Monthly
        );
        assert!(governing_revision(&revs, date(2025, 1, 1)).is_none());
    }

    #[test]
    #[expect(
        clippy::indexing_slicing,
        reason = "indices 0 and 2 are valid: we assert ps.len() == 3 immediately before"
    )]
    fn a_revision_within_a_week_starts_with_the_rest_of_it() {
        // 1 January 2026 is a Thursday.
        let revs = vec![rev(date(2026, 1, 1), Period::Weekly)];
        let ps = periods_overlapping(&revs, date(2026, 1, 1), date(2026, 1, 19));
        assert_eq!(ps.len(), 3);
        assert_eq!(
            (ps[0].start, ps[0].end),
            (date(2026, 1, 1), date(2026, 1, 5))
        );
        assert_eq!(
            (ps[2].start, ps[2].end),
            (date(2026, 1, 12), date(2026, 1, 19))
        );
    }

    #[rstest]
    #[case::same_period_continues(
        Period::CalendarYear,
        Period::CalendarYear,
        &[(date(2026, 1, 1), date(2026, 12, 1), false), (date(2026, 12, 1), date(2027, 1, 1), true)]
    )]
    #[case::other_period_starts_anew(
        Period::CalendarYear,
        Period::Quarterly,
        &[(date(2026, 1, 1), date(2026, 12, 1), false), (date(2026, 12, 1), date(2027, 1, 1), false)]
    )]
    #[case::custom_counts_from_its_revision(
        Period::CalendarYear,
        Period::custom(Some(20), None, None).expect("twenty days is a valid custom period"),
        &[
            (date(2026, 1, 1), date(2026, 12, 1), false),
            (date(2026, 12, 1), date(2026, 12, 21), false),
            (date(2026, 12, 21), date(2027, 1, 10), false),
        ]
    )]
    fn a_revision_cuts_the_period_it_takes_effect_in(
        #[case] before: Period,
        #[case] after: Period,
        #[case] expected: &[(Date, Date, bool)],
    ) {
        let revs = vec![rev(date(2026, 1, 1), before), rev(date(2026, 12, 1), after)];
        let stretches: Vec<_> = periods_overlapping(&revs, date(2026, 1, 1), date(2027, 1, 1))
            .iter()
            .map(|p| (p.start, p.end, p.continues))
            .collect();
        assert_eq!(stretches, expected);
    }

    #[rstest]
    #[case::before_the_revision(
        Period::CalendarYear,
        date(2026, 6, 1),
        date(2026, 1, 1),
        date(2027, 1, 1)
    )]
    #[case::after_the_revision(
        Period::CalendarYear,
        date(2026, 12, 5),
        date(2026, 1, 1),
        date(2027, 1, 1)
    )]
    #[case::before_a_period_change(
        Period::Quarterly,
        date(2026, 6, 1),
        date(2026, 1, 1),
        date(2026, 12, 1)
    )]
    #[case::after_a_period_change(
        Period::Quarterly,
        date(2026, 12, 5),
        date(2026, 12, 1),
        date(2027, 1, 1)
    )]
    fn a_period_spans_the_revisions_that_keep_it(
        #[case] after: Period,
        #[case] at: Date,
        #[case] start: Date,
        #[case] end: Date,
    ) {
        let revs = vec![
            rev(date(2025, 3, 1), Period::CalendarYear),
            rev(date(2026, 12, 1), after),
        ];
        assert_eq!(budget_period_containing(&revs, at), Some((start, end)));
    }

    #[test]
    fn no_period_precedes_the_first_revision() {
        let revs = vec![rev(date(2026, 3, 1), Period::CalendarYear)];
        assert_eq!(budget_period_containing(&revs, date(2026, 2, 1)), None);
    }

    #[rstest]
    #[case::into_the_next_year(
        RolloverPolicy::ResetToZero,
        RolloverPolicy::CarryForward,
        Some(date(2026, 1, 1))
    )]
    #[case::not_out_of_a_resetting_end(
        RolloverPolicy::CarryForward,
        RolloverPolicy::ResetToZero,
        None
    )]
    fn a_policy_applies_only_where_a_period_starts(
        #[case] before: RolloverPolicy,
        #[case] after: RolloverPolicy,
        #[case] expected: Option<Date>,
    ) {
        let revision = |eff, rollover| {
            BudgetRevision::builder()
                .budget_id(BudgetId::new())
                .effective_from(eff)
                .target(Amount::new(dec!(365), CommodityCode::new("AUD")))
                .period(Period::CalendarYear)
                .rollover(rollover)
                .intent(crate::BudgetIntent::Limit)
                .created_at(Timestamp::now())
                .build()
        };
        let revs = vec![
            revision(date(2025, 1, 1), before),
            revision(date(2026, 12, 1), after),
        ];
        assert_eq!(carry_chain_start(&revs, date(2027, 1, 1)), expected);
    }

    #[test]
    #[expect(
        clippy::indexing_slicing,
        reason = "index 0 is valid: we assert ps.len() == 1 immediately before"
    )]
    fn only_periods_overlapping_window_returned() {
        let revs = vec![rev(date(2026, 1, 1), Period::Weekly)];
        let ps = periods_overlapping(&revs, date(2026, 1, 13), date(2026, 1, 16));
        // window overlaps [12,19) only.
        assert_eq!(ps.len(), 1);
        assert_eq!(
            (ps[0].start, ps[0].end),
            (date(2026, 1, 12), date(2026, 1, 19))
        );
    }

    #[test]
    fn zero_day_window_returns_empty() {
        // from == to: the guard `from >= to` fires immediately.
        let revs = vec![rev(date(2026, 6, 1), Period::Monthly)];
        let d = date(2026, 6, 15);
        assert_eq!(
            periods_overlapping(&revs, d, d),
            vec![],
            "from == to must yield an empty result"
        );
    }

    #[test]
    fn inverted_window_returns_empty() {
        // from > to: also caught by the `from >= to` guard.
        let revs = vec![rev(date(2026, 6, 1), Period::Monthly)];
        assert_eq!(
            periods_overlapping(&revs, date(2026, 6, 20), date(2026, 6, 10)),
            vec![],
            "from > to must yield an empty result"
        );
    }

    #[test]
    fn snap_advances_mid_period_date_to_next_boundary() {
        // Weekly grid anchored Mon 5 Jan 2026; 15 Jan is mid-week.
        let revs = vec![rev(date(2026, 1, 5), Period::Weekly)];
        // Boundaries: 5, 12, 19, ... -> first >= 15 Jan is 19 Jan.
        assert_eq!(
            snap_to_grid_boundary(&revs, date(2026, 1, 15), None),
            date(2026, 1, 19)
        );
    }

    #[test]
    fn snap_returns_date_unchanged_when_already_on_boundary() {
        let revs = vec![rev(date(2026, 1, 5), Period::Weekly)];
        assert_eq!(
            snap_to_grid_boundary(&revs, date(2026, 1, 12), None),
            date(2026, 1, 12)
        );
    }

    #[test]
    fn snap_is_noop_when_date_precedes_all_revisions() {
        let revs = vec![rev(date(2026, 1, 5), Period::Weekly)];
        assert_eq!(
            snap_to_grid_boundary(&revs, date(2025, 12, 1), None),
            date(2025, 12, 1)
        );
    }

    #[test]
    fn snap_excludes_the_revision_being_amended() {
        // Amending r2's own effective date must snap to r1's grid, not r2's.
        let r1 = rev(date(2026, 1, 5), Period::Weekly); // boundaries 5,12,19,26,...
        let r2 = rev(date(2026, 1, 20), Period::Monthly);
        let r2_id = r2.id().clone();
        let revs = vec![r1, r2];
        // Snap 22 Jan excluding r2 -> uses r1 weekly grid -> 26 Jan.
        assert_eq!(
            snap_to_grid_boundary(&revs, date(2026, 1, 22), Some(&r2_id)),
            date(2026, 1, 26)
        );
    }

    #[test]
    fn chain_start_is_none_without_revisions() {
        assert_eq!(carry_chain_start(&[], date(2026, 6, 1)), None);
    }

    #[test]
    fn chain_start_is_none_when_the_destination_resets() {
        let revs = vec![rev_with(
            date(2026, 1, 1),
            Period::Monthly,
            RolloverPolicy::ResetToZero,
        )];
        assert_eq!(carry_chain_start(&revs, date(2026, 4, 1)), None);
    }

    #[test]
    fn chain_start_is_none_for_the_first_period() {
        let revs = vec![rev_with(
            date(2026, 1, 1),
            Period::Monthly,
            RolloverPolicy::CarryForward,
        )];
        assert_eq!(carry_chain_start(&revs, date(2026, 1, 1)), None);
    }

    #[test]
    fn single_carrying_reign_chains_back_to_effective_from() {
        let revs = vec![rev_with(
            date(2026, 1, 1),
            Period::Monthly,
            RolloverPolicy::CarryForward,
        )];
        assert_eq!(
            carry_chain_start(&revs, date(2026, 6, 1)),
            Some(date(2026, 1, 1))
        );
    }

    #[test]
    fn resetting_reign_mid_chain_cuts_at_its_end() {
        // Jan–Mar reset; Apr onward carries. Rollover into July reaches back
        // through June, May and April, and stops at March's resetting reign.
        let revs = vec![
            rev_with(
                date(2026, 1, 1),
                Period::Monthly,
                RolloverPolicy::ResetToZero,
            ),
            rev_with(
                date(2026, 4, 1),
                Period::Monthly,
                RolloverPolicy::CarryForward,
            ),
        ];
        assert_eq!(
            carry_chain_start(&revs, date(2026, 7, 1)),
            Some(date(2026, 4, 1))
        );
    }

    #[test]
    fn resetting_source_immediately_before_yields_none() {
        // Both-sides rule: April carries, but March (the source) resets.
        let revs = vec![
            rev_with(
                date(2026, 1, 1),
                Period::Monthly,
                RolloverPolicy::ResetToZero,
            ),
            rev_with(
                date(2026, 4, 1),
                Period::Monthly,
                RolloverPolicy::CarryForward,
            ),
        ];
        assert_eq!(carry_chain_start(&revs, date(2026, 4, 1)), None);
    }

    #[test]
    fn custom_destination_has_no_chain() {
        let revs = vec![rev_with(
            date(2026, 1, 1),
            ten_days(),
            RolloverPolicy::CarryForward,
        )];
        assert_eq!(carry_chain_start(&revs, date(2026, 1, 21)), None);
    }

    #[test]
    fn custom_source_is_the_last_link_in_the_chain() {
        // Ten-day custom periods from Jan 1 tile [1,11) [11,21) [21,31) and a
        // stub [31, Feb 1). The stub feeds February; nothing feeds the stub,
        // because a Custom destination takes no carry. Both target AUD, so
        // the revision boundary is no commodity change.
        let revs = vec![
            BudgetRevision::builder()
                .budget_id(BudgetId::new())
                .effective_from(date(2026, 1, 1))
                .target(Amount::new(dec!(200), CommodityCode::new("AUD")))
                .period(ten_days())
                .rollover(RolloverPolicy::CarryForward)
                .intent(crate::BudgetIntent::Limit)
                .created_at(Timestamp::now())
                .build(),
            rev_targeting(date(2026, 2, 1), dec!(200), "AUD"),
        ];
        assert_eq!(
            carry_chain_start(&revs, date(2026, 4, 1)),
            Some(date(2026, 1, 31))
        );
    }

    #[test]
    fn cap_at_target_counts_as_carrying() {
        let revs = vec![rev_with(
            date(2026, 1, 1),
            Period::Monthly,
            RolloverPolicy::CapAtTarget,
        )];
        assert_eq!(
            carry_chain_start(&revs, date(2026, 3, 1)),
            Some(date(2026, 1, 1))
        );
    }

    #[rstest]
    #[case::first_usd_period(date(2026, 2, 1), None)]
    #[case::second_usd_period(date(2026, 3, 1), Some(date(2026, 2, 1)))]
    fn carry_chain_stops_at_a_commodity_change(#[case] at: Date, #[case] expected: Option<Date>) {
        let revs = vec![
            rev_targeting(date(2026, 1, 1), dec!(200), "AUD"),
            rev_targeting(date(2026, 2, 1), dec!(150), "USD"),
        ];
        assert_eq!(carry_chain_start(&revs, at), expected);
    }

    /// A monthly carry-forward revision with no target.
    fn tracking(eff: Date) -> BudgetRevision {
        rev_with(eff, Period::Monthly, RolloverPolicy::CarryForward)
    }

    #[rstest]
    #[case::within_one_reign(date(2026, 6, 1), date(2026, 3, 1), Some(date(2026, 1, 1)))]
    #[case::at_the_boundary(date(2026, 2, 1), date(2026, 2, 1), None)]
    #[case::after_the_boundary(date(2026, 2, 1), date(2026, 3, 1), Some(date(2026, 2, 1)))]
    fn carry_chain_stops_between_two_tracking_only_revisions(
        #[case] second: Date,
        #[case] at: Date,
        #[case] expected: Option<Date>,
    ) {
        let revs = vec![tracking(date(2026, 1, 1)), tracking(second)];
        assert_eq!(carry_chain_start(&revs, at), expected);
    }

    #[rstest]
    #[case::target_then_tracking(true, date(2026, 2, 1), None)]
    #[case::target_then_tracking_later(true, date(2026, 3, 1), Some(date(2026, 2, 1)))]
    #[case::tracking_then_target(false, date(2026, 2, 1), None)]
    #[case::tracking_then_target_later(false, date(2026, 3, 1), Some(date(2026, 2, 1)))]
    fn carry_chain_stops_between_a_target_and_tracking_only(
        #[case] target_first: bool,
        #[case] at: Date,
        #[case] expected: Option<Date>,
    ) {
        let target = |eff| rev_targeting(eff, dec!(200), "AUD");
        let revs = if target_first {
            vec![target(date(2026, 1, 1)), tracking(date(2026, 2, 1))]
        } else {
            vec![tracking(date(2026, 1, 1)), target(date(2026, 2, 1))]
        };
        assert_eq!(carry_chain_start(&revs, at), expected);
    }

    /// Monthly carry-forward revisions from 2026-01-01, each starting 1 to 90
    /// days after the last and targeting AUD, USD or nothing.
    fn revision_sequence() -> impl Strategy<Value = Vec<BudgetRevision>> {
        prop::collection::vec((1_i64..=90, 0_u8..3), 1..=6).prop_map(|steps| {
            let mut eff = date(2026, 1, 1);
            let mut revs = Vec::with_capacity(steps.len());
            for (index, (gap, kind)) in steps.into_iter().enumerate() {
                if index > 0 {
                    eff = eff
                        .checked_add(jiff::Span::new().days(gap))
                        .expect("in range");
                }
                revs.push(match kind {
                    0 => rev_targeting(eff, dec!(200), "AUD"),
                    1 => rev_targeting(eff, dec!(150), "USD"),
                    _ => tracking(eff),
                });
            }
            revs
        })
    }

    proptest! {
        #[test]
        fn no_carry_crosses_a_commodity_change(revs in revision_sequence()) {
            let first = revs.first().expect("non-empty").effective_from();
            let last = revs.last().expect("non-empty").effective_from();
            let end = last
                .checked_add(jiff::Span::new().days(120_i64))
                .expect("in range");
            for period in periods_overlapping(&revs, first, end) {
                let Some(start) = carry_chain_start(&revs, period.start) else {
                    continue;
                };
                for pair in revs.windows(2) {
                    if let [before, after] = pair {
                        let boundary = after.effective_from();
                        if start < boundary && boundary <= period.start {
                            let (was, now) = (target_commodity(before), target_commodity(after));
                            prop_assert!(
                                was.is_some() && was == now,
                                "chain from {start} into {} crosses {boundary}: {was:?} -> {now:?}",
                                period.start,
                            );
                        }
                    }
                }
            }
        }
    }
}
