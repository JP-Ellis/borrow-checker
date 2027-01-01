//! Checks statements before an upload stores them.
//!
//! The importer runs with a private copy of the profile's directory in place
//! of the real one. The copy holds the stored statements and the new ones, so
//! duplicates and printed balances come out as they would after the upload.

use std::io;
use std::path::Component;
use std::path::Path;

use bc_api::BcError;
use bc_api::Reply;
use bc_api::SyncReport;
use bc_api::UploadCheck;
use bc_api::UploadPreview;
use bc_api::commands;
use bc_api::commands::StatementFile;
use bc_core::Importer as _;
use bc_core::SourceName;
use bc_core::StatementLocation;
use bc_plugins::Overlay;
use cap_std::ambient_authority;
use cap_std::fs::Dir;
use tempfile::TempDir;

use crate::AppState;
use crate::Handle;
use crate::commands::apply::private_dir;
use crate::commands::export::plugin;
use crate::upload;

/// Dry-runs a profile as if `files` were stored.
///
/// A statement that an upload would refuse is reported and left out of the run.
///
/// # Errors
///
/// Returns [`BcError::NotFound`] if no profile has that name.
///
/// Returns [`BcError::Validation`] if the documents root is not set, the
/// profile's importer is not loaded or names no location, or that directory
/// does not open inside the documents root.
///
/// Returns [`BcError::Internal`] if the private copy cannot be made.
impl Handle<commands::PreviewUpload> for AppState {
    async fn handle(
        &self,
        args: commands::PreviewUploadArgs,
    ) -> Result<Reply<UploadPreview>, BcError> {
        let commands::PreviewUploadArgs { profile, files } = args;
        let root = self.documents_root.clone().ok_or_else(upload::no_root)?;
        let stored = self.profiles.find_by_name(&profile).await?;
        let importer = plugin(self, &stored.importer)
            .ok_or_else(|| upload::not_loaded(&profile, &stored.importer))?;

        let config = stored.config.clone();
        // The importer is a WASM plugin that runs synchronously, and so is the
        // file work.
        let (staged, rerouted) = tokio::task::spawn_blocking(move || {
            let location = importer
                .source_location(&config)
                .map_err(|e| upload::no_location(&profile, &e))?;
            let staged = stage(&root, &location, &files)?;
            let rerouted = importer.with_overlays(staged.overlays.clone());
            Ok::<_, BcError>((staged, rerouted))
        })
        .await
        .map_err(|e| BcError::Internal(format!("the check did not finish: {e}")))??;

        let accepted = staged
            .checks
            .iter()
            .any(|check| matches!(check, UploadCheck::Accepted { .. }));
        let run = if accepted {
            let report = self.engine.plan_with(&stored, Box::new(rerouted)).await;
            SyncReport::from(&report).profiles.pop()
        } else {
            None
        };
        Ok(Reply::new(
            UploadPreview::builder()
                .files(staged.checks)
                .maybe_run(run)
                .build(),
        ))
    }
}

/// A profile's directory as an upload would leave it.
pub(super) struct Staged {
    /// What an upload would do with each statement.
    pub checks: Vec<UploadCheck>,
    /// Shows the importer the copy in place of the directory.
    pub overlays: Vec<Overlay>,
    /// Holds the copy; removed on drop.
    pub copy: TempDir,
}

