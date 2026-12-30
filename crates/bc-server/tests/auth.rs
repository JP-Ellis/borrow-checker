//! Sign-in through an OIDC provider, over HTTP.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
#![expect(
    clippy::tests_outside_test_module,
    reason = "integration test file — tests/ directory is implicitly cfg(test)"
)]
#![expect(clippy::expect_used, reason = "tests panic on setup failure")]

use core::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use axum::http::header;
use bc_api::BcError;
use bc_api::CreatedToken;
use bc_api::DeviceCode;
use bc_api::DeviceRequest;
use bc_api::TokenInfo;
use bc_api::TokenKind;
use bc_config::ServerAuth;
use bc_server::auth::Auth;
use bc_server::auth::AuthStore;
use jiff::SignedDuration;
use jiff::Timestamp;
use pretty_assertions::assert_eq;
use reqwest::Method;
use reqwest::Response;
use rstest::rstest;
use serde_json::Value;
use serde_json::json;
use sqlx::Connection as _;
use sqlx::SqliteConnection;
use sqlx::sqlite::SqliteConnectOptions;
use tempfile::TempDir;
use tokio::io::AsyncReadExt as _;
use tokio::io::AsyncWriteExt as _;
use tokio::net::TcpListener;
use tokio::net::TcpStream;
use tokio::task::JoinHandle;
use tracing_subscriber::filter::LevelFilter;
use url::Url;

use crate::oidc::CLIENT_ID;
use crate::oidc::CLIENT_SECRET;
use crate::oidc::Claims;
use crate::oidc::FakeProvider;

#[path = "support/oidc.rs"]
mod oidc;

/// A hostname the test servers list in `allowed-hosts`.
const ALLOWED_HOST: &str = "ledger.example.ts.net";

/// The issuer of a server whose test never signs in through it.
const NO_ISSUER: &str = "http://127.0.0.1:9";

/// A server bound to an ephemeral port over a database in a tempdir.
struct Running {
    /// `http://127.0.0.1:<port>`.
    base: String,
    /// Holds the database, auth file and client secret; removed on drop.
    dir: TempDir,
    /// The `[server.auth]` settings, when the server signs people in.
    config: Option<ServerAuth>,
    /// The server.
    serving: JoinHandle<()>,
}

impl Running {
    /// Stops the server and serves the same files again, with the settings it
    /// started with. It listens on another port.
    async fn restart(self) -> Self {
        self.serving.abort();
        self.serving.await.expect_err("the server was stopped");
        let (listener, base) = bind().await;
        open(self.dir, listener, base, self.config).await
    }

    /// Opens the server's store of users, sessions and tokens.
    async fn store(&self) -> AuthStore {
        AuthStore::open(&AuthStore::path_for(&self.dir.path().join("ledger.db")))
            .await
            .expect("open the store")
    }
}

/// Drops the tables of the server's store, so that every lookup fails.
async fn break_store(server: &Running) {
    let path = AuthStore::path_for(&server.dir.path().join("ledger.db"));
    let options = SqliteConnectOptions::new().filename(path);
    let mut store = SqliteConnection::connect_with(&options)
        .await
        .expect("connect");
    sqlx::raw_sql("DROP TABLE sessions; DROP TABLE tokens")
        .execute(&mut store)
        .await
        .expect("drop");
}

/// Where a browser is sent to sign in.
struct Begun {
    /// The provider's page.
    authorize: Url,
    /// The login cookie, as the browser sends it back.
    cookie: String,
}

/// Serves a fresh database at its own address, with sign-in through `issuer`.
async fn start(issuer: &str) -> Running {
    serve(Some(issuer), None).await
}

/// Serves a fresh database, with sign-in when there is an `issuer`.
///
/// `public_url` is the server's own address when `None`.
async fn serve(issuer: Option<&str>, public_url: Option<&str>) -> Running {
    serve_in(tempfile::tempdir().expect("tempdir"), issuer, public_url).await
}

/// Serves the ledger in `dir`, as [`serve`] does. It sets environment
/// variables, so a test calls it once.
async fn serve_in(dir: TempDir, issuer: Option<&str>, public_url: Option<&str>) -> Running {
    // SAFETY: nextest runs each test in its own process, and this runs before
    // the test opens the database or spawns any thread that reads the
    // environment.
    unsafe { std::env::set_var("XDG_CONFIG_HOME", dir.path().join("config")) }
    let (listener, base) = bind().await;

    // Read before the database opens, because it sets environment variables.
    let config = issuer.map(|url| {
        let secret_file = dir.path().join("client-secret");
        std::fs::write(&secret_file, format!("{CLIENT_SECRET}\n")).expect("write the secret");
        auth_settings(url, &secret_file, public_url.unwrap_or(&base))
    });
    open(dir, listener, base, config).await
}

/// A listener on a free loopback port, and its address.
async fn bind() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    (listener, base)
}

/// Opens the ledger in `dir` and serves it on `listener`.
async fn open(
    dir: TempDir,
    listener: TcpListener,
    base: String,
    config: Option<ServerAuth>,
) -> Running {
    let db_path = dir.path().join("ledger.db");
    let mut settings = bc_config::Settings::load().expect("settings");
    settings.set_db_path(db_path.clone());
    settings.set_backup_dir(dir.path().join("backups"));
    let app = bc_service::AppState::open(&settings).await.expect("open");
    let auth = match &config {
        Some(found) => Some(Auth::open(found, &db_path).await.expect("open sign-in")),
        None => None,
    };

    let (shared, _restart) = bc_server::Shared::new(app, vec![ALLOWED_HOST.to_owned()], None, auth);
    let serving = tokio::spawn(async move {
        let router = bc_server::router(shared);
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .expect("serve");
    });
    Running {
        base,
        dir,
        config,
        serving,
    }
}

/// The `[server.auth]` settings of a test server, read from the environment as
/// the server reads them.
///
/// The caller points `XDG_CONFIG_HOME` at its own directory first, so that no
/// config file of the developer is read.
fn auth_settings(issuer: &str, secret_file: &Path, public_url: &str) -> ServerAuth {
    let secret_path = secret_file.to_str().expect("a UTF-8 path");
    for (key, value) in [
        ("ISSUER", issuer),
        ("CLIENT_ID", CLIENT_ID),
        ("CLIENT_SECRET_FILE", secret_path),
        ("PUBLIC_URL", public_url),
        ("GROUP", "finance"),
    ] {
        // SAFETY: as for `XDG_CONFIG_HOME` in `serve_in`.
        unsafe { std::env::set_var(format!("BC_SERVER__AUTH__{key}"), value) }
    }
    bc_config::Settings::load()
        .expect("settings")
        .server()
        .auth()
        .expect("server.auth")
        .clone()
}

/// GETs `url` as a browser holding `cookie`, without following a redirect.
async fn get(url: &str, cookie: Option<&str>) -> Response {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("client");
    let mut request = client.get(url);
    if let Some(value) = cookie {
        request = request.header(header::COOKIE, value);
    }
    request.send().await.expect("send")
}

/// The `Location` of a 302.
fn location(response: &Response) -> &str {
    assert_eq!(response.status(), 302);
    response
        .headers()
        .get(header::LOCATION)
        .expect("a Location")
        .to_str()
        .expect("text")
}

