//! The routes that sign people and their computers in and out, and that manage
//! tokens.

use core::net::IpAddr;
use core::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;

use axum::Json;
use axum::extract::ConnectInfo;
use axum::extract::Extension;
use axum::extract::Path;
use axum::extract::Query;
use axum::extract::Request;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::extract::rejection::QueryRejection;
use axum::http::HeaderMap;
use axum::http::HeaderValue;
use axum::http::StatusCode;
use axum::http::Uri;
use axum::http::header;
use axum::response::IntoResponse as _;
use axum::response::Response;
use bc_api::AuthInfo;
use bc_api::BcError;
use bc_api::CreatedToken;
use bc_api::DeviceAnswer;
use bc_api::DeviceCode;
use bc_api::DevicePoll;
use bc_api::DevicePollSecret;
use bc_api::DeviceRequest;
use bc_api::DeviceStart;
use bc_api::NewToken;
use bc_api::TokenInfo;
use bc_config::Token;
use jiff::Timestamp;
use percent_encoding::AsciiSet;
use percent_encoding::CONTROLS;
use percent_encoding::utf8_percent_encode;
use url::Position;
use url::Url;
use url::form_urlencoded;

use crate::Shared;
use crate::auth::Auth;
use crate::auth::Caller;
use crate::auth::Proof;
use crate::auth::SESSION_DAYS;
use crate::auth::StoreError;
use crate::auth::User;
use crate::auth::caller::caller;
use crate::auth::caller::unauthorized;
use crate::auth::caller::unavailable;
use crate::auth::device::Approver;
use crate::auth::device::CodeError;
use crate::auth::device::Outcome;
use crate::auth::oidc::PENDING_LIFETIME;
use crate::auth::oidc::PendingSignIn;
use crate::auth::oidc::ProviderError;
use crate::auth::oidc::known_code;
use crate::auth::secret;
use crate::auth::visible;
use crate::guard;

/// The cookie that holds a session's secret.
const SESSION_COOKIE: &str = "bc_session";

/// The cookie that holds the `state` of the browser's sign-in in progress.
const LOGIN_COOKIE: &str = "bc_login";

/// Seconds a browser keeps the session cookie.
const SESSION_MAX_AGE: u64 = SESSION_DAYS.unsigned_abs() * 24 * 60 * 60;

/// Longest path to return to after sign-in, in bytes.
const MAX_RETURN_BYTES: usize = 2 * 1024;

/// Longest name of a token or computer, in characters.
const MAX_NAME_CHARS: usize = 64;

/// Seconds a computer waits between polls.
const POLL_INTERVAL_SECS: u32 = 2;

/// What a `Location` header cannot carry. Anything beyond ASCII is always
/// encoded.
const NOT_IN_LOCATION: &AsciiSet = &CONTROLS.add(b' ');

/// The query of `/auth/login`.
#[derive(Default, serde::Deserialize)]
pub(crate) struct LoginQuery {
    /// The local path to open once signed in.
    #[serde(rename = "return")]
    return_to: Option<String>,
    /// Set on the address this route sends a browser on to, so that it does
    /// so once. A proxy that rewrites `Host` would otherwise loop it.
    redirected: Option<String>,
}

/// The query of `/auth/callback`, which the provider fills in.
#[derive(Default, serde::Deserialize)]
pub(crate) struct CallbackQuery {
    /// The sign-in that this answers.
    state: Option<String>,
    /// The code to exchange, when the person signed in.
    code: Option<String>,
    /// The error code, when they did not.
    error: Option<String>,
}

