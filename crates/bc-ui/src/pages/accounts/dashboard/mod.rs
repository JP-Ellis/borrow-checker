//! Per-account dashboard: balance, stat cards and sparkline.

/// The title row, management actions and metadata line.
pub(crate) mod header;
/// The metadata line's text.
mod meta;

use bc_api::AccountNode;
use bc_wasm::query::sparkline_buckets;
use header::AccountHeader;
use leptos::prelude::*;
use stylance::import_style;

use crate::components::error_banner::ErrorBanner;
use crate::components::sparkline::Sparkline;
use crate::components::sparkline::Title;
use crate::components::stat_card::StatCard;
use crate::components::stat_card::StatCards;
use crate::components::stat_card::StatTone;
use crate::filter_ctx::load_error_text;

import_style!(style, "dashboard.module.scss");

/// Full per-account dashboard: balance headline, stat tiles, sparkline.
///
/// Scrolls away with the page; the account bar stays pinned above it. The
/// header carries the account's metadata line and its management actions:
/// links into Settings to add a sub-account or edit this one, and the close
/// and archive panels, which expand inline.
///
/// # Arguments
///
/// * `node` - The account to display.
/// * `has_children` - Whether the account has sub-accounts to roll up.
/// * `stats` - Resolved account statistics (filtered when a filter is active; carries
///   the real opening/closing for a muted reference).
/// * `stats_error` - Why the statistics did not load, shown above the balance.
/// * `data_version` - Optional monotonic counter; when it changes, the sparkline re-fetches.
/// * `window` - Page-level display window (read-only; the register's `WindowNav` writes it).
/// * `busy` - `true` while `stats` still describes a previous window.
/// * `on_change` - Runs after a close, reopen or unarchive lands. An archive
///   navigates to the account's row in Settings instead.
#[component]
#[expect(
    clippy::too_many_lines,
    reason = "Leptos view! macro expands verbosely; logic is straightforward"
)]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the wildcard sits over a #[non_exhaustive] enum: the sparkline title gives every bucket stage 2 can produce (Daily/Weekly/Monthly/Quarterly/CalendarYear) an explicit arm, leaving the wildcard for buckets stage 2 never returns and future variants"
)]
pub fn AccountDashboard(
    /// Account to display.
    node: AccountNode,
    /// Whether the account has sub-accounts; the rollup toggle shows only then.
    #[prop(into)]
    has_children: Signal<bool>,
    /// Resolved account statistics (filtered when a filter is active; carries
    /// the real opening/closing for a muted reference).
    stats: Signal<Option<bc_api::AccountStats>>,
    /// Why the statistics did not load, shown above the balance.
    #[prop(optional, into)]
    stats_error: Signal<Option<String>>,
    /// Monotonic counter bumped by the parent after any successful mutation.
    /// The sparkline LocalResource re-fetches whenever this changes.
    #[prop(optional)]
    data_version: Option<ReadSignal<u32>>,
    /// Page-level display window (read-only; the register's `WindowNav` writes it).
    window: Signal<bc_wasm::period::DisplayWindow>,
    /// `true` while `stats` still describes a previous window; rendered as
    /// `aria-busy` so assistive tech and the e2e suite can tell stale figures
    /// from settled ones.
    #[prop(optional, into)]
    busy: Signal<bool>,
    /// Runs after a lifecycle action lands, so the parent refreshes the
    /// account list; without it the dashboard refetches only its metadata.
    #[prop(optional)]
    on_change: Option<Callback<()>>,
) -> impl IntoView {
    let currencies = crate::currency_ctx::use_currency_store();
    let sparkline_account_id = node.id.clone();
    let include_descendants = crate::pages::accounts::rollup::use_include_descendants();

    let filter_store = crate::filter_ctx::use_filter_store();

    // Single source of truth for the sparkline's bucketing + anchor, derived
    // from the active filter and the page display window.
    let bucketing = Signal::derive(move || {
        let win = window.get();
        let first_activity = stats.get().and_then(|s| s.first_activity);
        let today = jiff::ZonedDateTime::now().date();
        filter_store
            .filter
            .with(|f| sparkline_buckets(&f.query, &win, first_activity, today))
    });

    // Whether the filter contributes a membership dimension — the same notion
    // the stat tiles and the muted real balance use, so the "filtered" marker
    // never disagrees with them.
    let filter_is_active = Signal::derive(move || {
        filter_store
            .filter
            .with(|f| bc_wasm::query::facts(&f.query).membership.is_some())
    });

    let own_code = node.balance.as_ref().map(|b| b.currency_code.clone());
    let rollup_code = node.rollup.first().map(|a| a.currency_code.clone());
    let sparkline_currency = Signal::derive(move || {
        if include_descendants.get() {
            rollup_code.clone()
        } else {
            own_code.clone()
        }
    });

    let sparkline_resource = LocalResource::new(move || {
        let id = sparkline_account_id.clone();
        let buckets = bucketing.get();
        // Membership: the query without its top-level dates, which the
        // bucketing window applies; `None` when nothing else remains.
        let membership = filter_store
            .filter
            .with_untracked(crate::pages::accounts::query::membership_filter);
        if let Some(v) = data_version {
            v.get();
        }
        let rollup_on = include_descendants.get();
        let commodity = sparkline_currency.get();
        async move {
            if buckets.count == 0 {
                return Ok(vec![]);
            }
            crate::client::get_account_sparkline(
                &id,
                commodity.as_deref(),
                rollup_on,
                buckets.period,
                buckets.count,
                buckets.as_of,
                membership.as_ref(),
            )
            .await
            .map_err(|e| {
                leptos::logging::warn!("sparkline fetch failed: {e:?}");
                let query = membership.as_ref().map_or("", |f| f.query.as_str());
                load_error_text("Couldn't load the cash flow", &e, query)
            })
        }
    });

    // Closing / opening / net (formatted) plus a net-is-negative flag and the
    // muted real closing (only present when a filter is active), computed once
    // per dependency change. A `Memo` avoids re-reading the resource and
    // re-formatting the amounts in each of the view closures below.
    // (closing, opening, net, net_is_negative, real_closing_or_none)
    let balance_line = Memo::new(move |_| {
        let stats = stats.get();
        let cur = currencies.get();
        let fmt = |a: &bc_api::Amount| {
            let meta = crate::components::num::meta::display_meta_for(&a.currency_code, &cur);
            bc_wasm::intl::format_amount(&a.value, &meta)
        };
        match stats {
            None => (
                "\u{2014}".to_owned(),
                "\u{2014}".to_owned(),
                "\u{2014}".to_owned(),
                false,
                None,
            ),
            Some(s) => {
                let net_neg = s.net.value < rust_decimal::Decimal::ZERO;
                let real = s.real_closing.as_ref().map(fmt);
                (
                    fmt(&s.closing_balance),
                    fmt(&s.opening_balance),
                    fmt(&s.net),
                    net_neg,
                    real,
                )
            }
        }
    });

    let detail_id = StoredValue::new(node.id.clone());
    let detail = LocalResource::new(move || {
        if let Some(v) = data_version {
            v.get();
        }
        let account = detail_id.get_value();
        async move { crate::client::get_account_detail(&account).await }
    });
    let changed = Callback::new(move |()| match on_change {
        Some(callback) => callback.run(()),
        None => detail.refetch(),
    });

    view! {
        <div
            class=style::dashboard
            aria-label="account dashboard"
            aria-busy=move || if busy.get() { "true" } else { "false" }
        >
            <Show when=move || has_children.get()>
                <div class=style::header_row>
                    <label class=style::rollup_toggle>
                        <input
                            type="checkbox"
                            prop:checked=move || include_descendants.get()
                            on:change=move |ev| {
                                include_descendants.set(event_target_checked(&ev));
                            }
                        />
                        " include sub-accounts"
                    </label>
                </div>
            </Show>

            <AccountHeader node detail=Signal::derive(move || detail.get()) on_change=changed />

            {move || {
                stats_error
                    .get()
                    .map(|message| {
                        view! {
                            <div class=style::stat_row>
                                <ErrorBanner message=message />
                            </div>
                        }
                    })
            }}

            <div class=style::balance_row>
                <span class=style::balance data-testid="dashboard-balance">
                    {move || balance_line.with(|b| b.0.clone())}
                </span>
                <span class=style::balance_meta>"// closing"</span>
                {move || {
                    balance_line
                        .with(|b| b.4.clone())
                        .map(|real| {
                            view! {
                                <span
                                    class=style::balance_real
                                    data-testid="dashboard-real-balance"
                                >
                                    "real "
                                    {real}
                                </span>
                            }
                        })
                }}
            </div>
            <div class=style::balance_sub>
                <span class=style::opening>
                    "opening " {move || balance_line.with(|b| b.1.clone())}
                </span>
                <span class=move || {
                    if balance_line.with(|b| b.3) { style::net_bad } else { style::net_good }
                }>"net " {move || balance_line.with(|b| b.2.clone())}</span>
                <Show when=move || {
                    stats.with(|s| s.as_ref().is_some_and(|s| s.includes_archived))
                }>
                    <span class=style::balance_meta>"// includes archived accounts"</span>
                </Show>
            </div>

            <div class=style::stat_row>
                {move || {
                    let stats = stats.get();
                    let window_label = window.with(bc_wasm::period::DisplayWindow::label);
                    let (inflow_str, outflow_str, internal_str, tx_count_str) = stats
                        .as_ref()
                        .map_or_else(
                            || ("—".into(), "—".into(), None, "—".into()),
                            |s| {
                                let meta = crate::components::num::meta::display_meta_for(
                                    &s.inflow.currency_code,
                                    &currencies.get(),
                                );
                                let magnitude = |value: &rust_decimal::Decimal| {
                                    bc_wasm::intl::format_unsigned_positive(value, &meta)
                                };
                                let internal = (!s.internal.value.is_zero())
                                    .then(|| magnitude(&s.internal.value));
                                (
                                    magnitude(&s.inflow.value),
                                    magnitude(&s.outflow.value),
                                    internal,
                                    s.tx_count.to_string(),
                                )
                            },
                        );
                    let count = if internal_str.is_some() { 4 } else { 3 };

                    view! {
                        <StatCards count=count>
                            <StatCard
                                label="inflow".into()
                                value=inflow_str
                                sub=window_label.clone()
                                tone=StatTone::Neutral
                            />
                            <StatCard
                                label="outflow".into()
                                value=outflow_str
                                sub=window_label.clone()
                                tone=StatTone::Neutral
                            />
                            {internal_str
                                .map(|value| {
                                    view! {
                                        <StatCard
                                            label="internal".into()
                                            value=value
                                            sub=window_label.clone()
                                            tone=StatTone::Neutral
                                        />
                                    }
                                })}
                            <StatCard
                                label="transactions".into()
                                value=tx_count_str
                                sub=window_label
                                tone=StatTone::Neutral
                                attr:data-testid="dashboard-tx-count"
                            />
                        </StatCards>
                    }
                }}
            </div>

            {move || {
                let buckets = bucketing.get();
                let n = buckets.count;
                let points = match sparkline_resource.get() {
                    Some(Ok(pts)) => pts,
                    Some(Err(message)) => {
                        return view! {
                            <div data-testid="dashboard-sparkline">
                                <ErrorBanner message=message />
                            </div>
                        }
                            .into_any();
                    }
                    None => vec![],
                };
                let filtered = if filter_is_active.get() { ", filtered" } else { "" };
                let archived = if points.iter().any(|p| p.includes_archived) {
                    ", includes archived"
                } else {
                    ""
                };
                let marker = format!("{filtered}{archived}");
                let title = if n == 0 {
                    format!("Cash Flow (Empty Range{marker})")
                } else {
                    let unit = match buckets.period {
                        bc_api::Period::Daily => "Days",
                        bc_api::Period::Weekly => "Weeks",
                        bc_api::Period::Monthly => "Months",
                        bc_api::Period::Quarterly => "Quarters",
                        bc_api::Period::CalendarYear => "Years",
                        _ => "Periods",
                    };
                    format!("Cash Flow (Last {n} {unit}{marker})")
                };
                view! {
                    <div data-testid="dashboard-sparkline">
                        <Sparkline
                            points=points
                            currency_code=sparkline_currency.get().unwrap_or_default()
                        >
                            <Title slot>{title}</Title>
                        </Sparkline>
                    </div>
                }
                    .into_any()
            }}
        </div>
    }
}

#[cfg(debug_assertions)]
pub mod qa;
