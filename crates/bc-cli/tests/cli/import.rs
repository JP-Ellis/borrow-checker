//! Integration tests for the `import` subcommand.
//!
//! A run loads the `csv` importer plugin, which comes from
//! `mise run build-plugins`.

#![expect(
    clippy::tests_outside_test_module,
    reason = "integration test file — tests/ directory is implicitly cfg(test)"
)]

use assert_cmd::Command;
use pretty_assertions::assert_eq;
use rstest::rstest;

use crate::cmd_snapshot;
use crate::common::TestContext;
use crate::export;
use crate::export::run_ok;
use crate::set_snapshot_suffix;

/// A command that loads the `csv` importer. Its documents root and backup
/// directory are `docs` and `backups` in the test's home.
pub(crate) fn command(ctx: &TestContext) -> Command {
    let mut cmd = export::command(ctx, &["csv"]);
    cmd.env(
        "BC_IMPORT__DOCUMENTS_ROOT",
        ctx.home_dir.path().join("docs"),
    );
    cmd.env("BC_BACKUP__DIR", ctx.home_dir.path().join("backups"));
    cmd
}

/// Writes `rows` as the statement `docs/<folder>/<file>`.
#[expect(clippy::expect_used, reason = "test helper panics on setup failure")]
pub(crate) fn statement(ctx: &TestContext, folder: &str, file: &str, rows: &[&str]) {
    let dir = ctx.home_dir.path().join("docs").join(folder);
    std::fs::create_dir_all(&dir).expect("create statement folder");
    let text = format!("Date,Description,Amount\n{}\n", rows.join("\n"));
    std::fs::write(dir.join(file), text).expect("write statement");
}

/// Creates profile `name`, which reads `docs/<folder>` into `Assets:<folder>`
/// with the opposite leg on `Expenses:Food`.
pub(crate) fn profile(ctx: &TestContext, name: &str, folder: &str) {
    profile_over(ctx, name, folder, false);
}

/// Creates a [`profile`] whose `files_overlap` is as given.
fn profile_over(ctx: &TestContext, name: &str, folder: &str, files_overlap: bool) {
    create_profile(
        ctx,
        name,
        folder,
        &serde_json::json!({ "files_overlap": files_overlap }),
    );
}

/// Creates a [`profile`] whose config has the fields of `extra` too.
fn create_profile(ctx: &TestContext, name: &str, folder: &str, extra: &serde_json::Value) {
    let path = config(ctx, name, folder, extra);
    run_ok(
        ctx.command(),
        &[
            "profile",
            "create",
            "--name",
            name,
            "--importer",
            "csv",
            "--config",
            &path,
        ],
    );
}

/// Writes the config of a [`create_profile`] profile, and returns its path.
#[expect(clippy::expect_used, reason = "test helper panics on setup failure")]
fn config(ctx: &TestContext, name: &str, folder: &str, extra: &serde_json::Value) -> String {
    let amount = serde_json::json!({ "style": "single", "column": "Amount" });
    let mut config = serde_json::json!({
        "account": format!("Assets:{folder}"),
        "source_dir": folder,
        "source_glob": "*.csv",
        "date_column": "Date",
        "date_format": "%Y-%m-%d",
        "description_column": "Description",
        "amount_columns": amount,
        "commodity": "AUD",
        "extra_legs": [{
            "account": "Expenses:Food",
            "amount_columns": amount,
            "commodity": { "source": "fixed", "code": "AUD" },
            "negate": true,
        }],
    });
    config
        .as_object_mut()
        .expect("an object")
        .extend(extra.as_object().expect("an object").clone());
    let path = ctx.home_dir.path().join(format!("{name}.json"));
    std::fs::write(&path, config.to_string()).expect("write config");
    path.to_str().expect("UTF-8 path").to_owned()
}

/// Creates each account in `paths`.
pub(crate) fn accounts(ctx: &TestContext, paths: &[&str]) {
    for path in paths {
        run_ok(ctx.command(), &["account", "create", path]);
    }
}

/// The batch IDs in the `import list` table, newest first.
#[expect(clippy::expect_used, reason = "test helper panics on setup failure")]
pub(crate) fn batches(ctx: &TestContext) -> Vec<String> {
    let output = ctx
        .command()
        .args(["import", "list"])
        .output()
        .expect("command ran");
    String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .filter(|word| word.starts_with("import_batch_"))
        .map(str::to_owned)
        .collect()
}