/// Why nobody was signed in.
#[derive(Debug, thiserror::Error)]
enum Refusal {
    /// This browser has no such sign-in in progress.
    #[error("the browser has no such sign-in in progress")]
    NotInProgress,
    /// The person did not agree at the provider.
    #[error("access was denied at the provider")]
    Denied,
    /// The person is not in the configured group.
    #[error("{name:?} is not in the group {group:?}")]
    NotInGroup {
        /// The person's name.
        name: String,
        /// The group they lack.
        group: String,
    },
    /// The provider failed.
    #[error(transparent)]
    Provider(#[from] ProviderError),
    /// The session cannot be stored.
    #[error(transparent)]
    Store(#[from] StoreError),
}

// MARK: Routes

/// `GET /healthz`: answers while the server runs.
pub(crate) async fn healthz() -> &'static str {
    "ok"
}

/// `GET /auth/login`: sends the browser to the provider.
///
/// The provider sends the browser back to `public-url`, so the login cookie
/// must be set there. A browser at another address is first sent on to this
/// route under `public-url`.
pub(crate) async fn login(
    State(shared): State<Arc<Shared>>,
    query: Result<Query<LoginQuery>, QueryRejection>,
    request: Request,
) -> Response {
    let Some(auth) = &shared.auth else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Query(LoginQuery {
        return_to,
        redirected,
    }) = query.unwrap_or_default();
    let page_after = local_path(return_to.as_deref());
    let public =
        guard::request_host(&request).is_some_and(|host| guard::same_origin(&auth.origin(), host));
    if !public && redirected.is_none() {
        let encoded: String = form_urlencoded::byte_serialize(page_after.as_bytes()).collect();
        let origin = auth.origin();
        return redirect(&format!(
            "{origin}/auth/login?redirected=1&return={encoded}"
        ));
    }
    match auth.provider.begin(&page_after).await {
        Ok((url, state)) => {
            let mut response = redirect(url.as_str());
            let cookie = set_cookie(auth, LOGIN_COOKIE, &state, PENDING_LIFETIME.as_secs());
            response.headers_mut().append(header::SET_COOKIE, cookie);
            response
        }
        Err(error) => refuse(&error.into()),
    }
}

/// `GET /auth/callback`: the provider sends the browser back here.
pub(crate) async fn callback(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    query: Result<Query<CallbackQuery>, QueryRejection>,
) -> Response {
    let Some(auth) = &shared.auth else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Query(answer) = query.unwrap_or_default();
    // The cookie ties the answer to the browser that began. Without it, a link
    // could sign somebody in as another person.
    let begun = answer
        .state
        .as_deref()
        .filter(|&state| cookie(&headers, &cookie_name(auth, LOGIN_COOKIE)) == Some(state))
        .and_then(|state| auth.provider.take(state));
    let Some(sign_in) = begun else {
        return refuse(&Refusal::NotInProgress);
    };

    let return_to = sign_in.return_to().to_owned();
    let mut response = match finish(auth, sign_in, answer).await {
        Ok(session) => {
            end_last_session(auth, &headers).await;
            let mut response = redirect(&return_to);
            let cookie = set_cookie(auth, SESSION_COOKIE, session.expose(), SESSION_MAX_AGE);
            response.headers_mut().append(header::SET_COOKIE, cookie);
            response
        }
        Err(refusal) => refuse(&refusal),
    };
    let ended = set_cookie(auth, LOGIN_COOKIE, "", 0);
    response.headers_mut().append(header::SET_COOKIE, ended);
    response
}

/// `GET /auth/signed-out`: where signing out leads.
pub(crate) async fn signed_out(State(shared): State<Arc<Shared>>) -> Response {
    if shared.auth.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    page(
        StatusCode::OK,
        "Signed out",
        "You are signed out of BorrowChecker.",
        "Sign in",
    )
}

/// `GET /auth/me`: says who is signed in, by whatever credential.
///
/// It also answers when the server signs nobody in, so that a client can tell.
/// The answer depends on the credential, so no cache may keep it.
pub(crate) async fn me(State(shared): State<Arc<Shared>>, headers: HeaderMap) -> Response {
    let answer = identity(&shared, &headers).await;
    ([(header::CACHE_CONTROL, "no-store")], answer).into_response()
}

/// The answer of [`me`], without its caching header.
async fn identity(shared: &Shared, headers: &HeaderMap) -> Response {
    let Some(auth) = &shared.auth else {
        return Json(AuthInfo::disabled()).into_response();
    };
    match caller(auth, headers).await {
        Ok(Some(found)) => Json(AuthInfo::signed_in(found.user().name.as_str())).into_response(),
        Ok(None) => unauthorized(auth),
        Err(response) => response,
    }
}

/// `POST /auth/logout`: ends the session or login token that the request came
/// with. For a session it also clears the cookie.
pub(crate) async fn logout(
    State(shared): State<Arc<Shared>>,
    Extension(from): Extension<Caller>,
) -> Response {
    let Some(auth) = &shared.auth else {
        return guard::no_sign_in();
    };
    let ended = match &from {
        Caller::Session { session, .. } => auth.store.end_session(session).await,
        // `guard::signed_in` lets no machine token through.
        Caller::Login { user, token } | Caller::Machine { user, token } => {
            auth.store.revoke(Some(user.id), token).await.map(|_| ())
        }
    };
    match ended {
        Ok(()) => signed_out_by(auth, &from),
        Err(error) => unavailable(error),
    }
}

/// `POST /auth/everywhere`: ends every session and token of the caller. A login
/// approved in one of the sessions then gets no token.
pub(crate) async fn everywhere(
    State(shared): State<Arc<Shared>>,
    Extension(from): Extension<Caller>,
) -> Response {
    let Some(auth) = &shared.auth else {
        return guard::no_sign_in();
    };
    match auth.store.revoke_everything(from.user().id).await {
        Ok(_) => signed_out_by(auth, &from),
        Err(error) => unavailable(error),
    }
}

/// The 204 for a caller whose credential has ended.
fn signed_out_by(auth: &Auth, from: &Caller) -> Response {
    if matches!(from, Caller::Session { .. }) {
        let cleared = set_cookie(auth, SESSION_COOKIE, "", 0);
        (StatusCode::NO_CONTENT, [(header::SET_COOKIE, cleared)]).into_response()
    } else {
        // A token says nothing about the browser's session, which may be live.
        StatusCode::NO_CONTENT.into_response()
    }
}

// MARK: Tokens

/// `GET /auth/tokens`: lists the caller's tokens.
pub(crate) async fn tokens(
    State(shared): State<Arc<Shared>>,
    Extension(from): Extension<Caller>,
) -> Response {
    let Some(auth) = &shared.auth else {
        return guard::no_sign_in();
    };
    match auth.store.tokens(Some(from.user().id)).await {
        Ok(records) => {
            let list: Vec<TokenInfo> = records.into_iter().map(TokenInfo::from).collect();
            private(&list)
        }
        Err(error) => unavailable(error),
    }
}

/// `POST /auth/tokens`: makes a machine token that the caller owns.
pub(crate) async fn create_token(
    State(shared): State<Arc<Shared>>,
    Extension(from): Extension<Caller>,
    headers: HeaderMap,
    body: Result<Json<NewToken>, JsonRejection>,
) -> Response {
    let Some(auth) = &shared.auth else {
        return guard::no_sign_in();
    };
    let new = match body {
        Ok(Json(new)) => new,
        Err(rejection) => return unreadable(&rejection),
    };
    let name = clean_name(&new.name);
    if name.is_empty() {
        return fail(BcError::Validation(
            "a machine token needs a name".to_owned(),
        ));
    }
    let proof = match &from {
        Caller::Session { .. } => {
            session_secret(auth, &headers).map(|cookie| Proof::Session(secret::hash(cookie)))
        }
        Caller::Login { token, .. } => Some(Proof::Login(token.clone())),
        // `guard::signed_in` lets no machine token through.
        Caller::Machine { .. } => None,
    };
    let Some(live) = proof else {
        return unauthorized(auth);
    };
    let made = auth
        .store
        .create_machine_for(
            from.user().id,
            &live,
            &name,
            new.expires_at,
            Timestamp::now(),
        )
        .await;
    match made {
        Ok((token, record)) => private(&CreatedToken::new(token.expose(), record.into())),
        Err(error @ StoreError::NameTaken(_)) => fail(BcError::Conflict(error.to_string())),
        Err(error @ StoreError::Expired) => fail(BcError::Validation(error.to_string())),
        Err(StoreError::CredentialEnded) => unauthorized(auth),
        Err(error @ StoreError::Database(_)) => unavailable(error),
    }
}

/// `DELETE /auth/tokens/{id}`: revokes one of the caller's tokens.
pub(crate) async fn revoke_token(
    State(shared): State<Arc<Shared>>,
    Extension(from): Extension<Caller>,
    Path(id): Path<String>,
) -> Response {
    let Some(auth) = &shared.auth else {
        return guard::no_sign_in();
    };
    match auth.store.revoke(Some(from.user().id), &id).await {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => fail(BcError::NotFound(
            "you have no token with this ID".to_owned(),
        )),
        Err(error) => unavailable(error),
    }
}

// MARK: Device login

/// `POST /auth/device`: starts the login of a computer, which anybody may do.
pub(crate) async fn start_device(
    State(shared): State<Arc<Shared>>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    body: Result<Json<DeviceStart>, JsonRejection>,
) -> Response {
    let Some(auth) = &shared.auth else {
        return guard::no_sign_in();
    };
    let named = match body {
        Ok(Json(DeviceStart { host, .. })) => clean_name(&host),
        Err(rejection) => return unreadable(&rejection),
    };
    let host = if named.is_empty() {
        "unnamed computer".to_owned()
    } else {
        named
    };
    let address = requester(peer.map(|Extension(ConnectInfo(addr))| addr.ip()), &headers);
    let request = DeviceRequest::new(host, address);
    let Some((code, poll_secret)) = auth.devices.start(request, Instant::now()) else {
        return guard::refuse(
            StatusCode::TOO_MANY_REQUESTS,
            "too many computers are signing in; try again in a few minutes",
        );
    };
    private(
        &DeviceCode::builder()
            .user_code(code)
            .verify_url(format!("{}/activate", auth.origin()))
            .poll_secret(poll_secret.expose())
            .interval_secs(POLL_INTERVAL_SECS)
            .build(),
    )
}

/// `POST /auth/device/poll`: tells a computer how its login stands, and gives
/// it its token once somebody has approved.
///
/// The token is made here, so an approval that nobody collects leaves none. The
/// session that approved must still be live.
pub(crate) async fn poll_device(
    State(shared): State<Arc<Shared>>,
    body: Result<Json<DevicePollSecret>, JsonRejection>,
) -> Response {
    let Some(auth) = &shared.auth else {
        return guard::no_sign_in();
    };
    let poll_secret = match body {
        Ok(Json(login)) => login.poll_secret,
        Err(rejection) => return unreadable(&rejection),
    };
    let answer = match auth.devices.poll(&poll_secret, Instant::now()) {
        Outcome::Pending => DevicePoll::Pending,
        Outcome::Denied => DevicePoll::Denied,
        Outcome::Expired => DevicePoll::Expired,
        Outcome::Approved { by, host } => {
            let made = auth
                .store
                .create_approved_login(by.user.id, &by.session, &host, Timestamp::now())
                .await;
            match made {
                Ok((token, _)) => DevicePoll::Approved {
                    token: token.expose().to_owned(),
                    user: by.user.name,
                },
                Err(StoreError::CredentialEnded) => DevicePoll::Denied,
                Err(error) => return unavailable(error),
            }
        }
    };
    private(&answer)
}

/// `GET /auth/device/{code}`: describes the computer that waits under a code.
pub(crate) async fn see_device(
    State(shared): State<Arc<Shared>>,
    Extension(from): Extension<Caller>,
    Path(code): Path<String>,
) -> Response {
    let Some(auth) = &shared.auth else {
        return guard::no_sign_in();
    };
    let Some(user) = in_browser(&from) else {
        return needs_browser();
    };
    match auth.devices.look_up(user.id, &code, Instant::now()) {
        Ok(request) => private(&request),
        Err(error) => wrong_code(error),
    }
}

/// `POST /auth/device/{code}`: approves or denies the login of the computer
/// that waits under a code. Once approved, it signs in as the caller.
pub(crate) async fn answer_device(
    State(shared): State<Arc<Shared>>,
    Extension(from): Extension<Caller>,
    Path(code): Path<String>,
    headers: HeaderMap,
    body: Result<Json<DeviceAnswer>, JsonRejection>,
) -> Response {
    let Some(auth) = &shared.auth else {
        return guard::no_sign_in();
    };
    let (Some(user), Some(cookie)) = (in_browser(&from), session_secret(auth, &headers)) else {
        return needs_browser();
    };
    let by = Approver {
        user: user.clone(),
        session: secret::hash(cookie),
    };
    let approve = match body {
        Ok(Json(answer)) => answer.approve,
        Err(rejection) => return unreadable(&rejection),
    };
    match auth.devices.answer(by, &code, approve, Instant::now()) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => wrong_code(error),
    }
}

