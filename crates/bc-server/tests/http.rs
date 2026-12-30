//! The router over a real database on an ephemeral port.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
#![expect(
    clippy::tests_outside_test_module,
    reason = "integration test file — tests/ directory is implicitly cfg(test)"
)]
#![expect(clippy::expect_used, reason = "tests panic on setup failure")]

use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::PoisonError;

use axum::http::StatusCode;
use bc_api::BcError;
use pretty_assertions::assert_eq;
use rstest::rstest;
use serde_json::Value;
use serde_json::json;
use tempfile::TempDir;
use tokio::io::AsyncReadExt as _;
use tokio::io::AsyncWriteExt as _;
use tokio::sync::watch;

/// A server bound to an ephemeral port over a database in a tempdir.
struct Running {
    /// `http://127.0.0.1:<port>`.
    base: String,
    /// Sees the restart flag that a restore sets.
    restart: watch::Receiver<bool>,
    /// Holds the database, backups and config; removed on drop.
    dir: TempDir,
}

impl Running {
    /// The ledger's backup pool, the only subdirectory of the backup root.
    fn backups(&self) -> std::path::PathBuf {
        let root = self.dir.path().join("backups");
        let mut dirs = std::fs::read_dir(&root)
            .expect("read root")
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_dir());
        dirs.next().expect("the pool is created at open")
    }
}

/// A hostname the test servers list in `allowed-hosts`.
const ALLOWED_HOST: &str = "ledger.example.ts.net";

/// The invented `[server] token` of a test server that has one.
const TOKEN: &str = "not-a-real-token-123456789";

/// Serves a fresh database, with no bearer token configured.
async fn start() -> Running {
    start_with(None).await
}

/// Opens a fresh database in a tempdir and serves the router over it.
async fn start_with(token: Option<&str>) -> Running {
    let dir = tempfile::tempdir().expect("tempdir");
    // SAFETY: nextest runs each test in its own process, and this runs before
    // the test opens the database or spawns any thread that reads the
    // environment.
    unsafe { std::env::set_var("XDG_CONFIG_HOME", dir.path().join("config")) }
    serve(dir, bc_config::Settings::default(), token).await
}

