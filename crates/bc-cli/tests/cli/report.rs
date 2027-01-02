//! Integration tests for the `report` subcommand.

#![expect(
    clippy::tests_outside_test_module,
    reason = "integration test file — tests/ directory is implicitly cfg(test)"
)]

use pretty_assertions::assert_eq;
use rstest::rstest;

use crate::cmd_snapshot;
use crate::common::TestContext;
use crate::export::run_ok;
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
fn net_worth_counts_a_valued_asset_at_its_valuation() {
    let ctx = TestContext::new();

    // Create an asset account with a valuation.
    let out = ctx
        .command()
        .args([
            "--json",
            "account",
            "create",
            "Family Home",
            "--type",
            "asset",
        ])
        .output()
        .expect("create asset account");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    let account_id = json
        .pointer("/value/account/id")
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
        .pointer("/value/account/id")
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

    // Net-worth report should include the asset at its recorded market value.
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
        .pointer("/value/account/id")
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
        .pointer("/value/account/id")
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

// MARK: A mixed ledger

/// Runs a set-up command and checks it succeeds.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn run(ctx: &TestContext, args: &[&str]) {
    let out = ctx.command().args(args).output().expect("command runs");
    assert!(out.status.success(), "{args:?} failed: {out:?}");
}

/// The accounts of [`mixed_ledger`].
const ACCOUNTS: &[&str] = &[
    "Assets:Bank:Everyday",
    "Assets:OldSavings",
    "Assets:Unused",
    "Assets:Wallet",
    "Expenses:Food:Groceries",
    "Expenses:Insurance",
    "Expenses:Travel",
    "Income:Salary",
    "Liabilities:Card",
];

/// The transactions of [`mixed_ledger`]: date, description and the flags after
/// them, separated by spaces.
const ENTRIES: &[(&str, &str, &str)] = &[
    (
        "2026-02-28",
        "Day before the month",
        "--posting Expenses:Food:Groceries 1.00 AUD --posting Liabilities:Card",
    ),
    (
        "2026-03-01",
        "First day of the month",
        "--posting Expenses:Food:Groceries 20.005 AUD --posting Liabilities:Card",
    ),
    (
        "2026-03-02",
        "Salary",
        "--posting Assets:Bank:Everyday 3000.00 AUD --posting Income:Salary",
    ),
    (
        "2026-03-03",
        "Salary in coin",
        "--posting Assets:Wallet 0.5 BTC --posting Income:Salary",
    ),
    (
        "2026-03-05",
        "Savings",
        "--posting Assets:OldSavings 50.00 AUD --posting Assets:Bank:Everyday",
    ),
    (
        "2026-03-10",
        "Refund",
        "--posting Expenses:Food:Groceries -5.00 AUD --posting Liabilities:Card",
    ),
    (
        "2026-03-12",
        "Yearly premium",
        "--posting Expenses:Insurance 1200.00 AUD --spread 2026-01-01 2026-12-31 \
         --posting Assets:Bank:Everyday",
    ),
    (
        "2026-03-20",
        "Trip in two currencies",
        "--tag trip --posting Expenses:Travel 100.00 USD --posting Expenses:Travel 30.00 AUD \
         --posting Assets:Bank:Everyday",
    ),
    (
        "2026-03-20",
        "Same day as the trip",
        "--posting Expenses:Food:Groceries 12.00 AUD --tag trip --posting Expenses:Travel 8.00 EUR \
         --posting Liabilities:Card -12.00 AUD --posting Liabilities:Card -8.00 EUR",
    ),
    (
        "2026-03-31",
        "Last day of the month",
        "--posting Expenses:Food:Groceries 3.00 AUD --posting Liabilities:Card",
    ),
    (
        "2026-04-01",
        "Day after the month",
        "--posting Expenses:Food:Groceries 7.00 AUD --posting Liabilities:Card",
    ),
];

/// Builds a ledger around March 2026 with holdings in four currencies.
///
/// It has an entry on each side of both ends of the month, a refund, an amount
/// finer than a cent, a bill spread over the year, elided legs in one and in
/// two currencies, posting and transaction tags, and an archived account that
/// still holds money.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn mixed_ledger() -> TestContext {
    let ctx = TestContext::new();
    for path in ACCOUNTS {
        run(&ctx, &["account", "create", path]);
    }
    for (date, description, flags) in ENTRIES {
        let mut args = vec!["transaction", "add", "--date", date];
        args.extend(["--description", description]);
        args.extend(flags.split_whitespace());
        run(&ctx, &args);
    }

    let listed = ctx
        .command()
        .args(["--json", "account", "list"])
        .output()
        .expect("list accounts");
    let accounts: serde_json::Value = serde_json::from_slice(&listed.stdout).expect("valid JSON");
    let old_savings = accounts
        .pointer("/value")
        .and_then(serde_json::Value::as_array)
        .and_then(|all| {
            all.iter()
                .find(|a| a.get("name").and_then(serde_json::Value::as_str) == Some("OldSavings"))
        })
        .and_then(|a| a.get("id"))
        .and_then(serde_json::Value::as_str)
        .expect("the account's ID");
    run(&ctx, &["account", "archive", old_savings]);
    ctx
}

