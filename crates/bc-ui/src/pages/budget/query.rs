//! Pure filter-shaping helpers for the budget page (native-testable).

use bc_api::Filter;
use bc_wasm::query::facts;

/// The filter the budget sends: the query without its top-level `date` and
/// balance-`status` conjuncts, and no window (budgets follow `PeriodNav`).
///
/// # Arguments
///
/// * `user` - The active global filter.
#[must_use = "returns a new budget filter and leaves `user` unmodified"]
pub fn budget_effective_filter(user: &Filter) -> Filter {
    Filter::new(facts(&user.query).budget.query, None, None)
}

/// The inert-filter hint, or `None` when nothing is inert.
///
/// # Arguments
///
/// * `filter` - The active global filter.
#[must_use = "returns the hint to show; this function displays nothing"]
pub fn inert_hint(filter: &Filter) -> Option<String> {
    let split = facts(&filter.query).budget;
    let mut sentences: Vec<String> = Vec::new();
    if !split.stripped.is_empty() {
        sentences.push(format!(
            "Date and balance filters don\u{2019}t apply to budgets \u{2014} ignoring {}; using the selected period.",
            split.stripped.join(" ")
        ));
    }
    if split.nested {
        sentences.push(
            "Date and balance terms under \u{201c}or\u{201d} or \u{201c}-\u{201d}, or inside \u{201c}any:(\u{2026})\u{201d}, still apply to budgets."
                .to_owned(),
        );
    }
    (!sentences.is_empty()).then(|| sentences.join(" "))
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_api::Filter;
    use jiff::civil::Date;
    use pretty_assertions::assert_eq;

    use super::budget_effective_filter;
    use super::inert_hint;

    #[test]
    fn the_sent_filter_drops_inert_terms_and_the_window() {
        let user = Filter::new("date:2026 rent", Some(Date::constant(2026, 6, 1)), None);
        assert_eq!(
            budget_effective_filter(&user),
            Filter::new("rent", None, None)
        );
    }

    #[test]
    fn the_hint_names_what_was_stripped_and_what_still_applies() {
        assert_eq!(inert_hint(&Filter::new("rent", None, None)), None);
        assert_eq!(
            inert_hint(&Filter::new("date:>=2026-01-01 rent", None, None)).as_deref(),
            Some(
                "Date and balance filters don\u{2019}t apply to budgets \u{2014} ignoring date:>=2026-01-01; using the selected period."
            )
        );
        assert_eq!(
            inert_hint(&Filter::new("rent or status:unbalanced", None, None)).as_deref(),
            Some(
                "Date and balance terms under \u{201c}or\u{201d} or \u{201c}-\u{201d}, or inside \u{201c}any:(\u{2026})\u{201d}, still apply to budgets."
            )
        );
        assert_eq!(
            inert_hint(&Filter::new("rent (x date:2026)", None, None)).as_deref(),
            Some(
                "Date and balance filters don\u{2019}t apply to budgets \u{2014} ignoring date:2026; using the selected period."
            )
        );
    }
}