/// Serves a fresh database with the built plugins and an empty documents root,
/// `docs` in the tempdir.
async fn start_with_plugins() -> Running {
    let dir = tempfile::tempdir().expect("tempdir");
    let plugins =
        std::path::absolute(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/plugins"))
            .expect("a path");
    assert!(
        plugins.join("csv.wasm").is_file(),
        "the csv plugin is not built at {}: run `mise run build-plugins`",
        plugins.display()
    );
    for (name, value) in [
        ("XDG_CONFIG_HOME", dir.path().join("config")),
        ("BORROW_CHECKER_PLUGIN_DIR", plugins),
        ("BC_IMPORT__DOCUMENTS_ROOT", dir.path().join("docs")),
    ] {
        // SAFETY: as in `start_with`.
        unsafe { std::env::set_var(name, value) }
    }
    std::fs::create_dir_all(dir.path().join("docs")).expect("mkdir docs");
    let settings = bc_config::Settings::load().expect("settings");
    serve(dir, settings, None).await
}

/// Opens a fresh database in `dir` and serves the router over it.
async fn serve(dir: TempDir, mut settings: bc_config::Settings, token: Option<&str>) -> Running {
    settings.set_db_path(dir.path().join("ledger.db"));
    settings.set_backup_dir(dir.path().join("backups"));
    std::fs::create_dir_all(dir.path().join("backups")).expect("mkdir backups");
    let app = bc_service::AppState::open(&settings).await.expect("open");
    let (shared, restart) = bc_server::Shared::new(
        app,
        vec![ALLOWED_HOST.to_owned()],
        token.map(|t| bc_config::Token::new(t).expect("a valid token")),
        None,
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move {
        axum::serve(listener, bc_server::router(shared))
            .await
            .expect("serve");
    });
    Running { base, restart, dir }
}

/// POSTs `body` to `/rpc/{cmd}` as JSON and returns the status and body text.
async fn post(base: &str, cmd: &str, body: &str) -> (u16, String) {
    post_with(base, cmd, body, &[("content-type", "application/json")]).await
}

/// POSTs `body` to `/rpc/{cmd}` with exactly `headers` added, and returns the
/// status and body text.
async fn post_with(base: &str, cmd: &str, body: &str, headers: &[(&str, &str)]) -> (u16, String) {
    let mut req = reqwest::Client::new()
        .post(format!("{base}/rpc/{cmd}"))
        .body(body.to_owned());
    for &(name, value) in headers {
        req = req.header(name, value);
    }
    let r = req.send().await.expect("send");
    (r.status().as_u16(), r.text().await.expect("text"))
}

/// Sends `request` verbatim and returns everything the server answers before
/// it closes the connection.
async fn send_raw(base: &str, request: &str) -> String {
    let mut stream = tokio::net::TcpStream::connect(authority(base))
        .await
        .expect("connect");
    stream.write_all(request.as_bytes()).await.expect("send");
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.expect("read");
    answer
}

/// GETs `/` with `host` as the `Host` header and returns the status.
async fn get_with_host(base: &str, host: &str) -> u16 {
    reqwest::Client::new()
        .get(format!("{base}/"))
        .header("host", host)
        .send()
        .await
        .expect("send")
        .status()
        .as_u16()
}

/// The `host:port` the server listens on.
fn authority(base: &str) -> &str {
    base.strip_prefix("http://").expect("http base")
}

/// The body of an `update_backup_settings` call that keeps one backup.
fn retain_one() -> String {
    json!({
        "settings": {
            "dir": null,
            "retain_count": 1,
            "retain_days": null,
            "auto_pre_migration": true,
        }
    })
    .to_string()
}

/// The `value` of a success body.
fn value_of(body: &str) -> Value {
    let reply: bc_api::Reply<Value> = serde_json::from_str(body).expect("a Reply body");
    reply.value
}

/// The backup settings' `retain_count` as the server reports it.
async fn retain_count(base: &str) -> Value {
    let (status, body) = post(base, "get_backup_settings", "{}").await;
    assert_eq!(status, 200, "{body}");
    value_of(&body)
        .get("retain_count")
        .cloned()
        .expect("retain_count")
}

/// Asserts `status` is the app shell's: 200 with a built frontend, 503
/// without one.
fn assert_shell(status: u16) {
    assert!(matches!(status, 200 | 503), "{status}");
}

/// Asserts `body` decodes as a `BcError::Validation`.
fn assert_validation_error(body: &str) {
    let err: BcError = serde_json::from_str(body).expect("a BcError body");
    assert!(matches!(err, BcError::Validation(_)), "{err:?}");
}

/// Asks the server to restore `path`.
async fn restore(base: &str, path: &Path) -> (u16, String) {
    let body = json!({ "path": path.to_string_lossy() }).to_string();
    post(base, "restore_database", &body).await
}

/// Takes a manual backup through the server and returns its path.
async fn take_backup(base: &str) -> std::path::PathBuf {
    let (status, body) = post(base, "backup_database", "{}").await;
    assert_eq!(status, 200, "{body}");
    value_of(&body)
        .get("path")
        .and_then(Value::as_str)
        .expect("path")
        .into()
}

#[tokio::test]
async fn a_command_round_trips() {
    let s = start().await;
    let (status, body) = post(&s.base, "list_tags", "{}").await;
    assert_eq!(status, 200);
    assert_eq!(body, r#"{"value":[],"warnings":[]}"#);
}

#[tokio::test]
async fn an_empty_body_counts_as_no_arguments() {
    let s = start().await;
    let (status, _) = post(&s.base, "list_tags", "").await;
    assert_eq!(status, 200);
}

#[tokio::test]
async fn a_body_that_is_not_json_is_422() {
    let s = start().await;
    let (status, body) = post(&s.base, "list_tags", "{not json").await;
    assert_eq!(status, 422);
    assert!(body.contains("not JSON"), "{body}");
}

#[tokio::test]
async fn delete_of_an_unknown_transaction_is_404() {
    let s = start().await;
    // A well-formed id that no transaction carries.
    let id = "transaction_01h2xcejqtf2nbrexx3vqjhp41";
    let (status, _) = post(
        &s.base,
        "delete_transaction",
        &format!(r#"{{"id":"{id}","forget_provenance":false}}"#),
    )
    .await;
    assert_eq!(status, 404);
}

#[tokio::test]
async fn provenance_of_a_transaction_without_imports_is_empty() {
    let s = start().await;
    // A well-formed id that no import reference names.
    let id = "transaction_01h2xcejqtf2nbrexx3vqjhp41";
    let (status, body) = post(
        &s.base,
        "transaction_provenance",
        &json!({ "id": id }).to_string(),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let provenance: bc_api::TransactionProvenance =
        serde_json::from_value(value_of(&body)).expect("a TransactionProvenance value");
    assert_eq!(provenance, bc_api::TransactionProvenance::new(0, vec![]));
}

#[tokio::test]
async fn an_empty_ledger_lists_no_rejected_sources() {
    let s = start().await;
    let (status, body) = post(&s.base, "list_rejected_sources", "{}").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(value_of(&body), json!([]));
}

#[tokio::test]
async fn releasing_a_malformed_id_is_a_validation_error() {
    let s = start().await;
    let (status, body) = post(
        &s.base,
        "release_rejected_sources",
        &json!({ "targets": ["not-an-id"] }).to_string(),
    )
    .await;
    assert_eq!(status, 422, "{body}");
    assert_validation_error(&body);
}

#[tokio::test]
async fn releasing_an_unknown_transaction_is_404() {
    let s = start().await;
    let (status, body) = post(
        &s.base,
        "release_rejected_sources",
        &json!({ "targets": ["transaction_01h2xcejqtf2nbrexx3vqjhp41"] }).to_string(),
    )
    .await;
    assert_eq!(status, 404, "{body}");
    let err: BcError = serde_json::from_str(&body).expect("a BcError body");
    assert!(matches!(err, BcError::NotFound(_)), "{err:?}");
}

#[tokio::test]
async fn an_unknown_command_is_404_with_a_bc_error() {
    let s = start().await;
    let (status, body) = post(&s.base, "drop_everything", "{}").await;
    assert_eq!(status, 404);
    assert_eq!(
        body,
        r#"{"kind":"not_found","detail":"unknown command: drop_everything"}"#
    );
}

#[tokio::test]
async fn bad_arguments_are_422() {
    let s = start().await;
    let (status, body) = post(&s.base, "reverse_transaction", r#"{"id":7}"#).await;
    assert_eq!(status, 422);
    assert_validation_error(&body);
}

#[tokio::test]
async fn a_restore_outside_the_backup_directory_is_refused() {
    let s = start().await;
    let outside = s.dir.path().join("elsewhere.db");
    std::fs::write(&outside, b"x").expect("write");

    let (status, body) = restore(&s.base, &outside).await;

    assert_eq!(status, 422);
    assert!(body.contains("not in this ledger's backup pool"), "{body}");
    assert!(!*s.restart.borrow(), "a refused restore must not restart");
}

#[tokio::test]
async fn a_restore_with_malformed_arguments_is_422() {
    let s = start().await;
    let (status, body) = post(&s.base, "restore_database", r#"{"path":7}"#).await;
    assert_eq!(status, 422);
    assert!(body.contains("invalid arguments"), "{body}");
}

#[tokio::test]
async fn a_restore_of_the_backup_directory_itself_is_refused() {
    let s = start().await;
    let (status, body) = restore(&s.base, &s.backups()).await;
    assert_eq!(status, 422);
    assert!(body.contains("not a regular file"), "{body}");
}

#[tokio::test]
async fn moving_the_backup_directory_does_not_move_the_restore_root() {
    let s = start().await;
    let backup = take_backup(&s.base).await;
    let moved = s.dir.path().join("moved");
    std::fs::create_dir_all(&moved).expect("mkdir");
    let outside = moved.join("copied.db");
    std::fs::copy(&backup, &outside).expect("copy");
    let settings = json!({
        "settings": {
            "dir": moved.to_string_lossy(),
            "retain_count": null,
            "retain_days": null,
            "auto_pre_migration": false,
        }
    });
    let (moved_status, moved_body) =
        post(&s.base, "update_backup_settings", &settings.to_string()).await;
    assert_eq!(moved_status, 200, "{moved_body}");

    let (status, body) = restore(&s.base, &outside).await;

    assert_eq!(status, 422);
    assert!(body.contains("not in this ledger's backup pool"), "{body}");
    assert!(
        body.contains("a new backup directory applies after the server restarts"),
        "{body}"
    );
}

#[tokio::test]
async fn a_restore_inside_the_backup_directory_flags_a_restart() {
    let s = start().await;
    let backup = take_backup(&s.base).await;

    let (status, body) = restore(&s.base, &backup).await;

    assert_eq!(status, 200, "{body}");
    assert!(*s.restart.borrow(), "a restore must flag a restart");
}

#[tokio::test]
async fn get_on_rpc_is_405() {
    let s = start().await;
    let r = reqwest::get(format!("{}/rpc/list_tags", s.base))
        .await
        .expect("get");
    assert_eq!(r.status().as_u16(), 405);
}

#[tokio::test]
async fn a_deep_link_serves_the_app_shell() {
    let s = start().await;
    let deep = reqwest::get(format!("{}/accounts/abc", s.base))
        .await
        .expect("get");
    // Without a built frontend the shell answers 503 with build instructions;
    // with one it is the index page. Either way it is not a 404.
    assert!(
        matches!(deep.status().as_u16(), 200 | 503),
        "{}",
        deep.status()
    );
}

#[rstest]
#[case::file("missing.js")]
#[case::chunk("_app/immutable/chunks/missing.js")]
#[case::chunk_without_extension("_app/immutable/chunks/missing")]
#[tokio::test]
async fn a_missing_file_is_404(#[case] path: &str) {
    let s = start().await;
    let response = reqwest::get(format!("{}/{path}", s.base))
        .await
        .expect("get");
    assert_eq!(response.status().as_u16(), 404);
}

#[rstest]
#[case::text_plain("text/plain")]
#[case::form("application/x-www-form-urlencoded")]
#[case::multipart("multipart/form-data; boundary=x")]
#[tokio::test]
async fn a_non_json_rpc_is_415_and_does_not_run(#[case] content_type: &str) {
    let s = start().await;
    let before = retain_count(&s.base).await;

    let (status, body) = post_with(
        &s.base,
        "update_backup_settings",
        &retain_one(),
        &[("content-type", content_type)],
    )
    .await;

    assert_eq!(status, 415, "{body}");
    assert_validation_error(&body);
    assert_eq!(retain_count(&s.base).await, before);
}

#[tokio::test]
async fn an_rpc_without_a_content_type_is_415() {
    let s = start().await;
    let (status, _) = post_with(&s.base, "list_tags", "{}", &[]).await;
    assert_eq!(status, 415);
}

#[tokio::test]
async fn a_json_content_type_with_a_charset_is_accepted() {
    let s = start().await;
    let (status, body) = post_with(
        &s.base,
        "list_tags",
        "{}",
        &[("content-type", "Application/JSON; charset=utf-8")],
    )
    .await;
    assert_eq!(status, 200, "{body}");
}

#[rstest]
#[case::other_site("http://evil.example")]
#[case::other_port("http://127.0.0.1:1")]
#[case::opaque("null")]
#[tokio::test]
async fn a_foreign_origin_is_403_and_does_not_run(#[case] origin: &str) {
    let s = start().await;
    let before = retain_count(&s.base).await;

    let (status, body) = post_with(
        &s.base,
        "update_backup_settings",
        &retain_one(),
        &[("content-type", "application/json"), ("origin", origin)],
    )
    .await;

    assert_eq!(status, 403, "{body}");
    assert_validation_error(&body);
    assert_eq!(retain_count(&s.base).await, before);
}

#[tokio::test]
async fn a_cross_site_fetch_is_403() {
    let s = start().await;
    let (status, body) = post_with(
        &s.base,
        "list_tags",
        "{}",
        &[
            ("content-type", "application/json"),
            ("sec-fetch-site", "cross-site"),
        ],
    )
    .await;
    assert_eq!(status, 403, "{body}");
    assert_validation_error(&body);
}

#[tokio::test]
async fn a_same_origin_json_rpc_is_200() {
    let s = start().await;
    let origin = s.base.clone();

    let (status, body) = post_with(
        &s.base,
        "update_backup_settings",
        &retain_one(),
        &[
            ("content-type", "application/json"),
            ("origin", &origin),
            ("sec-fetch-site", "same-origin"),
        ],
    )
    .await;

    assert_eq!(status, 200, "{body}");
    assert_eq!(retain_count(&s.base).await, json!(1_u32));
}

#[tokio::test]
async fn an_origin_matching_the_forwarded_host_is_200() {
    // A reverse proxy that rewrites `Host` names the browser's host in
    // `X-Forwarded-Host`.
    let s = start().await;
    let (status, body) = post_with(
        &s.base,
        "list_tags",
        "{}",
        &[
            ("content-type", "application/json"),
            ("host", "127.0.0.1"),
            ("x-forwarded-host", "127.0.0.1:1421"),
            ("origin", "http://127.0.0.1:1421"),
            ("sec-fetch-site", "same-origin"),
        ],
    )
    .await;
    assert_eq!(status, 200, "{body}");
}

#[tokio::test]
async fn a_rebound_name_behind_a_proxy_is_403() {
    // A rebinding page on the proxy's port: the proxy puts its own backend in
    // `Host`, and the page's name in `X-Forwarded-Host`.
    let s = start().await;
    let (status, body) = post_with(
        &s.base,
        "list_tags",
        "{}",
        &[
            ("content-type", "application/json"),
            ("host", "127.0.0.1:7171"),
            ("x-forwarded-host", "evil.example:1421"),
            ("origin", "http://evil.example:1421"),
            ("sec-fetch-site", "same-origin"),
        ],
    )
    .await;
    assert_eq!(status, 403, "{body}");
    assert_validation_error(&body);
}

#[tokio::test]
async fn an_allowed_name_behind_tailscale_serve_is_200() {
    // Tailscale Serve terminates TLS on 443 and keeps the browser's `Host`,
    // which names no port.
    let s = start().await;
    let origin = format!("https://{ALLOWED_HOST}");
    let (status, body) = post_with(
        &s.base,
        "list_tags",
        "{}",
        &[
            ("content-type", "application/json"),
            ("host", ALLOWED_HOST),
            ("x-forwarded-host", ALLOWED_HOST),
            ("origin", &origin),
            ("sec-fetch-site", "same-origin"),
        ],
    )
    .await;
    assert_eq!(status, 200, "{body}");
}

#[rstest]
#[case::rebound_name("evil.example")]
#[case::rebound_name_with_port("evil.example:7171")]
#[case::ip_prefixed_name("127.0.0.1.evil.example")]
#[tokio::test]
async fn an_unknown_host_is_403(#[case] host: &str) {
    let s = start().await;
    assert_eq!(get_with_host(&s.base, host).await, 403);
    let (status, body) = post_with(
        &s.base,
        "list_tags",
        "{}",
        &[("content-type", "application/json"), ("host", host)],
    )
    .await;
    assert_eq!(status, 403, "{body}");
    assert_validation_error(&body);
}

#[rstest]
#[case::localhost("localhost:7171")]
#[case::v6("[::1]:7171")]
#[case::allowed(ALLOWED_HOST)]
#[case::allowed_with_port_and_case("Ledger.Example.TS.net:7171")]
#[tokio::test]
async fn an_ip_localhost_or_allowed_host_is_served(#[case] host: &str) {
    let s = start().await;
    assert_shell(get_with_host(&s.base, host).await);
}

#[tokio::test]
async fn the_listening_address_is_served() {
    let s = start().await;
    assert_shell(get_with_host(&s.base, authority(&s.base)).await);
    let (status, body) = post_with(
        &s.base,
        "list_tags",
        "{}",
        &[
            ("content-type", "application/json"),
            ("host", authority(&s.base)),
        ],
    )
    .await;
    assert_eq!(status, 200, "{body}");
}

#[rstest]
#[case::not_found(BcError::NotFound("x".to_owned()), StatusCode::NOT_FOUND)]
#[case::validation(BcError::Validation("x".to_owned()), StatusCode::UNPROCESSABLE_ENTITY)]
#[case::conflict(BcError::Conflict("x".to_owned()), StatusCode::CONFLICT)]
#[case::query(BcError::Query(vec![]), StatusCode::UNPROCESSABLE_ENTITY)]
#[case::preflight(BcError::Preflight("x".to_owned()), StatusCode::UNPROCESSABLE_ENTITY)]
#[case::already_archived(BcError::AlreadyArchived("x".to_owned()), StatusCode::CONFLICT)]
#[case::already_closed(BcError::AlreadyClosed("x".to_owned()), StatusCode::CONFLICT)]
#[case::not_archived(BcError::NotArchived("x".to_owned()), StatusCode::CONFLICT)]
#[case::not_closed(BcError::NotClosed("x".to_owned()), StatusCode::CONFLICT)]
#[case::contract_mismatch(BcError::ContractMismatch("x".to_owned()), StatusCode::CONFLICT)]
#[case::internal(BcError::Internal("x".to_owned()), StatusCode::INTERNAL_SERVER_ERROR)]
fn each_error_maps_to_its_status(#[case] err: BcError, #[case] expected: StatusCode) {
    assert_eq!(bc_server::status_for(&err), expected);
}

#[tokio::test]
async fn a_restore_of_another_ledgers_backup_is_refused() {
    let s = start().await;
    let foreign_pool = s
        .dir
        .path()
        .join("backups")
        .join("ledger_01h455vb4pex5vsknk084sn02q");
    std::fs::create_dir_all(&foreign_pool).expect("mkdir");
    let foreign = foreign_pool.join("20260101-000000000.manual.sqlite");
    std::fs::copy(take_backup(&s.base).await, &foreign).expect("copy");

    let (status, body) = restore(&s.base, &foreign).await;

    assert_eq!(status, 422);
    assert!(body.contains("not in this ledger's backup pool"), "{body}");
    assert!(!*s.restart.borrow());
}

#[tokio::test]
async fn delete_backup_removes_a_listed_backup() {
    let s = start().await;
    let path = take_backup(&s.base).await;
    let name = path.file_name().and_then(|n| n.to_str()).expect("name");

    let (status, body) = post(
        &s.base,
        "delete_backup",
        &json!({ "file_name": name }).to_string(),
    )
    .await;

    assert_eq!(status, 200, "{body}");
    assert!(!path.exists());
}

#[tokio::test]
async fn delete_backup_rejects_a_traversal_name() {
    let s = start().await;

    let (status, body) = post(&s.base, "delete_backup", r#"{"file_name":"../ledger.db"}"#).await;

    assert_eq!(status, 422, "{body}");
    assert_validation_error(&body);
    assert!(s.dir.path().join("ledger.db").exists());
}

// MARK: Bearer token

#[rstest]
#[case::absent_none(None, None, "127.0.0.1", 200)]
#[case::absent_same(None, Some("http://127.0.0.1"), "127.0.0.1", 200)]
#[case::absent_cross(None, Some("http://evil.example"), "127.0.0.1", 403)]
#[case::wrong_none(Some("Bearer example-wrong"), None, "127.0.0.1", 401)]
#[case::wrong_same(
    Some("Bearer example-wrong"),
    Some("http://127.0.0.1"),
    "127.0.0.1",
    401
)]
#[case::wrong_cross(
    Some("Bearer example-wrong"),
    Some("http://evil.example"),
    "127.0.0.1",
    401
)]
#[case::prefix(Some("Bearer not-a-real-token"), None, "127.0.0.1", 401)]
#[case::empty(Some("Bearer"), None, "127.0.0.1", 401)]
#[case::right_none(Some("Bearer not-a-real-token-123456789"), None, "127.0.0.1", 200)]
#[case::right_same(
    Some("Bearer not-a-real-token-123456789"),
    Some("http://127.0.0.1"),
    "127.0.0.1",
    200
)]
#[case::right_cross(
    Some("bearer not-a-real-token-123456789"),
    Some("http://evil.example"),
    "127.0.0.1",
    200
)]
#[case::basic_same(Some("Basic eDp5"), Some("http://127.0.0.1"), "127.0.0.1", 200)]
#[case::basic_cross(Some("Basic eDp5"), Some("http://evil.example"), "127.0.0.1", 403)]
#[case::absent_bad_host(None, None, "evil.example", 403)]
#[case::wrong_bad_host(Some("Bearer example-wrong"), None, "evil.example", 403)]
#[case::right_bad_host(Some("Bearer not-a-real-token-123456789"), None, "evil.example", 403)]
#[tokio::test]
async fn a_request_passes_the_host_then_token_then_origin_checks(
    #[case] authorization: Option<&str>,
    #[case] origin: Option<&str>,
    #[case] host: &str,
    #[case] expected: u16,
) {
    let s = start_with(Some(TOKEN)).await;
    let mut headers = vec![
        ("content-type", "application/json"),
        ("host", host),
        (bc_api::CONTRACT_HASH_HEADER, bc_api::contract_hash()),
    ];
    headers.extend(authorization.map(|value| ("authorization", value)));
    headers.extend(origin.map(|value| ("origin", value)));

    let (status, body) = post_with(&s.base, "list_tags", "{}", &headers).await;

    assert_eq!(status, expected, "{body}");
    if expected != 200 {
        assert_validation_error(&body);
    }
}

