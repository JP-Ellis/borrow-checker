//! Transaction management sub-commands: list, add, edit, mark, reverse,
//! delete, apply.

use std::collections::HashMap;

use bc_api::PostingStep;
use bc_api::commands;
use bc_service::render_leg;
use clap::Subcommand;
use rust_decimal::Decimal;

use crate::commands::colon_path;
use crate::commands::meta;
use crate::context::AppContext;
use crate::error::CliResult;
use crate::output::emit;

pub mod apply;
mod changes;
pub mod mark;
mod scope;

/// Arguments for the `transaction` subcommand.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct Args {
    /// The transaction operation to perform.
    #[command(subcommand)]
    pub command: Command,
}

/// Available transaction operations.
#[derive(Debug, Subcommand)]
#[non_exhaustive]
pub enum Command {
    /// List all transactions ordered by date descending.
    List,
    /// Record a new double-entry transaction.
    ///
    /// Flags before the first --posting describe the transaction; flags after
    /// a --posting describe that posting, until the next one.
    Add(AddArgs),
    /// Change the date, description, metadata, tags or postings of an
    /// existing transaction.
    ///
    /// Find the transaction by ID, or by --find ACCOUNT DATE [AMOUNT].
    /// Flags before the first --add, --set or --remove change the
    /// transaction; flags after one change that posting, until the next.
    /// A --set changes only what it names, and postings no flag names are
    /// kept unchanged.
    #[expect(
        rustdoc::broken_intra_doc_links,
        reason = "clap renders this doc as --help text, where [AMOUNT] marks an optional argument"
    )]
    Edit(EditArgs),
    /// Set the reconciliation state of one or more transactions.
    ///
    /// Each ID is marked on its own, and a refused one does not stop the rest.
    /// An unbalanced transaction cannot be marked reconciled. The command
    /// exits 2 when every refused ID names nothing, and 1 otherwise.
    Mark(mark::Args),
    /// Reverse a transaction by creating a new transaction with negated postings.
    Reverse {
        /// Transaction ID to reverse.
        id: String,
    },
    /// Delete a transaction.
    ///
    /// An imported transaction keeps its statement rows on record, so a
    /// re-import skips them, unless --forget-provenance is given.
    Delete {
        /// Transaction ID to delete.
        id: String,
        /// Forget the import provenance too, so a re-import recreates it.
        #[arg(long)]
        forget_provenance: bool,
    },
    /// Apply an edited working export as one import batch.
    ///
    /// Reads FILE with the beancount plugin and its handles through the
    /// sidecar beside it. A changed transaction is edited, a new one created
    /// and one marked `bc-delete: TRUE` deleted; an edited or new one ends
    /// flagged for review, unless --no-flag is given. A file naming an unknown
    /// account, tag, commodity or metadata key is refused whole and exits 5.
    /// `import discard` takes the batch back.
    ///
    /// A statement leg may move to a sub-account of its account, or be split
    /// over several, when the amounts still sum to it. Any other change to it
    /// refuses the transaction.
    Apply(apply::Args),
}

/// Arguments for `transaction add`.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct AddArgs {
    /// The transaction and posting flags, in the order written.
    #[command(flatten)]
    flags: scope::Scoped<scope::AddFlags>,
}

/// Arguments for `transaction edit`.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct EditArgs {
    /// The transaction and posting flags, in the order written.
    #[command(flatten)]
    flags: scope::Scoped<scope::EditFlags>,
}

/// Executes the `transaction` subcommand.
///
/// # Errors
///
/// Propagates any [`crate::error::CliError`] from the core engine or output layer.
#[inline]
pub async fn execute(args: Args, ctx: &AppContext) -> CliResult<()> {
    match args.command {
        Command::List => list(ctx).await,
        Command::Add(add_args) => add(ctx, add_args).await,
        Command::Edit(edit_args) => edit(ctx, edit_args).await,
        Command::Mark(mark_args) => mark::execute(ctx, mark_args).await,
        Command::Reverse { id } => reverse(ctx, id).await,
        Command::Delete {
            id,
            forget_provenance,
        } => delete(ctx, id, forget_provenance).await,
        Command::Apply(apply_args) => apply::execute(apply_args, ctx).await,
    }
}

/// Lists all transactions, newest first.
async fn list(ctx: &AppContext) -> CliResult<()> {
    let mut reply = ctx
        .backend
        .call::<commands::SearchTransactions>(commands::SearchTransactionsArgs {
            filter: bc_api::Filter::default(),
        })
        .await?;
    sort_newest_first(&mut reply.value);
    let paths = if ctx.json {
        HashMap::new()
    } else {
        metadata_paths(ctx, &reply.value).await?
    };

    emit(ctx, &reply, |found| {
        if found.is_empty() {
            #[expect(clippy::print_stdout, reason = "CLI output")]
            {
                println!("No transactions.");
            }
            return;
        }
        let rows: Vec<Vec<String>> = found
            .iter()
            .map(|matched| list_row(&matched.transaction, &paths))
            .collect();
        crate::output::print_table(&["ID", "DATE", "DESCRIPTION", "AMOUNTS", "META"], &rows);
    })
}

