//! Pure revision-resolution and period-tiling logic for versioned budgets.

use jiff::civil::Date;

use crate::BudgetRevision;
use crate::Period;
use crate::RolloverPolicy;

/// A budget period resolved against a revision timeline.
///
/// `start` is inclusive, `end` exclusive. `is_stub` is `true` when the period
/// was truncated by the next revision's `effective_from` (i.e. shorter than the
/// revision's natural period).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct ResolvedPeriod<'a> {
    /// Inclusive start.
    pub start: Date,
    /// Exclusive end.
    pub end: Date,
    /// Revision governing this period.
    pub revision: &'a BudgetRevision,
    /// `true` when truncated by the next revision boundary.
    pub is_stub: bool,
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

/// Snaps `date` forward to the next period-grid boundary of the revision that
/// governs it, leaving it unchanged when no revision precedes it.
///
/// The "relevant grid" is the revision with the greatest `effective_from <= date`
/// (ignoring `exclude`, so a revision being re-dated does not anchor on itself).
/// Boundaries are `effective_from`, `advance(effective_from)`, `advance²(..)`, …;
/// the result is the smallest such boundary `>= date`.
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
    let mut cursor = rev.effective_from();
    while cursor < date {
        cursor = rev.period().advance(cursor);
    }
    cursor
}

/// Enumerates the revision-defined periods overlapping `[from, to)`.
///
/// Each revision tiles its own grid from its `effective_from`, stepping by the
/// revision's period. The final period of a reign is truncated to a stub at the
/// next revision's `effective_from`. Only periods overlapping `[from, to)` are
/// returned.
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
        let mut cursor = reign_start;
        loop {
            let natural_end = rev.period().advance(cursor);
            let (p_end, is_stub) = match reign_end {
                Some(re) if re < natural_end => (re, true),
                _ => (natural_end, false),
            };
            if cursor < to && p_end > from {
                out.push(ResolvedPeriod {
                    start: cursor,
                    end: p_end,
                    revision: rev,
                    is_stub,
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
        }
    }
    out
}

/// Returns the start of the earliest period whose surplus can carry into the
/// period beginning at `period_start`.
///
/// Walks resolved periods backward from `period_start`. A prior period joins
/// the chain while the period it feeds neither resets nor has a
/// [`Period::Custom`] grid, while its own revision does not reset, and while
/// both periods name the same target commodity. A revision boundary where
/// either side is tracking-only counts as a commodity change, including one
/// between two tracking-only revisions, whose dominant commodities may
/// differ. Consecutive periods of one tracking-only revision still chain. The
/// walk ends at the first period that fails any rule.
///
/// # Arguments
///
/// * `revisions` - Revisions sorted ascending by `effective_from`.
/// * `period_start` - Start of the destination period.
///
/// # Returns
///
/// `None` when no carry reaches `period_start`: the destination resets, has a
/// `Custom` period, is the first period of the timeline, or is preceded by a
/// resetting period. Rollover is zero in every such case.
#[must_use = "returns where the carry chain starts; no surplus is calculated"]
#[inline]
pub fn carry_chain_start(revisions: &[BudgetRevision], period_start: Date) -> Option<Date> {
    let dst = governing_revision(revisions, period_start)?;
    if !carries(dst) || matches!(dst.period(), Period::Custom { .. }) {
        return None;
    }
    let earliest = revisions.first()?.effective_from();
    let prior = periods_overlapping(revisions, earliest, period_start);
    let mut chain_start = None;
    let mut fed = dst;
    for prev in prior.iter().rev().filter(|p| p.end <= period_start) {
        let tracking_boundary = target_commodity(fed).is_none()
            && target_commodity(prev.revision).is_none()
            && !core::ptr::eq(prev.revision, fed);
        if !carries(prev.revision)
            || target_commodity(prev.revision) != target_commodity(fed)
            || tracking_boundary
        {
            break;
        }
        fed = prev.revision;
        chain_start = Some(prev.start);
        // A Custom period accepts no carry, so nothing before it reaches here.
        if matches!(prev.revision.period(), Period::Custom { .. }) {
            break;
        }
    }
    chain_start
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
    fn single_revision_tiles_from_effective_from() {
        let revs = vec![rev(date(2026, 1, 1), Period::Weekly)];
        let ps = periods_overlapping(&revs, date(2026, 1, 1), date(2026, 1, 22));
        assert_eq!(ps.len(), 3);
        assert_eq!(
            (ps[0].start, ps[0].end),
            (date(2026, 1, 1), date(2026, 1, 8))
        );
        assert_eq!(
            (ps[2].start, ps[2].end),
            (date(2026, 1, 15), date(2026, 1, 22))
        );
        assert!(ps.iter().all(|p| !p.is_stub));
    }

    #[test]
    #[expect(
        clippy::unwrap_used,
        reason = "unwrap in tests is acceptable to assert the expected Some state"
    )]
    fn boundary_truncates_prior_reign_to_stub() {
        // Weekly from Jan 1; switch Jan 10 (mid-week). The week [Jan 8, Jan 15)
        // is cut to a stub [Jan 8, Jan 10); a fresh grid starts at Jan 10.
        let revs = vec![
            rev(date(2026, 1, 1), Period::Weekly),
            rev(date(2026, 1, 10), Period::Weekly),
        ];
        let ps = periods_overlapping(&revs, date(2026, 1, 1), date(2026, 1, 17));
        // Reign 1 periods: [1,8) full, [8,10) stub.
        let stub = ps.iter().find(|p| p.start == date(2026, 1, 8)).unwrap();
        assert_eq!(stub.end, date(2026, 1, 10));
        assert!(stub.is_stub);
        // Reign 2 re-anchors at Jan 10: [10,17) full.
        let reanchored = ps.iter().find(|p| p.start == date(2026, 1, 10)).unwrap();
        assert_eq!(reanchored.end, date(2026, 1, 17));
        assert!(!reanchored.is_stub);
    }

    #[test]
    #[expect(
        clippy::indexing_slicing,
        reason = "index 0 is valid: we assert ps.len() == 1 immediately before"
    )]
    fn only_periods_overlapping_window_returned() {
        let revs = vec![rev(date(2026, 1, 1), Period::Weekly)];
        let ps = periods_overlapping(&revs, date(2026, 1, 9), date(2026, 1, 13));
        // window overlaps [8,15) only.
        assert_eq!(ps.len(), 1);
        assert_eq!(
            (ps[0].start, ps[0].end),
            (date(2026, 1, 8), date(2026, 1, 15))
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
