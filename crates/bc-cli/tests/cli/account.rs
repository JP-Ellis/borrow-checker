//! Integration tests for the `account` subcommand.

#![expect(
    clippy::tests_outside_test_module,
    reason = "integration test file — tests/ directory is implicitly cfg(test)"
)]

use crate::cmd_snapshot;
use crate::common::TestContext;

#[test]
fn list_empty() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args(["account", "list"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn list_empty_json() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args(["--json", "account", "list"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn create_nested_path() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args(["account", "create", "Assets:BankA:Checking"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn create_nested_path_json() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args(["--json", "account", "create", "Assets:BankA:Checking"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn create_root_account() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args(["account", "create", "Assets"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn account_list_shows_every_ancestor_of_a_created_path() {
    let ctx = TestContext::new();

    ctx.command()
        .args(["account", "create", "Assets:BankA:Checking"])
        .output()
        .expect("create");

    let mut cmd = ctx.command();
    cmd.args(["account", "list"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn re_creating_the_same_path_is_a_no_op() {
    let ctx = TestContext::new();

    ctx.command()
        .args(["account", "create", "Assets:BankA:Checking"])
        .output()
        .expect("first create");

    let mut cmd = ctx.command();
    cmd.args(["account", "create", "Assets:BankA:Checking"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn create_with_an_underivable_root_reports_the_known_roots() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args(["account", "create", "Cash:Wallet"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn create_with_an_underivable_root_and_explicit_type_succeeds() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args(["account", "create", "Cash:Wallet", "--type", "asset"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn create_with_a_malformed_path_is_rejected() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args(["account", "create", "Assets::Checking"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn archive_existing_account() {
    let ctx = TestContext::new();

    let output = ctx
        .command()
        .args([
            "--json",
            "account",
            "create",
            "Old Account",
            "--type",
            "asset",
        ])
        .output()
        .expect("create");
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    let id = json
        .pointer("/value/account/id")
        .and_then(serde_json::Value::as_str)
        .expect("id field");

    let mut cmd = ctx.command();
    cmd.args(["account", "archive", id]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn archive_nonexistent_returns_error() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args(["account", "archive", "account_notavalidid0000000000"]);
    cmd_snapshot!(ctx, &mut cmd);
}

/// Creates an account of the given type and returns its ID (via `--json`).
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn create_account(ctx: &TestContext, name: &str, account_type: &str) -> String {
    let output = ctx
        .command()
        .args(["--json", "account", "create", name, "--type", account_type])
        .output()
        .expect("create");
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    json.pointer("/value/account/id")
        .and_then(serde_json::Value::as_str)
        .expect("id field")
        .to_owned()
}

/// Records a balancing two-posting transaction between two accounts so that
/// [`bc_core::BalanceEngine::default_balances`] reports non-zero balances.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn add_balancing_transaction(
    ctx: &TestContext,
    debit: &str,
    credit: &str,
    amount: &str,
    commodity: &str,
) {
    ctx.command()
        .args([
            "transaction",
            "add",
            "--date",
            "2025-01-15",
            "--description",
            "Groceries",
            "--posting",
            debit,
            amount,
            commodity,
            "--posting",
            credit,
            &format!("-{amount}"),
            commodity,
        ])
        .output()
        .expect("transaction add");
}

#[test]
fn balance_empty() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args(["account", "balance"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn balance_empty_json() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args(["--json", "account", "balance"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn balance_lists_sorted_by_type_then_name() {
    let ctx = TestContext::new();
    // Create out of sort order to prove the sort: an expense before an asset,
    // and two assets whose names sort non-alphabetically at creation time.
    let expense = create_account(&ctx, "Groceries", "expense");
    let savings = create_account(&ctx, "Savings", "asset");
    let checking = create_account(&ctx, "Checking", "asset");
    add_balancing_transaction(&ctx, &savings, &expense, "100", "AUD");
    add_balancing_transaction(&ctx, &checking, &expense, "40", "AUD");

    let mut cmd = ctx.command();
    cmd.args(["account", "balance"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn balance_json() {
    let ctx = TestContext::new();
    let asset = create_account(&ctx, "Savings", "asset");
    let expense = create_account(&ctx, "Groceries", "expense");
    add_balancing_transaction(&ctx, &asset, &expense, "100", "AUD");

    let mut cmd = ctx.command();
    cmd.args(["--json", "account", "balance"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn balance_filter_by_account() {
    let ctx = TestContext::new();
    let asset = create_account(&ctx, "Savings", "asset");
    let expense = create_account(&ctx, "Groceries", "expense");
    add_balancing_transaction(&ctx, &asset, &expense, "100", "AUD");

    let mut cmd = ctx.command();
    cmd.args(["--json", "account", "balance", &asset]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn balance_filter_by_commodity() {
    let ctx = TestContext::new();
    let asset = create_account(&ctx, "Savings", "asset");
    let expense = create_account(&ctx, "Groceries", "expense");
    add_balancing_transaction(&ctx, &asset, &expense, "100", "AUD");

    // A commodity nobody holds yields an empty result.
    let mut cmd = ctx.command();
    cmd.args(["--json", "account", "balance", "--commodity", "USD"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn balance_filter_by_commodity_matches() {
    let ctx = TestContext::new();
    // Two assets holding different commodities, each with its own expense
    // counterparty so every account's default commodity is unambiguous.
    let savings = create_account(&ctx, "Savings", "asset");
    let wallet = create_account(&ctx, "Wallet", "asset");
    let groceries = create_account(&ctx, "Groceries", "expense");
    let travel = create_account(&ctx, "Travel", "expense");
    add_balancing_transaction(&ctx, &savings, &groceries, "100", "AUD");
    add_balancing_transaction(&ctx, &wallet, &travel, "50", "USD");

    // Only the AUD-denominated accounts should appear.
    let mut cmd = ctx.command();
    cmd.args(["--json", "account", "balance", "--commodity", "AUD"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn balance_invalid_account_id_returns_error() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args(["account", "balance", "not-a-valid-id"]);
    cmd_snapshot!(ctx, &mut cmd);
}

/// Creates a tag and returns its ID (via `--json`).
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn create_tag(ctx: &TestContext, path: &str) -> String {
    let output = ctx
        .command()
        .args(["--json", "tag", "create", path])
        .output()
        .expect("tag create");
    assert!(output.status.success(), "tag create {path} failed");
    let reply: serde_json::Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    reply
        .get("value")
        .and_then(serde_json::Value::as_str)
        .expect("the reply's value is the tag id")
        .to_owned()
}

/// Returns the tag IDs on the account at `path`, sorted, from `account list --json`.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn account_tag_ids(ctx: &TestContext, path: &str) -> Vec<String> {
    let name = path.rsplit(':').next().expect("path has a segment");
    let output = ctx
        .command()
        .args(["--json", "account", "list"])
        .output()
        .expect("account list");
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    let account = json
        .pointer("/value")
        .and_then(serde_json::Value::as_array)
        .expect("array")
        .iter()
        .find(|account| account["name"] == name)
        .expect("account listed");
    let mut ids: Vec<String> = account["tags"]
        .as_array()
        .expect("tags array")
        .iter()
        .map(|tag| tag["id"].as_str().expect("string id").to_owned())
        .collect();
    ids.sort();
    ids
}

#[test]
fn account_create_with_tag() {
    let ctx = TestContext::new();
    let allocation = create_tag(&ctx, "allocation");

    let output = ctx
        .command()
        .args(["account", "create", "Assets:Bank:Me", "--tag", "allocation"])
        .output()
        .expect("create");
    assert!(output.status.success(), "create failed");

    pretty_assertions::assert_eq!(account_tag_ids(&ctx, "Assets:Bank:Me"), vec![allocation]);
}

#[test]
fn account_create_with_unknown_tag_creates_nothing() {
    let ctx = TestContext::new();

    let output = ctx
        .command()
        .args(["account", "create", "Assets:Bank:Me", "--tag", "missing"])
        .output()
        .expect("create");
    assert!(!output.status.success(), "create should fail");
    assert!(String::from_utf8_lossy(&output.stderr).contains("missing"));

    let listed = ctx
        .command()
        .args(["--json", "account", "list"])
        .output()
        .expect("list");
    pretty_assertions::assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&listed.stdout).expect("valid JSON"),
        serde_json::json!({ "value": [], "warnings": [] })
    );
}

#[test]
fn account_create_over_an_untagged_account_with_a_tag_conflicts() {
    let ctx = TestContext::new();
    create_tag(&ctx, "x");
    let first = ctx
        .command()
        .args(["account", "create", "Assets:Bank:Me"])
        .output()
        .expect("first create");
    assert!(first.status.success(), "first create failed");

    let output = ctx
        .command()
        .args(["account", "create", "Assets:Bank:Me", "--tag", "x"])
        .output()
        .expect("second create");

    assert!(!output.status.success(), "create should conflict");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("already exists with different tags"),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn account_create_over_an_account_with_other_tags_conflicts() {
    let ctx = TestContext::new();
    create_tag(&ctx, "x");
    create_tag(&ctx, "y");
    let first = ctx
        .command()
        .args(["account", "create", "Assets:Bank:Me", "--tag", "x"])
        .output()
        .expect("first create");
    assert!(first.status.success(), "first create failed");

    let output = ctx
        .command()
        .args(["account", "create", "Assets:Bank:Me", "--tag", "y"])
        .output()
        .expect("second create");

    assert!(!output.status.success(), "create should conflict");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("already exists with different tags"),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn account_create_over_an_account_with_the_same_tags_reuses_it() {
    let ctx = TestContext::new();
    let x = create_tag(&ctx, "x");
    for _ in 0_u8..2 {
        let output = ctx
            .command()
            .args(["account", "create", "Assets:Bank:Me", "--tag", "x"])
            .output()
            .expect("create");
        assert!(output.status.success(), "create failed: {output:?}");
    }

    pretty_assertions::assert_eq!(account_tag_ids(&ctx, "Assets:Bank:Me"), vec![x]);
}

#[test]
fn account_tag_is_additive_and_idempotent() {
    let ctx = TestContext::new();
    let tag_a = create_tag(&ctx, "a");
    let tag_b = create_tag(&ctx, "b");

    let created = ctx
        .command()
        .args(["account", "create", "Assets:Bank:Me", "--tag", "a"])
        .output()
        .expect("create");
    assert!(created.status.success(), "create failed");

    for spelling in ["b", "B"] {
        let tagged = ctx
            .command()
            .args(["account", "tag", "Assets:Bank:Me", spelling])
            .output()
            .expect("tag");
        assert!(tagged.status.success(), "account tag failed");
    }

    let mut expected = vec![tag_a, tag_b];
    expected.sort();
    pretty_assertions::assert_eq!(account_tag_ids(&ctx, "Assets:Bank:Me"), expected);
}

#[test]
fn account_tag_unknown_tag_fails() {
    let ctx = TestContext::new();
    let created = ctx
        .command()
        .args(["account", "create", "Assets:Bank:Me"])
        .output()
        .expect("create");
    assert!(created.status.success(), "create failed");

    let tags_before = ctx
        .command()
        .args(["tag", "list"])
        .output()
        .expect("tag list");

    let output = ctx
        .command()
        .args(["account", "tag", "Assets:Bank:Me", "missing"])
        .output()
        .expect("tag");
    assert!(!output.status.success(), "tag should fail");
    assert!(String::from_utf8_lossy(&output.stderr).contains("missing"));

    let tags_after = ctx
        .command()
        .args(["tag", "list"])
        .output()
        .expect("tag list");
    pretty_assertions::assert_eq!(tags_before.stdout, tags_after.stdout);
}

#[test]
fn account_tag_unknown_account_fails() {
    let ctx = TestContext::new();
    create_tag(&ctx, "a");

    let output = ctx
        .command()
        .args(["account", "tag", "Assets:Bank:Nope", "a"])
        .output()
        .expect("tag");
    pretty_assertions::assert_eq!(output.status.code(), Some(2_i32));
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("not found: account at path 'Assets:Bank:Nope'")
    );

    let listed = ctx
        .command()
        .args(["--json", "account", "list"])
        .output()
        .expect("list");
    pretty_assertions::assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&listed.stdout).expect("valid JSON"),
        serde_json::json!({ "value": [], "warnings": [] })
    );
}
