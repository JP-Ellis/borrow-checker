//! Paging state for the lazily loaded register, and the balance-column mode.
//! Leptos-free so the merge rules are native-testable.

use std::collections::HashMap;

use bc_api::Amount;
use bc_api::RegisterCursor;
use bc_api::RegisterPage;
use bc_api::RegisterRow;
use rust_decimal::Decimal;

use crate::pending_warnings::SaveWarning;

/// Rows fetched per request.
pub const PAGE_SIZE: u32 = 100;

/// `localStorage` key holding the balance mode's [`BalanceMode::as_str`] value.
pub const BALANCE_MODE_KEY: &str = "accounts.balance_mode";

/// What asked for the next page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadTrigger {
    /// The scroll handler, which fires on every scroll event.
    Scroll,
    /// The load-more button or `j` past the last row: a deliberate request.
    Explicit,
}

/// Everything the register has loaded so far.
///
/// A *reset* (selection, window, filter, roll-up or data change) replaces
/// `rows`, asking for at least as many as were on screen so an edit does not
/// collapse the list. An *extend* appends the next page. Every request carries
/// the `generation` current when it started; a response from an older
/// generation is dropped.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LoadedRegister {
    /// Rows in display order.
    pub rows: Vec<RegisterRow>,
    /// Matching rows across every page.
    pub total: u32,
    /// Resume point for the next page; `None` once everything is loaded.
    pub next_cursor: Option<RegisterCursor>,
    /// A request is in flight.
    pub loading: bool,
    /// The most recent request failed and has not been retried yet.
    pub failed: bool,
    /// Bumped by every reset.
    pub generation: u32,
    /// The accounts whose postings make up the rows' amounts.
    pub account_ids: Vec<String>,
    /// Archived sub-accounts shape some matching row, loaded or not.
    pub includes_archived: bool,
}

impl LoadedRegister {
    /// Starts a reset. Returns the new generation and the limit to request:
    /// `PAGE_SIZE`, or the loaded row count when that is larger.
    pub fn begin_reset(&mut self) -> (u32, u32) {
        self.generation = self.generation.wrapping_add(1);
        self.loading = true;
        self.failed = false;
        let loaded = u32::try_from(self.rows.len()).unwrap_or(u32::MAX);
        (self.generation, PAGE_SIZE.max(loaded))
    }

    /// Starts an extend, or `None` while a request is in flight or the end
    /// has been reached. After a failed request only an [`LoadTrigger::Explicit`]
    /// call (or a reset) tries again; the scroll handler keeps calling this and
    /// would otherwise re-fire one API call per scroll event against a
    /// persistent backend error.
    pub fn begin_extend(&mut self, trigger: LoadTrigger) -> Option<(u32, RegisterCursor)> {
        if self.loading {
            return None;
        }
        if self.failed {
            if trigger == LoadTrigger::Scroll {
                return None;
            }
            self.failed = false;
        }
        let cursor = self.next_cursor.clone()?;
        self.loading = true;
        Some((self.generation, cursor))
    }

    /// Applies a reset response; `false` (and no change) when `generation` is stale.
    pub fn apply_reset(&mut self, generation: u32, page: RegisterPage) -> bool {
        if generation != self.generation {
            return false;
        }
        self.rows = page.rows;
        self.total = page.total;
        self.next_cursor = page.next_cursor;
        self.account_ids = page.account_ids;
        self.includes_archived = page.includes_archived;
        self.loading = false;
        true
    }

    /// Applies an extend response; `false` (and no change) when `generation` is stale.
    pub fn apply_extend(&mut self, generation: u32, page: RegisterPage) -> bool {
        if generation != self.generation {
            return false;
        }
        self.rows.extend(page.rows);
        self.total = page.total;
        self.next_cursor = page.next_cursor;
        self.account_ids = page.account_ids;
        self.includes_archived = page.includes_archived;
        self.loading = false;
        true
    }

    /// Clears `loading` and sets `failed` after a failed request of `generation`.
    pub fn fail(&mut self, generation: u32) {
        if generation == self.generation {
            self.loading = false;
            self.failed = true;
        }
    }

    /// Empties the register (e.g. no account selected) and bumps the
    /// generation, so a response already in flight from before the clear is
    /// dropped instead of repopulating it.
    pub fn clear(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.rows.clear();
        self.total = 0;
        self.next_cursor = None;
        self.account_ids.clear();
        self.includes_archived = false;
        self.loading = false;
        self.failed = false;
    }

