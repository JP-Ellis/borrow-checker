//! Budget types shared between the native backend and the WASM frontend.

use rust_decimal::Decimal;
use serde::Deserialize;
use serde::Serialize;
use ts_rs::TS;

use crate::AccountRef;
use crate::TagInfo;
use crate::Transaction;
use crate::accounts::double_option;
use crate::money::Amount;

/// Rollover policy — what happens to unspent funds at period end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
#[serde(rename_all = "snake_case")]
pub enum RolloverPolicy {
    /// Unspent funds roll into the next period's balance.
    CarryForward,
    /// Budget resets to zero at the start of each period.
    ResetToZero,
    /// Unspent funds carry forward but are capped at the allocation target.
    CapAtTarget,
}

impl core::fmt::Display for RolloverPolicy {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::CarryForward => write!(f, "Carry forward"),
            Self::ResetToZero => write!(f, "Reset to zero"),
            Self::CapAtTarget => write!(f, "Cap at target"),
        }
    }
}

/// What a budget's target is for, which decides whether overshooting is good.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[non_exhaustive]
#[serde(rename_all = "snake_case")]
pub enum BudgetIntent {
    /// Stay within the target.
    Limit,
    /// Reach at least the target.
    Goal,
    /// Land near the target.
    Estimate,
}

impl core::fmt::Display for BudgetIntent {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Limit => write!(f, "limit"),
            Self::Goal => write!(f, "goal"),
            Self::Estimate => write!(f, "estimate"),
        }
    }
}

// MARK: models conversions

#[cfg(feature = "models")]
impl From<bc_models::BudgetIntent> for BudgetIntent {
    #[inline]
    #[expect(
        clippy::match_same_arms,
        reason = "both bc_models::BudgetIntent and bc_api::BudgetIntent are #[non_exhaustive]; \
                  the wildcard fallback to Limit is intentional for future unknown variants"
    )]
    fn from(value: bc_models::BudgetIntent) -> Self {
        match value {
            bc_models::BudgetIntent::Limit => Self::Limit,
            bc_models::BudgetIntent::Goal => Self::Goal,
            bc_models::BudgetIntent::Estimate => Self::Estimate,
            _ => Self::Limit,
        }
    }
}

#[cfg(feature = "models")]
impl From<BudgetIntent> for bc_models::BudgetIntent {
    #[inline]
    fn from(value: BudgetIntent) -> Self {
        match value {
            BudgetIntent::Limit => Self::Limit,
            BudgetIntent::Goal => Self::Goal,
            BudgetIntent::Estimate => Self::Estimate,
        }
    }
}

#[cfg(feature = "models")]
impl From<bc_models::Verdict> for Verdict {
    #[inline]
    #[expect(
        clippy::match_same_arms,
        reason = "bc_models::Verdict is #[non_exhaustive]; the wildcard fallback to Bad \
                  surfaces a future unknown variant as the worst case"
    )]
    fn from(value: bc_models::Verdict) -> Self {
        match value {
            bc_models::Verdict::Good => Self::Good,
            bc_models::Verdict::Warn => Self::Warn,
            bc_models::Verdict::Bad => Self::Bad,
            _ => Self::Bad,
        }
    }
}

#[cfg(feature = "models")]
impl From<bc_models::RolloverPolicy> for RolloverPolicy {
    #[inline]
    #[expect(
        clippy::match_same_arms,
        reason = "both bc_models::RolloverPolicy and bc_api::RolloverPolicy are #[non_exhaustive]; \
                  the wildcard fallback to ResetToZero is intentional for future unknown variants"
    )]
    fn from(value: bc_models::RolloverPolicy) -> Self {
        match value {
            bc_models::RolloverPolicy::CarryForward => Self::CarryForward,
            bc_models::RolloverPolicy::ResetToZero => Self::ResetToZero,
            bc_models::RolloverPolicy::CapAtTarget => Self::CapAtTarget,
            _ => Self::ResetToZero,
        }
    }
}

#[cfg(feature = "models")]
impl From<RolloverPolicy> for bc_models::RolloverPolicy {
    #[inline]
    fn from(value: RolloverPolicy) -> Self {
        match value {
            RolloverPolicy::CarryForward => Self::CarryForward,
            RolloverPolicy::ResetToZero => Self::ResetToZero,
            RolloverPolicy::CapAtTarget => Self::CapAtTarget,
        }
    }
}

