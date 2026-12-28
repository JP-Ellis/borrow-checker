//! Application context: the command backend and the output mode.

use crate::backend::Backend;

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
    /// A plugin registry that fails to initialise is logged, and the CLI runs
    /// without plugins.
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
}
