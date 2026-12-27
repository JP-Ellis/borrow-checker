//! What the pages read from the filter's query text, and the edits a chip or a
//! palette commit makes to it. A chip is one top-level conjunct of the query.

use std::collections::HashMap;

use bc_api::Period;
use bc_api::QueryProblem;
use bc_query::Catalog;
use bc_query::Diagnostic;
use bc_query::Expr;
use bc_query::Severity;
use bc_query::Span;
use bc_query::ast::Criterion;
use bc_query::catalog::shortest_endings;
use bc_query::filter::Pred;
use bc_query::filter::ResolvedExpr;
use bc_query::filter::TagPred;
use bc_query::print;
use bc_query::resolve;
use bc_query::shape;
use bc_query::value_text;
use jiff::civil::Date;
#[cfg(target_arch = "wasm32")]
use serde::Deserialize;
#[cfg(target_arch = "wasm32")]
use serde::Serialize;
#[cfg(target_arch = "wasm32")]
use serde::Serializer;
#[cfg(target_arch = "wasm32")]
use tsify::Tsify;

use crate::period::DisplayWindow;
use crate::period::window_containing;

// MARK: Chips

/// `query` as an expression; `None` when blank or unparsable.
fn query_expr(query: &str) -> Option<Expr> {
    let text = query.trim();
    if text.is_empty() {
        return None;
    }
    bc_query::parse(text).ok()
}

/// One top-level conjunct of the query, rendered as a chip.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(target_arch = "wasm32", derive(Serialize, Tsify))]
#[non_exhaustive]
pub struct Chip {
    /// Stable key for a rendered list.
    pub key: String,
    /// What the chip shows: a path term's shortest unique ending, else the
    /// conjunct's canonical text.
    pub label: String,
    /// Hover text: the full path when the label shortens it, then every
    /// problem a resolve finds in the conjunct.
    pub title: Option<String>,
    /// The conjunct's canonical text, which editing opens and dismissing removes.
    pub text: String,
    /// The worst error or warning in the conjunct.
    #[cfg_attr(target_arch = "wasm32", serde(serialize_with = "serialize_severity"))]
    #[cfg_attr(target_arch = "wasm32", tsify(type = "\"error\" | \"warning\" | null"))]
    pub severity: Option<Severity>,
}

/// A severity's name, as `data-mark` and `data-severity` attributes show it.
///
/// # Arguments
///
/// * `severity` - The severity.
#[must_use = "returns the severity's attribute name"]
pub const fn severity_name(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Hint => "hint",
    }
}

/// Writes a severity as its [`severity_name`].
#[cfg(target_arch = "wasm32")]
#[expect(
    clippy::ref_option,
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes the field by reference"
)]
pub(crate) fn serialize_severity<S>(
    severity: &Option<Severity>,
    serializer: S,
) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    severity.map(severity_name).serialize(serializer)
}

/// Every account's and tag's shortest unique ending, keyed by id.
struct Endings {
    /// Account endings.
    accounts: HashMap<String, String>,
    /// Tag endings.
    tags: HashMap<String, String>,
}

impl Endings {
    /// The endings for `catalog`.
    fn new<C>(catalog: &C) -> Self
    where
        C: Catalog,
    {
        Self {
            accounts: shortest_endings(catalog.accounts()),
            tags: shortest_endings(catalog.tags()),
        }
    }
}

/// One chip per top-level conjunct of `query`; none when it is blank or does
/// not parse.
///
/// With a catalog, path terms show their shortest unique ending, and each chip
/// carries the problems a resolve finds in its conjunct. Before the catalog
/// loads, chips show their canonical text with no severity.
///
/// # Arguments
///
/// * `query` - The filter's query text.
/// * `catalog` - The query catalog, once loaded.
#[must_use = "builds the chips for the query without changing it"]
pub fn chips<C>(query: &str, catalog: Option<&C>) -> Vec<Chip>
where
    C: Catalog,
{
    let Some(expr) = query_expr(query) else {
        return Vec::new();
    };
    let diagnostics: Vec<Diagnostic> = catalog.map_or_default(|c| resolve(&expr, c).diagnostics);
    let endings = catalog.map(Endings::new);
    shape::conjuncts(&expr)
        .into_iter()
        .enumerate()
        .map(|(index, conjunct)| {
            let text = print(conjunct);
            let mine: Vec<&Diagnostic> = diagnostics
                .iter()
                .filter(|d| touches(conjunct.span(), d.span))
                .collect();
            let severity = mine
                .iter()
                .map(|d| d.severity)
                .filter(|s| *s != Severity::Hint)
                .min_by_key(|s| s.rank());
            let (label, full) = catalog
                .zip(endings.as_ref())
                .and_then(|(c, e)| path_labels(conjunct, c, e))
                .unwrap_or_else(|| (text.clone(), text.clone()));
            let mut lines: Vec<String> = Vec::new();
            if full != label {
                lines.push(full);
            }
            lines.extend(mine.iter().map(|d| d.message.clone()));
            Chip {
                key: format!("{index}:{text}"),
                label,
                title: (!lines.is_empty()).then(|| lines.join("\n")),
                text,
                severity,
            }
        })
        .collect()
}

