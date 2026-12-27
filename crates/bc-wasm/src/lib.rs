//! Logic the browser needs and must share with the server: money formatting,
//! amount parsing, the transaction editor's arithmetic, the budget forms' target
//! and period, period windows, the transaction query, the command palette that
//! edits it, and the rule that a currency marker names one commodity.
//!
//! The pure modules compile on every target. `bindings` exposes them to
//! TypeScript, and `mise run build:wasm` builds the module for `web/`.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]

#[cfg(target_arch = "wasm32")]
mod bindings;
pub mod budget;
pub mod cost;
#[cfg(target_arch = "wasm32")]
pub mod intl;
pub mod legs;
pub mod markers;
pub mod meta;
pub mod money;
pub mod offsets;
pub mod palette;
pub mod period;
pub mod period_draft;
pub mod query;
pub mod spread;
