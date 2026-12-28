//! Integration tests for the `sync` subcommand.
//!
//! A sweep loads the `csv` importer plugin, which comes from
//! `mise run build-plugins`.

#![expect(
    clippy::tests_outside_test_module,
    reason = "integration test file — tests/ directory is implicitly cfg(test)"
)]

use pretty_assertions::assert_eq;

use crate::cmd_snapshot;
use crate::common::TestContext;
use crate::import::accounts;
use crate::import::batches;
use crate::import::command;
use crate::import::profile;
use crate::import::statement;

#[test]
fn sync_missing_profile_returns_error() {
    let ctx = TestContext::new();

    let mut cmd = ctx.command();
    cmd.args(["sync", "--profile", "nonexistent"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn sync_all_over_no_profiles_reports_zero_and_exits_zero() {
    let ctx = TestContext::new();

    let mut cmd = ctx.command();
    cmd.args(["sync", "--all"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn sync_all_dry_run_over_no_profiles_is_json_clean() {
    let ctx = TestContext::new();

    let mut cmd = ctx.command();
    cmd.args(["--json", "sync", "--all", "--dry-run"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn sync_requires_profile_or_all() {
    let ctx = TestContext::new();

    let mut cmd = ctx.command();
    cmd.args(["sync"]);
    cmd_snapshot!(ctx, &mut cmd);
}

/// The second of three profiles has no source folder.
#[test]
fn a_sweep_reports_the_batches_around_a_failed_profile() {
    let ctx = TestContext::new();
    statement(
        &ctx,
        "Everyday",
        "2026-01.csv",
        &["2026-01-05,Supermarket,-42.50"],
    );
    statement(&ctx, "Savings", "2026-01.csv", &["2026-01-08,Bakery,-1.25"]);
    profile(&ctx, "a-everyday", "Everyday");
    profile(&ctx, "b-gone", "Gone");
    profile(&ctx, "c-savings", "Savings");
    accounts(&ctx, &["Assets:Everyday", "Assets:Savings"]);

    insta::assert_snapshot!(
        "sweep_dry_run_with_a_failure",
        ctx.run(command(&ctx).args(["sync", "--all", "--dry-run"]))
    );
    let swept = command(&ctx).args(["sync", "--all"]).output().expect("ran");

    assert_eq!(swept.status.code(), Some(1_i32));
    let stdout = String::from_utf8_lossy(&swept.stdout);
    let written = batches(&ctx);
    assert_eq!(
        written.len(),
        2,
        "the profiles around the failure committed"
    );
    for batch in written {
        assert!(
            stdout.contains(&batch),
            "{batch} is missing from:\n{stdout}"
        );
    }
    insta::assert_snapshot!(
        "single_profile_failure",
        ctx.run(command(&ctx).args(["sync", "--profile", "b-gone"]))
    );
}