#[tokio::test]
async fn a_server_without_a_token_refuses_every_token() {
    let s = start().await;
    let (status, body) = post_with(
        &s.base,
        "list_tags",
        "{}",
        &[
            ("content-type", "application/json"),
            ("authorization", "Bearer example-token"),
        ],
    )
    .await;
    assert_eq!(status, 401, "{body}");
}

#[rstest]
#[case::missing(&[("authorization", "Bearer not-a-real-token-123456789")])]
#[case::other(&[
    ("authorization", "Bearer not-a-real-token-123456789"),
    (bc_api::CONTRACT_HASH_HEADER, "0000"),
])]
#[case::other_without_a_token(&[(bc_api::CONTRACT_HASH_HEADER, "0000")])]
#[tokio::test]
async fn a_client_of_another_contract_is_409_before_its_body_is_read(
    #[case] sent: &[(&str, &str)],
) {
    let s = start_with(Some(TOKEN)).await;
    let mut headers = vec![("content-type", "application/json")];
    headers.extend(sent);

    let (status, body) = post_with(&s.base, "list_tags", "{not json", &headers).await;

    assert_eq!(status, 409, "{body}");
    let err: BcError = serde_json::from_str(&body).expect("a BcError body");
    assert!(matches!(err, BcError::ContractMismatch(_)), "{err:?}");
}

