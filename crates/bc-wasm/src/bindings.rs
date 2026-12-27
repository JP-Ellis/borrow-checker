//! The functions TypeScript calls: conversions around the pure modules.
//!
//! A type of the API contract crosses as its JSON value, and `contract.ts`
//! declares it. A decimal or a date crosses as a string. An expected failure
//! is part of the returned value; a thrown error means the caller broke the
//! declared type.

use core::cmp::Ordering;

use bc_api::Amount;
use bc_api::CommodityInfo;
use bc_api::Period;
use jiff::civil::Date;
use rust_decimal::Decimal;
use serde::Serialize;
use tsify::JsValueSerdeExt as _;
use tsify::Ts;
use tsify::Tsify;
use wasm_bindgen::JsError;
use wasm_bindgen::JsValue;
use wasm_bindgen::prelude::wasm_bindgen;

use crate::intl;
use crate::intl::Notation;
use crate::money;
use crate::money::DisplayMeta;
use crate::period;

/// The contract types the signatures below name.
#[wasm_bindgen(typescript_custom_section)]
const CONTRACT_TYPES: &str = r#"import type {
  Amount,
  CommodityInfo,
  DecimalString,
  IsoDate,
  Period,
} from "../api/generated/contract.ts";"#;

/// What an amount field's text reads as.
#[derive(Debug, Serialize, Tsify)]
#[serde(untagged)]
pub enum ParsedAmount {
    /// The text is an amount.
    Parsed {
        /// The amount, in the currency its marker names.
        #[tsify(type = "Amount")]
        amount: Amount,
    },
    /// The text is not an amount.
    Failed {
        /// The reason, worded for the user.
        error: String,
    },
}

/// A half-open range of dates.
#[derive(Debug, Serialize, Tsify)]
pub struct DateRange {
    /// The first day.
    #[tsify(type = "IsoDate")]
    start: Date,
    /// The day after the last.
    #[tsify(type = "IsoDate")]
    until: Date,
}

// MARK: Conversions

/// Reads a `DecimalString`.
fn decimal(text: &str) -> Result<Decimal, JsError> {
    text.parse()
        .map_err(|e| JsError::new(&format!("'{text}' is not a decimal: {e}")))
}

/// Reads an `IsoDate`.
fn date(text: &str) -> Result<Date, JsError> {
    text.parse()
        .map_err(|e| JsError::new(&format!("'{text}' is not a date: {e}")))
}

/// An ordering as the `-1`, `0` or `1` a JavaScript comparison returns.
fn sign(ordering: Ordering) -> i8 {
    match ordering {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }
}

// MARK: Money

/// Formats an amount for the browser's locale, with its symbol and sign.
///
/// `meta` gives the symbol and the digits; the amount's own code is not read.
#[wasm_bindgen(js_name = formatAmount)]
pub fn format_amount(
    #[wasm_bindgen(unchecked_param_type = "Amount")] amount: &JsValue,
    meta: &Ts<DisplayMeta>,
    notation: &Ts<Notation>,
) -> Result<String, JsError> {
    let parsed = amount.into_serde::<Amount>()?;
    Ok(intl::format_as(
        &parsed.value,
        &meta.to_rust()?,
        notation.to_rust()?,
    ))
}

/// The sign `value` shows once rounded to `decimals` places.
#[wasm_bindgen(js_name = displaySign, unchecked_return_type = "-1 | 0 | 1")]
pub fn display_sign(
    #[wasm_bindgen(unchecked_param_type = "DecimalString")] value: &str,
    decimals: u8,
) -> Result<i8, JsError> {
    Ok(sign(money::display_sign(&decimal(value)?, decimals)))
}

/// Compares two decimals by value, for use in a sort.
#[wasm_bindgen(js_name = compareDecimals, unchecked_return_type = "-1 | 0 | 1")]
pub fn compare_decimals(
    #[wasm_bindgen(unchecked_param_type = "DecimalString")] a: &str,
    #[wasm_bindgen(unchecked_param_type = "DecimalString")] b: &str,
) -> Result<i8, JsError> {
    Ok(sign(decimal(a)?.cmp(&decimal(b)?)))
}

/// A ratio as a whole percentage, or an en dash for `null`.
#[wasm_bindgen(js_name = formatPercent)]
pub fn format_percent(
    #[wasm_bindgen(unchecked_param_type = "DecimalString | null")] ratio: Option<String>,
) -> Result<String, JsError> {
    let parsed = ratio.map(|text| decimal(&text)).transpose()?;
    Ok(money::format_percent(parsed))
}

/// `part / whole` as a number, for a CSS width or position only.
///
/// `null` when `whole` is zero or the ratio is out of range.
#[wasm_bindgen(unchecked_return_type = "number | null")]
pub fn fraction(
    #[wasm_bindgen(unchecked_param_type = "DecimalString")] part: &str,
    #[wasm_bindgen(unchecked_param_type = "DecimalString")] whole: &str,
) -> Result<JsValue, JsError> {
    let ratio = money::fraction(decimal(part)?, decimal(whole)?);
    Ok(ratio.map_or(JsValue::NULL, JsValue::from_f64))
}

/// Parses the text of an amount field, whose number may be an expression.
///
/// Text with no currency marker takes `defaultCode`, or fails when that is
/// `null`.
#[wasm_bindgen(js_name = parseAmount)]
#[expect(
    clippy::needless_pass_by_value,
    reason = "wasm-bindgen passes an optional string by value"
)]
pub fn parse_amount(
    text: &str,
    #[wasm_bindgen(js_name = defaultCode, unchecked_param_type = "string | null")]
    default_code: Option<String>,
    #[wasm_bindgen(unchecked_param_type = "readonly CommodityInfo[]")] currencies: &JsValue,
) -> Result<Ts<ParsedAmount>, JsError> {
    let known = currencies.into_serde::<Vec<CommodityInfo>>()?;
    let parsed = match money::parse_amount(text, default_code.as_deref(), &known) {
        Ok(amount) => ParsedAmount::Parsed { amount },
        Err(error) => ParsedAmount::Failed { error },
    };
    Ok(parsed.into_ts()?)
}

// MARK: Periods

/// The window of `period` that contains `date`.
#[wasm_bindgen(js_name = periodWindow)]
pub fn period_window(
    #[wasm_bindgen(unchecked_param_type = "Period")] period: &JsValue,
    #[wasm_bindgen(js_name = date, unchecked_param_type = "IsoDate")] on: &str,
) -> Result<Ts<DateRange>, JsError> {
    let (start, until) = period.into_serde::<Period>()?.range_containing(date(on)?);
    Ok(DateRange { start, until }.into_ts()?)
}

/// The start of the window after the one at `start`, or before it.
#[wasm_bindgen(js_name = stepWindow, unchecked_return_type = "IsoDate")]
pub fn step_window(
    #[wasm_bindgen(unchecked_param_type = "Period")] period: &JsValue,
    #[wasm_bindgen(unchecked_param_type = "IsoDate")] start: &str,
    forward: bool,
) -> Result<String, JsError> {
    let granularity = period.into_serde::<Period>()?;
    Ok(period::step_window(&granularity, date(start)?, forward).to_string())
}

/// The label of the window at `start`, such as `June 2026`.
#[wasm_bindgen(js_name = windowLabel)]
pub fn window_label(
    #[wasm_bindgen(unchecked_param_type = "Period")] period: &JsValue,
    #[wasm_bindgen(unchecked_param_type = "IsoDate")] start: &str,
) -> Result<String, JsError> {
    let granularity = period.into_serde::<Period>()?;
    Ok(period::window_label(&granularity, date(start)?))
}