/// The intersection of a revision's reign with a display window.
///
/// `start`/`end` are the inclusive/exclusive bounds of the slice of the window
/// this revision governs. `covers_full_window` is `true` only when that slice is
/// the entire window (the revision alone governs it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct WindowOverlap {
    /// First day this revision is active within the window (inclusive).
    #[ts(as = "crate::typescript::IsoDate")]
    pub start: jiff::civil::Date,
    /// Exclusive end of the active range within the window.
    #[ts(as = "crate::typescript::IsoDate")]
    pub end: jiff::civil::Date,
    /// `true` when the active range spans the entire display window.
    pub covers_full_window: bool,
}

impl WindowOverlap {
    /// Creates a new [`WindowOverlap`].
    #[must_use = "constructs a `WindowOverlap` from the given dates and flag"]
    #[inline]
    pub fn new(start: jiff::civil::Date, end: jiff::civil::Date, covers_full_window: bool) -> Self {
        Self {
            start,
            end,
            covers_full_window,
        }
    }
}

/// One revision in a budget's timeline, as seen against a display window.
///
/// A revision governs `[effective_from, reign_end)` (open-ended for the latest
/// revision). `window_overlap` is `Some` when that reign intersects the display
/// window — `covers_full_window` distinguishes a revision governing the whole
/// window from one governing only a sub-range; `None` means it is inactive in
/// the current window.
#[derive(bon::Builder, Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[builder(on(String, into))]
#[non_exhaustive]
pub struct BudgetRevisionView {
    /// Revision identifier (`BudgetRevisionId`).
    pub id: String,
    /// Exact stored date this revision takes effect.
    #[ts(as = "crate::typescript::IsoDate")]
    pub effective_from: jiff::civil::Date,
    /// The next revision's `effective_from`, or `None` for the latest revision.
    #[ts(as = "Option<crate::typescript::IsoDate>")]
    pub reign_end: Option<jiff::civil::Date>,
    /// Display label; `None` falls back to the account name.
    pub name: Option<String>,
    /// Per-period target, or `None` for tracking-only.
    pub target: Option<Amount>,
    /// Source expression the target was evaluated from, or `None` for a
    /// literal target.
    pub target_expr: Option<String>,
    /// What the target is for.
    pub intent: BudgetIntent,
    /// `true` when the target's sign differs from an adjacent revision's.
    #[builder(default)]
    pub sign_flip: bool,
    /// Recurrence period.
    pub period: crate::Period,
    /// Compact period label, e.g. `"weekly"`.
    pub period_label: String,
    /// Rollover policy.
    pub rollover: RolloverPolicy,
    /// Tag filter, or `None` if unfiltered.
    pub tag_filter: Option<TagInfo>,
    /// Overlap of this revision's reign with the display window; `None` in a
    /// reply without one.
    pub window_overlap: Option<WindowOverlap>,
}

/// A budget with one of its revisions.
#[derive(bon::Builder, Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[builder(on(String, into))]
#[non_exhaustive]
pub struct BudgetInfo {
    /// Budget ID.
    pub id: String,
    /// The account the budget covers, named by its full path.
    pub account: AccountRef,
    /// The revision governing the date asked about, or `None` when that date
    /// precedes every revision. A command that writes a revision returns the
    /// one it wrote.
    pub governing: Option<BudgetRevisionView>,
}

/// One budget's figures over its own period, from the `budget_status` command.
///
/// Figures are in `commodity`, except as `mixed` rows note.
#[derive(bon::Builder, Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct BudgetStatusRow {
    /// The budget, with the revision governing the window.
    pub budget: BudgetInfo,
    /// First day of the budget's period. Equals `window_end` when no revision
    /// governs the date asked about.
    #[ts(as = "crate::typescript::IsoDate")]
    pub window_start: jiff::civil::Date,
    /// Exclusive end of the budget's period.
    #[ts(as = "crate::typescript::IsoDate")]
    pub window_end: jiff::civil::Date,
    /// Commodity of the figures. `None` when it cannot be determined, or when
    /// `mixed`.
    pub commodity: Option<String>,
    /// Target for the window. Zero when `mixed`.
    #[ts(as = "crate::typescript::DecimalString")]
    pub allocated: Decimal,
    /// Total of the matched postings. Zero when `mixed`.
    #[ts(as = "crate::typescript::DecimalString")]
    pub actuals: Decimal,
    /// Balance carried into the window's first period, in that period's
    /// commodity. It stays set when `mixed`.
    #[ts(as = "crate::typescript::DecimalString")]
    pub rollover: Decimal,
    /// `allocated + rollover - actuals`. Zero when `mixed`.
    #[ts(as = "crate::typescript::DecimalString")]
    pub available: Decimal,
    /// The window's periods target two or more commodities, so the zero
    /// figures are placeholders.
    pub mixed: bool,
    /// Amounts no figure counts because they could not be valued in
    /// `commodity`, one per commodity.
    pub unvalued: Vec<Amount>,
}