/// The caller, when they are signed in through a browser.
fn in_browser(from: &Caller) -> Option<&User> {
    match from {
        Caller::Session { user, .. } => Some(user),
        Caller::Login { .. } | Caller::Machine { .. } => None,
    }
}

/// The 403 for a token that tries to use a code.
fn needs_browser() -> Response {
    guard::refuse(
        StatusCode::FORBIDDEN,
        "only a signed-in browser can approve a computer",
    )
}

/// The answer to a code that cannot be used, which does not repeat the code.
fn wrong_code(error: CodeError) -> Response {
    match error {
        CodeError::Unknown => fail(BcError::NotFound(
            "no computer is waiting under this code".to_owned(),
        )),
        CodeError::TooMany => guard::refuse(
            StatusCode::TOO_MANY_REQUESTS,
            "too many wrong codes; try again in 10 minutes",
        ),
    }
}

/// The address a computer asks from, for a person to read.
///
/// A proxy on this machine names the computer in `X-Forwarded-For`, whose last
/// entry is the one that the proxy added. Anybody else can write anything
/// there, so it counts only from loopback.
///
/// # Arguments
///
/// * `peer` - The address at the other end of the connection, if known.
/// * `headers` - The request's headers.
///
/// # Returns
///
/// The IP address, or `unknown`.
fn requester(peer: Option<IpAddr>, headers: &HeaderMap) -> String {
    let Some(direct) = peer.map(|ip| ip.to_canonical()) else {
        return "unknown".to_owned();
    };
    let forwarded = headers
        .get_all("x-forwarded-for")
        .iter()
        .next_back()
        .filter(|_| direct.is_loopback())
        .and_then(|value| value.to_str().ok()?.rsplit(',').next())
        .and_then(|entry| entry.trim().parse::<IpAddr>().ok());
    forwarded.unwrap_or(direct).to_string()
}

