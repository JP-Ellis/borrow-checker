//! Finds numbers in a config document that JSON storage would change.
//!
//! A config is stored as JSON whose numbers are 64-bit integers or floats. A
//! longer number would come back with other digits.

use std::collections::BTreeMap;

use serde_json::value::RawValue;
use toml::de::DeValue;

/// Finds the key of a number in a JSON document that would change.
///
/// # Arguments
///
/// * `key` - The key `value` belongs to.
/// * `value` - A valid JSON value.
///
/// # Returns
///
/// The nearest key above the first such number, or `None` if every number is
/// safe.
pub(super) fn changed_in_json(key: &str, value: &RawValue) -> Option<String> {
    let text = value.get();
    if let Ok(fields) = serde_json::from_str::<BTreeMap<String, &RawValue>>(text) {
        return fields
            .iter()
            .find_map(|(name, field)| changed_in_json(name, field));
    }
    if let Ok(items) = serde_json::from_str::<Vec<&RawValue>>(text) {
        return items.iter().find_map(|item| changed_in_json(key, item));
    }
    let is_number = text.starts_with(|c: char| c == '-' || c.is_ascii_digit());
    (is_number && !survives(text, text)).then(|| key.to_owned())
}

/// Finds the key of a number in a TOML document that would change.
///
/// Only a float can: TOML refuses an integer that does not fit.
///
/// # Arguments
///
/// * `key` - The key `value` belongs to.
/// * `value` - A parsed TOML value.
///
/// # Returns
///
/// The nearest key above the first such number, or `None` if every number is
/// safe.
pub(super) fn changed_in_toml(key: &str, value: &DeValue<'_>) -> Option<String> {
    if let Some(fields) = value.as_table() {
        return fields
            .iter()
            .find_map(|(name, field)| changed_in_toml(name.get_ref(), field.get_ref()));
    }
    if let Some(items) = value.as_array() {
        return items
            .iter()
            .find_map(|item| changed_in_toml(key, item.get_ref()));
    }
    let written = value.as_float()?.as_str().replace('_', "");
    let stored = written
        .parse::<f64>()
        .ok()
        .and_then(serde_json::Number::from_f64);
    let kept = stored.is_some_and(|number| survives(&written, &number.to_string()));
    (!kept).then(|| key.to_owned())
}

/// Whether `json` still has the value of `written` once stored and read back.
///
/// Reading can shift the last digit of a long float, so this reads twice.
fn survives(written: &str, json: &str) -> bool {
    let reread = |text: &str| {
        serde_json::from_str::<serde_json::Number>(text)
            .ok()
            .map(|number| number.to_string())
    };
    let Some(stored) = reread(json).and_then(|text| reread(&text)) else {
        return false;
    };
    let value = scientific(written);
    value.is_some() && value == scientific(&stored)
}

/// Splits a decimal number into its sign, its digits without outer zeros and
/// the power of ten of the last digit, so equal values compare equal.
///
/// # Returns
///
/// `None` if `number` is not a decimal number, such as `inf`.
fn scientific(number: &str) -> Option<(bool, String, i64)> {
    let unsigned = number.trim_start_matches(['-', '+']);
    let (mantissa, exponent) = unsigned.split_once(['e', 'E']).unwrap_or((unsigned, "0"));
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{whole}{fraction}");
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let significant = digits.trim_end_matches('0');
    if significant.is_empty() {
        return Some((false, String::new(), 0));
    }
    let trailing = i64::try_from(digits.len().checked_sub(significant.len())?).ok()?;
    let power = exponent
        .parse::<i64>()
        .ok()?
        .checked_sub(i64::try_from(fraction.len()).ok()?)?
        .checked_add(trailing)?;
    Some((
        number.starts_with('-'),
        significant.trim_start_matches('0').to_owned(),
        power,
    ))
}
