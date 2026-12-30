//! `--server`: which server a command reaches, and what it says when it fails.
//!
//! These tests cover the connection. `parity` compares whole sessions.

#![expect(
    clippy::tests_outside_test_module,
    reason = "integration test file — tests/ directory is implicitly cfg(test)"
)]

use core::net::SocketAddr;
use std::collections::BTreeSet;
use std::io::Read as _;
use std::io::Write as _;
use std::net::TcpListener;
use std::net::TcpStream;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;
use std::thread::JoinHandle;

use assert_cmd::Command;
use pretty_assertions::assert_eq;
use rstest::rstest;
use tokio::sync::watch;
use tokio_util::task::TaskTracker;

use crate::common;
use crate::common::TestContext;
use crate::config::ledger_config;
use crate::config::write_user_config;
use crate::export::run_ok;
use crate::import;

/// An invented server token.
pub(crate) const TOKEN: &str = "not-a-real-token-123456789";

/// What stderr says after a write whose outcome is unknown.
const UNCERTAIN: &str = "The change may have been made";

// MARK: Real server

/// `bc-server` on a loopback port, over the ledger that a machine's config
/// names. It starts again after a restore, as under a supervisor.
pub(crate) struct Server {
    /// `http://127.0.0.1:<port>`.
    url: String,
    /// Commands in progress.
    running: TaskTracker,
    /// Set to `true` to stop the server.
    stop: watch::Sender<bool>,
    /// Ends once the ledger is closed.
    thread: Option<JoinHandle<()>>,
}

impl Server {
    /// Serves the ledger of `machine`, with its plugins.
    pub(crate) fn start(machine: &TestContext, token: Option<&str>) -> Self {
        Self::serving(machine, token, loopback_listener())
    }

    /// Serves the ledger of `machine` with sign-in, at the address it listens
    /// on. It writes the machine's config. No provider runs.
    #[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
    pub(crate) fn start_signing_in(machine: &TestContext) -> Self {
        let listener = loopback_listener();
        let address = listener.local_addr().expect("address");
        let secret = machine.home_dir.path().join("client-secret");
        std::fs::write(&secret, "invented").expect("write");
        write_user_config(
            machine,
            &format!(
                "{}[server.auth]\nissuer = 'http://127.0.0.1:9'\nclient-id = 'borrow-checker'\n\
                 client-secret-file = '{}'\npublic-url = 'http://{address}'\ngroup = 'finance'\n",
                ledger_config(machine),
                secret.display()
            ),
        );
        Self::serving(machine, None, listener)
    }

    /// Serves on `listener` as the machine's config says, with `token`.
    #[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
    fn serving(machine: &TestContext, token: Option<&str>, listener: TcpListener) -> Self {
        let home = machine.home_dir.path();
        for (name, path) in [
            ("XDG_CONFIG_HOME", home.join(".config")),
            ("BORROW_CHECKER_PLUGIN_DIR", home.join("plugins")),
        ] {
            // SAFETY: nextest runs each test in its own process, and this one
            // has no other thread that reads the environment yet.
            unsafe { std::env::set_var(name, path) }
        }
        let settings = bc_config::Settings::load().expect("load the machine's config");
        let allowed = token.map(|t| bc_config::Token::new(t).expect("a valid token"));
        listener.set_nonblocking(true).expect("nonblocking");
        let url = format!("http://{}", listener.local_addr().expect("address"));
        let (stop, stopped) = watch::channel(false);
        let (ready, is_ready) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            tokio::runtime::Runtime::new()
                .expect("runtime")
                .block_on(async move {
                    let accepting = Accepting(Arc::new(
                        tokio::net::TcpListener::from_std(listener).expect("listener"),
                    ));
                    while !*stopped.borrow() {
                        serve(
                            &settings,
                            allowed.clone(),
                            accepting.clone(),
                            stopped.clone(),
                            &ready,
                        )
                        .await;
                    }
                });
        });
        Self {
            url,
            running: is_ready.recv().expect("the server starts"),
            stop,
            thread: Some(thread),
        }
    }

    /// Where the server listens.
    pub(crate) fn url(&self) -> &str {
        &self.url
    }
}

