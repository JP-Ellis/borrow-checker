//! Monetary value component.

use core::cmp::Ordering;

use bc_api::Amount;
use bc_wasm::intl::format_amount;
use leptos::prelude::*;
use rust_decimal::Decimal;
use stylance::import_style;

/// Pure display-metadata resolution — native-testable.
pub mod meta;

import_style!(style, "num.module.scss");

// MARK: Component

/// Renders a monetary amount as a formatted, coloured string.
///
/// Positive values are coloured `good`, negative `bad`, zero neutral `ink`.
/// Uses Fira Code with tabular figures and U+2212 for the minus sign.
/// Grouping and symbol placement follow the browser locale via `Intl.NumberFormat`.
///
/// # Arguments
///
/// * `money` - Amount and currency code, resolved reactively against the
///   app-level [`crate::currency_ctx`] currency store. Unknown codes fall
///   back to sane defaults (see [`meta::display_meta_for`]).
#[component]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Leptos component props require owned types"
)]
pub fn Num(
    /// Monetary value (amount + currency code).
    money: Amount,
) -> impl IntoView {
    let currencies = crate::currency_ctx::use_currency_store();
    let value = money.value;
    let code = money.currency_code.clone();

    let tone = match value.cmp(&Decimal::ZERO) {
        Ordering::Greater => style::positive,
        Ordering::Less => style::negative,
        Ordering::Equal => style::neutral,
    };
    let class = format!("{} {}", style::num, tone);

    let text = move || {
        let meta = crate::components::num::meta::display_meta_for(&code, &currencies.get());
        format_amount(&value, &meta)
    };

    view! { <span class=class>{text}</span> }
}

#[cfg(debug_assertions)]
pub mod qa;