/// Formats the output of `args` through a command that loads the importer.
fn output(ctx: &TestContext, args: &[&str]) -> String {
    ctx.run(command(ctx).args(args))
}

#[test]
fn uploads_go_in_order_past_a_refused_file() {
    let ctx = TestContext::new();
    let home = ctx.home_dir.path();
    for (path, text) in [
        ("docs/Everyday/readme.txt", ""),
        ("new/june.csv", "invented"),
        ("other/june.csv", "different"),
        ("new/july.csv", "invented"),
    ] {
        let file = home.join(path);
        std::fs::create_dir_all(file.parent().expect("a parent")).expect("create folder");
        std::fs::write(file, text).expect("write file");
    }
    profile(&ctx, "everyday", "Everyday");
    let upload = |paths: &[&str]| {
        let mut cmd = command(&ctx);
        cmd.current_dir(home)
            .args(["import", "upload", "--profile", "everyday"])
            .args(paths);
        cmd
    };

    insta::assert_snapshot!(
        "upload_mixed",
        ctx.run(&mut upload(&[
            "new/june.csv",
            "other/june.csv",
            "new",
            "new/july.csv"
        ]))
    );
    insta::assert_snapshot!(
        "upload_mixed_json",
        ctx.run(upload(&["other/june.csv", "new/june.csv"]).arg("--json"))
    );
    assert_eq!(
        std::fs::read_to_string(home.join("docs/Everyday/june.csv")).expect("read"),
        "invented"
    );
}

#[test]
fn an_upload_dry_run_plans_new_files_with_the_stored_ones_and_stores_nothing() {
    let ctx = TestContext::new();
    let home = ctx.home_dir.path();
    let coffee = "2026-06-30,Coffee,-4.00";
    statement(&ctx, "Everyday", "june.csv", &[coffee]);
    profile(&ctx, "everyday", "Everyday");
    accounts(&ctx, &["Assets:Everyday", "Expenses:Food"]);
    output(&ctx, &["import", "run", "--profile", "everyday"]);
    for (path, rows) in [
        // A row equal to a stored one in another file is a second purchase.
        (
            "new/july.csv",
            "2026-06-30,Coffee,-4.00\n2026-07-01,Supermarket,-42.50",
        ),
        ("new/broken.csv", "01/07/2026,Supermarket,-1.00"),
        ("other/june.csv", "2026-06-30,Coffee,-5.00"),
    ] {
        let file = home.join(path);
        std::fs::create_dir_all(file.parent().expect("a parent")).expect("create folder");
        std::fs::write(file, format!("Date,Description,Amount\n{rows}\n")).expect("write file");
    }
    let check = |paths: &[&str]| {
        ctx.run(
            command(&ctx)
                .current_dir(home)
                .args(["import", "upload", "--dry-run", "--profile", "everyday"])
                .args(paths),
        )
    };

    insta::assert_snapshot!("upload_dry_run_clean", check(&["new/july.csv"]));
    profile(&ctx, "fresh", "Fresh");
    let first = ctx.run(
        command(&ctx)
            .current_dir(home)
            .args(["import", "upload", "--dry-run", "--profile", "fresh"])
            .arg("new/july.csv"),
    );
    insta::assert_snapshot!("upload_dry_run_without_a_folder", first);
    assert!(!home.join("docs/Fresh").exists());
    insta::assert_snapshot!("upload_dry_run_unreadable", check(&["new/broken.csv"]));
    insta::assert_snapshot!("upload_dry_run_refused", check(&["other/june.csv", "new"]));

    let stored: Vec<_> = std::fs::read_dir(home.join("docs/Everyday"))
        .expect("read dir")
        .map(|entry| entry.expect("entry").file_name())
        .collect();
    assert_eq!(stored, ["june.csv"]);
    assert_eq!(batches(&ctx).len(), 1);
}

