//! Command handler for settings.

use bc_api::Reply;

use crate::AppState;
use crate::Handle;

// MARK: Command handlers

/// Returns the current application settings as a serialisable snapshot.
///
/// Loads settings fresh from the config hierarchy on every call. This is a
/// cheap read (no I/O beyond the config file) and settings rarely change at
/// runtime, so no caching is required.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Internal`] if the configuration cannot be
/// loaded (e.g. malformed config file, out-of-range field values).
impl Handle<bc_api::commands::GetSettings> for AppState {
    async fn handle(
        &self,
        _args: bc_api::commands::NoArgs,
    ) -> Result<Reply<bc_api::SettingsInfo>, bc_api::BcError> {
        let settings =
            bc_config::Settings::load().map_err(|e| bc_api::BcError::Internal(e.to_string()))?;

        Ok(Reply::new(bc_api::SettingsInfo::from(&settings)))
    }
}
