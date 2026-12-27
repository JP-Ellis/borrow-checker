//! Expandable detail panel for a single budget line.

#[cfg(debug_assertions)]
pub(crate) mod qa;

/// Pure selection helpers for the revision timeline, Leptos-free for native testing.
pub(crate) mod select;

/// The full amount and range shown after a spread posting's share,
/// Leptos-free for native testing.
pub(crate) mod spread_note;

use bc_api::AccountRef;
use bc_api::BudgetRevisionView;
use bc_api::BudgetRowTransaction;
use bc_api::BudgetTreeNode;
use bc_api::RowKind;
use bc_wasm::period::step_window;
use leptos::prelude::*;
use stylance::import_style;

use crate::components::status_pill::StatusPill;
use crate::components::status_pill::Tone;
use crate::components::transaction_row::Headline;
use crate::components::transaction_row::RowPerspective;
use crate::components::transaction_row::TransactionRow;
use crate::pages::budget::BudgetPageCtx;
use crate::pages::budget::components::revision_form::RevisionForm;

import_style!(style, "detail.module.scss");

// MARK: BudgetDetail

/// Expanded detail panel for a budget tree row.
///
/// A `Budget` row renders a two-column panel: left column has the revision
/// timeline with an inline add/amend form and action buttons; right column
/// shows the row's matched transactions. `Unallocated` and `Unbudgeted` rows
/// have no revisions or actions of their own, so they render only the
/// transactions column, headed by `leftover_title`.
/// The year every listed row falls in, when it is `start`'s year.
///
/// Spread overlaps can list transactions dated outside the window, so the
/// window alone does not make a row's year obvious.
fn shared_year(list: &[bc_api::BudgetRowTransaction], start: jiff::civil::Date) -> Option<i16> {
    list.iter()
        .all(|row| row.transaction.date.year() == start.year())
        .then_some(start.year())
}

