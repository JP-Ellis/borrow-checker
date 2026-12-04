//! Integration tests for the `report` subcommand.

#![expect(
    clippy::tests_outside_test_module,
    reason = "integration test file — tests/ directory is implicitly cfg(test)"
)]

use rstest::rstest;

use crate::cmd_snapshot;
use crate::common::TestContext;
use crate::set_snapshot_suffix;

#[test]
fn net_worth_empty() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args(["report", "net-worth"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn net_worth_empty_json() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args(["--json", "report", "net-worth"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn summary_monthly_empty() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args([
        "report",
        "summary",
        "--period",
        "monthly",
        "--date",
        "2026-03-15",
    ]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn summary_calendar_year_empty() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args([
        "report",
        "summary",
        "--period",
        "calendar-year",
        "--date",
        "2026-06-01",
    ]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn net_worth_includes_manual_asset_at_market_value() {
    let ctx = TestContext::new();

    // Create a ManualAsset account.
    let out = ctx
        .command()
        .args([
            "--json",
            "account",
            "create",
            "Family Home",
            "--type",
            "asset",
            "--kind",
            "manual-asset",
        ])
        .output()
        .expect("create ManualAsset");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    let account_id = json
        .get("account")
        .and_then(|account| account.get("id"))
        .and_then(serde_json::Value::as_str)
        .expect("id field")
        .to_owned();

    // Record a valuation against an expense counterpart.
    let counterpart_out = ctx
        .command()
        .args([
            "--json",
            "account",
            "create",
            "Revaluation",
            "--type",
            "expense",
        ])
        .output()
        .expect("create counterpart");
    let counterpart_json: serde_json::Value =
        serde_json::from_slice(&counterpart_out.stdout).expect("valid JSON");
    let counterpart_id = counterpart_json
        .get("account")
        .and_then(|account| account.get("id"))
        .and_then(serde_json::Value::as_str)
        .expect("id field")
        .to_owned();
    let valued = ctx
        .command()
        .args([
            "asset",
            "record-valuation",
            "--account",
            &account_id,
            "--counterpart",
            &counterpart_id,
            "--amount",
            "750000.00",
            "--commodity",
            "AUD",
            "--source",
            "professional-appraisal",
            "--date",
            "2026-01-15",
        ])
        .output()
        .expect("record valuation");
    assert!(
        valued.status.success(),
        "record valuation failed: {valued:?}"
    );

    // Net-worth report should include the ManualAsset at its recorded market value.
    let mut cmd = ctx.command();
    cmd.args(["--json", "report", "net-worth"]);
    cmd_snapshot!(ctx, &mut cmd);
}

/// Creates a Checking (asset) and Interest (income) account, and returns
/// their IDs.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn setup_accounts(ctx: &TestContext) -> (String, String) {
    let checking_out = ctx
        .command()
        .args(["--json", "account", "create", "Checking", "--type", "asset"])
        .output()
        .expect("create checking");
    let checking_json: serde_json::Value =
        serde_json::from_slice(&checking_out.stdout).expect("valid JSON");
    let checking_id = checking_json
        .get("account")
        .and_then(|account| account.get("id"))
        .and_then(serde_json::Value::as_str)
        .expect("id field")
        .to_owned();

    let interest_out = ctx
        .command()
        .args([
            "--json", "account", "create", "Interest", "--type", "income",
        ])
        .output()
        .expect("create interest");
    let interest_json: serde_json::Value =
        serde_json::from_slice(&interest_out.stdout).expect("valid JSON");
    let interest_id = interest_json
        .get("account")
        .and_then(|account| account.get("id"))
        .and_then(serde_json::Value::as_str)
        .expect("id field")
        .to_owned();

    (checking_id, interest_id)
}

#[test]
fn summary_fy_includes_a_transaction_in_the_financial_year() {
    let ctx = TestContext::new();
    let (checking_id, interest_id) = setup_accounts(&ctx);

    ctx.command()
        .args([
            "transaction",
            "add",
            "--date",
            "2025-08-01",
            "--description",
            "Interest payment",
            "--posting",
            &checking_id,
            "100.00",
            "AUD",
            "--posting",
            &interest_id,
            "-100.00",
            "AUD",
        ])
        .output()
        .expect("add transaction");

    let mut cmd = ctx.command();
    cmd.args(["report", "summary", "--fy", "2026"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn categories_fy_totals_a_transaction_in_the_financial_year() {
    let ctx = TestContext::new();
    let (checking_id, interest_id) = setup_accounts(&ctx);

    ctx.command()
        .args([
            "transaction",
            "add",
            "--date",
            "2025-08-01",
            "--description",
            "Interest payment",
            "--posting",
            &checking_id,
            "100.00",
            "AUD",
            "--posting",
            &interest_id,
            "-100.00",
            "AUD",
        ])
        .output()
        .expect("add transaction");

    let mut cmd = ctx.command();
    cmd.args(["report", "categories", "--fy", "2026"]);
    cmd_snapshot!(ctx, &mut cmd);
}

/// The table rounds to the commodity's two places; the JSON keeps all four.
#[rstest]
#[case::table(false)]
#[case::json(true)]
fn categories_rounds_the_table_but_not_the_json(#[case] json: bool) {
    set_snapshot_suffix!("{}", if json { "json" } else { "table" });
    let ctx = TestContext::new();
    let (checking_id, interest_id) = setup_accounts(&ctx);

    ctx.command()
        .args([
            "transaction",
            "add",
            "--date",
            "2025-08-01",
            "--description",
            "Interest payment",
            "--posting",
            &checking_id,
            "12.3456",
            "AUD",
            "--posting",
            &interest_id,
            "-12.3456",
            "AUD",
        ])
        .output()
        .expect("add transaction");

    let mut cmd = ctx.command();
    if json {
        cmd.arg("--json");
    }
    cmd.args(["report", "categories", "--fy", "2026"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn categories_custom_period_is_rejected() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args(["report", "categories", "--period", "custom"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn categories_fy_conflicts_with_period() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args([
        "report",
        "categories",
        "--fy",
        "2026",
        "--period",
        "calendar-year",
    ]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn categories_fy_conflicts_with_date() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args([
        "report",
        "categories",
        "--fy",
        "2026",
        "--date",
        "2025-09-15",
    ]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn summary_fy_conflicts_with_period() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args([
        "report",
        "summary",
        "--fy",
        "2026",
        "--period",
        "calendar-year",
    ]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn categories_unresolvable_account_errors() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args(["report", "categories", "--account", "No:Such:Account"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn categories_unresolvable_account_errors_json() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args([
        "--json",
        "report",
        "categories",
        "--account",
        "No:Such:Account",
    ]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn categories_unresolvable_tag_errors() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args(["report", "categories", "--tag", "no-such-tag"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn categories_unresolvable_tag_errors_json() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args(["--json", "report", "categories", "--tag", "no-such-tag"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn net_worth_lists_a_holding_it_cannot_value() {
    let ctx = TestContext::new();
    let (checking_id, interest_id) = setup_accounts(&ctx);

    for (n, amount, commodity) in [("1", "100.00", "AUD"), ("2", "0.5", "BTC")] {
        ctx.command()
            .args([
                "transaction",
                "add",
                "--date",
                "2026-01-01",
                "--description",
                &format!("Deposit {n}"),
                "--posting",
                &checking_id,
                amount,
                commodity,
                "--posting",
                &interest_id,
                &format!("-{amount}"),
                commodity,
            ])
            .output()
            .expect("add transaction");
    }

    let mut cmd = ctx.command();
    cmd.args(["report", "net-worth"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn net_worth_json_lists_a_holding_it_cannot_value() {
    let ctx = TestContext::new();
    let (checking_id, interest_id) = setup_accounts(&ctx);

    ctx.command()
        .args([
            "transaction",
            "add",
            "--date",
            "2026-01-01",
            "--description",
            "Deposit",
            "--posting",
            &checking_id,
            "0.5",
            "BTC",
            "--posting",
            &interest_id,
            "-0.5",
            "BTC",
        ])
        .output()
        .expect("add transaction");

    let mut cmd = ctx.command();
    cmd.args(["--json", "report", "net-worth"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn net_worth_reports_in_the_requested_commodity() {
    let ctx = TestContext::new();
    let (checking_id, interest_id) = setup_accounts(&ctx);

    for (n, amount, commodity) in [("1", "100.00", "AUD"), ("2", "40.00", "USD")] {
        ctx.command()
            .args([
                "transaction",
                "add",
                "--date",
                "2026-01-01",
                "--description",
                &format!("Deposit {n}"),
                "--posting",
                &checking_id,
                amount,
                commodity,
                "--posting",
                &interest_id,
                &format!("-{amount}"),
                commodity,
            ])
            .output()
            .expect("add transaction");
    }

    // The USD holding is native and the AUD one unvalued, which the default
    // commodity would invert.
    let mut cmd = ctx.command();
    cmd.args(["report", "net-worth", "--commodity", "USD"]);
    cmd_snapshot!(ctx, &mut cmd);
}
