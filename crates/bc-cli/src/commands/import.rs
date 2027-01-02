//! Import sub-command.

mod upload;

use std::collections::BTreeMap;

use bc_api::commands;

use crate::backend::SERVER_PATH;
use crate::commands::sync::exit_error;
use crate::context::AppContext;
use crate::error::CliError;
use crate::error::CliResult;
use crate::output::emit;

/// Arguments for the `import` subcommand.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct Args {
    /// The import operation to perform.
    #[command(subcommand)]
    pub command: Command,
}

/// Available import operations.
#[derive(Debug, clap::Subcommand)]
#[non_exhaustive]
pub enum Command {
    /// Run an import using a named profile.
    ///
    /// A run that cannot read or parse one of the profile's source files
    /// imports the files that parsed, names the one that did not, and exits 5.
    Run(RunArgs),
    /// Store statement files where an import profile reads them.
    ///
    /// The next `import run` or `sync` of the profile imports them. A file that
    /// is already there is accepted, and a different file is never replaced. If
    /// a file is refused, the others are still stored and the command exits 5.
    /// Check new files with `--dry-run` first.
    Upload(upload::Args),
    /// List the statement files an import profile reads.
    Files(FilesArgs),
    /// Delete a statement file that an import profile reads.
    ///
    /// The ledger does not change. A file is refused while the ledger holds
    /// postings that no other file accounts for. Discard the import that added
    /// them first.
    Remove(RemoveArgs),
    /// List import runs, newest first.
    List,
    /// Discard an import run, undoing what it created.
    Discard(DiscardArgs),
    /// List statement rows you deleted, which re-imports skip.
    Rejected(RejectedArgs),
}

/// Arguments for `import run`.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct RunArgs {
    /// Name of the import profile to use.
    #[arg(long, value_name = "NAME")]
    pub profile: String,

    /// Report what the import would do, without writing anything.
    ///
    /// Resolves exactly as a real run does and prints the same decisions, but
    /// opens no batch, creates no tags and persists no postings. Takes no
    /// pre-import snapshot: there is nothing to snapshot before. Exits 1 when
    /// the plan has a blocker, as `sync --dry-run` does.
    #[arg(long)]
    pub dry_run: bool,

    /// Also add missing metadata to transactions imported earlier.
    ///
    /// Use it after you map another column to a metadata key. It adds each key
    /// that a row states and its transaction or posting lacks. It never
    /// changes or removes an entry, and touches nothing but metadata. A key
    /// you deleted comes back. Identical rows with different values are
    /// skipped, and so is the absorbed side of a merge. `import discard` of
    /// the run removes what it added. It keeps an entry that was changed or
    /// typed again since, or that a merge joined with an equal one.
    #[arg(long)]
    pub fill_metadata: bool,
}

/// Executes the `import` subcommand.
///
/// # Arguments
///
/// * `args` - The parsed arguments, naming the operation.
/// * `ctx` - The shared application context.
///
/// # Errors
///
/// Returns [`CliError`] if the chosen operation fails.
#[inline]
pub async fn execute(args: Args, ctx: &AppContext) -> CliResult<()> {
    match args.command {
        Command::Run(run) => execute_run(run, ctx).await,
        Command::Upload(upload) => upload::execute(upload, ctx).await,
        Command::Files(files) => execute_files(files, ctx).await,
        Command::Remove(remove) => execute_remove(remove, ctx).await,
        Command::List => execute_list(ctx).await,
        Command::Discard(discard) => execute_discard(discard, ctx).await,
        Command::Rejected(rejected) => execute_rejected(rejected, ctx).await,
    }
}

/// Executes the `import run` subcommand.
///
/// # Arguments
///
/// * `args` - The parsed arguments, naming the profile.
/// * `ctx` - The shared application context.
///
/// # Errors
///
/// Returns [`CliError`] if no profile has the name or the snapshot cannot be
/// written. After the report it returns what [`exit_error`] makes of the run.
async fn execute_run(args: RunArgs, ctx: &AppContext) -> CliResult<()> {
    let reply = ctx
        .backend
        .call::<commands::SyncProfiles>(commands::SyncProfilesArgs {
            profile: Some(args.profile),
            dry_run: args.dry_run,
            fill_metadata: args.fill_metadata,
        })
        .await?;
    emit(ctx, &reply, |report| {
        for run in &report.profiles {
            print_run(run);
        }
    })?;
    exit_error(&reply.value, true).map_or(Ok(()), Err)
}

/// Prints one profile's run.
///
/// A failure's message is the command's own error, so only the batch that a
/// stopped run left open prints here, to stderr.
fn print_run(run: &bc_api::ProfileRun) {
    let text = match &run.outcome {
        bc_api::ProfileOutcome::Planned { preview, .. } => render_plan(preview, &run.importer),
        bc_api::ProfileOutcome::Committed { result, warnings } => render_result(result, warnings),
        bc_api::ProfileOutcome::Failed { failure } => {
            if let Some(batch) = &failure.batch_id {
                #[expect(clippy::print_stderr, reason = "CLI output")]
                {
                    eprintln!("{}", batch_left_open(batch));
                }
            }
            return;
        }
        _ => return,
    };
    #[expect(clippy::print_stdout, reason = "CLI output")]
    {
        print!("{text}");
    }
}

/// Arguments for `import files`.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct FilesArgs {
    /// Name of the import profile that reads the files.
    #[arg(long, value_name = "NAME")]
    pub profile: String,
}

/// Arguments for `import remove`.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct RemoveArgs {
    /// Name of the import profile that reads the file.
    #[arg(long, value_name = "NAME")]
    pub profile: String,

    /// The file to delete, as `import files` names it.
    #[arg(value_name = "FILE")]
    pub file: String,
}

/// Executes `import files`.
///
/// # Arguments
///
/// * `args` - The parsed arguments, naming the profile.
/// * `ctx` - The shared application context.
///
/// # Errors
///
/// Returns [`CliError`] if no profile has the name or its directory cannot be
/// read.
async fn execute_files(args: FilesArgs, ctx: &AppContext) -> CliResult<()> {
    let profile = args.profile.clone();
    let reply = ctx
        .backend
        .call::<commands::ListStatements>(commands::ListStatementsArgs {
            profile: args.profile,
        })
        .await?;
    emit(ctx, &reply, |files| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        if files.is_empty() {
            println!("Profile '{profile}' has no statement files.");
        } else {
            println!("{:>12}  FILE", "BYTES");
            for file in files {
                println!("{:>12}  {}", file.bytes, file.file_name);
            }
        }
    })
}

/// Executes `import remove`.
///
/// # Arguments
///
/// * `args` - The parsed arguments, naming the profile and the file.
/// * `ctx` - The shared application context.
///
/// # Errors
///
/// Returns [`CliError`] if the profile or the file does not exist, the ledger
/// holds postings that only the file accounts for, or the delete fails.
async fn execute_remove(args: RemoveArgs, ctx: &AppContext) -> CliResult<()> {
    let RemoveArgs { profile, file } = args;
    let reply = ctx
        .backend
        .call::<commands::RemoveStatement>(commands::RemoveStatementArgs {
            profile: profile.clone(),
            file_name: file.clone(),
        })
        .await?;
    emit(ctx, &reply, |&()| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Removed '{file}' from profile '{profile}'.");
        }
    })
}

/// Names the batch a stopped run left open, and the command that undoes it.
pub(crate) fn batch_left_open(batch: &str) -> String {
    format!("batch {batch} left open; `import discard {batch}` undoes it")
}

/// Executes `import list`.
///
/// # Arguments
///
/// * `ctx` - The shared application context.
///
/// # Errors
///
/// Returns [`CliError`] if the batches cannot be read.
async fn execute_list(ctx: &AppContext) -> CliResult<()> {
    let reply = ctx
        .backend
        .call::<commands::ListImportBatches>(commands::NoArgs {})
        .await?;
    emit(ctx, &reply, |batches| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            print!("{}", render_list(batches));
        }
    })
}

/// Arguments for `import discard`.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct DiscardArgs {
    /// ID of the batch to discard, as shown by `import list`.
    #[arg(value_name = "BATCH_ID")]
    pub batch: String,
}

