//! QA showcase for [`super::TransactionRow`] — collapsed row plus the hybrid
//! expanded detail view across all perspectives and states.

use bc_api::AccountRef;
use bc_api::Amount;
use bc_api::AuditEntry;
use bc_api::CommodityInfo;
use bc_api::Cost;
use bc_api::Posting;
use bc_api::PostingAmount;
use bc_api::Quote;
use bc_api::Reconciliation;
use bc_api::TagInfo;
use bc_api::Transaction;
use bc_api::TransactionProvenance;
use leptos::prelude::*;
use rust_decimal::Decimal;

use super::DeleteGate;
use super::DetailSource;
use super::Headline;
use super::ReverseGate;
use super::RowPerspective;
use super::Saved;
use super::TransactionDetail;
use super::TransactionRow;
use super::posting_row::PostingsList;
use super::style;
use crate::components::transaction_row::edit_ctx::TxEditCtx;
use crate::components::transaction_row::editable::EditablePosting;
use crate::components::transaction_row::editable::EditableTransaction;
use crate::currency_ctx::CurrencyStore;
use crate::pending_warnings::SaveWarning;

/* ── helpers ─────────────────────────────────────────────────────────────── */

/// Wraps a fixed gate prop, so each gate state mounts without an RPC.
fn fixed<T>(value: T) -> Signal<T>
where
    T: Send + Sync + 'static,
{
    Signal::stored(value)
}

/// Builds a posting with a concrete amount in AUD minor units.
fn leg(id: &str, acct_id: &str, acct_name: &str, minor: i64) -> Posting {
    Posting::new(
        id,
        AccountRef::new(acct_id, acct_name),
        PostingAmount::Stored(Amount::new(Decimal::new(minor, 2), "AUD")),
        vec![],
        vec![],
        None,
        None,
    )
}

/// Builds a headline of one AUD amount in minor units, without a price.
fn aud(minor: i64) -> Headline {
    Headline {
        amounts: vec![Amount::new(Decimal::new(minor, 2), "AUD")],
        price: None,
    }
}

/// Builds an elided posting whose amount is derived to a single-commodity
/// residual of `residual_minor` cents (renders as ghost/inferred).
fn elided(id: &str, acct_id: &str, acct_name: &str, residual_minor: i64) -> Posting {
    Posting::new(
        id,
        AccountRef::new(acct_id, acct_name),
        PostingAmount::Derived(vec![Amount::new(Decimal::new(residual_minor, 2), "AUD")]),
        vec![],
        vec![],
        None,
        None,
    )
}

/// Assembles a transaction with sensible QA defaults.
fn tx(
    id: &str,
    payee: &str,
    description: &str,
    reconciliation: Reconciliation,
    tags: Vec<TagInfo>,
    postings: Vec<Posting>,
    balanced: bool,
) -> Transaction {
    let metadata = if payee.is_empty() {
        vec![]
    } else {
        vec![bc_api::MetaEntryDto::new(
            "payee",
            bc_api::MetaValueDto::Text(payee.to_owned()),
        )]
    };
    Transaction::new(
        id,
        jiff::civil::Date::constant(2026, 6, 1),
        description,
        metadata,
        reconciliation,
        tags,
        postings,
        vec![
            AuditEntry::new(
                jiff::Timestamp::UNIX_EPOCH,
                "import",
                "imported from statement.csv",
            ),
            AuditEntry::new(
                jiff::Timestamp::UNIX_EPOCH,
                "autocat",
                "auto-categorised by rule",
            ),
        ],
        balanced,
    )
}

/// Shared account list for QA — exercised by the `AccountPicker` in edit mode.
fn qa_accounts() -> Vec<AccountRef> {
    vec![
        AccountRef::new("checking", "Assets :: Checking"),
        AccountRef::new("groceries", "Expenses :: Groceries"),
        AccountRef::new("household", "Expenses :: Household"),
        AccountRef::new("misc", "Expenses :: Misc"),
        AccountRef::new("salary", "Income :: Salary"),
        AccountRef::new("insurance", "Expenses :: Insurance"),
        AccountRef::new("cash-usd", "Assets :: Cash :: USD"),
        AccountRef::new("brokerage", "Assets :: Brokerage"),
    ]
}

