//! Import profile management sub-commands: create, list, show, edit, remove.

use bc_api::commands;
use clap::Subcommand;

use crate::config_file::load_config;
use crate::config_file::strip_nulls;
use crate::context::AppContext;
use crate::error::CliError;
use crate::error::CliResult;
use crate::output::emit;

/// Arguments for the `profile` subcommand.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct Args {
    /// The import profile operation to perform.
    #[command(subcommand)]
    pub command: Command,
}

/// Available import profile operations.
#[derive(Debug, Subcommand)]
#[non_exhaustive]
pub enum Command {
    /// Create an import profile from a TOML or JSON config file.
    Create {
        /// Unique name for the profile.
        #[arg(long, value_name = "NAME")]
        name: String,
        /// Stable identifier of the importer plugin (e.g. `csv`).
        #[arg(long, value_name = "PLUGIN")]
        importer: String,
        /// Path to a TOML or JSON config file, or `-` to read stdin.
        #[arg(long, value_name = "FILE")]
        config: String,
    },
    /// List all import profiles.
    List,
    /// Print a profile's config as TOML, ready to edit and feed back in.
    Show {
        /// Name of the profile to show.
        #[arg(value_name = "NAME")]
        name: String,
    },
    /// Change a profile's name, importer, or config.
    Edit {
        /// Name of the profile to edit.
        #[arg(value_name = "NAME")]
        name: String,
        /// New name for the profile.
        #[arg(long = "name", value_name = "NEW_NAME")]
        new_name: Option<String>,
        /// New importer plugin identifier.
        #[arg(long, value_name = "PLUGIN")]
        importer: Option<String>,
        /// Path to a replacement TOML or JSON config file, or `-` for stdin.
        #[arg(long, value_name = "FILE")]
        config: Option<String>,
    },
    /// Remove an import profile by name.
    Remove {
        /// Name of the profile to remove.
        #[arg(value_name = "NAME")]
        name: String,
    },
}

/// Executes the `profile` subcommand.
///
/// # Arguments
///
/// * `args` - The parsed subcommand arguments.
/// * `ctx` - The application context.
///
/// # Errors
///
/// Returns a [`CliError`] if a config file cannot be read or parsed, or if a
/// service call fails.
#[inline]
pub async fn execute(args: Args, ctx: &AppContext) -> CliResult<()> {
    match args.command {
        Command::Create {
            name,
            importer,
            config,
        } => create(ctx, name, importer, config).await,
        Command::List => list(ctx).await,
        Command::Show { name } => show(ctx, name).await,
        Command::Edit {
            name,
            new_name,
            importer,
            config,
        } => edit(ctx, name, new_name, importer, config).await,
        Command::Remove { name } => remove(ctx, name).await,
    }
}

/// Creates an import profile from a config file.
///
/// # Arguments
///
/// * `ctx` - The application context.
/// * `name` - Unique name for the new profile.
/// * `importer` - Stable identifier of the importer plugin.
/// * `config` - Path to a TOML or JSON config file, or `-` for stdin.
///
/// # Errors
///
/// Returns [`CliError::Arg`] if the config cannot be read or parsed, or
/// [`CliError::Service`] if the config is refused or the name is taken.
async fn create(ctx: &AppContext, name: String, importer: String, config: String) -> CliResult<()> {
    let args = commands::CreateImportProfileArgs {
        name,
        importer,
        config: load_config(&config)?,
    };
    let reply = ctx
        .backend
        .call::<commands::CreateImportProfile>(args)
        .await?;
    emit(ctx, &reply, |profile| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!(
                "Created import profile '{}' ({}).",
                profile.name, profile.importer
            );
        }
    })
}