/// [`visible`] `raw`, cut to [`MAX_NAME_CHARS`].
fn clean_name(raw: &str) -> String {
    visible(raw).chars().take(MAX_NAME_CHARS).collect()
}

// MARK: Answers

/// A 200 with `value` as JSON, which no cache may keep.
fn private<T>(value: &T) -> Response
where
    T: serde::Serialize,
{
    ([(header::CACHE_CONTROL, "no-store")], Json(value)).into_response()
}

/// The response to a request that fails with `error`.
fn fail(error: BcError) -> Response {
    (crate::status_for(&error), Json(error)).into_response()
}

/// The response to a request whose body is not what the route takes.
fn unreadable(rejection: &JsonRejection) -> Response {
    guard::refuse(rejection.status(), &rejection.body_text())
}

// MARK: Sign-in

/// Sends a browser that asked for the page `uri` to sign in, and then back.
///
/// # Arguments
///
/// * `uri` - The page.
///
/// # Returns
///
/// A redirect to `/auth/login`.
pub(crate) fn to_sign_in(uri: &Uri) -> Response {
    let page = uri.path_and_query().map_or("/", |path| path.as_str());
    let return_to: String = form_urlencoded::byte_serialize(page.as_bytes()).collect();
    redirect(&format!("/auth/login?return={return_to}"))
}

