//! QA showcase for [`super::AccountsTable`] — mock accounts, no API calls.
//!
//! The set includes an asset with an acquisition record, so the acquisition
//! editor renders with values.

use bc_api::AccountDetail;
use bc_api::AccountType;
use bc_api::AcquisitionDto;
use bc_api::Amount;
use bc_api::DepreciationPolicyDto;
use bc_api::TagInfo;
use jiff::civil::date;
use leptos::prelude::*;
use rust_decimal::Decimal;

use super::AccountsTable;

/// Builds one mock account; `path` is the `" :: "`-joined display path and
/// the last segment is the name.
fn mock(
    id: &str,
    path: &str,
    parent: Option<&str>,
    account_type: AccountType,
    commodities: &[&str],
) -> AccountDetail {
    let name = path.rsplit(" :: ").next().unwrap_or(path);
    AccountDetail::builder()
        .id(id)
        .name(name)
        .path(path)
        .maybe_parent_id(parent.map(str::to_owned))
        .account_type(account_type)
        .commodity_codes(commodities.iter().map(|c| (*c).to_owned()).collect())
        .tags(vec![])
        .opened_on(date(2024, 1, 1))
        .event_count(0)
        .build()
}

/// Mock set: nested assets, an acquired asset, a closed account, an archived
/// account and an expense branch, listed out of tree order.
fn mock_accounts() -> Vec<AccountDetail> {
    let mut car = mock(
        "car",
        "Assets :: Car",
        Some("assets"),
        AccountType::Asset,
        &["AUD"],
    );
    car.acquisition = Some(
        AcquisitionDto::builder()
            .date(date(2024, 3, 1))
            .cost(Amount::new(Decimal::new(12_000, 0), "AUD"))
            .depreciation_policy(DepreciationPolicyDto::StraightLine {
                annual_rate: Decimal::new(20, 2),
            })
            .build(),
    );
    let mut closed = mock(
        "old",
        "Assets :: Bank :: Old",
        Some("bank"),
        AccountType::Asset,
        &["AUD"],
    );
    closed.closed_on = Some(date(2025, 6, 30));
    let mut archived = mock(
        "legacy",
        "Assets :: Bank :: Legacy",
        Some("bank"),
        AccountType::Asset,
        &["USD", "AUD"],
    );
    archived.closed_on = Some(date(2023, 12, 31));
    archived.archived = true;
    vec![
        car,
        mock(
            "food",
            "Expenses :: Food",
            Some("expenses"),
            AccountType::Expense,
            &[],
        ),
        closed,
        mock("expenses", "Expenses", None, AccountType::Expense, &[]),
        mock(
            "cheque",
            "Assets :: Bank :: Cheque",
            Some("bank"),
            AccountType::Asset,
            &["AUD"],
        ),
        archived,
        mock("assets", "Assets", None, AccountType::Asset, &[]),
        mock(
            "bank",
            "Assets :: Bank",
            Some("assets"),
            AccountType::Asset,
            &[],
        ),
    ]
}

/// Renders [`AccountsTable`] over the mock set, then over an empty list.
#[component]
pub fn AccountsPanelQa() -> impl IntoView {
    let all_tags = RwSignal::new(vec![
        TagInfo::new("t-joint", "joint"),
        TagInfo::new("t-work", "work"),
    ]);
    view! {
        <div style="padding:24px;max-width:960px">
            <AccountsTable details=mock_accounts() all_tags />
            <h2 style="font-family:var(--bc-font-mono);font-size:11px;color:var(--bc-ink-dim);\
            margin:24px 0 8px;">"Empty"</h2>
            <AccountsTable details=vec![] all_tags />
        </div>
    }
}
