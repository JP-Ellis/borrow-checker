//! Integration tests for the `asset` subcommand.

#![expect(
    clippy::tests_outside_test_module,
    reason = "integration test file — tests/ directory is implicitly cfg(test)"
)]

use rstest::rstest;

use crate::cmd_snapshot;
use crate::common::TestContext;

/// Parses an account ID string from a JSON output buffer.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn parse_account_id(stdout: &[u8]) -> String {
    let json: serde_json::Value = serde_json::from_slice(stdout).expect("valid JSON");
    json.pointer("/value/account/id")
        .and_then(serde_json::Value::as_str)
        .expect("id field")
        .to_owned()
}

/// Creates an asset account with acquisition fields and returns its ID.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn create_acquired_asset(ctx: &TestContext, name: &str) -> String {
    let out = ctx
        .command()
        .args([
            "--json",
            "account",
            "create",
            name,
            "--type",
            "asset",
            "--acquisition-date",
            "2020-01-01",
            "--acquisition-cost",
            "500000.00",
            "AUD",
            "--depreciation-policy",
            "straight-line",
            "--annual-rate",
            "0.025",
        ])
        .output()
        .expect("create acquired asset");
    parse_account_id(&out.stdout)
}

/// Creates an asset account with no depreciation policy and returns its ID.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn create_acquired_asset_no_policy(ctx: &TestContext, name: &str) -> String {
    let out = ctx
        .command()
        .args([
            "--json",
            "account",
            "create",
            name,
            "--type",
            "asset",
            "--acquisition-date",
            "2020-01-01",
            "--acquisition-cost",
            "500000.00",
            "AUD",
        ])
        .output()
        .expect("create acquired asset without policy");
    parse_account_id(&out.stdout)
}

/// Creates an asset account with no acquisition fields and returns its ID.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn create_asset_account(ctx: &TestContext, name: &str) -> String {
    let out = ctx
        .command()
        .args(["--json", "account", "create", name, "--type", "asset"])
        .output()
        .expect("create asset account");
    parse_account_id(&out.stdout)
}

#[test]
fn record_valuation_happy_path() {
    let ctx = TestContext::new();
    let account_id = create_acquired_asset(&ctx, "My House");
    let counterpart_id = create_asset_account(&ctx, "Revaluation");

    let mut cmd = ctx.command();
    cmd.args([
        "--json",
        "asset",
        "record-valuation",
        "--account",
        &account_id,
        "--counterpart",
        &counterpart_id,
        "--amount",
        "650000.00",
        "--commodity",
        "AUD",
        "--source",
        "manual-estimate",
        "--date",
        "2026-03-01",
    ]);
    cmd_snapshot!(ctx, &mut cmd);
}

/// Records a valuation of `amount` AUD on `date`, panicking on failure.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn record_valuation(ctx: &TestContext, account: &str, counterpart: &str, amount: &str, date: &str) {
    let out = ctx
        .command()
        .args([
            "asset",
            "record-valuation",
            "--account",
            account,
            "--counterpart",
            counterpart,
            "--amount",
            amount,
            "--commodity",
            "AUD",
            "--source",
            "manual-estimate",
            "--date",
            date,
        ])
        .output()
        .expect("record valuation");
    assert!(out.status.success(), "record valuation failed: {out:?}");
}

#[test]
fn record_valuation_on_an_account_without_acquisition_details_succeeds() {
    let ctx = TestContext::new();
    let deposit_id = create_asset_account(&ctx, "Savings");
    let counterpart_id = create_asset_account(&ctx, "Revaluation");

    record_valuation(&ctx, &deposit_id, &counterpart_id, "10000.00", "2026-03-01");
}

