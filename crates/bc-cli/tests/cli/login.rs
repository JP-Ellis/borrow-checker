//! `login` and `logout`, against a server with sign-in and a scripted one.

#![expect(
    clippy::tests_outside_test_module,
    reason = "integration test file — tests/ directory is implicitly cfg(test)"
)]

use std::io::BufRead as _;
use std::io::BufReader;
use std::io::Read as _;
use std::net::TcpListener;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt as _;
use std::process::Stdio;
#[cfg(unix)]
use std::sync::mpsc;

use pretty_assertions::assert_eq;
use rstest::rstest;

use crate::common;
use crate::common::TestContext;
use crate::config::write_user_config;
use crate::remote::Server;
use crate::remote::client;
use crate::remote::response;
use crate::remote::run;
use crate::remote::scripted;
use crate::remote::store_token;
use crate::sign_in::SignIn;

/// What one run of the CLI printed and how it exited.
struct Ran {
    /// The exit code.
    code: Option<i32>,
    /// Stdout.
    stdout: String,
    /// Stderr.
    stderr: String,
}

/// Runs `args` on the machine `ctx`.
fn cli(ctx: &TestContext, args: &[&str]) -> Ran {
    let (code, stdout, stderr) = run(client(ctx).args(args));
    Ran {
        code,
        stdout,
        stderr,
    }
}

/// Runs `args`, and calls `act` with the code it shows while it waits.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn acting_on_the_code(ctx: &TestContext, args: &[&str], act: impl FnOnce(&str)) -> Ran {
    let home = ctx.home_dir.path();
    let mut child = common::cli(home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    let mut lines = BufReader::new(child.stderr.take().expect("piped"));
    let mut stderr = String::new();
    let code = loop {
        let start = stderr.len();
        let read = lines.read_line(&mut stderr).expect("read stderr");
        assert!(read > 0, "no code was shown:\n{stderr}");
        let line = stderr.get(start..).expect("the line just read");
        if let Some((_, code)) = line.trim_end().split_once(" and enter ") {
            break code.to_owned();
        }
    };
    act(&code);
    lines.read_to_string(&mut stderr).expect("read stderr");
    let output = child.wait_with_output().expect("wait");
    Ran {
        code: output.status.code(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr,
    }
}

/// Runs `args`, and answers the code it shows as the person on `signing`.
fn answered(ctx: &TestContext, signing: &SignIn, args: &[&str], approve: bool) -> Ran {
    acting_on_the_code(ctx, args, |code| signing.answer(code, approve))
}

/// Signs `ctx` in to `signing`, which must succeed.
fn sign_in(ctx: &TestContext, signing: &SignIn) -> Ran {
    let ran = answered(ctx, signing, &["login", signing.url()], true);
    assert_eq!(ran.code, Some(0_i32), "{}", ran.stderr);
    ran
}

/// Runs `login --with-token` against `url` with `token` on stdin.
fn with_token(ctx: &TestContext, url: &str, token: &str, variable: Option<&str>) -> Ran {
    let mut cmd = client(ctx);
    cmd.envs(variable.map(|value| ("BC_TOKEN", value)))
        .args(["login", url, "--with-token"])
        .write_stdin(format!("{token}\n"));
    let (code, stdout, stderr) = run(&mut cmd);
    Ran {
        code,
        stdout,
        stderr,
    }
}

/// The credentials file of `ctx`, or `None` without one.
fn credentials(ctx: &TestContext) -> Option<String> {
    let path = ctx
        .home_dir
        .path()
        .join(".local/state/borrow-checker/credentials.toml");
    std::fs::read_to_string(path).ok()
}

/// The token in the credentials file of `ctx`, which holds one.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn stored_token(ctx: &TestContext) -> String {
    credentials(ctx)
        .expect("a credentials file")
        .lines()
        .find_map(|line| line.strip_prefix("token = "))
        .expect("a token")
        .trim_matches('"')
        .to_owned()
}

/// Whether `ctx` keeps a token for any server.
fn keeps_a_token(ctx: &TestContext) -> bool {
    credentials(ctx).is_some_and(|text| text.contains("token"))
}

/// An address that nothing listens on.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn closed_address() -> core::net::SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    listener.local_addr().expect("address")
}

// MARK: Signing in