/// Served commodity set for QA — resolves the `AUD`/`USD` symbols and the
/// share-count formatting `AAPL` needs.
fn qa_currencies() -> Vec<CommodityInfo> {
    vec![
        CommodityInfo::new(
            "c-aud",
            "AUD",
            Some("A$".to_owned()),
            vec![],
            2,
            true,
            false,
        ),
        CommodityInfo::new(
            "c-usd",
            "USD",
            Some("US$".to_owned()),
            vec![],
            2,
            true,
            false,
        ),
        CommodityInfo::new("c-aapl", "AAPL", None, vec![], 0, false, true),
    ]
}

/// Shared tag list for QA — exercised by the `TagPicker` in edit mode.
fn qa_tags() -> Vec<TagInfo> {
    vec![
        TagInfo::new("tag-groceries", "groceries"),
        TagInfo::new("tag-shopping", "shopping"),
        TagInfo::new("tag-income", "income"),
        TagInfo::new("tag-insurance", "insurance"),
        TagInfo::new("tag-person-alice", "person:alice"),
    ]
}

/* ── transactions ─────────────────────────────────────────────────────────── */

/// A balanced two-posting transaction (Account perspective).
fn balanced_tx() -> Transaction {
    tx(
        "tx-balanced",
        "Coles",
        "POS purchase",
        Reconciliation::Reconciled,
        vec![TagInfo::new("tag-groceries", "groceries")],
        vec![
            leg("p-1", "checking", "Assets :: Checking", -4_200),
            leg("p-2", "groceries", "Expenses :: Groceries", 4_200),
        ],
        true,
    )
}

/// A reversal of [`balanced_tx`]: read-only postings, no Reverse button.
fn reversal_tx() -> Transaction {
    tx(
        "tx-reversal",
        "Coles",
        "Reversal of POS purchase",
        Reconciliation::Unreconciled,
        vec![TagInfo::new("tag-groceries", "groceries")],
        vec![
            leg("p-r1", "checking", "Assets :: Checking", 4_200),
            leg("p-r2", "groceries", "Expenses :: Groceries", -4_200),
        ],
        true,
    )
    .with_reverses(Some("tx-balanced".to_owned()))
}

/// A multi-posting split transaction.
fn split_tx() -> Transaction {
    tx(
        "tx-split",
        "Costco",
        "Mixed basket",
        Reconciliation::Reconciled,
        vec![TagInfo::new("tag-shopping", "shopping")],
        vec![
            leg("p-1", "checking", "Assets :: Checking", -12_000),
            leg("p-2", "groceries", "Expenses :: Groceries", 7_000),
            leg("p-3", "household", "Expenses :: Household", 5_000),
        ],
        true,
    )
}

/// A one-sided, unbalanced import (single concrete leg).
fn unbalanced_tx() -> Transaction {
    tx(
        "tx-unbalanced",
        "Unknown Merchant",
        "Pending import",
        Reconciliation::Unreconciled,
        vec![],
        vec![leg("p-1", "checking", "Assets :: Checking", -5_000)],
        false,
    )
}

/// A transaction with one concrete leg and one elided leg (ghost/inferred amount).
fn elided_tx() -> Transaction {
    tx(
        "tx-elided",
        "Salary",
        "Monthly pay",
        Reconciliation::Reconciled,
        vec![TagInfo::new("tag-income", "income")],
        vec![
            leg("p-1", "checking", "Assets :: Checking", 500_000),
            elided("p-2", "salary", "Income :: Salary", -500_000),
        ],
        true,
    )
}