#[test]
fn record_valuation_requires_a_counterpart() {
    let ctx = TestContext::new();
    let account_id = create_acquired_asset(&ctx, "My House");

    let mut cmd = ctx.command();
    cmd.args([
        "asset",
        "record-valuation",
        "--account",
        &account_id,
        "--amount",
        "10000.00",
        "--commodity",
        "AUD",
        "--source",
        "manual-estimate",
    ]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn record_valuation_warns_of_a_later_valuation() {
    let ctx = TestContext::new();
    let account_id = create_acquired_asset(&ctx, "My House");
    let counterpart_id = create_asset_account(&ctx, "Revaluation");
    record_valuation(
        &ctx,
        &account_id,
        &counterpart_id,
        "650000.00",
        "2026-06-01",
    );

    let mut cmd = ctx.command();
    cmd.args([
        "asset",
        "record-valuation",
        "--account",
        &account_id,
        "--counterpart",
        &counterpart_id,
        "--amount",
        "600000.00",
        "--commodity",
        "AUD",
        "--source",
        "manual-estimate",
        "--date",
        "2026-03-01",
    ]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn set_loan_terms_happy_path() {
    let ctx = TestContext::new();
    let account_id = create_asset_account(&ctx, "Loan to Friend");

    let mut cmd = ctx.command();
    cmd.args([
        "--json",
        "asset",
        "set-loan-terms",
        "--account",
        &account_id,
        "--principal",
        "20000.00",
        "--rate",
        "0.05",
        "--start",
        "2026-01-01",
        "--term-months",
        "24",
        "--frequency",
        "monthly",
        "--commodity",
        "AUD",
    ]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn set_loan_terms_on_liability_fails() {
    let ctx = TestContext::new();
    let out = ctx
        .command()
        .args([
            "--json",
            "account",
            "create",
            "Credit Card",
            "--type",
            "liability",
        ])
        .output()
        .expect("create liability");
    let deposit_id = parse_account_id(&out.stdout);

    let mut cmd = ctx.command();
    cmd.args([
        "asset",
        "set-loan-terms",
        "--account",
        &deposit_id,
        "--principal",
        "5000.00",
        "--rate",
        "0.05",
        "--start",
        "2026-01-01",
        "--term-months",
        "12",
        "--frequency",
        "monthly",
        "--commodity",
        "AUD",
    ]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn amortization_shows_schedule() {
    let ctx = TestContext::new();
    let account_id = create_asset_account(&ctx, "Loan with Schedule");

    // First set loan terms.
    ctx.command()
        .args([
            "asset",
            "set-loan-terms",
            "--account",
            &account_id,
            "--principal",
            "12000.00",
            "--rate",
            "0.06",
            "--start",
            "2026-01-01",
            "--term-months",
            "12",
            "--frequency",
            "monthly",
            "--commodity",
            "AUD",
        ])
        .output()
        .expect("set loan terms");

    // Then display the amortization schedule.
    let mut cmd = ctx.command();
    cmd.args(["--json", "asset", "amortization", "--account", &account_id]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn depreciate_without_acquisition_details_fails() {
    let ctx = TestContext::new();
    // An account with no acquisition details has nothing to depreciate.
    let deposit_id = create_asset_account(&ctx, "No Acquisition");

    let expense_id = ctx
        .command()
        .args([
            "--json",
            "account",
            "create",
            "Depreciation Expense",
            "--type",
            "expense",
        ])
        .output()
        .expect("create expense account");
    #[expect(
        clippy::shadow_reuse,
        reason = "rebinding parse result to same name is idiomatic"
    )]
    let expense_id = parse_account_id(&expense_id.stdout);

    let mut cmd = ctx.command();
    cmd.args([
        "asset",
        "depreciate",
        "--account",
        &deposit_id,
        "--date",
        "2026-03-31",
        "--expense-account",
        &expense_id,
    ]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn depreciate_no_policy_returns_error() {
    let ctx = TestContext::new();
    // Create an asset with acquisition fields but no depreciation policy.
    let asset_id = create_acquired_asset_no_policy(&ctx, "Undepreciated Asset");

    let expense_id = ctx
        .command()
        .args([
            "--json",
            "account",
            "create",
            "Depreciation Expense",
            "--type",
            "expense",
        ])
        .output()
        .expect("create expense account");
    #[expect(
        clippy::shadow_reuse,
        reason = "rebinding parse result to same name is idiomatic"
    )]
    let expense_id = parse_account_id(&expense_id.stdout);

    let mut cmd = ctx.command();
    cmd.args([
        "asset",
        "depreciate",
        "--account",
        &asset_id,
        "--date",
        "2026-03-31",
        "--expense-account",
        &expense_id,
    ]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[rstest]
#[case::by_path(true)]
#[case::by_id(false)]
fn an_asset_is_depreciated_by_path_or_id(#[case] by_path: bool) {
    let ctx = TestContext::new();
    let car_id = create_acquired_asset(&ctx, "Assets:Car");
    ctx.command()
        .args(["account", "create", "Expenses:Depreciation"])
        .output()
        .expect("create expense account");
    let car = if by_path { "Assets:Car" } else { &car_id };

    let recorded = ctx
        .command()
        .args(["asset", "depreciate", "--account", car])
        .args(["--expense-account", "Expenses:Depreciation"])
        .args(["--date", "2020-12-31"])
        .output()
        .expect("depreciate");
    assert!(recorded.status.success(), "{recorded:?}");
    let reported = ctx
        .command()
        .args(["asset", "book-value", "--account", car])
        .output()
        .expect("book value");

    pretty_assertions::assert_eq!(
        String::from_utf8_lossy(&reported.stdout),
        "Book value: 487474.33264887063655030800821 AUD\n"
    );
}

#[test]
fn an_acquisition_cost_needs_its_currency() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args(["account", "create", "Assets:Car"])
        .args(["--acquisition-cost", "12000"]);
    cmd_snapshot!(ctx, &mut cmd);
}
