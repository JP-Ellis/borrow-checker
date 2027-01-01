//! Command handlers for transfer resolution (merge/unmerge/suggest).

use core::str::FromStr as _;

use bc_api::Reply;

use crate::AppState;
use crate::Handle;

/// Merges `absorbed` into `survivor`.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] if either id fails to parse,
/// or [`bc_api::BcError`] if the pair is not mergeable or the database
/// write fails.
impl Handle<bc_api::commands::MergeTransactions> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::MergeTransactionsArgs,
    ) -> Result<Reply<()>, bc_api::BcError> {
        let bc_api::commands::MergeTransactionsArgs {
            survivor,
            absorbed,
            flag,
        } = args;
        let survivor_id = bc_models::TransactionId::from_str(&survivor).map_err(|e| {
            bc_api::BcError::Validation(format!("invalid transaction ID '{survivor}': {e}"))
        })?;
        let absorbed_id = bc_models::TransactionId::from_str(&absorbed).map_err(|e| {
            bc_api::BcError::Validation(format!("invalid transaction ID '{absorbed}': {e}"))
        })?;
        let warned = self
            .transfers
            .merge(&survivor_id, &absorbed_id, flag)
            .await?;
        Ok(Reply::with_warnings((), &warned.warnings))
    }
}

/// Reverses the most recent merge on `transaction`, returning the restored id.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] if the id fails to parse,
/// or [`bc_api::BcError`] if no merge record exists or the database
/// write fails.
impl Handle<bc_api::commands::UnmergeTransaction> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::UnmergeTransactionArgs,
    ) -> Result<Reply<String>, bc_api::BcError> {
        let bc_api::commands::UnmergeTransactionArgs { transaction } = args;
        let tx_id = bc_models::TransactionId::from_str(&transaction).map_err(|e| {
            bc_api::BcError::Validation(format!("invalid transaction ID '{transaction}': {e}"))
        })?;
        let restored = self.transfers.unmerge(&tx_id).await?;
        Ok(Reply::new(restored.to_string()))
    }
}

/// Returns proposed transfer pairs for review.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Internal`] if the database query fails.
impl Handle<bc_api::commands::SuggestTransfers> for AppState {
    async fn handle(
        &self,
        _args: bc_api::commands::NoArgs,
    ) -> Result<Reply<Vec<bc_api::TransferSuggestion>>, bc_api::BcError> {
        let suggestions = self.transfers.suggest_transfers().await?;
        Ok(Reply::new(
            suggestions
                .iter()
                .map(bc_api::TransferSuggestion::from)
                .collect(),
        ))
    }
}
