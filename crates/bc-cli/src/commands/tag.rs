//! Tag management sub-commands: create, rename, delete, list.

use bc_api::commands;
use clap::Subcommand;

use crate::context::AppContext;
use crate::error::CliResult;
use crate::output::emit;

/// Arguments for the `tag` subcommand.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct Args {
    /// The tag operation to perform.
    #[command(subcommand)]
    pub command: Command,
}

/// Available tag operations.
#[derive(Debug, Subcommand)]
#[non_exhaustive]
pub enum Command {
    /// Create a tag hierarchy from a colon-path (e.g. `person:alice`).
    Create {
        /// The colon-joined tag path to create.
        path: String,
    },
    /// Rename a tag's leaf segment.
    Rename {
        /// The tag ID to rename.
        id: String,
        /// The new leaf name.
        new_name: String,
    },
    /// Delete a tag and its subtree.
    Delete {
        /// The tag ID to delete.
        id: String,
    },
    /// List all tags as ID + resolved path.
    List,
}

/// Executes the `tag` subcommand.
///
/// # Errors
///
/// Returns a [`crate::error::CliError`] if a service call fails or an argument is invalid.
pub async fn execute(args: Args, ctx: &AppContext) -> CliResult<()> {
    match args.command {
        Command::Create { path } => create(ctx, path).await,
        Command::Rename { id, new_name } => rename(ctx, id, new_name).await,
        Command::Delete { id } => delete(ctx, id).await,
        Command::List => list(ctx).await,
    }
}

/// Creates a tag hierarchy from a colon-separated path string.
async fn create(ctx: &AppContext, path: String) -> CliResult<()> {
    let args = commands::CreateTagArgs { path: path.clone() };
    let reply = ctx.backend.call::<commands::CreateTag>(args).await?;
    emit(ctx, &reply, |id| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Created tag {path} ({id})");
        }
    })
}

/// Renames a tag's leaf segment.
async fn rename(ctx: &AppContext, id: String, new_name: String) -> CliResult<()> {
    let args = commands::RenameTagArgs {
        id: id.clone(),
        new_name: new_name.clone(),
    };
    let reply = ctx.backend.call::<commands::RenameTag>(args).await?;
    emit(ctx, &reply, |&()| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Renamed {id} to {new_name}");
        }
    })
}

/// Deletes a tag and its entire subtree.
async fn delete(ctx: &AppContext, id: String) -> CliResult<()> {
    let args = commands::DeleteTagArgs { id: id.clone() };
    let reply = ctx.backend.call::<commands::DeleteTag>(args).await?;
    emit(ctx, &reply, |&()| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Deleted tag {id}");
        }
    })
}

/// Lists all tags as a table of ID and resolved path.
async fn list(ctx: &AppContext) -> CliResult<()> {
    let reply = ctx
        .backend
        .call::<commands::ListTags>(commands::NoArgs {})
        .await?;
    emit(ctx, &reply, |tags| {
        if tags.is_empty() {
            #[expect(clippy::print_stdout, reason = "CLI output")]
            {
                println!("No tags.");
            }
            return;
        }
        let rows: Vec<Vec<String>> = tags
            .iter()
            .map(|tag| vec![tag.id.clone(), tag.path.clone()])
            .collect();
        crate::output::print_table(&["ID", "PATH"], &rows);
    })
}
