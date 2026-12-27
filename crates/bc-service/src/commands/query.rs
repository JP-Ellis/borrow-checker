//! Command handlers for query text.

use bc_api::Reply;

use crate::AppState;
use crate::Handle;

/// Returns every fact query text resolves against, read fresh from the
/// database.
///
/// # Errors
///
/// Returns [`bc_api::BcError`] if the catalog cannot be loaded.
impl Handle<bc_api::commands::QueryCatalog> for AppState {
    async fn handle(
        &self,
        _args: bc_api::commands::NoArgs,
    ) -> Result<Reply<bc_api::QueryCatalog>, bc_api::BcError> {
        Ok(Reply::new(self.transactions.query_catalog().await?))
    }
}

/// Returns the stored values of a text metadata key that contain a needle,
/// prefix matches first, then the most used.
///
/// # Errors
///
/// Returns [`bc_api::BcError`] if the values cannot be read.
impl Handle<bc_api::commands::MetadataValues> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::MetadataValuesArgs,
    ) -> Result<Reply<Vec<bc_api::MetaValueCount>>, bc_api::BcError> {
        let bc_api::commands::MetadataValuesArgs { key, needle, limit } = args;
        let values = self
            .transactions
            .metadata_values(&key, &needle, limit)
            .await?;
        Ok(Reply::new(
            values
                .into_iter()
                .map(|(value, count)| bc_api::MetaValueCount::new(value, count))
                .collect(),
        ))
    }
}
