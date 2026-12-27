//! Command handlers for tag lifecycle operations.

use bc_api::Reply;

use crate::AppState;
use crate::Handle;

/// Creates a tag hierarchy from a colon-path, returning the leaf tag ID.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] for a malformed path, or
/// [`bc_api::BcError::Internal`] on a service failure.
impl Handle<bc_api::commands::CreateTag> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::CreateTagArgs,
    ) -> Result<Reply<String>, bc_api::BcError> {
        let bc_api::commands::CreateTagArgs { path } = args;
        let parsed = path
            .parse::<bc_models::TagPath>()
            .map_err(|e| bc_api::BcError::Validation(format!("invalid tag path '{path}': {e}")))?;
        let id = self
            .tags
            .create_path(&parsed)
            .await
            .map_err(|e| bc_api::BcError::Internal(e.to_string()))?;
        Ok(Reply::new(id.to_string()))
    }
}

/// Renames a tag's leaf segment.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] for a bad ID or a sibling collision,
/// [`bc_api::BcError::Internal`] on a service failure.
impl Handle<bc_api::commands::RenameTag> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::RenameTagArgs,
    ) -> Result<Reply<()>, bc_api::BcError> {
        let bc_api::commands::RenameTagArgs { id, new_name } = args;
        let tag_id = id
            .parse::<bc_models::TagId>()
            .map_err(|e| bc_api::BcError::Validation(format!("invalid tag id '{id}': {e}")))?;
        self.tags
            .rename(&tag_id, &new_name)
            .await
            .map_err(|e| bc_api::BcError::Internal(e.to_string()))
            .map(Reply::new)
    }
}

/// Deletes a tag and its subtree (cascading memberships).
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] for a bad ID, [`bc_api::BcError::Internal`]
/// on a service failure (including the tag being a budget filter).
impl Handle<bc_api::commands::DeleteTag> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::DeleteTagArgs,
    ) -> Result<Reply<()>, bc_api::BcError> {
        let bc_api::commands::DeleteTagArgs { id } = args;
        let tag_id = id
            .parse::<bc_models::TagId>()
            .map_err(|e| bc_api::BcError::Validation(format!("invalid tag id '{id}': {e}")))?;
        self.tags
            .delete(&tag_id)
            .await
            .map_err(|e| bc_api::BcError::Internal(e.to_string()))
            .map(Reply::new)
    }
}

/// Lists every tag as `(id, resolved-path)` pairs for typeahead/selection UIs.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Internal`] on a service failure.
impl Handle<bc_api::commands::ListTags> for AppState {
    async fn handle(
        &self,
        _args: bc_api::commands::NoArgs,
    ) -> Result<Reply<Vec<bc_api::TagInfo>>, bc_api::BcError> {
        let forest = self
            .tags
            .forest()
            .await
            .map_err(|e| bc_api::BcError::Internal(e.to_string()))?;
        let tags = self
            .tags
            .list()
            .await
            .map_err(|e| bc_api::BcError::Internal(e.to_string()))?;
        Ok(Reply::new(
            tags.iter()
                .filter_map(|t| {
                    forest
                        .path_of(t.id())
                        .map(|p| bc_api::TagInfo::new(t.id().to_string(), p.to_string()))
                })
                .collect(),
        ))
    }
}
