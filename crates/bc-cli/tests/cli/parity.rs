//! Sessions that each run twice, on a local ledger and through a server on a
//! copy of it. Stdout and exit codes must match.
//!
//! A debug build is slow to compile plugins, and every command that uses one
//! compiles them all, which takes most of the time. Each group of commands is a
//! test of its own, so that they run side by side.
//!
//! The sessions load the importer, exporter and report plugins, which come from
//! `mise run build-plugins`.

use core::fmt::Write as _;
use std::path::Path;

use assert_cmd::Command;
use assert_fs::TempDir;
use pretty_assertions::assert_eq;
use regex::Regex;
use rstest::rstest;

use crate::common;
use crate::common::TestContext;
use crate::config::ledger_config;
use crate::config::write_user_config;
use crate::export::run_ok;
use crate::export::stage_plugins;
use crate::remote::Server;
use crate::remote::TOKEN;
use crate::remote::files_under;

/// Settings that change a figure, for the machine that holds the ledger.
const LEDGER_SETTINGS: &str = r#"
display-commodity = "USD"
[financial-year]
start-month = 10
[periods]
fortnightly-anchor = "2026-01-05"
"#;

/// The same settings on the client, whose values must not count.
const CLIENT_SETTINGS: &str = r#"
display-commodity = "EUR"
[financial-year]
start-month = 4
[periods]
fortnightly-anchor = "2026-01-12"
"#;

