//! `import upload` stores statements where an import profile reads them.

use std::path::Path;
use std::path::PathBuf;

use bc_api::BcError;
use bc_api::ProfileRun;
use bc_api::Reply;
use bc_api::StoredUpload;
use bc_api::SyncReport;
use bc_api::UploadCheck;
use bc_api::commands;
use bc_api::commands::StatementFile;
use serde::Serialize;

use crate::backend::Backend;
use crate::commands::import::plural;
use crate::commands::import::print_run;
use crate::commands::sync::exit_error;
use crate::context::AppContext;
use crate::error::CliError;
use crate::error::CliResult;
use crate::output::emit;
use crate::remote::Failure;

/// Arguments for `import upload`.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct Args {
    /// Name of the import profile that reads the files.
    #[arg(long, value_name = "NAME")]
    pub profile: String,

    /// Statement files, stored in this order under their own names.
    #[arg(required = true, value_name = "PATH")]
    pub paths: Vec<PathBuf>,

    /// Check the files and report what importing them would do, storing
    /// nothing.
    ///
    /// Each file is checked as an upload would, then the profile is dry-run
    /// over the files it has and the ones that passed. Exits 5 when a file is
    /// refused. Otherwise it exits as `import run --dry-run` does, with 1 when
    /// the plan has a blocker.
    #[arg(long)]
    pub dry_run: bool,
}

/// What became of each file, in the order given.
#[derive(Debug, Serialize)]
struct Report {
    /// One entry per path.
    files: Vec<FileReport>,
}

/// What became of one file.
#[derive(Debug, Serialize)]
struct FileReport {
    /// The path as given.
    path: String,
    /// How it ended.
    outcome: Outcome,
}

/// How one file ended.
#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum Outcome {
    /// It is where the profile reads.
    Stored(StoredUpload),
    /// It could not be read, or was not accepted.
    Refused {
        /// Why.
        error: BcError,
    },
    /// The connection was lost, so it may be stored.
    Unknown {
        /// What happened.
        error: BcError,
    },
    /// The command stopped before it was sent.
    NotSent,
}

/// What an upload would do with each file, and what importing them would do.
#[derive(Debug, Serialize)]
struct Check {
    /// One entry per path, in the order given.
    files: Vec<CheckedFile>,
    /// The dry run over the accepted files and the stored ones. `None` when no
    /// file was accepted.
    run: Option<ProfileRun>,
}

/// What an upload would do with one file.
#[derive(Debug, Serialize)]
struct CheckedFile {
    /// The path as given.
    path: String,
    /// Whether it would be stored.
    outcome: UploadCheck,
}

/// Executes `import upload`.
///
/// A refused file does not stop the ones after it. A failure they would all
/// meet does: no connection, a refused token or a profile that does not exist.
///
/// # Arguments
///
/// * `args` - The parsed arguments.
/// * `ctx` - The shared application context.
///
/// # Errors
///
/// After the report, returns the error that stopped the command. If none did,
/// returns [`CliError::FilesFailed`] when a file was refused, or
/// [`CliError::Arg`] when the ledger's machine failed to write one.
pub async fn execute(args: Args, ctx: &AppContext) -> CliResult<()> {
    if args.dry_run {
        return check(args, ctx).await;
    }
    let mut stopped = None;
    let mut warnings = Vec::new();
    let mut files = Vec::with_capacity(args.paths.len());
    for path in &args.paths {
        let outcome = if stopped.is_some() {
            Outcome::NotSent
        } else {
            match store(&ctx.backend, &args.profile, path).await {
                Ok(reply) => {
                    warnings.extend(reply.warnings);
                    Outcome::Stored(reply.value)
                }
                Err(failure) => {
                    let (outcome, stop) = judge(failure);
                    stopped = stop;
                    outcome
                }
            }
        };
        files.push(FileReport {
            path: path.display().to_string(),
            outcome,
        });
    }

    let mut reply = Reply::new(Report { files });
    reply.warnings = warnings;
    emit(ctx, &reply, |report| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        for file in &report.files {
            println!("{}", line(file));
        }
    })?;
    stopped
        .map(CliError::Service)
        .or_else(|| {
            let report = &reply.value.files;
            let refused = report.iter().filter_map(|file| match &file.outcome {
                Outcome::Refused { error } => Some(error),
                Outcome::Stored(_) | Outcome::Unknown { .. } | Outcome::NotSent => None,
            });
            refusals(refused, report.len(), "not stored")
        })
        .map_or(Ok(()), Err)
}