/// Executes `import discard`.
///
/// # Arguments
///
/// * `args` - The parsed arguments, naming the batch.
/// * `ctx` - The shared application context.
///
/// # Errors
///
/// Returns [`CliError`] if the ID is malformed, the batch does not exist or
/// has already been discarded, a later batch built on it (the refusal names
/// the batches to discard first), or the snapshot cannot be written.
async fn execute_discard(args: DiscardArgs, ctx: &AppContext) -> CliResult<()> {
    // Read before the discard, so that a failure to read cannot make a
    // finished discard look like a failed one.
    let batches = ctx
        .backend
        .call::<commands::ListImportBatches>(commands::NoArgs {})
        .await?
        .value;
    let title = batches
        .iter()
        .find(|batch| batch.id == args.batch)
        .map_or_else(|| args.batch.clone(), batch_title);
    let batch = || commands::BatchArgs {
        batch: args.batch.clone(),
    };

    let error = match ctx.backend.call::<commands::DiscardBatch>(batch()).await {
        Ok(reply) => {
            emit(ctx, &reply, |discard| {
                #[expect(clippy::print_stdout, reason = "CLI output")]
                {
                    print!("{}", render_discard(discard, &title));
                }
            })?;
            if reply.value.snapshot.is_some() {
                ctx.backend.note_if_remote(SERVER_PATH);
            }
            return Ok(());
        }
        Err(error) => error,
    };
    if matches!(error, bc_api::BcError::Conflict(_))
        && let bc_api::DiscardPreview::Blocked { dependants } = ctx
            .backend
            .call::<commands::PreviewDiscard>(batch())
            .await?
            .value
    {
        return Err(CliError::Arg(render_blocked(&title, &dependants)));
    }
    Err(error.into())
}

/// Names a batch by its ID, importer and start time.
fn batch_title(batch: &bc_api::ImportBatchInfo) -> String {
    format!("{} ({}, {})", batch.id, batch.importer, batch.started_at)
}

/// Renders the refusal for a batch later runs built on: the batch, then the
/// runs to discard first, newest first, each with what it added.
///
/// # Arguments
///
/// * `title` - The refused batch, as [`batch_title`] names it.
/// * `dependants` - The batches that built on it, newest first.
///
/// # Returns
///
/// The diagnostic, without a trailing newline.
fn render_blocked(title: &str, dependants: &[bc_api::DiscardDependant]) -> String {
    let (noun, closing) = if dependants.len() == 1 {
        ("a later batch", "Discard it first.")
    } else {
        ("later batches", "Discard them first, in that order.")
    };
    let mut lines: Vec<String> = vec![format!(
        "cannot discard batch {title}: {noun} built on its transactions"
    )];
    for dependant in dependants {
        let mut parts: Vec<String> = Vec::new();
        if dependant.postings > 0 {
            parts.push(format!(
                "{} on {}",
                plural(dependant.postings, "posting"),
                plural(dependant.transactions, "transaction"),
            ));
        }
        if dependant.edited > 0 || parts.is_empty() {
            parts.push(format!(
                "{} edited or deleted",
                plural(dependant.edited, "transaction")
            ));
        }
        let built = parts.join("; ");
        lines.push(format!(
            "  {} ({}, {}) — {built}",
            dependant.batch_id, dependant.importer, dependant.started_at,
        ));
    }
    lines.push(closing.to_owned());
    lines.join("\n")
}

/// Renders the human-readable discard report.
///
/// The header and the totals line always print. The lines after those are
/// warnings, about the user's own work the discard destroyed or what it touched
/// beyond the batch, and each prints only when its own count is non-zero. None
/// of them stops the discard. The snapshot path, when one was taken, closes the
/// report.
///
/// # Arguments
///
/// * `discard` - What the discard removed.
/// * `title` - The batch, as [`batch_title`] names it.
///
/// # Returns
///
/// The report, newline-terminated.
#[expect(
    clippy::too_many_lines,
    reason = "a flat run of independent conditional report lines"
)]
fn render_discard(discard: &bc_api::DiscardInfo, title: &str) -> String {
    let outcome = &discard.counts;
    let mut lines: Vec<String> = vec![
        format!("Discarded batch {title}."),
        format!(
            "  {} removed, {} removed",
            plural(outcome.removed_postings, "posting"),
            plural(outcome.removed_transactions, "transaction"),
        ),
    ];

    if outcome.edited_postings > 0 {
        lines.push(format!(
            "  {} of them you had edited since the import",
            outcome.edited_postings,
        ));
    }
    if outcome.reconciled_postings > 0 {
        lines.push(format!(
            "  {} of them sat in reconciled transactions",
            outcome.reconciled_postings,
        ));
    }
    if outcome.flagged_postings > 0 {
        lines.push(format!(
            "  {} of them sat in flagged transactions",
            outcome.flagged_postings,
        ));
    }
    if outcome.detached_adopted > 0 {
        lines.push(format!(
            "  {} kept — their provenance was adopted, not imported",
            plural(outcome.detached_adopted, "posting"),
        ));
    }
    if outcome.freed_tombstones > 0 {
        lines.push(format!(
            "  {} freed for legs you had deleted",
            plural(outcome.freed_tombstones, "slot"),
        ));
    }
    if outcome.other_batch_references_removed > 0 {
        lines.push(format!(
            "  {} removed with {} transaction{}",
            plural(outcome.other_batch_references_removed, "other reference"),
            if outcome.other_batch_references_removed == 1 {
                "its"
            } else {
                "their"
            },
            if outcome.other_batch_references_removed == 1 {
                ""
            } else {
                "s"
            },
        ));
    }
    if outcome.other_batch_references_tombstoned > 0 {
        lines.push(format!(
            "  {} from another batch lost {} posting",
            plural(outcome.other_batch_references_tombstoned, "reference"),
            if outcome.other_batch_references_tombstoned == 1 {
                "its"
            } else {
                "their"
            },
        ));
    }
    if outcome.removed_tags > 0 {
        lines.push(format!(
            "  {} removed — created by this import, applied nowhere else",
            plural(outcome.removed_tags, "tag"),
        ));
    }
    if outcome.kept_tags > 0 {
        lines.push(format!(
            "  {} kept — created by this import, since applied elsewhere",
            plural(outcome.kept_tags, "tag"),
        ));
    }
    if outcome.removed_accounts > 0 {
        lines.push(format!(
            "  {} removed — created by this import, named by nothing else",
            plural(outcome.removed_accounts, "account"),
        ));
    }
    if outcome.kept_accounts > 0 {
        lines.push(format!(
            "  {} kept — created by this import, since named elsewhere",
            plural(outcome.kept_accounts, "account"),
        ));
    }
    if outcome.reverted_fields > 0 {
        lines.push(format!(
            "  {} reverted — filled by this import, still holding its value",
            plural(outcome.reverted_fields, "account field"),
        ));
    }
    if outcome.reverted_edits > 0 {
        lines.push(format!(
            "  {} reverted — made by this import, untouched since",
            plural(outcome.reverted_edits, "edit"),
        ));
    }
    if outcome.kept_edits > 0 {
        lines.push(format!(
            "  {} kept — made by this import, since changed",
            plural(outcome.kept_edits, "edit"),
        ));
    }
    if outcome.kept_added_postings > 0 {
        lines.push(format!(
            "  {} kept — added by this import to an edit since changed",
            plural(outcome.kept_added_postings, "posting"),
        ));
    }
    if outcome.restored_transactions > 0 {
        lines.push(format!(
            "  {} restored — deleted by this import",
            plural(outcome.restored_transactions, "transaction"),
        ));
    }

    if let Some(path) = &discard.snapshot {
        lines.push(format!("  Pre-discard snapshot: {path}"));
    }

    lines.push(String::new());
    lines.join("\n")
}