/// The `Set-Cookie` that gives the cookie `name` a value.
fn set_cookie<'a>(response: &'a Response, name: &str) -> Option<&'a str> {
    response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|value| value.to_str().expect("text"))
        .find(|value| {
            value
                .strip_prefix(name)
                .and_then(|rest| rest.strip_prefix('='))
                .is_some_and(|rest| !rest.starts_with(';'))
        })
}

/// The `name=value` of the cookie `name` that `response` sets.
fn cookie(response: &Response, name: &str) -> String {
    set_cookie(response, name)
        .and_then(|value| value.split(';').next())
        .expect("the cookie is set")
        .to_owned()
}

/// Opens `path`, a sign-in page of `server`.
async fn begin(server: &Running, path: &str) -> Begun {
    let response = get(&format!("{}{path}", server.base), None).await;
    Begun {
        authorize: Url::parse(location(&response)).expect("a URL"),
        cookie: cookie(&response, "bc_login"),
    }
}

/// Signs in at the provider and returns the callback it sends the browser to.
async fn approve(begun: &Begun) -> String {
    location(&get(begun.authorize.as_str(), None).await).to_owned()
}

/// Signs in, and returns the `Cookie` header of the session.
async fn sign_in(server: &Running) -> String {
    let begun = begin(server, "/auth/login").await;
    let callback = approve(&begun).await;
    let response = get(&callback, Some(&begun.cookie)).await;
    assert_eq!(location(&response), "/");
    cookie(&response, "bc_session")
}

#[tokio::test]
async fn signing_in_sets_a_session_and_returns_to_the_page() {
    let provider = FakeProvider::start().await;
    let server = start(&provider.issuer()).await;

    let begun = begin(&server, "/auth/login?return=/budget%3Fperiod%3Dq1").await;
    let callback = approve(&begun).await;
    let response = get(&callback, Some(&begun.cookie)).await;

    assert_eq!(location(&response), "/budget?period=q1");
    let session = set_cookie(&response, "bc_session").expect("a session cookie");
    let attributes: Vec<_> = session.split("; ").skip(1).collect();
    assert_eq!(
        attributes,
        ["Path=/", "HttpOnly", "SameSite=Lax", "Max-Age=604800"]
    );
}

#[rstest]
#[case::zero_width_and_direction("\u{202e} ro\u{200b}bin\u{2069}", "robin")]
#[case::nothing_left("\u{200b}\u{202e} ", "subject-1")]
#[case::grapheme_joiner("ro\u{34f}bin", "robin")]
#[case::hangul_fillers("\u{115f}ro\u{1160}b\u{3164}in\u{ffa0}", "robin")]
#[case::deprecated_format_characters("ro\u{206a}b\u{206f}in", "robin")]
#[case::line_and_paragraph_separators("ro\u{2028}b\u{2029}in", "robin")]
#[case::variation_selectors("r\u{fe00}o\u{fe0f}b\u{e0100}i\u{e01ef}n", "robin")]
#[case::longer_than_a_computer_name(
    "robin-robin-robin-robin-robin-robin-robin-robin-robin-robin-robin-1",
    "robin-robin-robin-robin-robin-robin-robin-robin-robin-robin-robin-1"
)]
#[tokio::test]
async fn a_user_name_is_stored_as_it_reads(#[case] sent: &'static str, #[case] shown: &str) {
    let provider = FakeProvider::start().await;
    provider.set_claims(Claims {
        username: sent,
        ..Claims::default()
    });
    let server = start(&provider.issuer()).await;

    let session = sign_in(&server).await;

    let me = get(&format!("{}/auth/me", server.base), Some(&session)).await;
    let body: Value = serde_json::from_str(&me.text().await.expect("text")).expect("JSON");
    assert_eq!(body.get("user"), Some(&Value::from(shown)));
}

#[tokio::test]
async fn an_https_public_url_gets_a_host_prefixed_secure_cookie() {
    let provider = FakeProvider::start().await;
    let server = serve(
        Some(&provider.issuer()),
        Some(&format!("https://{ALLOWED_HOST}")),
    )
    .await;

    let begun = send(&server, "GET /auth/login", &[("host", ALLOWED_HOST)]).await;
    let authorize = location(&begun);
    let callback = Url::parse(location(&get(authorize, None).await)).expect("a URL");
    let query = callback.query().expect("a query");
    let signed_in = get(
        &format!("{}/auth/callback?{query}", server.base),
        Some(&cookie(&begun, "__Host-bc_login")),
    )
    .await;

    assert_eq!(callback.host_str(), Some(ALLOWED_HOST));
    for (response, name, max_age) in [
        (&begun, "__Host-bc_login", "Max-Age=600"),
        (&signed_in, "__Host-bc_session", "Max-Age=604800"),
    ] {
        let value = set_cookie(response, name).expect("the cookie is set");
        let attributes: Vec<_> = value.split("; ").skip(1).collect();
        assert_eq!(
            attributes,
            ["Path=/", "HttpOnly", "SameSite=Lax", max_age, "Secure"]
        );
    }
}

#[tokio::test]
async fn signing_in_again_ends_the_browsers_last_session() {
    let provider = FakeProvider::start().await;
    let server = start(&provider.issuer()).await;
    let first = sign_in(&server).await;
    let elsewhere = sign_in(&server).await;

    let begun = begin(&server, "/auth/login").await;
    let callback = approve(&begun).await;
    let cookies = format!("{first}; {}", begun.cookie);
    let second = cookie(&get(&callback, Some(&cookies)).await, "bc_session");

    let store = server.store().await;
    for (session, live) in [(first, false), (elsewhere, true), (second, true)] {
        let secret = session.strip_prefix("bc_session=").expect("a session");
        let caller = store
            .session(secret, Timestamp::now())
            .await
            .expect("read the session");
        assert_eq!(caller.is_some(), live);
    }
}

/// How a sign-in goes wrong.
enum Fault {
    /// The ID token says this.
    Claims(Claims),
    /// The callback names a sign-in that nobody began.
    UnknownState,
    /// The browser that comes back is not the one that began.
    NoLoginCookie,
    /// The person cancels at the provider.
    Denied,
    /// The provider stops before the code is exchanged.
    ProviderStopped,
    /// The session cannot be stored.
    BrokenStore,
}

/// Claims with these `groups`.
fn groups(groups: Option<Vec<&'static str>>) -> Fault {
    Fault::Claims(Claims {
        groups,
        ..Claims::default()
    })
}

