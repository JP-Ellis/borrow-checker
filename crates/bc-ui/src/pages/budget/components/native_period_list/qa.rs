//! QA page for [`super::NativePeriodList`].
//!
//! Shows a live component state plus a static fixture preview of all status
//! colours (good / warn / bad / mute) and the unvalued-spend row. The live
//! component performs a real API call which fails in the QA harness, showing
//! the error state after loading.

use bc_api::Amount;
use bc_api::NativePeriodRow;
use bc_api::Verdict;
use leptos::prelude::*;
use rust_decimal::Decimal;

use super::NativePeriodList;
use super::style;
use crate::components::status_pill::StatusPill;
use crate::components::status_pill::Tone;
use crate::pages::budget::BudgetPageCtx;
use crate::pages::budget::unvalued::unvalued_label;
use crate::pages::budget::verdict::VerdictTone;
use crate::pages::budget::verdict::verdict_tone;

/// Builds a fixture [`NativePeriodRow`] with an explicit target.
fn row_with_target(
    label: &str,
    period_start: jiff::civil::Date,
    period_end: jiff::civil::Date,
    spent: i64,
    target: i64,
    verdict: Verdict,
) -> NativePeriodRow {
    NativePeriodRow::new(
        label,
        period_start,
        period_end,
        Some(Amount::new(Decimal::new(target, 2), "AUD")),
        Some(Amount::new(Decimal::new(spent, 2), "AUD")),
        Vec::new(),
        Some(verdict),
        Decimal::new(spent, 2).checked_div(Decimal::new(target, 2)),
    )
}

/// Builds a fixture [`NativePeriodRow`] with no target (tracking).
fn row_no_target(
    label: &str,
    period_start: jiff::civil::Date,
    period_end: jiff::civil::Date,
    spent: i64,
) -> NativePeriodRow {
    NativePeriodRow::new(
        label,
        period_start,
        period_end,
        None,
        Some(Amount::new(Decimal::new(spent, 2), "AUD")),
        Vec::new(),
        None,
        None,
    )
}

/// Builds a fixture [`NativePeriodRow`] with a target and spend no rate could value.
fn row_with_unvalued(
    label: &str,
    period_start: jiff::civil::Date,
    period_end: jiff::civil::Date,
    spent: i64,
    target: i64,
    unvalued: i64,
) -> NativePeriodRow {
    NativePeriodRow::new(
        label,
        period_start,
        period_end,
        Some(Amount::new(Decimal::new(target, 2), "AUD")),
        Some(Amount::new(Decimal::new(spent, 2), "AUD")),
        vec![Amount::new(Decimal::new(unvalued, 2), "USD")],
        Some(Verdict::Good),
        Decimal::new(spent, 2).checked_div(Decimal::new(target, 2)),
    )
}