/// A spread posting whose `spread_from` equals the transaction date.
///
/// The spread chip renders the arrow-only form `⤳ <until>` (same-start case).
fn spread_same_tx() -> Transaction {
    let mut spread = leg("p-1", "insurance", "Expenses :: Insurance", 30_000);
    spread.spread_from = Some(jiff::civil::Date::constant(2026, 6, 1));
    spread.spread_until = Some(jiff::civil::Date::constant(2026, 6, 30));
    spread.metadata = vec![bc_api::MetaEntryDto::new(
        "note",
        bc_api::MetaValueDto::Text("annual premium spread monthly".to_owned()),
    )];
    tx(
        "tx-spread-same",
        "ACME Insurance",
        "Annual premium",
        Reconciliation::Reconciled,
        vec![TagInfo::new("tag-insurance", "insurance")],
        vec![
            spread,
            leg("p-2", "checking", "Assets :: Checking", -30_000),
        ],
        true,
    )
}

/// A spread posting whose `spread_from` differs from the transaction date.
///
/// The spread chip renders both endpoints `<from> ⤳ <until>` (diff-start case).
fn spread_diff_tx() -> Transaction {
    let mut spread = leg("p-1", "insurance", "Expenses :: Insurance", 30_000);
    spread.spread_from = Some(jiff::civil::Date::constant(2026, 7, 1));
    spread.spread_until = Some(jiff::civil::Date::constant(2026, 12, 31));
    spread.metadata = vec![bc_api::MetaEntryDto::new(
        "note",
        bc_api::MetaValueDto::Text("deferred accrual from next month".to_owned()),
    )];
    tx(
        "tx-spread-diff",
        "ACME Insurance",
        "Deferred premium",
        Reconciliation::Unreconciled,
        vec![TagInfo::new("tag-insurance", "insurance")],
        vec![
            spread,
            leg("p-2", "checking", "Assets :: Checking", -30_000),
        ],
        true,
    )
}

/// A transaction where the first posting has a plain note (no spread).
fn note_tx() -> Transaction {
    let mut noted = leg("p-1", "groceries", "Expenses :: Groceries", 4_200);
    noted.metadata = vec![bc_api::MetaEntryDto::new(
        "note",
        bc_api::MetaValueDto::Text("organic produce only".to_owned()),
    )];
    tx(
        "tx-note",
        "Harris Farm",
        "Weekly groceries",
        Reconciliation::Unreconciled,
        vec![TagInfo::new("tag-groceries", "groceries")],
        vec![leg("p-2", "checking", "Assets :: Checking", -4_200), noted],
        true,
    )
}

/// A flagged transaction (warning glyph).
fn flagged_tx() -> Transaction {
    tx(
        "tx-flagged",
        "Flagged Merchant",
        "Needs review",
        Reconciliation::Flagged,
        vec![],
        vec![
            leg("p-1", "checking", "Assets :: Checking", -8_900),
            leg("p-2", "misc", "Expenses :: Misc", 8_900),
        ],
        true,
    )
}

/// A payee-less, description-less transaction (em-dash fallback).
fn nameless_tx() -> Transaction {
    tx(
        "tx-nameless",
        "",
        "",
        Reconciliation::Unreconciled,
        vec![],
        vec![
            leg("p-1", "checking", "Assets :: Checking", -1_500),
            leg("p-2", "misc", "Expenses :: Misc", 1_500),
        ],
        true,
    )
}

/// An FX purchase: 4.00 USD bought for 6.37 AUD, stated as a total price.
fn fx_tx() -> Transaction {
    let usd = Posting::new(
        "p-1",
        AccountRef::new("cash-usd", "Assets :: Cash :: USD"),
        PostingAmount::Stored(Amount::new(Decimal::new(400, 2), "USD")),
        vec![],
        vec![],
        None,
        None,
    )
    .with_price(Some(Quote::Total(Amount::new(Decimal::new(637, 2), "AUD"))));
    tx(
        "tx-fx",
        "FX top-up",
        "",
        Reconciliation::Unreconciled,
        vec![],
        vec![usd, leg("p-2", "checking", "Assets :: Checking", -637)],
        true,
    )
}

/// [`fx_tx`] seen from its USD account: the units over their price.
fn fx_headline() -> Headline {
    Headline {
        amounts: vec![Amount::new(Decimal::new(400, 2), "USD")],
        price: Some(Quote::Total(Amount::new(Decimal::new(637, 2), "AUD"))),
    }
}