#[rstest]
#[case::other_group(groups(Some(vec!["media"])), 403, "finance")]
#[case::no_groups_claim(groups(None), 403, "finance")]
#[case::group_path(groups(Some(vec!["/finance"])), 403, "finance")]
#[case::wrong_nonce(
    Fault::Claims(Claims { nonce: Some("another-nonce"), ..Claims::default() }),
    502,
    "Sign in again"
)]
#[case::wrong_audience(
    Fault::Claims(Claims { audience: "another-app", ..Claims::default() }),
    502,
    "Sign in again"
)]
#[case::unknown_state(Fault::UnknownState, 400, "Sign in again")]
#[case::no_login_cookie(Fault::NoLoginCookie, 400, "Sign in again")]
#[case::denied(Fault::Denied, 403, "Sign in again")]
#[case::provider_stopped(Fault::ProviderStopped, 503, "cannot reach")]
#[case::broken_store(Fault::BrokenStore, 500, "Sign in again")]
#[tokio::test]
async fn sign_in_is_refused(#[case] fault: Fault, #[case] status: u16, #[case] text: &str) {
    let provider = FakeProvider::start().await;
    let server = start(&provider.issuer()).await;
    let begun = begin(&server, "/auth/login").await;
    let mut callback = approve(&begun).await;
    let mut login_cookie = Some(begun.cookie.clone());
    match fault {
        Fault::Claims(claims) => provider.set_claims(claims),
        Fault::UnknownState => {
            callback = format!("{}/auth/callback?code=code-0&state=unknown", server.base);
            login_cookie = Some("bc_login=unknown".to_owned());
        }
        Fault::NoLoginCookie => login_cookie = None,
        Fault::Denied => callback = callback.replace("code=code-0", "error=access_denied"),
        Fault::ProviderStopped => {
            provider.stop().await;
        }
        Fault::BrokenStore => {
            break_store(&server).await;
        }
    }

    let response = get(&callback, login_cookie.as_deref()).await;

    assert_eq!(response.status(), status);
    assert_eq!(set_cookie(&response, "bc_session"), None);
    let page = response.text().await.expect("text");
    assert!(page.contains(text), "{page}");
}

#[tokio::test]
async fn a_reloaded_callback_offers_to_sign_in_again() {
    let provider = FakeProvider::start().await;
    let server = start(&provider.issuer()).await;
    let begun = begin(&server, "/auth/login").await;
    let callback = approve(&begun).await;

    let first = get(&callback, Some(&begun.cookie)).await;
    let second = get(&callback, Some(&begun.cookie)).await;

    assert_eq!(first.status(), 302);
    assert_eq!(second.status(), 400);
    let page = second.text().await.expect("text");
    assert!(page.contains("Sign in again"), "{page}");
}

#[tokio::test]
async fn the_server_starts_while_the_provider_is_down() {
    let stopped = FakeProvider::start().await;
    let issuer = stopped.issuer();
    let addr = stopped.stop().await;
    let server = start(&issuer).await;

    let down = get(&format!("{}/auth/login", server.base), None).await;
    let _provider = FakeProvider::start_on(addr).await;
    let session = sign_in(&server).await;

    assert_eq!(down.status(), 503);
    assert!(session.starts_with("bc_session=bcs_"), "{session}");
}

#[tokio::test]
async fn a_new_signing_key_is_fetched() {
    let provider = FakeProvider::start().await;
    let server = start(&provider.issuer()).await;
    sign_in(&server).await;

    provider.rotate_key();

    sign_in(&server).await;
}

#[rstest]
#[case::with_sign_in(Some(NO_ISSUER))]
#[case::without_sign_in(None)]
#[tokio::test]
async fn healthz_answers_without_sign_in(#[case] issuer: Option<&str>) {
    let server = serve(issuer, None).await;

    let response = get(&format!("{}/healthz", server.base), None).await;

    assert_eq!(response.status(), 200);
    assert_eq!(response.text().await.expect("text"), "ok");
}

#[tokio::test]
async fn healthz_is_refused_under_an_unknown_host() {
    let server = serve(None, None).await;

    let response = reqwest::Client::new()
        .get(format!("{}/healthz", server.base))
        .header(header::HOST, "evil.example")
        .send()
        .await
        .expect("send");

    assert_eq!(response.status(), 403);
}

#[tokio::test]
async fn the_signed_out_page_needs_no_session() {
    let server = start(NO_ISSUER).await;

    let response = get(&format!("{}/auth/signed-out", server.base), None).await;

    assert_eq!(response.status(), 200);
}

#[rstest]
#[case::login("GET /auth/login")]
#[case::callback("GET /auth/callback")]
#[case::signed_out("GET /auth/signed-out")]
#[tokio::test]
async fn sign_in_routes_are_404_without_sign_in(#[case] request: &str) {
    let server = serve(None, None).await;

    assert_eq!(send(&server, request, &[]).await.status(), 404);
}

#[tokio::test]
async fn the_public_url_host_is_answered() {
    let server = serve(Some(NO_ISSUER), Some("https://finance.example.com")).await;

    let mut statuses = vec![];
    for host in [
        "finance.example.com",
        "Finance.Example.com:443",
        "evil.example",
    ] {
        let response = send(&server, "GET /healthz", &[("host", host)]).await;
        statuses.push(response.status().as_u16());
    }

    assert_eq!(statuses, [200, 200, 403]);
}

#[rstest]
#[case::other_host(
    "/auth/login?return=/budget%3Fperiod%3Dq1",
    None,
    Some("%2Fbudget%3Fperiod%3Dq1")
)]
#[case::other_port("/auth/login", Some("finance.example.com:8443"), Some("%2F"))]
#[case::public_host("/auth/login", Some("finance.example.com"), None)]
#[case::public_host_with_default_port("/auth/login", Some("Finance.Example.com:443"), None)]
#[case::already_redirected("/auth/login?redirected=1&return=%2F", None, None)]
#[case::hostile_return("/auth/login?return=https://evil.example/x", None, Some("%2F"))]
#[case::protocol_relative_return("/auth/login?return=//evil.example/x", None, Some("%2F"))]
#[tokio::test]
async fn sign_in_begins_at_the_public_url(
    #[case] path: &str,
    #[case] host: Option<&str>,
    #[case] sent_on_with: Option<&str>,
) {
    let provider = FakeProvider::start().await;
    let server = serve(
        Some(&provider.issuer()),
        Some("https://finance.example.com"),
    )
    .await;
    let headers: Vec<_> = host.map(|name| ("host", name)).into_iter().collect();

    let response = send(&server, &format!("GET {path}"), &headers).await;

    let target = location(&response);
    let begun = set_cookie(&response, "__Host-bc_login").is_some();
    if let Some(return_to) = sent_on_with {
        let expected =
            format!("https://finance.example.com/auth/login?redirected=1&return={return_to}");
        assert_eq!((target, begun), (expected.as_str(), false));
    } else {
        assert!(target.starts_with(&provider.issuer()), "{target}");
        assert!(begun);
    }
}

#[rstest]
#[case::index(None, "/")]
#[case::client_route(None, "/accounts")]
#[case::auth_page(Some(NO_ISSUER), "/auth/signed-out")]
#[tokio::test]
async fn no_page_may_be_framed(#[case] issuer: Option<&str>, #[case] path: &str) {
    let server = serve(issuer, None).await;

    let response = get(&format!("{}{path}", server.base), None).await;

    let policy = response.headers().get(header::CONTENT_SECURITY_POLICY);
    assert_eq!(
        policy.and_then(|value| value.to_str().ok()),
        Some("frame-ancestors 'none'")
    );
}

// MARK: Enforcement

/// Sends `request`, a method and a path, with `headers`. A `POST` or `PUT` to
/// a data route has the body `{}` and is marked as JSON.
async fn send(server: &Running, request: &str, headers: &[(&str, &str)]) -> Response {
    let (method, path) = request.split_once(' ').expect("a method and a path");
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("client");
    let mut builder = client.request(
        method.parse::<Method>().expect("a method"),
        format!("{}{path}", server.base),
    );
    if path.starts_with("/rpc/") || path.starts_with("/uploads/") {
        builder = builder
            .header(header::CONTENT_TYPE, "application/json")
            .body("{}");
    }
    for &(name, value) in headers {
        builder = builder.header(name, value);
    }
    builder.send().await.expect("send")
}

