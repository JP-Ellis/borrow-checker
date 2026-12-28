//! `restore` subcommand: replace the database from a backup.

use std::path::Component;
use std::path::Path;
use std::path::PathBuf;

use bc_api::BcError;
use bc_api::commands;

use crate::context::AppContext;
use crate::error::CliResult;
use crate::output::emit;

/// Arguments for the `restore` subcommand.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct Args {
    /// A backup's file name, as `backup list` shows it, or the path of a
    /// backup file.
    ///
    /// A name without a directory is always one of this ledger's backups.
    /// Write `./backup.sqlite` for a file in the current directory.
    pub path: PathBuf,
}

/// Executes the `restore` subcommand.
///
/// The current database is snapshotted first, and the restored one keeps its
/// ledger ID.
///
/// # Errors
///
/// Returns [`crate::error::CliError`] if this ledger has no backup of the
/// given name, the file is not a valid backup, another process has the database open,
/// or the restore fails.
pub async fn execute(args: Args, ctx: &AppContext) -> CliResult<()> {
    let reply = if let Some(name) = pool_name(&args.path) {
        let path = path_in_pool(ctx, name).await?;
        ctx.backend
            .call::<commands::RestoreDatabase>(commands::RestoreDatabaseArgs { path })
            .await?
    } else {
        let state = ctx.backend.local("restore <path>")?;
        state.restore_in_place(&args.path).await?
    };
    emit(ctx, &reply, |&()| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Restored database from {}", args.path.display());
        }
    })?;
    ctx.backend
        .note_if_remote("the server is stopping, and applies the restore when it starts again");
    Ok(())
}

/// Returns the name `path` consists of, or `None` if it names a directory too.
fn pool_name(path: &Path) -> Option<&str> {
    let mut components = path.components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(name)), None) => name.to_str(),
        _ => None,
    }
}

/// Returns the path of this ledger's backup called `name`.
async fn path_in_pool(ctx: &AppContext, name: &str) -> CliResult<String> {
    let backups = ctx
        .backend
        .call::<commands::ListBackups>(commands::NoArgs {})
        .await?;
    let found = backups.value.into_iter().find(|b| b.file_name == name);
    let backup = found.ok_or_else(|| {
        let local_file = if ctx.backend.is_remote() {
            String::new()
        } else {
            format!("; to restore a file in this directory, write ./{name}")
        };
        BcError::NotFound(format!(
            "backup {name}. `backup list` shows this ledger's backups{local_file}"
        ))
    })?;
    Ok(backup.path)
}
