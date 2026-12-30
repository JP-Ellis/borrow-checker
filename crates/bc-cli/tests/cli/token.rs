//! `token`, against a server with sign-in, a scripted one and the server's own
//! machine.

#![expect(
    clippy::tests_outside_test_module,
    reason = "integration test file — tests/ directory is implicitly cfg(test)"
)]

use core::net::SocketAddr;

use jiff::Timestamp;
use jiff::ToSpan as _;
use jiff::tz::TimeZone;
use pretty_assertions::assert_eq;
use regex::Regex;
use rstest::rstest;
use serde_json::Value;

use crate::common::TestContext;
use crate::remote::client;
use crate::remote::files_under;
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

/// Runs `args` on the machine `ctx`, with `BC_TOKEN` set to `variable`.
fn cli_with(ctx: &TestContext, args: &[&str], variable: Option<&str>) -> Ran {
    let mut cmd = client(ctx);
    cmd.envs(variable.map(|value| ("BC_TOKEN", value)))
        .args(args);
    let (code, stdout, stderr) = run(&mut cmd);
    Ran {
        code,
        stdout,
        stderr,
    }
}

/// Runs `args` on the machine `ctx`.
fn cli(ctx: &TestContext, args: &[&str]) -> Ran {
    cli_with(ctx, args, None)
}

/// Runs `args`, which must succeed.
fn cli_ok(ctx: &TestContext, args: &[&str]) -> Ran {
    let ran = cli(ctx, args);
    assert_eq!(ran.code, Some(0_i32), "{}", ran.stderr);
    ran
}

/// A machine that holds a login token of `alex` for the server.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn signed_in(signing: &SignIn) -> TestContext {
    let ctx = TestContext::new();
    let address: SocketAddr = signing
        .url()
        .trim_start_matches("http://")
        .parse()
        .expect("an address");
    store_token(&ctx, address, &signing.login_token("cli").0);
    ctx
}

/// Runs `token` with `args` against the server.
fn token(ctx: &TestContext, signing: &SignIn, args: &[&str]) -> Ran {
    cli(ctx, &[&["--server", signing.url(), "token"], args].concat())
}

/// Runs `token` with `args` on the server's own machine.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn on_the_server(signing: &SignIn, args: &[&str]) -> Ran {
    let ctx = TestContext::new();
    let db_path = signing.db_path().to_str().expect("a UTF-8 path");
    cli(&ctx, &[&["--db-path", db_path, "token"], args].concat())
}

/// The list in the `--json` output of `token list`.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn listed(ran: &Ran) -> Vec<Value> {
    assert_eq!(ran.code, Some(0_i32), "{}", ran.stderr);
    let reply: Value = serde_json::from_str(&ran.stdout).expect("JSON");
    reply
        .get("value")
        .and_then(Value::as_array)
        .expect("a list")
        .clone()
}

/// The text of `field` in a listed token.
fn text<'a>(token: &'a Value, field: &str) -> &'a str {
    token.get(field).and_then(Value::as_str).unwrap_or_default()
}

/// Asserts that `ran` exited with 1 and said every one of `says`.
fn assert_fails(ran: &Ran, says: &[&str]) {
    assert_eq!(ran.code, Some(1_i32), "{}", ran.stderr);
    for part in says {
        assert!(ran.stderr.contains(part), "{part}: {}", ran.stderr);
    }
}

// MARK: Transport

#[rstest]
#[case::elsewhere("http://ledger.invalid", true)]
#[case::this_machine("http://127.0.0.1:9", false)]
fn a_token_sent_unencrypted_is_warned_about(#[case] url: &str, #[case] warns: bool) {
    let ran = cli_with(
        &TestContext::new(),
        &["--server", url, "token", "list"],
        Some("invented-token"),
    );

    assert_fails(&ran, &[]);
    assert_eq!(ran.stdout, "");
    let warning = format!("warning: {url}/ is not encrypted, so the token");
    assert_eq!(ran.stderr.contains(&warning), warns, "{}", ran.stderr);
}

// MARK: Creating