/// Checks who signed in and starts their session.
async fn finish(
    auth: &Auth,
    sign_in: PendingSignIn,
    answer: CallbackQuery,
) -> Result<Token, Refusal> {
    let code = match (answer.error.as_deref(), answer.code) {
        (Some("access_denied"), _) => return Err(Refusal::Denied),
        (Some(error), _) => {
            let reason = format!("the provider refused the sign-in: {}", known_code(error));
            return Err(ProviderError::Refused(reason).into());
        }
        (None, None) => {
            let reason = "the provider sent no code".to_owned();
            return Err(ProviderError::Refused(reason).into());
        }
        (None, Some(code)) => code,
    };
    let person = auth.provider.finish(sign_in, code).await?;
    if !person.groups.contains(&auth.group) {
        return Err(Refusal::NotInGroup {
            name: person.name,
            group: auth.group.clone(),
        });
    }
    let user = auth
        .store
        .upsert_user(&auth.issuer, &person.subject, &person.name)
        .await?;
    Ok(auth.store.create_session(user.id, Timestamp::now()).await?)
}

/// Ends the session whose cookie the browser sent, which a new one replaces.
///
/// A failure is only logged, because the new session is already stored.
async fn end_last_session(auth: &Auth, headers: &HeaderMap) {
    let Some(secret) = session_secret(auth, headers) else {
        return;
    };
    let ended = match auth.store.session(secret, Timestamp::now()).await {
        Ok(Some(Caller::Session { session, .. })) => auth.store.end_session(&session).await,
        Ok(_) => Ok(()),
        Err(error) => Err(error),
    };
    if let Err(error) = ended {
        tracing::warn!(%error, "cannot end the browser's last session");
    }
}