impl Drop for Server {
    #[expect(clippy::print_stderr, reason = "shown when the test fails")]
    fn drop(&mut self) {
        // A test that times out shows whether its server was stopping.
        eprintln!("stopping the server");
        self.stop.send_replace(true);
        if let Some(thread) = self.thread.take() {
            // A panic on that thread has already failed the test's requests.
            drop(thread.join());
        }
    }
}

/// A socket on a free loopback port.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn loopback_listener() -> TcpListener {
    TcpListener::bind("127.0.0.1:0").expect("bind")
}

/// The one listening socket, which stays open across a restart so that a client
/// waits for the server to come back.
#[derive(Clone)]
struct Accepting(Arc<tokio::net::TcpListener>);

impl axum::serve::Listener for Accepting {
    type Io = tokio::net::TcpStream;
    type Addr = SocketAddr;

    #[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        self.0.accept().await.expect("accept")
    }

    fn local_addr(&self) -> std::io::Result<Self::Addr> {
        self.0.local_addr()
    }
}

/// Serves until `stopped` turns `true` or a restore asks for a restart.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
async fn serve(
    settings: &bc_config::Settings,
    token: Option<bc_config::Token>,
    accepting: Accepting,
    mut stopped: watch::Receiver<bool>,
    ready: &mpsc::Sender<TaskTracker>,
) {
    let app = bc_service::AppState::open(settings).await.expect("open");
    let auth = match settings.server().auth() {
        Some(config) => Some(
            bc_server::auth::Auth::open(config, &settings.db_path())
                .await
                .expect("open the sign-in store"),
        ),
        None => None,
    };
    let (shared, mut restart) = bc_server::Shared::new(app, Vec::new(), token, auth);
    // Nobody listens after the first start.
    drop(ready.send(shared.running.clone()));
    axum::serve(accepting, bc_server::router(Arc::clone(&shared)))
        .with_graceful_shutdown(async move {
            tokio::select! {
                _ = stopped.wait_for(|&stop| stop) => {}
                _ = restart.wait_for(|&again| again) => {}
            }
        })
        .await
        .expect("serve");
    shared.running.close();
    shared.running.wait().await;
    shared.app.close().await;
}

// MARK: Scripted server

/// Accepts connections and answers each request with the next of `answers`.
/// For an empty one, and past the last one, it reads the request and closes the
/// connection.
///
/// Returns the address, and the requests received with the number of the
/// connection each arrived on.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
pub(crate) fn scripted(answers: Vec<String>) -> (SocketAddr, mpsc::Receiver<(usize, String)>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let address = listener.local_addr().expect("address");
    let (seen, requests) = mpsc::channel();
    // The thread ends with the test's process.
    std::thread::spawn(move || {
        let mut left = answers.into_iter();
        for (connection, accepted) in listener.incoming().enumerate() {
            let mut stream = accepted.expect("accept");
            while let Some(request) = read_request(&mut stream) {
                if seen.send((connection, request)).is_err() {
                    return;
                }
                match left.next() {
                    Some(answer) if !answer.is_empty() => {
                        stream.write_all(answer.as_bytes()).expect("answer");
                    }
                    Some(_) | None => break,
                }
            }
        }
    });
    (address, requests)
}

/// Reads one request with its body, or `None` when the client is done.
fn read_request(stream: &mut TcpStream) -> Option<String> {
    let mut text = String::new();
    let mut buffer = [0_u8; 4096];
    loop {
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            // A request without the header has no body.
            let length: usize = head
                .lines()
                .find_map(|line| line.strip_prefix("content-length: "))
                .map_or(Ok(0), str::parse)
                .ok()?;
            if body.len() >= length {
                return Some(text);
            }
        }
        let read = stream.read(&mut buffer).ok().filter(|&n| n > 0)?;
        text.push_str(&String::from_utf8_lossy(buffer.get(..read)?));
    }
}

/// An HTTP response that leaves its connection open.
pub(crate) fn response(status: &str, headers: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\n{headers}content-length: {}\r\n\r\n{body}",
        body.len()
    )
}