/// Renders [`NativePeriodList`] in several fixture states.
///
/// States shown:
/// 1. Component wired into a real [`BudgetPageCtx`] — will show the loading
///    fallback while the (always-failing in QA) API call is in flight, then
///    fall through to the error state.
/// 2. Inline static rows illustrating the three status colours (good / warn /
///    bad), the tracking/no-target (mute) variant, and a row with spend the
///    engine could not value (unvalued), rendered directly without the async
///    fetch so they are always visible.
#[component]
pub fn NativePeriodListQa() -> impl IntoView {
    let ctx = BudgetPageCtx::new();
    provide_context(ctx);

    /* Fixture rows for the inline static preview. */
    let row_good = row_with_target(
        "w24 · 9–15 Jun",
        jiff::civil::Date::constant(2026, 6, 9),
        jiff::civil::Date::constant(2026, 6, 16),
        41_600,
        80_000,
        Verdict::Good,
    );
    let row_warn = row_with_target(
        "w25 · 16–22 Jun",
        jiff::civil::Date::constant(2026, 6, 16),
        jiff::civil::Date::constant(2026, 6, 23),
        68_000,
        80_000,
        Verdict::Warn,
    );
    let row_bad = row_with_target(
        "w26 · 23–29 Jun",
        jiff::civil::Date::constant(2026, 6, 23),
        jiff::civil::Date::constant(2026, 6, 30),
        96_000,
        80_000,
        Verdict::Bad,
    );
    let row_mute = row_no_target(
        "w23 · 2–8 Jun",
        jiff::civil::Date::constant(2026, 6, 2),
        jiff::civil::Date::constant(2026, 6, 9),
        12_400,
    );
    let row_unvalued = row_with_unvalued(
        "w27 · 30 Jun–6 Jul",
        jiff::civil::Date::constant(2026, 6, 30),
        jiff::civil::Date::constant(2026, 7, 7),
        12_000,
        50_000,
        4_500,
    );

    view! {
        <div style="padding: 24px; max-width: 900px">
            <h2 style="font-size: var(--bc-text-body); margin-bottom: var(--bc-space-4)">
                "NativePeriodList QA"
            </h2>

            <p style="font-size: var(--bc-text-caption); color: var(--bc-ink-mute); margin-bottom: var(--bc-space-3)">
                "live component (API will fail in QA → shows error state after loading)"
            </p>
            <NativePeriodList budget_id="groceries" depth=0 />

            <p style="font-size: var(--bc-text-caption); color: var(--bc-ink-mute); margin-top: var(--bc-space-6); margin-bottom: var(--bc-space-3)">
                "static fixture rows: good / warn / bad / mute (depth=1)"
            </p>
            <NativePeriodRowPreview
                rows=vec![row_good, row_warn, row_bad, row_mute, row_unvalued]
                depth=1
            />

            <p style="font-size: var(--bc-text-caption); color: var(--bc-ink-mute); margin-top: var(--bc-space-4); margin-bottom: var(--bc-space-3)">
                "depth=2 indentation"
            </p>
            <NativePeriodList budget_id="dining" depth=2 />

            <p style="font-size: var(--bc-text-caption); color: var(--bc-ink-mute); margin-top: var(--bc-space-6); margin-bottom: var(--bc-space-3)">
                "static loading / error state appearance"
            </p>
            <div class=style::loading>"Loading periods…"</div>
            <div class=style::error>"Error: API command not available in QA"</div>
        </div>
    }
}

/// Renders a static list of [`NativePeriodRow`] fixture data without API calls,
/// reusing the same CSS as [`NativePeriodList`].
#[component]
fn NativePeriodRowPreview(
    /// Fixture rows to display.
    rows: Vec<NativePeriodRow>,
    /// Nesting depth for indentation.
    depth: u32,
) -> impl IntoView {
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "depth is bounded (u32 with small values) and 32 + depth * 16 cannot realistically overflow"
    )]
    let pad_left = 32_u32 + depth * 16_u32;
    let indent_style = format!("padding-left: {pad_left}px");

    let rows_view = rows
        .into_iter()
        .map(|row| {
            let tone = verdict_tone(row.verdict);
            let pct = super::fill_percent(&row);
            let fill_style = format!("width: {pct}%; height: 100%");
            let actual = super::actual_str(&row, false, &[]);
            let target = super::target_str(&row, &[]);
            let label = row.label.clone();
            let unvalued_pill = unvalued_label(&row.unvalued).map(|l| {
                view! {
                    <span class=style::unvalued>
                        <StatusPill label=l tone=Tone::Warn />
                    </span>
                }
            });

            let status_class = match tone {
                VerdictTone::Good => style::status_good,
                VerdictTone::Warn => style::status_warn,
                VerdictTone::Bad => style::status_bad,
                VerdictTone::Mute => style::status_mute,
            };

            let bar_class = match tone {
                VerdictTone::Good => style::bar_good,
                VerdictTone::Warn => style::bar_warn,
                VerdictTone::Bad => style::bar_bad,
                VerdictTone::Mute => style::bar_mute,
            };

            view! {
                <div class=style::sub_row style=indent_style.clone()>
                    <span class=status_class>{label}</span>
                    <div class=style::bar_track>
                        <div class=bar_class style=fill_style />
                    </div>
                    <span class=style::amounts>{actual}</span>
                    <span class=style::amounts>{target}</span>
                    {unvalued_pill}
                </div>
            }
        })
        .collect_view();

    view! { <div>{rows_view}</div> }
}