/// Describes what a run did, in one column.
///
/// A run that never finished reports `incomplete` rather than the zeros its
/// unrecorded counts would otherwise render as: those zeros sit beside rows
/// proving the run wrote something, and reading them as a result is what makes
/// the bad batch the one a user skips over.
///
/// # Arguments
///
/// * `batch` - The run to describe.
///
/// # Returns
///
/// The outcome column's text.
fn outcome_of(batch: &bc_api::ImportBatchInfo) -> String {
    if batch.state == bc_api::BatchState::Discarded {
        return "discarded".to_owned();
    }
    batch.counts.as_ref().map_or_else(
        || "incomplete".to_owned(),
        |counts| {
            format!(
                "{} new, {} attached, {} skipped",
                counts.new_transactions, counts.attached_postings, counts.skipped_postings
            )
        },
    )
}

/// Renders the human-readable batch listing.
///
/// Columns are `BATCH`, `STARTED`, `IMPORTER`, `PROFILE`, `OUTCOME`. The
/// profile column shows the profile's name, or `-` for a run that no profile
/// drove or whose profile is gone. It fits the longest name. The other widths
/// match the widest real value each column holds, a full batch ID and an RFC
/// 3339 timestamp.
///
/// # Arguments
///
/// * `batches` - The runs to list, newest first.
///
/// # Returns
///
/// The listing, newline-terminated.
fn render_list(batches: &[bc_api::ImportBatchInfo]) -> String {
    if batches.is_empty() {
        return "No import runs recorded.\n".to_owned();
    }

    let width = batches
        .iter()
        .filter_map(|batch| batch.profile.as_ref())
        .map(|name| name.chars().count())
        .chain(core::iter::once("PROFILE".len()))
        .max()
        .unwrap_or_default();
    let mut lines: Vec<String> = vec![format!(
        "{:<39}  {:<30}  {:<10}  {:<width$}  {}",
        "BATCH", "STARTED", "IMPORTER", "PROFILE", "OUTCOME"
    )];
    lines.extend(batches.iter().map(|batch| {
        format!(
            "{:<39}  {:<30}  {:<10}  {:<width$}  {}",
            batch.id,
            batch.started_at,
            batch.importer,
            batch.profile.as_deref().unwrap_or("-"),
            outcome_of(batch)
        )
    }));
    lines.push(String::new());
    lines.join("\n")
}

/// Renders `count` with `noun`, pluralised.
///
/// # Arguments
///
/// * `count` - How many.
/// * `noun` - The singular noun. Unless `count` is 1 it gains an `s`, or `ies`
///   in place of a consonant-preceded `y` — enough for the nouns this module
///   reports on (`posting`, `account`, `commodity`), and no more.
///
/// # Returns
///
/// A phrase such as `1 posting`, `4 postings`, or `2 unregistered commodities`.
pub(crate) fn plural<N>(count: N, noun: &str) -> String
where
    N: Copy + core::fmt::Display + PartialEq + From<u8>,
{
    if count == N::from(1) {
        return format!("{count} {noun}");
    }
    let consonant_y = noun.strip_suffix('y').filter(|stem| {
        stem.chars()
            .next_back()
            .is_some_and(|last| !matches!(last, 'a' | 'e' | 'i' | 'o' | 'u'))
    });
    match consonant_y {
        Some(stem) => format!("{count} {stem}ies"),
        None => format!("{count} {noun}s"),
    }
}

/// Returns each source in `sources` that failed, with the reason, in order.
pub(crate) fn failed_sources(
    sources: &[bc_api::SourceOutcomeInfo],
) -> impl Iterator<Item = (&str, &str)> {
    sources.iter().filter_map(|outcome| {
        if let bc_api::SourceStatusInfo::Failed { reason } = &outcome.status {
            Some((outcome.source.as_str(), reason.as_str()))
        } else {
            None
        }
    })
}

/// Renders `1 of 6 files failed`, or `None` when every file parsed.
pub(crate) fn files_failed_summary(sources: &[bc_api::SourceOutcomeInfo]) -> Option<String> {
    match failed_sources(sources).count() {
        0 => None,
        failed => Some(format!(
            "{failed} of {} failed",
            plural(sources.len(), "file")
        )),
    }
}

/// Renders the failed-files block: the summary, then each failed file and
/// why. Empty when every file parsed.
///
/// # Arguments
///
/// * `sources` - The files the run read.
/// * `consequence` - What the failure cost, ending the block.
fn render_failed_files(sources: &[bc_api::SourceOutcomeInfo], consequence: &str) -> Vec<String> {
    let Some(summary) = files_failed_summary(sources) else {
        return Vec::new();
    };
    let mut lines = vec![format!("{summary}:")];
    lines.extend(failed_sources(sources).map(|(source, reason)| format!("  {source}: {reason}")));
    lines.push(consequence.to_owned());
    lines
}

/// The balance-check lines of a report, empty when there is nothing to say.
pub(crate) fn balance_lines(
    checks: &[bc_api::BalanceCheckInfo],
) -> impl Iterator<Item = String> + '_ {
    checks.iter().filter_map(bc_api::BalanceCheckInfo::line)
}

/// Renders the human-readable report for a completed import run.
///
/// Every number is attributed to its cause. Legs skipped because their account
/// path named no account are actionable: create the accounts and re-run. So are
/// legs whose commodity code named nothing, which need the commodity
/// registered. One total against the unresolved accounts would misattribute
/// the rest.
///
/// # Arguments
///
/// * `result` - What the run wrote.
/// * `warnings` - The advisory warnings the run raised about it.
///
/// # Returns
///
/// The report, newline-terminated.
#[expect(
    clippy::too_many_lines,
    reason = "a flat run of independent conditional report blocks"
)]
fn render_result(result: &bc_api::ImportResult, warnings: &[bc_api::Warning]) -> String {
    let mut lines = render_failed_files(
        &result.sources,
        "Their rows were not imported. Fix the profile or the file, then re-run.",
    );
    if !lines.is_empty() {
        lines.push(String::new());
    }
    if !warnings.is_empty() {
        lines.push(format!("Warnings ({}):", warnings.len()));
        lines.extend(
            warnings
                .iter()
                .map(|warning| format!("  {}", warning.message)),
        );
        lines.push(String::new());
    }
    let checks: Vec<String> = balance_lines(&result.balance_checks).collect();
    if !checks.is_empty() {
        lines.extend(checks);
        lines.push(String::new());
    }

    lines.push(format!(
        "Imported {}, attached {}.",
        plural(result.new_transactions, "transaction"),
        plural(result.attached_postings, "posting"),
    ));

    if let Some(fill) = &result.metadata_fill {
        lines.push(String::new());
        lines.extend(render_fill(fill, "Added"));
    }

    if !result.unresolved_accounts.is_empty() {
        lines.push(String::new());
        lines.push(format!(
            "Skipped {} naming {}:",
            plural(result.unresolved_account_postings, "posting"),
            plural(result.unresolved_accounts.len(), "unknown account"),
        ));
        lines.extend(
            result
                .unresolved_accounts
                .iter()
                .map(|path| format!("  {path}")),
        );
        lines.push(format!(
            "Create {} and re-run to import {}.",
            if result.unresolved_accounts.len() == 1 {
                "it"
            } else {
                "these accounts"
            },
            if result.unresolved_account_postings == 1 {
                "that posting"
            } else {
                "those postings"
            },
        ));
    }

    if !result.unresolved_commodities.is_empty() {
        lines.push(String::new());
        lines.push(format!(
            "Skipped {} naming {}:",
            plural(result.unresolved_commodity_postings, "posting"),
            plural(
                result.unresolved_commodities.len(),
                "unregistered commodity"
            ),
        ));
        lines.extend(
            result
                .unresolved_commodities
                .iter()
                .map(|code| format!("  {code}")),
        );
        lines.push(format!(
            "Register {} and re-run to import {}.",
            if result.unresolved_commodities.len() == 1 {
                "it"
            } else {
                "these commodities"
            },
            if result.unresolved_commodity_postings == 1 {
                "that posting"
            } else {
                "those postings"
            },
        ));
    }

    if !result.created_tags.is_empty() {
        lines.push(String::new());
        lines.push(format!(
            "Created {}:",
            plural(result.created_tags.len(), "tag"),
        ));
        lines.extend(result.created_tags.iter().map(|path| format!("  {path}")));
        lines.push(
            "Tags named by the source are created automatically; rename or delete any that \
             are typos."
                .to_owned(),
        );
    }

    if !result.created_accounts.is_empty() {
        lines.push(String::new());
        lines.push(format!(
            "Created {}:",
            plural(result.created_accounts.len(), "account"),
        ));
        lines.extend(
            result
                .created_accounts
                .iter()
                .map(|path| format!("  {path}")),
        );
    }

    if result.other_skipped_postings > 0 {
        lines.push(String::new());
        lines.push(format!(
            "Skipped {} for other reasons; each was reported as a warning.",
            plural(result.other_skipped_postings, "posting"),
        ));
    }

    if result.skipped_rejected > 0 {
        lines.push(String::new());
        lines.push(format!(
            "Skipped {} (deleted earlier; see `import rejected`)",
            plural(result.skipped_rejected, "rejected leg"),
        ));
    }

    lines.push(String::new());
    lines.join("\n")
}