/// The command each request in `requests` names.
fn commands(requests: &mpsc::Receiver<(usize, String)>) -> Vec<(usize, String)> {
    requests
        .try_iter()
        .map(|(connection, text)| {
            let name = text
                .strip_prefix("POST /rpc/")
                .and_then(|rest| rest.split(' ').next())
                .unwrap_or(&text);
            (connection, name.to_owned())
        })
        .collect()
}

// MARK: Client

/// A command on the machine `ctx` that reads its config file.
pub(crate) fn client(ctx: &TestContext) -> Command {
    let mut cmd = ctx.bare_command();
    cmd.env("XDG_CONFIG_HOME", ctx.home_dir.path().join(".config"));
    cmd
}

/// Runs `cmd` and returns its exit code, stdout and stderr.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
pub(crate) fn run(cmd: &mut Command) -> (Option<i32>, String, String) {
    let output = cmd.output().expect("command ran");
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// Every file and directory below `dir`.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
pub(crate) fn files_under(dir: &Path) -> BTreeSet<PathBuf> {
    let mut found = BTreeSet::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in std::fs::read_dir(next).expect("read dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                pending.push(path.clone());
            }
            found.insert(path);
        }
    }
    found
}

/// The bearer token of each request in `requests`.
fn bearers(requests: &mpsc::Receiver<(usize, String)>) -> Vec<Option<String>> {
    requests
        .try_iter()
        .map(|(_, text)| {
            text.lines()
                .find_map(|line| line.strip_prefix("authorization: Bearer "))
                .map(str::to_owned)
        })
        .collect()
}

/// Keeps `token` for the server at `address`, as the CLI on `ctx` would.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
pub(crate) fn store_token(ctx: &TestContext, address: SocketAddr, token: &str) {
    let dir = ctx.home_dir.path().join(".local/state/borrow-checker");
    std::fs::create_dir_all(&dir).expect("state dir");
    let file = dir.join("credentials.toml");
    std::fs::write(
        &file,
        format!("[[server]]\norigin = \"http://{address}\"\ntoken = \"{token}\"\n"),
    )
    .expect("write");
    #[cfg(unix)]
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).expect("chmod");
}

// MARK: Failures

#[test]
fn a_write_is_sent_once_when_the_connection_closes_unanswered() {
    let ctx = TestContext::new();
    let (address, requests) = scripted(vec![response(
        "200 OK",
        "",
        r#"{"value":[],"warnings":[]}"#,
    )]);

    // Reads the batches, then discards one.
    let (code, _, stderr) = run(client(&ctx)
        .env("BC_SERVER", format!("http://{address}"))
        .args([
            "import",
            "discard",
            "import_batch_01h455vb4pex5vsknk084sn02q",
        ]));

    assert_eq!(code, Some(1_i32));
    assert!(stderr.contains("lost the connection"), "{stderr}");
    assert!(stderr.contains(UNCERTAIN), "{stderr}");
    // A kept connection is one the HTTP library sends a request on again.
    assert_eq!(
        commands(&requests),
        [
            (0, "list_import_batches".to_owned()),
            (1, "discard_batch".to_owned())
        ]
    );
}

#[rstest]
#[case::read_lost("tag list", None, "lost the connection", false)]
#[case::refused_token(
    "tag create a",
    Some(("401 Unauthorized", r#"{"kind":"validation","detail":"x"}"#)),
    "wants you to sign in. Run borrow-checker login http://127.0.0.1:",
    false
)]
#[case::refused_host(
    "tag create a",
    Some(("403 Forbidden", r#"{"kind":"validation","detail":"x"}"#)),
    "Add it to [server] allowed-hosts",
    false
)]
#[case::other_contract(
    "tag create a",
    Some(("409 Conflict", r#"{"kind":"contract_mismatch","detail":"other versions"}"#)),
    "API contract mismatch: other versions",
    false
)]
#[case::too_large(
    "tag create a",
    Some(("413 Payload Too Large", "<html>")),
    "export a smaller window",
    false
)]
#[case::other_site("tag create a", Some(("404 Not Found", "<html>")), "Check the address", false)]
#[case::proxy_gave_up(
    "tag create a",
    Some(("504 Gateway Timeout", "<html>")),
    "HTTP 504",
    true
)]
#[case::not_a_reply(
    "tag create a",
    Some(("200 OK", "<html>")),
    "other than a BorrowChecker reply",
    true
)]
fn each_failure_says_what_to_do_and_whether_a_change_may_have_been_made(
    #[case] args: &str,
    #[case] answer: Option<(&str, &str)>,
    #[case] advice: &str,
    #[case] uncertain: bool,
) {
    let ctx = TestContext::new();
    let answers = answer.map(|(status, body)| response(status, "", body));
    let (address, _requests) = scripted(answers.into_iter().collect());

    let (code, stdout, stderr) = run(client(&ctx)
        .args(["--server", &format!("http://{address}")])
        .args(args.split(' ')));

    assert_eq!((code, stdout.as_str()), (Some(1_i32), ""));
    assert!(stderr.contains(advice), "{stderr}");
    assert_eq!(stderr.contains(UNCERTAIN), uncertain, "{stderr}");
}

