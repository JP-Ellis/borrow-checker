//! QA page for [`super::AccountSidebar`].

use std::collections::HashSet;

use bc_api::AccountNode;
use bc_api::AccountType;
use bc_api::Amount;
use bc_api::TagInfo;
use jiff::civil::date;
use leptos::prelude::*;
use rust_decimal::Decimal;

use super::AccountSidebar;
use crate::pages::accounts::rollup::IncludeDescendants;

/// Returns sample account nodes for the QA showcase.
fn sample_accounts() -> Vec<AccountNode> {
    vec![
        AccountNode::new(
            "cb-smart-access",
            "Smart Access",
            Some("4421"),
            Some(Amount::new(Decimal::new(421_842, 2), "AUD")),
            Some("commbank"),
            AccountType::Asset,
            vec![
                TagInfo::new("t-institution-commbank", "institution:commbank"),
                TagInfo::new("t-type-transactional", "type:transactional"),
            ],
            None,
            None,
        ),
        AccountNode::new(
            "commbank",
            "Bank",
            None::<&str>,
            Some(Amount::new(Decimal::new(6_421_000, 2), "AUD")),
            None::<&str>,
            AccountType::Asset,
            vec![],
            None,
            None,
        )
        .with_rollup(vec![
            Amount::new(Decimal::new(6_842_842, 2), "AUD"),
            Amount::new(Decimal::new(120_000, 2), "USD"),
        ])
        .with_rollup_archived(vec!["AUD".to_owned()]),
        AccountNode::new(
            "amex-platinum",
            "Amex Platinum",
            Some("9001"),
            Some(Amount::new(Decimal::new(-244_000, 2), "AUD")),
            None::<&str>,
            AccountType::Liability,
            vec![TagInfo::new("t-type-credit", "type:credit")],
            None,
            None,
        ),
        AccountNode::new(
            "old-saver",
            "Old Saver",
            None::<&str>,
            None,
            None::<&str>,
            AccountType::Asset,
            vec![],
            None,
            Some(date(2026, 6, 30)),
        ),
    ]
}

/// Returns one top-level account per sidebar figure case.
///
/// Each own balance matches its roll-up, so the figures read the same with
/// the rollup on and off.
fn figure_accounts() -> Vec<AccountNode> {
    let node = |id: &str, name: &str, ty: AccountType, cents: i64, has_postings: bool| {
        let amount = Amount::new(Decimal::new(cents, 2), "AUD");
        let rollup = if has_postings {
            vec![amount.clone()]
        } else {
            vec![]
        };
        AccountNode::new(
            id,
            name,
            None::<&str>,
            Some(amount),
            None::<&str>,
            ty,
            vec![],
            None,
            None,
        )
        .with_rollup(rollup)
        .with_has_postings(has_postings)
    };
    vec![
        node("petty-cash", "Petty Cash", AccountType::Asset, 68_532, true),
        node(
            "term-deposit",
            "Term Deposit",
            AccountType::Asset,
            4_321_000,
            true,
        ),
        node("coin-jar", "Coin Jar", AccountType::Asset, 42, true),
        node("clearing", "Clearing", AccountType::Asset, 0, true),
        node("unused-saver", "Unused Saver", AccountType::Asset, 0, false),
        node(
            "home-loan",
            "Home Loan",
            AccountType::Liability,
            -125_000_000,
            true,
        ),
    ]
}

/// Renders [`AccountSidebar`] over [`figure_accounts`] with the rollup off.
#[component]
fn OwnFiguresSidebar() -> impl IntoView {
    provide_context(IncludeDescendants(RwSignal::new(false)));
    view! {
        <AccountSidebar
            nodes=figure_accounts()
            selected_id=Signal::stored(None)
            collapsed=signal(false).0
            expanded=RwSignal::new(HashSet::new())
        />
    }
}

/// Renders [`AccountSidebar`] in expanded and collapsed states, and its
/// figure cases with the rollup on and off.
#[component]
pub fn AccountSidebarQa() -> impl IntoView {
    let selected_id: RwSignal<Option<String>> = RwSignal::new(Some("cb-smart-access".to_owned()));
    let (collapsed, _set_collapsed) = signal(false);
    let (collapsed_true, _set_collapsed_true) = signal(true);

    view! {
        <div style="display:flex;flex-wrap:wrap;gap:32px;padding:24px">

            <div>
                <p style="font-size:11px;color:var(--bc-ink-mute);margin-bottom:8px;">
                    "expanded — full tree"
                </p>
                <div style="width:200px;border:1px solid var(--bc-border)">
                    <AccountSidebar
                        nodes=sample_accounts()
                        selected_id=selected_id.read_only().into()
                        collapsed=collapsed
                        expanded=RwSignal::new(HashSet::new())
                    />
                </div>
            </div>

            <div>
                <p style="font-size:11px;color:var(--bc-ink-mute);margin-bottom:8px;">
                    "collapsed — dot rail"
                </p>
                <div style="width:48px;border:1px solid var(--bc-border)">
                    <AccountSidebar
                        nodes=sample_accounts()
                        selected_id=selected_id.read_only().into()
                        collapsed=collapsed_true
                        expanded=RwSignal::new(HashSet::new())
                    />
                </div>
            </div>

            <section aria-label="figures, sub-accounts on">
                <p style="font-size:11px;color:var(--bc-ink-mute);margin-bottom:8px;">
                    "figures — sub-accounts on"
                </p>
                <div style="width:200px;border:1px solid var(--bc-border)">
                    <AccountSidebar
                        nodes=figure_accounts()
                        selected_id=Signal::stored(None)
                        collapsed=collapsed
                        expanded=RwSignal::new(HashSet::new())
                    />
                </div>
            </section>

            <section aria-label="figures, sub-accounts off">
                <p style="font-size:11px;color:var(--bc-ink-mute);margin-bottom:8px;">
                    "figures — sub-accounts off"
                </p>
                <div style="width:200px;border:1px solid var(--bc-border)">
                    <OwnFiguresSidebar />
                </div>
            </section>

        </div>
    }
}