#[test]
fn a_created_token_is_all_of_stdout() {
    let signing = SignIn::start();
    let ctx = signed_in(&signing);

    let ran = token(&ctx, &signing, &["create", "media-backup"]);

    assert_eq!(ran.code, Some(0_i32), "{}", ran.stderr);
    let shape = Regex::new(r"^bcm_[0-9a-f]{64}\n$").expect("valid regex");
    assert!(shape.is_match(&ran.stdout), "{}", ran.stdout);
    let year = Timestamp::now()
        .to_zoned_datetime(TimeZone::UTC)
        .checked_add(1_i32.year())
        .expect("in range")
        .date()
        .to_string();
    for part in ["shown this once", &format!("expires on {year}")] {
        assert!(ran.stderr.contains(part), "{}", ran.stderr);
    }
    let used = cli_with(
        &TestContext::new(),
        &["--server", signing.url(), "tag", "list"],
        Some(ran.stdout.trim_end()),
    );
    assert_eq!(used.code, Some(0_i32), "{}", used.stderr);
}

#[test]
fn a_created_token_can_be_read_as_json() {
    let signing = SignIn::start();
    let ctx = signed_in(&signing);

    let ran = token(&ctx, &signing, &["create", "media-backup", "--json"]);

    assert_eq!(ran.code, Some(0_i32), "{}", ran.stderr);
    let reply: Value = serde_json::from_str(&ran.stdout).expect("JSON");
    let secret = reply.pointer("/value/token").and_then(Value::as_str);
    assert_eq!(signing.status_of(secret.expect("a token")), 200);
    assert_eq!(
        reply.pointer("/value/info/name"),
        Some(&Value::from("media-backup"))
    );
}

#[test]
fn the_default_expiry_is_a_year() {
    let signing = SignIn::start();
    let ctx = signed_in(&signing);
    let made = token(&ctx, &signing, &["create", "media-backup"]);
    assert_eq!(made.code, Some(0_i32), "{}", made.stderr);

    let ran = token(&ctx, &signing, &["list", "--json"]);

    let tokens = listed(&ran);
    let found = tokens
        .iter()
        .find(|found| text(found, "name") == "media-backup")
        .expect("the token");
    let time = |field| text(found, field).parse::<Timestamp>().expect("a time");
    let year_on = time("created_at")
        .to_zoned_datetime(TimeZone::UTC)
        .checked_add(1_i32.year())
        .expect("in range")
        .timestamp();
    // The two ends read the clock a moment apart.
    let apart = time("expires_at").as_second().abs_diff(year_on.as_second());
    assert!(apart <= 60, "{found}");
}

#[rstest]
#[case::no_time("0d")]
#[case::the_past("-1d")]
#[case::never("never")]
#[case::not_a_span("soon")]
fn a_bad_expiry_is_refused(#[case] expires: &str) {
    let ctx = TestContext::new();

    let ran = cli(
        &ctx,
        &[
            "--server",
            "http://127.0.0.1:9",
            "token",
            "create",
            "media-backup",
            "--expires",
            expires,
        ],
    );

    assert_fails(&ran, &["--expires"]);
}

#[test]
fn create_needs_a_server() {
    let ctx = TestContext::new();

    let ran = cli(&ctx, &["token", "create", "media-backup"]);

    assert_fails(&ran, &["borrow-checker login"]);
}

#[rstest]
#[case::no_answer(String::new(), true)]
#[case::proxy_failed(response("502 Bad Gateway", "", "<html>"), true)]
#[case::unreadable(response("200 OK", "", "<html>"), true)]
#[case::refused(
    response("409 Conflict", "", r#"{"kind":"conflict","detail":"invented"}"#),
    false
)]
fn a_lost_answer_says_that_the_token_may_exist(#[case] answer: String, #[case] may_exist: bool) {
    let ctx = TestContext::new();
    let (address, _requests) = scripted(vec![answer]);
    let url = format!("http://{address}");

    let ran = cli(&ctx, &["--server", &url, "token", "create", "media-backup"]);

    assert_fails(&ran, &[]);
    assert_eq!(ran.stdout, "");
    let hint = format!(
        "`borrow-checker --server {url}/ token list`, then \
         `borrow-checker --server {url}/ token revoke <ID>`"
    );
    assert_eq!(
        ran.stderr.contains("may exist"),
        may_exist,
        "{}",
        ran.stderr
    );
    assert_eq!(ran.stderr.contains(&hint), may_exist, "{}", ran.stderr);
}