    /// `true` once every matching row is loaded.
    ///
    /// A default, never-reset register also reports `true`: it has no
    /// `next_cursor` because it has never asked for one, not because it
    /// exhausted the register.
    #[must_use = "returns whether no further page is pending"]
    pub fn fully_loaded(&self) -> bool {
        self.next_cursor.is_none()
    }
}

/// `id` when its transaction is among `rows`, else `None`.
#[must_use = "returns `id` only if its transaction is still in `rows`"]
pub fn retain_present(id: Option<String>, rows: &[RegisterRow]) -> Option<String> {
    id.filter(|selected| rows.iter().any(|r| r.transaction.id == *selected))
}

/// What a linked transaction does once the register's rows settle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkOutcome {
    /// The row is loaded: expand it. Its detail takes any pending warnings.
    Expand,
    /// The row is not loaded, and the save that linked it had warnings. They
    /// return as a sticky toast, so "View" never loses them.
    Rewarn(Vec<SaveWarning>),
    /// The row is not loaded and nothing was pending: a stale or pasted link.
    Silent,
}

/// Decides what a linked transaction `id` does over settled `rows`.
///
/// # Arguments
///
/// * `rows` - The settled register rows.
/// * `id` - The linked transaction.
/// * `take_pending` - Takes the warnings pending for `id`; called only on a
///   miss, so a found row's detail still takes them.
#[must_use = "takes pending warnings on a miss; act on the returned outcome"]
pub fn link_outcome(
    rows: &[RegisterRow],
    id: &str,
    take_pending: impl FnOnce() -> Vec<SaveWarning>,
) -> LinkOutcome {
    if rows.iter().any(|r| r.transaction.id == id) {
        return LinkOutcome::Expand;
    }
    let warnings = take_pending();
    if warnings.is_empty() {
        LinkOutcome::Silent
    } else {
        LinkOutcome::Rewarn(warnings)
    }
}

/// Whether a just-created transaction will show as a row in this register.
///
/// Decided at save time, before the refetch lands: the transaction needs a
/// leg in one of the register's accounts, a date inside the window, and no
/// query that could hide it. An active query always counts as hiding it.
///
/// # Arguments
///
/// * `legs` - The created transaction's leg account ids.
/// * `register_accounts` - The accounts whose postings the register lists.
/// * `in_window` - Whether the transaction's date is inside the display window.
/// * `filtered` - Whether a query narrows the register.
#[must_use = "returns whether the new transaction will appear as a row"]
pub fn created_row_shows(
    legs: &[String],
    register_accounts: &[String],
    in_window: bool,
    filtered: bool,
) -> bool {
    in_window && !filtered && legs.iter().any(|leg| register_accounts.contains(leg))
}

/// Direction of a keyboard selection move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Towards the end of the register (`j`).
    Down,
    /// Towards the start of the register (`k`).
    Up,
}

/// The id a `step` from `current` selects, clamped to the loaded rows.
///
/// With nothing selected, or a selection that is no longer loaded, either
/// step selects the first row. `None` only when there are no rows.
#[must_use = "returns the id to select; the selection itself is unchanged"]
pub fn next_selection(rows: &[RegisterRow], current: Option<&str>, step: Step) -> Option<String> {
    let last = rows.len().checked_sub(1)?;
    let at = current.and_then(|id| rows.iter().position(|r| r.transaction.id == id));
    let to = match (at, step) {
        (None, _) => 0,
        (Some(i), Step::Down) => i.saturating_add(1).min(last),
        (Some(i), Step::Up) => i.saturating_sub(1),
    };
    rows.get(to).map(|r| r.transaction.id.clone())
}

/// A row the view should hold still across a reset.
#[derive(Clone, Debug, PartialEq)]
pub struct ScrollAnchor {
    /// Transaction id of the row.
    pub id: String,
    /// The row's top edge relative to the scroll container's top, in CSS pixels.
    pub offset_px: f64,
}

/// The first candidate whose transaction is still among `rows`.
#[must_use = "returns the anchor to restore; no scrolling is done"]
pub fn resolve_anchor<'a>(
    candidates: &'a [ScrollAnchor],
    rows: &[RegisterRow],
) -> Option<&'a ScrollAnchor> {
    candidates
        .iter()
        .find(|c| rows.iter().any(|r| r.transaction.id == c.id))
}

/// What the balance column shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BalanceMode {
    /// The scope's real balance after each row.
    #[default]
    Real,
    /// The running sum of the matching rows, oldest match first.
    FilteredSum,
    /// No balance.
    Hidden,
}