#[rstest]
#[case::lost(&[], &["unknown", "not sent"], 1, 1_i32, "Run the same command again")]
#[case::refused_token(
    &[("401 Unauthorized", r#"{"kind":"validation","detail":"x"}"#)],
    &["refused", "not sent"],
    1,
    1_i32,
    "refused the token in BC_TOKEN or [remote] token. It must be the server's own [server] \
     token or a token from borrow-checker token create."
)]
#[case::too_large(
    &[
        ("413 Payload Too Large", "<html>"),
        ("200 OK", r#"{"value":{"file_name":"b.csv","already_present":false},"warnings":[]}"#),
    ],
    &["refused", "stored"],
    2,
    5_i32,
    "Split the statement"
)]
fn an_upload_stops_only_at_a_failure_that_every_file_would_meet(
    #[case] answers: &[(&str, &str)],
    #[case] outcomes: &[&str],
    #[case] sent: usize,
    #[case] exit: i32,
    #[case] advice: &str,
) {
    let ctx = TestContext::new();
    let home = ctx.home_dir.path();
    for name in ["a.csv", "b.csv"] {
        std::fs::write(home.join(name), "invented").expect("write");
    }
    let (address, requests) = scripted(
        answers
            .iter()
            .map(|(status, body)| response(status, "", body))
            .collect(),
    );

    let (code, stdout, stderr) = run(client(&ctx)
        .current_dir(home)
        .env("BC_TOKEN", TOKEN)
        .args(["--server", &format!("http://{address}")])
        .args(["import", "upload", "--profile", "p", "a.csv", "b.csv"]));

    assert_eq!(code, Some(exit), "{stderr}");
    let shown: Vec<&str> = stdout
        .lines()
        .filter_map(|line| Some(line.split_once("  ")?.0))
        .collect();
    assert_eq!(shown, outcomes, "{stdout}");
    assert!(stdout.contains(advice), "{stdout}");
    assert!(!stderr.contains(UNCERTAIN), "{stderr}");
    assert_eq!(requests.try_iter().count(), sent);
}

#[test]
fn a_server_that_cannot_be_reached_leaves_no_doubt_about_a_write() {
    let ctx = TestContext::new();
    let closed = {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        listener.local_addr().expect("address")
    };

    for (url, warns) in [
        (format!("http://{closed}"), false),
        ("http://ledger.invalid".to_owned(), true),
    ] {
        let (code, _, stderr) = run(client(&ctx).args(["--server", &url, "tag", "create", "a"]));

        assert_eq!(code, Some(1_i32));
        assert!(stderr.contains("cannot connect to"), "{stderr}");
        assert!(!stderr.contains(UNCERTAIN), "{stderr}");
        assert_eq!(stderr.contains("not encrypted"), warns, "{stderr}");
    }
}

