//! `transaction apply`: applies an edited working export as one import batch.
//!
//! The file and the sidecar written beside it are read here and applied by the
//! command layer. `import discard` takes the batch back.

use std::path::Path;
use std::path::PathBuf;

use bc_api::ApplyAction;
use bc_api::ApplyLine;
use bc_api::ApplyReport;
use bc_api::commands;

use crate::commands::export::sidecar_path;
use crate::context::AppContext;
use crate::error::CliError;
use crate::error::CliResult;

// MARK: Arguments

/// Arguments for `transaction apply`.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct Args {
    /// The edited working export, with its `.bc.json` sidecar beside it.
    #[arg(value_name = "FILE")]
    pub file: PathBuf,

    /// Report what apply would do, without writing anything or taking a
    /// backup.
    #[arg(long)]
    pub dry_run: bool,

    /// Leave the review state of each edited transaction as it is, and create
    /// new ones unreconciled.
    #[arg(long)]
    pub no_flag: bool,
}

// MARK: Execution

/// Executes `transaction apply`.
///
/// Prints one line per transaction in the file, then the totals, and each
/// warning on stderr. A real run ends with the batch to discard. A refused
/// transaction leaves the exit code at 0.
///
/// # Arguments
///
/// * `args` - The file, whether to write and whether to flag.
/// * `ctx` - The shared application context.
///
/// # Errors
///
/// Returns [`CliError::Arg`] when FILE or its sidecar is missing or cannot be
/// read, and [`CliError::Preflight`] after printing every problem when the
/// file is refused whole. Returns [`CliError::Service`] for a sidecar apply
/// cannot use, and on any other failure; one that stops the run part-way names
/// the batch it left open.
#[inline]
pub async fn execute(args: Args, ctx: &AppContext) -> CliResult<()> {
    if !args.file.is_file() {
        return Err(CliError::Arg(format!("no file at {}", args.file.display())));
    }
    let beside = sidecar_path(&args.file);
    if !beside.is_file() {
        return Err(CliError::Arg(format!(
            "no sidecar at {}; export with --level working first",
            beside.display()
        )));
    }
    let sidecar = std::fs::read_to_string(&beside)
        .map_err(|e| CliError::Arg(format!("cannot read {}: {e}", beside.display())))?;
    let file_name = args
        .file
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let contents = match String::from_utf8(read(&args.file)?) {
        Ok(contents) => contents,
        Err(e) => return Err(refuse(&format!("{file_name} is not valid UTF-8: {e}"))),
    };

    let dry_run = args.dry_run;
    let reply = ctx
        .backend
        .call::<commands::ApplyTransactions>(commands::ApplyTransactionsArgs {
            file_name,
            contents,
            sidecar,
            dry_run,
            flag: !args.no_flag,
        })
        .await
        .map_err(|error| {
            if let bc_api::BcError::Preflight(ref problems) = error {
                refuse(problems)
            } else {
                error.into()
            }
        })?;
    crate::output::emit(ctx, &reply, |report| print(report, dry_run))
}

/// Reads the file at `path`.
///
/// # Errors
///
/// Returns [`CliError::Arg`] naming the file if it cannot be read.
fn read(path: &Path) -> CliResult<Vec<u8>> {
    std::fs::read(path).map_err(|e| CliError::Arg(format!("cannot read {}: {e}", path.display())))
}

/// Prints the problems refusing the file, one per line, and returns the error
/// to exit with.
fn refuse(problems: &str) -> CliError {
    #[expect(clippy::print_stdout, reason = "CLI output")]
    {
        println!("{problems}");
    }
    let count = match problems.lines().count() {
        1 => "1 problem".to_owned(),
        count => format!("{count} problems"),
    };
    CliError::Preflight(format!("{count} refused the file; nothing was written"))
}

/// Prints a line per transaction, the totals and the batch.
fn print(report: &ApplyReport, dry_run: bool) {
    let totals = &report.totals;
    #[expect(clippy::print_stdout, reason = "CLI output")]
    {
        for line in &report.lines {
            println!("{}", describe(line));
        }
        if dry_run {
            println!(
                "dry run: {} edit, {} create, {} delete, {} skip, {} refused; nothing was written",
                totals.edited, totals.created, totals.deleted, totals.skipped, totals.refused
            );
            return;
        }
        println!(
            "applied: {} edited, {} created, {} deleted, {} skipped, {} refused",
            totals.edited, totals.created, totals.deleted, totals.skipped, totals.refused
        );
        if let Some(ref id) = report.batch_id {
            println!("batch {id}");
            println!("undo with: borrow-checker import discard {id}");
        } else {
            println!("nothing to write; no batch opened");
        }
    }
}

/// Formats a line as `action  handle  date description  reason`.
fn describe(line: &ApplyLine) -> String {
    let word = match line.action {
        ApplyAction::Edit => "edit",
        ApplyAction::Create => "create",
        ApplyAction::Delete => "delete",
        ApplyAction::Skip => "skip",
        ApplyAction::Refused => "refused",
        _ => "other",
    };
    let handle = line.handle.as_deref().unwrap_or("-");
    let mut text = format!("{word:<7}  {handle}  {} {}", line.date, line.description);
    if let Some(ref reason) = line.reason {
        text.push_str("  ");
        text.push_str(reason);
    }
    text
}
