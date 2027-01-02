//! Arguments of the import profile, upload preview and sync commands.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize as _;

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
    /// Add the metadata keys that rows already imported state and their
    /// transactions lack. Nothing stored changes or goes.
    #[serde(default)]
    pub fill_metadata: bool,
}

/// Arguments for the `preview_upload` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct PreviewUploadArgs {
    /// The import profile's name.
    pub profile: String,
    /// The statements, in the order an upload would store them.
    pub files: Vec<StatementFile>,
}

/// Arguments for the `list_statements` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct ListStatementsArgs {
    /// The import profile's name.
    pub profile: String,
}

/// Arguments for the `remove_statement` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct RemoveStatementArgs {
    /// The import profile's name.
    pub profile: String,
    /// The file to delete, as `list_statements` names it.
    pub file_name: String,
}

/// A statement's name and content.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct StatementFile {
    /// The name an upload would store it under.
    pub file_name: String,
    /// Its bytes, as padded standard base64.
    #[serde(serialize_with = "to_base64", deserialize_with = "from_base64")]
    #[ts(type = "string")]
    pub content: Vec<u8>,
}

/// Serialises `bytes` as base64 text.
fn to_base64<S>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    serializer.serialize_str(&STANDARD.encode(bytes))
}

/// Reads bytes from base64 text.
fn from_base64<'de, D>(deserializer: D) -> Result<Vec<u8>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let text = String::deserialize(deserializer)?;
    STANDARD.decode(text).map_err(serde::de::Error::custom)
}