#[test]
fn login_stores_a_token_that_later_commands_use() {
    let signing = SignIn::start();
    let ctx = TestContext::new();
    let url = signing.url();

    let ran = sign_in(&ctx, &signing);

    let config = ctx
        .home_dir
        .path()
        .join(".config")
        .join("borrow-checker")
        .join("config.toml");
    for expected in [
        format!("Open {url}/activate and enter "),
        "Signed in as alex. Expires after 30 days unused.\n".to_owned(),
        format!(
            "To use this server by default, add to {}:\n  [remote]\n  url = \"{url}\"\n",
            config.display()
        ),
    ] {
        assert!(ran.stderr.contains(&expected), "{}", ran.stderr);
    }
    assert_eq!(ran.stdout, "");
    let listed = cli(&ctx, &["--server", url, "tag", "list"]);
    assert_eq!(listed.code, Some(0_i32), "{}", listed.stderr);
}

#[test]
fn login_is_quiet_about_config_that_already_names_the_server() {
    let signing = SignIn::start();
    let ctx = TestContext::new();
    write_user_config(&ctx, &format!("[remote]\nurl = '{}/'\n", signing.url()));

    let ran = answered(&ctx, &signing, &["login"], true);

    assert_eq!(ran.code, Some(0_i32), "{}", ran.stderr);
    assert!(!ran.stderr.contains("[remote]"), "{}", ran.stderr);
}

#[test]
fn signing_in_again_revokes_the_old_token() {
    let signing = SignIn::start();
    let ctx = TestContext::new();
    sign_in(&ctx, &signing);
    let first = stored_token(&ctx);

    sign_in(&ctx, &signing);

    let second = stored_token(&ctx);
    assert_eq!(
        (signing.status_of(&first), signing.status_of(&second)),
        (401, 200)
    );
}

#[test]
fn a_denied_login_stores_nothing() {
    let signing = SignIn::start();
    let ctx = TestContext::new();

    let ran = answered(&ctx, &signing, &["login", signing.url()], false);

    assert_eq!(ran.code, Some(1_i32), "{}", ran.stderr);
    assert!(ran.stderr.contains("was denied"), "{}", ran.stderr);
    assert!(
        ran.stderr.contains("borrow-checker login"),
        "{}",
        ran.stderr
    );
    assert!(!keeps_a_token(&ctx));
}

#[rstest]
#[case::http_elsewhere(&["login", "http://ledger.example"], "needs https")]
#[case::no_server(&["login"], "name a server")]
#[case::an_empty_flag(&["--server", "", "login"], "name a server")]
fn login_is_refused(#[case] args: &[&str], #[case] why: &str) {
    let ctx = TestContext::new();

    let ran = cli(&ctx, args);

    assert_eq!(ran.code, Some(1_i32), "{}", ran.stderr);
    assert!(ran.stderr.contains(why), "{}", ran.stderr);
    assert_eq!(credentials(&ctx), None);
}

#[rstest]
#[case::with_a_code(false)]
#[case::with_a_token(true)]
fn a_server_without_sign_in_says_so(#[case] by_token: bool) {
    let machine = TestContext::new();
    write_user_config(&machine, &crate::config::ledger_config(&machine));
    let server = Server::start(&machine, None);
    let ctx = TestContext::new();

    let ran = if by_token {
        with_token(&ctx, server.url(), "not-a-real-token", None)
    } else {
        cli(&ctx, &["login", server.url()])
    };

    assert_eq!(ran.code, Some(1_i32), "{}", ran.stderr);
    for part in [
        "has no sign-in",
        "[server] token",
        "BC_TOKEN",
        "[remote] token",
    ] {
        assert!(ran.stderr.contains(part), "{}", ran.stderr);
    }
    assert_eq!(credentials(&ctx), None);
}

#[test]
fn with_token_reads_stdin() {
    let signing = SignIn::start();
    let ctx = TestContext::new();
    let url = signing.url();

    let refused = with_token(&ctx, url, "bcm_not-a-real-token", None);
    assert_eq!(refused.code, Some(1_i32), "{}", refused.stderr);
    assert!(
        refused.stderr.contains("refused the token"),
        "{}",
        refused.stderr
    );
    assert!(
        !refused.stderr.contains("not-a-real-token"),
        "{}",
        refused.stderr
    );
    assert_eq!(credentials(&ctx), None);

    let token = signing.machine_token("backup");
    let ran = with_token(&ctx, url, &token, None);

    assert_eq!(ran.code, Some(0_i32), "{}", ran.stderr);
    assert!(ran.stderr.contains("Signed in as alex."), "{}", ran.stderr);
    assert!(!ran.stderr.contains("30 days"), "{}", ran.stderr);
    assert!(!ran.stderr.contains("used first"), "{}", ran.stderr);
    assert_eq!(stored_token(&ctx), token);
    let listed = cli(&ctx, &["--server", url, "tag", "list"]);
    assert_eq!(listed.code, Some(0_i32), "{}", listed.stderr);
}

