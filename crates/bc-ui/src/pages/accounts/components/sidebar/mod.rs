//! Account tree sidebar — full recursive tree and collapsed dot-rail states.

use std::collections::HashSet;

use bc_api::AccountNode;
use leptos::prelude::*;
use leptos_router::components::A;
use stylance::import_style;

use crate::pages::accounts::figure::RowFigure;
use crate::pages::accounts::tree::children_of;
use crate::pages::accounts::tree::ordered_roots;
use crate::pages::accounts::tree::rail_entries;
use crate::pages::settings::accounts::links::new_account_href;

import_style!(style, "sidebar.module.scss");

/// `localStorage` key holding the expanded account ids as a JSON array.
pub const EXPANDED_STORAGE_KEY: &str = "bc.sidebar.expanded";

/// Reads the persisted expansion set, or `None` when absent or unreadable.
#[must_use = "returns the stored expansion set for the caller to apply"]
pub fn load_expanded() -> Option<HashSet<String>> {
    let raw = crate::storage::get(EXPANDED_STORAGE_KEY)?;
    serde_json::from_str::<Vec<String>>(&raw)
        .ok()
        .map(|v| v.into_iter().collect())
}

/// Persists the expansion set as a JSON array.
///
/// # Arguments
///
/// * `expanded` - The ids of expanded accounts.
pub fn save_expanded(expanded: &HashSet<String>) {
    let mut ids: Vec<&String> = expanded.iter().collect();
    ids.sort();
    if let Ok(raw) = serde_json::to_string(&ids) {
        crate::storage::set(EXPANDED_STORAGE_KEY, &raw);
    }
}

/// Account tree sidebar.
///
/// In expanded state renders the full account hierarchy with balances.
/// In collapsed state renders a dot rail — one dot per account, active dot highlighted.
///
/// # Arguments
///
/// * `nodes` - All account nodes (flat vec; hierarchy via `parent_id`).
/// * `selected_id` - Currently selected account ID (derived from route).
/// * `collapsed` - Whether the sidebar is in dot-rail mode.
/// * `expanded` - Ids whose children are shown; owned by the page.
#[component]
pub fn AccountSidebar(
    /// All account nodes.
    nodes: Vec<AccountNode>,
    /// Currently selected account ID.
    selected_id: Signal<Option<String>>,
    /// Whether the sidebar is collapsed to dot-rail.
    collapsed: ReadSignal<bool>,
    /// Ids whose children are shown.
    expanded: RwSignal<HashSet<String>>,
) -> impl IntoView {
    let store = crate::filter_ctx::use_filter_store();
    let roots = ordered_roots(&nodes);
    let stored_nodes = StoredValue::new(nodes);
    let stored_roots = StoredValue::new(roots);

    let tree = move || {
        let all = stored_nodes.get_value();
        stored_roots
            .get_value()
            .into_iter()
            .map(|root| {
                view! {
                    <SidebarNode
                        node=root
                        nodes=all.clone()
                        depth=0
                        selected_id=selected_id
                        expanded=expanded
                    />
                }
            })
            .collect::<Vec<_>>()
    };

    view! {
        <>
            <nav class=style::nav aria-label="account navigation">
                <Show
                    when=move || collapsed.get()
                    fallback=move || view! { <div class=style::tree>{tree()}</div> }
                >
                    <div class=style::rail>
                        {move || {
                            stored_nodes
                                .with_value(|all_nodes| {
                                    rail_entries(all_nodes)
                                        .into_iter()
                                        .map(|(id, title)| {
                                            let path = format!("/accounts/{id}");
                                            let is_active = Signal::derive(move || {
                                                selected_id.get().as_deref() == Some(id.as_str())
                                            });
                                            view! {
                                                <A
                                                    href=move || store.href(&path)
                                                    // `try_get`: see `SidebarRow`.
                                                    attr:class=move || {
                                                        if is_active.try_get().unwrap_or(false) {
                                                            format!("{} {}", style::dot, style::dot_active)
                                                        } else {
                                                            style::dot.to_owned()
                                                        }
                                                    }
                                                    attr:title=title.clone()
                                                    attr:aria-label=title
                                                >
                                                    ""
                                                </A>
                                            }
                                        })
                                        .collect::<Vec<_>>()
                                })
                        }}
                    </div>
                </Show>
            </nav>

            <button
                class=style::mobile_trigger
                popovertarget="bc-sidebar-drawer"
                aria-label="Open account navigation"
            >
                <div class=style::rail>
                    {stored_nodes
                        .with_value(|all_nodes| rail_entries(all_nodes))
                        .into_iter()
                        .map(|(_, title)| {
                            view! { <span class=style::dot aria-hidden="true" title=title /> }
                        })
                        .collect::<Vec<_>>()}
                </div>
            </button>

            <nav
                id="bc-sidebar-drawer"
                class=style::drawer
                popover="auto"
                aria-label="account navigation"
            >
                <div class=style::tree>{tree()}</div>
            </nav>
        </>
    }
}