/// Lists all import profiles as a table of name, importer, and creation time,
/// oldest first.
///
/// `created_at` is truncated to whole seconds: jiff trims trailing zeros from
/// the fractional part, so an untruncated column varies in width between runs.
/// `--json` keeps the full precision.
///
/// # Arguments
///
/// * `ctx` - The application context.
///
/// # Errors
///
/// Returns [`CliError::Service`] if the profiles cannot be read, or
/// [`CliError::Json`] if JSON serialisation fails.
async fn list(ctx: &AppContext) -> CliResult<()> {
    let reply = ctx
        .backend
        .call::<commands::ListImportProfiles>(commands::NoArgs {})
        .await?;
    emit(ctx, &reply, |listing| {
        if listing.profiles.is_empty() {
            #[expect(clippy::print_stdout, reason = "CLI output")]
            {
                println!("No import profiles.");
            }
            return;
        }
        let mut profiles: Vec<&bc_api::ImportProfileInfo> = listing.profiles.iter().collect();
        profiles.sort_by_key(|profile| profile.created_at);
        let rows: Vec<Vec<String>> = profiles
            .into_iter()
            .map(|p| {
                vec![
                    p.name.clone(),
                    p.importer.clone(),
                    format!("{:.0}", p.created_at),
                ]
            })
            .collect();
        crate::output::print_table(&["NAME", "IMPORTER", "CREATED"], &rows);
    })
}

/// Prints a profile's config as TOML, with its metadata as leading comments.
///
/// TOML ignores the comment lines, so `profile show bank > bank.toml` can be
/// edited and fed straight back to `profile edit bank --config bank.toml`
/// with no stripping step.
///
/// # Arguments
///
/// * `ctx` - The application context.
/// * `name` - Name of the profile to show.
///
/// # Errors
///
/// Returns [`CliError::Service`] if no profile with that name exists, or
/// [`CliError::Arg`] if the stored config cannot be rendered as TOML.
async fn show(ctx: &AppContext, name: String) -> CliResult<()> {
    let reply = ctx
        .backend
        .call::<commands::GetImportProfile>(commands::GetImportProfileArgs { name })
        .await?;
    // `--json` shows a config that TOML cannot express.
    let body = if ctx.json {
        String::new()
    } else {
        toml::to_string_pretty(&strip_nulls(reply.value.config.clone()))
            .map_err(|e| CliError::Arg(format!("cannot render config as TOML: {e}")))?
    };
    emit(ctx, &reply, |profile| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("# profile: {} ({})", profile.name, profile.id);
            println!("# importer: {}", profile.importer);
            print!("{body}");
        }
    })
}

/// Changes a profile's name, importer, or config.
///
/// Unspecified fields keep their current values. Supplying none of them is an
/// error rather than a silent no-op.
///
/// # Arguments
///
/// * `ctx` - The application context.
/// * `name` - Name of the profile to edit.
/// * `new_name` - Optional replacement name.
/// * `importer` - Optional replacement importer identifier.
/// * `config` - Optional path to a replacement config file, or `-` for stdin.
///
/// # Errors
///
/// Returns [`CliError::Arg`] if no field was supplied or a config file cannot
/// be read or parsed, or [`CliError::Service`] if the profile does not exist,
/// the config is refused or the new name is taken.
async fn edit(
    ctx: &AppContext,
    name: String,
    new_name: Option<String>,
    importer: Option<String>,
    config: Option<String>,
) -> CliResult<()> {
    if new_name.is_none() && importer.is_none() && config.is_none() {
        return Err(CliError::Arg(
            "nothing to change: pass at least one of --name, --importer, --config".to_owned(),
        ));
    }
    let args = commands::UpdateImportProfileArgs {
        name,
        new_name,
        importer,
        config: config.as_deref().map(load_config).transpose()?,
    };
    let reply = ctx
        .backend
        .call::<commands::UpdateImportProfile>(args)
        .await?;
    emit(ctx, &reply, |profile| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Updated import profile '{}'.", profile.name);
        }
    })
}

/// Removes an import profile by name.
///
/// # Arguments
///
/// * `ctx` - The application context.
/// * `name` - Name of the profile to remove.
///
/// # Errors
///
/// Returns [`CliError::Service`] if no profile with that name exists, or the
/// delete fails.
async fn remove(ctx: &AppContext, name: String) -> CliResult<()> {
    let args = commands::DeleteImportProfileArgs { name: name.clone() };
    let reply = ctx
        .backend
        .call::<commands::DeleteImportProfile>(args)
        .await?;
    emit(ctx, &reply, |&()| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Removed import profile '{name}'.");
        }
    })
}