/// What masks an ID, a time, or the padding around one.
const MASKS: [(&str, &str); 7] = [
    ("source_ref_[0-9a-z]{26}", "[SOURCE_REF]"),
    (r"\d{8}-\d{9}", "[STAMP]"),
    (r"\d{4}-\d{2}-\d{2}T[\d:.]+[^\s\x22]*", "[TIMESTAMP]"),
    // A table column is as wide as the values masked above.
    (" {2,}", " "),
    ("-{2,}", "--"),
    ("={2,}", "=="),
    // Two copies of a ledger can differ by a page.
    (r#"(?m)(\| |"size_bytes": )\d{5,}$"#, "${1}[SIZE]"),
];

/// Runs commands and records what each printed and how it exited.
struct Session<'a> {
    /// Home of the machine that holds the ledger, whose paths are masked.
    ledger: &'a TestContext,
    /// Home of the machine that runs the CLI.
    home: &'a Path,
    /// Working directory, for the files the CLI reads and writes.
    files: TempDir,
    /// Transaction handles of the last export, which are random.
    handles: Vec<String>,
    /// Patterns that differ between two runs of one session, and their labels.
    masks: Vec<(Regex, &'static str)>,
    /// Every command, its exit code and its masked stdout.
    transcript: String,
}

impl<'a> Session<'a> {
    /// Starts a session.
    #[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
    fn new(ledger: &'a TestContext, home: &'a Path) -> Self {
        Self {
            ledger,
            home,
            files: TempDir::new().expect("tempdir"),
            handles: Vec::new(),
            masks: MASKS
                .iter()
                .map(|&(pattern, label)| (Regex::new(pattern).expect("valid regex"), label))
                .collect(),
            transcript: String::new(),
        }
    }

    /// Runs `args`, which must exit with `code`, and returns the raw stdout.
    #[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
    #[expect(clippy::print_stderr, reason = "shown when the test fails")]
    fn exits(&mut self, code: i32, args: &[&str]) -> String {
        let mut cmd = Command::from_std(common::cli(self.home));
        cmd.env("XDG_CONFIG_HOME", self.home.join(".config"))
            .current_dir(self.files.path())
            .args(args);
        // A command gets only the plugins it uses. On the client the directory
        // is absent.
        let has = |words: &[&str]| args.iter().any(|arg| words.contains(arg));
        let plugins = if has(&["plugin"]) {
            "plugins"
        } else if has(&["report"]) && has(&["definition", "describe", "run"]) {
            "fixture"
        } else if has(&["export", "apply"]) {
            "beancount"
        } else if has(&["run", "sync", "profile", "upload", "files", "remove"]) {
            "csv"
        } else {
            "none"
        };
        cmd.env("BORROW_CHECKER_PLUGIN_DIR", self.home.join(plugins));
        // A test that times out shows the command that did not return.
        eprint!("{} ...", args.join(" "));
        let output = cmd.output().expect("command ran");
        eprintln!(" {}", output.status);
        let stdout = String::from_utf8(output.stdout).expect("UTF-8 stdout");
        assert_eq!(
            output.status.code(),
            Some(code),
            "{args:?}\n{stdout}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let command = self.mask(args.join(" "));
        let mut shown = self.mask(stdout.clone());
        if args.contains(&"plugin") {
            // Plugins are listed in the order the directory gives them.
            let mut lines: Vec<&str> = shown.lines().collect();
            lines.sort_unstable();
            shown = lines.join("\n");
        }
        writeln!(self.transcript, "$ {command}\nexit {code}\n{shown}").expect("write");
        stdout
    }

    /// Runs `args`, which must succeed.
    fn ok(&mut self, args: &[&str]) -> String {
        self.exits(0, args)
    }

    /// Runs a read twice: for a person, then as JSON.
    fn show(&mut self, args: &[&str]) -> String {
        self.ok(args);
        self.ok(&[&["--json"], args].concat())
    }

    /// Masks what differs between two runs of one session.
    #[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
    fn mask(&self, text: String) -> String {
        let mut masked = self.ledger.filter(text);
        for handle in &self.handles {
            // A handle can spell part of a word, such as `act`, so match it only
            // in an export and as the second column of an apply.
            masked = Regex::new(&format!(r#"(?m)(bc: "|^\w+ +){handle}\b"#))
                .expect("valid regex")
                .replace_all(&masked, "${1}[HANDLE]")
                .into_owned();
        }
        for (pattern, label) in &self.masks {
            masked = pattern.replace_all(&masked, *label).into_owned();
        }
        masked
    }

    /// Writes `text` as `name` in the working directory.
    #[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.files.path().join(name), text).expect("write file");
    }

    /// Reads `name` from the working directory.
    #[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.files.path().join(name)).expect("read file")
    }
}

/// The first match of `pattern` in `text`.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn first_match(text: &str, pattern: &str) -> String {
    Regex::new(pattern)
        .expect("valid regex")
        .find(text)
        .expect("a match in the output")
        .as_str()
        .to_owned()
}

/// The first ID in `text` with `prefix`.
fn first_id(text: &str, prefix: &str) -> String {
    first_match(text, &format!("{prefix}_[0-9a-z]{{26}}"))
}

/// `account` and `asset`.
fn accounts_and_assets(s: &mut Session<'_>) {
    let [old, savings] = ["Assets:Old", "Assets:Savings"].map(|path| {
        let created = s.ok(&["--json", "account", "create", path]);
        first_id(&created, "account")
    });
    s.ok(&[
        "account",
        "create",
        "Assets:House",
        "--acquisition-date",
        "2020-01-01",
        "--acquisition-cost",
        "5000.00",
        "AUD",
        "--depreciation-policy",
        "straight-line",
        "--annual-rate",
        "0.025",
    ]);
    s.ok(&["tag", "create", "bank:mutual"]);
    s.ok(&["account", "tag", "Assets:Savings", "bank:mutual"]);
    s.ok(&["account", "set-opened-on", &savings, "--on", "2025-01-01"]);
    s.ok(&["account", "archive", &old]);
    s.exits(3, &["account", "archive", &old]);
    s.exits(4, &["account", "reopen", &savings]);
    s.exits(
        2,
        &["account", "archive", "account_01h455vb4pex5vsknk084sn02q"],
    );
    s.ok(&["account", "close", &savings, "--on", "2026-01-31"]);
    s.ok(&["account", "reopen", &savings]);
    s.show(&["account", "list"]);

    s.ok(&[
        "asset",
        "record-valuation",
        "--account",
        "Assets:House",
        "--amount",
        "5500.00",
        "--commodity",
        "AUD",
        "--source",
        "agreed-value",
        "--date",
        "2026-01-01",
        "--counterpart",
        "Equity:Opening",
    ]);
    s.ok(&[
        "asset",
        "depreciate",
        "--account",
        "Assets:House",
        "--date",
        "2026-02-01",
        "--expense-account",
        "Expenses:Food",
    ]);
    s.show(&["asset", "book-value", "--account", "Assets:House"]);
    s.ok(&[
        "asset",
        "set-loan-terms",
        "--account",
        "Assets:House",
        "--principal",
        "9000.00",
        "--rate",
        "0.05",
        "--start",
        "2026-01-01",
        "--term-months",
        "6",
        "--commodity",
        "AUD",
    ]);
    s.show(&["asset", "amortization", "--account", "Assets:House"]);
}

/// `tag`, `meta` and `commodity`.
fn names(s: &mut Session<'_>) {
    let created = s.ok(&["--json", "tag", "create", "trip"]);
    let trip = first_id(&created, "tag");
    s.ok(&["tag", "rename", &trip, "journey"]);
    s.show(&["tag", "list"]);
    s.ok(&["tag", "delete", &trip]);
    s.ok(&["meta", "register", "receipt", "text"]);
    s.ok(&["meta", "retype", "receipt", "number"]);
    s.ok(&["meta", "rename", "receipt", "invoice"]);
    s.show(&["meta", "list", "--usage"]);
    s.ok(&["meta", "delete", "invoice"]);
    s.ok(&[
        "commodity",
        "create",
        "WIDGET",
        "--no-iso",
        "--name",
        "Widget",
    ]);
    s.ok(&["commodity", "update", "widget", "--decimals", "3"]);
    s.show(&["commodity", "list"]);
    s.ok(&["commodity", "delete", "WIDGET"]);
}

/// Adds a tagged purchase from one account to another, and returns its ID.
fn add(s: &mut Session<'_>, date: &str, from: &str, to: &str) -> String {
    let added = s.ok(&[
        "--json",
        "transaction",
        "add",
        "--date",
        date,
        "--description",
        "Supermarket",
        "--tag",
        "weekly",
        "--posting",
        from,
        "-42.50",
        "AUD",
        "--posting",
        to,
        "42.50",
        "AUD",
    ]);
    first_id(&added, "transaction")
}

/// `transaction`, `merge`, `unmerge` and `suggest-transfers`.
fn transactions(s: &mut Session<'_>) {
    s.ok(&["account", "create", "Assets:Savings"]);
    let shop = add(s, "2026-03-02", "Assets:Everyday", "Expenses:Food");
    let extra = add(s, "2026-03-03", "Assets:Everyday", "Expenses:Food");
    s.ok(&["transaction", "edit", &shop, "--description", "Greengrocer"]);
    s.ok(&["transaction", "reverse", &extra]);
    s.exits(1, &["transaction", "delete", "nonsense"]);
    s.show(&["transaction", "mark", "flagged", &shop]);
    let missing = "transaction_00000000000000000000000000";
    s.exits(2, &["transaction", "mark", "reconciled", missing, &shop]);

    let out = add(s, "2026-03-05", "Assets:Everyday", "Expenses:Food");
    let back = add(s, "2026-03-05", "Expenses:Food", "Assets:Savings");
    for id in [&out, &back] {
        s.ok(&["transaction", "edit", id, "--remove", "Expenses:Food"]);
    }
    s.show(&["suggest-transfers"]);
    s.ok(&["merge", &out, &back]);
    s.ok(&["unmerge", &out]);
    s.ok(&["transaction", "delete", &out]);
    s.show(&["transaction", "list"]);
    s.show(&["account", "balance"]);
}

/// `report` and `budget`, whose defaults come from the ledger's settings.
fn reports_and_budgets(s: &mut Session<'_>) {
    add(s, "2026-03-02", "Assets:Everyday", "Expenses:Food");
    add(s, "2026-03-05", "Assets:Everyday", "Expenses:Food");
    s.show(&["report", "net-worth"]);
    s.show(&["report", "categories", "--fy", "2026"]);
    s.show(&[
        "report",
        "summary",
        "--period",
        "fortnightly",
        "--date",
        "2026-03-05",
    ]);

    let accounts = s.ok(&["--json", "account", "create", "Expenses:Food"]);
    let food = first_id(&accounts, "account");
    let created = s.ok(&[
        "--json",
        "budget",
        "create",
        "--account",
        &food,
        "--target",
        "(300 / 2)",
        "--commodity",
        "AUD",
        "--period",
        "financial-year",
        "--effective",
        "2026-03-01",
    ]);
    let budget = first_id(&created, "budget");
    s.show(&["budget", "list"]);
    s.show(&["budget", "status", "--as-of", "2026-03-20"]);
    s.ok(&["budget", "update", "--id", &budget, "--name", "Groceries"]);
    s.ok(&[
        "budget",
        "revise",
        &budget,
        "--effective",
        "2026-04-01",
        "--clear-target",
    ]);
    s.show(&["budget", "revisions", &budget]);
    s.ok(&[
        "--json",
        "budget",
        "revise",
        &budget,
        "--effective",
        "2026-05-01",
    ]);
    s.show(&["budget", "status", "--as-of", "2026-04-20"]);
    s.ok(&["budget", "archive", &budget]);
}

/// `report definition`, `report describe` and `report run`.
fn report_plugins(s: &mut Session<'_>) {
    add(s, "2026-06-02", "Assets", "Expenses:Food");
    s.write("demo.toml", "mode = \"all\"\n");
    let definition = ["report", "definition"];
    let create = [
        "create",
        "--name",
        "demo",
        "--reporter",
        "fixture",
        "--config",
        "demo.toml",
    ];
    s.ok(&[&definition[..], &create].concat());
    s.ok(&["--json", "report", "definition", "list"]);
    s.ok(&["report", "definition", "show", "demo"]);
    s.ok(&["report", "describe", "demo"]);
    let period = "period=2026-06-01..2026-07-01";
    s.show(&["report", "run", "demo", "--param", period]);
    s.ok(&["report", "definition", "edit", "demo", "--name", "other"]);
    s.ok(&["report", "definition", "remove", "other"]);
    s.exits(2, &["report", "run", "other"]);
}

/// Creates the profile `daily`, which reads the statement on the ledger's
/// machine. Its config stays in `everyday.toml`.
fn create_profile(s: &mut Session<'_>) {
    s.write(
        "everyday.toml",
        r#"
account = "Assets:Everyday"
source_dir = "everyday"
source_glob = "*.csv"
date_column = "Date"
date_format = "%Y-%m-%d"
description_column = "Description"
amount_columns = { style = "single", column = "Amount" }
commodity = "AUD"
"#,
    );
    s.ok(&[
        "profile",
        "create",
        "--name",
        "daily",
        "--importer",
        "csv",
        "--config",
        "everyday.toml",
    ]);
}

/// `profile` and `plugin list`.
fn profiles(s: &mut Session<'_>) {
    create_profile(s);
    s.ok(&["profile", "edit", "daily", "--name", "everyday"]);
    s.ok(&["--json", "profile", "list"]);
    s.show(&["profile", "show", "everyday"]);
    s.ok(&[
        "profile",
        "edit",
        "everyday",
        "--name",
        "mixed",
        "--config",
        "everyday.toml",
    ]);
    s.ok(&["profile", "remove", "mixed"]);
    let listed = s.ok(&["plugin", "list"]);
    for plugin in [
        "csv  [importer]  (ABI v0)  ",
        "fixture  [reporter]  (ABI v0)  ",
    ] {
        assert!(listed.contains(plugin), "no `{plugin}` in:\n{listed}");
    }
}

/// `import` and `sync`.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn imports(s: &mut Session<'_>) {
    create_profile(s);
    s.show(&["import", "run", "--profile", "daily", "--dry-run"]);
    s.ok(&["import", "run", "--profile", "daily"]);
    let batches = s.show(&["import", "list"]);
    s.ok(&["import", "discard", &first_id(&batches, "import_batch")]);
    s.ok(&["sync", "--all"]);

    let listed = s.ok(&["--json", "transaction", "list"]);
    let row = first_match(&listed, r#"transaction_[0-9a-z]{26}"[^{}]*"Cinema""#);
    let imported = first_id(&row, "transaction");

    let config = std::fs::read_to_string(s.files.path().join("everyday.toml")).expect("config");
    s.write(
        "payee.toml",
        &format!("{config}metadata_columns = [{{ key = \"payee\", column = \"Description\" }}]\n"),
    );
    s.ok(&["profile", "edit", "daily", "--config", "payee.toml"]);
    let fill = ["import", "run", "--profile", "daily", "--fill-metadata"];
    s.show(&[&fill[..], &["--dry-run"]].concat());
    s.show(&fill);
    s.ok(&[&["--json"], &fill[..]].concat());

    s.ok(&["transaction", "delete", &imported]);
    s.show(&["import", "rejected"]);
    s.ok(&["import", "rejected", "release", &imported]);
}

/// `import upload` and the run that reads a stored file.
///
/// The files are on the client. The names of the profile and of one file hold
/// characters that a URL reserves.
fn uploads(s: &mut Session<'_>) {
    create_profile(s);
    let awkward = "a/b 50%?#\u{e9}";
    let april = "April 50% #1 \u{e9}.csv";
    s.write(april, "Date,Description,Amount\n2026-04-02,Florist,-9.00\n");
    s.write("notes.txt", "not a statement");
    s.ok(&["profile", "edit", "daily", "--name", awkward]);

    let upload = ["import", "upload", "--profile", awkward];
    let check = [
        &upload[..],
        &["--dry-run", "notes.txt", "missing.csv", april],
    ]
    .concat();
    s.exits(5, &check);
    s.exits(5, &[&["--json"], check.as_slice()].concat());
    s.exits(
        2,
        &[
            "import",
            "upload",
            "--dry-run",
            "--profile",
            "nosuch",
            april,
        ],
    );
    s.ok(&[&["--json"], &upload[..], &[april]].concat());
    let mixed = [&upload[..], &["notes.txt", "missing.csv", april]].concat();
    s.exits(5, &mixed);
    s.exits(5, &[&["--json"], mixed.as_slice()].concat());
    s.exits(2, &["import", "upload", "--profile", "nosuch", april]);

    s.ok(&["import", "files", "--profile", awkward]);
    s.ok(&["--json", "import", "files", "--profile", awkward]);
    s.ok(&["import", "remove", "--profile", awkward, april]);
    s.exits(2, &["import", "remove", "--profile", awkward, april]);
    s.ok(&[&upload[..], &[april]].concat());

    s.ok(&["import", "run", "--profile", awkward]);
    s.exits(1, &["import", "remove", "--profile", awkward, april]);
    s.show(&["transaction", "list"]);
}

/// `export` and `transaction apply`, whose files stay on the client.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn export_and_apply(s: &mut Session<'_>) {
    let shop = add(s, "2026-03-02", "Assets:Everyday", "Expenses:Food");
    s.ok(&["export", "--format", "beancount", "-o", "slice.bean"]);
    let sidecar: serde_json::Value =
        serde_json::from_str(&s.read("slice.bean.bc.json")).expect("sidecar is JSON");
    s.handles = sidecar
        .get("entries")
        .and_then(serde_json::Value::as_array)
        .expect("entries")
        .iter()
        .filter_map(|entry| Some(entry.get("handle")?.as_str()?.to_owned()))
        .collect();
    let exported = s.read("slice.bean");
    let shown = s.mask(exported.clone());
    s.transcript.push_str(&shown);

    let bakery =
        "2026-04-10 txn \"Bakery\"\n  Assets:Everyday  -5.00 AUD\n  Expenses:Food  5.00 AUD\n";
    s.write("slice.bean", &format!("{exported}\n{bakery}"));
    s.ok(&["transaction", "apply", "slice.bean", "--dry-run"]);
    s.ok(&["transaction", "apply", "slice.bean", "--no-flag"]);
    s.write("slice.bean", &exported.replace("42.50", "forty"));
    s.exits(5, &["transaction", "apply", "slice.bean"]);
    s.ok(&["transaction", "edit", &shop, "--date", "2026-03-04"]);
}