#[test]
fn a_configured_token_is_reported_as_used_first() {
    let signing = SignIn::start();
    let ctx = TestContext::new();
    let token = signing.machine_token("backup");

    let ran = with_token(&ctx, signing.url(), &token, Some("another-token"));

    assert_eq!(ran.code, Some(0_i32), "{}", ran.stderr);
    assert!(ran.stderr.contains("is used first"), "{}", ran.stderr);
    assert_eq!(stored_token(&ctx), token);
}

// MARK: Signing in, against a scripted server

/// The answer that starts a login, with no wait between polls.
fn started(user_code: &str, verify_url: &str) -> String {
    let body = serde_json::json!({
        "user_code": user_code,
        "verify_url": verify_url,
        "poll_secret": "not-a-real-secret",
        "interval_secs": 0_u32,
    });
    response("200 OK", "", &body.to_string())
}

/// The answer to a poll of an approved login.
fn approved(user: &str) -> String {
    let body = serde_json::json!({
        "status": "approved",
        "token": "bcl_not-a-real-token",
        "user": user,
    });
    response("200 OK", "", &body.to_string())
}

/// Runs `login` against a server that gives `answers`.
fn scripted_login(ctx: &TestContext, answers: Vec<String>) -> Ran {
    let (address, _requests) = scripted(answers);
    cli(ctx, &["login", &format!("http://{address}")])
}

#[rstest]
#[case::expired(
    vec![
        started("WDJB-MJHT", "http://127.0.0.1/activate"),
        response("200 OK", "", r#"{"status":"expired"}"#),
    ],
    &["expired", "borrow-checker login"]
)]
#[case::expired_after_a_lost_connection(
    vec![
        started("WDJB-MJHT", "http://127.0.0.1/activate"),
        String::new(),
        response("200 OK", "", r#"{"status":"expired"}"#),
    ],
    &["expired", "may exist", "token list`"]
)]
#[case::poll_failed(
    vec![
        started("WDJB-MJHT", "http://127.0.0.1/activate"),
        response(
            "500 Internal Server Error",
            "",
            r#"{"kind":"internal","detail":"invented failure"}"#,
        ),
    ],
    &["invented failure", "may exist", "borrow-checker login"]
)]
#[case::proxy_failed_a_poll(
    vec![
        started("WDJB-MJHT", "http://127.0.0.1/activate"),
        response("502 Bad Gateway", "", "<html>"),
    ],
    &["502", "may exist"]
)]
#[case::poll_unreadable(
    vec![
        started("WDJB-MJHT", "http://127.0.0.1/activate"),
        response("200 OK", "", "<html>"),
    ],
    &["not BorrowChecker's", "may exist"]
)]
#[case::too_many(
    vec![response(
        "429 Too Many Requests",
        "",
        r#"{"kind":"validation","detail":"x"}"#,
    )],
    &["Try again in a few minutes"]
)]
#[case::not_a_web_address(
    vec![started("WDJB-MJHT", "file:///etc/passwd")],
    &["not a web address"]
)]
#[case::not_borrow_checker(
    vec![response("404 Not Found", "", "<html>")],
    &["Check the address"]
)]
fn a_login_that_cannot_finish_says_why(#[case] answers: Vec<String>, #[case] says: &[&str]) {
    let ctx = TestContext::new();

    let ran = scripted_login(&ctx, answers);

    assert_eq!(ran.code, Some(1_i32), "{}", ran.stderr);
    for part in says {
        assert!(ran.stderr.contains(part), "{}", ran.stderr);
    }
    assert!(!ran.stderr.contains("passwd"), "{}", ran.stderr);
    assert_eq!(
        ran.stderr.contains("may exist"),
        says.contains(&"may exist"),
        "{}",
        ran.stderr
    );
    assert_eq!(credentials(&ctx), None);
}