#[test]
fn a_server_that_was_never_reached_made_no_token() {
    let ctx = TestContext::new();
    // Nothing listens on port 1.
    let ran = cli(
        &ctx,
        &[
            "--server",
            "http://127.0.0.1:1",
            "token",
            "create",
            "backup",
        ],
    );

    assert_fails(&ran, &["cannot reach"]);
    assert!(!ran.stderr.contains("may exist"), "{}", ran.stderr);
}

// MARK: A token that may not manage tokens

#[rstest]
#[case::stored(false, &["a machine token cannot manage tokens", "borrow-checker login"])]
#[case::configured(
    true,
    &[
        "a machine token cannot manage tokens",
        "BC_TOKEN or [remote] token was sent",
        "stored login token",
    ]
)]
fn a_machine_token_cannot_manage_tokens(#[case] configured: bool, #[case] says: &[&str]) {
    let signing = SignIn::start();
    let machine = signing.machine_token("backup");
    let (ctx, variable) = if configured {
        (signed_in(&signing), Some(machine.as_str()))
    } else {
        let ctx = TestContext::new();
        let address: SocketAddr = signing
            .url()
            .trim_start_matches("http://")
            .parse()
            .expect("an address");
        store_token(&ctx, address, &machine);
        (ctx, None)
    };

    let ran = cli_with(
        &ctx,
        &["--server", signing.url(), "token", "list"],
        variable,
    );

    assert_fails(&ran, says);
}

// MARK: Listing and revoking on a server

#[test]
fn an_expired_token_is_listed_as_expired() {
    let signing = SignIn::start();
    let ctx = signed_in(&signing);
    let id = signing.expired_token("old-nas");

    let ran = token(&ctx, &signing, &["list"]);

    assert_eq!(ran.code, Some(0_i32), "{}", ran.stderr);
    let row = ran
        .stdout
        .lines()
        .find(|line| line.contains(&id))
        .unwrap_or_default();
    for part in ["machine", "old-nas", "never", "expired"] {
        assert!(row.contains(part), "{part}: {}", ran.stdout);
    }
}

#[rstest]
#[case::by_name(false)]
#[case::by_id(true)]
fn revoke_takes_a_name_or_an_id(#[case] by_id: bool) {
    let signing = SignIn::start();
    let ctx = signed_in(&signing);
    let (secret, id) = signing.machine_token_of(signing.user(), "media-backup");
    let target = if by_id { id.as_str() } else { "media-backup" };

    let ran = token(&ctx, &signing, &["revoke", target]);

    assert_eq!(ran.code, Some(0_i32), "{}", ran.stderr);
    assert!(
        ran.stdout
            .contains(&format!("Revoked the machine token media-backup ({id})")),
        "{}",
        ran.stdout
    );
    assert_eq!(signing.status_of(&secret), 401);
}

#[test]
fn a_live_token_is_revoked_before_an_expired_one_of_its_name() {
    let signing = SignIn::start();
    let ctx = signed_in(&signing);
    let expired = signing.expired_token("media-backup");
    let (secret, _) = signing.machine_token_of(signing.user(), "media-backup");

    cli_ok(
        &ctx,
        &["--server", signing.url(), "token", "revoke", "media-backup"],
    );
    assert_eq!(signing.status_of(&secret), 401);
    let after = token(&ctx, &signing, &["revoke", "media-backup"]);

    assert_eq!(after.code, Some(0_i32), "{}", after.stderr);
    assert!(after.stdout.contains(&expired), "{}", after.stdout);
}

#[test]
fn an_ambiguous_name_revokes_nothing() {
    let signing = SignIn::start();
    let ctx = signed_in(&signing);
    let (login, login_id) = signing.login_token("laptop");
    let (machine, machine_id) = signing.machine_token_of(signing.user(), "laptop");

    let ran = token(&ctx, &signing, &["revoke", "laptop"]);

    assert_fails(&ran, &[&login_id, &machine_id]);
    assert_eq!(
        (signing.status_of(&login), signing.status_of(&machine)),
        (200, 200)
    );
}

#[test]
fn an_unknown_name_exits_2() {
    let signing = SignIn::start();
    let ctx = signed_in(&signing);

    let ran = token(&ctx, &signing, &["revoke", "nothing"]);

    assert_eq!(ran.code, Some(2_i32), "{}", ran.stderr);
}

