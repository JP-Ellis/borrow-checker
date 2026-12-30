//! An OIDC provider for tests, which signs everybody in at once.

use core::net::SocketAddr;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::LazyLock;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::PoisonError;

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::KeySize;
use aws_lc_rs::signature::KeyPair as _;
use aws_lc_rs::signature::RSA_PKCS1_SHA256;
use aws_lc_rs::signature::RsaKeyPair;
use axum::Form;
use axum::Json;
use axum::Router;
use axum::extract::Query;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::http::header;
use axum::response::IntoResponse as _;
use axum::response::Response;
use axum::routing::get;
use axum::routing::post;
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use jiff::Timestamp;
use serde_json::Value;
use serde_json::json;
use sha2::Digest as _;
use sha2::Sha256;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use url::Url;

/// The client the provider knows.
pub const CLIENT_ID: &str = "borrow-checker";

/// The invented secret of [`CLIENT_ID`].
pub const CLIENT_SECRET: &str = "not-a-real-secret";

/// The key that signs ID tokens, made once per process.
static KEY: LazyLock<RsaKeyPair> =
    LazyLock::new(|| RsaKeyPair::generate(KeySize::Rsa2048).expect("an RSA key"));

/// What the provider says about the person who signs in.
#[derive(Debug, Clone)]
pub struct Claims {
    /// The `groups` claim, left out when `None`.
    pub groups: Option<Vec<&'static str>>,
    /// The `aud` claim.
    pub audience: &'static str,
    /// The `nonce` claim, in place of the request's.
    pub nonce: Option<&'static str>,
    /// The `preferred_username` claim.
    pub username: &'static str,
}

impl Default for Claims {
    fn default() -> Self {
        Self {
            groups: Some(vec!["media", "finance"]),
            audience: CLIENT_ID,
            nonce: None,
            username: "robin",
        }
    }
}

/// A sign-in that waits for its code to be exchanged.
struct Grant {
    /// The request's `nonce`.
    nonce: String,
    /// The request's `code_challenge`.
    challenge: String,
}

/// What the provider's routes share.
struct Provider {
    /// The provider's own URL.
    issuer: String,
    /// What the next ID token says.
    claims: Claims,
    /// The ID of the signing key.
    key_id: u32,
    /// Codes not yet exchanged.
    grants: HashMap<String, Grant>,
    /// Whether every exchange fails with an answer that quotes the code.
    refuses_codes: bool,
}

/// The state of the provider's routes.
type Shared = Arc<Mutex<Provider>>;

/// A running provider.
pub struct FakeProvider {
    /// Where it listens.
    addr: SocketAddr,
    /// What its routes share.
    shared: Shared,
    /// Stops the server when sent or dropped.
    stop: oneshot::Sender<()>,
    /// The server.
    serving: JoinHandle<()>,
}

impl FakeProvider {
    /// Starts a provider on a free port.
    pub async fn start() -> Self {
        Self::start_on(SocketAddr::from(([127, 0, 0, 1], 0))).await
    }

    /// Starts a provider on `addr`, where a stopped one may have been.
    pub async fn start_on(addr: SocketAddr) -> Self {
        let listener = tokio::net::TcpListener::bind(addr).await.expect("bind");
        let bound = listener.local_addr().expect("addr");
        let shared = Arc::new(Mutex::new(Provider {
            issuer: issuer(bound),
            claims: Claims::default(),
            key_id: 1,
            grants: HashMap::new(),
            refuses_codes: false,
        }));
        let router = Router::new()
            .route("/.well-known/openid-configuration", get(configuration))
            .route("/jwks", get(jwks))
            .route("/authorize", get(authorize))
            .route("/token", post(token))
            .with_state(Arc::clone(&shared));
        let (stop, stopped) = oneshot::channel();
        let serving = tokio::spawn(async move {
            axum::serve(listener, router)
                .with_graceful_shutdown(async move { drop(stopped.await) })
                .await
                .expect("serve");
        });
        Self {
            addr: bound,
            shared,
            stop,
            serving,
        }
    }

    /// The provider's issuer URL.
    pub fn issuer(&self) -> String {
        issuer(self.addr)
    }

    /// Sets what later ID tokens say.
    pub fn set_claims(&self, claims: Claims) {
        lock(&self.shared).claims = claims;
    }

    /// Signs later ID tokens under a new key ID.
    pub fn rotate_key(&self) {
        let mut provider = lock(&self.shared);
        provider.key_id = provider.key_id.checked_add(1).expect("few rotations");
    }

    /// Refuses every later code, quoting it in the answer's description.
    pub fn refuse_codes(&self) {
        lock(&self.shared).refuses_codes = true;
    }

    /// Stops the provider and returns the address it leaves free.
    pub async fn stop(self) -> SocketAddr {
        drop(self.stop);
        self.serving.await.expect("the provider stops");
        self.addr
    }
}

/// The issuer URL of a provider on `addr`.
fn issuer(addr: SocketAddr) -> String {
    format!("http://{addr}")
}

