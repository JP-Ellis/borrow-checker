//! Serving one ledger until a signal or a restore ends it.

use core::net::SocketAddr;
use core::time::Duration;
use std::sync::Arc;

use bc_api::BcError;
use jiff::Timestamp;
#[cfg(unix)]
use tokio::signal::unix::SignalKind;
#[cfg(unix)]
use tokio::signal::unix::signal;
use tokio::sync::watch;

use crate::Shared;
use crate::assets;
use crate::auth::Auth;
use crate::auth::AuthStore;
use crate::browser;
use crate::router;

/// How often expired sessions and tokens are deleted.
const PURGE_EVERY: Duration = Duration::from_hours(24);

/// How to serve, beyond the settings.
#[derive(Debug, Clone, Copy, Default)]
#[expect(
    clippy::exhaustive_structs,
    reason = "the caller sets every option, so a new one must reach it"
)]
pub struct ServeOptions {
    /// Listen address; overrides `[server] bind`.
    pub bind: Option<SocketAddr>,
    /// Whether to open the web app in a browser once the server listens.
    pub open: bool,
}

/// Why the server stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "the caller must decide its exit status for each case"
)]
pub enum ServeExit {
    /// A signal asked it to.
    Stopped,
    /// A restore is pending, which the next start applies.
    Restart,
}

/// Serves the ledger named by `settings` until Ctrl-C, SIGTERM or a restore.
///
/// It holds the database lock throughout, and finishes the commands in progress
/// before it returns.
///
/// # Arguments
///
/// * `settings` - Loaded configuration.
/// * `options` - What the command line adds to it.
///
/// # Returns
///
/// Why the server stopped.
///
/// # Errors
///
/// Returns [`BcError::Internal`] if this is a release build without the web
/// app, the ledger or sign-in does not open, the address cannot be bound or
/// serving fails.
#[inline]
pub async fn run(
    settings: &bc_config::Settings,
    options: ServeOptions,
) -> Result<ServeExit, BcError> {
    assets::require_bundle()?;
    let bind = options.bind.unwrap_or_else(|| settings.server().bind());
    // A token does not lock the server: a request without one is still answered.
    if !bind.ip().is_loopback() && settings.server().auth().is_none() {
        tracing::warn!(%bind, "listening beyond loopback, and requests need no sign-in");
    }
    let state = bc_service::AppState::open(settings).await?;
    let auth = match settings.server().auth() {
        Some(config) => Some(Auth::open(config, &settings.db_path()).await?),
        None => None,
    };
    if let Some(signing_in) = &auth {
        tokio::spawn(purge_daily(signing_in.store().clone()));
    }
    let (shared, restart) = Shared::new(
        state,
        settings.server().allowed_hosts().to_vec(),
        settings.server().token().cloned(),
        auth,
    );
    let listener = tokio::net::TcpListener::bind(bind)
        .await
        .map_err(|e| BcError::Internal(format!("cannot listen on {bind}: {e}")))?;
    // With port 0 the kernel picks the port, so report the address bound.
    let addr = listener
        .local_addr()
        .map_err(|e| BcError::Internal(format!("cannot read the address bound for {bind}: {e}")))?;
    tracing::info!(%addr, "serving");
    if options.open {
        let public = settings
            .server()
            .auth()
            .map(bc_config::ServerAuth::public_url);
        browser::open(addr, public);
    }

    // A person who approves a computer's login sees the address it asked from.
    let app = router(Arc::clone(&shared)).into_make_service_with_connect_info::<SocketAddr>();
    let served = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown(restart))
        .await;
    // A command whose client has gone holds no connection open.
    shared.running.close();
    shared.running.wait().await;
    shared.app.close().await;
    served.map_err(|e| BcError::Internal(format!("the server failed: {e}")))?;
    Ok(if *shared.restart.borrow() {
        ServeExit::Restart
    } else {
        ServeExit::Stopped
    })
}

/// Deletes expired sessions and tokens now and every day.
async fn purge_daily(store: AuthStore) -> ! {
    let mut days = tokio::time::interval(PURGE_EVERY);
    loop {
        days.tick().await;
        if let Err(error) = store.purge(Timestamp::now()).await {
            tracing::warn!(%error, "cannot delete expired sessions and tokens");
        }
    }
}

/// Resolves on Ctrl-C, SIGTERM, or the restart flag turning `true`.
async fn shutdown(mut restart: watch::Receiver<bool>) {
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        () = terminate() => {}
        _ = restart.wait_for(|&r| r) => {}
    }
}

/// Resolves on SIGTERM (Unix) or never.
async fn terminate() {
    #[cfg(unix)]
    {
        if let Ok(mut s) = signal(SignalKind::terminate()) {
            s.recv().await;
            return;
        }
    }
    std::future::pending::<()>().await;
}