/// Whether diagnostic `span` starts or ends inside `conjunct`.
///
/// A contradiction between two conjuncts spans everything between them, so it
/// marks its two ends and spares the conjuncts it merely covers.
fn touches(conjunct: Span, span: Span) -> bool {
    let starts_inside = conjunct.start <= span.start && span.start < conjunct.end;
    let ends_inside =
        span.end > span.start && conjunct.start < span.end && span.end <= conjunct.end;
    starts_inside || ends_inside
}

/// The short and full labels of a conjunct made only of path terms, joined by
/// `or`; `None` for any other conjunct.
fn path_labels<C>(conjunct: &Expr, catalog: &C, endings: &Endings) -> Option<(String, String)>
where
    C: Catalog,
{
    let parts: Vec<&Expr> = match conjunct {
        Expr::Or(items, _) => items.iter().collect(),
        Expr::And(..) | Expr::Not(..) | Expr::Term(_) | Expr::Word(_) => vec![conjunct],
    };
    let labels = parts
        .into_iter()
        .map(|part| path_label(part, catalog, endings))
        .collect::<Option<Vec<(String, String)>>>()?;
    let short: Vec<&str> = labels.iter().map(|(s, _)| s.as_str()).collect();
    let full: Vec<&str> = labels.iter().map(|(_, f)| f.as_str()).collect();
    Some((short.join(" or "), full.join(" or ")))
}

/// A built-in `account:` or `tag:` term's short and full label; `None` for
/// any other expression, or one that does not resolve.
fn path_label<C>(part: &Expr, catalog: &C, endings: &Endings) -> Option<(String, String)>
where
    C: Catalog,
{
    let Expr::Term(term) = part else {
        return None;
    };
    let Criterion::Compare { op, .. } = &term.criterion else {
        return None;
    };
    if term.field.meta {
        return None;
    }
    let Some(ResolvedExpr::Pred(pred)) = resolve(part, catalog).expr else {
        return None;
    };
    let (field, entries, ends, id) = if let Pred::Account { id, .. } = &pred {
        ("account", catalog.accounts(), &endings.accounts, id)
    } else if let Pred::Tag(TagPred::Tag { id, .. }) = &pred {
        ("tag", catalog.tags(), &endings.tags, id)
    } else {
        return None;
    };
    let entry = entries.iter().find(|e| &e.id == id)?;
    let ending = ends.get(id)?;
    let op_text = op.as_str();
    Some((
        format!("{field}:{op_text}{}", value_text(ending)),
        format!("{field}:{op_text}{}", value_text(&entry.display())),
    ))
}

/// A server's query error as one sentence, quoting the text each problem
/// concerns.
///
/// # Arguments
///
/// * `query` - The query the server received.
/// * `problems` - Its problems, with byte spans into `query`.
#[must_use = "formats the problems as a sentence without displaying it"]
pub fn failure(query: &str, problems: &[QueryProblem]) -> String {
    let parts: Vec<String> = problems
        .iter()
        .map(
            |p| match query.get(p.start..p.end).filter(|s| !s.trim().is_empty()) {
                Some(text) => format!("{} (at \u{201c}{text}\u{201d})", p.message),
                None => p.message.clone(),
            },
        )
        .collect();
    format!("The filter didn\u{2019}t run: {}.", parts.join("; "))
}

// MARK: Edits

/// Where a palette commit lands in the stored query.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(target_arch = "wasm32", derive(Deserialize, Tsify))]
#[cfg_attr(
    target_arch = "wasm32",
    serde(tag = "kind", content = "text", rename_all = "snake_case")
)]
#[expect(clippy::exhaustive_enums, reason = "the palette matches every target")]
pub enum EditTarget {
    /// Joined onto the stored query by `and`.
    Append,
    /// In place of the top-level conjunct printed as this text.
    Conjunct(String),
    /// In place of the whole stored query.
    Whole,
}

/// `query` after a palette commit of `expr` to `target`; `None` is blank text.
///
/// An append ANDs `expr` on, so an `or` prints in brackets among other
/// conjuncts, and a blank append changes nothing. A conjunct edit replaces that
/// conjunct in place, and a blank one removes it. A whole edit replaces
/// everything.
///
/// # Arguments
///
/// * `query` - The filter's query text.
/// * `target` - Where the commit lands.
/// * `expr` - The committed query, `None` when the text was blank.
#[must_use = "returns the committed query and leaves the original unmodified"]
pub fn commit(query: &str, target: &EditTarget, expr: Option<Expr>) -> String {
    let stored = query_expr(query);
    let next = match target {
        EditTarget::Append => match expr {
            Some(add) => Some(shape::and_onto(stored.as_ref(), add)),
            None => stored,
        },
        EditTarget::Conjunct(old) => match stored {
            Some(base) => shape::replace_conjunct(&base, old, expr),
            None => expr,
        },
        EditTarget::Whole => expr,
    };
    next.as_ref().map_or_default(print)
}

/// `query` without the top-level conjunct printed as `target`.
///
/// # Arguments
///
/// * `query` - The filter's query text.
/// * `target` - The conjunct's canonical text.
#[must_use = "returns the query without the conjunct; the original is unmodified"]
pub fn remove_conjunct(query: &str, target: &str) -> String {
    query_expr(query)
        .and_then(|expr| shape::remove(&expr, target))
        .as_ref()
        .map_or_default(print)
}