/// A budget target as typed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct BudgetTargetText {
    /// A decimal number, or an expression such as `(30.00 / 4)`.
    pub text: String,
    /// The target's commodity code.
    pub currency_code: String,
}

impl BudgetTargetText {
    /// Creates a new [`BudgetTargetText`].
    ///
    /// # Arguments
    ///
    /// * `text` - A decimal number or an expression.
    /// * `currency_code` - The target's commodity code.
    #[must_use = "constructs a `BudgetTargetText` without evaluating it"]
    #[inline]
    pub fn new(text: impl Into<String>, currency_code: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            currency_code: currency_code.into(),
        }
    }
}

/// A set of changes to one budget revision; an absent field is left unchanged.
///
/// A field that can be cleared, a double option in Rust, is `null` on the wire
/// to clear it.
#[derive(bon::Builder, Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct BudgetPatch {
    /// New display name; `null` clears it.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "double_option"
    )]
    #[ts(optional)]
    pub name: Option<Option<String>>,
    /// New target; `null` makes the budget tracking-only.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "double_option"
    )]
    #[ts(optional)]
    pub target: Option<Option<BudgetTargetText>>,
    /// New rollover policy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub rollover: Option<RolloverPolicy>,
    /// New intent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub intent: Option<BudgetIntent>,
}

/// What a budget tree row stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum RowKind {
    /// A budget, merged with its account's row when it is that row's only
    /// budget and unfiltered.
    Budget,
    /// An account without a budget of its own, aggregating the rows beneath.
    Account,
    /// The postings an envelope matches and none of its sub-budgets do.
    Unallocated,
    /// The postings under an account that no budget matches.
    Unbudgeted,
}

/// A row's traffic light. Ordered so that `max` is the worst.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Verdict {
    /// On track.
    Good,
    /// Close to the edge of the band.
    Warn,
    /// Outside the band.
    Bad,
}

// MARK: Figure

/// Why a list of amounts is not a [`Figure`].
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum FigureError {
    /// The list is empty.
    #[error("a figure holds at least one amount")]
    Empty,
    /// Two amounts are out of currency-code order or share a code.
    #[error("figure amounts must be in strictly ascending currency-code order")]
    Unordered,
}

/// A row's total: one amount, or the totals of several commodities.
///
/// Serializes as a list of amounts. A figure holds at least one amount,
/// ordered by currency code with no code twice; deserializing a list that
/// breaks this fails. Any amount may be zero: an account row keeps a zero
/// total for each currency beneath it, so a row spanning currencies always
/// lists two or more.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(try_from = "Vec<Amount>", into = "Vec<Amount>")]
#[ts(type = "Array<Amount>")]
pub struct Figure(Vec<Amount>);

impl Figure {
    /// Totals `amounts` per currency.
    ///
    /// One currency gives its total, zero included. Several drop their zero
    /// totals: a lone survivor stands as one amount, and no survivor gives
    /// `None`, as does an empty `amounts`.
    #[must_use = "returns the per-currency totals as a `Figure`, if any remain"]
    #[inline]
    pub fn totals(amounts: impl IntoIterator<Item = Amount>) -> Option<Self> {
        let mut by_code: std::collections::BTreeMap<String, Decimal> =
            std::collections::BTreeMap::new();
        for a in amounts {
            let total = by_code.entry(a.currency_code).or_default();
            *total = total.saturating_add(a.value);
        }
        let several = by_code.len() > 1;
        let kept: Vec<Amount> = by_code
            .into_iter()
            .filter(|(_, total)| !several || !total.is_zero())
            .map(|(code, total)| Amount::new(total, code))
            .collect();
        (!kept.is_empty()).then_some(Self(kept))
    }

