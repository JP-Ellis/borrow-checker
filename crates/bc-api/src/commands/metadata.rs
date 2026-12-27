//! Arguments of the metadata key commands.

/// Arguments for the `register_metadata_key` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct RegisterMetadataKeyArgs {
    /// The key to register.
    pub key: String,
    /// The type to give it when it is not registered yet.
    pub ty: crate::MetaTypeDto,
}

/// Arguments for the `delete_metadata_key` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct DeleteMetadataKeyArgs {
    /// The key to delete.
    pub key: String,
    /// Delete the entries stored under it too, rather than refusing.
    pub force: bool,
}
