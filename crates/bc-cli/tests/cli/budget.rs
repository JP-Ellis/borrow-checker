//! Integration tests for the `budget` subcommand.

#![expect(
    clippy::tests_outside_test_module,
    reason = "integration test file — tests/ directory is implicitly cfg(test)"
)]

use core::str::FromStr as _;

use pretty_assertions::assert_eq;

use crate::cmd_snapshot;
use crate::common::TestContext;

#[test]
fn list_budgets_empty() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args(["budget", "list"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn create_budget_monthly_and_list() {
    let ctx = TestContext::new();
    let acc_id = create_expense_account(&ctx);
    let _budget_id = create_budget(&ctx, &acc_id);

    let mut cmd = ctx.command();
    cmd.args(["budget", "list"]);
    cmd_snapshot!(ctx, &mut cmd);
}

/// Helper: create an account of the given name and return its ID string.
#[expect(clippy::expect_used, reason = "test helper panics on setup failure")]
fn create_account(ctx: &TestContext, name: &str) -> String {
    let out = ctx
        .command()
        .args(["--json", "account", "create", name])
        .output()
        .expect("account create executed");
    assert!(
        out.status.success(),
        "account create should succeed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    json.get("account")
        .and_then(|account| account.get("id"))
        .and_then(serde_json::Value::as_str)
        .expect("account id")
        .to_owned()
}

/// Helper: create the standard `Expenses:Groceries` account and return its ID string.
fn create_expense_account(ctx: &TestContext) -> String {
    create_account(ctx, "Expenses:Groceries")
}

/// Helper: create a budget with a target and return its ID string.
#[expect(clippy::expect_used, reason = "test helper panics on setup failure")]
fn create_budget(ctx: &TestContext, acc_id: &str) -> String {
    let out = ctx
        .command()
        .args([
            "--json",
            "budget",
            "create",
            "--account",
            acc_id,
            "--name",
            "Groceries Budget",
            "--target",
            "500",
            "--commodity",
            "AUD",
            "--period",
            "monthly",
            "--rollover",
            "reset-to-zero",
            "--effective",
            "2026-01-01",
        ])
        .output()
        .expect("budget create executed");
    assert!(
        out.status.success(),
        "budget create should succeed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    json.pointer("/value/id")
        .and_then(serde_json::Value::as_str)
        .expect("budget id")
        .to_owned()
}

#[test]
fn archive_budget() {
    let ctx = TestContext::new();
    let acc_id = create_expense_account(&ctx);
    let budget_id = create_budget(&ctx, &acc_id);

    let mut archive_cmd = ctx.command();
    archive_cmd.args(["budget", "archive", &budget_id]);
    cmd_snapshot!(ctx, &mut archive_cmd);

    let mut list_cmd = ctx.command();
    list_cmd.args(["budget", "list"]);
    cmd_snapshot!(ctx, &mut list_cmd);
}

#[test]
fn archive_nonexistent_budget() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args(["budget", "archive", "budget_00000000000000000000000000"]);
    cmd_snapshot!(ctx, &mut cmd);
}

/// Revising a budget target overwrites the previous target in the governing revision.
#[test]
fn revise_target_overwrites_amount() {
    let ctx = TestContext::new();
    let acc_id = create_expense_account(&ctx);
    let budget_id = create_budget(&ctx, &acc_id);

    // Update to 300 AUD.
    let first_out = ctx
        .command()
        .args([
            "--json",
            "budget",
            "update",
            "--id",
            &budget_id,
            "--target",
            "300",
            "--commodity",
            "AUD",
        ])
        .output()
        .expect("first update executed");
    assert!(
        first_out.status.success(),
        "first update should succeed: {}",
        String::from_utf8_lossy(&first_out.stderr)
    );

    // Update to 200 AUD; verify the target is overwritten (not accumulated).
    let second_out = ctx
        .command()
        .args([
            "--json",
            "budget",
            "update",
            "--id",
            &budget_id,
            "--target",
            "200",
            "--commodity",
            "AUD",
        ])
        .output()
        .expect("second update executed");
    assert!(
        second_out.status.success(),
        "second update should succeed: {}",
        String::from_utf8_lossy(&second_out.stderr)
    );
    let rev_json: serde_json::Value =
        serde_json::from_slice(&second_out.stdout).expect("valid JSON");
    let target_value = rev_json
        .pointer("/value/governing/target/value")
        .and_then(serde_json::Value::as_str)
        .expect("target.value");
    assert_eq!(target_value, "200");
}

#[test]
fn update_budget_name() {
    let ctx = TestContext::new();
    let acc_id = create_expense_account(&ctx);
    let budget_id = create_budget(&ctx, &acc_id);

    let mut cmd = ctx.command();
    cmd.args(["budget", "update", "--id", &budget_id, "--name", "New Name"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn update_budget_rollover_and_target() {
    let ctx = TestContext::new();
    let acc_id = create_expense_account(&ctx);
    let budget_id = create_budget(&ctx, &acc_id);

    let mut cmd = ctx.command();
    cmd.args([
        "budget",
        "update",
        "--id",
        &budget_id,
        "--target",
        "200",
        "--commodity",
        "AUD",
        "--rollover",
        "carry-forward",
    ]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn update_budget_clear_name() {
    let ctx = TestContext::new();
    let acc_id = create_expense_account(&ctx);
    let budget_id = create_budget(&ctx, &acc_id);

    let mut cmd = ctx.command();
    cmd.args(["budget", "update", "--id", &budget_id, "--clear-name"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn update_budget_clear_target() {
    let ctx = TestContext::new();
    let acc_id = create_expense_account(&ctx);
    let budget_id = create_budget(&ctx, &acc_id);

    let mut cmd = ctx.command();
    cmd.args(["budget", "update", "--id", &budget_id, "--clear-target"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn update_budget_with_a_commodity_and_no_target_is_refused() {
    let ctx = TestContext::new();
    let acc_id = create_expense_account(&ctx);
    let budget_id = create_budget(&ctx, &acc_id);

    let mut cmd = ctx.command();
    cmd.args(["budget", "update", "--id", &budget_id, "--commodity", "USD"]);
    cmd_snapshot!(ctx, &mut cmd);
}

/// `budget create --json` reports the initial revision as core stored it: the
/// expression's value and the account type's default intent.
#[test]
fn create_json_includes_the_initial_revision() {
    let ctx = TestContext::new();
    let acc_id = create_expense_account(&ctx);

    let mut cmd = ctx.command();
    cmd.args([
        "--json",
        "budget",
        "create",
        "--account",
        &acc_id,
        "--target",
        "(30.00 / 4)",
        "--commodity",
        "AUD",
        "--effective",
        "2026-01-01",
    ]);
    cmd_snapshot!(ctx, &mut cmd);
}

/// `budget create` accepts an expression `--target`, storing both its value
/// and text; `budget update` with no `--target` keeps the stored expression.
#[test]
fn create_with_expression_target_then_update_keeps_it() {
    let ctx = TestContext::new();
    let acc_id = create_expense_account(&ctx);

    let create_out = ctx
        .command()
        .args([
            "--json",
            "budget",
            "create",
            "--account",
            &acc_id,
            "--target",
            "(30.00 / 4)",
            "--commodity",
            "AUD",
            "--intent",
            "goal",
            "--effective",
            "2026-01-01",
        ])
        .output()
        .expect("budget create executed");
    assert!(
        create_out.status.success(),
        "budget create should succeed: {}",
        String::from_utf8_lossy(&create_out.stderr)
    );
    let created: serde_json::Value =
        serde_json::from_slice(&create_out.stdout).expect("valid JSON");
    let budget_id = created
        .pointer("/value/id")
        .and_then(serde_json::Value::as_str)
        .expect("budget id")
        .to_owned();

    let mut cmd = ctx.command();
    cmd.args([
        "--json", "budget", "update", "--id", &budget_id, "--intent", "goal",
    ]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn budget_status_empty() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args(["budget", "status"]);
    cmd_snapshot!(ctx, &mut cmd);
}

/// Status shows the governing revision's target as the allocated amount.
#[test]
fn budget_status_with_target() {
    let ctx = TestContext::new();
    let acc_id = create_expense_account(&ctx);
    let _budget_id = create_budget(&ctx, &acc_id);

    // The budget was created with a 500 AUD monthly target; status should
    // reflect that directly from the governing revision.
    let mut cmd = ctx.command();
    cmd.args(["budget", "status", "--as-of", "2030-01-15"]);
    cmd_snapshot!(ctx, &mut cmd);
}

/// Helper: seed a budgeted expense account with one USD posting the AUD
/// budget cannot value.
#[expect(clippy::expect_used, reason = "test helper panics on setup failure")]
fn seed_unvalued_spend(ctx: &TestContext) {
    let expenses_id = create_expense_account(ctx);
    let _budget_id = create_budget(ctx, &expenses_id);
    let checking_id = create_account(ctx, "Assets:Checking");
    let out = ctx
        .command()
        .args([
            "transaction",
            "add",
            "--date",
            "2030-01-10",
            "--description",
            "Imported lunch",
            "--posting",
            &checking_id,
            "-5.00",
            "USD",
            "--posting",
            &expenses_id,
            "5.00",
            "USD",
        ])
        .output()
        .expect("add transaction");
    assert!(
        out.status.success(),
        "transaction add should succeed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A posting in a commodity with no rate to the budget's commodity is left
/// out of ACTUALS and listed under UNVALUED.
#[test]
fn budget_status_lists_unvalued_spend() {
    let ctx = TestContext::new();
    seed_unvalued_spend(&ctx);

    let mut cmd = ctx.command();
    cmd.args(["budget", "status", "--as-of", "2030-01-15"]);
    cmd_snapshot!(ctx, &mut cmd);
}

/// `--json` carries `unvalued` as a list of amounts beside the
/// actuals it was left out of.
#[test]
fn budget_status_json_carries_unvalued() {
    let ctx = TestContext::new();
    seed_unvalued_spend(&ctx);

    let out = ctx
        .command()
        .args(["--json", "budget", "status", "--as-of", "2030-01-15"])
        .output()
        .expect("budget status");
    assert!(
        out.status.success(),
        "budget status should succeed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let statuses: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    let status = statuses.pointer("/value/0").expect("one budget status");

    assert_eq!(status.get("actuals"), Some(&serde_json::json!("0")));
    assert_eq!(
        status.get("unvalued"),
        Some(&serde_json::json!([{ "value": "5.00", "currency_code": "USD" }]))
    );
}

/// A natural period that a USD revision splits mid-month has no single
/// commodity, so `budget status` prints "mixed" in place of its money
/// figures.
#[tokio::test]
async fn budget_status_marks_a_mixed_period() {
    let ctx = TestContext::new();
    let expenses_id = create_expense_account(&ctx);
    let budget_raw = create_budget(&ctx, &expenses_id);
    let checking_id = create_account(&ctx, "Assets:Checking");
    let out = ctx
        .command()
        .args([
            "transaction",
            "add",
            "--date",
            "2026-01-05",
            "--description",
            "Woolworths",
            "--posting",
            &checking_id,
            "-40.00",
            "AUD",
            "--posting",
            &expenses_id,
            "40.00",
            "AUD",
        ])
        .output()
        .expect("add transaction");
    assert!(
        out.status.success(),
        "transaction add should succeed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let pool = bc_core::open_db_at(&ctx.db_path)
        .await
        .expect("open the test database");
    let budget_id = bc_models::BudgetId::from_str(&budget_raw).expect("budget id");
    let revision = bc_models::BudgetRevision::builder()
        .budget_id(budget_id.clone())
        .effective_from(jiff::civil::date(2026, 1, 15))
        .target(bc_models::Amount::new(
            rust_decimal::Decimal::new(300, 0),
            bc_models::CommodityCode::new("USD"),
        ))
        .period(bc_models::Period::Monthly)
        .rollover(bc_models::RolloverPolicy::ResetToZero)
        .intent(bc_models::BudgetIntent::Limit)
        .created_at(jiff::Timestamp::now())
        .build();
    bc_core::BudgetService::new(pool.clone())
        .revise(&budget_id, revision)
        .await
        .expect("revise");
    pool.close().await;

    let mut cmd = ctx.command();
    cmd.args(["budget", "status", "--as-of", "2026-01-10"]);
    cmd_snapshot!(ctx, &mut cmd);
}
