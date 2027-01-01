//! Lists and deletes the statements an import profile reads.

use std::collections::HashSet;
use std::io;
use std::path::Path;
use std::sync::Arc;

use bc_api::BcError;
use bc_api::Reply;
use bc_api::StatementInfo;
use bc_api::commands;
use bc_core::ImportProfile;
use bc_core::Importer as _;
use bc_core::ProfileRun;
use bc_core::SyncReport;
use bc_models::SourceRefId;
use bc_plugins::PluginImporter;
use tempfile::TempDir;

use crate::AppState;
use crate::Handle;
use crate::commands::export::plugin;
use crate::upload;
use crate::upload::preview::stage;

/// Lists the statements of a profile, by name. A missing directory has none.
///
/// # Errors
///
/// Returns [`BcError::NotFound`] if no profile has that name.
///
/// Returns [`BcError::Validation`] if the documents root is not set, the
/// profile's importer is not loaded or names no location, or that directory
/// does not open inside the documents root.
///
/// Returns [`BcError::Internal`] if the directory cannot be read.
impl Handle<commands::ListStatements> for AppState {
    async fn handle(
        &self,
        args: commands::ListStatementsArgs,
    ) -> Result<Reply<Vec<StatementInfo>>, BcError> {
        let commands::ListStatementsArgs { profile } = args;
        let root = self.documents_root.clone().ok_or_else(upload::no_root)?;
        let stored = self.profiles.find_by_name(&profile).await?;
        let importer = plugin(self, &stored.importer)
            .ok_or_else(|| upload::not_loaded(&profile, &stored.importer))?;

        // The importer is a WASM plugin that runs synchronously, and so is the
        // file work.
        let files = tokio::task::spawn_blocking(move || {
            let failed = |e: io::Error| {
                BcError::Internal(format!("cannot read the profile's directory: {e}"))
            };
            let location = importer
                .source_location(&stored.config)
                .map_err(|e| upload::no_location(&profile, &e))?;
            let mut files = Vec::new();
            let Some(dir) = upload::find_directory(&root, &location.directory)? else {
                return Ok(files);
            };
            for entry in dir.entries().map_err(failed)? {
                let found = entry.map_err(failed)?;
                let Ok(name) = found.file_name().into_string() else {
                    continue;
                };
                if found.file_type().map_err(failed)?.is_file()
                    && upload::check_read(&location, &name).is_ok()
                {
                    let bytes = found.metadata().map_err(failed)?.len();
                    files.push(
                        StatementInfo::builder()
                            .file_name(name)
                            .bytes(bytes)
                            .build(),
                    );
                }
            }
            files.sort_by(|left, right| left.file_name.cmp(&right.file_name));
            Ok::<_, BcError>(files)
        })
        .await
        .map_err(|e| BcError::Internal(format!("the listing did not finish: {e}")))??;
        Ok(Reply::new(files))
    }
}

