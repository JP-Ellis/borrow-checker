//! Report definition sub-commands: create, list, show, edit, remove.

use bc_api::commands;
use clap::Subcommand;

use crate::config_file::load_config;
use crate::config_file::strip_nulls;
use crate::context::AppContext;
use crate::error::CliError;
use crate::error::CliResult;
use crate::output::emit;
use crate::output::printable_line;

/// Arguments for the `report definition` subcommand.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct Args {
    /// The report definition operation to perform.
    #[command(subcommand)]
    pub command: Command,
}

/// Available report definition operations.
#[derive(Debug, Subcommand)]
#[non_exhaustive]
pub enum Command {
    /// Create a report definition from a TOML or JSON config file.
    Create {
        /// Unique name: letters, digits, `_` and `-`, at most 64.
        #[arg(long, value_name = "NAME")]
        name: String,
        /// Name of the report plugin.
        #[arg(long, value_name = "PLUGIN")]
        reporter: String,
        /// Path to a TOML or JSON config file, or `-` to read stdin.
        #[arg(long, value_name = "FILE")]
        config: String,
    },
    /// List all report definitions.
    List,
    /// Print a definition's config as TOML, ready to edit and feed back in.
    Show {
        /// Name of the definition to show.
        #[arg(value_name = "NAME")]
        name: String,
    },
    /// Change a definition's name, report plugin, or config.
    Edit {
        /// Name of the definition to edit.
        #[arg(value_name = "NAME")]
        name: String,
        /// New name for the definition.
        #[arg(long = "name", value_name = "NEW_NAME")]
        new_name: Option<String>,
        /// New report plugin.
        #[arg(long, value_name = "PLUGIN")]
        reporter: Option<String>,
        /// Path to a replacement TOML or JSON config file, or `-` for stdin.
        #[arg(long, value_name = "FILE")]
        config: Option<String>,
    },
    /// Remove a report definition by name.
    Remove {
        /// Name of the definition to remove.
        #[arg(value_name = "NAME")]
        name: String,
    },
}

/// Executes the `report definition` subcommand.
///
/// # Errors
///
/// Returns a [`CliError`] if a config file cannot be read or parsed, or if a
/// service call fails.
pub async fn execute(args: Args, ctx: &AppContext) -> CliResult<()> {
    match args.command {
        Command::Create {
            name,
            reporter,
            config,
        } => create(ctx, name, reporter, &config).await,
        Command::List => list(ctx).await,
        Command::Show { name } => show(ctx, name).await,
        Command::Edit {
            name,
            new_name,
            reporter,
            config,
        } => edit(ctx, name, new_name, reporter, config).await,
        Command::Remove { name } => remove(ctx, name).await,
    }
}

/// Creates a report definition from a config file.
///
/// # Errors
///
/// Returns [`CliError::Arg`] if the config cannot be read or parsed, or
/// [`CliError::Service`] if the config or the name is refused.
async fn create(ctx: &AppContext, name: String, reporter: String, config: &str) -> CliResult<()> {
    let args = commands::CreateReportDefinitionArgs {
        name,
        reporter,
        config: load_config(config)?,
    };
    let reply = ctx
        .backend
        .call::<commands::CreateReportDefinition>(args)
        .await?;
    emit(ctx, &reply, |definition| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!(
                "Created report definition '{}' ({}).",
                definition.name,
                printable_line(&definition.reporter)
            );
        }
    })
}

/// Lists all report definitions by name, and whether the plugin of each is
/// loaded. The creation time is cut to whole seconds, as `profile list` does.
///
/// # Errors
///
/// Returns [`CliError::Service`] if the definitions cannot be read.
async fn list(ctx: &AppContext) -> CliResult<()> {
    let reply = ctx
        .backend
        .call::<commands::ListReportDefinitions>(commands::NoArgs {})
        .await?;
    emit(ctx, &reply, |definitions| {
        if definitions.is_empty() {
            #[expect(clippy::print_stdout, reason = "CLI output")]
            {
                println!("No report definitions.");
            }
            return;
        }
        let rows: Vec<Vec<String>> = definitions
            .iter()
            .map(|definition| {
                vec![
                    definition.name.clone(),
                    printable_line(&definition.reporter),
                    if definition.installed { "yes" } else { "no" }.to_owned(),
                    format!("{:.0}", definition.created_at),
                ]
            })
            .collect();
        crate::output::print_table(&["NAME", "REPORTER", "INSTALLED", "CREATED"], &rows);
    })
}

/// Prints a definition's config as TOML, with its metadata as leading comments
/// that TOML ignores, so that the output can be edited and fed back to `edit`.
///
/// # Errors
///
/// Returns [`CliError::Service`] if no definition has the name, or
/// [`CliError::Arg`] if the stored config cannot be rendered as TOML.
async fn show(ctx: &AppContext, name: String) -> CliResult<()> {
    let reply = ctx
        .backend
        .call::<commands::GetReportDefinition>(commands::ReportNameArgs { name })
        .await?;
    // `--json` shows a config that TOML cannot express.
    let body = if ctx.json {
        String::new()
    } else {
        toml::to_string_pretty(&strip_nulls(reply.value.config.clone()))
            .map_err(|e| CliError::Arg(format!("cannot render config as TOML: {e}")))?
    };
    emit(ctx, &reply, |definition| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("# report: {} ({})", definition.name, definition.id);
            println!("# reporter: {}", printable_line(&definition.reporter));
            print!("{body}");
        }
    })
}

/// Changes the given fields of a definition and keeps the others.
///
/// # Errors
///
/// Returns [`CliError::Arg`] if no field was given or a config file cannot be
/// read or parsed, or [`CliError::Service`] if no definition has the name or
/// the new name or config is refused.
async fn edit(
    ctx: &AppContext,
    name: String,
    new_name: Option<String>,
    reporter: Option<String>,
    config: Option<String>,
) -> CliResult<()> {
    if new_name.is_none() && reporter.is_none() && config.is_none() {
        return Err(CliError::Arg(
            "nothing to change: pass at least one of --name, --reporter, --config".to_owned(),
        ));
    }
    let args = commands::UpdateReportDefinitionArgs {
        name,
        new_name,
        reporter,
        config: config.as_deref().map(load_config).transpose()?,
    };
    let reply = ctx
        .backend
        .call::<commands::UpdateReportDefinition>(args)
        .await?;
    emit(ctx, &reply, |definition| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Updated report definition '{}'.", definition.name);
        }
    })
}

/// Removes a report definition by name.
///
/// # Errors
///
/// Returns [`CliError::Service`] if no definition has the name or the delete
/// fails.
async fn remove(ctx: &AppContext, name: String) -> CliResult<()> {
    let args = commands::ReportNameArgs { name: name.clone() };
    let reply = ctx
        .backend
        .call::<commands::DeleteReportDefinition>(args)
        .await?;
    emit(ctx, &reply, |&()| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Removed report definition '{name}'.");
        }
    })
}