// MARK: Facts

/// What the pages read from a query.
///
/// A blank query sets no dates and narrows nothing. One that does not parse
/// passes through as typed, so the server refuses it and the page says why.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(target_arch = "wasm32", derive(Serialize, Tsify))]
#[non_exhaustive]
#[expect(
    clippy::module_name_repetitions,
    reason = "TypeScript sees the name without its module"
)]
pub struct QueryFacts {
    /// Whether the query has a `date` term anywhere, which takes over from the
    /// display window.
    pub sets_dates: bool,
    /// The inclusive lower bound the top-level `date` terms set.
    #[cfg_attr(target_arch = "wasm32", tsify(type = "IsoDate | null"))]
    pub from: Option<Date>,
    /// The exclusive upper bound the top-level `date` terms set.
    #[cfg_attr(target_arch = "wasm32", tsify(type = "IsoDate | null"))]
    pub until: Option<Date>,
    /// The query without its top-level `date` terms, which the stats and the
    /// sparkline apply through their own window. Unset when nothing remains.
    #[cfg_attr(target_arch = "wasm32", tsify(type = "string | null"))]
    pub membership: Option<String>,
    /// The query as the budget page sends it.
    pub budget: BudgetFacts,
}

/// The query the budget page sends, and what it sets aside.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(target_arch = "wasm32", derive(Serialize, Tsify))]
#[non_exhaustive]
pub struct BudgetFacts {
    /// The query without its top-level `date` and balance-`status` conjuncts.
    pub query: String,
    /// The conjuncts set aside, as canonical text.
    pub stripped: Vec<String>,
    /// Whether a `date` or balance-`status` term remains nested in `query`.
    pub nested: bool,
}

/// Reads the facts the pages need from `query`.
///
/// # Arguments
///
/// * `query` - The filter's query text.
#[must_use = "returns the query's facts and leaves the query unchanged"]
pub fn facts(query: &str) -> QueryFacts {
    let Some(expr) = query_expr(query) else {
        if query.trim().is_empty() {
            return QueryFacts::default();
        }
        return QueryFacts {
            membership: Some(query.to_owned()),
            budget: BudgetFacts {
                query: query.to_owned(),
                ..BudgetFacts::default()
            },
            ..QueryFacts::default()
        };
    };
    let window = shape::date_window(&expr);
    let budget = shape::budget_query(&expr);
    QueryFacts {
        sets_dates: shape::mentions_builtin(&expr, "date"),
        from: window.from,
        until: window.until,
        membership: shape::strip(&expr, |c| shape::is_builtin(c, "date"))
            .kept
            .as_ref()
            .map(print),
        budget: BudgetFacts {
            query: budget.kept.as_ref().map_or_default(print),
            stripped: budget.stripped,
            nested: budget.nested,
        },
    }
}

// MARK: Sparkline

/// The buckets a sparkline fetches, named as the `get_account_sparkline`
/// arguments they fill.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(target_arch = "wasm32", derive(Serialize, Tsify))]
#[non_exhaustive]
pub struct SparklineBuckets {
    /// The width of one bucket.
    #[cfg_attr(target_arch = "wasm32", tsify(type = "Period"))]
    pub period: Period,
    /// How many buckets; `0` when the range is empty and nothing is fetched.
    pub count: u32,
    /// The last day of the range, which the newest bucket contains.
    #[cfg_attr(target_arch = "wasm32", tsify(type = "IsoDate"))]
    pub as_of: Date,
}

/// Context length of the sparkline for a window; all time takes the monthly span.
fn nav_span_len(window: &DisplayWindow) -> jiff::Span {
    match window.period() {
        Some(Period::Fortnightly { .. }) => jiff::Span::new().weeks(8_i64),
        Some(Period::Quarterly | Period::FinancialQuarter { .. }) => {
            jiff::Span::new().months(6_i64)
        }
        Some(Period::CalendarYear | Period::FinancialYear { .. }) => {
            jiff::Span::new().months(12_i64)
        }
        Some(Period::Daily | Period::Weekly) => jiff::Span::new().days(14_i64),
        // Monthly, all time, and future #[non_exhaustive] variants.
        _ => jiff::Span::new().weeks(13_i64),
    }
}

/// Exclusive end of the nav span: the window end, or tomorrow for all time.
fn nav_end(window: &DisplayWindow, today: Date) -> Date {
    window
        .bounds()
        .1
        .unwrap_or_else(|| today.saturating_add(jiff::Span::new().days(1_i64)))
}

