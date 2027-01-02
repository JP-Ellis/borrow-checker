//! BorrowChecker report plugin that splits one credit card statement between
//! the people who share it.
//!
//! This crate implements [`bc_sdk::report::Reporter`] and is compiled to a WASM
//! component for use with the BorrowChecker plugin host.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]

use bc_sdk::report::Ledger;
use bc_sdk::report::Params;
use bc_sdk::report::Report;
use bc_sdk::report::ReportError;
use bc_sdk::report::ReportInfo;
use bc_sdk::report::Reporter;

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the report that places rows is not built")
)]
mod calendar;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the report that classifies rows is not built")
)]
mod classify;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the report that reads the config is not built")
)]
mod config;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the report that attributes rows is not built")
)]
mod ownership;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the report that places rows is not built")
)]
mod placement;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the report that shows the split is not built")
)]
mod split;
#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod testing;

use config::Config;

/// Implements [`bc_sdk::report::Reporter`] for the statement split report.
#[non_exhaustive]
#[derive(Default)]
pub struct StatementSplit;

#[bc_sdk::reporter]
impl Reporter for StatementSplit {
    #[inline]
    fn name(&self) -> &str {
        "statement-split"
    }

    #[inline]
    fn validate(&self, config: &str) -> Result<(), ReportError> {
        Config::parse(config).map(|_config| ())
    }

    #[inline]
    fn describe(&self, _ledger: &dyn Ledger, _config: &str) -> Result<ReportInfo, ReportError> {
        Err(ReportError::Other("not built".to_owned()))
    }

    #[inline]
    fn run(
        &self,
        _ledger: &dyn Ledger,
        _config: &str,
        _params: &Params,
    ) -> Result<Report, ReportError> {
        Err(ReportError::Other("not built".to_owned()))
    }
}