/// [`lot_tx`] seen from the brokerage account.
fn lot_headline() -> Headline {
    Headline {
        amounts: vec![Amount::new(Decimal::TWO, "AAPL")],
        price: None,
    }
}

/// A lot purchase: 2 AAPL at A$105 each, dated and labelled.
fn lot_tx() -> Transaction {
    let shares = Posting::new(
        "p-1",
        AccountRef::new("brokerage", "Assets :: Brokerage"),
        PostingAmount::Stored(Amount::new(Decimal::TWO, "AAPL")),
        vec![],
        vec![],
        None,
        None,
    )
    .with_cost(Some(Cost::new(
        Quote::PerUnit(Amount::new(Decimal::new(10_500, 2), "AUD")),
        Some(jiff::civil::Date::constant(2024, 3, 1)),
        Some("lot-a".to_owned()),
    )));
    tx(
        "tx-lot",
        "Demo Broker",
        "Buy shares",
        Reconciliation::Unreconciled,
        vec![],
        vec![
            shares,
            leg("p-2", "checking", "Assets :: Checking", -21_000),
        ],
        true,
    )
}

/* ── showcase components ─────────────────────────────────────────────────── */

/// Renders the editable [`PostingsList`] against a seeded working buffer.
#[component]
pub fn PostingsListEditQa() -> impl IntoView {
    let seed = EditableTransaction {
        id: "tx-qa".to_owned(),
        date: "2026-06-01".to_owned(),
        description: "Editor showcase".to_owned(),
        metadata: crate::components::meta_editor::model::rows_from_entries(&[
            bc_api::MetaEntryDto::new(
                "payee",
                bc_api::MetaValueDto::Text("QA Merchant".to_owned()),
            ),
        ]),
        reconciliation: Reconciliation::Unreconciled,
        tags: vec![],
        postings: vec![
            EditablePosting {
                id: Some("p-1".to_owned()),
                uid: 0,
                account_id: "checking".to_owned(),
                account_name: "Assets :: Checking".to_owned(),
                amount: "-42.00".to_owned(),
                currency: "AUD".to_owned(),
                derived_residual: vec![],
                metadata: vec![],
                tags: vec![],
                spread_from: None,
                spread_until: None,
                cost: None,
                cost_error: None,
            },
            EditablePosting {
                id: Some("p-2".to_owned()),
                uid: 1,
                account_id: "groceries".to_owned(),
                account_name: "Expenses :: Groceries".to_owned(),
                amount: "42.00".to_owned(),
                currency: "AUD".to_owned(),
                derived_residual: vec![],
                metadata: vec![],
                tags: vec![],
                spread_from: None,
                spread_until: None,
                cost: None,
                cost_error: None,
            },
        ],
    };
    let ctx = TxEditCtx::new(seed, qa_accounts().into(), None);
    ctx.all_tags.set(qa_tags());
    provide_context(ctx.clone());
    view! {
        <div>
            <h3>"PostingsList — editable, two-posting seed"</h3>
            <PostingsList />
        </div>
    }
}

