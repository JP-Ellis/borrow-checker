//! Sign-in through an OIDC provider, over HTTP.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
#![expect(
    clippy::tests_outside_test_module,
    reason = "integration test file — tests/ directory is implicitly cfg(test)"
)]
#![expect(clippy::expect_used, reason = "tests panic on setup failure")]

use axum::http::header;
use bc_config::ServerAuth;
use bc_server::auth::Auth;
use bc_server::auth::AuthStore;
use jiff::Timestamp;
use pretty_assertions::assert_eq;
use reqwest::Response;
use rstest::rstest;
use serde_json::json;
use sqlx::Connection as _;
use sqlx::SqliteConnection;
use sqlx::sqlite::SqliteConnectOptions;
use tempfile::TempDir;
use tokio::net::TcpListener;
use url::Url;

use crate::oidc::CLIENT_ID;
use crate::oidc::CLIENT_SECRET;
use crate::oidc::Claims;
use crate::oidc::FakeProvider;

#[path = "support/oidc.rs"]
mod oidc;

/// A hostname the test servers list in `allowed-hosts`.
const ALLOWED_HOST: &str = "ledger.example.ts.net";

/// A server bound to an ephemeral port over a database in a tempdir.
struct Running {
    /// `http://127.0.0.1:<port>`.
    base: String,
    /// Holds the database, auth file and client secret; removed on drop.
    dir: TempDir,
}

impl Running {
    /// Opens the server's store of users, sessions and tokens.
    async fn store(&self) -> AuthStore {
        AuthStore::open(&AuthStore::path_for(&self.dir.path().join("ledger.db")))
            .await
            .expect("open the store")
    }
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
    let dir = tempfile::tempdir().expect("tempdir");
    // SAFETY: nextest runs each test in its own process, and this runs before
    // the test opens the database or spawns any thread that reads the
    // environment.
    unsafe { std::env::set_var("XDG_CONFIG_HOME", dir.path().join("config")) }
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));

    let db_path = dir.path().join("ledger.db");
    let mut settings = bc_config::Settings::default();
    settings.set_db_path(db_path.clone());
    settings.set_backup_dir(dir.path().join("backups"));
    let app = bc_service::AppState::open(&settings).await.expect("open");
    let auth = match issuer {
        Some(url) => {
            let secret_file = dir.path().join("client-secret");
            std::fs::write(&secret_file, format!("{CLIENT_SECRET}\n")).expect("write the secret");
            let config: ServerAuth = serde_json::from_value(json!({
                "issuer": url,
                "client_id": CLIENT_ID,
                "client_secret_file": secret_file,
                "public_url": public_url.unwrap_or(&base),
                "group": "finance",
            }))
            .expect("sign-in settings");
            Some(Auth::open(&config, &db_path).await.expect("open sign-in"))
        }
        None => None,
    };

    let (shared, _restart) = bc_server::Shared::new(app, vec![ALLOWED_HOST.to_owned()], None, auth);
    tokio::spawn(async move {
        axum::serve(listener, bc_server::router(shared))
            .await
            .expect("serve");
    });
    Running { base, dir }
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

#[tokio::test]
async fn an_https_public_url_gets_a_host_prefixed_secure_cookie() {
    let provider = FakeProvider::start().await;
    let server = serve(
        Some(&provider.issuer()),
        Some(&format!("https://{ALLOWED_HOST}")),
    )
    .await;

    let begun = get(&format!("{}/auth/login", server.base), None).await;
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
            let path = AuthStore::path_for(&server.dir.path().join("ledger.db"));
            let options = SqliteConnectOptions::new().filename(path);
            let mut store = SqliteConnection::connect_with(&options)
                .await
                .expect("connect");
            sqlx::query("DROP TABLE sessions")
                .execute(&mut store)
                .await
                .expect("drop");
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
#[case::with_sign_in(Some("http://127.0.0.1:9"))]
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

#[rstest]
#[case::configured(Some("http://127.0.0.1:9"), 200)]
#[case::not_configured(None, 404)]
#[tokio::test]
async fn the_signed_out_page_needs_sign_in_configured(
    #[case] issuer: Option<&str>,
    #[case] status: u16,
) {
    let server = serve(issuer, None).await;

    let response = get(&format!("{}/auth/signed-out", server.base), None).await;

    assert_eq!(response.status(), status);
}