/// One account row plus, when expanded, its children rendered recursively.
///
/// A root row carries a `+` link to a new account of its type, shown on
/// hover and on keyboard focus.
#[component]
fn SidebarNode(
    /// Account node to render.
    node: AccountNode,
    /// Full node vec (needed to find children).
    nodes: Vec<AccountNode>,
    /// Nesting depth; drives the indent.
    depth: u32,
    /// Currently selected account ID.
    selected_id: Signal<Option<String>>,
    /// Ids whose children are shown.
    expanded: RwSignal<HashSet<String>>,
) -> AnyView {
    let children = children_of(&nodes, &node.id);
    let has_children = !children.is_empty();
    let id = node.id.clone();
    let id_for_toggle = node.id.clone();
    let is_open = Signal::derive(move || expanded.with(|e| e.contains(&id)));
    let toggle = move |_: leptos::ev::MouseEvent| {
        expanded.update(|e| {
            if !e.remove(&id_for_toggle) {
                e.insert(id_for_toggle.clone());
            }
        });
    };
    let stored_children = StoredValue::new(children);
    let stored_nodes = StoredValue::new(nodes);
    let name = node.name.clone();
    let add_link = (depth == 0).then(|| {
        let kind = node.account_type;
        view! {
            <A
                href=new_account_href(kind, None)
                attr:class=style::add
                attr:aria-label=format!("new {} account", kind.label())
                attr:title=format!("new {} account", kind.label())
            >
                "+"
            </A>
        }
    });

    view! {
        <div class=style::node style=format!("--depth: {depth}")>
            <div class=style::row_line>
                {if has_children {
                    view! {
                        <button
                            class=style::chevron
                            on:click=toggle
                            aria-expanded=move || if is_open.get() { "true" } else { "false" }
                            aria-label=format!("toggle {name}")
                        >
                            {move || if is_open.get() { "▾" } else { "▸" }}
                        </button>
                    }
                        .into_any()
                } else {
                    view! { <span class=style::chevron_spacer aria-hidden="true" /> }.into_any()
                }} <SidebarRow node=node selected_id=selected_id /> {add_link}
            </div>
            <Show when=move || {
                has_children && is_open.get()
            }>
                {move || {
                    let all = stored_nodes.get_value();
                    stored_children
                        .get_value()
                        .into_iter()
                        .map(|child| {
                            view! {
                                <SidebarNode
                                    node=child
                                    nodes=all.clone()
                                    depth=depth.saturating_add(1)
                                    selected_id=selected_id
                                    expanded=expanded
                                />
                            }
                        })
                        .collect::<Vec<_>>()
                }}
            </Show>
        </div>
    }
    .into_any()
}

/// A single account link with its balance figure.
///
/// A closed account is dimmed, with its close date on a second line.
#[component]
fn SidebarRow(
    /// Account node to render.
    node: AccountNode,
    /// Currently selected account ID.
    selected_id: Signal<Option<String>>,
) -> impl IntoView {
    let currencies = crate::currency_ctx::use_currency_store();
    let include_descendants = crate::pages::accounts::rollup::use_include_descendants();
    let id = node.id.clone();
    let own = node.balance.clone();
    let has_postings = node.has_postings;
    let rollup = node.rollup.clone();
    let rollup_archived = node.rollup_archived.clone();

    let figure = Memo::new(move |_| {
        crate::pages::accounts::figure::row_figure(
            own.as_ref(),
            has_postings,
            &rollup,
            &rollup_archived,
            include_descendants.get(),
        )
    });
    let label = Memo::new(move |_| {
        figure.with(|f| {
            f.amount.as_ref().map_or_else(
                || "\u{2014}".to_owned(),
                |b| {
                    let meta = currencies.with(|known| {
                        crate::components::num::meta::display_meta_for(&b.currency_code, known)
                    });
                    bc_wasm::intl::format_compact(&b.value, &meta)
                },
            )
        })
    });
    let is_active = Signal::derive(move || selected_id.get().as_deref() == Some(id.as_str()));
    let path = format!("/accounts/{}", node.id);
    let store = crate::filter_ctx::use_filter_store();
    let closed_on = node.closed_on;
    let base_class = if closed_on.is_some() {
        format!("{} {}", style::row, style::row_closed)
    } else {
        style::row.to_owned()
    };

    view! {
        <A
            href=move || store.href(&path)
            // `try_get`: under `--cfg erase_components` an `attr:` closure on
            // a component outlives the component's owner and runs once more
            // after `is_active` is disposed.
            attr:class=move || {
                if is_active.try_get().unwrap_or(false) {
                    format!("{base_class} {}", style::row_active)
                } else {
                    base_class.clone()
                }
            }
        >
            <span class=style::row_label>
                <span class=style::row_name>{node.name.clone()}</span>
                {closed_on
                    .map(|d| {
                        view! { <span class=style::row_note>{format!("closed {d}")}</span> }
                    })}
                {move || {
                    figure
                        .with(|f| f.archived)
                        .then(|| view! { <span class=style::row_note>"includes archived"</span> })
                }}
            </span>
            <span class=move || {
                if figure.with(RowFigure::is_negative) { style::bal_neg } else { style::bal }
            }>
                {move || label.get()}
                {move || {
                    let extra = figure.with(|f| f.extra);
                    (extra > 0)
                        .then(|| {
                            let noun = if extra == 1 { "commodity" } else { "commodities" };
                            view! {
                                <span class=style::badge title=format!("+{extra} more {noun}")>
                                    {format!("+{extra}")}
                                </span>
                            }
                        })
                }}
            </span>
        </A>
    }
}

#[cfg(debug_assertions)]
pub mod qa;