    /// The lone amount, or `None` when the figure spans currencies.
    #[must_use = "returns the amount only when the figure holds exactly one"]
    #[inline]
    pub fn single(&self) -> Option<&Amount> {
        match self.0.as_slice() {
            [one] => Some(one),
            _ => None,
        }
    }

    /// Every amount, ordered by currency code.
    #[must_use = "returns the figure's amounts ordered by currency code"]
    #[inline]
    pub fn amounts(&self) -> &[Amount] {
        &self.0
    }
}

impl From<Amount> for Figure {
    #[inline]
    fn from(amount: Amount) -> Self {
        Self(vec![amount])
    }
}

impl From<Figure> for Vec<Amount> {
    #[inline]
    fn from(figure: Figure) -> Self {
        figure.0
    }
}

impl TryFrom<Vec<Amount>> for Figure {
    type Error = FigureError;

    #[inline]
    fn try_from(amounts: Vec<Amount>) -> Result<Self, Self::Error> {
        if amounts.is_empty() {
            return Err(FigureError::Empty);
        }
        if amounts
            .windows(2)
            .any(|pair| matches!(pair, [a, b] if a.currency_code >= b.currency_code))
        {
            return Err(FigureError::Unordered);
        }
        Ok(Self(amounts))
    }
}

// MARK: BudgetTreeNode

/// One row in the budget tree returned by `get_budget_overview`.
///
/// Rows nest by account, then by budget; a row's children sum to its
/// `actual` unless a posting beneath counts in two of them
/// (`double_counted`).
#[derive(bon::Builder, Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[builder(on(String, into))]
#[non_exhaustive]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent row flags, each shown as its own pill"
)]
pub struct BudgetTreeNode {
    /// Budget id, or a synthetic id for account and leftover rows
    /// (`acct:{account_id}`, `unalloc:{budget_id}`, `unbud:{account_id}`).
    pub id: String,
    /// What the row stands for.
    pub kind: RowKind,
    /// Anchoring account.
    pub account_id: String,
    /// Budget name, account leaf name, tag path, or leftover label.
    pub label: String,
    /// Tag of a filtered budget.
    pub tag_filter: Option<TagInfo>,
    /// Row total; children sum to it per currency. A budget or unallocated
    /// row holds one amount. An unbudgeted row holds its non-zero totals per
    /// currency. An account row holds one total per currency its children
    /// carry, zeros included, so it lists two or more exactly when its
    /// children span currencies. `None` when no commodity is known, every
    /// unbudgeted total is zero, or a mixed window cleared the row.
    #[builder(into)]
    pub actual: Option<Figure>,
    /// Window-effective target. `None` for unbudgeted and tracking-only rows,
    /// and for account rows whose budgets disagree.
    pub target: Option<Amount>,
    /// The governing revision's target expression, if any.
    pub target_expr: Option<String>,
    /// The budget's intent. `None` for account and unbudgeted rows.
    pub intent: Option<BudgetIntent>,
    /// The intent a new revision on this row's account starts with.
    pub default_intent: BudgetIntent,
    /// Bar segment: spend claimed by sub-budgets, or by the budget itself.
    /// Every segment is zero when the actuals beneath span currencies.
    #[builder(default)]
    #[ts(as = "crate::typescript::DecimalString")]
    pub claimed: Decimal,
    /// Bar segment: envelope-owned spend under this row.
    #[builder(default)]
    #[ts(as = "crate::typescript::DecimalString")]
    pub unallocated: Decimal,
    /// Bar segment: unbudgeted spend under this row.
    #[builder(default)]
    #[ts(as = "crate::typescript::DecimalString")]
    pub unbudgeted: Decimal,
    /// Traffic light against the paced target; `None` is neutral.
    pub verdict: Option<Verdict>,
    /// `actual ÷ paced reference`, as the verdict uses it; `None` without a
    /// usable reference.
    #[ts(as = "Option<crate::typescript::DecimalString>")]
    pub ratio: Option<Decimal>,
    /// Worst verdict among every row beneath this one.
    pub worst_descendant: Option<Verdict>,
    /// The aggregate rule did not apply: the budgets beneath differ in
    /// intent, target sign or commodity, the actuals span commodities, or
    /// the window's periods of a budget at or beneath the row target two or
    /// more commodities. In the last case the row has no actual, target,
    /// verdict, ratio or bar segments.
    #[builder(default)]
    pub mixed: bool,
    /// A posting beneath counts in two of this row's children.
    #[builder(default)]
    pub double_counted: bool,
    /// The envelope's sub-budget targets exceed its own.
    #[builder(default)]
    pub over_allocated: bool,
    /// A revision of this budget flips sign against a neighbour.
    #[builder(default)]
    pub sign_flip: bool,
    /// Native period label, e.g. `"monthly"`.
    pub native_period_label: String,
    /// `true` when the budget's native period differs from the display window.
    #[builder(default)]
    pub has_mixed_period: bool,
    /// Rollover policy. `None` for rows without a governing revision.
    pub rollover: Option<RolloverPolicy>,
    /// Rows nested under this one.
    #[builder(default)]
    pub children: Vec<BudgetTreeNode>,
    /// Spend that could not be valued in the row's commodity, per
    /// commodity, across the display window and the carry chain behind its
    /// rollover. Empty when every posting counted.
    #[builder(default)]
    pub unvalued: Vec<Amount>,
}

