//! E2E: unknown subcommands run `borrow-checker-<name>`.

#![expect(
    clippy::tests_outside_test_module,
    reason = "integration test file — tests/ directory is implicitly cfg(test)"
)]

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt as _;

use pretty_assertions::assert_eq;

/// The child prints where it was told the ledger is.
#[cfg(unix)]
#[rstest::rstest]
#[case::server(&["--server", "http://127.0.0.1:9/"], "unset|http://127.0.0.1:9/|")]
#[case::configured_server(&[], "unset|http://127.0.0.1:8/|configured")]
#[case::local(&["--server", ""], "/ledger/env.db||")]
#[case::local_path(&["--server", "", "--db-path", "/ledger/test.db"], "/ledger/test.db||")]
fn the_chosen_ledger_reaches_the_child(#[case] args: &[&str], #[case] told: &str) {
    let ctx = crate::common::TestContext::new();
    let dir = ctx.home_dir.path();
    crate::config::write_user_config(
        &ctx,
        "[remote]\nurl = \"http://127.0.0.1:8/\"\ntoken = \"configured\"\n",
    );
    let stub = dir.join("borrow-checker-envdump");
    std::fs::write(
        &stub,
        "#!/bin/sh\nprintf '%s' \"${BC_DB__PATH-unset}|$BC_SERVER|$BC_TOKEN\"\n",
    )
    .expect("write");
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).expect("chmod");

    let o = ctx
        .bare_command()
        .env("XDG_CONFIG_HOME", dir.join(".config"))
        .env("PATH", dir)
        .env("BC_DB__PATH", "/ledger/env.db")
        .args(args)
        .arg("envdump")
        .output()
        .expect("run");

    assert!(
        o.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&o.stdout), told);
}

#[test]
fn an_unknown_subcommand_keeps_the_usage_error() {
    let out = assert_cmd::Command::cargo_bin("borrow-checker")
        .expect("bin")
        .arg("frobnicate")
        .output()
        .expect("run");
    assert_eq!(out.status.code(), Some(2_i32));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("unrecognized subcommand 'frobnicate'"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[cfg(unix)]
#[test]
fn help_lists_external_subcommands_on_path() {
    let bin = assert_fs::TempDir::new().expect("tempdir");
    let demo = bin.path().join("borrow-checker-demo");
    std::fs::write(&demo, b"#!/bin/sh\n").expect("write");
    std::fs::set_permissions(&demo, std::fs::Permissions::from_mode(0o755)).expect("chmod");

    let out = assert_cmd::Command::cargo_bin("borrow-checker")
        .expect("bin")
        .env("PATH", bin.path())
        .arg("--help")
        .output()
        .expect("run");

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("External subcommands:\n"), "{stdout}");
    assert!(stdout.contains("\n  demo\n"), "{stdout}");
}