/// Resolves the overarching sparkline span `[start, end)` for the active filter.
///
/// Stage 1 of the span-driven sparkline bucketing. The source depends on the
/// query's top-level `date` bounds:
///
/// * both bounds → the exact filter range;
/// * a lower bound only → `[from, nav_end)`;
/// * an upper bound only → a nav-length span ending at `until`;
/// * no date bound, all time → `[first_activity, nav_end)` (or the fallback
///   nav-length span when there is no activity yet);
/// * no date bound, a period window → the `PeriodNav` span ending at the
///   window end.
///
/// Nothing constrains `from <= until`, so an inverted filter range
/// yields an inverted (empty) span. Callers must treat `start >= end` as
/// "matches nothing"; [`sparkline_buckets`] does exactly that.
///
/// # Arguments
///
/// * `query` - The filter's query, as [`facts`] reads it.
/// * `window` - The page's display window.
/// * `first_activity` - The selected account's earliest activity date (and, with
///   roll-up, its descendants'), if any.
/// * `today` - Today's date; only consulted for an unbounded all-time span.
///
/// # Returns
///
/// The `[start, end)` span to bucket.
fn sparkline_span(
    query: &QueryFacts,
    window: &DisplayWindow,
    first_activity: Option<Date>,
    today: Date,
) -> (Date, Date) {
    // Nested-only `date` terms leave no top-level bounds: like `stats_window`,
    // that means all time rather than the display window.
    let nested_only = query.from.is_none() && query.until.is_none() && query.sets_dates;
    let effective = if nested_only {
        &DisplayWindow::AllTime
    } else {
        window
    };
    let end = nav_end(effective, today);
    match (query.from, query.until, effective, first_activity) {
        (Some(from), Some(until), _, _) => (from, until),
        (Some(from), None, _, _) => (from, end),
        (None, Some(until), _, _) => (until.saturating_sub(nav_span_len(effective)), until),
        (None, None, DisplayWindow::AllTime, Some(first)) => (first, end),
        (None, None, _, _) => (end.saturating_sub(nav_span_len(effective)), end),
    }
}

/// Number of `bucket`-wide buckets needed for the oldest calendar-snapped bucket
/// to reach back to (or before) `span_start`, with the newest bucket containing
/// `as_of`.
///
/// Mirrors `bc_core::balance::bucket_ranges`: buckets are snapped to calendar
/// boundaries and the newest one contains `as_of`, so the oldest may start
/// before `span_start` (an accepted partial oldest bucket). Walks bucket
/// boundaries backward from `as_of` until coverage reaches `span_start`, reusing
/// [`window_containing`] for the DTO [`Period`] calendar math.
///
/// # Arguments
///
/// * `bucket` - The bucket granularity chosen by stage 2.
/// * `span_start` - Inclusive start the oldest bucket must reach.
/// * `as_of` - Reference date the newest bucket contains.
///
/// # Returns
///
/// The bucket count (always `>= 1`).
fn coverage_count(bucket: &Period, span_start: Date, as_of: Date) -> u32 {
    let mut count: u32 = 1;
    let mut cur_start = window_containing(bucket, as_of);
    while cur_start > span_start {
        let prev_day = cur_start.saturating_sub(jiff::Span::new().days(1_i64));
        cur_start = window_containing(bucket, prev_day);
        count = count.saturating_add(1);
    }
    count
}

