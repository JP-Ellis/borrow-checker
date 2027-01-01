//! `backup` subcommand: create, list, delete and rekey the ledger's backups.

use std::path::PathBuf;

use bc_api::BackupInfo;
use bc_api::commands;

use crate::backend::SERVER_PATH;
use crate::context::AppContext;
use crate::error::CliResult;
use crate::output::emit;

/// Arguments for the `backup` subcommand.
///
/// Without a subcommand, takes a manual snapshot, as `backup create` does.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
#[command(args_conflicts_with_subcommands = true)]
pub struct Args {
    /// Options of the snapshot a bare `backup` takes.
    #[command(flatten)]
    pub create: CreateArgs,
    /// The backup operation, `create` when absent.
    #[command(subcommand)]
    pub command: Option<Command>,
}

/// Arguments for taking a manual snapshot.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct CreateArgs {
    /// Write the snapshot to this exact path instead of the managed backup
    /// directory (and skip rotation).
    #[arg(long)]
    pub output: Option<PathBuf>,
}

/// Backup operations.
#[derive(Debug, clap::Subcommand)]
#[non_exhaustive]
pub enum Command {
    /// Take a manual snapshot, the default without a subcommand.
    Create(CreateArgs),
    /// List this ledger's backups, newest first.
    List,
    /// Delete one of this ledger's backups by file name.
    Delete {
        /// The backup's file name, as `backup list` shows it.
        file_name: String,
    },
    /// Give this database a fresh ledger ID, starting a new backup pool.
    ///
    /// Run this on a copy of a database file, which otherwise shares its
    /// source's backups.
    Rekey,
}

/// Executes the `backup` subcommand.
///
/// # Errors
///
/// Returns a [`crate::error::CliError`] if the operation fails.
pub async fn execute(args: Args, ctx: &AppContext) -> CliResult<()> {
    match args.command.unwrap_or(Command::Create(args.create)) {
        Command::Create(create) => snapshot(ctx, create.output.as_deref()).await,
        Command::List => list(ctx).await,
        Command::Delete { file_name } => delete(ctx, file_name).await,
        Command::Rekey => rekey(ctx).await,
    }
}

/// Takes a manual snapshot, reporting the path it was written to.
async fn snapshot(ctx: &AppContext, output: Option<&std::path::Path>) -> CliResult<()> {
    let reply = match output {
        Some(path) => {
            let state = ctx.backend.local("backup --output")?;
            state.backup_to(path).await?
        }
        None => {
            ctx.backend
                .call::<commands::BackupDatabase>(commands::NoArgs {})
                .await?
        }
    };
    emit(ctx, &reply, |backup| {
        print_backups("Path", core::iter::once((&backup.path, backup)));
    })?;
    ctx.backend.note_if_remote(SERVER_PATH);
    Ok(())
}

/// Lists this ledger's backups by file name, which `backup delete` takes.
async fn list(ctx: &AppContext) -> CliResult<()> {
    let reply = ctx
        .backend
        .call::<commands::ListBackups>(commands::NoArgs {})
        .await?;
    emit(ctx, &reply, |backups| {
        print_backups("File", backups.iter().map(|b| (&b.file_name, b)));
    })
}

/// Prints a table of backups.
///
/// # Arguments
///
/// * `first_column` - Header of the column that identifies each backup.
/// * `backups` - Each backup, after its text for that column.
fn print_backups<'a>(
    first_column: &str,
    backups: impl Iterator<Item = (&'a String, &'a BackupInfo)>,
) {
    let rows: Vec<Vec<String>> = backups
        .map(|(name, backup)| {
            vec![
                name.clone(),
                backup.kind.clone(),
                backup.created_at.clone(),
                backup.size_bytes.to_string(),
            ]
        })
        .collect();
    crate::output::print_table(&[first_column, "Kind", "Created", "Size"], &rows);
}

/// Deletes one backup by file name.
async fn delete(ctx: &AppContext, file_name: String) -> CliResult<()> {
    let args = commands::DeleteBackupArgs {
        file_name: file_name.clone(),
    };
    let reply = ctx.backend.call::<commands::DeleteBackup>(args).await?;
    emit(ctx, &reply, |&()| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Deleted backup {file_name}");
        }
    })
}

/// Mints a fresh ledger ID for the open database.
async fn rekey(ctx: &AppContext) -> CliResult<()> {
    let reply = ctx.backend.local("backup rekey")?.rekey().await?;
    emit(ctx, &reply, |ids| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Ledger ID {} -> {}", ids.old, ids.new);
        }
    })
}