/// Copies the directory at `location` and adds `files` to the copy.
///
/// A missing directory counts as empty, since an upload would create it.
///
/// # Arguments
///
/// * `root` - The documents root.
/// * `location` - Where the profile reads.
/// * `files` - The new statements.
///
/// # Errors
///
/// Returns [`BcError::Validation`] if the directory does not open inside the
/// root, or [`BcError::Internal`] if the copy cannot be made.
pub(super) fn stage(
    root: &Path,
    location: &StatementLocation,
    files: &[StatementFile],
) -> Result<Staged, BcError> {
    let failed =
        |e: io::Error| BcError::Internal(format!("cannot copy the profile's directory: {e}"));
    let existing = upload::find_directory(root, &location.directory)?;
    let guest = plain(&location.directory)?;
    let copy = private_dir(&std::env::temp_dir(), "bc-preview-").map_err(failed)?;
    let mut overlays = vec![Overlay::new(guest.clone(), copy.path())];

    // An importer that reads one file may follow it to others, such as a
    // Beancount include. Those beside it are copied, and the directories below
    // are shown as they are.
    let single = !matches!(location.accepts, SourceName::Glob(_));
    if let Some(dir) = &existing {
        for entry in dir.entries().map_err(failed)? {
            let found = entry.map_err(failed)?;
            let Ok(name) = found.file_name().into_string() else {
                continue;
            };
            let kind = found.file_type().map_err(failed)?;
            if kind.is_file() && (single || upload::check_read(location, &name).is_ok()) {
                let mut target = std::fs::File::create(copy.path().join(&name)).map_err(failed)?;
                io::copy(&mut dir.open(&name).map_err(failed)?, &mut target).map_err(failed)?;
            } else if kind.is_dir() && single {
                let below = if guest == "." {
                    name.clone()
                } else {
                    format!("{guest}/{name}")
                };
                let host = root.join(&location.directory).join(&name);
                overlays.push(Overlay::new(below, host));
            } else {
                // No importer reads it.
            }
        }
    }

    let copied = Dir::open_ambient_dir(copy.path(), ambient_authority()).map_err(failed)?;
    let checks = files
        .iter()
        .map(
            |file| match add(existing.as_ref(), &copied, copy.path(), location, file) {
                Ok(already_present) => UploadCheck::Accepted { already_present },
                Err(error) => UploadCheck::Refused { error },
            },
        )
        .collect();
    Ok(Staged {
        checks,
        overlays,
        copy,
    })
}

/// Adds one statement to the copy, under the rules of an upload.
///
/// # Arguments
///
/// * `dir` - The profile's directory, if it exists.
/// * `copied` - The copy, holding the statements accepted so far.
/// * `copy` - The path of `copied`.
/// * `location` - Where the profile reads.
/// * `file` - The statement.
///
/// # Returns
///
/// Whether the same file is there already.
///
/// # Errors
///
/// Returns the error that an upload of `file` would.
fn add(
    dir: Option<&Dir>,
    copied: &Dir,
    copy: &Path,
    location: &StatementLocation,
    file: &StatementFile,
) -> Result<bool, BcError> {
    let StatementFile { file_name, content } = file;
    upload::check_name(file_name)?;
    upload::check_read(location, file_name)?;
    for stored in dir.into_iter().chain([copied]) {
        if upload::is_present(stored, file_name, content)? {
            return Ok(true);
        }
    }
    std::fs::write(copy.join(file_name), content)
        .map_err(|e| BcError::Internal(format!("cannot copy '{file_name}': {e}")))?;
    Ok(false)
}

/// Reduces `directory` to the form an [`Overlay`] takes.
///
/// A plugin's path finds its overlay by text, so a directory whose text has a
/// `..` or a repeated separator would read the real one.
///
/// # Errors
///
/// Returns [`BcError::Validation`] for such a directory.
fn plain(directory: &str) -> Result<String, BcError> {
    let names: Vec<&str> = Path::new(directory)
        .components()
        .filter(|part| *part != Component::CurDir)
        .filter_map(|part| part.as_os_str().to_str())
        .collect();
    let joined = names.join("/");
    let written = directory
        .strip_prefix("./")
        .unwrap_or(directory)
        .trim_end_matches('/');
    if names.contains(&"..") || (written != joined && !(written == "." && joined.is_empty())) {
        return Err(BcError::Validation(format!(
            "cannot check files for the profile's directory '{directory}': write it in the \
             profile without '.', '..' or a repeated '/'"
        )));
    }
    Ok(if joined.is_empty() {
        ".".to_owned()
    } else {
        joined
    })
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::here(".", Some("."))]
    #[case::here_slash("./", Some("."))]
    #[case::nested("Bank/Checking", Some("Bank/Checking"))]
    #[case::dressed("./Bank/", Some("Bank"))]
    #[case::inner_dot("Bank/./Checking", None)]
    #[case::climbing("Bank/../Savings", None)]
    #[case::doubled("Bank//Checking", None)]
    fn only_a_plain_directory_can_be_overlaid(
        #[case] directory: &str,
        #[case] expected: Option<&str>,
    ) {
        assert_eq!(plain(directory).ok().as_deref(), expected);
    }
}