#[test]
fn polling_outlasts_a_lost_connection() {
    let ctx = TestContext::new();

    let ran = scripted_login(
        &ctx,
        vec![
            started("WDJB-MJHT", "http://127.0.0.1/activate"),
            String::new(),
            response("200 OK", "", r#"{"status":"pending"}"#),
            approved("alex"),
        ],
    );

    assert_eq!(ran.code, Some(0_i32), "{}", ran.stderr);
    assert_eq!(stored_token(&ctx), "bcl_not-a-real-token");
}

#[test]
fn text_from_the_server_reaches_the_terminal_without_control_characters() {
    let ctx = TestContext::new();

    let ran = scripted_login(
        &ctx,
        vec![
            started("WD\u{1b}JB", "http://127.0.0.1/act\u{1b}ivate"),
            approved("al\u{1b}\u{7}ex"),
        ],
    );

    assert_eq!(ran.code, Some(0_i32), "{}", ran.stderr);
    assert!(ran.stderr.contains("enter WDJB"), "{}", ran.stderr);
    assert!(ran.stderr.contains("Signed in as alex."), "{}", ran.stderr);
    assert!(
        !ran.stderr.chars().any(|c| c.is_control() && c != '\n'),
        "{:?}",
        ran.stderr
    );
}

// MARK: A token that cannot be saved

/// The first line of each request, and the bearer token it carried.
#[cfg(unix)]
fn sent(requests: &mpsc::Receiver<(usize, String)>) -> Vec<(String, Option<String>)> {
    requests
        .try_iter()
        .map(|(_, text)| {
            let line = text.lines().next().unwrap_or_default();
            let bearer = text
                .lines()
                .find_map(|header| header.strip_prefix("authorization: Bearer "))
                .map(str::to_owned);
            (line.trim_end_matches(" HTTP/1.1").to_owned(), bearer)
        })
        .collect()
}

/// The stored file is opened to other users while the login waits, so that the
/// save is refused. Unix only, since Windows has no such modes.
#[cfg(unix)]
#[rstest]
#[case::revoked(Some(response("204 No Content", "", "")), false)]
#[case::not_revoked(None, true)]
fn a_login_token_that_cannot_be_saved_is_revoked(
    #[case] logout: Option<String>,
    #[case] warns: bool,
) {
    let ctx = TestContext::new();
    // A wait long enough to change the file before the poll.
    let start = serde_json::json!({
        "user_code": "WDJB-MJHT",
        "verify_url": "http://127.0.0.1/activate",
        "poll_secret": "not-a-real-secret",
        "interval_secs": 2_u32,
    });
    let mut answers = vec![response("200 OK", "", &start.to_string()), approved("alex")];
    answers.extend(logout);
    let (address, requests) = scripted(answers);
    store_token(&ctx, address, "bcl_the-old-token");
    let before = credentials(&ctx);
    let file = ctx
        .home_dir
        .path()
        .join(".local/state/borrow-checker/credentials.toml");

    let ran = acting_on_the_code(&ctx, &["login", &format!("http://{address}")], |_code| {
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).expect("chmod");
    });

    assert_eq!(ran.code, Some(1_i32), "{}", ran.stderr);
    assert!(ran.stderr.contains("chmod 600"), "{}", ran.stderr);
    let host = gethostname::gethostname().to_string_lossy().into_owned();
    let warning = format!("a token named {host} may stay valid");
    assert_eq!(ran.stderr.contains(&warning), warns, "{}", ran.stderr);
    assert_eq!(credentials(&ctx), before);
    assert_eq!(
        sent(&requests),
        [
            ("POST /auth/device".to_owned(), None),
            ("POST /auth/device/poll".to_owned(), None),
            (
                "POST /auth/logout".to_owned(),
                Some("bcl_not-a-real-token".to_owned())
            ),
        ]
    );
}

/// The state directory is read-only, so that nothing can be written in it. Unix
/// only, since Windows has no such modes.
#[cfg(unix)]
#[test]
fn a_token_from_stdin_that_cannot_be_saved_is_not_revoked() {
    let ctx = TestContext::new();
    let me = response("200 OK", "", r#"{"enabled":true,"user":"alex"}"#);
    let (address, requests) = scripted(vec![me]);
    let state = ctx.home_dir.path().join(".local/state");
    std::fs::create_dir_all(&state).expect("state dir");
    std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o500)).expect("chmod");

    let ran = with_token(&ctx, &format!("http://{address}"), "bcl_held-by-alex", None);

    std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o700)).expect("chmod");
    assert_eq!(ran.code, Some(1_i32), "{}", ran.stderr);
    assert!(ran.stderr.contains("cannot write"), "{}", ran.stderr);
    assert_eq!(
        sent(&requests),
        [(
            "GET /auth/me".to_owned(),
            Some("bcl_held-by-alex".to_owned())
        )]
    );
}