#[test]
fn a_redirect_does_not_receive_the_token() {
    let ctx = TestContext::new();
    let (target, redirected) = scripted(Vec::new());
    let elsewhere = format!("http://{target}");
    let location = format!("location: {elsewhere}/rpc/create_tag?state=x\r\n");
    let (address, requests) = scripted(vec![response("308 Permanent Redirect", &location, "")]);

    let (code, _, stderr) = run(client(&ctx)
        .env("BC_TOKEN", TOKEN)
        .env("RUST_LOG", "trace")
        .args(["--server", &format!("http://{address}")])
        .args(["tag", "create", "a"]));

    assert_eq!(code, Some(1_i32));
    assert!(
        stderr.contains(&format!("redirects to {elsewhere},")),
        "{stderr}"
    );
    assert!(!stderr.contains(TOKEN), "{stderr}");
    let received: Vec<bool> = requests
        .try_iter()
        .map(|(_, text)| text.contains(&format!("authorization: Bearer {TOKEN}")))
        .collect();
    assert_eq!(received, [true]);
    assert_eq!(commands(&redirected), []);
}

/// `ADDRESS` stands for the scripted server, and port 9 for another one.
#[cfg(unix)]
#[rstest]
#[case::file_url(
    "url = 'http://ADDRESS'\ntoken = 'file'",
    None,
    None,
    None,
    Some("file")
)]
#[case::same_flag(
    "url = 'http://ADDRESS'\ntoken = 'file'",
    Some("http://ADDRESS/"),
    None,
    None,
    Some("file")
)]
#[case::same_variable(
    "url = 'http://ADDRESS'\ntoken = 'file'",
    None,
    Some("http://ADDRESS/"),
    None,
    Some("file")
)]
#[case::other_port_in_flag(
    "url = 'http://127.0.0.1:9'\ntoken = 'file'",
    Some("http://ADDRESS"),
    None,
    None,
    None
)]
#[case::other_port_in_variable(
    "url = 'http://127.0.0.1:9'\ntoken = 'file'",
    None,
    Some("http://ADDRESS"),
    None,
    None
)]
#[case::other_scheme(
    "url = 'https://ADDRESS'\ntoken = 'file'",
    Some("http://ADDRESS"),
    None,
    None,
    None
)]
#[case::no_url_beside("token = 'file'", Some("http://ADDRESS"), None, None, None)]
#[case::token_variable_and_other_flag(
    "url = 'http://127.0.0.1:9'\ntoken = 'file'",
    Some("http://ADDRESS"),
    None,
    Some("env"),
    Some("env")
)]
#[case::token_variable_and_other_variable(
    "url = 'http://127.0.0.1:9'\ntoken = 'file'",
    None,
    Some("http://ADDRESS"),
    Some("env"),
    Some("env")
)]
#[case::token_variable_and_file_url(
    "url = 'http://ADDRESS'\ntoken = 'file'",
    None,
    None,
    Some("env"),
    Some("env")
)]
fn a_token_in_the_config_file_goes_only_to_the_server_beside_it(
    #[case] config: &str,
    #[case] flag: Option<&str>,
    #[case] server_variable: Option<&str>,
    #[case] token_variable: Option<&str>,
    #[case] sent: Option<&str>,
    #[values(&["tag", "list"], &["again", "tag", "list"])] args: &[&str],
) {
    let ctx = TestContext::new();
    let home = ctx.home_dir.path();
    let tags = response("200 OK", "", r#"{"value":[],"warnings":[]}"#);
    let (address, requests) = scripted(vec![tags]);
    let here = |text: &str| text.replace("ADDRESS", &address.to_string());
    write_user_config(&ctx, &here(&format!("[remote]\n{config}\n")));
    // An external subcommand that runs the CLI, which loads the same config.
    let stub = home.join("borrow-checker-again");
    let cli = assert_cmd::cargo::cargo_bin("borrow-checker");
    std::fs::write(
        &stub,
        format!("#!/bin/sh\nexec '{}' \"$@\"\n", cli.display()),
    )
    .expect("write");
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).expect("chmod");

    let mut cmd = client(&ctx);
    cmd.env("PATH", home)
        .envs(server_variable.map(|url| ("BC_SERVER", here(url))))
        .envs(token_variable.map(|token| ("BC_TOKEN", token)))
        .args(flag.map(|url| format!("--server={}", here(url))));
    let (code, _, stderr) = run(cmd.args(args));

    assert_eq!(code, Some(0_i32), "{stderr}");
    assert_eq!(bearers(&requests), [sent.map(str::to_owned)]);
    let notes = stderr
        .matches(&format!(
            "so http://{address}/ gets none. To send this server a token, set BC_TOKEN"
        ))
        .count();
    assert_eq!(notes, usize::from(sent.is_none()), "{stderr}");
}

