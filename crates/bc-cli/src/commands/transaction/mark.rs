//! `transaction mark` sets the reconciliation state of transactions.

use bc_api::BcError;
use bc_api::Reconciliation;
use bc_api::Reply;
use bc_api::commands;
use serde::Serialize;

use crate::commands::import::plural;
use crate::context::AppContext;
use crate::error::CliError;
use crate::error::CliResult;
use crate::output::emit;

/// Arguments for `transaction mark`.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct Args {
    /// The state to set.
    #[arg(value_enum)]
    pub state: State,

    /// IDs of the transactions, marked in this order.
    #[arg(required = true, value_name = "ID")]
    pub ids: Vec<String>,
}

/// CLI representation of [`Reconciliation`].
#[non_exhaustive]
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub enum State {
    /// Not yet reviewed.
    Unreconciled,
    /// To be reviewed.
    Flagged,
    /// Reviewed and confirmed; refused for an unbalanced transaction.
    Reconciled,
}

impl From<State> for Reconciliation {
    #[inline]
    fn from(state: State) -> Self {
        match state {
            State::Unreconciled => Self::Unreconciled,
            State::Flagged => Self::Flagged,
            State::Reconciled => Self::Reconciled,
        }
    }
}

/// What became of each transaction, in the order given.
#[derive(Debug, Serialize)]
struct Report {
    /// The state asked for.
    reconciliation: Reconciliation,
    /// One entry per ID.
    transactions: Vec<Marked>,
}

/// What became of one transaction.
#[derive(Debug, Serialize)]
struct Marked {
    /// The ID as given.
    id: String,
    /// How it ended.
    outcome: Outcome,
}

/// How one transaction ended.
#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum Outcome {
    /// It is in the state asked for.
    Marked,
    /// It was not marked, or the command could not learn whether it was.
    Failed {
        /// Why.
        error: BcError,
    },
    /// The command stopped before it was sent.
    NotSent,
}

/// Executes `transaction mark`.
///
/// A refusal of one ID does not stop the ones after it: every mark is a write
/// of its own, and running the command again is harmless. Any other failure
/// stops the command.
///
/// # Arguments
///
/// * `ctx` - The shared application context.
/// * `args` - The parsed arguments.
///
/// # Errors
///
/// After the report, returns the error that stopped the command. If none did,
/// returns [`BcError::NotFound`] when every refused ID names nothing, or
/// [`CliError::Arg`] for any other refusal.
pub async fn execute(ctx: &AppContext, args: Args) -> CliResult<()> {
    let state = Reconciliation::from(args.state);
    let mut stopped = None;
    let mut warnings = Vec::new();
    let mut transactions = Vec::with_capacity(args.ids.len());
    for id in args.ids {
        let outcome = if stopped.is_some() {
            Outcome::NotSent
        } else {
            let call = commands::SetReconciliationArgs {
                id: id.clone(),
                reconciliation: state,
            };
            match ctx.backend.call::<commands::SetReconciliation>(call).await {
                Ok(reply) => {
                    warnings.extend(reply.warnings);
                    Outcome::Marked
                }
                Err(error) => {
                    if !matches!(error, BcError::NotFound(_) | BcError::Validation(_)) {
                        stopped = Some(error.clone());
                    }
                    Outcome::Failed { error }
                }
            }
        };
        transactions.push(Marked { id, outcome });
    }

    let mut reply = Reply::new(Report {
        reconciliation: state,
        transactions,
    });
    reply.warnings = warnings;
    emit(ctx, &reply, |report| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        for marked in &report.transactions {
            println!("{}", line(report.reconciliation, marked));
        }
    })?;
    stopped
        .map(CliError::Service)
        .or_else(|| refusals(&reply.value.transactions))
        .map_or(Ok(()), Err)
}

/// The error for the refused IDs, or `None` without any.
fn refusals(transactions: &[Marked]) -> Option<CliError> {
    let mut refused = 0_usize;
    let mut missing = Vec::new();
    for marked in transactions {
        if let Outcome::Failed { error } = &marked.outcome {
            refused = refused.saturating_add(1);
            if matches!(error, BcError::NotFound(_)) {
                missing.push(marked.id.as_str());
            }
        }
    }
    if refused == 0 {
        None
    } else if refused == missing.len() {
        // Exits 2, as for any other ID that names nothing.
        Some(CliError::Service(BcError::NotFound(missing.join(", "))))
    } else {
        Some(CliError::Arg(format!(
            "{refused} of {} not marked",
            plural(transactions.len(), "transaction")
        )))
    }
}

/// The report's line for one transaction.
fn line(state: Reconciliation, marked: &Marked) -> String {
    let id = &marked.id;
    match &marked.outcome {
        Outcome::Marked => format!("Marked {id} {}", state.label()),
        Outcome::Failed { error } => {
            format!("Not marked {id}: {}", CliError::Service(error.clone()))
        }
        Outcome::NotSent => format!("Not sent {id}"),
    }
}
