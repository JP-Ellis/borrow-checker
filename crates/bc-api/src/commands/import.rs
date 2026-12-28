//! Arguments of the import profile and sync commands.

/// Arguments for the `create_import_profile` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct CreateImportProfileArgs {
    /// Unique name for the profile.
    pub name: String,
    /// Name of the importer that reads the profile's sources, such as `csv`.
    pub importer: String,
    /// The importer's configuration: an object with at least one key.
    ///
    /// A number crosses as JSON, so one that a 64-bit integer or float cannot
    /// hold belongs in a string.
    #[ts(type = "Record<string, unknown>")]
    pub config: serde_json::Value,
}

/// Arguments for the `get_import_profile` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct GetImportProfileArgs {
    /// The profile's name.
    pub name: String,
}

/// Arguments for the `update_import_profile` command.
///
/// A field left out, or `null`, keeps its stored value.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct UpdateImportProfileArgs {
    /// The profile's current name.
    pub name: String,
    /// The name to give it.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub new_name: Option<String>,
    /// The importer to use instead.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub importer: Option<String>,
    /// The configuration that replaces the whole stored one. It takes the
    /// same values as in `create_import_profile`.
    #[serde(default)]
    #[ts(optional = nullable, type = "Record<string, unknown> | null")]
    pub config: Option<serde_json::Value>,
}

/// Arguments for the `delete_import_profile` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct DeleteImportProfileArgs {
    /// The profile's name.
    pub name: String,
}

/// Arguments for the `sync_profiles` command.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct SyncProfilesArgs {
    /// The one profile to run, by name. `None` runs every profile in name
    /// order.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub profile: Option<String>,
    /// Plan each profile and write nothing.
    pub dry_run: bool,
}