/// The body of `response`, read as JSON.
async fn json_body<T>(response: Response) -> T
where
    T: serde::de::DeserializeOwned,
{
    let text = response.text().await.expect("text");
    serde_json::from_str(&text).expect("a JSON body")
}

/// The credentials of an invented user, as header values.
struct Credentials {
    /// The `Cookie` of a session.
    session: String,
    /// The `Authorization` of a login token.
    login: String,
    /// The `Authorization` of a machine token.
    machine: String,
    /// The machine token's ID.
    machine_id: String,
}

/// Stores a session and tokens for the user `alex`.
async fn credentials(server: &Running) -> Credentials {
    credentials_of(server, "alex").await
}

/// Stores a session and tokens for the user `name`.
async fn credentials_of(server: &Running, name: &str) -> Credentials {
    let store = server.store().await;
    let now = Timestamp::now();
    let user = store
        .upsert_user("https://login.example.com", name, name)
        .await
        .expect("store the user");
    let session = store
        .create_session(user.id, now)
        .await
        .expect("store the session");
    let (login, _) = store
        .create_login(user.id, "laptop", now)
        .await
        .expect("store the login token");
    let expiry = now
        .checked_add(SignedDuration::from_hours(1))
        .expect("a time");
    let (machine, record) = store
        .create_machine(user.id, "backup", expiry, now)
        .await
        .expect("store the machine token");
    Credentials {
        session: format!("bc_session={}", session.expose()),
        login: format!("Bearer {}", login.expose()),
        machine: format!("Bearer {}", machine.expose()),
        machine_id: record.id,
    }
}

/// The store's ID of the user called `name`.
async fn id_of(store: &AuthStore, name: &str) -> i64 {
    let users = store.users(Timestamp::now()).await.expect("list the users");
    let found = users.iter().find(|account| account.user.name == name);
    found.expect("a user").user.id
}

/// `headers` with `SESSION`, `LOGIN` and `MACHINE` replaced by the credentials,
/// and `HASH` by the contract hash.
fn filled<'a>(
    headers: &[(&'a str, &'a str)],
    credentials: &'a Credentials,
) -> Vec<(&'a str, &'a str)> {
    headers
        .iter()
        .map(|&(name, value)| {
            let filled = match value {
                "SESSION" => &credentials.session,
                "LOGIN" => &credentials.login,
                "MACHINE" => &credentials.machine,
                "HASH" => bc_api::contract_hash(),
                other => other,
            };
            (name, filled)
        })
        .collect()
}

/// The header without which a token's request is 409.
const HASH: (&str, &str) = (bc_api::CONTRACT_HASH_HEADER, "HASH");

/// The statuses of the app shell: 503 when the web app is not built.
const SHELL: &[u16] = &[200, 503];

#[rstest]
#[case::rpc("POST /rpc/list_tags", &[], &[401])]
#[case::upload("PUT /uploads/a/b.csv", &[], &[401])]
#[case::rpc_session("POST /rpc/list_tags", &[("cookie", "SESSION")], &[200])]
#[case::rpc_machine("POST /rpc/list_tags", &[("authorization", "MACHINE"), HASH], &[200])]
#[case::rpc_login("POST /rpc/list_tags", &[("authorization", "LOGIN"), HASH], &[200])]
#[case::rpc_machine_without_hash("POST /rpc/list_tags", &[("authorization", "MACHINE")], &[409])]
#[case::rpc_session_and_wrong_token(
    "POST /rpc/list_tags",
    &[("cookie", "SESSION"), ("authorization", "Bearer bcm_wrong"), HASH],
    &[401]
)]
#[case::rpc_two_tokens(
    "POST /rpc/list_tags",
    &[("authorization", "LOGIN"), ("authorization", "MACHINE"), HASH],
    &[200]
)]
#[case::rpc_right_and_wrong_token(
    "POST /rpc/list_tags",
    &[("authorization", "MACHINE"), ("authorization", "Bearer bcm_wrong"), HASH],
    &[401]
)]
#[case::rpc_foreign_origin(
    "POST /rpc/list_tags",
    &[("cookie", "SESSION"), ("origin", "https://evil.example")],
    &[403]
)]
#[case::rpc_session_of_another_contract(
    "POST /rpc/list_tags",
    &[("cookie", "SESSION"), (bc_api::CONTRACT_HASH_HEADER, "0000")],
    &[409]
)]
#[case::page("GET /budget?x=1", &[], &[302])]
#[case::index("GET /index.html", &[], &[302])]
#[case::page_session("GET /", &[("cookie", "SESSION")], SHELL)]
#[case::missing_file("GET /_app/missing.js", &[], &[404])]
#[tokio::test]
async fn requests_need_a_caller(
    #[case] request: &str,
    #[case] headers: &[(&str, &str)],
    #[case] expected: &[u16],
) {
    let server = start(NO_ISSUER).await;
    let credentials = credentials(&server).await;

    let response = send(&server, request, &filled(headers, &credentials)).await;

    let status = response.status().as_u16();
    let body = response.text().await.expect("text");
    assert!(expected.contains(&status), "{status}: {body}");
    if matches!(status, 401 | 403 | 409) {
        serde_json::from_str::<BcError>(&body).expect("a BcError body");
    }
}

/// The status, content type and body of an answer.
#[derive(PartialEq)]
struct Answer {
    /// The status code.
    status: u16,
    /// The `Content-Type`, empty when there is none.
    content_type: String,
    /// The body.
    body: Vec<u8>,
}

/// Answers `GET path`, with `path` sent exactly as written.
async fn raw_get(server: &Running, path: &str) -> Answer {
    let authority = server.base.strip_prefix("http://").expect("an address");
    let mut stream = TcpStream::connect(authority).await.expect("connect");
    let request = format!("GET {path} HTTP/1.1\r\nhost: {authority}\r\nconnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.expect("send");
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).await.expect("read");
    let end = answer
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .expect("the end of the head");
    let (head, body) = answer.split_at(end);
    let text = core::str::from_utf8(head).expect("a UTF-8 head");
    let status = text
        .split(' ')
        .nth(1)
        .and_then(|code| code.parse().ok())
        .expect("a status");
    let content_type = text
        .lines()
        .find_map(|line| line.strip_prefix("content-type: "))
        .unwrap_or_default()
        .to_owned();
    Answer {
        status,
        content_type,
        body: body.get(4..).expect("after the head").to_vec(),
    }
}

/// How a path that only resembles a file's name is answered.
enum Unlisted {
    /// As a missing file.
    Missing,
    /// As a page of the web app, which is what `/` gets.
    Page,
}

#[rstest]
#[case::parent("/_app/../index.html", Unlisted::Missing)]
#[case::dot("/./index.html", Unlisted::Missing)]
#[case::dot_backslash("/.\\index.html", Unlisted::Missing)]
#[case::backslashes("/\\proc\\self\\exe", Unlisted::Page)]
#[case::encoded_backslashes("/%5Cproc%5Cself%5Cexe", Unlisted::Page)]
#[case::two_slashes("//proc/self/exe", Unlisted::Page)]
#[tokio::test]
async fn only_a_bundled_name_reads_a_file(
    #[case] path: &str,
    #[case] expected: Unlisted,
    #[values(Some(NO_ISSUER), None)] issuer: Option<&str>,
) {
    let server = serve(issuer, None).await;

    let answer = raw_get(&server, path).await;

    // The bodies are not printed, because a wrong one may be very large.
    let got = format!("{} {:?}", answer.status, answer.content_type);
    match expected {
        Unlisted::Missing => {
            assert!(answer.status == 404 && answer.body.is_empty(), "{got}");
        }
        Unlisted::Page => {
            let page = raw_get(&server, "/").await;
            assert!(answer == page, "{got}");
        }
    }
}