/// Executes `import upload --dry-run`.
///
/// # Arguments
///
/// * `args` - The parsed arguments.
/// * `ctx` - The shared application context.
///
/// # Errors
///
/// Returns the error of the `preview_upload` command. After the report,
/// returns the error for the refused files, or else what [`exit_error`] makes
/// of the dry run.
async fn check(args: Args, ctx: &AppContext) -> CliResult<()> {
    let mut sent = Vec::new();
    let mut unread = Vec::with_capacity(args.paths.len());
    for path in &args.paths {
        unread.push(match read(path) {
            Ok((file_name, content)) => {
                sent.push(StatementFile { file_name, content });
                None
            }
            Err(error) => Some(error),
        });
    }

    let mut warnings = Vec::new();
    let (checks, run) = if sent.is_empty() {
        (Vec::new(), None)
    } else {
        let reply = ctx
            .backend
            .call::<commands::PreviewUpload>(commands::PreviewUploadArgs {
                profile: args.profile,
                files: sent,
            })
            .await?;
        warnings = reply.warnings;
        (reply.value.files, reply.value.run)
    };

    let mut answers = checks.into_iter();
    let mut files = Vec::with_capacity(args.paths.len());
    for (path, unreadable) in args.paths.iter().zip(unread) {
        let outcome = match unreadable {
            Some(error) => UploadCheck::Refused { error },
            None => answers.next().ok_or_else(|| {
                BcError::Internal("the check answered for fewer files than were sent".to_owned())
            })?,
        };
        files.push(CheckedFile {
            path: path.display().to_string(),
            outcome,
        });
    }

    let mut reply = Reply::new(Check { files, run });
    reply.warnings = warnings;
    emit(ctx, &reply, |report| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        for file in &report.files {
            println!("{}", check_line(file));
        }
        if let Some(plan) = &report.run {
            #[expect(clippy::print_stdout, reason = "CLI output")]
            {
                println!();
            }
            print_run(plan);
        }
    })?;

    let checked = reply.value;
    let refused = checked.files.iter().filter_map(|file| match &file.outcome {
        UploadCheck::Refused { error } => Some(error),
        UploadCheck::Accepted { .. } | _ => None,
    });
    refusals(refused, checked.files.len(), "would be refused")
        .or_else(|| {
            let report = SyncReport::builder()
                .profiles(checked.run.into_iter().collect())
                .build();
            exit_error(&report, true)
        })
        .map_or(Ok(()), Err)
}

/// Reads the file at `path`.
///
/// # Returns
///
/// Its own name and its content.
///
/// # Errors
///
/// Returns [`BcError::Validation`] if `path` has no usable name or cannot be
/// read.
fn read(path: &Path) -> Result<(String, Vec<u8>), BcError> {
    let refuse = |why: &str| BcError::Validation(why.to_owned());
    let file_name = path
        .file_name()
        .ok_or_else(|| refuse("the path does not end in a file name"))?
        .to_str()
        .ok_or_else(|| refuse("the file name is not UTF-8; rename the file"))?;
    if path.is_dir() {
        return Err(refuse("this is a directory"));
    }
    let bytes = std::fs::read(path).map_err(|e| refuse(&format!("cannot read the file: {e}")))?;
    Ok((file_name.to_owned(), bytes))
}

/// Reads the file at `path` and stores it under its own name.
///
/// # Errors
///
/// Returns the error of [`read`] as [`Failure::Refused`], or the failure of
/// [`Backend::store_upload`].
async fn store(
    backend: &Backend,
    profile: &str,
    path: &Path,
) -> Result<Reply<StoredUpload>, Failure> {
    let (file_name, bytes) = read(path).map_err(Failure::Refused)?;
    backend.store_upload(profile, &file_name, bytes).await
}

/// Decides how a failed file is reported, and the error to stop with if the
/// files after it would fail the same way.
fn judge(failure: Failure) -> (Outcome, Option<BcError>) {
    match failure {
        // Only the profile is looked up by name.
        Failure::Refused(error @ BcError::NotFound(_)) | Failure::Rejected(error) => (
            Outcome::Refused {
                error: error.clone(),
            },
            Some(error),
        ),
        Failure::Refused(error) => (Outcome::Refused { error }, None),
        Failure::Unreached(error) => (Outcome::NotSent, Some(error)),
        Failure::Unknown(error) => (
            Outcome::Unknown {
                error: error.clone(),
            },
            Some(error),
        ),
    }
}

/// The error for refused files, or `None` without any.
///
/// # Arguments
///
/// * `errors` - Why each refused file was refused.
/// * `total` - How many files the user named.
/// * `fate` - What to say of the refused ones.
///
/// Exit code 5 tells a script to fix the files. A write that failed on the
/// ledger's machine is no fault of the file, so it exits 1.
fn refusals<'e>(
    errors: impl Iterator<Item = &'e BcError>,
    total: usize,
    fate: &str,
) -> Option<CliError> {
    let refused: Vec<&BcError> = errors.collect();
    if refused.is_empty() {
        return None;
    }
    let summary = format!("{} of {} {fate}", refused.len(), plural(total, "file"));
    Some(
        if refused
            .iter()
            .any(|error| matches!(error, BcError::Internal(_)))
        {
            CliError::Arg(summary)
        } else {
            CliError::FilesFailed(summary)
        },
    )
}

/// The report's line for one file.
fn line(file: &FileReport) -> String {
    let (label, error) = match &file.outcome {
        Outcome::Stored(stored) if stored.already_present => ("already there", None),
        Outcome::Stored(_) => ("stored", None),
        Outcome::Refused { error } => ("refused", Some(error)),
        Outcome::Unknown { error } => ("unknown", Some(error)),
        Outcome::NotSent => ("not sent", None),
    };
    report_line(label, &file.path, error)
}

/// The dry run's line for one file.
fn check_line(file: &CheckedFile) -> String {
    let (label, error) = match &file.outcome {
        UploadCheck::Accepted {
            already_present: true,
        } => ("already there", None),
        UploadCheck::Refused { error } => ("refused", Some(error)),
        UploadCheck::Accepted { .. } | _ => ("would store", None),
    };
    report_line(label, &file.path, error)
}

/// Lays out one file's line: what became of it, its path, and why.
fn report_line(label: &str, path: &str, error: Option<&BcError>) -> String {
    let reason = error.map_or_else(String::new, |e| {
        format!(": {}", CliError::Service(e.clone()))
    });
    format!("{label:<13}  {path}{reason}")
}
