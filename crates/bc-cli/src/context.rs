//! Application context: the command backend and the output mode.

use crate::backend::Backend;
use crate::remote::RemoteClient;

/// Shared application context threaded through every command handler.
#[non_exhaustive]
pub struct AppContext {
    /// Whether to emit JSON instead of human-readable output.
    pub json: bool,
    /// Runs the commands of `bc-api`.
    pub backend: Backend,
}

impl AppContext {
    /// Opens the ledger named by [`bc_config::Settings::db_path`], creating it
    /// if it does not exist.
    ///
    /// Plugins load when a command first needs one. One that does not load is
    /// logged, and the command runs without it.
    ///
    /// # Arguments
    ///
    /// * `settings` - Application settings (database path, plugin search paths).
    /// * `json` - Whether commands should emit JSON output.
    ///
    /// # Errors
    ///
    /// Returns [`bc_api::BcError::Conflict`] if a restore is still running, or
    /// pending while a server holds the database, or [`bc_api::BcError::Internal`] if that
    /// restore fails or the database cannot be opened or migrated.
    #[inline]
    pub async fn open(settings: &bc_config::Settings, json: bool) -> crate::error::CliResult<Self> {
        let state = bc_service::AppState::open_shared(settings).await?;
        Ok(Self {
            json,
            backend: Backend::Local(Box::new(state)),
        })
    }

    /// Runs commands on a server, and opens nothing on this machine.
    ///
    /// # Arguments
    ///
    /// * `client` - The client of the server.
    /// * `json` - Whether commands should emit JSON output.
    #[inline]
    #[must_use = "constructs the context without connecting to the server"]
    pub fn remote(client: RemoteClient, json: bool) -> Self {
        Self {
            json,
            backend: Backend::Remote(Box::new(client)),
        }
    }
}