/// Header figures for the budget page.
#[derive(bon::Builder, Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct BudgetSummary {
    /// Budget and unallocated rows with a red verdict.
    #[builder(default)]
    pub red: u32,
    /// Budget and unallocated rows with a warn verdict.
    #[builder(default)]
    pub warn: u32,
    /// Budget and unallocated rows with a green verdict.
    #[builder(default)]
    pub green: u32,
    /// Unbudgeted total per type root and currency with a non-zero total, as
    /// the root's name and the total. Ordered by name, then currency code, so
    /// one root's entries sit together.
    #[builder(default)]
    pub unbudgeted: Vec<(String, Amount)>,
    /// `true` when any row has unvalued spend. A flag rather than a sum:
    /// rows can target different commodities, so the amounts live on each
    /// row's `unvalued`.
    #[builder(default)]
    pub has_unvalued: bool,
}

/// The complete budget page data for one display window.
#[derive(bon::Builder, Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct BudgetOverview {
    /// Header figures.
    pub summary: BudgetSummary,
    /// Type root rows.
    #[builder(default)]
    pub nodes: Vec<BudgetTreeNode>,
    /// Fraction of the window elapsed by the end of today; `None` for a
    /// window that has not started.
    #[ts(as = "Option<crate::typescript::DecimalString>")]
    pub elapsed_fraction: Option<Decimal>,
}

/// One transaction behind a budget tree row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct BudgetRowTransaction {
    /// The transaction.
    pub transaction: Transaction,
    /// Label of the budget its posting landed in beneath the row, or `None`
    /// when the row owns the posting itself.
    pub bucket: Option<String>,
    /// `true` when a posting of this transaction counts in two budgets
    /// neither of whose rows nests the other.
    pub double_counted: bool,
    /// IDs of the postings the row counted.
    pub counted: Vec<String>,
    /// The counted postings' valued sum in the row's commodity, or `None` when
    /// none valued or they span commodities.
    pub contribution: Option<Amount>,
    /// Native amounts of counted postings that could not be valued.
    pub unvalued: Vec<Amount>,
}

impl BudgetRowTransaction {
    /// Creates a new [`BudgetRowTransaction`].
    #[must_use = "constructs a `BudgetRowTransaction` without storing it anywhere"]
    #[inline]
    pub fn new(
        transaction: Transaction,
        bucket: Option<String>,
        double_counted: bool,
        counted: Vec<String>,
        contribution: Option<Amount>,
        unvalued: Vec<Amount>,
    ) -> Self {
        Self {
            transaction,
            bucket,
            double_counted,
            counted,
            contribution,
            unvalued,
        }
    }
}

