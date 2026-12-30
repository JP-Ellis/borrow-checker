//! BorrowChecker web server: the web app, `POST /rpc/{cmd}` and
//! `PUT /uploads/{profile}/{filename}`.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]

mod assets;
pub mod auth;
mod browser;
mod guard;
mod serve;

use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::DefaultBodyLimit;
use axum::extract::Path;
use axum::extract::State;
use axum::extract::rejection::BytesRejection;
use axum::extract::rejection::PathRejection;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::middleware;
use axum::response::IntoResponse as _;
use axum::response::Response;
use axum::routing::delete;
use axum::routing::get;
use axum::routing::post;
use axum::routing::put;
use bc_api::BcError;
use bc_api::Command as _;
use bc_api::MAX_BODY_MIB;
use bc_api::commands;
use bc_config::Token;
use tokio::sync::watch;
use tokio_util::task::TaskTracker;

use crate::auth::Auth;
use crate::auth::caller::caller;
use crate::auth::caller::unauthorized;
use crate::auth::routes;
pub use crate::serve::ServeExit;
pub use crate::serve::ServeOptions;
pub use crate::serve::run;

/// Largest request body: a `transaction apply` file or an uploaded statement.
const MAX_BODY_BYTES: usize = MAX_BODY_MIB * 1024 * 1024;

/// Largest request body of an `/auth/` route, some of which anybody may call.
const MAX_AUTH_BODY_BYTES: usize = 16 * 1024;

/// State shared by every request.
#[non_exhaustive]
pub struct Shared {
    /// Services over the open database.
    pub app: bc_service::AppState,
    /// Set to `true` after a restore, which ends [`run`].
    pub restart: watch::Sender<bool>,
    /// Hostnames answered besides IP literals and `localhost`, lowercase.
    pub allowed_hosts: Vec<String>,
    /// Bearer token accepted in place of the same-origin check.
    pub token: Option<Token>,
    /// Signs people in, when `[server.auth]` is set.
    pub auth: Option<Auth>,
    /// Commands still running, whose client may have gone.
    pub running: TaskTracker,
}

impl Shared {
    /// Wraps `app` for the router, with a restart flag starting at `false`.
    ///
    /// # Arguments
    ///
    /// * `app` - Services over the open database.
    /// * `allowed_hosts` - `[server] allowed-hosts`: hostnames answered besides
    ///   IP literals and `localhost`, lowercase.
    /// * `token` - `[server] token`: the bearer token accepted, if any.
    /// * `auth` - Signs people in, when `[server.auth]` is set.
    ///
    /// # Returns
    ///
    /// The shared state and a receiver that sees the flag turn `true`.
    #[inline]
    #[must_use = "returns the shared state and the receiver that signals restarts"]
    pub fn new(
        app: bc_service::AppState,
        allowed_hosts: Vec<String>,
        token: Option<Token>,
        auth: Option<Auth>,
    ) -> (Arc<Self>, watch::Receiver<bool>) {
        let (restart, rx) = watch::channel(false);
        (
            Arc::new(Self {
                app,
                restart,
                allowed_hosts,
                token,
                auth,
                running: TaskTracker::new(),
            }),
            rx,
        )
    }
}

/// Builds the router: the RPC, upload and sign-in routes plus the embedded
/// frontend.
///
/// Every request must carry an allowed `Host` (403 otherwise). An RPC request
/// or an upload must then carry a bearer token of the server's and its contract
/// hash (401, 409), or no bearer token and be same-origin (403). Its body holds
/// at most 64 MiB (413), and an RPC body must be `application/json` (415).
///
/// With [`Shared::auth`], a request without a bearer token must also carry a
/// session (401), and a page without either redirects to sign in. The session or
/// token of an RPC request or upload must still be valid once the whole body has
/// arrived (401). Without [`Shared::auth`], the `/auth/` routes answer 404,
/// except `/auth/me`. `/healthz` and the app's static files need no sign-in.
///
/// The `/auth/` routes that manage tokens also need a session or a login token
/// (401, 403). `/auth/device` and `/auth/device/poll` need neither, because a
/// computer signs in through them.
///
/// No page may frame a response.
///
/// # Arguments
///
/// * `shared` - Request state.
///
/// # Returns
///
/// The router.
#[inline]
pub fn router(shared: Arc<Shared>) -> Router {
    let guarded_rpc = post(rpc).route_layer(middleware::from_fn_with_state(
        Arc::clone(&shared),
        guard::rpc,
    ));
    let guarded_upload = put(upload).route_layer(middleware::from_fn_with_state(
        Arc::clone(&shared),
        guard::upload,
    ));
    let signed_in = Router::new()
        .route("/auth/logout", post(routes::logout))
        .route("/auth/everywhere", post(routes::everywhere))
        .route(
            "/auth/tokens",
            get(routes::tokens).post(routes::create_token),
        )
        .route("/auth/tokens/{id}", delete(routes::revoke_token))
        .route(
            "/auth/device/{code}",
            get(routes::see_device).post(routes::answer_device),
        )
        .route_layer(middleware::from_fn_with_state(
            Arc::clone(&shared),
            guard::signed_in,
        ));
    let auth = Router::new()
        .route("/auth/login", get(routes::login))
        .route("/auth/callback", get(routes::callback))
        .route("/auth/signed-out", get(routes::signed_out))
        .route("/auth/me", get(routes::me))
        .route("/auth/device", post(routes::start_device))
        .route("/auth/device/poll", post(routes::poll_device))
        .merge(signed_in)
        .layer(DefaultBodyLimit::max(MAX_AUTH_BODY_BYTES));
    Router::new()
        .route("/rpc/{cmd}", guarded_rpc)
        .route("/uploads/{profile}/{filename}", guarded_upload)
        .merge(auth)
        .route("/healthz", get(routes::healthz))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        // Only `GET`, so an upload to a mistyped path is not answered 200.
        .fallback(get(assets::serve))
        .layer(middleware::from_fn_with_state(
            Arc::clone(&shared),
            guard::host,
        ))
        .layer(middleware::map_response(guard::no_framing))
        .with_state(shared)
}

