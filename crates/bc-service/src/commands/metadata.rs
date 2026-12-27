//! Command handlers for the global metadata key registry.
//!
//! Keys enter the registry implicitly, on the first write of a value under
//! them, so there is no create command here — only the three operations a user
//! performs afterwards.

use bc_api::Reply;

use crate::AppState;
use crate::Handle;

/// Parses a metadata key, naming the offending text on failure.
///
/// # Arguments
///
/// * `key` - The raw key as it arrived over the API.
///
/// # Returns
///
/// The validated, lowercased key.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] when the key breaks the charset,
/// leading-character or length rules.
fn parse_key(key: &str) -> Result<bc_models::MetaKey, bc_api::BcError> {
    bc_models::MetaKey::new(key)
        .map_err(|e| bc_api::BcError::Validation(format!("invalid metadata key '{key}': {e}")))
}

/// Lists every registered metadata key with its type, ordered by key.
///
/// The response is a whole-registry snapshot: key counts stay small. A key
/// enters on the first write of a value under it, so an ordinary transaction
/// save adds keys as readily as the two commands below.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Internal`] on a service failure.
impl Handle<bc_api::commands::ListMetadataKeys> for AppState {
    async fn handle(
        &self,
        _args: bc_api::commands::NoArgs,
    ) -> Result<Reply<Vec<bc_api::MetaKeyDefDto>>, bc_api::BcError> {
        let defs = self
            .metadata
            .list()
            .await
            .map_err(|e| bc_api::BcError::Internal(e.to_string()))?;
        Ok(Reply::new(
            defs.iter().map(bc_api::MetaKeyDefDto::from).collect(),
        ))
    }
}

/// Changes a key's registered type, returning the type it had before.
///
/// Every stored value under the key is re-asserted against the new type:
/// widening to `text` is a relabel, and narrowing flags whatever will not
/// parse. Returning the previous type spares the caller a second query.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] for a key that breaks the charset,
/// leading-character or length rules, [`bc_api::BcError::NotFound`] for a key
/// that is not registered, or [`bc_api::BcError::Internal`] on a service
/// failure.
impl Handle<bc_api::commands::RetypeMetadataKey> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::RetypeMetadataKeyArgs,
    ) -> Result<Reply<bc_api::MetaTypeDto>, bc_api::BcError> {
        let bc_api::commands::RetypeMetadataKeyArgs { key, ty } = args;
        let parsed = parse_key(&key)?;
        let report = self
            .metadata
            .retype(&parsed, bc_models::MetaType::from(ty))
            .await?;
        // The refitted and mismatched counts are not part of the API contract, so
        // they are dropped here rather than widening the command's return type.
        Ok(Reply::new(bc_api::MetaTypeDto::from(report.from)))
    }
}

/// Renames a key, carrying its entries with it.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] for a malformed name or a target
/// that is already registered, [`bc_api::BcError::NotFound`] when the source
/// key is not registered, or [`bc_api::BcError::Internal`] on a service
/// failure.
impl Handle<bc_api::commands::RenameMetadataKey> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::RenameMetadataKeyArgs,
    ) -> Result<Reply<()>, bc_api::BcError> {
        let bc_api::commands::RenameMetadataKeyArgs { from, to } = args;
        let parsed_from = parse_key(&from)?;
        let parsed_to = parse_key(&to)?;
        // The count of entries carried is not part of the API contract, so it is
        // dropped here rather than widening the command's return type.
        self.metadata.rename(&parsed_from, &parsed_to).await?;
        Ok(Reply::new(()))
    }
}
