//! Command handler for settings.
#![expect(
    clippy::module_name_repetitions,
    reason = "command names are the API contract"
)]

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
pub fn get_settings() -> Result<bc_api::SettingsInfo, bc_api::BcError> {
    let settings =
        bc_config::Settings::load().map_err(|e| bc_api::BcError::Internal(e.to_string()))?;

    Ok(bc_api::SettingsInfo::from(&settings))
}