/// Renders expanded [`TransactionRow`] instances across all detail-view states.
///
/// The expanded detail follows the always-editable "M" layout:
///
/// 1. **PostingLine grid** — one row per posting; each has an account picker,
///    inline spread chip/editor, and a seamless amount field (ghost/italic for
///    the inferred leg).
/// 2. **Quiet balance line** — a single summary line below the postings
///    (`balances`, `balances — auto …`, or `unbalanced — Σ = …`).
/// 3. **Metamix bar** — date input, editable status pill cycling through
///    `Unreconciled / Flagged / Reconciled`, compact tag picker, and note field.
/// 4. **Savebar** — appears only when the working buffer is dirty.
///
/// Cases:
/// - Balanced 2-leg (Reconciled) — accounts + tags lists populated
/// - Unbalanced single-leg (Unreconciled) — balance line shows mismatch
/// - Spread same-start — chip renders `⤳ <until>` (spread_from == tx date)
/// - Spread diff-start — chip renders `<from> ⤳ <until>` (spread_from ≠ tx date)
/// - Note posting — inline note field in the posting extras row
/// - >2-leg split (Reconciled) — three posting rows
/// - Single elided leg (Reconciled) — ghost/inferred amount in the amount field
/// - Flagged — status pill renders in the warning (Flagged) state
/// - Priced leg (Unreconciled) — weight hint for a `@@` total price
/// - Costed leg (Unreconciled) — weight hint and the cost chip for a `{}` lot
/// - Reversal — "Reversal of" note, read-only postings, tags, fields and
///   date, and no Reverse button
/// - The delete and reverse gates, via [`ActionGatesQa`]
#[component]
#[expect(
    clippy::too_many_lines,
    reason = "one QA example per state of the detail"
)]
pub fn ExpandedDetailQa() -> impl IntoView {
    let account = |id: &str| RowPerspective::Account {
        account_ids: vec![id.to_owned()],
    };

    /* Pre-expanded signals (static true — not toggleable in QA). */
    let exp = || Signal::from(RwSignal::new(true));

    view! {
        <div style="container: txlist / inline-size">
            <h3>"Expanded — balanced 2-leg, Reconciled (accounts + tags populated)"</h3>
            <TransactionRow
                tx=balanced_tx()
                perspective=account("checking")
                headline=aud(-4_200)
                expanded=exp()
                accounts=qa_accounts()
                all_tags=qa_tags()
            />

            <h3>"Expanded — unbalanced single-leg, Unreconciled (balance mismatch)"</h3>
            <TransactionRow
                tx=unbalanced_tx()
                perspective=account("checking")
                headline=aud(-5_000)
                expanded=exp()
                accounts=qa_accounts()
                all_tags=qa_tags()
            />

            <h3>"Expanded — spread same-start (⤳ until chip)"</h3>
            <TransactionRow
                tx=spread_same_tx()
                perspective=account("insurance")
                headline=aud(30_000)
                expanded=exp()
                accounts=qa_accounts()
                all_tags=qa_tags()
            />

            <h3>"Expanded — spread diff-start (from ⤳ until chip)"</h3>
            <TransactionRow
                tx=spread_diff_tx()
                perspective=account("insurance")
                headline=aud(30_000)
                expanded=exp()
                accounts=qa_accounts()
                all_tags=qa_tags()
            />

            <h3>"Expanded — note posting (inline note field, no spread)"</h3>
            <TransactionRow
                tx=note_tx()
                perspective=account("checking")
                headline=aud(-4_200)
                expanded=exp()
                accounts=qa_accounts()
                all_tags=qa_tags()
            />

            <h3>"Expanded — >2-leg split, Reconciled (three posting rows)"</h3>
            <TransactionRow
                tx=split_tx()
                perspective=account("checking")
                headline=aud(-12_000)
                expanded=exp()
                accounts=qa_accounts()
                all_tags=qa_tags()
            />

            <h3>"Expanded — single elided leg, Reconciled (ghost inferred amount)"</h3>
            <TransactionRow
                tx=elided_tx()
                perspective=account("checking")
                headline=aud(500_000)
                expanded=exp()
                accounts=qa_accounts()
                all_tags=qa_tags()
            />

            <h3>"Expanded — Flagged (status pill in warning state)"</h3>
            <TransactionRow
                tx=flagged_tx()
                perspective=account("checking")
                headline=aud(-8_900)
                expanded=exp()
                accounts=qa_accounts()
                all_tags=qa_tags()
            />

            <h3>"Expanded — priced leg (weight hint, USD @@ AUD)"</h3>
            <TransactionRow
                tx=fx_tx()
                perspective=account("cash-usd")
                headline=fx_headline()
                expanded=exp()
                accounts=qa_accounts()
                all_tags=qa_tags()
            />

            <h3>"Expanded — costed leg (weight hint, cost chip)"</h3>
            <TransactionRow
                tx=lot_tx()
                perspective=account("brokerage")
                headline=lot_headline()
                expanded=exp()
                accounts=qa_accounts()
                all_tags=qa_tags()
            />

            <h3>"Expanded — reversal (read-only, links its original, no Reverse)"</h3>
            <TransactionRow
                tx=reversal_tx()
                perspective=account("checking")
                headline=aud(4_200)
                expanded=exp()
                accounts=qa_accounts()
                all_tags=qa_tags()
            />

            <ActionGatesQa />
            <DetailModesQa />
        </div>
    }
}

