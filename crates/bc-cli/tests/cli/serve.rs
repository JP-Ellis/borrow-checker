//! `borrow-checker serve`, as a real process.

#![expect(
    clippy::tests_outside_test_module,
    reason = "integration test file — tests/ directory is implicitly cfg(test)"
)]

use std::io::BufRead as _;
use std::io::BufReader;
use std::process::Child;
use std::process::Stdio;
use std::sync::mpsc;

use pretty_assertions::assert_eq;

use crate::common;
use crate::common::TestContext;
use crate::config::ledger_config;
use crate::config::write_user_config;
use crate::export::run_ok;
use crate::plugin::BROKEN;
use crate::plugin::stage_broken;
use crate::remote::files_under;

/// An address where nothing listens.
const NOWHERE: &str = "http://127.0.0.1:9";

/// A running `borrow-checker serve`.
struct Serving {
    /// The server's process.
    child: Child,
    /// `http://127.0.0.1:<port>`.
    url: String,
    /// The log lines up to the one that gives the address.
    opening: Vec<String>,
}

impl Serving {
    /// Serves the ledger of `machine` with `BC_SERVER` naming another server.
    #[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
    #[expect(clippy::print_stderr, reason = "shown when the test fails")]
    fn start(machine: &TestContext) -> Self {
        let home = machine.home_dir.path();
        write_user_config(machine, &ledger_config(machine));
        let mut child = common::cli()
            .env("HOME", home)
            .env("XDG_CONFIG_HOME", home.join(".config"))
            .env("BC_SERVER", NOWHERE)
            .env("BORROW_CHECKER_PLUGIN_DIR", home.join("plugins"))
            .args(["serve", "--bind", "127.0.0.1:0"])
            .stderr(Stdio::piped())
            .spawn()
            .expect("start the server");
        let lines = BufReader::new(child.stderr.take().expect("stderr")).lines();
        let (heard, log) = mpsc::channel();
        // Reads to the end, so that the server never waits for its log. The
        // output of a failed test shows it.
        std::thread::spawn(move || {
            for line in lines.map_while(Result::ok) {
                eprintln!("{line}");
                drop(heard.send(line));
            }
        });
        let mut opening = Vec::new();
        let port = log
            .iter()
            .find_map(|line| {
                let address = line
                    .contains("serving")
                    .then(|| line.rsplit_once("127.0.0.1:"));
                let port = address.flatten().map(|(_, port)| port.to_owned());
                opening.push(line);
                port
            })
            .expect("the server listens");
        Self {
            child,
            url: format!("http://127.0.0.1:{port}"),
            opening,
        }
    }

    /// Runs `args` on this server from another machine, and returns stdout.
    #[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
    fn cli(&self, args: &[&str]) -> String {
        let client = TestContext::new();
        let output = client
            .bare_command()
            .args(["--server", &self.url])
            .args(args)
            .output()
            .expect("command ran");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{args:?} failed: {stderr}");
        String::from_utf8(output.stdout).expect("UTF-8")
    }
}

impl Drop for Serving {
    fn drop(&mut self) {
        // Fails when the server has already exited.
        drop(self.child.kill());
        drop(self.child.wait());
    }
}

#[test]
fn a_configured_server_leaves_serve_on_the_local_ledger() {
    let machine = TestContext::new();
    run_ok(machine.command(), &["tag", "create", "on-this-machine"]);

    let serving = Serving::start(&machine);

    let tags = serving.cli(&["tag", "list"]);
    assert!(tags.contains("on-this-machine"), "{tags}");
}

#[test]
fn a_log_that_is_not_a_terminal_has_no_colour_codes() {
    let machine = TestContext::new();

    let serving = Serving::start(&machine);

    let coloured: Vec<_> = serving
        .opening
        .iter()
        .filter(|line| line.contains('\u{1b}'))
        .collect();
    assert!(coloured.is_empty(), "{coloured:?}");
}

#[test]
fn a_server_loads_its_plugins_before_it_listens() {
    let machine = TestContext::new();
    stage_broken(&machine);

    let serving = Serving::start(&machine);

    let log = serving.opening.join("\n");
    assert!(log.contains(BROKEN), "{log}");
}

#[test]
fn serve_exits_75_after_a_restore() {
    let machine = TestContext::new();
    let mut serving = Serving::start(&machine);
    serving.cli(&["backup"]);
    let backups: serde_json::Value =
        serde_json::from_str(&serving.cli(&["--json", "backup", "list"])).expect("JSON");
    let name = backups
        .pointer("/value/0/file_name")
        .and_then(serde_json::Value::as_str)
        .expect("a backup");

    serving.cli(&["restore", name]);

    let status = serving.child.wait().expect("the server exits");
    assert_eq!(status.code(), Some(75_i32));
}

#[test]
fn serve_refuses_an_explicit_server() {
    let machine = TestContext::new();

    let output = machine
        .bare_command()
        .args(["--server", NOWHERE, "serve"])
        .output()
        .expect("run");

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1_i32), "{stderr}");
    assert!(stderr.contains("`serve` runs on this machine"), "{stderr}");
    assert!(files_under(machine.home_dir.path()).is_empty());
}
