//! The `statement-split` report plugin over a ledger that an import wrote.
//!
//! The plugin's own tests run against an in-memory ledger. These check that the
//! engine gives it the transactions and metadata it reads, and that the host
//! accepts its documents. The plugins come from `mise run build-plugins`.

#![expect(
    clippy::tests_outside_test_module,
    reason = "integration test file — tests/ directory is implicitly cfg(test)"
)]

use crate::cmd_snapshot;
use crate::common::TestContext;
use crate::export;
use crate::export::run_ok;

/// The config of the report, whose card closes on the 15th.
const CONFIG: &str = r#"{
    "account": "Liabilities:Card",
    "close_day": 15,
    "funding": "Assets:Bank:Offset",
    "owners": [
        { "label": "Alex", "tag": "alex", "envelope": "Assets:Bank:Offset:Alex" },
        { "label": "Sam", "tag": "sam", "envelope": "Assets:Bank:Offset:Sam" },
        { "label": "Joint", "envelope": "Assets:Bank:Offset:Joint" }
    ]
}"#;

/// Six purchases on the December statement, and one that the bank processed
/// after the close.
const PURCHASES: &str = r#"
2020-01-01 open Liabilities:Card AUD
2020-01-01 open Assets:Bank:Offset AUD
2020-01-01 open Assets:Bank:Offset:Alex AUD
2020-01-01 open Assets:Bank:Offset:Sam AUD
2020-01-01 open Assets:Bank:Offset:Joint AUD
2020-01-01 open Expenses:Food AUD
2020-01-01 open Expenses:Leisure AUD

2026-12-02 * "Haircut" #alex
  processed: 2026-12-03
  Liabilities:Card  -30.00 AUD
  Expenses:Leisure   30.00 AUD

2026-12-04 * "Wax" #sam
  processed: 2026-12-05
  Liabilities:Card  -60.00 AUD
  Expenses:Leisure   60.00 AUD

2026-12-04 * "Groceries"
  processed: 2026-12-06
  Liabilities:Card  -200.00 AUD
  Expenses:Food      200.00 AUD

2026-12-05 * "Restaurant"
  processed: 2026-12-07
  Liabilities:Card  -100.00 AUD
  Expenses:Food      100.00 AUD

2026-12-08 * "Cinema for Alex" #alex
  processed: 2026-12-09
  Liabilities:Card  -25.00 AUD
  Expenses:Leisure   25.00 AUD

2026-12-08 * "Cinema"
  processed: 2026-12-09
  Liabilities:Card  -60.00 AUD
  Expenses:Leisure   60.00 AUD

2026-12-14 * "Bookshop"
  processed: 2026-12-16
  Liabilities:Card  -12.00 AUD
  Expenses:Leisure   12.00 AUD
"#;

/// A payment that draws each owner's share of [`PURCHASES`].
const PAYMENT: &str = r#"
2026-12-29 * "Card payment"
  processed: 2026-12-29
  Liabilities:Card           475.00 AUD
  Assets:Bank:Offset:Alex    -55.00 AUD
  Assets:Bank:Offset:Sam     -60.00 AUD
  Assets:Bank:Offset:Joint  -360.00 AUD
"#;

/// A purchase that both owners claim, one without a processed date, and a
/// payment that draws both from Joint.
const DOUBTFUL: &str = r#"
2026-12-10 * "Concert" #alex #sam
  processed: 2026-12-11
  Liabilities:Card  -40.00 AUD
  Expenses:Leisure   40.00 AUD

2026-12-12 * "Bakery"
  Liabilities:Card  -8.00 AUD
  Expenses:Food      8.00 AUD

2026-12-29 * "Card payment"
  processed: 2026-12-29
  Liabilities:Card           523.00 AUD
  Assets:Bank:Offset:Alex    -55.00 AUD
  Assets:Bank:Offset:Sam     -60.00 AUD
  Assets:Bank:Offset:Joint  -408.00 AUD
"#;

/// Imports [`PURCHASES`] and `rest` into a new ledger, and saves the report
/// definition `split`.
///
/// # Arguments
///
/// * `rest` - More Beancount entries.
///
/// # Returns
///
/// The ledger's context.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn ledger(rest: &str) -> TestContext {
    let ctx = TestContext::new();
    let write = |name: &str, text: &str| {
        let path = ctx.home_dir.path().join(name);
        std::fs::write(&path, text).expect("write input");
        path.to_str().expect("UTF-8 path").to_owned()
    };
    write("card.beancount", &format!("{PURCHASES}{rest}"));
    let profile = write("profile.json", r#"{ "source_file": "card.beancount" }"#);
    let report = write("split.json", CONFIG);

    run_ok(
        ctx.command(),
        &[
            &["profile", "create", "--name", "card"][..],
            &["--importer", "beancount", "--config", &profile],
        ]
        .concat(),
    );
    let mut import = export::command(&ctx, &["beancount"]);
    import
        .env("BC_IMPORT__DOCUMENTS_ROOT", ctx.home_dir.path())
        .env("BC_BACKUP__DIR", ctx.home_dir.path().join("backups"));
    run_ok(import, &["import", "run", "--profile", "card"]);
    run_ok(
        export::command(&ctx, &["statement-split"]),
        &[
            &["report", "definition", "create", "--name", "split"][..],
            &["--reporter", "statement-split", "--config", &report],
        ]
        .concat(),
    );
    ctx
}

/// The command that runs the report.
///
/// # Arguments
///
/// * `ctx` - The ledger's context.
/// * `statement` - The statement to show, or `overview`.
///
/// # Returns
///
/// The command, not yet run.
fn split(ctx: &TestContext, statement: &str) -> assert_cmd::Command {
    let mut cmd = export::command(ctx, &["statement-split"]);
    cmd.args(["report", "run", "split", "--param"])
        .arg(format!("statement={statement}"));
    cmd
}

#[test]
fn the_example_statement_divides_into_55_60_and_360() {
    let ctx = ledger(PAYMENT);
    cmd_snapshot!(ctx, &mut split(&ctx, "2026-12"));
}

#[test]
fn a_purchase_processed_after_the_close_is_on_the_next_statement() {
    let ctx = ledger(PAYMENT);
    cmd_snapshot!(ctx, &mut split(&ctx, "2027-01"));
}

#[test]
fn a_disputed_and_an_undated_purchase_need_attention() {
    let ctx = ledger(DOUBTFUL);
    cmd_snapshot!(ctx, &mut split(&ctx, "2026-12"));
}

/// Later statements join the overview as time passes, so this checks the rows
/// of the first two and no more. The unpaid one gains a mark when the statement
/// after it closes, so a mark at the end of a row is left out.
#[test]
fn the_overview_charts_and_tables_every_statement() {
    let ctx = ledger(PAYMENT);

    let output = ctx.run(&mut split(&ctx, "overview"));

    let rows: Vec<String> = output
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    for expected in [
        "success: true",
        "Card split: every statement",
        "| Alex | Sam | Joint",
        "2026-12 | 55.00 AUD | 60.00 AUD | 360.00 AUD",
        "2027-01 | 0.00 AUD | 0.00 AUD | 12.00 AUD",
        "Statement | Paid | Expected | Recorded | Largest difference | Status",
        "2027-01 | | 12.00 AUD | | | Not yet paid",
        "2026-12 | 2026-12-29 | 475.00 AUD | 475.00 AUD | 0.00 AUD | Matches",
    ] {
        assert!(
            rows.iter()
                .any(|row| row.strip_suffix(" !").unwrap_or(row) == expected),
            "no `{expected}` in: {output}"
        );
    }
}