#[component]
#[expect(
    clippy::too_many_lines,
    reason = "large view! block combining revision timeline, actions, and transaction list columns"
)]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Leptos component props must be owned values"
)]
pub fn BudgetDetail(
    /// The tree node whose detail is being displayed.
    node: BudgetTreeNode,
    /// Heading for the transactions column on a leftover row (the row's
    /// tooltip text). Ignored for a `Budget` row, which heads it "Transactions".
    #[prop(optional, into)]
    leftover_title: String,
) -> impl IntoView {
    let ctx = expect_context::<BudgetPageCtx>();
    let data_version = ctx.data_version;
    let period = ctx.display_period;
    let window_start = ctx.window_start;
    let currencies = crate::currency_ctx::use_currency_store();
    let filter_store = crate::filter_ctx::use_filter_store();

    let on_change: Callback<()> = Callback::new(move |()| {
        data_version.update(|v| *v = v.saturating_add(1));
    });

    /* --- transaction list, shared by every row kind --- */
    let row_id_for_txns = StoredValue::new(node.id.clone());
    let txns: LocalResource<Result<Vec<BudgetRowTransaction>, bc_api::BcError>> =
        LocalResource::new(move || {
            let row_id = row_id_for_txns.get_value();
            data_version.get();
            let p = period.get();
            let ws = window_start.get();
            let eff = filter_store
                .filter
                .with(crate::pages::budget::query::budget_effective_filter);
            async move {
                let filter = (eff != bc_api::Filter::default()).then_some(eff);
                crate::client::get_budget_row_transactions(&row_id, p, ws, filter.as_ref()).await
            }
        });

    let heading = if node.kind == RowKind::Budget {
        "Transactions".to_owned()
    } else {
        leftover_title
    };

    let right_col = view! {
        <div class=style::right_col>
            <div class=style::section_header>{heading}</div>

            <Suspense fallback=move || {
                view! { <div class=style::txn_loading>"Loading transactions\u{2026}"</div> }
            }>
                {move || {
                    txns.get()
                        .map(|result| match result {
                            Err(e) => {
                                view! { <div class=style::txn_error>{format!("Error: {e}")}</div> }
                                    .into_any()
                            }
                            Ok(list) if list.is_empty() => {
                                view! {
                                    <div class=style::txn_empty>
                                        "// no transactions in this period"
                                    </div>
                                }
                                    .into_any()
                            }
                            Ok(list) => {
                                let ws = window_start.get();
                                let context_year = shared_year(&list, ws);
                                view! {
                                    <div
                                        class=style::txn_list
                                        style:--bc-date-col=crate::components::transaction_row::date_col_width(
                                            context_year.is_some(),
                                        )
                                    >
                                        <For
                                            each=move || list.clone()
                                            key=|row| row.transaction.id.clone()
                                            children=move |row| {
                                                let bucket = row.bucket.clone();
                                                let double_counted = row.double_counted;
                                                let unvalued = crate::pages::budget::unvalued::unvalued_label(
                                                    &row.unvalued,
                                                );
                                                let has_chips = bucket.is_some() || double_counted
                                                    || unvalued.is_some();
                                                let spread = spread_note::spread_note(&row, ws.year());
                                                view! {
                                                    <div class=style::txn_item>
                                                        <TransactionRow
                                                            tx=row.transaction
                                                            perspective=RowPerspective::Budget {
                                                                counted: row.counted.clone(),
                                                            }
                                                            headline=Headline {
                                                                amounts: row.contribution.clone().into_iter().collect(),
                                                                price: None,
                                                            }
                                                            on_change=on_change
                                                            context_year=context_year
                                                        />
                                                        {spread
                                                            .map(|n| {
                                                                let text = move || {
                                                                    format!(
                                                                        "({} \u{00b7} {})",
                                                                        crate::pages::budget::money::fmt_value(
                                                                            &n.amount,
                                                                            &currencies.get(),
                                                                        ),
                                                                        n.range,
                                                                    )
                                                                };
                                                                view! { <div class=style::spread_note>{text}</div> }
                                                            })}
                                                        {has_chips
                                                            .then(|| {
                                                                view! {
                                                                    <div class=style::txn_chips>
                                                                        {bucket
                                                                            .clone()
                                                                            .map(|b| {
                                                                                view! { <span class=style::bucket_chip>{b}</span> }
                                                                            })}
                                                                        {double_counted
                                                                            .then(|| {
                                                                                view! {
                                                                                    <StatusPill
                                                                                        label="double-counted".to_owned()
                                                                                        tone=Tone::Warn
                                                                                    />
                                                                                }
                                                                            })}
                                                                        {unvalued
                                                                            .clone()
                                                                            .map(|l| {
                                                                                view! { <StatusPill label=l tone=Tone::Warn /> }
                                                                            })}
                                                                    </div>
                                                                }
                                                            })}
                                                    </div>
                                                }
                                            }
                                        />
                                    </div>
                                }
                                    .into_any()
                            }
                        })
                }}
            </Suspense>
        </div>
    };

    if node.kind != RowKind::Budget {
        return view! {
            <div class=style::leftover_panel aria-label="budget detail">
                {right_col}
            </div>
        }
        .into_any();
    }

    let open_detail_id = ctx.open_detail_id;

    /* --- revision timeline state --- */
    let budget_id_for_revs = StoredValue::new(node.id.clone());
    let revisions: LocalResource<Result<Vec<BudgetRevisionView>, bc_api::BcError>> =
        LocalResource::new(move || {
            let bid = budget_id_for_revs.get_value();
            data_version.get();
            let p = period.get();
            let ws = window_start.get();
            let end = step_window(&p, ws, true);
            async move { crate::client::list_budget_revisions(&bid, ws, end).await }
        });

    // None = no editor open; Some(None) = add form; Some(Some(rev)) = amend that revision.
    // The add button stays disabled until `revisions` loads, since the add form seeds from it.
    let editor: RwSignal<Option<Option<BudgetRevisionView>>> = RwSignal::new(None);

    let budget_id_for_form = StoredValue::new(node.id.clone());
    let on_saved = Callback::new(move |()| {
        editor.set(None);
        data_version.update(|v| *v = v.saturating_add(1));
    });
    let on_cancel = Callback::new(move |()| editor.set(None));

    let budget_id_for_remove = StoredValue::new(node.id.clone());
    let remove_revision = move |rev_id: String| {
        let bid = budget_id_for_remove.get_value();
        leptos::task::spawn_local(async move {
            if crate::client::remove_budget_revision(&bid, &rev_id)
                .await
                .is_ok()
            {
                data_version.update(|v| *v = v.saturating_add(1));
            }
        });
    };

    /* --- new transaction, seeded with the budget's account --- */
    // The overlay resolves the id to the account's full path and currency.
    let new_tx = crate::components::new_transaction::use_new_tx_opener();
    let new_tx_seed =
        StoredValue::new(AccountRef::new(node.account_id.clone(), node.label.clone()));

    /* --- archive state --- */
    let confirm_archive = RwSignal::new(false);
    let archiving = RwSignal::new(false);
    let archive_error: RwSignal<Option<String>> = RwSignal::new(None);

    /* --- archive handler --- */
    let budget_id_for_archive = StoredValue::new(node.id.clone());
    let do_archive = move |_| {
        let budget_id = budget_id_for_archive.get_value();
        archiving.set(true);
        leptos::task::spawn_local(async move {
            match crate::client::archive_budget(&budget_id).await {
                Ok(()) => {
                    archiving.set(false);
                    open_detail_id.set(None);
                    data_version.update(|v| *v = v.saturating_add(1));
                }
                Err(e) => {
                    archiving.set(false);
                    archive_error.set(Some(e.to_string()));
                }
            }
        });
    };

    view! {
        <div class=style::panel aria-label="budget detail">

            <div class=style::left_col>
                <div class=style::section_header>"Revisions"</div>

                <Suspense fallback=move || {
                    view! { <div class=style::txn_loading>"Loading revisions\u{2026}"</div> }
                }>
                    {move || {
                        revisions
                            .get()
                            .map(|result| match result {
                                Err(e) => {
                                    view! {
                                        <div class=style::txn_error>{format!("Error: {e}")}</div>
                                    }
                                        .into_any()
                                }
                                Ok(list) => {
                                    let only_one = list.len() == 1;
                                    view! {
                                        <div class=style::rev_list>
                                            <For
                                                each=move || list.clone()
                                                key=|r| (r.id.clone(), r.effective_from)
                                                children=move |r| {
                                                    let rev_for_edit = r.clone();
                                                    let rev_id = StoredValue::new(r.id.clone());
                                                    let rev_id_for_select = StoredValue::new(r.id.clone());
                                                    let active = r.window_overlap.is_some();
                                                    let full = r
                                                        .window_overlap
                                                        .as_ref()
                                                        .is_some_and(|o| o.covers_full_window);
                                                    let reign = r
                                                        .reign_end
                                                        .map_or_else(
                                                            || { format!("from {}", r.effective_from) },
                                                            |e| {
                                                                format!("from {} \u{00b7} until {e}", r.effective_from)
                                                            },
                                                        );
                                                    let intent_for_summary = r.intent;
                                                    let target_for_summary = r.target.clone();
                                                    let period_label_for_summary = r.period_label.clone();
                                                    let rollover_for_summary = r.rollover;
                                                    let summary = move || {
                                                        let target_str = target_for_summary
                                                            .as_ref()
                                                            .map_or_else(
                                                                || "tracking".to_owned(),
                                                                |t| {
                                                                    crate::pages::budget::money::fmt(t, &currencies.get())
                                                                },
                                                            );
                                                        format!(
                                                            "{intent_for_summary} \u{00b7} {target_str} \u{00b7} {period_label_for_summary} \u{00b7} {rollover_for_summary}",
                                                        )
                                                    };
                                                    let target_expr_for_formula = r.target_expr.clone();
                                                    let target_for_formula = r.target.clone();
                                                    let formula_text = move || {
                                                        let expr = target_expr_for_formula.clone()?;
                                                        let amt = target_for_formula.as_ref()?;
                                                        Some(
                                                            format!(
                                                                "\u{192} {expr} = {}",
                                                                crate::pages::budget::money::fmt(amt, &currencies.get()),
                                                            ),
                                                        )
                                                    };
                                                    let sign_flip = r.sign_flip;
                                                    let badge = if !active {
                                                        ("not in window", style::badge_off)
                                                    } else if full {
                                                        ("governing", style::badge_full)
                                                    } else {
                                                        ("partial", style::badge_part)
                                                    };
                                                    let is_selected = move || {
                                                        select::revision_selected(
                                                            &editor.get(),
                                                            &rev_id_for_select.get_value(),
                                                        )
                                                    };
                                                    view! {
                                                        <div
                                                            data-testid="revision-row"
                                                            class=move || {
                                                                if is_selected() {
                                                                    style::rev_selected
                                                                } else if active {
                                                                    style::rev_active
                                                                } else {
                                                                    style::rev_row
                                                                }
                                                            }
                                                            aria-current=move || is_selected().then_some("true")
                                                            on:click=move |_| {
                                                                editor.set(Some(Some(rev_for_edit.clone())));
                                                            }
                                                        >
                                                            <div class=style::rev_head>
                                                                <span class=style::rev_dates>{reign}</span>
                                                                <span class=badge.1>{badge.0}</span>
                                                                <Show when=move || !only_one>
                                                                    <button
                                                                        class=style::rev_remove
                                                                        on:click=move |ev| {
                                                                            ev.stop_propagation();
                                                                            remove_revision(rev_id.get_value());
                                                                        }
                                                                    >
                                                                        "\u{00d7}"
                                                                    </button>
                                                                </Show>
                                                            </div>
                                                            <div class=style::rev_cfg>{summary}</div>
                                                            {move || {
                                                                formula_text()
                                                                    .map(|t| {
                                                                        view! { <div class=style::formula>{t}</div> }
                                                                    })
                                                            }}
                                                            {sign_flip
                                                                .then(|| {
                                                                    view! {
                                                                        <StatusPill label="sign flip".to_owned() tone=Tone::Warn />
                                                                    }
                                                                })}
                                                        </div>
                                                    }
                                                }
                                            />
                                        </div>
                                    }
                                        .into_any()
                                }
                            })
                    }}
                </Suspense>

                {move || match editor.get() {
                    None => {
                        view! {
                            <button
                                class=style::add_rev_btn
                                disabled=move || revisions.with(Option::is_none)
                                on:click=move |_| editor.set(Some(None))
                            >
                                "＋ add revision"
                            </button>
                        }
                            .into_any()
                    }
                    Some(None) => {
                        let seed = revisions
                            .get_untracked()
                            .and_then(Result::ok)
                            .and_then(|revs| {
                                select::add_seed(&revs, jiff::ZonedDateTime::now().date()).cloned()
                            });
                        view! {
                            <RevisionForm
                                budget_id=budget_id_for_form.get_value()
                                title="Add revision"
                                seed=seed
                                default_intent=node.default_intent
                                allow_snap=true
                                on_saved=on_saved
                                on_cancel=on_cancel
                            />
                        }
                            .into_any()
                    }
                    Some(Some(rev)) => {
                        let title = select::amend_title(rev.effective_from);
                        view! {
                            <RevisionForm
                                budget_id=budget_id_for_form.get_value()
                                title=title
                                revision=rev
                                default_intent=node.default_intent
                                allow_snap=true
                                on_saved=on_saved
                                on_cancel=on_cancel
                            />
                        }
                            .into_any()
                    }
                }}

                <div class=style::divider />

                <div class=style::section_header>"Actions"</div>

                <div class=style::actions>
                    <button class=style::action_btn>"↗ View in Accounts"</button>
                    <button
                        class=style::action_btn
                        data-testid="budget-new-transaction"
                        on:click=move |_| {
                            new_tx.open(Some(new_tx_seed.get_value()));
                        }
                    >
                        "＋ New transaction"
                    </button>

                    {move || {
                        if confirm_archive.get() {
                            view! {
                                <div class=style::confirm_row>
                                    <span class=style::confirm_text>"Archive this budget?"</span>
                                    <button
                                        class=style::btn_archive
                                        disabled=move || archiving.get()
                                        on:click=do_archive
                                    >
                                        {move || {
                                            if archiving.get() {
                                                "Archiving\u{2026}"
                                            } else {
                                                "Yes, archive"
                                            }
                                        }}
                                    </button>
                                    <button
                                        class=style::action_btn
                                        on:click=move |_| confirm_archive.set(false)
                                    >
                                        "Cancel"
                                    </button>
                                </div>
                            }
                                .into_any()
                        } else {
                            view! {
                                <button
                                    class=style::action_btn_danger
                                    on:click=move |_| confirm_archive.set(true)
                                >
                                    "\u{2298} Archive budget"
                                </button>
                            }
                                .into_any()
                        }
                    }}

                    {move || {
                        archive_error.get().map(|msg| view! { <p class=style::err>{msg}</p> })
                    }}
                </div>
            </div>

            {right_col}
        </div>
    }
        .into_any()
}