/// Deletes a statement that the ledger does not rest on.
///
/// # Errors
///
/// Returns [`BcError::NotFound`] if no profile has that name, or it reads no
/// such file.
///
/// Returns [`BcError::Conflict`] if the ledger may hold postings that only
/// this file accounts for.
///
/// Returns [`BcError::Validation`] if the documents root is not set, the
/// profile's importer is not loaded or names no location, or the name is not
/// one the profile reads.
///
/// Returns [`BcError::Internal`] if the file cannot be deleted.
impl Handle<commands::RemoveStatement> for AppState {
    async fn handle(&self, args: commands::RemoveStatementArgs) -> Result<Reply<()>, BcError> {
        let commands::RemoveStatementArgs { profile, file_name } = args;
        let root = self.documents_root.clone().ok_or_else(upload::no_root)?;
        upload::check_name(&file_name)?;
        let stored = self.profiles.find_by_name(&profile).await?;
        let importer = plugin(self, &stored.importer)
            .ok_or_else(|| upload::not_loaded(&profile, &stored.importer))?;
        let candidates: Vec<_> = self
            .profiles
            .list_all()
            .await?
            .into_iter()
            .filter_map(|candidate| {
                plugin(self, &candidate.importer).map(|loaded| (candidate, loaded))
            })
            .collect();

        let (config, name, owner) = (stored.config, file_name.clone(), profile.clone());
        let (dir, readers) = tokio::task::spawn_blocking(move || {
            let location = importer
                .source_location(&config)
                .map_err(|e| upload::no_location(&owner, &e))?;
            upload::check_read(&location, &name)?;
            let missing = || BcError::NotFound(format!("statement '{name}' of profile '{owner}'"));
            let dir = upload::find_directory(&root, &location.directory)?.ok_or_else(missing)?;
            match dir.symlink_metadata(&name) {
                Ok(metadata) if metadata.is_file() => {}
                Ok(_) => {
                    return Err(BcError::Validation(format!(
                        "'{name}' is not a regular file"
                    )));
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(missing()),
                Err(e) => return Err(BcError::Internal(format!("cannot check '{name}': {e}"))),
            }
            let readers = readers(&root, &location.directory, &name, candidates)?;
            Ok::<_, BcError>((dir, readers))
        })
        .await
        .map_err(|e| BcError::Internal(format!("the check did not finish: {e}")))??;

        self.check_unused(&file_name, readers).await?;

        dir.remove_file(&file_name)
            .map_err(|e| BcError::Internal(format!("cannot delete '{file_name}': {e}")))?;
        tracing::info!(profile, file_name, "statement removed");
        Ok(Reply::new(()))
    }
}

/// A profile that reads the file to delete.
struct Reader {
    /// The profile.
    profile: ImportProfile,
    /// Its importer, which sees every file.
    full: PluginImporter,
    /// Its importer, which sees every file but the one to delete.
    reduced: PluginImporter,
    /// Holds the files that `reduced` sees; removed on drop.
    _copy: TempDir,
}

/// Finds the profiles that read `name` in `directory`.
///
/// # Arguments
///
/// * `root` - The documents root.
/// * `directory` - The directory that holds the file, relative to `root`.
/// * `name` - The file to delete.
/// * `candidates` - Each profile with its importer.
///
/// # Errors
///
/// Returns [`BcError`] if a directory cannot be resolved or copied.
fn readers(
    root: &Path,
    directory: &str,
    name: &str,
    candidates: Vec<(ImportProfile, Arc<PluginImporter>)>,
) -> Result<Vec<Reader>, BcError> {
    let failed = |e: io::Error| BcError::Internal(format!("cannot check '{name}': {e}"));
    let documents = upload::open_root(root)?;
    let holds = documents.canonicalize(directory).map_err(failed)?;
    let mut readers = Vec::new();
    for (profile, importer) in candidates {
        let Ok(location) = importer.source_location(&profile.config) else {
            continue;
        };
        // Two profiles can spell one directory differently.
        let same = documents
            .canonicalize(&location.directory)
            .is_ok_and(|found| found == holds);
        if !same || upload::check_read(&location, name).is_err() {
            continue;
        }
        let snapshot = stage(root, &location, &[])?;
        std::fs::remove_file(snapshot.copy.path().join(name)).map_err(failed)?;
        readers.push(Reader {
            profile,
            full: importer.with_overlays(Vec::new()),
            reduced: importer.with_overlays(snapshot.overlays),
            _copy: snapshot.copy,
        });
    }
    Ok(readers)
}

impl AppState {
    /// Refuses a file that postings in the ledger may have come from.
    ///
    /// Every posting that the readers imported, or that they recognise in the
    /// file, has to be recognised in another file too.
    ///
    /// # Arguments
    ///
    /// * `file_name` - The file to delete.
    /// * `readers` - The profiles that read it.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Conflict`] if a posting is left without a file, or
    /// that cannot be told.
    async fn check_unused(&self, file_name: &str, readers: Vec<Reader>) -> Result<(), BcError> {
        let mut imported = HashSet::new();
        let mut with = HashSet::new();
        let mut without = HashSet::new();
        for reader in readers {
            let Reader {
                profile,
                full,
                reduced,
                _copy,
            } = reader;
            let written = self.sources.imported_by(&profile.id).await?;
            if let Some(found) = held(self.engine.plan_with(&profile, Box::new(full)).await) {
                with.extend(found);
            } else if !written.is_empty() || self.has_ownerless_batch(&profile.importer).await? {
                return Err(BcError::Conflict(format!(
                    "cannot tell whether the ledger holds postings from '{file_name}', because \
                     profile '{}' does not import; see `import run --dry-run`",
                    profile.name
                )));
            } else {
                // The profile never imported anything.
            }
            imported.extend(written);
            // No plan without the file means that nothing else accounts for
            // the postings.
            without.extend(
                held(self.engine.plan_with(&profile, Box::new(reduced)).await).unwrap_or_default(),
            );
        }

        let only_here = with.difference(&without).count();
        if only_here > 0 {
            return Err(BcError::Conflict(format!(
                "the ledger holds {} that only '{file_name}' accounts for; discard the import \
                 that added them first",
                postings(only_here)
            )));
        }
        let unexplained = imported.difference(&without).count();
        if unexplained > 0 {
            return Err(BcError::Conflict(format!(
                "the ledger holds {} that no statement file accounts for, so they may come from \
                 '{file_name}'; undo the change to the profile or its accounts, or discard the \
                 import that added them",
                postings(unexplained)
            )));
        }
        Ok(())
    }

    /// Whether a run of `importer` that was not discarded has lost its profile.
    ///
    /// A batch forgets its profile when the profile is deleted, and the same
    /// profile may have been created again.
    async fn has_ownerless_batch(&self, importer: &str) -> Result<bool, BcError> {
        Ok(self.batches.list().await?.iter().any(|batch| {
            batch.profile_id.is_none() && batch.discarded_at.is_none() && batch.importer == importer
        }))
    }
}

/// The references a dry run recognises in the ledger, or `None` when it made
/// no plan.
fn held(report: SyncReport) -> Option<HashSet<SourceRefId>> {
    match report.profiles.into_iter().next()?.result {
        Ok(ProfileRun::Planned(plan)) => Some(plan.stored_references()),
        Ok(_) | Err(_) => None,
    }
}

/// Renders a count of postings.
fn postings(count: usize) -> String {
    format!("{count} posting{}", if count == 1 { "" } else { "s" })
}
