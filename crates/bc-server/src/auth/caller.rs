//! Finding out who sent a request.

use axum::http::HeaderMap;
use axum::http::HeaderValue;
use axum::http::StatusCode;
use axum::http::header;
use axum::response::IntoResponse as _;
use axum::response::Response;
use bc_api::BcError;
use jiff::Timestamp;

use crate::auth::Auth;
use crate::auth::Caller;
use crate::auth::StoreError;
use crate::auth::routes;
use crate::guard;

/// Finds who sent a request.
///
/// A request with a bearer token passes or fails on it, whatever its cookie.
/// When it has several, each must be valid, and the last one names the caller.
///
/// # Arguments
///
/// * `auth` - The sign-in state.
/// * `headers` - The request's headers.
///
/// # Returns
///
/// The caller, or `None` when the request has neither a bearer token nor a live
/// session.
///
/// # Errors
///
/// Returns the 401 for a bearer token that is not valid, and the 500 for a
/// store that cannot be read.
pub(crate) async fn caller(auth: &Auth, headers: &HeaderMap) -> Result<Option<Caller>, Response> {
    let now = Timestamp::now();
    let mut found = None;
    for presented in headers
        .get_all(header::AUTHORIZATION)
        .iter()
        .filter_map(guard::bearer_value)
    {
        let known = match core::str::from_utf8(presented) {
            Ok(secret) => auth.store.token(secret, now).await.map_err(unavailable)?,
            Err(_) => None,
        };
        if known.is_none() {
            tracing::warn!("refused a request: its bearer token is not valid");
            return Err(unauthorized(auth));
        }
        found = known;
    }
    if found.is_some() {
        return Ok(found);
    }
    match routes::session_secret(auth, headers) {
        Some(secret) => auth.store.session(secret, now).await.map_err(unavailable),
        None => Ok(None),
    }
}

/// The 401 for a request without a valid session or token.
///
/// # Arguments
///
/// * `auth` - Names the address to sign in at.
///
/// # Returns
///
/// The response.
pub(crate) fn unauthorized(auth: &Auth) -> Response {
    let url = auth.public_url.origin().ascii_serialization();
    let mut response = guard::refuse(
        StatusCode::UNAUTHORIZED,
        &format!("sign in to use this server; run borrow-checker login {url}"),
    );
    response
        .headers_mut()
        .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    response
}

/// Logs a failure of the store, and answers with the 500 for it.
#[expect(
    clippy::needless_pass_by_value,
    reason = "`map_err` passes the error by value"
)]
pub(crate) fn unavailable(error: StoreError) -> Response {
    tracing::error!(%error, "cannot use the sign-in store");
    let body =
        BcError::Internal("the server cannot check who is signed in; its log says why".to_owned());
    (crate::status_for(&body), axum::Json(body)).into_response()
}
