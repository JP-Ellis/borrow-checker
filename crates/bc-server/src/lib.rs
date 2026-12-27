//! BorrowChecker web server: the Leptos UI and `POST /rpc/{cmd}`.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]

mod assets;
mod guard;

use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::DefaultBodyLimit;
use axum::extract::Path;
use axum::extract::State;
use axum::extract::rejection::BytesRejection;
use axum::http::StatusCode;
use axum::middleware;
use axum::response::IntoResponse as _;
use axum::response::Response;
use axum::routing::post;
use bc_api::BcError;
use bc_api::Command as _;
use bc_api::commands;
use bc_config::Token;
use tokio::sync::watch;
use tokio_util::task::TaskTracker;

/// Largest RPC body, which must hold a `transaction apply` file.
const MAX_BODY_BYTES: usize = 64 * 1024 * 1024;

/// State shared by every request.
#[non_exhaustive]
pub struct Shared {
    /// Services over the open database.
    pub app: bc_service::AppState,
    /// Set to `true` after a restore; `main` then exits for a restart.
    pub restart: watch::Sender<bool>,
    /// Hostnames answered besides IP literals and `localhost`, lowercase.
    pub allowed_hosts: Vec<String>,
    /// Bearer token accepted in place of the same-origin check.
    pub token: Option<Token>,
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
    ) -> (Arc<Self>, watch::Receiver<bool>) {
        let (restart, rx) = watch::channel(false);
        (
            Arc::new(Self {
                app,
                restart,
                allowed_hosts,
                token,
                running: TaskTracker::new(),
            }),
            rx,
        )
    }
}

/// Builds the router: the RPC route plus the embedded frontend.
///
/// Every request must carry an allowed `Host` (403 otherwise). An RPC request
/// must then carry the server's bearer token and contract hash (401, 409), or
/// no bearer token and be same-origin (403). It must also be
/// `application/json` (415) of at most 64 MiB (413).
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
    Router::new()
        .route("/rpc/{cmd}", post(rpc))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .route_layer(middleware::from_fn_with_state(
            Arc::clone(&shared),
            guard::rpc,
        ))
        .fallback(assets::serve)
        .layer(middleware::from_fn_with_state(
            Arc::clone(&shared),
            guard::host,
        ))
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
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let bytes = match body {
        Ok(bytes) => bytes,
        Err(rejection) => {
            let status = rejection.status();
            let message = if status == StatusCode::PAYLOAD_TOO_LARGE {
                "the request body is over 64 MiB".to_owned()
            } else {
                format!("cannot read the request body: {rejection}")
            };
            return (status, axum::Json(BcError::Validation(message))).into_response();
        }
    };
    let running = shared.running.clone();
    let command = async move { run(&shared, &cmd, &bytes).await };
    match detached(&running, command).await {
        Ok(value) => (StatusCode::OK, axum::Json(value)).into_response(),
        Err(e) => (status_for(&e), axum::Json(e)).into_response(),
    }
}

/// Runs `command` on its own task and waits for it.
///
/// axum drops a handler whose client disconnects, which would stop an import
/// part-way. The task runs on, tracked in `running`. A panic ends the task
/// alone and becomes an error reply.
async fn detached<F>(running: &TaskTracker, command: F) -> Result<serde_json::Value, BcError>
where
    F: Future<Output = Result<serde_json::Value, BcError>> + Send + 'static,
{
    running.spawn(command).await.unwrap_or_else(|error| {
        tracing::error!(%error, "a command did not finish");
        Err(BcError::Internal(
            "the command stopped unexpectedly; the server's log says why".to_owned(),
        ))
    })
}

/// Parses the body, confines a restore, dispatches, and flags a restart.
async fn run(shared: &Shared, cmd: &str, body: &[u8]) -> Result<serde_json::Value, BcError> {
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

        let failed = detached(&running, async { panic!("invented") }).await;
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