/// Sorts transactions by date, newest first.
///
/// IDs sort by creation, so the latest entry of a day comes first.
///
/// # Arguments
///
/// * `found` - The transactions to sort in place.
pub(crate) fn sort_newest_first(found: &mut [bc_api::FilteredTransaction]) {
    found.sort_by(|a, b| {
        let newer = b.transaction.date.cmp(&a.transaction.date);
        newer.then_with(|| b.transaction.id.cmp(&a.transaction.id))
    });
}

/// Returns the colon path of every account by ID, or nothing when no
/// transaction carries an account-valued entry to name.
async fn metadata_paths(
    ctx: &AppContext,
    found: &[bc_api::FilteredTransaction],
) -> CliResult<HashMap<String, String>> {
    let names_an_account = found
        .iter()
        .flat_map(|matched| &matched.transaction.metadata)
        .any(|entry| matches!(entry.value, bc_api::MetaValueDto::Account(_)));
    if !names_an_account {
        return Ok(HashMap::new());
    }
    let accounts = ctx
        .backend
        .call::<commands::ListAccountDetails>(commands::NoArgs {})
        .await?;
    Ok(accounts
        .value
        .into_iter()
        .map(|account| (account.id, colon_path(&account.path)))
        .collect())
}

/// Builds the table row of one transaction.
fn list_row(tx: &bc_api::Transaction, paths: &HashMap<String, String>) -> Vec<String> {
    let stored: Vec<_> = tx
        .postings
        .iter()
        .filter_map(|p| Some((p, p.amount.stored()?)))
        .collect();
    // The column names what the transaction moved: the positive legs, plus any
    // leg whose cost or price would otherwise be seen only in `--json`, such as
    // a sale. When no leg is either, it names them all.
    let (moved, rest): (Vec<_>, Vec<_>) = stored.into_iter().partition(|(p, amount)| {
        p.cost.is_some() || p.price.is_some() || amount.value > Decimal::ZERO
    });
    let shown = if moved.is_empty() { rest } else { moved };
    let amounts: Vec<String> = shown
        .into_iter()
        .map(|(p, amount)| render_leg(amount, p.cost.as_ref(), p.price.as_ref()))
        .collect();
    let description = tx
        .metadata
        .iter()
        .find(|entry| entry.key == "payee")
        .map_or_else(
            || tx.description.clone(),
            |entry| {
                let flag = if entry.mismatched { "!" } else { "" };
                let payee = meta::value_text(&entry.value, &HashMap::new());
                format!("{flag}{payee}: {}", tx.description)
            },
        );
    let metadata: Vec<String> = tx
        .metadata
        .iter()
        .map(|entry| meta::render_entry(entry, paths))
        .collect();
    vec![
        tx.id.clone(),
        tx.date.to_string(),
        description,
        amounts.join(", "),
        metadata.join(", "),
    ]
}

/// Records a new double-entry transaction.
///
/// Checks the flags' grammar only. The service looks up what they name.
async fn add(ctx: &AppContext, args: AddArgs) -> CliResult<()> {
    let plan = scope::fold(&args.flags.written, scope::Command::Add)?;
    if plan.scopes.len() < 2 {
        return Err(crate::error::CliError::Arg(
            "at least two --posting arguments are required".into(),
        ));
    }
    let tx = changes::Changes::from_written(&plan.transaction, "the transaction")?;
    let (Some(date), Some(description)) = (tx.date, tx.description) else {
        return Err(crate::error::CliError::Arg(
            "--date and --description are required".into(),
        ));
    };
    let mut postings = Vec::with_capacity(plan.scopes.len());
    for scope in &plan.scopes {
        let typed = changes::Changes::from_written(&scope.modifiers, &scope.label)?;
        // `add` opens only new legs; `Opener` is shared with `edit`.
        if let scope::Opener::New { account, amount } = &scope.opener {
            postings.push(new_leg(&scope.label, account, amount.as_ref(), typed)?);
        }
    }

    let reply = ctx
        .backend
        .call::<commands::RecordTransaction>(commands::RecordTransactionArgs {
            date,
            description,
            metadata: changes::typed_meta(tx.meta),
            tags: tx.tags,
            postings,
        })
        .await?;
    emit(ctx, &reply, |recorded| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Created transaction: {}", recorded.transaction.id);
        }
    })
}