#[test]
fn a_file_is_removable_unless_the_ledger_rests_on_it() {
    let ctx = TestContext::new();
    let coffee = "2026-06-30,Coffee,-4.00";
    profile(&ctx, "everyday", "Everyday");
    accounts(&ctx, &["Assets:Everyday", "Expenses:Food"]);
    statement(&ctx, "Everyday", "june.csv", &[coffee]);
    output(&ctx, &["import", "run", "--profile", "everyday"]);
    // Sorts before the imported file and repeats its row.
    statement(&ctx, "Everyday", "copy.csv", &[coffee]);
    statement(&ctx, "Everyday", "broken.csv", &["30/06/2026,Coffee,-4.00"]);
    statement(&ctx, "Everyday", "notes.txt", &[]);
    let remove = |file| output(&ctx, &["import", "remove", "--profile", "everyday", file]);
    let files = || output(&ctx, &["import", "files", "--profile", "everyday"]);

    insta::assert_snapshot!("files_listed", files());
    insta::assert_snapshot!("remove_unused", remove("copy.csv"));
    insta::assert_snapshot!("remove_unreadable", remove("broken.csv"));
    insta::assert_snapshot!("remove_imported", remove("june.csv"));
    insta::assert_snapshot!("remove_missing", remove("july.csv"));
    insta::assert_snapshot!("remove_not_a_statement", remove("notes.txt"));
    insta::assert_snapshot!("files_after_removals", files());

    let batch = batches(&ctx).remove(0);
    output(&ctx, &["import", "discard", &batch]);
    insta::assert_snapshot!("remove_after_discard", remove("june.csv"));
    insta::assert_snapshot!("files_none", files());

    std::fs::remove_dir_all(ctx.home_dir.path().join("docs/Everyday")).expect("remove folder");
    insta::assert_snapshot!("files_none", files());
    insta::assert_snapshot!("remove_missing", remove("july.csv"));
    assert!(!ctx.home_dir.path().join("docs/Everyday").exists());
}

#[test]
fn a_file_is_kept_when_the_profile_no_longer_parses_and_has_a_batch() {
    let ctx = TestContext::new();
    profile(&ctx, "everyday", "Everyday");
    accounts(&ctx, &["Assets:Everyday", "Expenses:Food"]);
    statement(&ctx, "Everyday", "june.csv", &["2026-06-30,Coffee,-4.00"]);
    output(&ctx, &["import", "run", "--profile", "everyday"]);
    let config = ctx.home_dir.path().join("broken.json");
    std::fs::write(
        &config,
        r#"{"account":"Assets:Everyday","source_dir":"Everyday","source_glob":"*.csv"}"#,
    )
    .expect("write config");
    let config_path = config.to_str().expect("UTF-8 path");
    output(
        &ctx,
        &["profile", "edit", "everyday", "--config", config_path],
    );

    let remove = ["import", "remove", "--profile", "everyday", "june.csv"];
    insta::assert_snapshot!(output(&ctx, &remove));

    // A batch forgets a profile that is removed.
    run_ok(ctx.command(), &["profile", "remove", "everyday"]);
    let again = [
        "--name",
        "everyday",
        "--importer",
        "csv",
        "--config",
        config_path,
    ];
    run_ok(
        ctx.command(),
        &[&["profile", "create"], again.as_slice()].concat(),
    );
    insta::assert_snapshot!("remove_after_profile_recreated", output(&ctx, &remove));
}