/// Renders what a run did with the metadata of rows already imported: how many
/// transactions gained some, then one line per key.
///
/// # Arguments
///
/// * `fill` - The counts.
/// * `verb` - What the run did, or would do, such as `Added`.
///
/// # Returns
///
/// The block's lines.
fn render_fill(fill: &bc_api::MetadataFillInfo, verb: &str) -> Vec<String> {
    let reconciled = match fill.reconciled {
        0 => String::new(),
        n => format!(" ({n} reconciled)"),
    };
    let mut lines = vec![format!(
        "{verb} metadata to {} imported earlier{reconciled}",
        plural(fill.transactions, "transaction"),
    )];
    lines.extend(fill.keys.iter().map(|key| {
        let parts: Vec<String> = [
            (key.added, "added"),
            (key.present, "already there"),
            (key.differing, "kept with another value"),
            (key.ambiguous, "skipped, identical rows"),
            (key.merged, "skipped, merged"),
            (key.reserved, "skipped, reserved key"),
        ]
        .into_iter()
        .filter(|&(count, _)| count > 0)
        .map(|(count, what)| format!("{count} {what}"))
        .collect();
        format!("  {}: {}", key.key, parts.join("; "))
    }));
    lines
}

/// How many locations a skip-cause group prints before it truncates.
const MAX_SAMPLE_LOCATIONS: usize = 3;

/// Renders the "skipped" block: a header naming the total, then one line per
/// skip cause, ordered by descending charged-leg count.
///
/// The count column renders [`bc_api::ImportPreview::skips_by_cause`]. It can
/// differ from the number of diagnostics in the group: one diagnostic can speak
/// for several postings, or for none when it only drops a malformed tag. The
/// location samples stop at [`MAX_SAMPLE_LOCATIONS`], and `… N of M` then names
/// how many diagnostics the group holds.
///
/// # Arguments
///
/// * `plan` - The preview to render the skipped block for.
///
/// # Returns
///
/// The block's lines, empty when the plan has no diagnostic.
fn render_skips(plan: &bc_api::ImportPreview) -> Vec<String> {
    let mut locations: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for diagnostic in plan
        .other_diagnostics
        .iter()
        .chain(plan.rows.iter().flat_map(|row| &row.diagnostics))
    {
        locations
            .entry(diagnostic.cause.as_str())
            .or_default()
            .push(diagnostic.location.as_str());
    }
    if locations.is_empty() {
        return Vec::new();
    }
    let charged = |cause: &str| {
        plan.skips_by_cause
            .iter()
            .find(|count| count.cause == cause)
            .map_or(0, |count| count.postings)
    };
    let mut groups: Vec<(&str, u64, Vec<&str>)> = locations
        .into_iter()
        .map(|(cause, found)| (cause, charged(cause), found))
        .collect();
    // The sort is stable, so causes with equal counts stay in label order.
    groups.sort_by_key(|&(_, count, _)| core::cmp::Reverse(count));

    // A cause can be worth reporting and still cost nothing: a malformed tag
    // is dropped and its leg persists.
    let mut lines = vec![if plan.skipped_postings == 0 {
        "skipped no legs; the problems below cost none".to_owned()
    } else {
        format!("skipped {}", plural(plan.skipped_postings, "leg"))
    }];
    for (cause, count, found) in groups {
        let sample: Vec<&str> = found.iter().take(MAX_SAMPLE_LOCATIONS).copied().collect();
        let suffix = if found.len() > sample.len() {
            format!(" … {} of {}", sample.len(), found.len())
        } else {
            String::new()
        };
        lines.push(format!(
            "  {cause:<24}{count:>6}   {}{suffix}",
            sample.join(", ")
        ));
    }
    lines
}

/// One row of the `WOULD POST` table.
struct AccountRow {
    /// The account's rendered path.
    path: String,
    /// The numeral, or `nets to zero` when the account's legs net to
    /// nothing — in which case `code` is empty.
    amount: String,
    /// The commodity code, or empty for a `nets to zero` row.
    code: String,
}

/// Renders the per-account `WOULD POST` table.
///
/// One row per `(account, commodity)`, so an account touched in several
/// commodities repeats its path once per row rather than cramming every
/// commodity onto one line. An account whose legs net to zero still gets a
/// row, reading `nets to zero`, so it is not mistaken for an account the run
/// never touched.
///
/// The amount is right-aligned in its own column and the commodity code
/// follows in a second, left-aligned one, so a wrong sign or magnitude is
/// spottable at a glance regardless of how many digits or which code shares
/// the row above or below it.
///
/// # Arguments
///
/// * `plan` - The preview to render the account table for.
///
/// # Returns
///
/// The block's lines, not yet joined with the rest of the report.
fn render_account_totals(plan: &bc_api::ImportPreview) -> Vec<String> {
    let mut rows: Vec<AccountRow> = Vec::new();
    for total in &plan.account_totals {
        if total.amounts.is_empty() {
            rows.push(AccountRow {
                path: total.account.clone(),
                amount: "nets to zero".to_owned(),
                code: String::new(),
            });
            continue;
        }
        for amount in &total.amounts {
            rows.push(AccountRow {
                path: total.account.clone(),
                amount: amount.value.to_string(),
                code: amount.currency_code.clone(),
            });
        }
    }

    let account_width = rows
        .iter()
        .map(|row| row.path.len())
        .chain(core::iter::once("ACCOUNT".len()))
        .max()
        .unwrap_or_default();
    let amount_width = rows
        .iter()
        .map(|row| row.amount.len())
        .chain(core::iter::once("WOULD POST".len()))
        .max()
        .unwrap_or_default();

    let mut lines = vec![format!(
        "{:<account_width$}  {:>amount_width$}",
        "ACCOUNT", "WOULD POST"
    )];
    lines.extend(rows.iter().map(|row| {
        if row.code.is_empty() {
            format!(
                "{:<account_width$}  {:>amount_width$}",
                row.path, row.amount
            )
        } else {
            format!(
                "{:<account_width$}  {:>amount_width$}  {}",
                row.path, row.amount, row.code
            )
        }
    }));
    lines
}

/// Renders the dry run's warnings block, always.
///
/// The count is a lower bound: a dry run does not check a posting against its
/// account's dates and commodities. A reader who took an absent block for
/// "nothing to worry about" would be surprised by the real run.
///
/// # Arguments
///
/// * `plan` - The preview to render the warnings block for.
///
/// # Returns
///
/// The block's lines, not yet joined with the rest of the report.
fn render_warnings(plan: &bc_api::ImportPreview) -> Vec<String> {
    let mut lines = vec![format!(
        "warnings ({}) — lower bound: a dry run does not check postings against the \
         dates and commodities of their accounts; a real run may report more",
        plan.warnings.len()
    )];
    lines.extend(
        plan.warnings
            .iter()
            .map(|warning| format!("  {}", warning.message)),
    );
    lines
}

