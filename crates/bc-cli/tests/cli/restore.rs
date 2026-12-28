//! E2E: `borrow-checker restore`.

#![expect(
    clippy::tests_outside_test_module,
    reason = "integration test file — tests/ directory is implicitly cfg(test)"
)]

use std::path::Path;

use assert_cmd::Command;
use pretty_assertions::assert_eq;

use crate::cmd_snapshot;
use crate::common::TestContext;

/// Builds a `borrow-checker` command in `ctx`'s isolated environment, bound to
/// `db_arg`, with an isolated managed backup directory.
///
/// `restore` writes an automatic safety snapshot to the *managed* backup
/// directory, which defaults to a shared per-user platform path. Under the
/// parallel test runner two tests would then write same-second snapshot
/// filenames into that one directory and race on temp-file/rotation deletion
/// (surfacing as `SQLITE_IOERR_DELETE_NOENT`), besides polluting the real user
/// data directory. Pointing `BC_BACKUP__DIR` at a per-test temp directory keeps
/// each test's managed backups isolated.
fn bc(ctx: &TestContext, db_arg: &str, backup_dir: &Path) -> Command {
    let mut cmd = ctx.bare_command();
    cmd.env("BC_BACKUP__DIR", backup_dir);
    cmd.args(["--db-path", db_arg]);
    cmd
}

#[test]
fn restore_from_an_empty_file_leaves_the_ledger_untouched() {
    let ctx = TestContext::new();
    let db = ctx.home_dir.path().join("db.sqlite");
    let db_arg = db.to_str().expect("utf8");
    let bk = ctx.home_dir.path().join("backups");
    let empty = ctx.home_dir.path().join("empty.sqlite");
    std::fs::write(&empty, b"").expect("write empty file");
    create_account(&ctx, db_arg, &bk, "Untouched");

    let refused = bc(&ctx, db_arg, &bk)
        .args(["restore", empty.to_str().expect("utf8")])
        .output()
        .expect("run");

    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert_eq!(refused.status.code(), Some(1_i32), "{stderr}");
    assert!(
        stderr.contains("does not hold a BorrowChecker ledger"),
        "{stderr}"
    );
    let output = |args: &[&str]| {
        let out = bc(&ctx, db_arg, &bk).args(args).output().expect("run");
        String::from_utf8(out.stdout).expect("utf8")
    };
    assert!(output(&["account", "list"]).contains("Untouched"));
    let backups: serde_json::Value =
        serde_json::from_str(&output(&["--json", "backup", "list"])).expect("json");
    assert_eq!(backups.pointer("/value"), Some(&serde_json::json!([])));
    assert!(!ctx.home_dir.path().join("db.sqlite.lock").exists());
}

#[test]
fn restore_replaces_database_from_backup() {
    let ctx = TestContext::new();
    let dir = &ctx.home_dir;
    let db = dir.path().join("db.sqlite");
    let db_arg = db.to_str().expect("utf8");
    let bk = dir.path().join("backups");
    let snap = dir.path().join("snap.sqlite");

    // Seed + snapshot.
    bc(&ctx, db_arg, &bk)
        .args(["account", "list"])
        .assert()
        .success();
    bc(&ctx, db_arg, &bk)
        .args(["backup", "--output", snap.to_str().expect("utf8")])
        .assert()
        .success();

    // Restore should succeed on a valid snapshot.
    bc(&ctx, db_arg, &bk)
        .args(["restore", snap.to_str().expect("utf8")])
        .assert()
        .success();
}

