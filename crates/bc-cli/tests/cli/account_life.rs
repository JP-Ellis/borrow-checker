//! Integration tests for the account lifecycle sub-commands: `close`,
//! `reopen`, `set-opened-on`, `archive --cascade`, and the `--opened-on`
//! flag on `create` (including its reuse-conflict handling when `create` is
//! run again against an existing path).

#![expect(
    clippy::tests_outside_test_module,
    reason = "integration test file — tests/ directory is implicitly cfg(test)"
)]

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

/// Creates an account at `path` under `--type asset` and returns its ID.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn create_asset(ctx: &TestContext, path: &str) -> String {
    let out = ctx
        .command()
        .args(["--json", "account", "create", path, "--type", "asset"])
        .output()
        .expect("create account");
    parse_account_id(&out.stdout)
}

#[test]
fn create_with_opened_on() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args([
        "account",
        "create",
        "Assets:BankA:Checking",
        "--type",
        "asset",
        "--opened-on",
        "2024-01-01",
    ]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn create_with_opened_on_shows_in_list() {
    let ctx = TestContext::new();
    ctx.command()
        .args([
            "account",
            "create",
            "Assets:BankA:Checking",
            "--type",
            "asset",
            "--opened-on",
            "2024-01-01",
        ])
        .output()
        .expect("create");

    let mut cmd = ctx.command();
    cmd.args(["account", "list"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn recreate_with_same_opened_on_is_a_noop() {
    let ctx = TestContext::new();
    ctx.command()
        .args([
            "account",
            "create",
            "Assets:BankA:Checking",
            "--type",
            "asset",
            "--opened-on",
            "2024-01-01",
        ])
        .output()
        .expect("create");

    let mut cmd = ctx.command();
    cmd.args([
        "account",
        "create",
        "Assets:BankA:Checking",
        "--type",
        "asset",
        "--opened-on",
        "2024-01-01",
    ]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn recreate_with_different_opened_on_is_rejected() {
    let ctx = TestContext::new();
    ctx.command()
        .args([
            "account",
            "create",
            "Assets:BankA:Checking",
            "--type",
            "asset",
            "--opened-on",
            "2024-01-01",
        ])
        .output()
        .expect("create");

    let mut cmd = ctx.command();
    cmd.args([
        "account",
        "create",
        "Assets:BankA:Checking",
        "--type",
        "asset",
        "--opened-on",
        "2024-02-01",
    ]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn recreate_with_opened_on_when_none_stored_is_rejected() {
    let ctx = TestContext::new();
    create_asset(&ctx, "Assets:BankA:Checking");

    let mut cmd = ctx.command();
    cmd.args([
        "account",
        "create",
        "Assets:BankA:Checking",
        "--type",
        "asset",
        "--opened-on",
        "2024-01-01",
    ]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn close_rejects_a_parent_with_an_open_child() {
    let ctx = TestContext::new();
    create_asset(&ctx, "Assets:BankA:Checking");
    let bank_a = create_asset(&ctx, "Assets:BankA");

    let mut cmd = ctx.command();
    cmd.args(["account", "close", &bank_a, "--on", "2024-06-30"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn close_with_cascade_closes_the_subtree() {
    let ctx = TestContext::new();
    create_asset(&ctx, "Assets:BankA:Checking");
    let bank_a = create_asset(&ctx, "Assets:BankA");

    let mut cmd = ctx.command();
    cmd.args([
        "account",
        "close",
        &bank_a,
        "--on",
        "2024-06-30",
        "--cascade",
    ]);
    cmd_snapshot!(ctx, &mut cmd);

    let mut list_cmd = ctx.command();
    list_cmd.args(["account", "list"]);
    cmd_snapshot!(ctx, &mut list_cmd);
}

#[test]
fn close_nonexistent_returns_error() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args([
        "account",
        "close",
        "account_notavalidid0000000000",
        "--on",
        "2024-06-30",
    ]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn reopen_a_closed_account() {
    let ctx = TestContext::new();
    let account_id = create_asset(&ctx, "Assets:BankA:Checking");
    ctx.command()
        .args(["account", "close", &account_id, "--on", "2024-06-30"])
        .output()
        .expect("close");

    let mut cmd = ctx.command();
    cmd.args(["account", "reopen", &account_id]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn reopen_rejects_when_parent_is_closed() {
    let ctx = TestContext::new();
    let child = create_asset(&ctx, "Assets:BankA:Checking");
    let bank_a = create_asset(&ctx, "Assets:BankA");
    ctx.command()
        .args([
            "account",
            "close",
            &bank_a,
            "--on",
            "2024-06-30",
            "--cascade",
        ])
        .output()
        .expect("close with cascade");

    let mut cmd = ctx.command();
    cmd.args(["account", "reopen", &child]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn set_opened_on_updates_the_account() {
    let ctx = TestContext::new();
    let account_id = create_asset(&ctx, "Assets:BankA:Checking");

    let mut cmd = ctx.command();
    cmd.args([
        "account",
        "set-opened-on",
        &account_id,
        "--on",
        "2024-01-01",
    ]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn set_opened_on_after_existing_postings_warns_about_them() {
    let ctx = TestContext::new();
    let checking = create_asset(&ctx, "Assets:BankA:Checking");
    create_asset(&ctx, "Assets:BankA:Checking:Jar");
    create_asset(&ctx, "Assets:Wallet");
    let add = |account: &str, date: &str| {
        let added = ctx
            .command()
            .args(["--json", "transaction", "add", "--date", date])
            .args(["--description", "Pocket money"])
            .args(["--posting", account, "5", "AUD"])
            .args(["--posting", "Assets:Wallet", "-5", "AUD"])
            .output()
            .expect("add transaction");
        let reply: serde_json::Value = serde_json::from_slice(&added.stdout).expect("valid JSON");
        reply
            .pointer("/value/transaction/id")
            .and_then(serde_json::Value::as_str)
            .expect("id field")
            .to_owned()
    };
    for date in ["2023-05-01", "2023-03-01", "2024-01-01"] {
        add("Assets:BankA:Checking", date);
    }
    add("Assets:BankA:Checking:Jar", "2023-01-01");
    let deleted = add("Assets:BankA:Checking", "2023-02-01");
    ctx.command()
        .args(["transaction", "delete", &deleted])
        .assert()
        .success();

    for on in ["2024-01-01", "2023-03-01"] {
        let mut cmd = ctx.command();
        cmd.args(["account", "set-opened-on", &checking, "--on", on]);
        cmd_snapshot!(ctx, &mut cmd);
    }
}

#[test]
fn set_opened_on_clears_when_omitted() {
    let ctx = TestContext::new();
    let account_id = create_asset(&ctx, "Assets:BankA:Checking");
    ctx.command()
        .args([
            "account",
            "set-opened-on",
            &account_id,
            "--on",
            "2024-01-01",
        ])
        .output()
        .expect("set opened_on");

    let mut cmd = ctx.command();
    cmd.args(["account", "set-opened-on", &account_id]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn archive_rejects_a_parent_with_an_active_child() {
    let ctx = TestContext::new();
    create_asset(&ctx, "Assets:BankA:Checking");
    let bank_a = create_asset(&ctx, "Assets:BankA");

    let mut cmd = ctx.command();
    cmd.args(["account", "archive", &bank_a]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn archive_with_cascade_archives_the_subtree() {
    let ctx = TestContext::new();
    create_asset(&ctx, "Assets:BankA:Checking");
    let bank_a = create_asset(&ctx, "Assets:BankA");

    let mut cmd = ctx.command();
    cmd.args(["account", "archive", &bank_a, "--cascade"]);
    cmd_snapshot!(ctx, &mut cmd);

    let mut list_cmd = ctx.command();
    list_cmd.args(["account", "list"]);
    cmd_snapshot!(ctx, &mut list_cmd);
}

#[test]
fn close_before_the_opening_date_is_rejected() {
    let ctx = TestContext::new();
    let checking = create_asset(&ctx, "Assets:BankA:Checking");

    let mut set_cmd = ctx.command();
    set_cmd
        .args(["account", "set-opened-on", &checking, "--on", "2021-01-01"])
        .output()
        .expect("set opening date");

    let mut cmd = ctx.command();
    cmd.args(["account", "close", &checking, "--on", "2019-01-01"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn set_opened_on_after_the_closing_date_is_rejected() {
    let ctx = TestContext::new();
    let checking = create_asset(&ctx, "Assets:BankA:Checking");

    let mut close_cmd = ctx.command();
    close_cmd
        .args(["account", "close", &checking, "--on", "2020-01-01"])
        .output()
        .expect("close");

    let mut cmd = ctx.command();
    cmd.args(["account", "set-opened-on", &checking, "--on", "2025-01-01"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn closing_an_already_closed_account_exits_three() {
    let ctx = TestContext::new();
    let checking = create_asset(&ctx, "Assets:BankA:Checking");

    let mut close_cmd = ctx.command();
    close_cmd
        .args(["account", "close", &checking, "--on", "2020-01-01"])
        .output()
        .expect("close");

    // Exit 3 is "already in the state you asked for", so a script closing
    // accounts idempotently can tell it from any other failure.
    let mut cmd = ctx.command();
    cmd.args(["account", "close", &checking, "--on", "2020-01-01"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn reopening_an_open_account_exits_four() {
    let ctx = TestContext::new();
    let checking = create_asset(&ctx, "Assets:BankA:Checking");

    // Exit 4 is "not in the state the operation requires", distinct from the
    // exit 3 above.
    let mut cmd = ctx.command();
    cmd.args(["account", "reopen", &checking]);
    cmd_snapshot!(ctx, &mut cmd);
}