/// Builds the posting an opener and its modifiers describe.
///
/// # Arguments
///
/// * `label` - The opener as typed, for messages.
/// * `account` - The account as typed.
/// * `written` - The amount and commodity, `None` when the leg is elided.
/// * `typed` - The leg's modifiers.
///
/// # Errors
///
/// Returns [`crate::error::CliError::Arg`], prefixed with `label`, when the
/// amount is malformed or a lot date or label has no cost.
fn new_leg(
    label: &str,
    account: &str,
    written: Option<&[String; 2]>,
    typed: changes::Changes,
) -> CliResult<bc_api::PostingDraft> {
    let amount = written
        .map(|[value, code]| changes::amount_of(value, code))
        .transpose()
        .map_err(|e| crate::error::CliError::Arg(format!("{label}: {e}")))?;
    changes::draft(account, amount.as_ref(), typed, label)
}

/// Builds the change one posting scope of `edit` asks for.
///
/// # Errors
///
/// Returns [`crate::error::CliError::Arg`], prefixed with the scope label, for
/// a malformed value, a `--set` that changes nothing, or a new leg whose lot
/// date or label has no cost.
fn posting_step(scope: &scope::Scope) -> CliResult<PostingStep> {
    let label = &scope.label;
    let typed = changes::Changes::from_written(&scope.modifiers, label)?;
    Ok(match &scope.opener {
        scope::Opener::New { account, amount } => PostingStep::Add {
            posting: new_leg(label, account, amount.as_ref(), typed)?,
        },
        scope::Opener::Set(_) if typed.is_empty() => {
            return Err(crate::error::CliError::Arg(format!(
                "{label}: nothing to change; name what changes after it"
            )));
        }
        scope::Opener::Set(tokens) => PostingStep::Set {
            posting: changes::selector(tokens, label)?,
            changes: typed.into_posting(),
        },
        scope::Opener::Remove(tokens) => PostingStep::Remove {
            posting: changes::selector(tokens, label)?,
        },
    })
}

/// Changes the date, description, metadata, tags or postings of an existing
/// transaction.
///
/// Checks the flags' grammar only. The service finds the transaction and looks
/// up what the flags name.
async fn edit(ctx: &AppContext, args: EditArgs) -> CliResult<()> {
    let plan = scope::fold(&args.flags.written, scope::Command::Edit)?;
    let changes = changes::Changes::from_written(&plan.transaction, "the transaction")?;
    if plan.scopes.is_empty() && changes.is_empty() {
        return Err(crate::error::CliError::Arg(
            "nothing to edit: give --add, --set, --remove, or a transaction flag".into(),
        ));
    }
    let postings = plan
        .scopes
        .iter()
        .map(posting_step)
        .collect::<CliResult<Vec<_>>>()?;
    let reply = ctx
        .backend
        .call::<commands::AmendTransaction>(commands::AmendTransactionArgs {
            target: changes::target(plan.id, plan.find.as_deref())?,
            changes: changes.into_transaction(),
            postings,
        })
        .await?;
    emit(ctx, &reply, |amended| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Edited transaction: {}", amended.transaction.id);
        }
    })
}

/// Reverses a transaction by ID, creating a new transaction with negated postings.
async fn reverse(ctx: &AppContext, id: String) -> CliResult<()> {
    let args = commands::ReverseTransactionArgs { id: id.clone() };
    let reply = ctx
        .backend
        .call::<commands::ReverseTransaction>(args)
        .await?;
    emit(ctx, &reply, |reversal_id| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Reversed transaction: {id}");
            println!("Reversal transaction: {reversal_id}");
        }
    })
}

/// Deletes a transaction by ID.
async fn delete(ctx: &AppContext, id: String, forget_provenance: bool) -> CliResult<()> {
    let args = commands::DeleteTransactionArgs {
        id: id.clone(),
        forget_provenance,
    };
    let reply = ctx
        .backend
        .call::<commands::DeleteTransaction>(args)
        .await?;
    emit(ctx, &reply, |outcome| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Deleted transaction: {id}");
            match outcome.reversals_deleted {
                0 => {}
                1 => println!("Also deleted its reversal."),
                n => println!("Also deleted {n} reversals."),
            }
            if outcome.references_kept > 0 {
                let kept = usize::try_from(outcome.references_kept).unwrap_or(usize::MAX);
                println!(
                    "A re-import will skip it ({}).",
                    super::import::plural(kept, "imported leg"),
                );
                println!(
                    "To let a re-import recreate it: borrow-checker import rejected release {id}"
                );
            } else if outcome.references_forgotten > 0 {
                println!("A re-import will recreate it.");
            }
        }
    })
}