/// Restoring must swap in the *content* of the backup, not stale WAL frames.
///
/// The database is opened in WAL mode, so a leftover `{db}-wal`/`{db}-shm`
/// sidecar from the database being replaced would be replayed by SQLite
/// recovery on the next open. This test writes distinguishable data, backs it
/// up, mutates the live database, restores, then REOPENS and reads: it fails if
/// the sidecars are not cleared (the mutated row would resurrect, or the file
/// would be corrupt and unreadable).
#[test]
fn restore_reopens_with_backup_content_not_stale_wal() {
    let ctx = TestContext::new();
    let dir = &ctx.home_dir;
    let db = dir.path().join("db.sqlite");
    let db_arg = db.to_str().expect("utf8");
    let bk = dir.path().join("backups");
    let snap = dir.path().join("snap.sqlite");

    // Original, distinguishable state: a single account.
    bc(&ctx, db_arg, &bk)
        .args(["account", "create", "AlphaMarker", "--type", "asset"])
        .assert()
        .success();

    // Snapshot the original state to a standalone backup file.
    bc(&ctx, db_arg, &bk)
        .args(["backup", "--output", snap.to_str().expect("utf8")])
        .assert()
        .success();

    // Mutate the live database: add a second account absent from the backup.
    bc(&ctx, db_arg, &bk)
        .args(["account", "create", "BetaMutation", "--type", "asset"])
        .assert()
        .success();

    // Restore from the pre-mutation snapshot.
    bc(&ctx, db_arg, &bk)
        .args(["restore", snap.to_str().expect("utf8")])
        .assert()
        .success();

    // Reopen (fresh process) and read the accounts. The restored content must be
    // live: AlphaMarker present, BetaMutation gone. If stale WAL frames were
    // replayed, BetaMutation would resurrect or the DB would be unreadable.
    let out = bc(&ctx, db_arg, &bk)
        .args(["account", "list"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let listing = String::from_utf8(out).expect("utf8 stdout");

    assert!(
        listing.contains("AlphaMarker"),
        "restored account must be present after reopen; got:\n{listing}"
    );
    assert!(
        !listing.contains("BetaMutation"),
        "post-backup mutation must NOT resurrect via stale WAL; got:\n{listing}"
    );
}

/// The file name of the only backup in the pool.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn pooled_backup(ctx: &TestContext, db_arg: &str, backup_dir: &Path) -> String {
    let out = bc(ctx, db_arg, backup_dir)
        .args(["--json", "backup", "list"])
        .output()
        .expect("run");
    let reply: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    reply
        .pointer("/value/0/file_name")
        .and_then(serde_json::Value::as_str)
        .expect("a pooled backup")
        .to_owned()
}

#[test]
fn restore_takes_the_name_of_a_pooled_backup() {
    let ctx = TestContext::new();
    let db = ctx.home_dir.path().join("db.sqlite");
    let db_arg = db.to_str().expect("utf8");
    let bk = ctx.home_dir.path().join("backups");
    create_account(&ctx, db_arg, &bk, "InBackup");
    bc(&ctx, db_arg, &bk).arg("backup").assert().success();
    let name = pooled_backup(&ctx, db_arg, &bk);
    create_account(&ctx, db_arg, &bk, "AfterBackup");

    bc(&ctx, db_arg, &bk)
        .args(["restore", &name])
        .assert()
        .success();

    assert!(
        !ctx.home_dir
            .path()
            .join("db.sqlite.restore-pending")
            .exists(),
        "the restore is complete"
    );
    let out = bc(&ctx, db_arg, &bk)
        .args(["account", "list"])
        .output()
        .expect("run");
    let listing = String::from_utf8(out.stdout).expect("utf8");
    assert_eq!(
        ["InBackup", "AfterBackup"].map(|account| listing.contains(account)),
        [true, false]
    );
}

#[test]
fn restore_of_an_unknown_name_exits_2() {
    let ctx = TestContext::new();
    let db = ctx.home_dir.path().join("db.sqlite");
    let bk = ctx.home_dir.path().join("backups");
    let mut cmd = bc(&ctx, db.to_str().expect("utf8"), &bk);
    cmd.args(["restore", "20260101-000000000.manual.sqlite"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn restore_refuses_while_the_database_is_locked() {
    let ctx = TestContext::new();
    let db = ctx.home_dir.path().join("db.sqlite");
    let db_arg = db.to_str().expect("utf8");
    let bk = ctx.home_dir.path().join("backups");
    let snap = ctx.home_dir.path().join("snap.sqlite");
    bc(&ctx, db_arg, &bk).arg("backup").assert().success();
    let name = pooled_backup(&ctx, db_arg, &bk);
    bc(&ctx, db_arg, &bk)
        .args(["backup", "--output", snap.to_str().expect("utf8")])
        .assert()
        .success();
    let _held = bc_core::DbLock::acquire(&db).expect("hold lock");

    for source in [snap.to_str().expect("utf8"), &name] {
        let out = bc(&ctx, db_arg, &bk)
            .args(["restore", source])
            .output()
            .expect("run");

        assert_eq!(out.status.code(), Some(1_i32), "{source}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("database is in use"), "{source}: {stderr}");
    }
    // Neither refusal leaves a restore for the next command.
    bc(&ctx, db_arg, &bk)
        .args(["account", "list"])
        .assert()
        .success();
}

/// Creates the asset account `name`.
fn create_account(ctx: &TestContext, db_arg: &str, backup_dir: &Path, name: &str) {
    bc(ctx, db_arg, backup_dir)
        .args(["account", "create", name, "--type", "asset"])
        .assert()
        .success();
}

#[tokio::test]
async fn a_write_after_a_web_restore_survives_the_server_restart() {
    let ctx = TestContext::new();
    let dir = &ctx.home_dir;
    let db = dir.path().join("db.sqlite");
    let db_arg = db.to_str().expect("utf8");
    let bk = dir.path().join("backups");
    let snap = dir.path().join("snap.sqlite");
    create_account(&ctx, db_arg, &bk, "InBackup");
    bc(&ctx, db_arg, &bk)
        .args(["backup", "--output", snap.to_str().expect("utf8")])
        .assert()
        .success();
    create_account(&ctx, db_arg, &bk, "AfterBackup");
    // What the server leaves behind when it exits for a restore.
    std::fs::write(
        dir.path().join("db.sqlite.restore-pending"),
        snap.to_str().expect("utf8"),
    )
    .expect("write marker");

    create_account(&ctx, db_arg, &bk, "AfterRestore");
    let mut settings = bc_config::Settings::default();
    settings.set_db_path(db.clone());
    settings.set_backup_dir(bk.clone());
    let server = bc_service::AppState::open(&settings).await.expect("open");
    server.close().await;
    drop(server);

    let out = bc(&ctx, db_arg, &bk)
        .args(["account", "list"])
        .output()
        .expect("run");
    let listing = String::from_utf8(out.stdout).expect("utf8");
    let listed =
        ["InBackup", "AfterBackup", "AfterRestore"].map(|name| (name, listing.contains(name)));
    assert_eq!(
        listed,
        [
            ("InBackup", true),
            ("AfterBackup", false),
            ("AfterRestore", true)
        ]
    );
}