/// One native sub-period row shown when a mixed-period badge is expanded.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct NativePeriodRow {
    /// Human-readable label, e.g. `"w24 · 9–15 Jun"` or `"Oct 2026 (31 of 365 days)"`.
    pub label: String,
    /// Start of this native period (inclusive).
    #[ts(as = "crate::typescript::IsoDate")]
    pub period_start: jiff::civil::Date,
    /// End of this native period (exclusive).
    #[ts(as = "crate::typescript::IsoDate")]
    pub period_end: jiff::civil::Date,
    /// Effective target for the overlap of this native period with the display window.
    pub effective_target: Option<Amount>,
    /// Actual spend within this native period, in the period's own
    /// commodity; `None` when the period has no target and no commodity to
    /// value its spend against.
    pub spent: Option<Amount>,
    /// Spend that could not be valued in the budget commodity, per
    /// commodity, within this native period.
    pub unvalued: Vec<Amount>,
    /// Core's verdict for this sub-period, paced to today.
    pub verdict: Option<Verdict>,
    /// `actual ÷ paced reference`.
    #[ts(as = "Option<crate::typescript::DecimalString>")]
    pub ratio: Option<Decimal>,
}

impl NativePeriodRow {
    /// Creates a new [`NativePeriodRow`].
    #[must_use = "constructs a `NativePeriodRow` from the given figures; computes nothing"]
    #[inline]
    #[expect(clippy::too_many_arguments, reason = "a flat DTO constructor")]
    pub fn new(
        label: impl Into<String>,
        period_start: jiff::civil::Date,
        period_end: jiff::civil::Date,
        effective_target: Option<Amount>,
        spent: Option<Amount>,
        unvalued: Vec<Amount>,
        verdict: Option<Verdict>,
        ratio: Option<Decimal>,
    ) -> Self {
        Self {
            label: label.into(),
            period_start,
            period_end,
            effective_target,
            spent,
            unvalued,
            verdict,
            ratio,
        }
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal_macros::dec;

    use super::*;
    use crate::Amount;
    use crate::Period;

    #[test]
    fn rollover_policy_serialises_as_snake_case() {
        let carry = serde_json::to_string(&RolloverPolicy::CarryForward).expect("ser");
        assert_eq!(carry, r#""carry_forward""#);
        let reset = serde_json::to_string(&RolloverPolicy::ResetToZero).expect("ser");
        assert_eq!(reset, r#""reset_to_zero""#);
        let cap = serde_json::to_string(&RolloverPolicy::CapAtTarget).expect("ser");
        assert_eq!(cap, r#""cap_at_target""#);
    }

    #[test]
    fn budget_intent_serde_roundtrip() {
        let json = serde_json::to_string(&BudgetIntent::Estimate).expect("ser");
        assert_eq!(json, r#""estimate""#);
        let back: BudgetIntent = serde_json::from_str(&json).expect("de");
        assert_eq!(back, BudgetIntent::Estimate);
    }

    #[test]
    fn rollover_policy_roundtrips() {
        for variant in [
            RolloverPolicy::CarryForward,
            RolloverPolicy::ResetToZero,
            RolloverPolicy::CapAtTarget,
        ] {
            let json = serde_json::to_string(&variant).expect("ser");
            let back: RolloverPolicy = serde_json::from_str(&json).expect("de");
            assert_eq!(variant, back);
        }
    }

    #[rstest]
    #[case(RowKind::Budget, r#""budget""#)]
    #[case(RowKind::Account, r#""account""#)]
    #[case(RowKind::Unallocated, r#""unallocated""#)]
    #[case(RowKind::Unbudgeted, r#""unbudgeted""#)]
    fn row_kind_serde_roundtrip(#[case] kind: RowKind, #[case] expected: &str) {
        let json = serde_json::to_string(&kind).expect("ser");
        assert_eq!(json, expected);
        let back: RowKind = serde_json::from_str(&json).expect("de");
        assert_eq!(back, kind);
    }

    #[rstest]
    #[case(Verdict::Good, r#""good""#)]
    #[case(Verdict::Warn, r#""warn""#)]
    #[case(Verdict::Bad, r#""bad""#)]
    fn verdict_serde_roundtrip(#[case] verdict: Verdict, #[case] expected: &str) {
        let json = serde_json::to_string(&verdict).expect("ser");
        assert_eq!(json, expected);
        let back: Verdict = serde_json::from_str(&json).expect("de");
        assert_eq!(back, verdict);
    }

    #[test]
    fn verdict_orders_worst_last() {
        assert!(Verdict::Good < Verdict::Warn);
        assert!(Verdict::Warn < Verdict::Bad);
    }

    #[test]
    fn figure_serialises_as_a_list() {
        let figure = Figure::totals([
            Amount::new(dec!(123.00), "USD"),
            Amount::new(dec!(300.00), "AUD"),
        ])
        .expect("non-zero totals");
        let json = serde_json::to_string(&figure).expect("ser");
        assert_eq!(
            json,
            r#"[{"value":"300.00","currency_code":"AUD"},{"value":"123.00","currency_code":"USD"}]"#
        );
        let back: Figure = serde_json::from_str(&json).expect("de");
        assert_eq!(back, figure);
        assert_eq!(back.single(), None);
    }

    #[rstest]
    #[case::empty(vec![], FigureError::Empty)]
    #[case::unordered(
        vec![Amount::new(dec!(1), "USD"), Amount::new(dec!(1), "AUD")],
        FigureError::Unordered
    )]
    #[case::repeated(
        vec![Amount::new(dec!(1), "AUD"), Amount::new(dec!(2), "AUD")],
        FigureError::Unordered
    )]
    fn figure_rejects_a_broken_list(#[case] amounts: Vec<Amount>, #[case] error: FigureError) {
        assert_eq!(Figure::try_from(amounts), Err(error));
    }

    #[test]
    fn figure_admits_a_zero_among_several() {
        let amounts = vec![Amount::new(dec!(120), "AUD"), Amount::new(dec!(0), "USD")];
        assert_eq!(
            Figure::try_from(amounts.clone()).map(|f| f.amounts().to_vec()),
            Ok(amounts)
        );
    }

    #[rstest]
    #[case::lone_zero_stays(
        vec![Amount::new(dec!(0), "AUD")],
        Some(vec![Amount::new(dec!(0), "AUD")])
    )]
    #[case::zero_among_several_drops(
        vec![Amount::new(dec!(0), "AUD"), Amount::new(dec!(5), "USD")],
        Some(vec![Amount::new(dec!(5), "USD")])
    )]
    #[case::every_total_zero(
        vec![Amount::new(dec!(0), "AUD"), Amount::new(dec!(0), "USD")],
        None
    )]
    #[case::sums_per_currency(
        vec![
            Amount::new(dec!(2), "USD"),
            Amount::new(dec!(1), "AUD"),
            Amount::new(dec!(3), "USD"),
        ],
        Some(vec![Amount::new(dec!(1), "AUD"), Amount::new(dec!(5), "USD")])
    )]
    #[case::empty(vec![], None)]
    fn figure_totals(#[case] amounts: Vec<Amount>, #[case] expected: Option<Vec<Amount>>) {
        assert_eq!(
            Figure::totals(amounts).map(|f| f.amounts().to_vec()),
            expected
        );
    }

    /// An `Account` row with a `Budget` child and an `Unbudgeted` child.
    fn two_level_node() -> BudgetTreeNode {
        let budget = BudgetTreeNode::builder()
            .id("budget_1")
            .kind(RowKind::Budget)
            .account_id("acct-2")
            .label("Widgets")
            .actual(Amount::new(dec!(75.00), "AUD"))
            .target(Amount::new(dec!(100.00), "AUD"))
            .target_expr("(400.00 / 4)")
            .intent(BudgetIntent::Limit)
            .default_intent(BudgetIntent::Limit)
            .claimed(dec!(75.00))
            .verdict(Verdict::Good)
            .ratio(dec!(0.75))
            .native_period_label("monthly")
            .rollover(RolloverPolicy::CarryForward)
            .build();
        let unbudgeted = BudgetTreeNode::builder()
            .id("unbud:acct-1")
            .kind(RowKind::Unbudgeted)
            .account_id("acct-1")
            .label("↳ unbudgeted")
            .actual(Amount::new(dec!(20.00), "AUD"))
            .default_intent(BudgetIntent::Limit)
            .unbudgeted(dec!(20.00))
            .native_period_label("period")
            .build();
        BudgetTreeNode::builder()
            .id("acct:acct-1")
            .kind(RowKind::Account)
            .account_id("acct-1")
            .label("Expenses")
            .actual(Amount::new(dec!(95.00), "AUD"))
            .default_intent(BudgetIntent::Limit)
            .claimed(dec!(75.00))
            .unbudgeted(dec!(20.00))
            .worst_descendant(Verdict::Good)
            .native_period_label("period")
            .children(vec![budget, unbudgeted])
            .build()
    }

    #[test]
    fn budget_tree_node_serde_roundtrip() {
        let node = two_level_node();
        let json = serde_json::to_string(&node).expect("ser");
        let back: BudgetTreeNode = serde_json::from_str(&json).expect("de");
        assert_eq!(back, node);
        assert_eq!(
            back.children.first().and_then(|c| c.ratio),
            Some(dec!(0.75))
        );
        assert_eq!(
            back.children.get(1).map(|c| c.kind),
            Some(RowKind::Unbudgeted)
        );
    }

    #[test]
    fn budget_overview_serde_roundtrip() {
        let summary = BudgetSummary::builder()
            .red(1)
            .warn(2)
            .green(3)
            .unbudgeted(vec![(
                "Expenses".to_owned(),
                Amount::new(dec!(20.00), "AUD"),
            )])
            .has_unvalued(true)
            .build();
        let overview = BudgetOverview::builder()
            .summary(summary)
            .nodes(vec![two_level_node()])
            .elapsed_fraction(dec!(0.5))
            .build();
        let json = serde_json::to_string(&overview).expect("ser");
        let back: BudgetOverview = serde_json::from_str(&json).expect("de");
        assert_eq!(back, overview);
        assert_eq!(back.elapsed_fraction, Some(dec!(0.5)));
    }

    #[test]
    fn native_period_row_serde_roundtrip() {
        let row = NativePeriodRow::new(
            "w24 · 9–15 Jun",
            jiff::civil::Date::constant(2026, 6, 9),
            jiff::civil::Date::constant(2026, 6, 16),
            Some(Amount::new(Decimal::new(15_000, 2), "AUD")),
            Some(Amount::new(Decimal::new(8_200, 2), "AUD")),
            vec![],
            Some(Verdict::Good),
            Some(Decimal::new(55, 2)),
        );
        let json = serde_json::to_string(&row).expect("ser");
        let back: NativePeriodRow = serde_json::from_str(&json).expect("de");
        assert_eq!(row, back);
    }

    #[test]
    fn window_overlap_serde_roundtrip() {
        let o = WindowOverlap::new(
            jiff::civil::Date::constant(2026, 1, 1),
            jiff::civil::Date::constant(2026, 4, 1),
            false,
        );
        let json = serde_json::to_string(&o).expect("ser");
        let back: WindowOverlap = serde_json::from_str(&json).expect("de");
        assert_eq!(o, back);
    }

    #[test]
    fn budget_revision_view_serde_roundtrip() {
        let view = BudgetRevisionView::builder()
            .id("budget_rev_1")
            .effective_from(jiff::civil::Date::constant(2027, 1, 1))
            .reign_end(jiff::civil::Date::constant(2027, 9, 1))
            .name("Groceries")
            .target(Amount::new(Decimal::new(25_000, 2), "AUD"))
            .period(Period::Weekly)
            .period_label("weekly")
            .rollover(RolloverPolicy::CarryForward)
            .intent(BudgetIntent::Goal)
            .target_expr("(30.00 / 4)")
            .sign_flip(true)
            .tag_filter(TagInfo::new("tag_abc", "household"))
            .window_overlap(WindowOverlap::new(
                jiff::civil::Date::constant(2027, 1, 1),
                jiff::civil::Date::constant(2027, 9, 1),
                true,
            ))
            .build();
        let json = serde_json::to_string(&view).expect("ser");
        let back: BudgetRevisionView = serde_json::from_str(&json).expect("de");
        assert_eq!(view, back);
    }

    #[test]
    fn budget_revision_view_optional_fields_roundtrip() {
        // tracking-only, no name, no reign_end, not active in window.
        let view = BudgetRevisionView::builder()
            .id("budget_rev_2")
            .effective_from(jiff::civil::Date::constant(2026, 1, 1))
            .period(Period::Monthly)
            .period_label("monthly")
            .rollover(RolloverPolicy::ResetToZero)
            .intent(BudgetIntent::Limit)
            .build();
        assert!(view.target.is_none());
        assert!(view.name.is_none());
        assert!(view.reign_end.is_none());
        assert!(view.window_overlap.is_none());
        let json = serde_json::to_string(&view).expect("ser");
        let back: BudgetRevisionView = serde_json::from_str(&json).expect("de");
        assert_eq!(view, back);
    }
}