// MARK: Paths

/// The path to open after sign-in, which never leads to another site.
///
/// The path is resolved as a browser would, so that `/./auth/callback` and
/// `/auth\callback` count as `/auth/callback`.
///
/// # Arguments
///
/// * `raw` - The path asked for.
///
/// # Returns
///
/// `raw` as resolved, with its query and fragment, when it is a path on this
/// server outside `/auth/`. Otherwise, or when it is over
/// [`MAX_RETURN_BYTES`], `/`.
fn local_path(raw: Option<&str>) -> String {
    raw.filter(|path| {
        path.starts_with('/')
            && path.len() <= MAX_RETURN_BYTES
            // A browser drops a tab or newline, and so does `Url`.
            && !path.contains(char::is_control)
    })
    .and_then(resolve)
    .unwrap_or_else(|| "/".to_owned())
}

/// Resolves `path` on this server, or returns `None` when it leads to another
/// host or to a sign-in route.
fn resolve(path: &str) -> Option<String> {
    // Stands for this server, whose real address does not matter here.
    let server = Url::parse("http://server.invalid").ok()?;
    let url = server.join(path).ok()?;
    let local = url.origin() == server.origin()
        // A browser reads a leading `//` as the start of a hostname.
        && !url.path().starts_with("//")
        && !url.path().starts_with("/auth/");
    local.then(|| url[Position::BeforePath..].to_owned())
}

/// A 302 to `location`.
fn redirect(location: &str) -> Response {
    let encoded = utf8_percent_encode(location, NOT_IN_LOCATION).to_string();
    (
        StatusCode::FOUND,
        [
            (header::LOCATION, encoded),
            (header::CACHE_CONTROL, "no-store".to_owned()),
        ],
    )
        .into_response()
}