/// Maps a [`BcError`] to its HTTP status.
///
/// The request guards answer 401, 403 and 415 themselves, before dispatch, and
/// a body that cannot be read has its own status.
///
/// # Arguments
///
/// * `e` - The error.
///
/// # Returns
///
/// `404`, `409` (a stale write, an account already in or not in the state
/// asked for, or a client of another API contract), `422` (invalid input, an
/// invalid query or a refused file) or `500`.
#[inline]
#[must_use = "returns the status for `e` without building a response"]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "BcError is #[non_exhaustive]; a future variant is a server error until mapped"
)]
pub fn status_for(e: &BcError) -> StatusCode {
    match e {
        BcError::NotFound(_) => StatusCode::NOT_FOUND,
        BcError::Validation(_) | BcError::Query(_) | BcError::Preflight(_) => {
            StatusCode::UNPROCESSABLE_ENTITY
        }
        BcError::Conflict(_)
        | BcError::AlreadyArchived(_)
        | BcError::AlreadyClosed(_)
        | BcError::NotArchived(_)
        | BcError::NotClosed(_)
        | BcError::ContractMismatch(_) => StatusCode::CONFLICT,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

/// `POST /rpc/{cmd}`.
async fn rpc(
    State(shared): State<Arc<Shared>>,
    Path(cmd): Path<String>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let bytes = match received(&shared, &headers, body).await {
        Ok(bytes) => bytes,
        Err(response) => return response,
    };
    let running = shared.running.clone();
    let command = async move { run_command(&shared, &cmd, &bytes).await };
    answer(detached(&running, command).await)
}

/// `PUT /uploads/{profile}/{filename}`, with the file as the body.
///
/// The body is read whole before anything is written, so a client that
/// disconnects part-way leaves nothing behind.
async fn upload(
    State(shared): State<Arc<Shared>>,
    path: Result<Path<(String, String)>, PathRejection>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let Path((profile, file_name)) = match path {
        Ok(segments) => segments,
        Err(rejection) => {
            let error = BcError::Validation(format!("cannot read the upload path: {rejection}"));
            return (rejection.status(), axum::Json(error)).into_response();
        }
    };
    let bytes = match received(&shared, &headers, body).await {
        Ok(bytes) => bytes,
        Err(response) => return response,
    };
    let running = shared.running.clone();
    let store = async move { shared.app.store_upload(&profile, &file_name, bytes).await };
    answer(detached(&running, store).await)
}

/// The body of a command or upload whose sender is still signed in.
///
/// The guards check the sender before the body is read, so that nobody else can
/// make the server read a large one. The sender decides how long the body then
/// takes, and may lose access meanwhile. With [`Shared::auth`], the session or
/// token is therefore checked again here. A command that is already running
/// when access is revoked still finishes.
///
/// # Errors
///
/// Returns the answer to a body that cannot be read, the 401 for a session or
/// token that has ended, or the 500 for a store that cannot be read.
async fn received(
    shared: &Shared,
    headers: &HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Result<Bytes, Response> {
    let bytes = body.map_err(|rejection| unreadable(&rejection))?;
    if let Some(auth) = &shared.auth {
        caller(auth, headers)
            .await?
            .ok_or_else(|| unauthorized(auth))?;
    }
    Ok(bytes)
}

/// The answer to a request whose body cannot be read, or is over the limit.
fn unreadable(rejection: &BytesRejection) -> Response {
    let status = rejection.status();
    let message = if status == StatusCode::PAYLOAD_TOO_LARGE {
        format!("the request body is over {MAX_BODY_MIB} MiB")
    } else {
        format!("cannot read the request body: {rejection}")
    };
    (status, axum::Json(BcError::Validation(message))).into_response()
}

/// The response to a finished call: its value, or its error under the status
/// from [`status_for`].
fn answer<T>(result: Result<T, BcError>) -> Response
where
    T: serde::Serialize,
{
    match result {
        Ok(value) => (StatusCode::OK, axum::Json(value)).into_response(),
        Err(e) => (status_for(&e), axum::Json(e)).into_response(),
    }
}

/// Runs `command` on its own task and waits for it.
///
/// axum drops a handler whose client disconnects, which would stop an import
/// part-way. The task runs on, tracked in `running`. A panic ends the task
/// alone and becomes an error reply.
async fn detached<T, F>(running: &TaskTracker, command: F) -> Result<T, BcError>
where
    T: Send + 'static,
    F: Future<Output = Result<T, BcError>> + Send + 'static,
{
    running.spawn(command).await.unwrap_or_else(|error| {
        tracing::error!(%error, "a command did not finish");
        Err(BcError::Internal(
            "the command stopped unexpectedly; the server's log says why".to_owned(),
        ))
    })
}

/// Parses the body, confines a restore, dispatches, and flags a restart.
async fn run_command(
    shared: &Shared,
    cmd: &str,
    body: &[u8],
) -> Result<serde_json::Value, BcError> {
    let raw: serde_json::Value = if body.is_empty() {
        serde_json::json!({})
    } else {
        serde_json::from_slice(body)
            .map_err(|e| BcError::Validation(format!("request body is not JSON: {e}")))?
    };
    let is_restore = cmd == commands::RestoreDatabase::NAME;
    let args = if is_restore {
        confine_restore(shared, raw)?
    } else {
        raw
    };
    let out = bc_service::dispatch(&shared.app, cmd, args).await?;
    if is_restore {
        if under_systemd() {
            tracing::info!("restore scheduled; exiting for systemd to restart the server");
        } else {
            tracing::info!("restore scheduled; restart the server to apply it");
        }
        shared.restart.send_replace(true);
    }
    Ok(out)
}

/// Rewrites a restore's `path` to its canonical form inside the open ledger's
/// backup pool.
///
/// The root is frozen at startup, so a network caller cannot widen it by
/// first moving the backup directory through `update_backup_settings`.
fn confine_restore(shared: &Shared, args: serde_json::Value) -> Result<serde_json::Value, BcError> {
    let parsed: commands::RestoreDatabaseArgs = bc_service::parse_args(args)?;
    let confined =
        bc_service::confine_to_dir(std::path::Path::new(&parsed.path), &shared.app.backup_dir())?;
    if !confined.is_file() {
        return Err(BcError::Validation(format!(
            "cannot restore {}: not a regular file",
            parsed.path
        )));
    }
    Ok(serde_json::json!({ "path": confined.to_string_lossy() }))
}

/// Whether systemd started this process, so it restarts it after exit.
fn under_systemd() -> bool {
    std::env::var_os("INVOCATION_ID").is_some()
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use core::time::Duration;

    use pretty_assertions::assert_eq;
    use serde_json::json;
    use tokio::sync::oneshot;

    use super::*;

    #[tokio::test]
    async fn a_panicking_command_is_an_error_and_the_next_one_runs() {
        let running = TaskTracker::new();

        let failed = detached::<(), _>(&running, async { panic!("invented") }).await;
        let next = detached(&running, async { Ok(json!(1_u32)) }).await;

        assert!(matches!(failed, Err(BcError::Internal(_))), "{failed:?}");
        assert_eq!(next, Ok(json!(1_u32)));
    }

    #[tokio::test]
    async fn a_command_outlives_its_request() {
        let running = TaskTracker::new();
        let (resume, resumed) = oneshot::channel::<()>();
        let (finish, mut finished) = oneshot::channel::<()>();
        let request = detached(&running, async move {
            resumed.await.expect("resumed");
            finish.send(()).expect("the test listens");
            Ok(json!(null))
        });

        tokio::time::timeout(Duration::from_millis(1), request)
            .await
            .expect_err("the command is still waiting");
        resume.send(()).expect("the command still runs");
        running.close();
        running.wait().await;

        assert_eq!(finished.try_recv(), Ok(()));
    }
}
