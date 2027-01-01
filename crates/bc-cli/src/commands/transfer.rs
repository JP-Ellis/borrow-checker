//! Transfer resolution sub-commands: merge, unmerge, suggest.

use bc_api::commands;

use crate::context::AppContext;
use crate::error::CliResult;
use crate::output::emit;

/// Arguments for `merge`.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct MergeArgs {
    /// The surviving transaction ID (keeps its ID and user fields).
    pub survivor: String,
    /// The transaction to fuse into the survivor.
    pub absorbed: String,
    /// Mark the merged transaction as flagged, for review.
    #[arg(long)]
    pub flag: bool,
}

/// Arguments for `unmerge`.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct UnmergeArgs {
    /// The transaction whose most recent merge is reversed.
    pub transaction: String,
}

/// Arguments for `suggest-transfers`.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct SuggestArgs;

/// Executes `merge`.
///
/// # Errors
///
/// Returns [`crate::error::CliError`] if an ID is invalid or the merge is rejected.
#[inline]
pub async fn merge(args: MergeArgs, ctx: &AppContext) -> CliResult<()> {
    let MergeArgs {
        survivor,
        absorbed,
        flag,
    } = args;
    let reply = ctx
        .backend
        .call::<commands::MergeTransactions>(commands::MergeTransactionsArgs {
            survivor: survivor.clone(),
            absorbed: absorbed.clone(),
            flag,
        })
        .await?;
    emit(ctx, &reply, |&()| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Merged {absorbed} into {survivor}.");
        }
    })
}

/// Executes `unmerge`.
///
/// # Errors
///
/// Returns [`crate::error::CliError`] if the ID is invalid or there is no merge to reverse.
#[inline]
pub async fn unmerge(args: UnmergeArgs, ctx: &AppContext) -> CliResult<()> {
    let UnmergeArgs { transaction } = args;
    let reply = ctx
        .backend
        .call::<commands::UnmergeTransaction>(commands::UnmergeTransactionArgs {
            transaction: transaction.clone(),
        })
        .await?;
    emit(ctx, &reply, |restored| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Unmerged {transaction}; restored {restored}.");
        }
    })
}

/// Executes `suggest-transfers`.
///
/// # Errors
///
/// Returns [`crate::error::CliError`] on a query failure.
#[inline]
pub async fn suggest(_args: SuggestArgs, ctx: &AppContext) -> CliResult<()> {
    let reply = ctx
        .backend
        .call::<commands::SuggestTransfers>(commands::NoArgs {})
        .await?;
    emit(ctx, &reply, |suggestions| {
        if suggestions.is_empty() {
            #[expect(clippy::print_stdout, reason = "CLI output")]
            {
                println!("No transfer suggestions.");
            }
            return;
        }
        let rows: Vec<Vec<String>> = suggestions
            .iter()
            .map(|s| {
                vec![
                    s.debit.clone(),
                    s.credit.clone(),
                    format!("{} {}", s.amount.value, s.amount.currency_code),
                    s.date_debit.clone(),
                    s.date_credit.clone(),
                ]
            })
            .collect();
        crate::output::print_table(
            &["DEBIT", "CREDIT", "AMOUNT", "DATE(DEBIT)", "DATE(CREDIT)"],
            &rows,
        );
    })
}