/// Renders the editor's draft mode and its warning band.
///
/// Cases:
/// - New mode seeded with `Assets :: Cash` — a blank seeded leg and a blank
///   leg, the save bar shown, no delete or reverse
/// - Existing mode with warnings — the band lists an anchored and an
///   unanchored warning, and the `Assets :: Checking` leg carries the mark
#[component]
pub fn DetailModesQa() -> impl IntoView {
    let cash = AccountRef::new("cash", "Assets :: Cash");
    let mut accounts = qa_accounts();
    accounts.push(cash.clone());
    let accounts = StoredValue::new(accounts);
    let draft = StoredValue::new(EditableTransaction::new_draft(
        Some(&cash),
        "AUD",
        jiff::civil::Date::constant(2026, 6, 1),
    ));
    let on_created = Callback::new(|created: Saved| {
        leptos::logging::log!("QA draft created: {created:?}");
    });
    let warnings = StoredValue::new(vec![
        SaveWarning {
            account_id: Some("checking".to_owned()),
            message: "Assets:Checking is dated 2026-06-01 but the account closed on 2026-05-31"
                .to_owned(),
        },
        SaveWarning {
            account_id: None,
            message: "unbalanced by A$1.00".to_owned(),
        },
    ]);
    // Each detail provides its own `TxEditCtx`; a closure gives each one an
    // owner of its own, as the register's expanded row does.
    view! {
        <h3>"New — seeded with Assets :: Cash"</h3>
        {move || {
            view! {
                <TransactionDetail
                    source=DetailSource::New(draft.get_value())
                    on_created=on_created
                    accounts=accounts.get_value()
                    all_tags=qa_tags()
                />
            }
        }}

        <h3>"Existing — warning band, one anchored and one unanchored warning"</h3>
        {move || {
            view! {
                <TransactionDetail
                    source=DetailSource::Existing(Signal::stored(balanced_tx()))
                    accounts=qa_accounts()
                    all_tags=qa_tags()
                    warnings=warnings.get_value()
                />
            }
        }}
    }
}

/// Renders the detail's delete and reverse gates with fixed props.
///
/// Cases:
/// - Delete gate, hand entry — single Delete button
/// - Delete gate, imported and reconciled — both re-import choices and the
///   reconciled warning
/// - Reverse gate, checking — pending headline, Reverse disabled
/// - Reverse gate, already reversed — the earlier-reversal warning
/// - Reverse gate, check failed — the unchecked warning, Reverse enabled
#[component]
pub fn ActionGatesQa() -> impl IntoView {
    view! {
        <h3>"Delete gate — hand entry (single Delete)"</h3>
        <div class=style::actions_row>
            <DeleteGate
                provenance=fixed(Some(Ok(TransactionProvenance::new(0, vec![]))))
                reconciled=fixed(false)
                dirty=fixed(false)
                acting=fixed(false)
                on_confirm=Callback::new(|_| {})
                on_cancel=Callback::new(|()| {})
            />
        </div>

        <h3>"Delete gate — imported and reconciled (both choices, warning)"</h3>
        <div class=style::actions_row>
            <DeleteGate
                provenance=fixed(
                    Some(Ok(TransactionProvenance::new(2, vec!["Assets:Checking".to_owned()]))),
                )
                reconciled=fixed(true)
                dirty=fixed(false)
                acting=fixed(false)
                on_confirm=Callback::new(|_| {})
                on_cancel=Callback::new(|()| {})
            />
        </div>

        <h3>"Reverse gate — checking (Reverse disabled)"</h3>
        <div class=style::actions_row>
            <ReverseGate
                date=jiff::civil::date(2026, 3, 14)
                reversal_check=fixed(None)
                dirty=fixed(false)
                acting=fixed(false)
                on_confirm=Callback::new(|()| {})
                on_cancel=Callback::new(|()| {})
            />
        </div>

        <h3>"Reverse gate — already reversed (warning)"</h3>
        <div class=style::actions_row>
            <ReverseGate
                date=jiff::civil::date(2026, 3, 14)
                reversal_check=fixed(Some(Ok(true)))
                dirty=fixed(false)
                acting=fixed(false)
                on_confirm=Callback::new(|()| {})
                on_cancel=Callback::new(|()| {})
            />
        </div>

        <h3>"Reverse gate — check failed (warning, Reverse enabled)"</h3>
        <div class=style::actions_row>
            <ReverseGate
                date=jiff::civil::date(2026, 3, 14)
                reversal_check=fixed(Some(Err(())))
                dirty=fixed(false)
                acting=fixed(false)
                on_confirm=Callback::new(|()| {})
                on_cancel=Callback::new(|()| {})
            />
        </div>
    }
}