/// Every report over one ledger, as text and as JSON.
#[rstest]
#[case::net_worth("net-worth", &["net-worth"])]
#[case::net_worth_usd("net-worth-usd", &["net-worth", "--commodity", "USD"])]
#[case::categories("categories", &["categories", "--date", "2026-03-15"])]
#[case::categories_usd("categories-usd", &["categories", "--date", "2026-03-15", "--commodity", "USD"])]
#[case::categories_elided_account(
    "categories-elided-account",
    &["categories", "--date", "2026-03-15", "--account", "Assets:Bank", "--tag", "trip"]
)]
#[case::categories_two_accounts(
    "categories-two-accounts",
    &["categories", "--date", "2026-03-15", "--account", "Expenses:Food", "--account", "Expenses:Travel"]
)]
#[case::categories_archived_account(
    "categories-archived-account",
    &["categories", "--date", "2026-03-15", "--account", "Assets:OldSavings"]
)]
#[case::categories_tag("categories-tag", &["categories", "--date", "2026-03-15", "--tag", "trip"])]
#[case::categories_the_month_before(
    "categories-the-month-before",
    &["categories", "--date", "2026-02-15"]
)]
#[case::summary("summary", &["summary", "--date", "2026-03-15"])]
fn a_report_over_a_mixed_ledger(#[case] name: &str, #[case] args: &[&str]) {
    let ctx = mixed_ledger();
    let mut text = ctx.command();
    text.arg("report").args(args);
    let mut json = ctx.command();
    json.args(["--json", "report"]).args(args);
    {
        set_snapshot_suffix!("{name}-text");
        cmd_snapshot!(ctx, &mut text);
    }
    set_snapshot_suffix!("{name}-json");
    cmd_snapshot!(ctx, &mut json);
}

/// Without `--commodity`, both reports take the `display-commodity` setting.
#[rstest]
#[case::net_worth("net-worth", "USD", &["net-worth"])]
#[case::categories("categories", "USD", &["categories", "--date", "2026-03-15"])]
#[case::unknown("unknown", "XYZ", &["net-worth"])]
fn a_report_defaults_to_the_display_commodity(
    #[case] name: &str,
    #[case] commodity: &str,
    #[case] args: &[&str],
) {
    set_snapshot_suffix!("{name}");
    let ctx = mixed_ledger();
    let mut cmd = ctx.command();
    cmd.env("BC_DISPLAY_COMMODITY", commodity)
        .arg("report")
        .args(args);
    cmd_snapshot!(ctx, &mut cmd);
}

/// A currency code the registry spells differently, or does not hold.
#[rstest]
#[case::net_worth_lower_case("net-worth-lower-case", &["net-worth", "--commodity", "aud"])]
#[case::net_worth_unknown("net-worth-unknown", &["net-worth", "--commodity", "XYZ"])]
#[case::categories_lower_case(
    "categories-lower-case",
    &["categories", "--date", "2026-03-15", "--commodity", "aud"]
)]
#[case::categories_unknown(
    "categories-unknown",
    &["categories", "--date", "2026-03-15", "--commodity", "XYZ"]
)]
fn a_report_in_an_unusual_currency_code(#[case] name: &str, #[case] args: &[&str]) {
    set_snapshot_suffix!("{name}");
    let ctx = mixed_ledger();
    let mut cmd = ctx.command();
    cmd.arg("report").args(args);
    cmd_snapshot!(ctx, &mut cmd);
}

// MARK: Plugin reports

/// A command in the home directory of `ctx` that loads the fixture report
/// plugin.
fn with_fixture(ctx: &TestContext) -> assert_cmd::Command {
    let mut cmd = crate::export::command(ctx, &["fixture"]);
    cmd.current_dir(ctx.home_dir.path());
    cmd
}

/// Saves the definition `demo`, whose config tells the fixture plugin to do
/// `mode`. The plugin is not loaded, which saves the time to compile it.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn define(ctx: &TestContext, mode: &str) {
    let config = ctx.home_dir.path().join("demo.toml");
    std::fs::write(&config, format!("mode = \"{mode}\"\n")).expect("write config");
    let config_path = config.to_str().expect("UTF-8 path");
    run_ok(
        ctx.command(),
        &[
            "report",
            "definition",
            "create",
            "--name",
            "demo",
            "--reporter",
            "fixture",
            "--config",
            config_path,
        ],
    );
}

