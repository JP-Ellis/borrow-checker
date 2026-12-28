//! `import upload` stores statements where an import profile reads them.

use std::path::Path;
use std::path::PathBuf;

use bc_api::BcError;
use bc_api::Reply;
use bc_api::StoredUpload;
use serde::Serialize;

use crate::backend::Backend;
use crate::commands::import::plural;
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
        .or_else(|| refusals(&reply.value.files))
        .map_or(Ok(()), Err)
}

/// Reads the file at `path` and stores it under its own name.
///
/// # Errors
///
/// Returns [`Failure::Refused`] if `path` has no usable name or cannot be read, or the failure of [`Backend::store_upload`].
async fn store(
    backend: &Backend,
    profile: &str,
    path: &Path,
) -> Result<Reply<StoredUpload>, Failure> {
    let refuse = |why: &str| Failure::Refused(BcError::Validation(why.to_owned()));
    let file_name = path
        .file_name()
        .ok_or_else(|| refuse("the path does not end in a file name"))?
        .to_str()
        .ok_or_else(|| refuse("the file name is not UTF-8; rename the file"))?;
    if path.is_dir() {
        return Err(refuse("this is a directory"));
    }
    let bytes = std::fs::read(path).map_err(|e| refuse(&format!("cannot read the file: {e}")))?;
    backend.store_upload(profile, file_name, bytes).await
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

/// The error for the refused files among `files`, or `None` without any.
///
/// Exit code 5 tells a script to fix the files. A write that failed on the
/// ledger's machine is no fault of the file, so it exits 1.
fn refusals(files: &[FileReport]) -> Option<CliError> {
    let refused: Vec<&BcError> = files
        .iter()
        .filter_map(|file| match &file.outcome {
            Outcome::Refused { error } => Some(error),
            Outcome::Stored(_) | Outcome::Unknown { .. } | Outcome::NotSent => None,
        })
        .collect();
    if refused.is_empty() {
        return None;
    }
    let summary = format!(
        "{} of {} not stored",
        refused.len(),
        plural(files.len(), "file")
    );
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
    let reason = error.map_or_else(String::new, |e| {
        format!(": {}", CliError::Service(e.clone()))
    });
    format!("{label:<13}  {}{reason}", file.path)
}