/// Locks the provider's state.
fn lock(shared: &Shared) -> MutexGuard<'_, Provider> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `GET /.well-known/openid-configuration`.
async fn configuration(State(shared): State<Shared>) -> Json<Value> {
    let issuer = &lock(&shared).issuer;
    Json(json!({
        "issuer": issuer,
        "authorization_endpoint": format!("{issuer}/authorize"),
        "token_endpoint": format!("{issuer}/token"),
        "jwks_uri": format!("{issuer}/jwks"),
        "response_types_supported": ["code"],
        "subject_types_supported": ["public"],
        "id_token_signing_alg_values_supported": ["RS256"],
    }))
}

/// `GET /jwks`.
async fn jwks(State(shared): State<Shared>) -> Json<Value> {
    let public = KEY.public_key();
    Json(json!({
        "keys": [{
            "kty": "RSA",
            "use": "sig",
            "alg": "RS256",
            "kid": lock(&shared).key_id.to_string(),
            "n": base64url(public.modulus().big_endian_without_leading_zero()),
            "e": base64url(public.exponent().big_endian_without_leading_zero()),
        }]
    }))
}

/// `GET /authorize`: sends the browser straight back with a code.
async fn authorize(
    State(shared): State<Shared>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let param = |name: &str| query.get(name).cloned().unwrap_or_default();
    let expected = [
        ("response_type", "code"),
        ("client_id", CLIENT_ID),
        ("scope", "openid profile"),
        ("code_challenge_method", "S256"),
    ];
    if expected.iter().any(|&(name, value)| param(name) != value) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let mut provider = lock(&shared);
    let code = format!("code-{}", provider.grants.len());
    provider.grants.insert(
        code.clone(),
        Grant {
            nonce: param("nonce"),
            challenge: param("code_challenge"),
        },
    );
    let mut callback = Url::parse(&param("redirect_uri")).expect("a redirect URI");
    callback
        .query_pairs_mut()
        .append_pair("code", &code)
        .append_pair("state", &param("state"));
    (
        StatusCode::FOUND,
        [(header::LOCATION, callback.to_string())],
    )
        .into_response()
}

/// `POST /token`: exchanges a code for an ID token.
async fn token(
    State(shared): State<Shared>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let basic = BASE64_STANDARD.encode(format!("{CLIENT_ID}:{CLIENT_SECRET}"));
    if headers
        .get(header::AUTHORIZATION)
        .is_none_or(|value| *value != format!("Basic {basic}"))
    {
        return refuse(StatusCode::UNAUTHORIZED, "invalid_client");
    }
    let mut provider = lock(&shared);
    if provider.refuses_codes {
        let code = form.get("code").map_or("", String::as_str);
        let body = json!({
            "error": "invalid_grant",
            "error_description": format!("the code {code} was refused"),
        });
        return (StatusCode::BAD_REQUEST, Json(body)).into_response();
    }
    let exchanged = form
        .get("code")
        .and_then(|code| provider.grants.remove(code))
        .filter(|grant| {
            form.get("code_verifier")
                .is_some_and(|verifier| base64url(&Sha256::digest(verifier)) == grant.challenge)
        });
    let Some(grant) = exchanged else {
        return refuse(StatusCode::BAD_REQUEST, "invalid_grant");
    };
    Json(json!({
        "access_token": "not-a-real-access-token",
        "token_type": "Bearer",
        "expires_in": 60_u32,
        "id_token": id_token(&provider, &grant),
    }))
    .into_response()
}

/// An OAuth error answer.
fn refuse(status: StatusCode, error: &str) -> Response {
    (status, Json(json!({ "error": error }))).into_response()
}

/// Signs the ID token of the person who signed in.
fn id_token(provider: &Provider, grant: &Grant) -> String {
    let now = Timestamp::now().as_second();
    let claims = &provider.claims;
    let mut payload = json!({
        "iss": provider.issuer,
        "sub": "subject-1",
        "aud": claims.audience,
        "iat": now,
        "exp": now.saturating_add(60),
        "nonce": claims.nonce.unwrap_or(&grant.nonce),
        "preferred_username": claims.username,
    });
    if let (Some(groups), Some(object)) = (&claims.groups, payload.as_object_mut()) {
        object.insert("groups".to_owned(), json!(groups));
    }
    let head = json!({ "alg": "RS256", "typ": "JWT", "kid": provider.key_id.to_string() });
    let signed = format!(
        "{}.{}",
        base64url(head.to_string().as_bytes()),
        base64url(payload.to_string().as_bytes())
    );
    let mut signature = vec![0; KEY.public_modulus_len()];
    KEY.sign(
        &RSA_PKCS1_SHA256,
        &SystemRandom::new(),
        signed.as_bytes(),
        &mut signature,
    )
    .expect("sign");
    format!("{signed}.{}", base64url(&signature))
}

/// Encodes `bytes` as a JWT does.
fn base64url(bytes: &[u8]) -> String {
    BASE64_URL_SAFE_NO_PAD.encode(bytes)
}
