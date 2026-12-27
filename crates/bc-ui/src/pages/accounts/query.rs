//! Pure query helpers for the accounts register: building the effective search
//! filter (date range resolved) for the register backend, the stats and the
//! sparkline. Kept target-agnostic so it is native-testable.

use bc_api::Filter;
use bc_wasm::period::DisplayWindow;
use bc_wasm::query::facts;
use jiff::civil::Date;

/// Whether the query has a `date` term anywhere, which takes over from the
/// display window.
///
/// # Arguments
///
/// * `filter` - The active global filter.
#[must_use = "returns whether the query's dates override the window"]
pub fn query_sets_dates(filter: &Filter) -> bool {
    facts(&filter.query).sets_dates
}

/// Builds the filter sent alongside `RegisterRequest`: the user's query, plus
/// `window`'s bounds when the query has no `date` term anywhere.
///
/// # Arguments
///
/// * `user` - The active global filter.
/// * `window` - The register's display window.
#[must_use = "returns a new filter; `user` is left unchanged"]
pub fn effective_filter(user: &Filter, window: &DisplayWindow) -> Filter {
    let mut eff = user.clone();
    if !query_sets_dates(user) {
        let (from, until) = window.bounds();
        eff.date_from = from;
        eff.date_until = until;
    }
    eff
}

/// The stats window: the query's top-level `date` bounds when it sets any;
/// all time when its only `date` terms are nested; else the display window.
///
/// # Arguments
///
/// * `user` - The active global filter.
/// * `window` - The page's display window.
#[must_use = "returns the date bounds to compute stats over"]
pub fn stats_window(user: &Filter, window: &DisplayWindow) -> (Option<Date>, Option<Date>) {
    let query = facts(&user.query);
    if query.sets_dates {
        (query.from, query.until)
    } else {
        window.bounds()
    }
}

/// The query without its top-level `date` terms, which the stats and
/// sparkline apply through their own window: the membership filter. `None`
/// when nothing else remains.
///
/// # Arguments
///
/// * `user` - The active global filter.
#[must_use = "returns the filter without top-level dates; `user` is unchanged"]
pub fn membership_filter(user: &Filter) -> Option<Filter> {
    facts(&user.query)
        .membership
        .map(|query| Filter::new(query, None, None))
}

/// `true` while a window-tagged resource does not yet answer for `current`.
///
/// A `LocalResource` keeps serving its previous value while a refetch is in
/// flight, so the page tags each result with the window it was fetched for
/// and compares that tag here. Nothing loaded is busy; an error is not, as
/// nothing further will arrive for it.
///
/// # Arguments
///
/// * `loaded` - The resource's current value, if any.
/// * `current` - The page's display window.
#[must_use = "returns whether the resource is still stale for `current`"]
pub fn awaiting_window<T, E>(
    loaded: Option<&Result<(DisplayWindow, T), E>>,
    current: &DisplayWindow,
) -> bool {
    match loaded {
        None => true,
        Some(Err(_)) => false,
        Some(Ok((fetched, _))) => fetched != current,
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_api::Period;
    use bc_wasm::period::DisplayWindow;
    use jiff::civil::Date;
    use pretty_assertions::assert_eq;

    use super::awaiting_window;
    use super::effective_filter;
    use super::membership_filter;
    use super::stats_window;

    /// Shorthand for a monthly [`DisplayWindow`] starting at `start`.
    fn monthly(start: Date) -> DisplayWindow {
        DisplayWindow::Period {
            period: Period::Monthly,
            start,
        }
    }

    #[test]
    fn keeps_accounts_and_injects_window_when_no_date_bound() {
        let user = bc_api::Filter::new("account:Assets:BankA coles", None, None);

        let eff = effective_filter(&user, &monthly(Date::constant(2026, 6, 1)));

        /* The account term is preserved; the server joins it per leg with the sidebar scope. */
        assert_eq!(eff.query, user.query);
        assert_eq!(eff.date_from, Some(Date::constant(2026, 6, 1)));
        /* Monthly period_end is exclusive: first day of next month. */
        assert_eq!(eff.date_until, Some(Date::constant(2026, 7, 1)));
    }

    #[test]
    fn awaiting_window_until_the_loaded_tag_matches() {
        type Loaded = Result<(DisplayWindow, ()), ()>;
        let current = monthly(Date::constant(2026, 6, 1));
        let fresh: Loaded = Ok((current.clone(), ()));
        let stale: Loaded = Ok((DisplayWindow::AllTime, ()));
        let failed: Loaded = Err(());

        assert!(awaiting_window::<(), ()>(None, &current));
        assert!(awaiting_window(Some(&stale), &current));
        assert!(!awaiting_window(Some(&fresh), &current));
        /* An error will never be followed by a value for this window. */
        assert!(!awaiting_window(Some(&failed), &current));
    }

    #[test]
    fn all_time_injects_no_dates() {
        let user = bc_api::Filter::new("coles", None, None);
        let eff = effective_filter(&user, &DisplayWindow::AllTime);
        assert_eq!(eff.date_from, None);
        assert_eq!(eff.date_until, None);
        assert_eq!(eff.query, user.query);
    }

    #[test]
    fn keeps_filter_dates_and_ignores_window() {
        let user = bc_api::Filter::new("date:>=2026-03-10", None, None);

        let eff = effective_filter(&user, &monthly(Date::constant(2026, 6, 1)));

        /* A date term in the query → the window is NOT injected on either side. */
        assert_eq!(eff.date_from, None);
        assert_eq!(eff.date_until, None);
        assert_eq!(eff.query, user.query);
    }

    #[test]
    fn a_nested_date_term_suppresses_the_window() {
        let user = bc_api::Filter::new("coffee or date:2026", None, None);
        let window = DisplayWindow::Period {
            period: Period::Monthly,
            start: Date::constant(2026, 6, 1),
        };
        let eff = effective_filter(&user, &window);
        assert_eq!((eff.date_from, eff.date_until), (None, None));
        assert_eq!(stats_window(&user, &window), (None, None));
        assert_eq!(
            membership_filter(&user).map(|f| f.query),
            Some("coffee or date:2026".to_owned())
        );
    }

    #[test]
    fn top_level_date_terms_set_the_stats_window() {
        let user = bc_api::Filter::new("date:>=2026-03-10 coles", None, None);
        let window = DisplayWindow::Period {
            period: Period::Monthly,
            start: Date::constant(2026, 6, 1),
        };
        assert_eq!(
            stats_window(&user, &window),
            (Some(Date::constant(2026, 3, 10)), None)
        );
        assert_eq!(
            membership_filter(&user).map(|f| f.query),
            Some("coles".to_owned())
        );
        assert_eq!(
            membership_filter(&bc_api::Filter::new("date:2026", None, None)),
            None
        );
    }
}