#[test]
fn text_from_the_server_is_listed_without_control_characters() {
    let ctx = TestContext::new();
    let body = serde_json::json!([{
        "id": "tok_1",
        "kind": "machine",
        "name": "me\u{1b}dia\u{9b}",
        "created_at": "2026-01-01T00:00:00Z",
        "last_used_at": null,
        "expires_at": "2027-01-01T00:00:00Z",
    }]);
    let (address, _requests) = scripted(vec![response("200 OK", "", &body.to_string())]);

    let ran = cli_ok(
        &ctx,
        &["--server", &format!("http://{address}"), "token", "list"],
    );

    assert!(ran.stdout.contains("media"), "{}", ran.stdout);
    assert!(
        !ran.stdout.chars().any(|c| c.is_control() && c != '\n'),
        "{:?}",
        ran.stdout
    );
}

#[rstest]
#[case::name("--user", "alex")]
#[case::id("--user-id", "1")]
fn a_user_needs_the_servers_own_machine(#[case] flag: &str, #[case] value: &str) {
    let ctx = TestContext::new();

    let ran = cli(
        &ctx,
        &[
            "--server",
            "http://127.0.0.1:9",
            "token",
            "revoke",
            flag,
            value,
        ],
    );

    assert_fails(&ran, &[flag, "server's own machine"]);
}

#[rstest]
#[case::a_name_and_an_id(&["backup", "--user-id", "1"])]
#[case::a_user_and_an_id(&["--user", "alex", "--user-id", "1"])]
fn revoke_takes_one_kind_of_target(#[case] targets: &[&str]) {
    let ctx = TestContext::new();

    let ran = cli(&ctx, &[&["token", "revoke"], targets].concat());

    assert!(ran.stderr.contains("cannot be used with"), "{}", ran.stderr);
}

// MARK: On the server's own machine

#[test]
fn on_the_server_every_users_tokens_are_listed() {
    let signing = SignIn::start();
    signing.machine_token("media-backup");
    let sam = signing.person("subject-2", "sam");
    signing.machine_token_of(sam.id, "nas");

    let ran = on_the_server(&signing, &["list", "--json"]);

    let mut owners: Vec<_> = listed(&ran)
        .iter()
        .map(|token| {
            (
                text(token, "user").to_owned(),
                text(token, "name").to_owned(),
            )
        })
        .collect();
    owners.sort();
    assert_eq!(
        owners,
        [
            ("alex".to_owned(), "media-backup".to_owned()),
            ("sam".to_owned(), "nas".to_owned()),
        ]
    );
    let table = on_the_server(&signing, &["list"]);
    for part in ["USER", "alex", "sam"] {
        assert!(table.stdout.contains(part), "{part}: {}", table.stdout);
    }
}

#[test]
fn on_the_server_a_name_that_two_users_share_is_ambiguous() {
    let signing = SignIn::start();
    let (first, first_id) = signing.machine_token_of(signing.user(), "backup");
    let sam = signing.person("subject-2", "sam");
    let (second, second_id) = signing.machine_token_of(sam.id, "backup");

    let ran = on_the_server(&signing, &["revoke", "backup"]);

    assert_fails(&ran, &[&first_id, &second_id, "alex", "sam"]);
    assert_eq!(
        (signing.status_of(&first), signing.status_of(&second)),
        (200, 200)
    );
    let one = on_the_server(&signing, &["revoke", &second_id]);
    assert_eq!(one.code, Some(0_i32), "{}", one.stderr);
    assert_eq!(
        (signing.status_of(&first), signing.status_of(&second)),
        (200, 401)
    );
}

#[test]
fn on_the_server_a_user_is_cut_off() {
    let signing = SignIn::start();
    let (login, _) = signing.login_token("laptop");
    let machine = signing.machine_token("backup");
    let sam = signing.person("subject-2", "sam");
    let (other, _) = signing.machine_token_of(sam.id, "backup");

    let ran = on_the_server(&signing, &["revoke", "--user", "alex"]);

    assert_eq!(ran.code, Some(0_i32), "{}", ran.stderr);
    assert_eq!(
        [
            signing.status_of_session(signing.cookie()),
            signing.status_of(&login),
            signing.status_of(&machine),
            signing.status_of_session(&sam.cookie),
            signing.status_of(&other),
        ],
        [401, 401, 401, 200, 200]
    );
}