/// Renders the human-readable dry-run report.
///
/// Leads with what is broken — first the warnings, caveated as a lower bound,
/// then the unresolved accounts and commodities, then the legs skipped and
/// why — because the report exists for profile tuning: someone iterating on
/// date formats, sign conventions and column indices needs to see what is
/// wrong before what would otherwise succeed. The per-account `WOULD POST`
/// table closes the report, so an inverted sign or a misdirected column shows
/// up immediately.
///
/// Every section but the header, the warnings block and the totals line is
/// omitted when its own count is zero.
///
/// # Arguments
///
/// * `plan` - What the run would do.
/// * `importer` - Stable name of the importer the profile uses.
///
/// # Returns
///
/// The report, newline-terminated.
fn render_plan(plan: &bc_api::ImportPreview, importer: &str) -> String {
    let mut blocks: Vec<Vec<String>> = vec![vec![
        format!(
            "dry run — profile '{}', importer '{importer}'",
            plan.profile
        ),
        "nothing was written".to_owned(),
    ]];
    let failed = render_failed_files(
        &plan.sources,
        "their rows are missing from everything below",
    );
    if !failed.is_empty() {
        blocks.push(failed);
    }
    blocks.push(render_warnings(plan));
    let checks: Vec<String> = balance_lines(&plan.balance_checks).collect();
    if !checks.is_empty() {
        blocks.push(checks);
    }

    let mut worklist: Vec<String> = Vec::new();
    if !plan.unresolved_accounts.is_empty() {
        worklist.push(format!(
            "unresolved accounts ({})",
            plan.unresolved_accounts.len()
        ));
        worklist.extend(
            plan.unresolved_accounts
                .iter()
                .map(|item| format!("  {}", item.name)),
        );
    }
    if !plan.unresolved_commodities.is_empty() {
        worklist.push(format!(
            "unregistered commodities ({})",
            plan.unresolved_commodities.len()
        ));
        let codes: Vec<&str> = plan
            .unresolved_commodities
            .iter()
            .map(|item| item.name.as_str())
            .collect();
        worklist.push(format!("  {}", codes.join(", ")));
    }
    if !worklist.is_empty() {
        blocks.push(worklist);
    }

    let skips = render_skips(plan);
    if !skips.is_empty() {
        blocks.push(skips);
    }

    let mut totals = vec![format!(
        "would create {}, attach {} to existing",
        plural(plan.new_transactions, "new transaction"),
        plural(plan.attached_postings, "posting"),
    )];
    if !plan.would_create_tags.is_empty() {
        totals.push(format!(
            "would create {}: {}",
            plural(plan.would_create_tags.len(), "tag"),
            plan.would_create_tags.join(", "),
        ));
    }
    if !plan.would_create_accounts.is_empty() {
        totals.push(format!(
            "would create {}: {}",
            plural(plan.would_create_accounts.len(), "account"),
            plan.would_create_accounts.join(", "),
        ));
    }
    if plan.skipped_rejected > 0 {
        totals.push(format!(
            "would skip {} (deleted earlier; see `import rejected`)",
            plural(plan.skipped_rejected, "rejected leg"),
        ));
    }
    blocks.push(totals);
    if let Some(fill) = &plan.metadata_fill {
        blocks.push(render_fill(fill, "would add"));
    }

    if !plan.account_totals.is_empty() {
        blocks.push(render_account_totals(plan));
    }

    let mut lines: Vec<String> = Vec::new();
    for (index, block) in blocks.iter().enumerate() {
        if index > 0 {
            lines.push(String::new());
        }
        lines.extend(block.iter().cloned());
    }
    lines.push(String::new());
    lines.join("\n")
}

/// Arguments for `import rejected`.
///
/// `--account` filters the list only, so clap refuses it alongside `release`.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
#[command(args_conflicts_with_subcommands = true)]
pub struct RejectedArgs {
    /// Release rejected rows instead of listing them.
    #[command(subcommand)]
    pub action: Option<RejectedAction>,
    /// Only rows with a leg on this account.
    #[arg(long, value_name = "PATH")]
    pub account: Option<String>,
}

/// What `import rejected` does besides listing.
#[derive(Debug, clap::Subcommand)]
#[non_exhaustive]
pub enum RejectedAction {
    /// Forget rejected rows so the next import brings them back.
    Release {
        /// A deleted transaction's id, or a deleted leg's `source_ref` id.
        #[arg(required = true, value_name = "ID")]
        ids: Vec<String>,
    },
}

/// Executes `import rejected`, listing or releasing.
///
/// # Errors
///
/// Returns [`CliError`] if `--account` names no account, an id
/// is malformed or cannot be released, or the database fails.
async fn execute_rejected(args: RejectedArgs, ctx: &AppContext) -> CliResult<()> {
    match args.action {
        Some(RejectedAction::Release { ids }) => execute_release(ids, ctx).await,
        None => execute_rejected_list(args.account, ctx).await,
    }
}

/// Lists rejected statement rows, optionally for one account.
async fn execute_rejected_list(account: Option<String>, ctx: &AppContext) -> CliResult<()> {
    let reply = ctx
        .backend
        .call::<commands::ListRejectedSources>(commands::ListRejectedSourcesArgs { account })
        .await?;
    emit(ctx, &reply, |rows| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            print!("{}", render_rejected(rows));
        }
    })
}

/// Releases rejected rows so the next import brings them back.
async fn execute_release(ids: Vec<String>, ctx: &AppContext) -> CliResult<()> {
    let reply = ctx
        .backend
        .call::<commands::ReleaseRejectedSources>(commands::ReleaseRejectedSourcesArgs {
            targets: ids,
        })
        .await?;
    emit(ctx, &reply, |released| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!(
                "Released {}; the next import brings them back.",
                plural(*released, "imported leg"),
            );
        }
    })
}