#[test]
fn a_file_is_kept_when_its_imported_rows_are_no_longer_recognised() {
    let ctx = TestContext::new();
    profile(&ctx, "everyday", "Everyday");
    accounts(&ctx, &["Assets:Everyday", "Assets:Other", "Expenses:Food"]);
    statement(&ctx, "Everyday", "june.csv", &["2026-06-30,Coffee,-4.00"]);
    output(&ctx, &["import", "run", "--profile", "everyday"]);
    let original =
        std::fs::read_to_string(ctx.home_dir.path().join("everyday.json")).expect("read config");
    let elsewhere = ctx.home_dir.path().join("elsewhere.json");
    std::fs::write(
        &elsewhere,
        original
            .replace("Assets:Everyday", "Assets:Other")
            .replace("Expenses:Food", "Assets:Other")
            .replace(r#":"Everyday""#, r#":"./Everyday""#),
    )
    .expect("write config");
    let config = elsewhere.to_str().expect("UTF-8 path");
    let remove = |name| output(&ctx, &["import", "remove", "--profile", name, "june.csv"]);

    let second = ["--name", "second", "--importer", "csv", "--config", config];
    run_ok(
        ctx.command(),
        &[&["profile", "create"], second.as_slice()].concat(),
    );
    insta::assert_snapshot!("remove_imported_by_another_profile", remove("second"));
    run_ok(ctx.command(), &["profile", "remove", "second"]);

    output(&ctx, &["profile", "edit", "everyday", "--config", config]);
    insta::assert_snapshot!("remove_after_profile_edit", remove("everyday"));
    assert!(ctx.home_dir.path().join("docs/Everyday/june.csv").exists());
}

#[test]
fn an_upload_dry_run_follows_the_includes_of_a_ledger() {
    let ctx = TestContext::new();
    let home = ctx.home_dir.path();
    let entry = |day: u8, payee: &str| {
        format!(
            "2026-06-0{day} * \"{payee}\"\n  Assets:Cash  -1.00 AUD\n  Expenses:Food  1.00 AUD\n"
        )
    };
    for (path, text) in [
        ("docs/books/beside.bean", entry(1, "Beside")),
        ("docs/books/below/part.bean", entry(2, "Below")),
        ("docs/above.bean", entry(3, "Above")),
        (
            "new/main.bean",
            "include \"beside.bean\"\ninclude \"below/part.bean\"\ninclude \"../above.bean\"\n"
                .to_owned(),
        ),
        (
            "books.json",
            r#"{"source_file":"books/main.bean"}"#.to_owned(),
        ),
    ] {
        let file = home.join(path);
        std::fs::create_dir_all(file.parent().expect("a parent")).expect("create folder");
        std::fs::write(file, text).expect("write file");
    }
    accounts(&ctx, &["Assets:Cash", "Expenses:Food"]);
    let ledger = |args: &[&str]| {
        let mut cmd = export::command(&ctx, &["beancount"]);
        cmd.env("BC_IMPORT__DOCUMENTS_ROOT", home.join("docs"))
            .current_dir(home)
            .args(args);
        cmd
    };
    run_ok(
        ledger(&[]),
        &[
            "profile",
            "create",
            "--name",
            "books",
            "--importer",
            "beancount",
            "--config",
            "books.json",
        ],
    );

    insta::assert_snapshot!(ctx.run(&mut ledger(&[
        "import",
        "upload",
        "--dry-run",
        "--profile",
        "books",
        "new/main.bean",
    ])));
    assert!(!home.join("docs/books/main.bean").exists());
}

#[test]
fn import_missing_profile_returns_error() {
    let ctx = TestContext::new();

    let mut cmd = ctx.command();
    cmd.args(["import", "run", "--profile", "nonexistent"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn rejected_on_an_empty_ledger() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args(["import", "rejected"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn rejected_on_an_empty_ledger_as_json() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args(["--json", "import", "rejected"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn rejected_for_an_unknown_account_is_an_error() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args(["import", "rejected", "--account", "Assets:Nowhere"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn release_of_an_unknown_group_is_an_error() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args([
        "import",
        "rejected",
        "release",
        "transaction_01h455vb4pex5vsknk084sn02q",
    ]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn release_of_a_malformed_id_is_an_error() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args(["import", "rejected", "release", "nonsense"]);
    cmd_snapshot!(ctx, &mut cmd);
}

#[test]
fn a_run_writes_what_its_dry_run_shows_and_a_rerun_writes_nothing() {
    let ctx = TestContext::new();
    statement(
        &ctx,
        "Everyday",
        "2026-01.csv",
        &[
            "2026-01-05,Supermarket,-42.50",
            "2026-01-06,Corner store,-7.00",
        ],
    );
    profile(&ctx, "everyday", "Everyday");
    accounts(&ctx, &["Assets:Everyday"]);
    let run = ["import", "run", "--profile", "everyday"];
    let dry_run = [run.as_slice(), &["--dry-run"]].concat();

    insta::assert_snapshot!("dry_run_with_a_blocker", output(&ctx, &dry_run));
    assert_eq!(
        batches(&ctx),
        Vec::<String>::new(),
        "a dry run writes nothing"
    );
    insta::assert_snapshot!("run_that_skips_a_leg", output(&ctx, &run));
    insta::assert_snapshot!("rerun_with_nothing_new", output(&ctx, &run));
    accounts(&ctx, &["Expenses:Food"]);
    insta::assert_snapshot!("dry_run_that_attaches", output(&ctx, &dry_run));
}

#[test]
fn a_column_mapped_later_fills_the_rows_already_imported() {
    let ctx = TestContext::new();
    statement(
        &ctx,
        "Everyday",
        "2026-01.csv",
        &[
            "2026-01-05,Supermarket,-42.50",
            "2026-01-06,Corner store,-7.00",
        ],
    );
    profile(&ctx, "everyday", "Everyday");
    accounts(&ctx, &["Assets:Everyday", "Expenses:Food"]);
    let run = ["import", "run", "--profile", "everyday"];
    run_ok(command(&ctx), &run);
    let mapped = config(
        &ctx,
        "mapped",
        "Everyday",
        &serde_json::json!({
            "metadata_columns": [{ "key": "payee", "column": "Description" }],
        }),
    );
    run_ok(
        ctx.command(),
        &["profile", "edit", "everyday", "--config", &mapped],
    );
    let fill = [run.as_slice(), &["--fill-metadata"]].concat();

    insta::assert_snapshot!(
        "fill_dry_run",
        output(&ctx, &[fill.as_slice(), &["--dry-run"]].concat())
    );
    insta::assert_snapshot!("fill", output(&ctx, &fill));
    insta::assert_snapshot!("fill_again", output(&ctx, &fill));
}

#[test]
fn a_newer_full_history_export_adds_only_its_new_rows() {
    let ctx = TestContext::new();
    let old = ["2026-10-10,Estimate,-5.00", "2026-09-29,Supermarket,-42.50"];
    let new = [
        "2026-11-05,Supermarket,-9.00",
        "2026-09-30,Corner store,-7.00",
        "2026-09-29,Supermarket,-42.50",
    ];
    profile_over(&ctx, "everyday", "Everyday", true);
    accounts(&ctx, &["Assets:Everyday", "Expenses:Food"]);
    let run = ["import", "run", "--profile", "everyday"];

    statement(&ctx, "Everyday", "10102026.csv", &old);
    output(&ctx, &run);
    statement(&ctx, "Everyday", "01012027.csv", &new);

    insta::assert_snapshot!(output(&ctx, &run));
}

#[test]
fn a_run_imports_the_files_that_parse_and_exits_five() {
    let ctx = TestContext::new();
    statement(
        &ctx,
        "Everyday",
        "2026-01.csv",
        &["2026-01-05,Supermarket,-42.50"],
    );
    statement(
        &ctx,
        "Everyday",
        "2026-02.csv",
        &["05/02/2026,Supermarket,-1.00"],
    );
    profile(&ctx, "everyday", "Everyday");
    accounts(&ctx, &["Assets:Everyday", "Expenses:Food"]);

    insta::assert_snapshot!(output(&ctx, &["import", "run", "--profile", "everyday"]));
    assert_eq!(batches(&ctx).len(), 1);
}

#[test]
fn a_run_without_its_source_writes_nothing() {
    let ctx = TestContext::new();
    std::fs::create_dir_all(ctx.home_dir.path().join("docs")).expect("create documents root");
    profile(&ctx, "everyday", "Everyday");

    insta::assert_snapshot!(output(&ctx, &["import", "run", "--profile", "everyday"]));
    assert_eq!(batches(&ctx), Vec::<String>::new());
    assert!(
        !ctx.home_dir.path().join("backups").exists(),
        "a run that writes nothing takes no snapshot"
    );
}

#[test]
fn a_discard_waits_for_the_batches_built_on_it() {
    let ctx = TestContext::new();
    statement(
        &ctx,
        "Everyday",
        "2026-01.csv",
        &["2026-01-05,Supermarket,-42.50"],
    );
    profile(&ctx, "everyday", "Everyday");
    accounts(&ctx, &["Assets:Everyday"]);
    let run = ["import", "run", "--profile", "everyday"];
    run_ok(command(&ctx), &run);
    accounts(&ctx, &["Expenses:Food"]);
    run_ok(command(&ctx), &run);
    let ids = batches(&ctx);
    let [newer, older] = ids.as_slice() else {
        panic!("expected two batches, got {ids:?}");
    };

    let discard = |id: &str| {
        let mut cmd = ctx.command();
        cmd.env("BC_BACKUP__DIR", ctx.home_dir.path().join("backups"));
        ctx.run(cmd.args(["import", "discard", id]))
    };
    insta::assert_snapshot!("discard_blocked", discard(older));
    insta::assert_snapshot!("discard_of_the_dependant", discard(newer));
    insta::assert_snapshot!("discard_once_free", discard(older));
    insta::assert_snapshot!("discard_again", discard(older));
}

#[rstest]
#[case::malformed("not-a-batch")]
#[case::unknown("import_batch_01h455vb4pex5vsknk084sn02q")]
fn discard_of_no_batch_is_an_error(#[case] id: &str) {
    let ctx = TestContext::new();
    set_snapshot_suffix!("{}", id.split('_').next().unwrap_or_default());
    cmd_snapshot!(ctx, ctx.command().args(["import", "discard", id]));
}