impl BalanceMode {
    /// The next mode in the toggle's cycle.
    #[must_use = "returns the next mode; `self` is unchanged"]
    pub fn cycle(self) -> Self {
        match self {
            Self::Real => Self::FilteredSum,
            Self::FilteredSum => Self::Hidden,
            Self::Hidden => Self::Real,
        }
    }

    /// Storage value.
    #[must_use = "returns the storage value without writing it"]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Real => "real",
            Self::FilteredSum => "sum",
            Self::Hidden => "off",
        }
    }

    /// Parses a storage value; anything unknown is [`Self::Real`].
    #[must_use = "returns the parsed mode, defaulting to `Real`"]
    pub fn parse(s: &str) -> Self {
        match s {
            "sum" => Self::FilteredSum,
            "off" => Self::Hidden,
            _ => Self::Real,
        }
    }

    /// Toggle label. The sum reads `filtered sum` only when a non-date filter
    /// is active; without one it differs from the real balance only by
    /// starting at zero.
    #[must_use = "returns the toggle label for this mode"]
    pub fn label(self, filter_active: bool) -> &'static str {
        match (self, filter_active) {
            (Self::Real, _) => "balance: real",
            (Self::FilteredSum, true) => "balance: filtered sum",
            (Self::FilteredSum, false) => "balance: sum",
            (Self::Hidden, _) => "balance: off",
        }
    }
}

/// The row's value for `mode`; `None` in [`BalanceMode::Hidden`] or for a
/// mixed-commodity row.
#[must_use = "returns the row's balance under `mode`, if it has one"]
pub fn balance_value(row: &RegisterRow, mode: BalanceMode) -> Option<&Amount> {
    match mode {
        BalanceMode::Real => row.balance_after.as_ref(),
        BalanceMode::FilteredSum => row.filtered_sum_after.as_ref(),
        BalanceMode::Hidden => None,
    }
}