/// Renders the human-readable list of rejected rows, newline-terminated.
///
/// # Arguments
///
/// * `rows` - The rejected rows, in listing order.
fn render_rejected(rows: &[bc_api::RejectedRow]) -> String {
    if rows.is_empty() {
        return "No rejected statement rows.\n".to_owned();
    }
    let mut blocks: Vec<String> = Vec::with_capacity(rows.len());
    for row in rows {
        let (legs, heading, release_id) = match row {
            bc_api::RejectedRow::Leg {
                transaction_id,
                leg,
            } => (
                core::slice::from_ref(leg),
                format!("leg deleted from {transaction_id}"),
                leg.reference.as_str(),
            ),
            bc_api::RejectedRow::Transaction {
                deleted_transaction_id,
                legs,
            } => (
                legs.as_slice(),
                format!("deleted transaction {deleted_transaction_id}"),
                deleted_transaction_id.as_str(),
            ),
            _ => continue,
        };
        let Some(heading_leg) = legs.first() else {
            continue;
        };
        let labels: Vec<(&str, String)> = legs
            .iter()
            .map(|leg| {
                let amount = leg.amount.as_ref().map_or_else(
                    || "-".to_owned(),
                    |a| format!("{} {}", a.value, a.currency_code),
                );
                (leg.account.as_str(), amount)
            })
            .collect();
        let name_width = labels.iter().map(|(n, _)| n.len()).max().unwrap_or(0);
        let amount_width = labels.iter().map(|(_, a)| a.len()).max().unwrap_or(0);

        let mut lines = vec![format!(
            "{}  {}  {heading}",
            heading_leg.date, heading_leg.narration
        )];
        for (name, amount) in &labels {
            lines.push(format!("  {name:<name_width$}  {amount:>amount_width$}"));
        }
        lines.push(format!(
            "  release: borrow-checker import rejected release {release_id}"
        ));
        blocks.push(lines.join("\n"));
    }
    let mut out = blocks.join("\n\n");
    out.push('\n');
    out
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
pub(crate) mod fixtures {
    use serde_json::Value;
    use serde_json::json;

    /// `base` with `patch`'s fields replaced.
    pub(crate) fn merge(mut base: Value, patch: Value) -> Value {
        if let (Some(target), Value::Object(fields)) = (base.as_object_mut(), patch) {
            target.extend(fields);
        }
        base
    }

    /// A run that wrote nothing, with `patch`'s fields replaced.
    pub(crate) fn result(patch: Value) -> bc_api::ImportResult {
        let base = json!({
            "batch_id": "01ARZ3NDEKTSV4RRFFQ69G5FAV",
            "sources": [],
            "new_transactions": 0_u64,
            "attached_postings": 0_u64,
            "skipped_postings": 0_u64,
            "unresolved_account_postings": 0_u64,
            "unresolved_commodity_postings": 0_u64,
            "other_skipped_postings": 0_u64,
            "skipped_rejected": 0_u64,
            "skips_by_cause": [],
            "unresolved_accounts": [],
            "unresolved_commodities": [],
            "created_tags": [],
            "created_accounts": [],
            "declared": [],
            "balance_checks": [],
            "snapshot": null,
        });
        serde_json::from_value(merge(base, patch)).expect("fixture matches ImportResult")
    }

    /// A plan that would write nothing, with `patch`'s fields replaced.
    pub(crate) fn plan(patch: Value) -> bc_api::ImportPreview {
        let base = json!({
            "profile": "bank-a-checking",
            "fingerprint": "00000000000000aa",
            "sources": [],
            "new_transactions": 0_u64,
            "attached_postings": 0_u64,
            "already_imported": 0_u64,
            "skipped_postings": 0_u64,
            "unresolved_account_postings": 0_u64,
            "unresolved_commodity_postings": 0_u64,
            "other_skipped_postings": 0_u64,
            "skipped_rejected": 0_u64,
            "unresolved_accounts": [],
            "unresolved_commodities": [],
            "skips_by_cause": [],
            "warnings": [],
            "would_create_accounts": [],
            "declared": [],
            "would_create_tags": [],
            "account_totals": [],
            "rows": [],
            "balance_checks": [],
            "other_diagnostics": [],
        });
        serde_json::from_value(merge(base, patch)).expect("fixture matches ImportPreview")
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use clap::Parser as _;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal::Decimal;
    use serde_json::Value;
    use serde_json::json;

    use super::Command;
    use super::fixtures::merge;
    use super::fixtures::plan;
    use super::fixtures::result;
    use super::plural;
    use super::render_plan;
    use super::render_result;

    /// Wrapper needed because `Args` is a subcommand arg group.
    #[derive(clap::Parser)]
    struct Wrap {
        #[command(flatten)]
        args: super::Args,
    }

    #[test]
    fn run_takes_the_profile() {
        let wrap = Wrap::try_parse_from(["bc", "run", "--profile", "Bank"]).expect("parse");
        let Command::Run(run) = wrap.args.command else {
            panic!("expected the run subcommand");
        };
        assert_eq!(run.profile, "Bank");
    }

    #[test]
    fn a_bare_profile_flag_is_rejected() {
        // `import --profile X` was the old shape; it must not silently keep working.
        assert!(Wrap::try_parse_from(["bc", "--profile", "Bank"]).is_err());
    }

    #[test]
    fn account_flag_is_rejected() {
        let rejected =
            Wrap::try_parse_from(["x", "run", "--profile", "bank", "--account", "acc-1"]);
        assert!(
            rejected.is_err(),
            "--account is gone: every leg names its own account path"
        );
    }

    #[test]
    fn a_trailing_file_positional_is_rejected() {
        let rejected = Wrap::try_parse_from(["x", "run", "--profile", "bank", "some/file.csv"]);
        assert!(rejected.is_err(), "importers source their own files");
    }

    /// A leg on `account` with a fixed reference, date `2025-06-27` and `COFFEE`.
    fn rejected_leg(reference: &str, account: &str, amount: Option<&str>) -> bc_api::RejectedLeg {
        bc_api::RejectedLeg::new(
            reference.to_owned(),
            account.to_owned(),
            date(2025, 6, 27),
            "COFFEE".to_owned(),
            amount.map(|v| {
                bc_api::Amount::new(v.parse::<Decimal>().expect("decimal literal"), "AUD")
            }),
        )
    }

    fn rejected_fixture() -> Vec<bc_api::RejectedRow> {
        vec![
            bc_api::RejectedRow::Transaction {
                deleted_transaction_id: "transaction_01h455vb4pex5vsknk084sn02q".to_owned(),
                legs: vec![
                    rejected_leg(
                        "source_ref_01h455vb4pex5vsknk084sn02a",
                        "Expenses:Food",
                        Some("50"),
                    ),
                    rejected_leg(
                        "source_ref_01h455vb4pex5vsknk084sn02b",
                        "Assets:Bank",
                        Some("-50"),
                    ),
                ],
            },
            bc_api::RejectedRow::Leg {
                transaction_id: "transaction_01h455vb4pex5vsknk084sn02r".to_owned(),
                leg: rejected_leg(
                    "source_ref_01h455vb4pex5vsknk084sn02c",
                    "Assets:Bank",
                    Some("-50"),
                ),
            },
        ]
    }

    #[test]
    fn render_rejected_shows_groups_and_legs() {
        insta::assert_snapshot!(super::render_rejected(&rejected_fixture()));
    }

    #[test]
    fn render_rejected_when_empty() {
        insta::assert_snapshot!(
            super::render_rejected(&[]),
            @"No rejected statement rows.\n"
        );
    }

    #[test]
    fn rejected_release_requires_an_id() {
        assert!(Wrap::try_parse_from(["x", "rejected", "release"]).is_err());
    }

    #[rstest]
    #[case::before_release(&["x", "rejected", "--account", "Assets:Bank", "release", "transaction_1"])]
    #[case::after_release(&["x", "rejected", "release", "transaction_1", "--account", "Assets:Bank"])]
    fn rejected_release_refuses_an_account_filter(#[case] argv: &[&str]) {
        assert!(Wrap::try_parse_from(argv).is_err());
    }

    #[test]
    fn rejected_lists_with_an_account_filter() {
        let wrap =
            Wrap::try_parse_from(["x", "rejected", "--account", "Assets:Bank"]).expect("parse");
        let Command::Rejected(rejected) = wrap.args.command else {
            panic!("expected the rejected subcommand");
        };
        assert_eq!(rejected.account.as_deref(), Some("Assets:Bank"));
    }

    #[rstest]
    #[case::one(1, "posting", "1 posting")]
    #[case::many(4, "posting", "4 postings")]
    #[case::consonant_y(2, "unregistered commodity", "2 unregistered commodities")]
    #[case::vowel_y(2, "day", "2 days")]
    fn plural_renders_the_noun(#[case] count: usize, #[case] noun: &str, #[case] expected: &str) {
        assert_eq!(plural(count, noun), expected);
    }

    #[test]
    fn report_for_a_clean_run() {
        insta::assert_snapshot!(render_result(
            &result(json!({ "new_transactions": 3_u64 })),
            &[]
        ));
    }

    #[test]
    fn report_for_a_fill_names_why_each_key_was_left_out() {
        let filled = result(json!({
            "metadata_fill": {
                "transactions": 3_u64,
                "reconciled": 1_u64,
                "keys": [
                    {
                        "key": "bc", "added": 0_u64, "present": 0_u64, "differing": 0_u64,
                        "ambiguous": 0_u64, "merged": 0_u64, "reserved": 9_u64,
                    },
                    {
                        "key": "card", "added": 3_u64, "present": 4_u64, "differing": 5_u64,
                        "ambiguous": 6_u64, "merged": 7_u64, "reserved": 0_u64,
                    },
                ],
            },
        }));
        insta::assert_snapshot!(render_result(&filled, &[]));
    }

    #[test]
    fn report_for_a_partial_run_with_unknown_accounts() {
        // Some new, some attached, two unresolved accounts accounting for three legs.
        let partial = result(json!({
            "new_transactions": 2_u64,
            "attached_postings": 1_u64,
            "unresolved_account_postings": 3_u64,
            "unresolved_accounts": ["Assets:Brokerage", "Expenses:Fun"],
        }));
        insta::assert_snapshot!(render_result(&partial, &[]));
    }

    #[test]
    fn report_for_a_run_skipping_legs_for_other_reasons() {
        let skipped = result(json!({
            "new_transactions": 1_u64,
            "other_skipped_postings": 2_u64,
        }));
        insta::assert_snapshot!(render_result(&skipped, &[]));
    }

    #[test]
    fn report_for_a_run_with_unregistered_commodities() {
        // Registering the commodity and re-running is the recovery path, so the
        // report has to name the codes rather than just count the legs.
        let unregistered = result(json!({
            "new_transactions": 1_u64,
            "unresolved_commodity_postings": 3_u64,
            "unresolved_commodities": ["DOGE", "XYZ"],
        }));
        insta::assert_snapshot!(render_result(&unregistered, &[]));
    }

    #[test]
    fn report_attributes_every_cause_separately() {
        let mixed = result(json!({
            "new_transactions": 1_u64,
            "attached_postings": 1_u64,
            "unresolved_account_postings": 1_u64,
            "unresolved_commodity_postings": 1_u64,
            "other_skipped_postings": 1_u64,
            "unresolved_accounts": ["Expenses:Fun"],
            "unresolved_commodities": ["DOGE"],
        }));
        insta::assert_snapshot!(render_result(&mixed, &[]));
    }

    #[test]
    fn report_notes_rows_skipped_because_you_deleted_them() {
        let rejected = result(json!({ "new_transactions": 1_u64, "skipped_rejected": 3_u64 }));
        insta::assert_snapshot!(render_result(&rejected, &[]));
    }

    #[test]
    fn report_lists_created_tags() {
        let created = result(json!({
            "new_transactions": 1_u64,
            "created_tags": ["household", "group:alpha"],
        }));
        insta::assert_snapshot!(render_result(&created, &[]));
    }

    #[test]
    fn report_lists_created_accounts() {
        let created = result(json!({
            "new_transactions": 1_u64,
            "created_accounts": ["Assets:Bank", "Assets:Bank:Checking", "Assets:Bank:Savings"],
        }));
        insta::assert_snapshot!(render_result(&created, &[]));
    }

    #[test]
    fn report_leads_with_the_files_that_failed() {
        let part = result(json!({
            "new_transactions": 4_u64,
            "sources": [
                {
                    "source": "statements/2026-02.csv",
                    "status": { "kind": "parsed", "directives": 4_u64 },
                },
                {
                    "source": "statements/2026-03.csv",
                    "status": { "kind": "failed", "reason": "bad value for field 'Date'" },
                },
            ],
        }));
        insta::assert_snapshot!(render_result(&part, &[]));
    }

    /// The plan [`sample`] renders, as JSON: one warning, unresolved accounts
    /// and commodities, two skip causes, tags and accounts it would create,
    /// and an account whose legs net to zero.
    ///
    /// The ambiguous residual costs both of its row's legs, so the skip
    /// table's order by count differs from its label order.
    fn sample_json() -> Value {
        let diagnostic = |location: &str, cause: &str| json!({ "location": location, "cause": cause, "detail": "" });
        json!({
            "new_transactions": 2_u64,
            "attached_postings": 1_u64,
            "skipped_postings": 3_u64,
            "unresolved_account_postings": 1_u64,
            "other_skipped_postings": 2_u64,
            "skipped_rejected": 2_u64,
            "unresolved_accounts": [
                { "name": "Expenses:Utilities:Gas", "postings": 1_u64 },
                { "name": "Income:Interest", "postings": 0_u64 },
            ],
            "unresolved_commodities": [
                { "name": "DOT", "postings": 0_u64 },
                { "name": "XRP", "postings": 0_u64 },
            ],
            "would_create_tags": ["groceries", "holiday"],
            "would_create_accounts": [
                "Assets:Bank",
                "Assets:Bank:Checking",
                "Assets:Bank:Savings",
            ],
            "account_totals": [
                {
                    "account": "Assets:BankA:Checking",
                    "amounts": [{ "value": "-12405.18", "currency_code": "AUD" }],
                },
                {
                    "account": "Assets:Crypto:ExchangeA",
                    "amounts": [{ "value": "0.75", "currency_code": "BTC" }],
                },
                { "account": "Expenses:Groceries", "amounts": [] },
            ],
            "skips_by_cause": [
                { "cause": "unresolved account", "postings": 1_u64 },
                { "cause": "ambiguous residual", "postings": 2_u64 },
            ],
            "other_diagnostics": [
                diagnostic("bank-a-2024-03.csv:14", "unresolved account"),
                diagnostic("bank-a-2024-07.csv:88", "ambiguous residual"),
            ],
            "warnings": [{
                "kind": "posting_into_archived_account",
                "account_id": null,
                "message": "Assets:BankA:Checking is archived",
                "amounts": [],
            }],
        })
    }

    /// [`sample_json`] with `patch`'s fields replaced.
    fn sample(patch: Value) -> bc_api::ImportPreview {
        plan(merge(sample_json(), patch))
    }

    /// A plan whose one skip cause has `count` diagnostics, each at its own
    /// location.
    fn plan_with_skips(count: usize) -> bc_api::ImportPreview {
        let diagnostics: Vec<Value> = (0..count)
            .map(|index| {
                json!({
                    "location": format!("bank-a-2024-03.csv:{index}"),
                    "cause": "unresolved account",
                    "detail": "Expenses:Utilities:Gas",
                })
            })
            .collect();
        plan(json!({
            "skipped_postings": count,
            "skips_by_cause": [{ "cause": "unresolved account", "postings": count }],
            "other_diagnostics": diagnostics,
        }))
    }

    #[test]
    fn render_plan_leads_with_what_is_missing() {
        insta::assert_snapshot!(render_plan(&sample(json!({})), "csv"));
    }

    /// Silence would read as "no warnings exist", when a dry run cannot
    /// compute them all.
    #[test]
    fn render_plan_shows_the_warnings_block_at_zero() {
        let rendered = render_plan(&sample(json!({ "warnings": [] })), "csv");

        assert!(
            rendered.contains("warnings (0) — lower bound"),
            "got:\n{rendered}"
        );
    }

    #[test]
    fn render_plan_omits_rejected_legs_when_there_are_none() {
        let rendered = render_plan(&sample(json!({ "skipped_rejected": 0_u64 })), "csv");

        assert!(!rendered.contains("rejected leg"), "got:\n{rendered}");
    }

    /// A malformed tag is dropped and its leg still posts, so it is worth
    /// reporting while costing nothing.
    #[test]
    fn render_plan_does_not_announce_zero_skipped_legs() {
        let free = sample(json!({
            "skipped_postings": 0_u64,
            "skips_by_cause": [],
            "other_diagnostics": [{
                "location": "bank-a-2024-03.csv:14",
                "cause": "malformed tag",
                "detail": "holiday::",
            }],
        }));

        let rendered = render_plan(&free, "csv");

        assert!(
            rendered.contains("skipped no legs; the problems below cost none\n  malformed tag"),
            "got:\n{rendered}"
        );
    }

    #[rstest]
    #[case::at_the_cap(3, None)]
    #[case::past_the_cap(201, Some(" 3 of 201"))]
    fn render_plan_says_when_it_truncates_a_group(
        #[case] skips: usize,
        #[case] suffix: Option<&str>,
    ) {
        let rendered = render_plan(&plan_with_skips(skips), "csv");

        // The rest of the report holds no ellipsis.
        let found = rendered
            .split_once('…')
            .and_then(|(_, rest)| rest.lines().next());
        assert_eq!(found, suffix, "got:\n{rendered}");
    }

    #[test]
    fn render_plan_leads_with_the_files_that_failed() {
        let rendered = render_plan(
            &sample(json!({
                "sources": [{
                    "source": "bank-a-2024-08.csv",
                    "status": { "kind": "failed", "reason": "no header row" },
                }],
            })),
            "csv",
        );

        let failed = rendered
            .find("1 of 1 file failed:\n  bank-a-2024-08.csv: no header row")
            .expect("the failed file is listed");
        let warnings = rendered.find("warnings").expect("a warnings block");
        assert!(failed < warnings, "got:\n{rendered}");
    }

    /// One agreed, one differing and one of each unchecked reason.
    fn balance_check_fixture() -> Vec<bc_api::BalanceCheckInfo> {
        let line = |path: &str, status| {
            bc_api::BalanceCheckInfo::builder()
                .account(path.to_owned())
                .commodity("AUD".to_owned())
                .from("2026-10-01".to_owned())
                .to("2026-10-31".to_owned())
                .status(status)
                .build()
        };
        let unchecked = |reason| bc_api::BalanceCheckStatusInfo::Unchecked { reason };
        vec![
            line("Assets:Bank", bc_api::BalanceCheckStatusInfo::Agreed),
            line("Assets:Savings", bc_api::BalanceCheckStatusInfo::Differs),
            line(
                "Assets:Nowhere",
                unchecked(bc_api::UncheckedReasonInfo::MissingAccount),
            ),
            line(
                "Assets:Foreign",
                unchecked(bc_api::UncheckedReasonInfo::UnknownCommodity),
            ),
            line(
                "Assets:Huge",
                unchecked(bc_api::UncheckedReasonInfo::Overflow),
            ),
            line(
                "Assets:Unreadable",
                unchecked(bc_api::UncheckedReasonInfo::LedgerUnreadable),
            ),
        ]
    }

    #[test]
    fn plan_report_renders_balance_checks() {
        let mut checked = sample(json!({}));
        checked.balance_checks = balance_check_fixture();
        insta::assert_snapshot!(render_plan(&checked, "csv"));
    }

    #[test]
    fn run_report_renders_balance_checks() {
        let mut checked = result(json!({ "new_transactions": 1_u64 }));
        checked.balance_checks = balance_check_fixture();
        insta::assert_snapshot!(render_result(&checked, &[]));
    }

    /// A batch from the JSON its fields serialise to.
    fn batch(importer: &str, profile: Option<&str>, state: &str, counts: &Value) -> Value {
        json!({
            "id": "import_batch_01h455vb4pex5vsknk084sn02q",
            "profile": profile,
            "importer": importer,
            "started_at": "2026-01-03T09:00:00Z",
            "finished_at": null,
            "state": { "kind": state },
            "counts": counts,
            "discard": null,
        })
    }

    #[test]
    fn list_renders_each_outcome_state() {
        let counts = |new: u64, attached: u64, skipped: u64| {
            json!({
                "new_transactions": new,
                "attached_postings": attached,
                "skipped_postings": skipped,
                "unresolved_account_postings": skipped,
                "unresolved_commodity_postings": 0_u64,
                "other_skipped_postings": 0_u64,
            })
        };
        let batches: Vec<bc_api::ImportBatchInfo> = serde_json::from_value(json!([
            batch("beancount", None, "complete", &counts(0, 0, 0)),
            batch("ledger", Some("cash"), "incomplete", &Value::Null),
            batch("ofx", None, "discarded", &counts(1, 0, 0)),
            batch(
                "csv",
                Some("everyday-spending"),
                "complete",
                &counts(12, 3, 7)
            ),
        ]))
        .expect("fixture matches ImportBatchInfo");

        insta::assert_snapshot!(super::render_list(&batches));
    }

    #[test]
    fn an_empty_list_says_so() {
        insta::assert_snapshot!(super::render_list(&[]), @"No import runs recorded.\n");
    }

    /// The discard report for `counts`, with every other count zero.
    fn discard_report(counts: Value, snapshot: Option<&str>) -> String {
        let zeros = json!({
            "removed_postings": 0_u64,
            "removed_transactions": 0_u64,
            "detached_adopted": 0_u64,
            "freed_tombstones": 0_u64,
            "other_batch_references_removed": 0_u64,
            "other_batch_references_tombstoned": 0_u64,
            "edited_postings": 0_u64,
            "reconciled_postings": 0_u64,
            "flagged_postings": 0_u64,
            "removed_tags": 0_u64,
            "kept_tags": 0_u64,
            "removed_accounts": 0_u64,
            "kept_accounts": 0_u64,
            "reverted_fields": 0_u64,
            "reverted_edits": 0_u64,
            "kept_edits": 0_u64,
            "kept_added_postings": 0_u64,
            "restored_transactions": 0_u64,
        });
        let discard = serde_json::from_value(json!({
            "counts": merge(zeros, counts),
            "discarded_at": "2026-01-04T10:00:00Z",
            "snapshot": snapshot,
        }))
        .expect("fixture matches DiscardInfo");
        super::render_discard(&discard, "BATCH_ID (csv, STARTED_AT)")
    }

    #[test]
    fn the_discard_report_names_only_what_happened() {
        insta::assert_snapshot!(discard_report(json!({}), None), @"
        Discarded batch BATCH_ID (csv, STARTED_AT).
          0 postings removed, 0 transactions removed
        ");
    }

    #[test]
    fn every_optional_discard_line_fires_with_a_distinct_count() {
        let report = discard_report(
            json!({
                "removed_postings": 18_u64,
                "removed_transactions": 5_u64,
                "edited_postings": 1_u64,
                "reconciled_postings": 2_u64,
                "flagged_postings": 4_u64,
                "detached_adopted": 3_u64,
                "freed_tombstones": 9_u64,
                "other_batch_references_removed": 7_u64,
                "other_batch_references_tombstoned": 8_u64,
                "removed_tags": 2_u64,
                "kept_tags": 1_u64,
                "removed_accounts": 3_u64,
                "kept_accounts": 1_u64,
                "reverted_fields": 2_u64,
                "reverted_edits": 6_u64,
                "kept_edits": 10_u64,
                "kept_added_postings": 12_u64,
                "restored_transactions": 11_u64,
            }),
            None,
        );
        insta::assert_snapshot!(report);
    }

    /// Each line must depend on its own count: a line that read another one
    /// would pass when every count is zero, and when none is.
    #[rstest]
    #[case::reconciled("reconciled_postings", "  1 of them sat in reconciled transactions")]
    #[case::flagged("flagged_postings", "  1 of them sat in flagged transactions")]
    #[case::one_reference(
        "other_batch_references_removed",
        "  1 other reference removed with its transaction"
    )]
    #[case::one_tombstone(
        "other_batch_references_tombstoned",
        "  1 reference from another batch lost its posting"
    )]
    fn a_discard_line_follows_its_own_count(#[case] count: &str, #[case] expected: &str) {
        let counts = Value::Object(core::iter::once((count.to_owned(), json!(1_u64))).collect());

        let report = discard_report(counts, None);

        assert_eq!(report.lines().skip(2).collect::<Vec<_>>(), vec![expected]);
    }

    #[test]
    fn the_discard_report_names_its_snapshot() {
        let report = discard_report(json!({}), Some("/backups/ledger.pre-discard.sqlite"));

        assert!(
            report.ends_with("\n  Pre-discard snapshot: /backups/ledger.pre-discard.sqlite\n"),
            "got:\n{report}"
        );
    }

    /// A later batch with `postings` on `transactions`, which it also changed
    /// `edited` of.
    fn dependant(name: &str, postings: u64, transactions: u64, edited: u64) -> Value {
        json!({
            "batch_id": name,
            "importer": "csv",
            "started_at": format!("{name}_STARTED"),
            "postings": postings,
            "transactions": transactions,
            "edited": edited,
        })
    }

    /// The refusal to discard `OLDEST` because of `batches`.
    fn blocked(batches: Value) -> String {
        let dependants: Vec<bc_api::DiscardDependant> =
            serde_json::from_value(batches).expect("fixture matches DiscardDependant");
        super::render_blocked("OLDEST (csv, STARTED_AT)", &dependants)
    }

    #[test]
    fn a_blocked_discard_names_the_batches_to_discard_first() {
        insta::assert_snapshot!(blocked(json!([
            dependant("NEWEST", 1, 1, 0),
            dependant("MIDDLE", 2, 2, 0),
        ])));
    }

    #[rstest]
    #[case::edits(0, 1, "1 transaction edited or deleted")]
    #[case::legs_and_edits(1, 1, "1 posting on 1 transaction; 1 transaction edited or deleted")]
    fn a_blocked_discard_counts_legs_and_edits_apart(
        #[case] postings: u64,
        #[case] edited: u64,
        #[case] built: &str,
    ) {
        assert_eq!(
            blocked(json!([dependant("NEWER", postings, postings, edited)])),
            format!(
                "cannot discard batch OLDEST (csv, STARTED_AT): a later batch built on its \
                 transactions\n  NEWER (csv, NEWER_STARTED) — {built}\nDiscard it first."
            )
        );
    }
}