/// Renders [`TransactionRow`] across perspectives and states for inspection.
///
/// Covers the Account perspective (balanced, split, unbalanced, single-elided,
/// priced, costed), the Budget perspective (headline from core's
/// contribution), flagged and unreconciled glyphs, and
/// a payee/description-less em-dash row. Also renders all expanded-detail
/// states via [`ExpandedDetailQa`].
#[component]
pub fn TransactionRowQa() -> impl IntoView {
    provide_context(CurrencyStore(RwSignal::new(qa_currencies())));
    let account = |id: &str| RowPerspective::Account {
        account_ids: vec![id.to_owned()],
    };
    view! {
        <div style="container: txlist / inline-size">
            <PostingsListEditQa />
            <h3>"Account — balanced 2-posting"</h3>
            <TransactionRow tx=balanced_tx() perspective=account("checking") headline=aud(-4_200) />

            <h3>"Account — multi-posting split"</h3>
            <TransactionRow tx=split_tx() perspective=account("checking") headline=aud(-12_000) />

            <h3>"Account — one-sided unbalanced"</h3>
            <TransactionRow
                tx=unbalanced_tx()
                perspective=account("checking")
                headline=aud(-5_000)
            />

            <h3>"Account — single elided leg (auto)"</h3>
            <TransactionRow tx=elided_tx() perspective=account("checking") headline=aud(500_000) />

            <h3>"Budget — counted posting with core's contribution"</h3>
            <TransactionRow
                tx=balanced_tx()
                perspective=RowPerspective::Budget {
                    counted: vec!["p-2".to_owned()],
                }
                headline=aud(4_200)
            />

            <h3>"Flagged"</h3>
            <TransactionRow tx=flagged_tx() perspective=account("checking") headline=aud(-8_900) />

            <h3>"Unreconciled"</h3>
            <TransactionRow
                tx=unbalanced_tx()
                perspective=account("checking")
                headline=aud(-5_000)
            />

            <h3>"Payee-less + description-less (em-dash)"</h3>
            <TransactionRow tx=nameless_tx() perspective=account("checking") headline=aud(-1_500) />

            <h3>"Account — priced leg (USD @@ AUD)"</h3>
            <TransactionRow tx=fx_tx() perspective=account("cash-usd") headline=fx_headline() />

            <h3>"Account — costed leg (AAPL {AUD})"</h3>
            <TransactionRow tx=lot_tx() perspective=account("brokerage") headline=lot_headline() />

            <h3>"Rolled-up — priced leg seen from both accounts (AUD and USD lines)"</h3>
            <TransactionRow
                tx=fx_tx()
                perspective=RowPerspective::Account {
                    account_ids: vec!["checking".to_owned(), "cash-usd".to_owned()],
                }
                headline=Headline {
                    amounts: vec![
                        Amount::new(Decimal::new(400, 2), "USD"),
                        Amount::new(Decimal::new(-637, 2), "AUD"),
                    ],
                    price: None,
                }
            />
            <ExpandedDetailQa />
        </div>
    }
}