/// Records everything logged from now on, from every thread, in the file at
/// `path` as one JSON object a line.
fn capture_log(path: &Path) {
    let file = std::fs::File::create(path).expect("create the log");
    tracing_subscriber::fmt()
        .json()
        .with_max_level(LevelFilter::TRACE)
        .with_writer(Arc::new(file))
        .init();
}

/// The lines of the log at `path` that `bc_server` wrote.
fn server_lines(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .expect("read the log")
        .lines()
        .filter(|line| {
            let event: Value = serde_json::from_str(line).expect("a JSON line");
            event
                .get("target")
                .and_then(Value::as_str)
                .is_some_and(|target| target.starts_with("bc_server"))
        })
        .map(str::to_owned)
        .collect()
}

#[tokio::test]
async fn a_refused_sign_in_logs_no_secret() {
    let logs = tempfile::tempdir().expect("tempdir");
    let log = logs.path().join("server.log");
    capture_log(&log);
    let provider = FakeProvider::start().await;
    provider.refuse_codes();
    let server = start(&provider.issuer()).await;
    let begun = begin(&server, "/auth/login").await;
    let callback = Url::parse(&approve(&begun).await).expect("a URL");
    let parameter = |wanted: &str| {
        callback
            .query_pairs()
            .find_map(|(name, value)| (name == wanted).then(|| value.into_owned()))
            .expect("in the callback")
    };

    let response = get(callback.as_str(), Some(&begun.cookie)).await;

    assert_eq!(response.status(), 502);
    let lines = server_lines(&log);
    assert!(
        lines
            .iter()
            .any(|line| line.contains("WARN") && line.contains("refused a sign-in")),
        "{lines:?}"
    );
    for secret in [
        parameter("code"),
        parameter("state"),
        CLIENT_SECRET.to_owned(),
    ] {
        for line in &lines {
            assert!(!line.contains(&secret), "{line}");
        }
    }
}

#[tokio::test]
async fn a_page_leads_to_sign_in_and_back() {
    let server = start(NO_ISSUER).await;

    let response = send(&server, "GET /budget?x=1", &[]).await;

    assert_eq!(location(&response), "/auth/login?return=%2Fbudget%3Fx%3D1");
}

#[tokio::test]
async fn a_refused_request_says_how_to_sign_in() {
    let server = start(NO_ISSUER).await;

    let response = send(&server, "POST /rpc/list_tags", &[]).await;

    let error: BcError = json_body(response).await;
    assert_eq!(
        error,
        BcError::Validation(format!(
            "sign in to use this server; run borrow-checker login {}",
            server.base
        ))
    );
}

#[rstest]
#[case::session("POST /rpc/list_tags", ("cookie", "SESSION"))]
#[case::token("POST /rpc/list_tags", ("authorization", "MACHINE"))]
#[case::upload("PUT /uploads/a/b.csv", ("cookie", "SESSION"))]
#[case::page("GET /", ("cookie", "SESSION"))]
#[case::me("GET /auth/me", ("cookie", "SESSION"))]
#[tokio::test]
async fn a_broken_store_refuses_everybody(#[case] request: &str, #[case] credential: (&str, &str)) {
    let server = start(NO_ISSUER).await;
    let credentials = credentials(&server).await;
    break_store(&server).await;

    let response = send(&server, request, &filled(&[credential], &credentials)).await;

    assert_eq!(response.status(), 500);
}

#[tokio::test]
async fn a_revoked_token_fails_on_the_next_request() {
    let server = start(NO_ISSUER).await;
    let credentials = credentials(&server).await;
    let headers = [
        ("authorization", credentials.machine.as_str()),
        (bc_api::CONTRACT_HASH_HEADER, bc_api::contract_hash()),
    ];

    let before = send(&server, "POST /rpc/list_tags", &headers).await;
    let revoked = server
        .store()
        .await
        .revoke(None, &credentials.machine_id)
        .await
        .expect("revoke");
    let after = send(&server, "POST /rpc/list_tags", &headers).await;

    assert_eq!(before.status(), 200);
    assert!(revoked);
    assert_eq!(after.status(), 401);
}

#[tokio::test]
async fn an_expired_session_is_401() {
    let server = start(NO_ISSUER).await;
    let store = server.store().await;
    let user = store
        .upsert_user("https://login.example.com", "alex", "alex")
        .await
        .expect("store the user");
    let begun = Timestamp::now()
        .checked_sub(SignedDuration::from_hours(7 * 24))
        .expect("a time");
    let session = store
        .create_session(user.id, begun)
        .await
        .expect("store the session");
    let cookie = format!("bc_session={}", session.expose());

    let response = send(&server, "POST /rpc/list_tags", &[("cookie", &cookie)]).await;

    assert_eq!(response.status(), 401);
}

#[tokio::test]
async fn signing_out_ends_the_session() {
    let server = start(NO_ISSUER).await;
    let credentials = credentials(&server).await;
    let headers = [("cookie", credentials.session.as_str())];

    let signed_out = send(&server, "POST /auth/logout", &headers).await;
    let after = send(&server, "POST /rpc/list_tags", &headers).await;

    assert_eq!(signed_out.status(), 204);
    let cleared = signed_out
        .headers()
        .get(header::SET_COOKIE)
        .expect("a cookie");
    assert_eq!(
        cleared,
        "bc_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0"
    );
    assert_eq!(after.status(), 401);
}

#[rstest]
#[case::nobody(&[], 401)]
#[case::foreign_origin(&[("cookie", "SESSION"), ("origin", "https://evil.example")], 403)]
#[case::login(&[("authorization", "LOGIN")], 204)]
#[case::machine(&[("authorization", "MACHINE")], 403)]
#[tokio::test]
async fn signing_out_needs_a_session_or_login_token(
    #[case] headers: &[(&str, &str)],
    #[case] status: u16,
) {
    let server = start(NO_ISSUER).await;
    let credentials = credentials(&server).await;

    let response = send(&server, "POST /auth/logout", &filled(headers, &credentials)).await;

    assert_eq!(response.status(), status);
    // Only signing out of a session ends the browser's cookie.
    assert_eq!(response.headers().get(header::SET_COOKIE), None);
    let left = server.store().await.tokens(None).await.expect("list");
    assert_eq!(left.len(), if status == 204 { 1 } else { 2 });
}

#[rstest]
#[case::json("application/json", 204)]
#[case::form("application/x-www-form-urlencoded", 415)]
#[tokio::test]
async fn signing_out_takes_no_body_but_json(#[case] content_type: &str, #[case] status: u16) {
    let server = start(NO_ISSUER).await;
    let credentials = credentials(&server).await;

    let response = reqwest::Client::new()
        .post(format!("{}/auth/logout", server.base))
        .header(header::COOKIE, credentials.session)
        .header(header::CONTENT_TYPE, content_type)
        .body("{}")
        .send()
        .await
        .expect("send");

    assert_eq!(response.status(), status);
}