/// `backup` and `restore <name>`.
fn backups(s: &mut Session<'_>) {
    s.ok(&["backup"]);
    let taken = s.ok(&["--json", "backup", "list"]);
    let manual = first_match(&taken, r"\d{8}-\d{9}\.manual\.sqlite");
    s.ok(&["account", "create", "Assets:AfterBackup"]);
    s.ok(&["restore", &manual]);
    s.show(&["account", "list"]);
    s.ok(&["backup", "delete", &manual]);
    s.ok(&["backup", "list"]);
    s.exits(2, &["restore", &manual]);
}

/// Creates the machine that holds a ledger: its config, statements and
/// `plugins`, all in one directory and each in one of its own.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn machine(plugins: &[&str]) -> TestContext {
    let ctx = TestContext::new();
    let home = ctx.home_dir.path();
    write_user_config(&ctx, &format!("{LEDGER_SETTINGS}{}", ledger_config(&ctx)));
    let statements = home.join("docs").join("everyday");
    std::fs::create_dir_all(&statements).expect("create documents");
    std::fs::write(
        statements.join("2026-03.csv"),
        "Date,Description,Amount\n2026-03-07,Cinema,-18.00\n",
    )
    .expect("write statement");
    let together = stage_plugins(&ctx, plugins);
    for name in plugins {
        let alone = home.join(name);
        std::fs::create_dir_all(&alone).expect("create plugin dir");
        let file = format!("{name}.wasm");
        std::fs::copy(together.join(&file), alone.join(&file)).expect("stage plugin");
    }
    ctx
}

