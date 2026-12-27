//! Logic the browser needs and must share with the server: money formatting
//! and amount parsing.
//!
//! The pure modules compile on every target.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]

#[cfg(target_arch = "wasm32")]
pub mod intl;
pub mod money;