#[rstest]
#[case::session(Some(NO_ISSUER), &[("cookie", "SESSION")], 200, Some(json!({ "enabled": true, "user": "alex" })))]
#[case::machine(Some(NO_ISSUER), &[("authorization", "MACHINE")], 200, Some(json!({ "enabled": true, "user": "alex" })))]
#[case::nobody(Some(NO_ISSUER), &[], 401, None)]
#[case::without_sign_in(None, &[], 200, Some(json!({ "enabled": false, "user": null })))]
#[tokio::test]
async fn me_reports_the_user(
    #[case] issuer: Option<&str>,
    #[case] headers: &[(&str, &str)],
    #[case] status: u16,
    #[case] expected: Option<Value>,
) {
    let server = serve(issuer, None).await;
    let credentials = credentials(&server).await;

    let response = send(&server, "GET /auth/me", &filled(headers, &credentials)).await;

    assert_eq!(response.status(), status);
    let caching = response.headers().get(header::CACHE_CONTROL);
    assert_eq!(caching.expect("a Cache-Control"), "no-store");
    let body: Value = json_body(response).await;
    if let Some(info) = expected {
        assert_eq!(body, info);
    }
}

#[tokio::test]
async fn sessions_survive_a_restart() {
    let server = start(NO_ISSUER).await;
    let credentials = credentials(&server).await;

    let restarted = server.restart().await;
    let headers = [("cookie", credentials.session.as_str())];
    let response = send(&restarted, "POST /rpc/list_tags", &headers).await;

    assert_eq!(response.status(), 200);
}

// MARK: Tokens

/// Sends `body` as JSON to `path`, with `headers`.
async fn post(server: &Running, path: &str, headers: &[(&str, &str)], body: &Value) -> Response {
    let mut request = reqwest::Client::new()
        .post(format!("{}{path}", server.base))
        .header(header::CONTENT_TYPE, "application/json")
        .body(body.to_string());
    for &(name, value) in headers {
        request = request.header(name, value);
    }
    request.send().await.expect("send")
}

/// The time `hours` from now, as a request holds it.
fn in_hours(hours: i64) -> String {
    Timestamp::now()
        .checked_add(SignedDuration::from_hours(hours))
        .expect("a time")
        .to_string()
}

/// Checks that no cache may keep `response`.
fn assert_not_stored(response: &Response) {
    let caching = response.headers().get(header::CACHE_CONTROL);
    assert_eq!(caching.expect("a Cache-Control"), "no-store");
}

#[tokio::test]
async fn machine_tokens_are_created_and_listed() {
    let server = start(NO_ISSUER).await;
    let credentials = credentials(&server).await;
    let headers = [("cookie", credentials.session.as_str())];
    let new = json!({ "name": "media-\u{7}backup", "expires_at": in_hours(24) });

    let response = post(&server, "/auth/tokens", &headers, &new).await;

    assert_eq!(response.status(), 200);
    assert_not_stored(&response);
    let created: CreatedToken = json_body(response).await;
    assert!(created.token.starts_with("bcm_"));
    let list = send(&server, "GET /auth/tokens", &headers).await;
    let text = list.text().await.expect("text");
    assert!(!text.contains(&created.token), "{text}");
    let tokens: Vec<TokenInfo> = serde_json::from_str(&text).expect("a list");
    let listed = tokens.iter().find(|token| token.name == "media-backup");
    assert_eq!(listed, Some(&created.info));
    assert_eq!(created.info.kind, TokenKind::Machine);

    let bearer = format!("Bearer {}", created.token);
    let used = send(
        &server,
        "POST /rpc/list_tags",
        &filled(&[("authorization", &bearer), HASH], &credentials),
    )
    .await;
    assert_eq!(used.status(), 200);
}

#[rstest]
#[case::repeated_name("backup", 24, 409)]
#[case::past_expiry("nas", -1, 422)]
#[case::no_name("\u{7} ", 24, 422)]
#[tokio::test]
async fn a_machine_token_is_refused(#[case] name: &str, #[case] hours: i64, #[case] status: u16) {
    let server = start(NO_ISSUER).await;
    let credentials = credentials(&server).await;
    let new = json!({ "name": name, "expires_at": in_hours(hours) });

    let headers = [("authorization", credentials.login.as_str())];
    let response = post(&server, "/auth/tokens", &headers, &new).await;

    assert_eq!(response.status(), status);
    json_body::<BcError>(response).await;
}

/// Sends the head of `request` with `headers`, revokes everything that `alex`
/// has, then sends `body`. Returns the whole answer.
async fn revoked_before_the_body(
    server: &Running,
    request: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> String {
    let store = server.store().await;
    let user = id_of(&store, "alex").await;
    let authority = server.base.strip_prefix("http://").expect("an address");
    let mut stream = TcpStream::connect(authority).await.expect("connect");

    let lines: String = headers
        .iter()
        .map(|(name, value)| [name, ": ", value, "\r\n"].concat())
        .collect();
    let head = format!(
        "{request} HTTP/1.1\r\nhost: {authority}\r\n{lines}\
         content-type: application/json\r\ncontent-length: {}\r\n\
         expect: 100-continue\r\nconnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await.expect("send");
    // The server asks for the body once it has checked the credential.
    let mut go_ahead = [0; 25];
    stream.read_exact(&mut go_ahead).await.expect("read");
    assert_eq!(&go_ahead, b"HTTP/1.1 100 Continue\r\n\r\n");
    store.revoke_everything(user).await.expect("revoke");
    stream.write_all(body.as_bytes()).await.expect("send");
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.expect("read");
    answer
}

#[tokio::test]
async fn a_credential_revoked_during_a_request_makes_no_token() {
    let server = start(NO_ISSUER).await;
    let credentials = credentials(&server).await;
    let body = json!({ "name": "nas", "expires_at": in_hours(24) }).to_string();

    let headers = [("authorization", credentials.login.as_str())];
    let answer = revoked_before_the_body(&server, "POST /auth/tokens", &headers, &body).await;

    assert!(answer.starts_with("HTTP/1.1 401 "), "{answer}");
    let tokens = server.store().await.tokens(None).await.expect("list");
    assert_eq!(tokens, []);
}

/// Serves a ledger with the import profile `everyday`, which reads the empty
/// directory `docs/Bank`. Needs the built plugins.
async fn start_with_profile() -> Running {
    let dir = tempfile::tempdir().expect("tempdir");
    let plugins =
        std::path::absolute(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/plugins"))
            .expect("a path");
    assert!(
        plugins.join("csv.wasm").is_file(),
        "the csv plugin is not built at {}: run `mise run build-plugins`",
        plugins.display()
    );
    let docs = dir.path().join("docs");
    std::fs::create_dir_all(docs.join("Bank")).expect("mkdir");
    for (name, value) in [
        ("BORROW_CHECKER_PLUGIN_DIR", plugins),
        ("BC_IMPORT__DOCUMENTS_ROOT", docs),
    ] {
        // SAFETY: as for `XDG_CONFIG_HOME` in `serve_in`.
        unsafe { std::env::set_var(name, value) }
    }
    let server = serve_in(dir, Some(NO_ISSUER), None).await;
    let owner = credentials_of(&server, "robin").await;
    let profile = json!({
        "name": "everyday",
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
    });
    let headers = [("cookie", owner.session.as_str())];
    let created = post(&server, "/rpc/create_import_profile", &headers, &profile).await;
    assert_eq!(created.status(), 200);
    server
}

#[rstest]
#[case::command(
    "POST /rpc/create_tag",
    &[("cookie", "SESSION")],
    r#"{ "path": "late" }"#
)]
#[case::upload(
    "PUT /uploads/everyday/june.csv",
    &[("authorization", "MACHINE"), HASH],
    "Date,Description,Amount\n2026-06-01,Supermarket,-10.50\n"
)]
#[tokio::test]
async fn a_credential_revoked_during_a_command_or_upload_changes_nothing(
    #[case] request: &str,
    #[case] headers: &[(&str, &str)],
    #[case] body: &str,
) {
    let server = start_with_profile().await;
    let alex = credentials(&server).await;

    let answer = revoked_before_the_body(&server, request, &filled(headers, &alex), body).await;

    let sam = credentials_of(&server, "sam").await;
    let as_sam = [("cookie", sam.session.as_str())];
    let tags: Value = json_body(send(&server, "POST /rpc/list_tags", &as_sam).await).await;
    assert_eq!(tags.pointer("/value"), Some(&json!([])));
    let folder = std::fs::read_dir(server.dir.path().join("docs/Bank")).expect("read dir");
    assert_eq!(folder.count(), 0);
    assert!(answer.starts_with("HTTP/1.1 401 "), "{answer}");
    assert!(answer.contains("run borrow-checker login"), "{answer}");
}

