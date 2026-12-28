//! Shared test helpers for CLI integration tests.

use std::path::PathBuf;

use assert_cmd::Command;
use assert_fs::TempDir;
use regex::Regex;

/// Isolated test environment: fresh SQLite database in a temp directory.
#[expect(
    clippy::partial_pub_fields,
    reason = "filters is an internal implementation detail"
)]
pub struct TestContext {
    /// Temporary home directory (cleaned up on drop).
    pub home_dir: TempDir,
    /// Path to the isolated SQLite database.
    pub db_path: PathBuf,
    /// Output filters applied before snapshot comparison.
    filters: Vec<(Regex, String)>,
}

impl TestContext {
    /// Creates a new isolated test context with a fresh SQLite database.
    #[expect(clippy::expect_used, reason = "test helper panics on setup failure")]
    pub fn new() -> Self {
        let home_dir = TempDir::new().expect("create temp dir");
        let db_path = home_dir.path().join("test.db");

        let home_path = home_dir.path().to_str().expect("temp dir path is UTF-8");
        let home_path_escaped = regex::escape(home_path);
        // `--json` output doubles each `\` of a Windows path.
        let home_path_json_escaped = regex::escape(&home_path.replace('\\', "\\\\"));
        let filters = vec![
            (
                Regex::new("borrow-checker\\.exe").expect("valid regex"),
                "borrow-checker".to_owned(),
            ),
            (
                // SQLx emits WARN lines for slow statements on Windows (where SQLite
                // migration DDL can exceed the 1 s threshold). Strip them so snapshots
                // remain platform-independent.
                Regex::new(r"WARN slow statement:[^\n]*\n?").expect("valid regex"),
                String::new(),
            ),
            (
                // The other half of the same problem: SQLx warns when checking a
                // connection out of the pool passes `acquire_slow_threshold`, which a
                // loaded Windows runner reaches on a database this small. Both
                // thresholds report wall-clock time, so which command trips one is a
                // property of the runner and not of the command under test.
                Regex::new(r"WARN acquired connection, but time to acquire exceeded slow threshold[^\n]*\n?")
                    .expect("valid regex"),
                String::new(),
            ),
            (
                Regex::new("account_[0-9a-z]{26}").expect("valid regex"),
                "[ACCOUNT_ID]".to_owned(),
            ),
            (
                Regex::new("transaction_[0-9a-z]{26}").expect("valid regex"),
                "[TRANSACTION_ID]".to_owned(),
            ),
            (
                Regex::new("posting_[0-9a-z]{26}").expect("valid regex"),
                "[POSTING_ID]".to_owned(),
            ),
            (
                Regex::new("profile_[0-9a-z]{26}").expect("valid regex"),
                "[PROFILE_ID]".to_owned(),
            ),
            (
                Regex::new("valuation_[0-9a-z]{26}").expect("valid regex"),
                "[VALUATION_ID]".to_owned(),
            ),
            (
                Regex::new("loan_[0-9a-z]{26}").expect("valid regex"),
                "[LOAN_ID]".to_owned(),
            ),
            (
                Regex::new("depreciation_[0-9a-z]{26}").expect("valid regex"),
                "[DEPRECIATION_ID]".to_owned(),
            ),
            (
                Regex::new("budget_rev_[0-9a-z]{26}").expect("valid regex"),
                "[BUDGET_REVISION_ID]".to_owned(),
            ),
            (
                Regex::new("budget_alloc_[0-9a-z]{26}").expect("valid regex"),
                "[ALLOCATION_ID]".to_owned(),
            ),
            (
                Regex::new("budget_[0-9a-z]{26}").expect("valid regex"),
                "[BUDGET_ID]".to_owned(),
            ),
            (
                Regex::new("tag_[0-9a-z]{26}").expect("valid regex"),
                "[TAG_ID]".to_owned(),
            ),
            (
                Regex::new("commodity_[0-9a-z]{26}").expect("valid regex"),
                "[COMMODITY_ID]".to_owned(),
            ),
            (
                Regex::new(&format!(r"{home_path_json_escaped}(?:\\\\|/)"))
                    .expect("valid JSON temp-dir path regex"),
                "[TEMP_DIR]/".to_owned(),
            ),
            (
                // Windows separates path components with `\`, so a temp-dir path
                // echoed in an error message does not match the `/` form recorded
                // on Unix. Normalise the separator directly after the temp dir so
                // path-bearing snapshots are portable. Must precede the bare
                // temp-dir filter below, which would otherwise consume the prefix.
                Regex::new(&format!(r"{home_path_escaped}[\\/]"))
                    .expect("valid temp-dir path regex"),
                "[TEMP_DIR]/".to_owned(),
            ),
            (
                Regex::new(&home_path_escaped).expect("valid temp-dir regex"),
                "[TEMP_DIR]".to_owned(),
            ),
            (
                Regex::new(r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?Z").expect("valid regex"),
                "[TIMESTAMP]".to_owned(),
            ),
            (
                // The help lists `borrow-checker-*` binaries beside the CLI,
                // which depend on what else the build produced.
                Regex::new(r"\nExternal subcommands:\n(?:  .+\n)*").expect("valid regex"),
                String::new(),
            ),
            (
                // Table columns are sized to the real (pre-filter) timestamp width, so
                // the `[TIMESTAMP]` replacement above leaves a run of trailing padding
                // whose length varies with the timestamp's original width. Strip
                // trailing horizontal whitespace so table snapshots are stable.
                Regex::new(r"(?m)[ \t]+$").expect("valid regex"),
                String::new(),
            ),
        ];

        Self {
            home_dir,
            db_path,
            filters,
        }
    }

    /// Returns a `Command` for the `borrow-checker` binary with a minimal,
    /// isolated environment and no `--db-path`.
    ///
    /// The environment is cleared, then `LANG`, `TZ` and `HOME` are set. On
    /// Windows, `SystemRoot` is preserved so the spawned process can load
    /// system DLLs.
    #[expect(clippy::expect_used, reason = "test helper panics on setup failure")]
    pub fn bare_command(&self) -> Command {
        let mut cmd = Command::cargo_bin("borrow-checker").expect("borrow-checker binary");
        cmd.env_clear()
            .env("LANG", "C")
            .env("TZ", "UTC")
            .env("HOME", self.home_dir.path());
        #[cfg(windows)]
        if let Some(v) = std::env::var_os("SystemRoot") {
            cmd.env("SystemRoot", v);
        }
        // Propagate the LLVM coverage profile path so the spawned binary writes
        // its instrumentation data when running under `cargo llvm-cov`.
        if let Some(v) = std::env::var_os("LLVM_PROFILE_FILE") {
            cmd.env("LLVM_PROFILE_FILE", v);
        }
        cmd
    }

    /// Returns a configured `Command` pointing at the `borrow-checker` binary.
    ///
    /// Builds on [`Self::bare_command`] and passes `--db-path` as an explicit
    /// CLI flag, the highest-priority source, so the test's isolated database
    /// is used on every platform.
    pub fn command(&self) -> Command {
        let mut cmd = self.bare_command();
        cmd.arg("--db-path").arg(&self.db_path);
        cmd
    }

    /// Executes `cmd`, formats stdout/stderr/exit code, applies filters, returns string.
    #[expect(clippy::expect_used, reason = "test helper panics on setup failure")]
    pub fn run(&self, cmd: &mut Command) -> String {
        let output = cmd.output().expect("command executed");
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();

        let mut result = format!(
            "success: {}\nexit_code: {}\n----- stdout -----\n{}----- stderr -----\n{}",
            output.status.success(),
            output.status.code().unwrap_or(-1_i32),
            stdout,
            stderr,
        );

        for (pattern, replacement) in &self.filters {
            result = pattern
                .replace_all(&result, replacement.as_str())
                .into_owned();
        }
        // A Windows path below the temp dir keeps `\` (or JSON's `\\`) between
        // its deeper components; one separator goes per pass.
        let separator = Regex::new(r#"(\[TEMP_DIR\]/[^\s"'\\]*)\\{1,2}"#).expect("valid regex");
        while separator.is_match(&result) {
            result = separator.replace_all(&result, "${1}/").into_owned();
        }
        result
    }
}