/// The config file names the server in `configured_for`, with the token `file`.
#[rstest]
#[case::the_variable_over_the_rest(Some("env"), Some("ADDRESS"), "env")]
#[case::the_config_file_over_the_stored(None, Some("ADDRESS"), "file")]
#[case::the_stored_one_alone(None, None, "stored")]
#[case::the_stored_one_when_the_config_token_is_for_another_server(
    None,
    Some("127.0.0.1:9"),
    "stored"
)]
fn the_token_sent_is(
    #[case] variable: Option<&str>,
    #[case] configured_for: Option<&str>,
    #[case] sent: &str,
) {
    let ctx = TestContext::new();
    let tags = response("200 OK", "", r#"{"value":[],"warnings":[]}"#);
    let (address, requests) = scripted(vec![tags]);
    store_token(&ctx, address, "stored");
    if let Some(named) = configured_for {
        let host = named.replace("ADDRESS", &address.to_string());
        write_user_config(
            &ctx,
            &format!("[remote]\nurl = 'http://{host}'\ntoken = 'file'\n"),
        );
    }

    let (code, _, stderr) = run(client(&ctx)
        .envs(variable.map(|token| ("BC_TOKEN", token)))
        .args(["--server", &format!("http://{address}")])
        .args(["-vvv", "tag", "list"]));

    assert_eq!(code, Some(0_i32), "{stderr}");
    assert_eq!(bearers(&requests), [Some(sent.to_owned())]);
    assert!(!stderr.contains("gets none"), "{stderr}");
    assert!(!stderr.contains("stored"), "{stderr}");
}

#[cfg(unix)]
#[test]
fn an_external_subcommand_gets_the_stored_token() {
    let ctx = TestContext::new();
    let home = ctx.home_dir.path();
    let (address, _requests) = scripted(Vec::new());
    store_token(&ctx, address, "stored");
    let stub = home.join("borrow-checker-echo-token");
    std::fs::write(&stub, "#!/bin/sh\nprintf '%s' \"$BC_TOKEN\"\n").expect("write");
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).expect("chmod");

    let (code, stdout, stderr) = run(client(&ctx).env("PATH", home).args([
        "--server",
        &format!("http://{address}"),
        "echo-token",
    ]));

    assert_eq!((code, stdout.as_str()), (Some(0_i32), "stored"), "{stderr}");
}

#[test]
fn an_import_finishes_after_its_client_has_gone() {
    let ctx = TestContext::new();
    let rows: Vec<String> = (1_u32..=1500_u32)
        .map(|n| format!("2026-01-05,Shop {n},-1.00"))
        .collect();
    let lines: Vec<&str> = rows.iter().map(String::as_str).collect();
    import::statement(&ctx, "Everyday", "2026-01.csv", &lines);
    import::profile(&ctx, "everyday", "Everyday");
    import::accounts(&ctx, &["Assets:Everyday", "Expenses:Food"]);
    crate::export::stage_plugins(&ctx, &["csv"]);
    write_user_config(&ctx, &ledger_config(&ctx));
    let server = Server::start(&ctx, None);

    let mut child = common::cli(&ctx.home_dir.path().join("docs"))
        .args(["--server", server.url(), "sync", "--all"])
        .spawn()
        .expect("spawn");
    while server.running.is_empty() {
        assert_eq!(child.try_wait().expect("child"), None, "sync has not ended");
        std::thread::yield_now();
    }
    child.kill().expect("kill");
    let ended = child.wait().expect("wait");
    assert!(!ended.success(), "the client was gone before the answer");
    drop(server);

    let (_, stdout, _) = run(ctx.command().args(["--json", "import", "list"]));
    let reply: serde_json::Value = serde_json::from_str(&stdout).expect("json");
    let batch = |field: &str| reply.pointer(&format!("/value/0/{field}")).cloned();
    assert_eq!(
        (batch("state/kind"), batch("counts/new_transactions")),
        (
            Some(serde_json::json!("complete")),
            Some(serde_json::json!(1500_u32))
        )
    );
}