#[test]
fn report_definition_create_list_show_edit_remove() {
    let ctx = TestContext::new();
    let write = |name: &str, text: &str| {
        std::fs::write(ctx.home_dir.path().join(name), text).expect("write config");
    };
    write("all.toml", "mode = \"all\"\n");
    write("refused.json", r#"{"mode": "\u001b[31mred"}"#);
    let step = |mut cmd: assert_cmd::Command, name: &str, args: &str| {
        set_snapshot_suffix!("{name}");
        cmd.args(["report", "definition"]).args(args.split(' '));
        cmd_snapshot!(ctx, &mut cmd);
    };

    step(
        with_fixture(&ctx),
        "1-create",
        "create --name demo --reporter fixture --config all.toml",
    );
    step(with_fixture(&ctx), "2-list", "list");
    step(ctx.command(), "3-show", "show demo");
    step(
        with_fixture(&ctx),
        "4-edit-refused",
        "edit demo --config refused.json",
    );
    step(ctx.command(), "5-edit-nothing", "edit demo");
    step(
        ctx.command(),
        "6-edit",
        "edit demo --name other --reporter absent",
    );
    step(ctx.command(), "7-list-not-installed", "list");
    step(ctx.command(), "8-remove", "remove other");
    step(ctx.command(), "9-list-empty", "list");
}

/// The warning that the plugin is not installed quotes the name too.
#[test]
fn report_definition_drops_the_control_characters_of_a_reporter_name() {
    let ctx = TestContext::new();
    let config = ctx.home_dir.path().join("demo.json");
    std::fs::write(&config, "{}").expect("write config");
    let mut create = ctx.command();
    create
        .args(["report", "definition", "create", "--name", "demo"])
        .args(["--reporter", "\u{1b}[31mred\nmode", "--config"])
        .arg(&config);
    let mut list = ctx.command();
    list.args(["report", "definition", "list"]);
    let mut show = ctx.command();
    show.args(["report", "definition", "show", "demo"]);

    for (step, cmd) in [
        ("1-create", &mut create),
        ("2-list", &mut list),
        ("3-show", &mut show),
    ] {
        let shown = ctx.run(cmd);
        assert!(!shown.contains('\u{1b}'), "{shown:?}");
        set_snapshot_suffix!("{step}");
        insta::assert_snapshot!(shown);
    }
}

#[test]
fn report_run_prints_the_fixture_document() {
    let ctx = TestContext::new();
    for path in ["Assets", "Expenses"] {
        run_ok(ctx.command(), &["account", "create", path]);
    }
    for (date, description, out, back) in [
        ("2026-06-02", "Supermarket", "-50.00", "50.00"),
        ("2026-07-15", "Cinema", "-18.00", "18.00"),
    ] {
        let posted = ["--posting", "Assets", out, "AUD"];
        let counter = ["--posting", "Expenses", back, "AUD"];
        let add = ["transaction", "add", "--tag", "leisure", "--date", date];
        let named = ["--description", description];
        run_ok(
            ctx.command(),
            &[&add[..], &named, &posted, &counter].concat(),
        );
    }
    define(&ctx, "all");

    let mut cmd = with_fixture(&ctx);
    cmd.args(["report", "run", "demo", "--param", "title=Hello"]);

    // The plugin prints the date of the run.
    let today = (r"Today \d{4}-\d{2}-\d{2}", "Today [DATE]");
    insta::with_settings!({ filters => vec![today] }, {
        cmd_snapshot!(ctx, &mut cmd);
    });
}

#[rstest]
#[case::undeclared_param("all", &["demo", "--param", "colour=red"], 1_i32, &["'colour'", "title, period"])]
#[case::missing_definition("all", &["absent"], 2_i32, &["absent"])]
#[case::spinning_plugin("spin", &["demo"], 1_i32, &["fixture", "time"])]
fn report_run_that_fails_says_why(
    #[case] mode: &str,
    #[case] args: &[&str],
    #[case] code: i32,
    #[case] reasons: &[&str],
) {
    let ctx = TestContext::new();
    define(&ctx, mode);

    let output = with_fixture(&ctx)
        .args(["report", "run"])
        .args(args)
        .output()
        .expect("command ran");

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(code), "{stderr}");
    for reason in reasons {
        assert!(stderr.contains(reason), "no `{reason}` in: {stderr}");
    }
}
