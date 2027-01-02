//! Logic the browser needs and must share with the server: money formatting,
//! amount parsing, the transaction editor's arithmetic, the budget forms' target
//! and period, chart scaling, period windows, the transaction query, the command
//! palette that edits it, and the rule that a currency marker names one
//! commodity.
//!
//! `bindings` exposes the other modules to TypeScript, and `mise run build:wasm`
//! builds the module for `web/`. All but `bindings` and `intl` also compile
//! natively, where their tests run.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
// The WASM build reports an item that `bindings` no longer reaches.
#![cfg_attr(
    not(target_arch = "wasm32"),
    expect(
        dead_code,
        reason = "`bindings`, the only caller, compiles for WASM alone"
    )
)]

#[cfg(target_arch = "wasm32")]
mod bindings;
mod budget;
mod chart;
mod cost;
#[cfg(target_arch = "wasm32")]
mod intl;
mod legs;
mod markers;
mod meta;
mod money;
mod offsets;
mod palette;
mod period;
mod period_draft;
mod query;
mod spread;
