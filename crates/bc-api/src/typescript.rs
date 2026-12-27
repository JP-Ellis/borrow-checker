//! TypeScript names for scalars that `ts-rs` cannot describe itself.
//!
//! Each enum has no values. A DTO field names one in `#[ts(as = "…")]`, so the
//! generated type says what the string holds.

use ts_rs::TS;

/// A decimal number as a string, such as `-1234.50`.
///
/// The brand keeps an arbitrary string, or a `Number()` result, out of a field
/// that holds money. `decimalString` makes one from text.
#[derive(TS)]
#[ts(type = "string & { readonly __brand: \"DecimalString\" }")]
pub(crate) enum DecimalString {}

/// A calendar date as an ISO 8601 string, such as `2026-01-31`.
#[derive(TS)]
#[ts(type = "string")]
pub(crate) enum IsoDate {}

/// An instant as an ISO 8601 string, such as `2026-01-31T09:30:00Z`.
#[derive(TS)]
#[ts(type = "string")]
pub(crate) enum IsoTimestamp {}