/// Resolves the sparkline's buckets for the active filter.
///
/// Composes stage 1 ([`sparkline_span`]) and stage 2
/// ([`bc_api::sparkline_bucketing_for`]). For an **unaligned** span (either
/// top-level `date` bound set, or the all-time window) the nominal count is
/// bumped via [`coverage_count`] so the oldest calendar-snapped bucket reaches
/// the resolved span start (the lower bound, the nav-length lookback from the
/// upper bound, or `first_activity` for all time); without the bump the
/// leading postings would fall outside every bucket and be dropped from the
/// date-clamped fetch, desyncing the sparkline from the balance tiles.
/// `PeriodNav` spans are calendar-aligned and keep the nominal stage-2 count
/// unchanged.
///
/// An inverted filter range (lower bound after upper) matches nothing, so the
/// count is `0` and callers must render an empty sparkline rather than fetching.
///
/// The corrected count flows to both the dashboard title and the client fetch,
/// keeping the rendered bar count and the title label in sync.
///
/// # Arguments
///
/// * `query` - The filter's query text.
/// * `window` - The page's display window.
/// * `first_activity` - The selected account's earliest activity date (and, with
///   roll-up, its descendants'), if any.
/// * `today` - Today's date; only consulted for an unbounded all-time span.
///
/// # Returns
///
/// The buckets to fetch and render; a `count` of `0` means the span is empty
/// and nothing should be fetched or drawn.
#[must_use = "returns the buckets to fetch; nothing is fetched"]
pub fn sparkline_buckets(
    query: &str,
    window: &DisplayWindow,
    first_activity: Option<Date>,
    today: Date,
) -> SparklineBuckets {
    let read = facts(query);
    let (span_start, span_end) = sparkline_span(&read, window, first_activity, today);
    let as_of = span_end.saturating_sub(jiff::Span::new().days(1_i64));
    if span_start >= span_end {
        return SparklineBuckets {
            period: Period::Daily,
            count: 0,
            as_of,
        };
    }
    let (bucket, nominal) = bc_api::sparkline_bucketing_for(span_start, span_end);
    let unaligned = read.sets_dates || matches!(window, DisplayWindow::AllTime);
    let count = if unaligned {
        nominal.max(coverage_count(&bucket, span_start, as_of))
    } else {
        nominal
    };
    SparklineBuckets {
        period: bucket,
        count,
        as_of,
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_query::catalog::MetaKey;
    use bc_query::catalog::MetaType;
    use bc_query::catalog::PathEntry;
    use bc_query::catalog::Snapshot;
    use bc_query::parse;
    use jiff::Span;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    /// An invented ledger.
    fn catalog() -> Snapshot {
        Snapshot::new(
            vec![
                PathEntry::new("a1", ["Expenses", "Food"]),
                PathEntry::new("a2", ["Expenses", "Food", "Groceries"]),
                PathEntry::new("a3", ["Income", "Food"]),
                PathEntry::new("a4", ["Assets", "Bank"]),
                PathEntry::new("a5", ["Liabilities", "Credit Card"]),
            ],
            vec![
                PathEntry::new("t1", ["me"]),
                PathEntry::new("t3", ["institution"]),
                PathEntry::new("t4", ["institution", "bank-a"]),
            ],
            Vec::new(),
            vec![MetaKey::new("km", MetaType::Number, 2)],
        )
    }

    /// The chips for `query` against the fixture catalog.
    fn chips(query: &str) -> Vec<Chip> {
        super::chips(query, Some(&catalog()))
    }

    #[test]
    fn a_blank_or_unparsable_query_has_no_chips() {
        assert_eq!(chips(""), []);
        assert_eq!(chips("(open"), []);
    }

    #[test]
    fn each_top_level_conjunct_is_a_chip_carrying_its_text() {
        let got = chips("tag:me (coffee or tea) -status:flagged");
        let texts: Vec<&str> = got.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(texts, vec!["tag:me", "coffee or tea", "-status:flagged"]);
        assert_eq!(got.get(1).map(|c| c.key.as_str()), Some("1:coffee or tea"));
    }

    #[rstest]
    #[case(
        "account:Expenses:Food:Groceries",
        "account:Groceries",
        Some("account:Expenses:Food:Groceries")
    )]
    #[case("account:=Assets:Bank", "account:=Bank", Some("account:=Assets:Bank"))]
    #[case("account:Expenses:Food", "account:Expenses:Food", None)]
    #[case("tag:institution:bank-a", "tag:bank-a", Some("tag:institution:bank-a"))]
    #[case(
        "account:\"Liabilities:Credit Card\"",
        "account:\"Credit Card\"",
        Some("account:\"Liabilities:Credit Card\"")
    )]
    #[case(
        "(account:Assets:Bank or account:Groceries)",
        "account:Bank or account:Groceries",
        Some("account:Assets:Bank or account:Expenses:Food:Groceries")
    )]
    #[case("coffee", "coffee", None)]
    #[case(
        "@km:>1 x",
        "@km:>1",
        Some("2 values of '@km' are not numbers and were not compared")
    )]
    fn path_chips_show_the_shortest_ending(
        #[case] query: &str,
        #[case] label: &str,
        #[case] title: Option<&str>,
    ) {
        let first = chips(query).into_iter().next().expect("a chip");
        assert_eq!(
            (first.label.as_str(), first.title.as_deref()),
            (label, title)
        );
    }

    #[test]
    fn before_the_catalog_loads_chips_show_their_text_only() {
        let got = super::chips::<Snapshot>("account:Expenses:Food:Groceries", None);
        assert_eq!(
            got,
            vec![Chip {
                key: "0:account:Expenses:Food:Groceries".to_owned(),
                label: "account:Expenses:Food:Groceries".to_owned(),
                title: None,
                text: "account:Expenses:Food:Groceries".to_owned(),
                severity: None,
            }]
        );
    }

    #[test]
    fn a_chip_the_catalog_no_longer_resolves_shows_the_error() {
        let got = chips("account:Assets:Gone status:reconciled");
        assert_eq!(
            got.iter().map(|c| c.severity).collect::<Vec<_>>(),
            vec![Some(Severity::Error), None]
        );
        assert!(
            got.first()
                .and_then(|c| c.title.as_deref())
                .is_some_and(|t| t.contains("no account matches 'Assets:Gone'")),
            "{got:?}"
        );
    }

    #[rstest]
    #[case("status:reconciled tag:me status:flagged")]
    #[case("account:Assets:Bank tag:me account:Expenses:Food")]
    fn a_contradiction_marks_both_ends_and_spares_the_middle(#[case] query: &str) {
        let got = chips(query);
        assert_eq!(
            got.iter().map(|c| c.severity).collect::<Vec<_>>(),
            vec![Some(Severity::Warning), None, Some(Severity::Warning)]
        );
    }

    #[test]
    fn an_unknown_field_chip_carries_its_warning() {
        let got = chips("acount:x status:reconciled"); // spellchecker:disable-line
        assert_eq!(
            got.iter().map(|c| c.severity).collect::<Vec<_>>(),
            vec![Some(Severity::Warning), None]
        );
        assert!(
            got.first()
                .and_then(|c| c.title.as_deref())
                .is_some_and(|t| t.contains("is ignored")),
            "{got:?}"
        );
    }

    #[test]
    fn a_hint_shows_on_hover_without_a_severity() {
        let first = chips("-account:Assets:Bank")
            .into_iter()
            .next()
            .expect("a chip");
        assert_eq!(first.severity, None);
        assert!(
            first.title.as_deref().is_some_and(|t| t.contains("-any:(")),
            "{first:?}"
        );
    }

    #[test]
    fn a_query_failure_quotes_each_span() {
        assert_eq!(
            failure(
                "@pyee:x (open",
                &[
                    QueryProblem::new("unknown key '@pyee'", 0, 5),
                    QueryProblem::new("unclosed '('", 8, 9),
                    QueryProblem::new("somewhere", 99, 120),
                ]
            ),
            "The filter didn\u{2019}t run: unknown key '@pyee' (at \u{201c}@pyee\u{201d}); \
             unclosed '(' (at \u{201c}(\u{201d}); somewhere."
        );
    }

    #[rstest]
    #[case::accented("\"Café\" and tag:gone", 12, 20)]
    #[case::emoji("\"😀\" and tag:gone", 11, 19)]
    fn text_before_a_problem_may_be_non_ascii(
        #[case] query: &str,
        #[case] start: usize,
        #[case] end: usize,
    ) {
        assert_eq!(
            failure(
                query,
                &[QueryProblem::new("no tag matches 'gone'", start, end)]
            ),
            "The filter didn\u{2019}t run: no tag matches 'gone' (at \u{201c}tag:gone\u{201d})."
        );
        assert_eq!(
            chips(query).iter().map(|c| c.severity).collect::<Vec<_>>(),
            vec![None, Some(Severity::Error)]
        );
    }

    #[rstest]
    #[case(Severity::Error, "error")]
    #[case(Severity::Warning, "warning")]
    #[case(Severity::Hint, "hint")]
    fn severities_have_attribute_names(#[case] severity: Severity, #[case] name: &str) {
        assert_eq!(severity_name(severity), name);
    }

    #[rstest]
    #[case("tag:me", EditTarget::Append, Some("coffee"), "tag:me coffee")]
    #[case("tag:me", EditTarget::Append, Some("a or b"), "tag:me (a or b)")]
    #[case("", EditTarget::Append, Some("a or b"), "a or b")]
    #[case("tag:me", EditTarget::Append, Some("tag:me"), "tag:me")]
    #[case("tag:me", EditTarget::Append, None, "tag:me")]
    #[case("a (b or c) d", EditTarget::Conjunct("b or c".to_owned()), Some("x"), "a x d")]
    #[case("a (b or c) d", EditTarget::Conjunct("d".to_owned()), None, "a (b or c)")]
    #[case("a (b or c) d", EditTarget::Conjunct("gone".to_owned()), Some("x"), "a (b or c) d x")]
    #[case("", EditTarget::Conjunct("gone".to_owned()), Some("x"), "x")]
    #[case("a b", EditTarget::Whole, Some("x y"), "x y")]
    #[case("a b", EditTarget::Whole, None, "")]
    fn commits_land_where_the_edit_points(
        #[case] stored: &str,
        #[case] target: EditTarget,
        #[case] typed: Option<&str>,
        #[case] expected: &str,
    ) {
        let next = commit(
            stored,
            &target,
            typed.map(|text| parse(text).expect("parses")),
        );
        assert_eq!(next, expected);
    }

    #[test]
    fn dismissing_a_chip_removes_its_conjunct() {
        let one_left = remove_conjunct("(tag:recurring or tag:work) tea", "tea");
        assert_eq!(one_left, "tag:recurring or tag:work");
        let none_left = remove_conjunct(&one_left, "tag:recurring or tag:work");
        assert_eq!(none_left, "");
    }

    #[rstest]
    #[case::blank("", None)]
    #[case::spaces("  ", None)]
    #[case::unparsable(" date:2026 (open", Some(" date:2026 (open"))]
    #[case::dates_only("date:2026", None)]
    #[case::text("coles", Some("coles"))]
    #[case::status("status:unbalanced", Some("status:unbalanced"))]
    #[case::beside_dates("date:>=2026-03-10 coles", Some("coles"))]
    #[case::nested_dates_stay("coffee or date:2026", Some("coffee or date:2026"))]
    fn membership_drops_top_level_dates(#[case] query: &str, #[case] expected: Option<&str>) {
        assert_eq!(facts(query).membership.as_deref(), expected);
    }

    #[rstest]
    #[case::none("coles", false, None, None)]
    #[case::unparsable("date:2026 (open", false, None, None)]
    #[case::lower_bound("date:>=2026-03-10 coles", true, Some(date(2026, 3, 10)), None)]
    #[case::whole_year("date:2026", true, Some(date(2026, 1, 1)), Some(date(2027, 1, 1)))]
    #[case::nested("coffee or date:2026", true, None, None)]
    fn dates_are_read_from_the_top_level(
        #[case] query: &str,
        #[case] sets_dates: bool,
        #[case] from: Option<Date>,
        #[case] until: Option<Date>,
    ) {
        let got = facts(query);
        assert_eq!(
            (got.sets_dates, got.from, got.until),
            (sets_dates, from, until)
        );
    }

    #[rstest]
    #[case("date:>=2026-06-01 rent", "rent", &["date:>=2026-06-01"], false)]
    #[case("status:unbalanced rent", "rent", &["status:unbalanced"], false)]
    #[case("date:2026", "", &["date:2026"], false)]
    #[case("rent or date:2026", "rent or date:2026", &[], true)]
    #[case("rent (x date:2026)", "rent x", &["date:2026"], false)]
    #[case("status:reconciled", "status:reconciled", &[], false)]
    #[case("  ", "", &[], false)]
    #[case(" date:2026 (open", " date:2026 (open", &[], false)]
    fn the_budget_sets_aside_top_level_inert_terms(
        #[case] query: &str,
        #[case] sent: &str,
        #[case] stripped: &[&str],
        #[case] nested: bool,
    ) {
        let got = facts(query).budget;
        assert_eq!(got.query, sent);
        assert_eq!(got.stripped, stripped);
        assert_eq!(got.nested, nested);
    }

    /// Shorthand for a monthly [`DisplayWindow`] starting at `start`.
    fn monthly(start: Date) -> DisplayWindow {
        DisplayWindow::Period {
            period: Period::Monthly,
            start,
        }
    }

    /// Oldest calendar-snapped bucket start for `count` `bucket`-wide buckets whose
    /// newest contains `as_of` — mirrors `bc_core::balance::bucket_ranges`.
    fn oldest_bucket_start(bucket: &Period, count: u32, as_of: Date) -> Date {
        let mut start = window_containing(bucket, as_of);
        for _ in 1..count {
            let prev_day = start.saturating_sub(Span::new().days(1_i64));
            start = window_containing(bucket, prev_day);
        }
        start
    }

    #[test]
    fn a_nested_date_term_makes_the_sparkline_all_time() {
        let query = "coffee or date:2025";
        let window = DisplayWindow::Period {
            period: Period::Monthly,
            start: Date::constant(2026, 6, 1),
        };
        let first = Date::constant(2024, 2, 10);
        let today = Date::constant(2026, 6, 15);
        let (span_start, span_end) = sparkline_span(&facts(query), &window, Some(first), today);
        assert_eq!((span_start, span_end), (first, Date::constant(2026, 6, 16)));
        let SparklineBuckets {
            period: bucket,
            count,
            as_of,
        } = sparkline_buckets(query, &window, Some(first), today);
        assert!(oldest_bucket_start(&bucket, count, as_of) <= first);
    }

    #[test]
    fn sparkline_span_nav_source_reproduces_year_density() {
        let query = "";
        /* CalendarYear window starting 2025-01-01. */
        let window = DisplayWindow::Period {
            period: Period::CalendarYear,
            start: date(2025, 1, 1),
        };
        let (start, end) = sparkline_span(&facts(query), &window, None, date(2025, 1, 1));
        assert_eq!(end, date(2026, 1, 1));
        /* 12-month span → Monthly × 12 via stage 2. */
        assert_eq!(
            bc_api::sparkline_bucketing_for(start, end),
            (Period::Monthly, 12)
        );
    }

    #[test]
    fn sparkline_span_both_bounds_is_exact_filter_range() {
        let query = "date:>=2025-03-01 date:<2025-04-15";
        let (start, end) = sparkline_span(
            &facts(query),
            &monthly(date(2025, 1, 1)),
            None,
            date(2025, 1, 1),
        );
        assert_eq!((start, end), (date(2025, 3, 1), date(2025, 4, 15)));
    }

    #[test]
    fn sparkline_span_after_only_ends_at_nav_end() {
        let query = "date:>=2025-02-10";
        let (start, end) = sparkline_span(
            &facts(query),
            &monthly(date(2025, 6, 1)),
            None,
            date(2025, 6, 1),
        );
        assert_eq!(start, date(2025, 2, 10));
        assert_eq!(end, Period::Monthly.advance(date(2025, 6, 1)));
    }

    #[test]
    fn sparkline_span_before_only_uses_nav_length_ending_at_until() {
        let query = "date:<2025-06-01";
        let window = DisplayWindow::Period {
            period: Period::CalendarYear,
            start: date(2025, 1, 1),
        };
        let (start, end) = sparkline_span(&facts(query), &window, None, date(2025, 1, 1));
        assert_eq!(end, date(2025, 6, 1));
        /* Year granularity → ~12-month lookback ending at `until`. */
        assert_eq!(start, date(2024, 6, 1));
    }

    #[test]
    fn all_time_span_is_first_activity_to_tomorrow() {
        let today = Date::constant(2026, 9, 20);
        let span = sparkline_span(
            &facts(""),
            &DisplayWindow::AllTime,
            Some(Date::constant(2015, 3, 10)),
            today,
        );
        assert_eq!(
            span,
            (Date::constant(2015, 3, 10), Date::constant(2026, 9, 21))
        );
    }

    #[test]
    fn all_time_span_without_activity_falls_back_to_thirteen_weeks() {
        let today = Date::constant(2026, 9, 20);
        let span = sparkline_span(&facts(""), &DisplayWindow::AllTime, None, today);
        assert_eq!(
            span,
            (
                Date::constant(2026, 9, 21).saturating_sub(Span::new().weeks(13_i64)),
                Date::constant(2026, 9, 21)
            )
        );
    }

    #[test]
    fn all_time_bucketing_reaches_first_activity() {
        let today = Date::constant(2026, 9, 20);
        let first = Date::constant(2015, 3, 10);
        let SparklineBuckets {
            period: bucket,
            count,
            as_of,
        } = sparkline_buckets("", &DisplayWindow::AllTime, Some(first), today);
        assert_eq!(bucket, Period::CalendarYear);
        assert_eq!(as_of, today);
        assert!(oldest_bucket_start(&bucket, count, today) <= first);
    }

    #[test]
    fn explicit_filter_coverage_reaches_span_start() {
        /* Weekly case from the bug report: [2025-01-01, 2025-02-11) is 41 days →
         * stage 2 picks (Weekly, 6), but calendar snapping drops the oldest days.
         * The corrected count bumps to 7 so the oldest bucket reaches Jan 1. */
        let query = "date:>=2025-01-01 date:<2025-02-11";

        let SparklineBuckets {
            period: bucket,
            count,
            as_of,
        } = sparkline_buckets(query, &monthly(date(2025, 1, 1)), None, date(2025, 1, 1));

        assert_eq!(bucket, Period::Weekly);
        /* Nominal ceil(41/7) = 6 would undershoot; coverage bumps to 7. */
        assert_eq!(count, 7);
        assert!(oldest_bucket_start(&bucket, count, as_of) <= date(2025, 1, 1));
        /* Prove the nominal count really would have dropped the leading days. */
        assert!(oldest_bucket_start(&bucket, 6, as_of) > date(2025, 1, 1));
    }

    #[test]
    fn explicit_filter_coverage_reaches_span_start_monthly() {
        /* Monthly analogue: [2025-01-15, 2025-08-20) is 217 days → (Monthly, 7),
         * whose oldest bucket snaps to Feb 1 and drops the Jan 15–31 window. The
         * corrected count bumps to 8 so the oldest bucket reaches Jan 1 ≤ Jan 15. */
        let query = "date:>=2025-01-15 date:<2025-08-20";

        let SparklineBuckets {
            period: bucket,
            count,
            as_of,
        } = sparkline_buckets(query, &monthly(date(2025, 1, 1)), None, date(2025, 1, 1));

        assert_eq!(bucket, Period::Monthly);
        assert_eq!(count, 8);
        assert!(oldest_bucket_start(&bucket, count, as_of) <= date(2025, 1, 15));
        assert!(oldest_bucket_start(&bucket, 7, as_of) > date(2025, 1, 15));
    }

    #[test]
    fn nav_span_keeps_nominal_count() {
        /* No explicit date bound → nav path keeps the stage-2 nominal count
         * unchanged (calendar-aligned span already covers exactly). */
        let query = "";
        let window = DisplayWindow::Period {
            period: Period::CalendarYear,
            start: date(2025, 1, 1),
        };
        let SparklineBuckets {
            period: bucket,
            count,
            ..
        } = sparkline_buckets(query, &window, None, date(2025, 1, 1));
        assert_eq!((bucket, count), (Period::Monthly, 12));
    }

    /// The `PeriodNav` densities are emergent from two independent constants —
    /// [`super::nav_span_len`] and the `bc_api` threshold ladder — so they are
    /// pinned here for every [`Period`] variant.
    #[rstest]
    #[case(Period::Daily, Period::Daily, 14)]
    #[case(Period::Weekly, Period::Daily, 14)]
    #[case(Period::Fortnightly { anchor: jiff::civil::Date::constant(2026, 3, 2) }, Period::Weekly, 8)]
    #[case(Period::Monthly, Period::Weekly, 13)]
    #[case(Period::Quarterly, Period::Monthly, 6)]
    #[case(
        Period::FinancialQuarter { start_month: 7, start_day: 1 },
        Period::Monthly,
        6
    )]
    #[case(Period::CalendarYear, Period::Monthly, 12)]
    #[case(
        Period::FinancialYear { start_month: 7, start_day: 1 },
        Period::Monthly,
        12
    )]
    fn nav_densities_unchanged(
        #[case] period: Period,
        #[case] expected_bucket: Period,
        #[case] expected_count: u32,
    ) {
        let query = "";
        let today = date(2025, 6, 15);
        let window = DisplayWindow::Period {
            start: window_containing(&period, today),
            period,
        };

        let SparklineBuckets {
            period: bucket,
            count,
            ..
        } = sparkline_buckets(query, &window, None, today);

        assert_eq!((bucket, count), (expected_bucket, expected_count));
    }

    #[test]
    fn inverted_filter_range_yields_empty_bucketing() {
        /* `date:>=2025-06-01 date:<2025-01-01` matches nothing, so the sparkline
         * must render explicitly empty rather than collapsing to a single bar. */
        let query = "date:>=2025-06-01 date:<2025-01-01";

        let SparklineBuckets {
            period: bucket,
            count,
            as_of,
        } = sparkline_buckets(query, &monthly(date(2025, 1, 1)), None, date(2025, 1, 1));

        assert_eq!(count, 0);
        assert_eq!(bucket, Period::Daily);
        assert_eq!(as_of, date(2024, 12, 31));
    }

    #[test]
    fn equal_filter_bounds_yield_empty_bucketing() {
        /* A half-open span of zero length is equally empty. */
        let query = "date:>=2025-03-01 date:<2025-03-01";

        let SparklineBuckets { count, .. } =
            sparkline_buckets(query, &monthly(date(2025, 1, 1)), None, date(2025, 1, 1));

        assert_eq!(count, 0);
    }
}