/// Together the sessions use every command group, and each exit code from 0 to
/// 5.
#[rstest]
#[case::accounts_and_assets(accounts_and_assets, &[])]
#[case::names(names, &[])]
#[case::transactions(transactions, &[])]
#[case::reports_and_budgets(reports_and_budgets, &[])]
#[case::report_plugins(report_plugins, &["fixture"])]
#[case::profiles(profiles, &["beancount", "csv", "fixture"])]
#[case::imports(imports, &["csv"])]
#[case::uploads(uploads, &["csv"])]
#[case::export_and_apply(export_and_apply, &["beancount"])]
#[case::backups(backups, &[])]
fn a_session_through_a_server_prints_and_exits_as_on_a_local_ledger(
    #[case] session: fn(&mut Session<'_>),
    #[case] plugins: &[&str],
) {
    let local = machine(plugins);
    let remote = machine(plugins);
    let copy = remote.db_path.to_str().expect("UTF-8 path");
    for args in [
        ["account", "create", "Assets:Everyday"],
        ["account", "create", "Expenses:Food"],
        ["account", "create", "Equity:Opening"],
        ["backup", "--output", copy],
    ] {
        run_ok(local.command(), &args);
    }
    let client = TestContext::new();
    let server = Server::start(&remote, Some(TOKEN));
    write_user_config(
        &client,
        &format!(
            "{CLIENT_SETTINGS}\n[remote]\nurl = \"{}\"\ntoken = \"{TOKEN}\"\n",
            server.url()
        ),
    );
    let client_files = files_under(client.home_dir.path());

    let mut on_local = Session::new(&local, local.home_dir.path());
    session(&mut on_local);
    let mut on_server = Session::new(&remote, client.home_dir.path());
    session(&mut on_server);

    assert_eq!(on_server.transcript, on_local.transcript);
    assert_eq!(
        files_under(client.home_dir.path()),
        client_files,
        "the client keeps no ledger, lock or backup"
    );
}
