//! Monetary value formatting and component.

use core::cmp::Ordering;

use bc_api::Amount;
use leptos::prelude::*;
use rust_decimal::Decimal;
use stylance::import_style;

use crate::components::num::meta::DisplayMeta;
use crate::components::num::meta::display_sign;

/// Pure display-metadata resolution — native-testable.
pub mod meta;

import_style!(style, "num.module.scss");

// MARK: Formatting

/// How [`format_with_symbol`] writes the magnitude.
#[derive(Clone, Copy)]
enum Notation {
    /// Full precision at the currency's minor-unit digits (`A$43,210.00`).
    Standard,
    /// Locale-abbreviated to three significant figures, never finer than the
    /// minor unit (`A$43.2K`).
    Compact,
}

/// Formats `value` with locale-aware grouping and currency symbol,
/// using the browser's `Intl.NumberFormat` API.
///
/// `value`'s magnitude is formatted; the sign prefix is added by
/// [`format_amount`].
#[cfg(target_arch = "wasm32")]
fn format_with_symbol(value: &Decimal, meta: &DisplayMeta, notation: Notation) -> String {
    use js_sys::Array;
    use js_sys::Intl::NumberFormat;
    use js_sys::Object;
    use js_sys::Reflect;
    use rust_decimal::prelude::ToPrimitive as _;
    use web_sys::wasm_bindgen::JsValue;

    let abs = value.abs();
    let mut abs_scaled = abs;
    abs_scaled.rescale(u32::from(meta.decimals));
    let js_value = JsValue::from_f64(abs.to_f64().unwrap_or(0.0_f64));
    let d = JsValue::from_f64(f64::from(meta.decimals));

    let options = Object::new();
    if meta.is_iso {
        drop(Reflect::set(
            &options,
            &JsValue::from_str("style"),
            &JsValue::from_str("currency"),
        ));
        drop(Reflect::set(
            &options,
            &JsValue::from_str("currency"),
            &JsValue::from_str(&meta.code),
        ));
    } else {
        drop(Reflect::set(
            &options,
            &JsValue::from_str("style"),
            &JsValue::from_str("decimal"),
        ));
    }
    let set =
        |key: &str, option: &JsValue| drop(Reflect::set(&options, &JsValue::from_str(key), option));
    match notation {
        Notation::Standard => {
            set("minimumFractionDigits", &d);
            set("maximumFractionDigits", &d);
        }
        Notation::Compact => {
            // `lessPrecision` applies whichever limit is coarser, so a figure
            // keeps three significant digits but never shows sub-cent detail.
            set("notation", &JsValue::from_str("compact"));
            set("maximumSignificantDigits", &JsValue::from_f64(3.0_f64));
            set("maximumFractionDigits", &d);
            set("roundingPriority", &JsValue::from_str("lessPrecision"));
        }
    }

    let fmt = NumberFormat::new(&Array::new(), &options);
    let output = fmt
        .format()
        .call1(&JsValue::NULL, &js_value)
        .ok()
        .and_then(|v| v.as_string())
        .unwrap_or_else(|| {
            let decimal = abs_scaled.to_string();
            if meta.symbol_after {
                format!("{decimal}\u{00a0}{}", meta.symbol)
            } else {
                format!("{}{decimal}", meta.symbol)
            }
        });

    if meta.is_iso {
        output
    } else if meta.symbol_after {
        format!("{output}\u{00a0}{}", meta.symbol)
    } else {
        format!("{}{output}", meta.symbol)
    }
}

/// Formats `value` with its symbol, marking negatives with U+2212 and positives with `+` when `plus`.
///
/// The sign is read after rounding to the display precision, so a value that
/// shows as zero carries none. Compact rounding drops only significant digits
/// beyond the minor unit, so it shows zero exactly when the minor unit does.
fn signed(value: &Decimal, meta: &DisplayMeta, plus: bool, notation: Notation) -> String {
    let formatted = format_with_symbol(value, meta, notation);
    match display_sign(value, meta.decimals) {
        Ordering::Greater if plus => format!("+{formatted}"),
        Ordering::Less => format!("\u{2212}{formatted}"),
        Ordering::Greater | Ordering::Equal => formatted,
    }
}

/// Formats `value` according to `currency`.
///
/// Sign convention:
/// - Positive: `+` prefix (e.g. `+$1,234.56`)
/// - Negative: `−` prefix using U+2212 MINUS SIGN (e.g. `−$1,234.56`)
/// - Zero: no sign (e.g. `$0.00`)
///
/// Grouping separators, decimal separators, and symbol placement are
/// determined by the browser locale via `Intl.NumberFormat`.
///
/// Fraction digits are driven from the currency's canonical `decimals` field, not the value's
/// intrinsic scale. For compact display that abbreviates thousands, see [`format_compact`].
#[must_use = "returns the formatted amount without displaying it"]
#[inline]
pub fn format_amount(value: &Decimal, meta: &DisplayMeta) -> String {
    signed(value, meta, true, Notation::Standard)
}

/// Formats `value` like [`format_amount`], abbreviated for a narrow column.
///
/// Keeps three significant figures, rounded, with the locale's compact
/// suffix (`+A$685`, `+A$43.2K`, `−A$1.25M`), and never shows digits finer
/// than the currency's minor unit.
#[must_use = "returns the abbreviated amount without displaying it"]
#[inline]
pub fn format_compact(value: &Decimal, meta: &DisplayMeta) -> String {
    signed(value, meta, true, Notation::Compact)
}

/// Formats `value` like [`format_amount`], but with no `+` on positives.
///
/// Used for every amount on the budget page, the dashboard flow cards and the
/// sparkline tooltip.
/// A target's sign is its orientation, and every other budget amount reads
/// against a target, so a `+` would say nothing; the flow cards carry their
/// direction in the label. Only negatives are marked, with U+2212.
#[must_use = "returns the formatted amount with no `+` on positives"]
#[inline]
pub fn format_unsigned_positive(value: &Decimal, meta: &DisplayMeta) -> String {
    signed(value, meta, false, Notation::Standard)
}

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