#[rstest]
#[case::list("GET /auth/tokens")]
#[case::create("POST /auth/tokens")]
#[case::revoke("DELETE /auth/tokens/abc")]
#[case::everywhere("POST /auth/everywhere")]
#[case::see_code("GET /auth/device/WDJB-MJHT")]
#[case::answer_code("POST /auth/device/WDJB-MJHT")]
#[tokio::test]
async fn a_machine_token_cannot_manage_tokens(#[case] request: &str) {
    let server = start(NO_ISSUER).await;
    let credentials = credentials(&server).await;

    let headers = [("authorization", credentials.machine.as_str())];
    let response = send(&server, request, &headers).await;

    assert_eq!(response.status(), 403);
}

#[rstest]
#[case::list("GET /auth/tokens")]
#[case::create("POST /auth/tokens")]
#[case::revoke("DELETE /auth/tokens/abc")]
#[case::everywhere("POST /auth/everywhere")]
#[case::logout("POST /auth/logout")]
#[case::start("POST /auth/device")]
#[case::poll("POST /auth/device/poll")]
#[case::see_code("GET /auth/device/WDJB-MJHT")]
#[case::answer_code("POST /auth/device/WDJB-MJHT")]
#[tokio::test]
async fn token_routes_say_that_there_is_no_sign_in(#[case] request: &str) {
    let server = serve(None, None).await;

    let response = send(&server, request, &[]).await;

    assert_eq!(response.status(), 404);
    let error: BcError = json_body(response).await;
    assert_eq!(
        error,
        BcError::NotFound("this server has no sign-in".to_owned())
    );
}

#[tokio::test]
async fn one_user_cannot_see_or_revoke_another_users_token() {
    let server = start(NO_ISSUER).await;
    let alex = credentials(&server).await;
    let sam = credentials_of(&server, "sam").await;
    let revoke = format!("DELETE /auth/tokens/{}", alex.machine_id);
    let as_alex = [("cookie", alex.session.as_str())];
    let as_sam = [("cookie", sam.session.as_str())];

    let list: Vec<TokenInfo> = json_body(send(&server, "GET /auth/tokens", &as_sam).await).await;
    let by_sam = send(&server, &revoke, &as_sam).await;
    let by_alex = send(&server, &revoke, &as_alex).await;

    assert_eq!(list.len(), 2);
    assert!(list.iter().all(|token| token.id != alex.machine_id));
    assert_eq!(by_sam.status(), 404);
    assert_eq!(by_alex.status(), 204);
}

#[tokio::test]
async fn everywhere_ends_sessions_and_tokens() {
    let server = start(NO_ISSUER).await;
    let credentials = credentials(&server).await;

    let headers = [("cookie", credentials.session.as_str())];
    let response = send(&server, "POST /auth/everywhere", &headers).await;

    assert_eq!(response.status(), 204);
    for header in [
        ("cookie", "SESSION"),
        ("authorization", "LOGIN"),
        ("authorization", "MACHINE"),
    ] {
        let sent = filled(&[header, HASH], &credentials);
        let after = send(&server, "POST /rpc/list_tags", &sent).await;
        assert_eq!(after.status(), 401, "{header:?}");
    }
}

// MARK: Device login

/// Starts the login of a computer called `host`.
async fn start_login(server: &Running, host: &str) -> DeviceCode {
    let response = post(server, "/auth/device", &[], &json!({ "host": host })).await;
    assert_eq!(response.status(), 200);
    assert_not_stored(&response);
    json_body(response).await
}

/// Asks how the login with this poll secret stands.
async fn poll(server: &Running, secret: &str) -> Value {
    let body = json!({ "poll_secret": secret });
    let response = post(server, "/auth/device/poll", &[], &body).await;
    assert_eq!(response.status(), 200);
    assert_not_stored(&response);
    json_body(response).await
}

/// Looks `code` up from the session in `credentials`.
async fn look_up(server: &Running, credentials: &Credentials, code: &str) -> Response {
    let headers = [("cookie", credentials.session.as_str())];
    send(server, &format!("GET /auth/device/{code}"), &headers).await
}

/// Approves or denies `code` from the session in `credentials`.
async fn answer(
    server: &Running,
    credentials: &Credentials,
    code: &str,
    approve: bool,
) -> Response {
    let headers = [("cookie", credentials.session.as_str())];
    let path = format!("/auth/device/{code}");
    post(server, &path, &headers, &json!({ "approve": approve })).await
}

#[tokio::test]
async fn a_computer_signs_in_with_a_code() {
    let server = start(NO_ISSUER).await;
    let credentials = credentials(&server).await;

    let login = start_login(&server, "laptop").await;
    let letters: Vec<&str> = login.user_code.split('-').collect();
    assert_eq!(letters.len(), 2, "{}", login.user_code);
    assert!(
        letters.iter().all(|half| half.len() == 4
            && half.chars().all(|c| "BCDFGHJKLMNPQRSTVWXZ".contains(c))),
        "{}",
        login.user_code
    );
    assert_eq!(login.verify_url, format!("{}/activate", server.base));
    assert_eq!(login.interval_secs, 2);
    let before = poll(&server, &login.poll_secret).await;
    assert_eq!(before, json!({ "status": "pending" }));

    let shown = look_up(&server, &credentials, &login.user_code).await;
    let request: DeviceRequest = json_body(shown).await;
    assert_eq!(request.host, "laptop");
    assert_eq!(request.address, "127.0.0.1");
    let approved = answer(&server, &credentials, &login.user_code, true).await;
    assert_eq!(approved.status(), 204);

    let collected = poll(&server, &login.poll_secret).await;
    assert_eq!(collected.get("status"), Some(&json!("approved")));
    assert_eq!(collected.get("user"), Some(&json!("alex")));
    let token = collected.get("token").and_then(Value::as_str);
    let bearer = format!("Bearer {}", token.expect("a token"));
    let used = send(
        &server,
        "POST /rpc/list_tags",
        &filled(&[("authorization", &bearer), HASH], &credentials),
    )
    .await;
    assert_eq!(used.status(), 200);
    let again = poll(&server, &login.poll_secret).await;
    assert_eq!(again, json!({ "status": "expired" }));
}