/// Per-commodity bar axis over the loaded rows: `(min(0, lowest), max(0, highest))`.
#[must_use = "returns the per-commodity bar axes over `rows`"]
pub fn axes_for(rows: &[RegisterRow], mode: BalanceMode) -> HashMap<String, (Decimal, Decimal)> {
    let mut axes: HashMap<String, (Decimal, Decimal)> = HashMap::new();
    for amount in rows.iter().filter_map(|r| balance_value(r, mode)) {
        let bounds = axes
            .entry(amount.currency_code.clone())
            .or_insert((Decimal::ZERO, Decimal::ZERO));
        bounds.0 = bounds.0.min(amount.value);
        bounds.1 = bounds.1.max(amount.value);
    }
    axes
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use core::cell::Cell;

    use bc_api::Amount;
    use bc_api::Reconciliation;
    use bc_api::Transaction;
    use jiff::civil::Date;
    use pretty_assertions::assert_eq;
    use pretty_assertions::assert_ne;
    use rstest::rstest;
    use rust_decimal::Decimal;

    use super::*;

    fn row(id: &str, real: Option<(i64, &str)>, sum: Option<(i64, &str)>) -> RegisterRow {
        let tx = Transaction::new(
            id,
            Date::constant(2026, 6, 1),
            "",
            vec![],
            Reconciliation::Reconciled,
            vec![],
            vec![],
            vec![],
            true,
        );
        let amt = |v: Option<(i64, &str)>| v.map(|(n, c)| Amount::new(Decimal::new(n, 2), c));
        RegisterRow::new(tx, vec![], vec![], None, amt(real), amt(sum))
    }

    fn closed() -> Vec<SaveWarning> {
        vec![SaveWarning {
            account_id: Some("acct-food".to_owned()),
            message: "account is closed".to_owned(),
        }]
    }

    #[test]
    fn link_outcome_expands_a_loaded_row_without_taking_its_warnings() {
        let rows = [row("tx-1", None, None), row("tx-2", None, None)];
        let taken = Cell::new(false);
        let outcome = link_outcome(&rows, "tx-2", || {
            taken.set(true);
            closed()
        });
        assert_eq!(outcome, LinkOutcome::Expand);
        assert!(!taken.get(), "a found row's detail takes its warnings");
    }

    #[test]
    fn link_outcome_is_silent_for_a_missing_row_with_nothing_pending() {
        let rows = [row("tx-1", None, None)];
        assert_eq!(
            link_outcome(&rows, "missing", Vec::new),
            LinkOutcome::Silent
        );
    }

    #[test]
    fn link_outcome_rewarns_for_a_missing_row_with_pending_warnings() {
        let rows = [row("tx-1", None, None)];
        assert_eq!(
            link_outcome(&rows, "tx-9", closed),
            LinkOutcome::Rewarn(closed())
        );
    }

    #[test]
    fn a_predicted_row_past_the_first_page_rewarns() {
        // A back-dated inline save passes the save-time prediction, but a
        // full first page of newer rows leaves it out of the settled rows.
        assert!(created_row_shows(
            &["acct-cash".to_owned()],
            &["acct-cash".to_owned()],
            true,
            false,
        ));
        let ids: Vec<String> = (0..PAGE_SIZE).map(|i| format!("tx-{i}")).collect();
        let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
        let mut r = LoadedRegister::default();
        let (generation, _) = r.begin_reset();
        assert!(r.apply_reset(generation, page(&refs, PAGE_SIZE + 1, true)));
        assert!(!r.loading);
        assert_eq!(
            link_outcome(&r.rows, "tx-back-dated", closed),
            LinkOutcome::Rewarn(closed())
        );
    }

    fn page(ids: &[&str], total: u32, more: bool) -> RegisterPage {
        let rows = ids
            .iter()
            .map(|id| row(id, Some((100, "AUD")), None))
            .collect();
        let cursor = more.then(|| {
            RegisterCursor::new(
                Date::constant(2026, 6, 1),
                (*ids.last().expect("ids")).to_owned(),
            )
        });
        RegisterPage::new(rows, total, cursor)
    }

    #[test]
    #[expect(
        clippy::shadow_unrelated,
        reason = "second limit is an unrelated later reset; reusing the name keeps the test readable"
    )]
    fn reset_keeps_loaded_count_as_limit() {
        let mut r = LoadedRegister::default();
        let (g0, limit) = r.begin_reset();
        assert_eq!(limit, PAGE_SIZE);
        assert!(r.apply_reset(g0, page(&["a", "b"], 5, true)));
        let (g1, _) = r.begin_extend(LoadTrigger::Scroll).expect("more");
        assert!(r.apply_extend(g1, page(&["c", "d"], 5, true)));
        assert_eq!(r.rows.len(), 4);
        // An edit refreshes what is on screen: the limit covers the loaded rows.
        let (_, limit) = r.begin_reset();
        assert_eq!(limit, PAGE_SIZE.max(4));
    }

    #[test]
    #[expect(
        clippy::shadow_unrelated,
        reason = "second limit is an unrelated later reset; reusing the name keeps the test readable"
    )]
    fn reset_limit_grows_past_page_size() {
        let mut r = LoadedRegister::default();
        let ids: Vec<String> = (0_u32..150_u32).map(|i| format!("r{i}")).collect();
        let rows: Vec<RegisterRow> = ids
            .iter()
            .map(|id| row(id, Some((100, "AUD")), None))
            .collect();
        let loaded = rows.len();

        let (g0, limit) = r.begin_reset();
        assert_eq!(limit, PAGE_SIZE, "nothing loaded yet");
        assert!(r.apply_reset(
            g0,
            RegisterPage::new(rows, u32::try_from(loaded).expect("fits u32"), None)
        ));

        // More than a page is on screen: the limit must cover it, past PAGE_SIZE.
        let (_, limit) = r.begin_reset();
        assert_eq!(limit, u32::try_from(loaded).expect("fits u32"));
        assert!(limit > PAGE_SIZE);
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test with known length")]
    fn apply_extend_stale_generation_is_dropped() {
        let mut r = LoadedRegister::default();
        let (g0, _) = r.begin_reset();
        assert!(r.apply_reset(g0, page(&["a"], 5, true)));
        let (g_extend, _cursor) = r.begin_extend(LoadTrigger::Scroll).expect("more");

        // A reset starts (e.g. the filter changes) before the extend's
        // response arrives, bumping the generation past the extend's.
        let (g1, _) = r.begin_reset();
        assert_ne!(g_extend, g1);

        assert!(!r.apply_extend(g_extend, page(&["b"], 5, true)));

        // The stale extend changed nothing beyond what the second
        // begin_reset already did.
        assert_eq!(r.generation, g1);
        assert!(r.loading);
        assert_eq!(r.rows.len(), 1);
        assert_eq!(r.rows[0].transaction.id, "a");
        assert_eq!(r.total, 5);
        assert!(r.next_cursor.is_some());
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test with known length")]
    fn stale_generation_is_dropped() {
        let mut r = LoadedRegister::default();
        let (g0, _) = r.begin_reset();
        let (g1, _) = r.begin_reset();
        assert!(!r.apply_reset(g0, page(&["old"], 1, false)));
        assert!(r.apply_reset(g1, page(&["new"], 1, false)));
        assert_eq!(r.rows[0].transaction.id, "new");
        assert!(r.fully_loaded());
        assert_eq!(r.begin_extend(LoadTrigger::Scroll), None);
    }

    #[test]
    fn extend_is_blocked_while_loading() {
        let mut r = LoadedRegister::default();
        let (g0, _) = r.begin_reset();
        r.apply_reset(g0, page(&["a"], 3, true));
        let (g1, _) = r.begin_extend(LoadTrigger::Scroll).expect("first extend");
        assert_eq!(r.begin_extend(LoadTrigger::Scroll), None, "in flight");
        // A successful response (rather than a failure) clears `loading`
        // without setting `failed`, so another extend is allowed again.
        assert!(r.apply_extend(g1, page(&["b"], 3, false)));
        assert_eq!(r.begin_extend(LoadTrigger::Scroll), None, "fully loaded");
    }

    #[test]
    fn fail_blocks_further_extends() {
        let mut r = LoadedRegister::default();
        let (g0, _) = r.begin_reset();
        r.apply_reset(g0, page(&["a"], 3, true));
        let (g1, _) = r.begin_extend(LoadTrigger::Scroll).expect("first extend");
        r.fail(g1);
        assert!(r.failed);
        // A persistent backend error must not be retried by the scroll
        // handler that keeps calling begin_extend.
        assert_eq!(r.begin_extend(LoadTrigger::Scroll), None);
        assert_eq!(r.begin_extend(LoadTrigger::Scroll), None);
    }

    #[test]
    fn explicit_extend_retries_after_failure() {
        let mut r = LoadedRegister::default();
        let (g0, _) = r.begin_reset();
        r.apply_reset(g0, page(&["a"], 3, true));
        let (g1, _) = r.begin_extend(LoadTrigger::Scroll).expect("first extend");
        r.fail(g1);

        let (g2, _) = r.begin_extend(LoadTrigger::Explicit).expect("retry");
        assert_eq!(g2, g1, "a retry is not a reset");
        assert!(!r.failed);
        assert!(r.loading);
    }

    #[test]
    fn reset_clears_a_previous_failure() {
        let mut r = LoadedRegister::default();
        let (g0, _) = r.begin_reset();
        r.apply_reset(g0, page(&["a"], 3, true));
        let (g1, _) = r.begin_extend(LoadTrigger::Scroll).expect("first extend");
        r.fail(g1);
        assert!(r.failed);

        r.begin_reset();
        assert!(!r.failed);
    }

    #[test]
    fn clear_drops_a_response_in_flight_before_it() {
        let mut r = LoadedRegister::default();
        let (g0, _) = r.begin_reset();

        // Deselecting the account (e.g. navigating to an id-less route)
        // clears the register while g0's request is still in flight.
        r.clear();
        assert!(r.generation > g0);

        // g0's late response must not repopulate the cleared register.
        assert!(!r.apply_reset(g0, page(&["a"], 5, true)));
        assert_eq!(r.rows, []);
        assert_eq!(r.total, 0);
        assert!(r.next_cursor.is_none());
        assert!(!r.loading);
    }

    #[rstest]
    #[case(BalanceMode::Real, BalanceMode::FilteredSum)]
    #[case(BalanceMode::FilteredSum, BalanceMode::Hidden)]
    #[case(BalanceMode::Hidden, BalanceMode::Real)]
    fn mode_cycles(#[case] from: BalanceMode, #[case] to: BalanceMode) {
        assert_eq!(from.cycle(), to);
        assert_eq!(BalanceMode::parse(to.as_str()), to);
    }

    #[test]
    fn mode_key_is_the_storage_key() {
        assert_eq!(BALANCE_MODE_KEY, "accounts.balance_mode");
    }

    #[test]
    fn mode_label_names_the_filter() {
        assert_eq!(
            BalanceMode::FilteredSum.label(true),
            "balance: filtered sum"
        );
        assert_eq!(BalanceMode::FilteredSum.label(false), "balance: sum");
        assert_eq!(BalanceMode::parse("garbage"), BalanceMode::Real);
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test with known length")]
    fn axes_per_commodity_include_zero() {
        let rows = vec![
            row("a", Some((-12_000, "AUD")), Some((500, "AUD"))),
            row("b", Some((8_000, "AUD")), Some((900, "AUD"))),
            row("c", Some((1_000, "XYZ")), None),
            row("d", None, None),
        ];
        let real = axes_for(&rows, BalanceMode::Real);
        assert_eq!(
            real["AUD"],
            (Decimal::new(-12_000, 2), Decimal::new(8_000, 2))
        );
        assert_eq!(real["XYZ"], (Decimal::ZERO, Decimal::new(1_000, 2)));
        let sum = axes_for(&rows, BalanceMode::FilteredSum);
        assert_eq!(sum["AUD"], (Decimal::ZERO, Decimal::new(900, 2)));
        assert!(!sum.contains_key("XYZ"));
        assert!(axes_for(&rows, BalanceMode::Hidden).is_empty());
        assert_eq!(balance_value(&rows[3], BalanceMode::Real), None);
    }

    #[rstest]
    #[case::present(Some("b"), Some("b"))]
    #[case::absent(Some("z"), None)]
    #[case::none(None, None)]
    fn retain_present_keeps_only_loaded_ids(
        #[case] id: Option<&str>,
        #[case] expected: Option<&str>,
    ) {
        let rows = page(&["a", "b"], 2, false).rows;
        assert_eq!(
            retain_present(id.map(str::to_owned), &rows).as_deref(),
            expected
        );
    }

    #[rstest]
    #[case::down_from_none(None, Step::Down, Some("a"))]
    #[case::up_from_none(None, Step::Up, Some("a"))]
    #[case::down(Some("a"), Step::Down, Some("b"))]
    #[case::up(Some("b"), Step::Up, Some("a"))]
    #[case::down_at_last(Some("c"), Step::Down, Some("c"))]
    #[case::up_at_first(Some("a"), Step::Up, Some("a"))]
    #[case::unloaded(Some("z"), Step::Down, Some("a"))]
    fn next_selection_clamps_at_both_ends(
        #[case] current: Option<&str>,
        #[case] step: Step,
        #[case] expected: Option<&str>,
    ) {
        let rows = page(&["a", "b", "c"], 3, false).rows;
        assert_eq!(next_selection(&rows, current, step).as_deref(), expected);
    }

    #[test]
    fn next_selection_is_none_without_rows() {
        assert_eq!(next_selection(&[], Some("a"), Step::Down), None);
    }

    fn anchor(id: &str, offset_px: f64) -> ScrollAnchor {
        ScrollAnchor {
            id: id.to_owned(),
            offset_px,
        }
    }

    #[test]
    fn resolve_anchor_prefers_the_first_surviving_candidate() {
        // The edited row moved to the end (a new date re-sorted it); it still wins.
        let rows = page(&["b", "c", "a"], 3, false).rows;
        let candidates = [anchor("a", 40.0), anchor("b", 0.0)];
        assert_eq!(resolve_anchor(&candidates, &rows), Some(&candidates[0]));
    }

    #[test]
    fn resolve_anchor_falls_back_when_the_first_is_gone() {
        // The edited row left the filter; the first-visible row holds the view.
        let rows = page(&["b", "c"], 2, false).rows;
        let candidates = [anchor("a", 40.0), anchor("b", 0.0)];
        assert_eq!(resolve_anchor(&candidates, &rows), Some(&candidates[1]));
    }

    #[test]
    fn resolve_anchor_is_none_when_every_candidate_is_gone() {
        let rows = page(&["x"], 1, false).rows;
        assert_eq!(resolve_anchor(&[anchor("a", 0.0)], &rows), None);
        assert_eq!(resolve_anchor(&[], &rows), None);
    }

    #[rstest]
    #[case::leg_in_register(&["acct-cash", "acct-food"], true, false, true)]
    #[case::seeded_leg_moved_away(&["acct-bank", "acct-food"], true, false, false)]
    #[case::outside_window(&["acct-cash", "acct-food"], false, false, false)]
    #[case::query_active(&["acct-cash", "acct-food"], true, true, false)]
    fn created_row_shows_needs_leg_window_and_no_query(
        #[case] leg_ids: &[&str],
        #[case] in_window: bool,
        #[case] filtered: bool,
        #[case] expected: bool,
    ) {
        let legs: Vec<String> = leg_ids.iter().map(|&l| l.to_owned()).collect();
        let register = vec!["acct-cash".to_owned()];
        assert_eq!(
            created_row_shows(&legs, &register, in_window, filtered),
            expected
        );
    }
}