// MARK: Selection

#[rstest]
#[case::password("http://alice:hunter2@ledger.example")]
#[case::no_scheme("alice:hunter2@ledger.example")]
#[case::unparsable("http://alice:hunter2@ledger.example:port")]
#[case::query("https://ledger.example/?token=hunter2")]
#[case::other_scheme("hunter2://ledger.example")]
fn a_refused_address_is_not_repeated(#[case] url: &str) {
    let ctx = TestContext::new();

    for cmd in [
        client(&ctx).args(["--server", url]),
        client(&ctx).env("BC_SERVER", url),
    ] {
        let (code, _, stderr) = run(cmd.args(["-vvv", "tag", "list"]));

        assert_eq!(code, Some(1_i32));
        assert!(stderr.contains("the server address in"), "{stderr}");
        assert!(
            !stderr.contains("hunter2") && !stderr.contains("alice"),
            "{stderr}"
        );
    }
    assert_eq!(files_under(ctx.home_dir.path()), BTreeSet::new());
}

#[test]
fn an_empty_server_selects_the_local_ledger() {
    let ctx = TestContext::new();
    write_user_config(&ctx, "[remote]\nurl = \"http://127.0.0.1:9\"\n");

    run_ok(ctx.command(), &["--server", "", "tag", "create", "a"]);
    let mut listing = ctx.command();
    listing
        .env("XDG_CONFIG_HOME", ctx.home_dir.path().join(".config"))
        .env("BC_SERVER", "");
    let (code, stdout, stderr) = run(listing.args(["tag", "list"]));

    assert_eq!(code, Some(0_i32), "{stderr}");
    assert!(stdout.contains('a'), "{stdout}");
}

/// Port 9 has no listener, so an attempt to connect would change the error.
#[rstest]
#[case::backup_output("backup --output out.sqlite", "`backup --output`")]
#[case::rekey("backup rekey", "`backup rekey`")]
#[case::restore_path("restore ./notes.txt", "`restore <path>`")]
#[case::plugin_install("plugin install csv.wasm", "`plugin install`")]
#[case::plugin_remove("plugin remove csv", "`plugin remove`")]
#[case::db_path("--db-path other.db tag list", "--db-path names a ledger")]
fn a_local_operation_refuses_a_server_and_touches_no_file(
    #[case] args: &str,
    #[case] refusal: &str,
) {
    let ctx = TestContext::new();
    let home = ctx.home_dir.path();
    let url = "http://127.0.0.1:9/";
    write_user_config(&ctx, &format!("[remote]\nurl = \"{url}\"\n"));
    std::fs::write(home.join("notes.txt"), "not a ledger").expect("write");
    let before = files_under(home);

    for cmd in [
        &mut client(&ctx),
        client(&ctx).args(["--server", url]),
        client(&ctx).env("BC_SERVER", url),
    ] {
        let (code, stdout, stderr) = run(cmd.current_dir(home).args(args.split(' ')));

        assert_eq!((code, stdout.as_str()), (Some(1_i32), ""));
        assert!(stderr.contains(refusal), "{stderr}");
        assert!(stderr.contains(url), "{stderr}");
    }
    assert_eq!(files_under(home), before);
}

#[test]
fn completions_need_no_ledger_and_refuse_only_an_explicit_server() {
    let ctx = TestContext::new();
    let url = "http://127.0.0.1:9";

    let (code, stdout, _) = run(client(&ctx)
        .env("BC_SERVER", url)
        .args(["completions", "bash"]));
    assert_eq!(code, Some(0_i32));
    assert!(stdout.contains("borrow-checker"), "{stdout}");
    assert_eq!(files_under(ctx.home_dir.path()), BTreeSet::new());

    let (refused, _, stderr) = run(client(&ctx).args(["--server", url, "completions", "bash"]));
    assert_eq!(refused, Some(1_i32));
    assert!(stderr.contains("takes no --server"), "{stderr}");
}
