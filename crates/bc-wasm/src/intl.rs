//! Money formatting through the browser's `Intl.NumberFormat`.

use core::cmp::Ordering;

use js_sys::Array;
use js_sys::Intl::NumberFormat;
use js_sys::Object;
use js_sys::Reflect;
use rust_decimal::Decimal;
use serde::Deserialize;
use tsify::Tsify;
use wasm_bindgen::JsValue;

use crate::money::DisplayMeta;
use crate::money::display_sign;

/// How an amount is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Tsify)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Notation {
    /// Every minor-unit digit, with `+` on a positive (`+A$43,210.00`).
    Standard,
    /// Abbreviated to three significant figures, never finer than the minor
    /// unit (`+A$43.2K`).
    Compact,
    /// Every minor-unit digit, with no `+` on a positive (`A$43,210.00`).
    Magnitude,
}

/// Formats `value` with locale-aware grouping and currency symbol,
/// using the browser's `Intl.NumberFormat` API.
///
/// `value`'s magnitude is formatted; the sign prefix is added by
/// [`format_amount`].
fn format_with_symbol(value: &Decimal, meta: &DisplayMeta, notation: Notation) -> String {
    let abs = value.abs();
    let mut abs_scaled = abs;
    abs_scaled.rescale(u32::from(meta.decimals));
    // `Intl` formats a decimal string exactly; a JS number would round a long
    // amount.
    let js_value = JsValue::from_str(&abs.to_string());
    let d = JsValue::from_f64(f64::from(meta.decimals));

    // `Intl` throws on a currency code that is not three ASCII letters.
    let currency_style =
        meta.is_iso && meta.code.len() == 3 && meta.code.bytes().all(|b| b.is_ascii_alphabetic());
    let options = Object::new();
    if currency_style {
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
        Notation::Standard | Notation::Magnitude => {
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

    if currency_style {
        output
    } else if meta.symbol_after {
        format!("{output}\u{00a0}{}", meta.symbol)
    } else {
        format!("{}{output}", meta.symbol)
    }
}

/// Formats `value` with its symbol and sign, as `notation` writes it.
///
/// A negative is marked with U+2212.
///
/// The sign is read after rounding to the display precision, so a value that
/// shows as zero carries none. Compact rounding drops only significant digits
/// beyond the minor unit, so it shows zero exactly when the minor unit does.
#[must_use = "returns the formatted amount without displaying it"]
pub fn format_as(value: &Decimal, meta: &DisplayMeta, notation: Notation) -> String {
    let formatted = format_with_symbol(value, meta, notation);
    match display_sign(value, meta.decimals) {
        Ordering::Greater if notation != Notation::Magnitude => format!("+{formatted}"),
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
pub fn format_amount(value: &Decimal, meta: &DisplayMeta) -> String {
    format_as(value, meta, Notation::Standard)
}

/// Formats `value` like [`format_amount`], abbreviated for a narrow column.
///
/// Keeps three significant figures, rounded, with the locale's compact
/// suffix (`+A$685`, `+A$43.2K`, `−A$1.25M`), and never shows digits finer
/// than the currency's minor unit.
#[must_use = "returns the abbreviated amount without displaying it"]
pub fn format_compact(value: &Decimal, meta: &DisplayMeta) -> String {
    format_as(value, meta, Notation::Compact)
}

/// Formats `value` like [`format_amount`], but with no `+` on positives.
///
/// Used for every amount on the budget page, the dashboard flow cards and the
/// sparkline tooltip.
/// A target's sign is its orientation, and every other budget amount reads
/// against a target, so a `+` would say nothing; the flow cards carry their
/// direction in the label. Only negatives are marked, with U+2212.
#[must_use = "returns the formatted amount with no `+` on positives"]
pub fn format_unsigned_positive(value: &Decimal, meta: &DisplayMeta) -> String {
    format_as(value, meta, Notation::Magnitude)
}