// MARK: Cookies

/// The full name of the cookie `name`.
///
/// Over `https` it has the `__Host-` prefix, with which a browser refuses a
/// cookie set by another host.
fn cookie_name(auth: &Auth, name: &str) -> String {
    let prefix = if auth.is_secure() { "__Host-" } else { "" };
    format!("{prefix}{name}")
}

/// The `Set-Cookie` value that gives the cookie `name` a `value`.
///
/// # Arguments
///
/// * `auth` - Says whether browsers reach the server over `https`.
/// * `name` - The cookie, without its prefix.
/// * `value` - The value, in printable ASCII without `;`.
/// * `max_age` - Seconds to keep it. 0 deletes the cookie.
#[expect(
    clippy::expect_used,
    reason = "every value is a random secret in printable ASCII, or empty"
)]
fn set_cookie(auth: &Auth, name: &str, value: &str, max_age: u64) -> HeaderValue {
    let full_name = cookie_name(auth, name);
    let secure = if auth.is_secure() { "; Secure" } else { "" };
    let mut header = HeaderValue::from_str(&format!(
        "{full_name}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{secure}"
    ))
    .expect("a printable cookie");
    header.set_sensitive(true);
    header
}

/// The session secret that a request's cookie holds, which may not be valid.
///
/// # Arguments
///
/// * `auth` - Says whether browsers reach the server over `https`.
/// * `headers` - The request's headers.
///
/// # Returns
///
/// The secret, or `None` without a session cookie.
pub(crate) fn session_secret<'a>(auth: &Auth, headers: &'a HeaderMap) -> Option<&'a str> {
    cookie(headers, &cookie_name(auth, SESSION_COOKIE))
}

/// The value of the cookie `name` in a request.
fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find_map(|(key, value)| (key == name).then_some(value))
}

// MARK: Pages

/// Logs why nobody was signed in, and answers with a page that says so.
fn refuse(refusal: &Refusal) -> Response {
    tracing::warn!(reason = %refusal, "refused a sign-in");
    let (status, title, message) = match refusal {
        Refusal::NotInProgress => (
            StatusCode::BAD_REQUEST,
            "Sign-in expired",
            "This sign-in has ended, or began in another browser.".to_owned(),
        ),
        Refusal::Denied => (
            StatusCode::FORBIDDEN,
            "Not signed in",
            "The sign-in was cancelled or refused.".to_owned(),
        ),
        Refusal::NotInGroup { name, group } => (
            StatusCode::FORBIDDEN,
            "No access",
            format!("{name} is not in the group {group}, which this ledger is for."),
        ),
        Refusal::Provider(ProviderError::Unreachable(_)) => (
            StatusCode::SERVICE_UNAVAILABLE,
            "Sign-in unavailable",
            "BorrowChecker cannot reach the sign-in service. Try again in a few minutes."
                .to_owned(),
        ),
        Refusal::Provider(ProviderError::Refused(_)) => (
            StatusCode::BAD_GATEWAY,
            "Sign-in failed",
            "The sign-in service gave an answer that BorrowChecker cannot accept. The server's \
             log says why."
                .to_owned(),
        ),
        Refusal::Store(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Sign-in failed",
            "BorrowChecker cannot save the sign-in. The server's log says why.".to_owned(),
        ),
    };
    page(status, title, &message, "Sign in again")
}