/// Collects log output for a test to read.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Log {
    /// Everything logged so far.
    fn text(&self) -> String {
        let bytes = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

impl io::Write for Log {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut bytes = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        bytes.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn a_refused_token_is_logged_without_its_value() {
    let log = Log::default();
    let writer = log.clone();
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .init();
    let s = start_with(Some(TOKEN)).await;

    // A raw socket, because an HTTP client in this process logs its own headers.
    let answer = send_raw(
        &s.base,
        "POST /rpc/list_tags HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\
         Authorization: Bearer example-refused-token\r\n\
         Content-Type: application/json\r\nContent-Length: 2\r\n\r\n{}",
    )
    .await;

    assert!(answer.starts_with("HTTP/1.1 401 "), "{answer}");
    let logged = log.text();
    assert!(logged.contains("refused a request"), "{logged}");
    for secret in [TOKEN, "example-refused-token"] {
        assert!(!answer.contains(secret), "{answer}");
        assert!(!logged.contains(secret), "{logged}");
    }
}

#[rstest]
#[case::valid("[server]\ntoken = \"SECRET\"\n[remote]\ntoken = \"SECRET\"\n", 200)]
#[case::malformed("[server]\ntoken = \"SECRET\n", 500)]
#[tokio::test]
async fn the_backup_settings_reply_does_not_hold_the_configured_token(
    #[case] config: &str,
    #[case] expected: u16,
) {
    let s = start_with(Some(TOKEN)).await;
    let dir = s.dir.path().join("config").join("borrow-checker");
    std::fs::create_dir_all(&dir).expect("mkdir");
    std::fs::write(dir.join("config.toml"), config.replace("SECRET", TOKEN)).expect("write");

    let (status, body) = post(&s.base, "get_backup_settings", "{}").await;

    assert_eq!(status, expected, "{body}");
    assert!(!body.contains(TOKEN), "{body}");
}

// MARK: Body size

/// `{}` padded with spaces to `len` bytes.
fn padded_arguments(len: usize) -> String {
    format!("{{{}}}", " ".repeat(len.saturating_sub(2)))
}

#[rstest]
#[case::at_the_limit(64 * 1024 * 1024, 200)]
#[case::over_the_limit(64 * 1024 * 1024 + 1, 413)]
#[tokio::test]
async fn a_body_holds_at_most_64_mib(#[case] len: usize, #[case] expected: u16) {
    let s = start().await;
    let (status, body) = post(&s.base, "list_tags", &padded_arguments(len)).await;
    assert_eq!(status, expected, "{body}");
    if expected != 200 {
        assert_validation_error(&body);
    }
}

// MARK: Uploads

/// An invented statement.
const JUNE: &str =
    "Date,Description,Amount\n2026-06-01,Supermarket,-42.00\n2026-06-02,Bakery,-7.50\n";

/// PUTs `body` to `/uploads/{path}`, which is already percent-encoded.
async fn put(
    base: &str,
    path: &str,
    body: impl Into<reqwest::Body>,
    headers: &[(&str, &str)],
) -> (u16, String) {
    let mut req = reqwest::Client::new()
        .put(format!("{base}/uploads/{path}"))
        .body(body);
    for &(name, value) in headers {
        req = req.header(name, value);
    }
    let r = req.send().await.expect("send");
    (r.status().as_u16(), r.text().await.expect("text"))
}

/// POSTs `args` to `cmd` and returns the value it replies with.
async fn run(base: &str, cmd: &str, args: Value) -> Value {
    let (status, body) = post(base, cmd, &args.to_string()).await;
    assert_eq!(status, 200, "{cmd}: {body}");
    value_of(&body)
}

/// Creates the profile `everyday \u{e9}t\u{e9}`, which reads `docs/Bank/*` as CSV into
/// `Assets:Bank`.
async fn bank_profile(s: &Running) {
    std::fs::create_dir_all(s.dir.path().join("docs/Bank")).expect("mkdir");
    run(
        &s.base,
        "create_account_path",
        json!({ "path": "Assets:Bank", "tags": [] }),
    )
    .await;
    run(
        &s.base,
        "create_import_profile",
        json!({
            "name": "everyday \u{e9}t\u{e9}",
            "importer": "csv",
            "config": {
                "account": "Assets:Bank",
                "commodity": "AUD",
                "source_dir": "Bank",
                "date_column": "Date",
                "date_format": "%Y-%m-%d",
                "description_column": "Description",
                "amount_columns": { "style": "single", "column": "Amount" },
            },
        }),
    )
    .await;
}

/// The path of `june.csv` in the profile [`bank_profile`] creates.
const JUNE_PATH: &str = "everyday%20%C3%A9t%C3%A9/june.csv";

#[tokio::test]
async fn an_uploaded_statement_imports_once() {
    let s = start_with_plugins().await;
    bank_profile(&s).await;
    // What a killed server leaves behind. The profile reads every file name.
    let leftover = s.dir.path().join("docs/Bank/.bc-upload-1-0");
    std::fs::create_dir_all(&leftover).expect("mkdir");
    std::fs::write(leftover.join("partial"), "not a statement").expect("write");

    let mut rounds = Vec::new();
    for _ in 0_u8..2 {
        let (status, body) = put(&s.base, JUNE_PATH, JUNE, &[]).await;
        assert_eq!(status, 200, "{body}");
        let report = run(
            &s.base,
            "sync_profiles",
            json!({ "profile": "everyday \u{e9}t\u{e9}", "dry_run": false }),
        )
        .await;
        rounds.push((
            value_of(&body),
            report
                .pointer("/profiles/0/outcome/result/new_transactions")
                .cloned(),
        ));
    }

    assert_eq!(
        rounds,
        [
            (
                json!({ "file_name": "june.csv", "already_present": false }),
                Some(json!(2_i32))
            ),
            (
                json!({ "file_name": "june.csv", "already_present": true }),
                Some(json!(0_i32))
            ),
        ]
    );

    for (path, content, expected) in [
        (JUNE_PATH, "other content", 409),
        ("everyday%20%C3%A9t%C3%A9/..%2Fjune.csv", JUNE, 422),
        ("nobody/june.csv", JUNE, 404),
    ] {
        let (status, body) = put(&s.base, path, content, &[]).await;
        assert_eq!(status, expected, "{path}: {body}");
        serde_json::from_str::<BcError>(&body).expect("a BcError body");
    }
}

#[tokio::test]
async fn an_upload_that_stops_part_way_leaves_nothing() {
    let s = start_with_plugins().await;
    bank_profile(&s).await;
    let mut stream = tokio::net::TcpStream::connect(authority(&s.base))
        .await
        .expect("connect");
    let request = format!(
        "PUT /uploads/{JUNE_PATH} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n\r\n",
        JUNE.len()
    );
    stream.write_all(request.as_bytes()).await.expect("head");
    stream.write_all(b"Date,Descr").await.expect("part");
    stream.shutdown().await.expect("disconnect");
    // The server closes its side once it has dealt with the request.
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).await.expect("read");

    let left = std::fs::read_dir(s.dir.path().join("docs/Bank")).expect("read dir");

    assert_eq!(left.count(), 0);
}

/// The client announces 1 GiB and sends just over the limit, so only a server
/// that stops reading there can answer.
#[tokio::test]
async fn an_upload_over_64_mib_is_413_before_the_rest_arrives() {
    let s = start().await;
    let mut stream = tokio::net::TcpStream::connect(authority(&s.base))
        .await
        .expect("connect");
    stream
        .write_all(
            b"PUT /uploads/p/june.csv HTTP/1.1\r\nHost: 127.0.0.1\r\n\
              Content-Length: 1073741824\r\n\r\n",
        )
        .await
        .expect("head");
    stream
        .write_all(&vec![b'x'; 64 * 1024 * 1024 + 1])
        .await
        .expect("body");

    let mut answer = [0_u8; 12];
    stream.read_exact(&mut answer).await.expect("read");

    assert_eq!(&answer, b"HTTP/1.1 413");
}

/// 422 is the answer past the guards: these servers have no documents root.
#[rstest]
#[case::plain(&[], 422)]
#[case::same_origin(&[("origin", "http://127.0.0.1"), ("host", "127.0.0.1")], 422)]
#[case::other_origin(&[("origin", "http://evil.example")], 403)]
#[case::cross_site(&[("sec-fetch-site", "cross-site")], 403)]
#[case::rebound_host(&[("host", "evil.example")], 403)]
#[case::wrong_token(&[("authorization", "Bearer example-wrong")], 401)]
#[case::no_contract(&[("authorization", "Bearer not-a-real-token-123456789")], 409)]
#[case::other_contract(&[(bc_api::CONTRACT_HASH_HEADER, "0000")], 409)]
#[case::origin_beats_contract(
    &[
        (bc_api::CONTRACT_HASH_HEADER, "0000"),
        ("origin", "http://evil.example"),
    ],
    403
)]
#[case::token_beats_origin(
    &[
        ("authorization", "Bearer not-a-real-token-123456789"),
        (bc_api::CONTRACT_HASH_HEADER, bc_api::contract_hash()),
        ("origin", "http://evil.example"),
    ],
    422
)]
#[tokio::test]
async fn an_upload_passes_the_same_guards_as_a_command(
    #[case] headers: &[(&str, &str)],
    #[case] expected: u16,
) {
    let s = start_with(Some(TOKEN)).await;
    let (status, body) = put(&s.base, "p/june.csv", JUNE, headers).await;
    assert_eq!(status, expected, "{body}");
    serde_json::from_str::<BcError>(&body).expect("a BcError body");
}

#[tokio::test]
async fn an_upload_path_that_is_not_utf_8_is_a_bc_error() {
    let s = start().await;
    let (status, body) = put(&s.base, "p/%FF.csv", JUNE, &[]).await;
    assert_eq!(status, 400, "{body}");
    assert_validation_error(&body);
}

#[tokio::test]
async fn an_upload_to_a_path_with_no_route_is_405() {
    let s = start().await;
    let (status, _) = put(&s.base, "p/june/july", JUNE, &[]).await;
    assert_eq!(status, 405);
}