#[test]
fn on_the_server_a_shared_name_ends_nothing_and_lists_both() {
    let signing = SignIn::start();
    signing.login_token("laptop");
    signing.machine_token("backup");
    signing.expired_token("old-nas");
    let namesake = signing.person("subject-2", "alex");

    let ran = on_the_server(&signing, &["revoke", "--user", "alex"]);

    let first = format!(
        "\n  {}  http://127.0.0.1:9  live sessions: 1, live tokens: 2",
        signing.user()
    );
    let second = format!(
        "\n  {}  http://127.0.0.1:9  live sessions: 1, live tokens: 0",
        namesake.id
    );
    assert_fails(&ran, &["--user-id <ID>", &first, &second]);
    assert_eq!(
        (
            signing.status_of_session(signing.cookie()),
            signing.status_of_session(&namesake.cookie)
        ),
        (200, 200)
    );
}

#[test]
fn on_the_server_a_user_id_ends_one_of_two_with_a_name() {
    let signing = SignIn::start();
    let machine = signing.machine_token("backup");
    let namesake = signing.person("subject-2", "alex");
    let (other, _) = signing.machine_token_of(namesake.id, "backup");

    let ran = on_the_server(
        &signing,
        &["revoke", "--user-id", &signing.user().to_string()],
    );

    assert_eq!(ran.code, Some(0_i32), "{}", ran.stderr);
    assert_eq!(
        [
            signing.status_of_session(signing.cookie()),
            signing.status_of(&machine),
            signing.status_of_session(&namesake.cookie),
            signing.status_of(&other),
        ],
        [401, 401, 200, 200]
    );
}

#[rstest]
#[case::name(&["--user", "robin"], &["no user is called \"robin\"", "alex (ID 1), sam (ID 2)"])]
#[case::id(&["--user-id", "99"], &["no user has the ID 99"])]
fn on_the_server_an_unknown_user_exits_2(#[case] who: &[&str], #[case] says: &[&str]) {
    let signing = SignIn::start();
    // Neither has a token, so only their browser sessions make them known.
    signing.person("subject-2", "sam");

    let ran = on_the_server(&signing, &[&["revoke"], who].concat());

    assert_eq!(ran.code, Some(2_i32), "{}", ran.stderr);
    for part in says {
        assert!(ran.stderr.contains(part), "{part}: {}", ran.stderr);
    }
}

#[rstest]
#[case::token(&["media-backup"])]
#[case::user(&["--user", "alex"])]
#[case::user_id(&["--user-id", "1"])]
fn a_local_revocation_names_the_file_it_changes(#[case] what: &[&str]) {
    let signing = SignIn::start();
    signing.machine_token("media-backup");

    let ran = on_the_server(&signing, &[&["revoke"], what].concat());

    assert_eq!(ran.code, Some(0_i32), "{}", ran.stderr);
    let file = format!("{}.auth", signing.db_path().display());
    assert!(ran.stderr.contains(&file), "{}", ran.stderr);
}

#[test]
fn without_sign_in_data_nothing_is_created() {
    let ctx = TestContext::new();
    let before = files_under(ctx.home_dir.path());

    let ran = cli_with(
        &ctx,
        &[
            "--db-path",
            ctx.db_path.to_str().unwrap_or_default(),
            "token",
            "list",
        ],
        None,
    );

    assert_eq!(ran.code, Some(0_i32), "{}", ran.stderr);
    assert!(ran.stderr.contains("no sign-in data"), "{}", ran.stderr);
    assert_eq!(files_under(ctx.home_dir.path()), before);
}

#[test]
fn unusable_sign_in_data_is_an_error_that_names_it() {
    let ctx = TestContext::new();
    let auth = ctx.home_dir.path().join("test.db.auth");
    std::fs::write(&auth, "not a database, but long enough to be read as one").expect("write");

    let ran = cli(
        &ctx,
        &[
            "--db-path",
            ctx.db_path.to_str().expect("a UTF-8 path"),
            "token",
            "list",
        ],
    );

    assert_fails(&ran, &[&auth.display().to_string()]);
    assert!(!ran.stderr.contains("no sign-in data"), "{}", ran.stderr);
}