#[tokio::test]
async fn a_code_is_read_loosely() {
    let server = start(NO_ISSUER).await;
    let credentials = credentials(&server).await;
    let login = start_login(&server, "laptop").await;

    let typed = login.user_code.to_lowercase().replace('-', "%20");
    let response = look_up(&server, &credentials, &typed).await;

    assert_eq!(response.status(), 200);
}

#[tokio::test]
async fn a_denied_code_gives_no_token() {
    let server = start(NO_ISSUER).await;
    let credentials = credentials(&server).await;
    let login = start_login(&server, "phone").await;

    let denied = answer(&server, &credentials, &login.user_code, false).await;
    let approved_late = answer(&server, &credentials, &login.user_code, true).await;
    let outcome = poll(&server, &login.poll_secret).await;

    assert_eq!(denied.status(), 204);
    assert_eq!(approved_late.status(), 404);
    assert_eq!(outcome, json!({ "status": "denied" }));
    let tokens = server.store().await.tokens(None).await.expect("list");
    assert!(tokens.iter().all(|token| token.name != "phone"));
}

/// Who ends every session and token of a user.
enum EndedBy {
    /// The user, in the browser that approved.
    Everywhere,
    /// Another process with the auth file open.
    OtherProcess,
}

#[rstest]
#[case::everywhere(EndedBy::Everywhere)]
#[case::other_process(EndedBy::OtherProcess)]
#[tokio::test]
async fn an_approval_ends_with_its_session(#[case] ended_by: EndedBy) {
    let server = start(NO_ISSUER).await;
    let credentials = credentials(&server).await;
    let login = start_login(&server, "phone").await;
    answer(&server, &credentials, &login.user_code, true).await;
    let store = server.store().await;
    let user = id_of(&store, "alex").await;

    match ended_by {
        EndedBy::Everywhere => {
            let headers = [("cookie", credentials.session.as_str())];
            let ended = send(&server, "POST /auth/everywhere", &headers).await;
            assert_eq!(ended.status(), 204);
        }
        EndedBy::OtherProcess => {
            store.revoke_everything(user).await.expect("revoke");
        }
    }
    // SQLite may give the next session the ID of the one that ended.
    store
        .create_session(user, Timestamp::now())
        .await
        .expect("sign in again");
    let outcome = poll(&server, &login.poll_secret).await;

    assert_eq!(outcome, json!({ "status": "denied" }));
    assert_eq!(store.tokens(None).await.expect("list"), []);
}

#[tokio::test]
async fn a_token_that_cannot_be_stored_ends_the_login() {
    let server = start(NO_ISSUER).await;
    let credentials = credentials(&server).await;
    let login = start_login(&server, "laptop").await;
    answer(&server, &credentials, &login.user_code, true).await;
    break_store(&server).await;

    let body = json!({ "poll_secret": login.poll_secret });
    let failed = post(&server, "/auth/device/poll", &[], &body).await;

    assert_eq!(failed.status(), 500);
    let after = poll(&server, &login.poll_secret).await;
    assert_eq!(after, json!({ "status": "expired" }));
}

#[tokio::test]
async fn ten_wrong_codes_lock_a_user_out() {
    let server = start(NO_ISSUER).await;
    let alex = credentials(&server).await;
    let sam = credentials_of(&server, "sam").await;
    let login = start_login(&server, "laptop").await;

    // A vowel is in no code.
    for _ in 0..5_u8 {
        let seen = look_up(&server, &alex, "AAAA-AAAA").await;
        let answered = answer(&server, &alex, "AAAA-AAAA", true).await;
        assert_eq!(
            (seen.status().as_u16(), answered.status().as_u16()),
            (404, 404)
        );
    }
    let locked_look = look_up(&server, &alex, &login.user_code).await;
    let locked_answer = answer(&server, &alex, &login.user_code, true).await;
    let other_user = look_up(&server, &sam, &login.user_code).await;

    assert_eq!(locked_look.status(), 429);
    assert_eq!(locked_answer.status(), 429);
    assert_eq!(other_user.status(), 200);
}

#[tokio::test]
async fn pending_logins_are_capped() {
    let server = start(NO_ISSUER).await;
    for _ in 0..100_u8 {
        start_login(&server, "laptop").await;
    }

    let body = json!({ "host": "laptop" });
    let response = post(&server, "/auth/device", &[], &body).await;

    assert_eq!(response.status(), 429);
}

#[tokio::test]
async fn a_large_request_to_sign_in_is_refused() {
    let server = start(NO_ISSUER).await;

    let body = json!({ "host": "x".repeat(17 * 1024) });
    let response = post(&server, "/auth/device", &[], &body).await;

    assert_eq!(response.status(), 413);
}

#[tokio::test]
async fn a_login_token_cannot_approve_a_code() {
    let server = start(NO_ISSUER).await;
    let credentials = credentials(&server).await;
    let login = start_login(&server, "laptop").await;
    let headers = [("authorization", credentials.login.as_str())];
    let path = format!("/auth/device/{}", login.user_code);

    let seen = send(&server, &format!("GET {path}"), &headers).await;
    let approved = post(&server, &path, &headers, &json!({ "approve": true })).await;

    assert_eq!(seen.status(), 403);
    assert_eq!(approved.status(), 403);
    let state = poll(&server, &login.poll_secret).await;
    assert_eq!(state, json!({ "status": "pending" }));
}

#[tokio::test]
async fn another_site_cannot_approve_a_code() {
    let server = start(NO_ISSUER).await;
    let credentials = credentials(&server).await;
    let login = start_login(&server, "laptop").await;
    let headers = [
        ("cookie", credentials.session.as_str()),
        ("origin", "https://evil.example"),
    ];

    let path = format!("/auth/device/{}", login.user_code);
    let response = post(&server, &path, &headers, &json!({ "approve": true })).await;

    assert_eq!(response.status(), 403);
}

#[rstest]
#[case::empty("", "unnamed computer")]
#[case::control_character("a\u{7}b", "ab")]
#[case::invisible_characters(
    "l\u{202e}a\u{2066}p\u{200b}t\u{feff}o\u{ad}p\u{61c}\u{200e}\u{2060}",
    "laptop"
)]
#[case::characters_that_draw_nothing(
    "l\u{2061}a\u{2062}p\u{2063}t\u{2064}o\u{180e}p\u{e0000}\u{e0041}\u{e007f}",
    "laptop"
)]
#[case::long(&"x".repeat(200), &"x".repeat(64))]
#[tokio::test]
async fn a_computer_name_is_cleaned(#[case] host: &str, #[case] shown: &str) {
    let server = start(NO_ISSUER).await;
    let credentials = credentials(&server).await;
    let login = start_login(&server, host).await;

    let response = look_up(&server, &credentials, &login.user_code).await;

    let request: DeviceRequest = json_body(response).await;
    assert_eq!(request.host, shown);
}