// MARK: Signing out

#[test]
fn logout_revokes_and_forgets() {
    let signing = SignIn::start();
    let ctx = TestContext::new();
    sign_in(&ctx, &signing);
    let token = stored_token(&ctx);

    let ran = cli(&ctx, &["logout", signing.url()]);

    assert_eq!(ran.code, Some(0_i32), "{}", ran.stderr);
    assert!(ran.stderr.contains("Signed out"), "{}", ran.stderr);
    assert_eq!(signing.status_of(&token), 401);
    assert!(!keeps_a_token(&ctx));
}

#[test]
fn logout_while_the_server_is_down_says_so() {
    let ctx = TestContext::new();
    let address = closed_address();
    store_token(&ctx, address, "bcl_not-a-real-token");

    let ran = cli(&ctx, &["--server", &format!("http://{address}"), "logout"]);

    assert_eq!(ran.code, Some(0_i32), "{}", ran.stderr);
    assert!(ran.stderr.contains("may stay valid"), "{}", ran.stderr);
    assert!(!keeps_a_token(&ctx));
}

#[test]
fn logout_does_not_trust_a_401_that_is_not_the_servers() {
    let ctx = TestContext::new();
    let (address, _requests) = scripted(vec![response("401 Unauthorized", "", "<html>")]);
    store_token(&ctx, address, "bcl_not-a-real-token");

    let ran = cli(&ctx, &["logout", &format!("http://{address}")]);

    assert_eq!(ran.code, Some(0_i32), "{}", ran.stderr);
    assert!(ran.stderr.contains("may stay valid"), "{}", ran.stderr);
    assert!(!ran.stderr.contains("Signed out"), "{}", ran.stderr);
}

#[test]
fn logout_keeps_a_machine_token_valid() {
    let signing = SignIn::start();
    let ctx = TestContext::new();
    let token = signing.machine_token("backup");
    let stored = with_token(&ctx, signing.url(), &token, None);
    assert_eq!(stored.code, Some(0_i32), "{}", stored.stderr);

    let ran = cli(&ctx, &["logout", signing.url()]);

    assert_eq!(ran.code, Some(0_i32), "{}", ran.stderr);
    assert!(ran.stderr.contains("stays valid"), "{}", ran.stderr);
    assert_eq!(signing.status_of(&token), 200);
    assert!(!keeps_a_token(&ctx));
}

#[test]
fn logout_everywhere_ends_every_token() {
    let signing = SignIn::start();
    let ctx = TestContext::new();
    sign_in(&ctx, &signing);
    let own = stored_token(&ctx);
    let other = signing.machine_token("backup");

    let ran = cli(&ctx, &["logout", signing.url(), "--everywhere"]);

    assert_eq!(ran.code, Some(0_i32), "{}", ran.stderr);
    assert_eq!(
        (signing.status_of(&own), signing.status_of(&other)),
        (401, 401)
    );
    assert!(!keeps_a_token(&ctx));
}

#[rstest]
#[case::machine_token("bcm_not-a-real-token", "a machine token cannot")]
#[case::server_down("bcl_not-a-real-token", "may not have been ended: cannot reach")]
fn logout_everywhere_keeps_a_token_when_nothing_ends(#[case] token: &str, #[case] why: &str) {
    let ctx = TestContext::new();
    let address = closed_address();
    store_token(&ctx, address, token);

    let ran = cli(
        &ctx,
        &["logout", &format!("http://{address}"), "--everywhere"],
    );

    assert_eq!(ran.code, Some(1_i32), "{}", ran.stderr);
    assert!(ran.stderr.contains(why), "{}", ran.stderr);
    assert_eq!(stored_token(&ctx), token);
}

#[rstest]
#[case::plain(&[], 0_i32)]
#[case::everywhere(&["--everywhere"], 1_i32)]
fn logout_with_nothing_stored_says_so(#[case] flags: &[&str], #[case] code: i32) {
    let ctx = TestContext::new();
    let url = format!("http://{}", closed_address());

    let ran = cli(&ctx, &[&["logout", &url], flags].concat());

    assert_eq!(ran.code, Some(code), "{}", ran.stderr);
    assert!(ran.stderr.contains("no token is stored"), "{}", ran.stderr);
}
