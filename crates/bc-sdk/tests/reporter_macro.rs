//! Integration tests for the `#[bc_sdk::reporter]` proc-macro.
//!
//! Only one annotated type may appear per test binary, because the macro emits
//! crate-level WASM export symbols.

#![expect(
    clippy::tests_outside_test_module,
    reason = "integration test file — tests/ directory is implicitly cfg(test)"
)]

use bc_sdk::__report_bindings::borrow_checker::sdk::report_types::ParamData;
use bc_sdk::__report_bindings::borrow_checker::sdk::report_types::ParamValue as WireParamValue;
use bc_sdk::__report_bindings::borrow_checker::sdk::report_types::ReportError as WireReportError;
use bc_sdk::__report_bindings::exports::borrow_checker::sdk::reporter::Guest;
use bc_sdk::report::Ledger;
use bc_sdk::report::Params;
use bc_sdk::report::Report;
use bc_sdk::report::ReportError;
use bc_sdk::report::ReportInfo;
use bc_sdk::report::Reporter;
use pretty_assertions::assert_eq;

/// Titles its report with the `title` parameter.
#[derive(Default)]
struct Echo;

#[bc_sdk::reporter]
impl Reporter for Echo {
    fn name(&self) -> &'static str {
        "echo"
    }

    fn validate(&self, config: &str) -> Result<(), ReportError> {
        if config == "{}" {
            Ok(())
        } else {
            Err(ReportError::InvalidConfig(config.to_owned()))
        }
    }

    fn describe(&self, ledger: &dyn Ledger, _config: &str) -> Result<ReportInfo, ReportError> {
        ledger.tags()?;
        Ok(ReportInfo::builder()
            .title("Echo")
            .description("Repeats its title.")
            .build())
    }

    fn run(
        &self,
        _ledger: &dyn Ledger,
        _config: &str,
        params: &Params,
    ) -> Result<Report, ReportError> {
        Ok(Report::builder().title(params.text("title")?).build())
    }
}

#[test]
fn identity_crosses_the_glue() {
    assert_eq!(<__BcReporterExport as Guest>::name(), "echo");
    assert_eq!(<__BcReporterExport as Guest>::sdk_abi(), bc_sdk::SDK_ABI);
}

#[test]
fn validate_delegates_to_the_trait() {
    assert!(matches!(
        <__BcReporterExport as Guest>::validate("{}".into()),
        Ok(())
    ));
    assert!(matches!(
        <__BcReporterExport as Guest>::validate("[]".into()),
        Err(WireReportError::InvalidConfig(config)) if config == "[]"
    ));
}

#[test]
fn run_receives_the_parameters() {
    let report = <__BcReporterExport as Guest>::run(
        "{}".into(),
        vec![WireParamValue {
            key: "title".into(),
            value: ParamData::Text("Hello".into()),
        }],
    )
    .expect("the title is given");
    assert_eq!(report.title, "Hello");
}

#[test]
fn a_ledger_read_off_wasm_is_an_error() {
    assert!(matches!(
        <__BcReporterExport as Guest>::describe("{}".into()),
        Err(WireReportError::Ledger(message)) if message == "no host ledger off wasm"
    ));
}