/// A page with a message and a link to sign in.
///
/// # Arguments
///
/// * `status` - The status to answer with.
/// * `title` - The heading, as HTML.
/// * `message` - What to say, as text.
/// * `link` - What the sign-in link says, as HTML.
fn page(status: StatusCode, title: &str, message: &str, link: &str) -> Response {
    let text = escape(message);
    let body = format!(
        "<!doctype html>\n\
         <html lang=\"en\">\n\
         <meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width\">\n\
         <title>{title} - BorrowChecker</title>\n\
         <h1>{title}</h1>\n\
         <p>{text}</p>\n\
         <p><a href=\"/auth/login\">{link}</a></p>\n\
         </html>\n"
    );
    (
        status,
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response()
}

/// Escapes `text` for an HTML element or a quoted attribute.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::path_and_query(Some("/a?b=c"), "/a?b=c")]
    #[case::none(None, "/")]
    #[case::empty(Some(""), "/")]
    #[case::other_host(Some("//evil.example"), "/")]
    #[case::other_host_backslash(Some("/\\evil.example"), "/")]
    #[case::url(Some("https://evil.example"), "/")]
    #[case::relative(Some("a"), "/")]
    #[case::login(Some("/auth/login"), "/")]
    #[case::callback(Some("/auth/callback"), "/")]
    #[case::newline(Some("/a\nb"), "/")]
    #[case::tab_before_host(Some("/\t/evil.example"), "/")]
    #[case::delete(Some("/a\u{7f}"), "/")]
    #[case::callback_backslash(Some("/auth\\callback"), "/")]
    #[case::callback_after_dot(Some("/./auth/callback"), "/")]
    #[case::callback_after_parent(Some("/x/../auth/callback"), "/")]
    #[case::callback_after_encoded_parent(Some("/x/%2E%2e/auth/callback"), "/")]
    #[case::other_host_after_dot(Some("/.//evil.example"), "/")]
    #[case::dots_in_the_query(Some("/a?b=/../auth/callback"), "/a?b=/../auth/callback")]
    #[case::encoded_query(Some("/a?b=%2Fc%20d%26e+%C3%A9#f"), "/a?b=%2Fc%20d%26e+%C3%A9#f")]
    #[case::not_ascii(Some("/a?b=\u{e9}"), "/a?b=%C3%A9")]
    fn only_local_paths_are_returned_to(#[case] raw: Option<&str>, #[case] path: &str) {
        assert_eq!(local_path(raw), path);
    }

    #[rstest]
    #[case::direct(Some("192.0.2.5"), &["203.0.113.7"], "192.0.2.5")]
    #[case::proxied(Some("127.0.0.1"), &["198.51.100.1, 203.0.113.7"], "203.0.113.7")]
    #[case::two_headers(Some("::1"), &["198.51.100.1", "203.0.113.7"], "203.0.113.7")]
    #[case::mapped_loopback(Some("::ffff:127.0.0.1"), &["203.0.113.7"], "203.0.113.7")]
    #[case::not_proxied(Some("127.0.0.1"), &[], "127.0.0.1")]
    #[case::not_an_address(Some("127.0.0.1"), &["my own laptop"], "127.0.0.1")]
    #[case::no_peer(None, &["203.0.113.7"], "unknown")]
    fn only_a_local_proxy_names_the_requester(
        #[case] peer: Option<&str>,
        #[case] forwarded: &[&'static str],
        #[case] address: &str,
    ) {
        let mut headers = HeaderMap::new();
        for value in forwarded {
            headers.append("x-forwarded-for", HeaderValue::from_static(value));
        }
        let ip = peer.map(|text| text.parse().expect("an address"));
        assert_eq!(requester(ip, &headers), address);
    }

    #[rstest]
    #[case::at_the_limit(2048, true)]
    #[case::over_the_limit(2049, false)]
    fn a_long_path_is_not_returned_to(#[case] len: usize, #[case] kept: bool) {
        let path = format!("/{}", "a".repeat(len.saturating_sub(1)));
        let expected = if kept { path.as_str() } else { "/" };
        assert_eq!(local_path(Some(&path)), expected);
    }

    #[test]
    fn inserted_text_is_escaped() {
        assert_eq!(
            escape("<a href=\"x\">'&'</a>"),
            "&lt;a href=&quot;x&quot;&gt;&#39;&amp;&#39;&lt;/a&gt;"
        );
    }
}
