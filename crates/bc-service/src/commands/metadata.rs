//! Command handlers for the global metadata key registry.
//!
//! A key enters the registry on the first write of a value under it, or through
//! `register_metadata_key`.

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
/// save adds keys as readily as the commands below.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Internal`] on a service failure.
impl Handle<bc_api::commands::ListMetadataKeys> for AppState {
    async fn handle(
        &self,
        _args: bc_api::commands::NoArgs,
    ) -> Result<Reply<Vec<bc_api::MetaKeyDefDto>>, bc_api::BcError> {
        let defs = self.metadata.list().await?;
        Ok(Reply::new(
            defs.iter().map(bc_api::MetaKeyDefDto::from).collect(),
        ))
    }
}

/// Counts the entries stored under every registered key, ordered by key.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Internal`] on a service failure.
impl Handle<bc_api::commands::MetadataUsage> for AppState {
    async fn handle(
        &self,
        _args: bc_api::commands::NoArgs,
    ) -> Result<Reply<Vec<bc_api::MetadataKeyUsage>>, bc_api::BcError> {
        let usage = self.metadata.usage_all().await?;
        Ok(Reply::new(
            usage.iter().map(bc_api::MetadataKeyUsage::from).collect(),
        ))
    }
}

/// Registers a key with a type, or reports the type it already holds.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] for a malformed key, or
/// [`bc_api::BcError::Internal`] on a service failure.
impl Handle<bc_api::commands::RegisterMetadataKey> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::RegisterMetadataKeyArgs,
    ) -> Result<Reply<bc_api::RegisteredKey>, bc_api::BcError> {
        let bc_api::commands::RegisterMetadataKeyArgs { key, ty } = args;
        let parsed = parse_key(&key)?;
        let report = self.metadata.register(&parsed, ty.into()).await?;
        Ok(Reply::new(bc_api::RegisteredKey::new(
            parsed.as_str(),
            report.ty.into(),
            report.created,
        )))
    }
}

/// Changes a key's registered type, returning the type it had before and how
/// its entries landed.
///
/// Every stored value under the key is re-asserted against the new type:
/// widening to `text` is a relabel, and narrowing flags whatever will not
/// parse.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] for a malformed key,
/// [`bc_api::BcError::NotFound`] for a key that is not registered, or
/// [`bc_api::BcError::Internal`] on a service failure.
impl Handle<bc_api::commands::RetypeMetadataKey> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::RetypeMetadataKeyArgs,
    ) -> Result<Reply<bc_api::RetypeCounts>, bc_api::BcError> {
        let bc_api::commands::RetypeMetadataKeyArgs { key, ty } = args;
        let report = self.metadata.retype(&parse_key(&key)?, ty.into()).await?;
        Ok(Reply::new(report.into()))
    }
}

/// Renames a key, returning how many entries moved with it.
///
/// A rename to the key's own name moves nothing and returns zero.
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
    ) -> Result<Reply<u64>, bc_api::BcError> {
        let bc_api::commands::RenameMetadataKeyArgs { from, to } = args;
        let carried = self
            .metadata
            .rename(&parse_key(&from)?, &parse_key(&to)?)
            .await?;
        Ok(Reply::new(carried))
    }
}

/// Deletes a key, returning the entries removed with it.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] for a malformed key, or for a key
/// that still has entries when `force` is unset,
/// [`bc_api::BcError::NotFound`] when the key is not registered, or
/// [`bc_api::BcError::Internal`] on a service failure.
impl Handle<bc_api::commands::DeleteMetadataKey> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::DeleteMetadataKeyArgs,
    ) -> Result<Reply<bc_api::MetadataUsage>, bc_api::BcError> {
        let bc_api::commands::DeleteMetadataKeyArgs { key, force } = args;
        let mode = if force {
            bc_core::Deletion::Cascade
        } else {
            bc_core::Deletion::IfUnused
        };
        let removed = self
            .metadata
            .delete(&parse_key(&key)?, mode)
            .await
            .map_err(|e| {
                // The refusal reads as a whole message without its kind.
                if let bc_core::BcError::InvalidInput(refusal) = e {
                    bc_api::BcError::Validation(refusal)
                } else {
                    e.into()
                }
            })?;
        Ok(Reply::new((&removed).into()))
    }
}
