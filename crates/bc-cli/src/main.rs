//! BorrowChecker CLI entry point.
//!
//! Parses arguments, chooses the local ledger or a server, and dispatches to
//! the appropriate command module.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]

mod auth_client;
mod backend;
mod cli;
mod commands;
mod config_file;
mod context;
mod credentials;
mod error;
mod external;
mod file_name;
mod logging;
mod output;
mod period;
mod remote;

use crate::cli::Cli;
use crate::cli::Commands;
use crate::cli::GlobalArgs;
use crate::context::AppContext;
use crate::credentials::Credentials;
use crate::error::CliError;
use crate::error::CliResult;
use crate::error::exit_code;
use crate::output::printable_text;
use crate::remote::Remote;
use crate::remote::RemoteClient;

#[expect(
    clippy::print_stderr,
    reason = "CLI binary: stderr is the intended channel for error messages"
)]
#[tokio::main]
async fn main() {
    match run(Cli::parse_with_externals()).await {
        Ok(0_i32) => {}
        Ok(status) => std::process::exit(status),
        Err(e) => {
            eprintln!("error: {}", printable_text(&e.to_string()));
            std::process::exit(exit_code(&e));
        }
    }
}

/// Runs the parsed command.
///
/// # Returns
///
/// The process exit status.
///
/// # Errors
///
/// Returns [`CliError`] if the config does not load, the server's address is
/// refused, the ledger does not open or the command fails.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other command works on a ledger"
)]
async fn run(cli: Cli) -> CliResult<i32> {
    let Cli { global, command } = cli;
    match command {
        Commands::Completions(args) => {
            refuse_server(&global, "completions")?;
            commands::completions::execute(args)?;
        }
        Commands::Serve(args) => {
            refuse_server(&global, "serve")?;
            let mut settings = load_settings()?;
            let _otel_guard = logging::setup_serve_tracing(global.verbose, global.quiet);
            if let Some(db_path) = global.db_path {
                settings.set_db_path(db_path);
            }
            return commands::serve::execute(args, &settings).await;
        }
        Commands::Login(args) => {
            commands::login::execute(args, &global, &load_settings()?).await?;
        }
        Commands::Logout(args) => {
            commands::logout::execute(args, &global, &load_settings()?).await?;
        }
        Commands::Token(args) => {
            let mut settings = load_settings()?;
            let _otel_guard =
                logging::setup_tracing(global.verbose, global.quiet, settings.cli().log());
            let json = global.json || settings.cli().json();
            let remote = choose_remote(&global, &settings)?;
            if let Some(db_path) = global.db_path {
                settings.set_db_path(db_path);
            }
            commands::token::execute(args, remote, &settings, json).await?;
        }
        Commands::External(words) => {
            let mut args = words.into_iter();
            let bin = external::find(&args.next().unwrap_or_default());
            let remote = choose_remote(&global, &load_settings()?)?;
            external::run(&bin, args, global.db_path.as_deref(), remote.as_ref())
        }
        ledger_command => run_on_ledger(ledger_command, global).await?,
    }
    Ok(0_i32)
}

/// Refuses an explicit `--server` for `command`, which runs on this machine.
///
/// # Errors
///
/// Returns [`CliError::Arg`] if `--server` names a server.
fn refuse_server(global: &GlobalArgs, command: &str) -> CliResult<()> {
    if global.server.as_deref().is_some_and(|s| !s.is_empty()) {
        return Err(CliError::Arg(format!(
            "`{command}` runs on this machine and takes no --server"
        )));
    }
    Ok(())
}

/// Runs a command that needs a ledger, on this machine or on a server.
///
/// # Errors
///
/// As for [`run`].
async fn run_on_ledger(command: Commands, global: GlobalArgs) -> CliResult<()> {
    let mut settings = load_settings()?;
    let _otel_guard = logging::setup_tracing(global.verbose, global.quiet, settings.cli().log());
    let json = global.json || settings.cli().json();
    let ctx = if let Some(remote) = choose_remote(&global, &settings)? {
        AppContext::remote(RemoteClient::new(remote)?, json)
    } else {
        if let Some(db_path) = global.db_path {
            settings.set_db_path(db_path);
        }
        AppContext::open(&settings, json).await?
    };

    match command {
        Commands::Account(args) => commands::account::execute(args, &ctx).await,
        Commands::Asset(args) => commands::asset::execute(args, &ctx).await,
        Commands::Backup(args) => commands::backup::execute(args, &ctx).await,
        Commands::Transaction(args) => commands::transaction::execute(args, &ctx).await,
        Commands::Import(args) => commands::import::execute(args, &ctx).await,
        Commands::Sync(args) => commands::sync::execute(args, &ctx).await,
        Commands::Export(args) => commands::export::execute(args, &ctx).await,
        Commands::Report(args) => commands::report::execute(args, &ctx).await,
        Commands::Restore(args) => commands::restore::execute(args, &ctx).await,
        Commands::Budget(args) => commands::budget::execute(args, &ctx).await,
        Commands::Tag(args) => commands::tag::execute(args, &ctx).await,
        Commands::Meta(args) => commands::meta::execute(args, &ctx).await,
        Commands::Commodity(args) => commands::commodity::execute(args, &ctx).await,
        Commands::Plugin(args) => commands::plugin::execute(args, &ctx).await,
        Commands::Profile(args) => commands::profile::execute(args, &ctx).await,
        Commands::Merge(args) => commands::transfer::merge(args, &ctx).await,
        Commands::Unmerge(args) => commands::transfer::unmerge(args, &ctx).await,
        Commands::SuggestTransfers(args) => commands::transfer::suggest(args, &ctx).await,
        Commands::Completions(_)
        | Commands::External(_)
        | Commands::Login(_)
        | Commands::Logout(_)
        | Commands::Serve(_)
        | Commands::Token(_) => {
            unreachable!("handled before a ledger is chosen")
        }
    }
}

/// Loads the settings.
///
/// A config that fails to load could name a different ledger. Running on
/// defaults would open the wrong one.
///
/// # Errors
///
/// Returns [`CliError::Arg`] with the reason.
fn load_settings() -> CliResult<bc_config::Settings> {
    bc_config::Settings::load().map_err(|e| CliError::Arg(format!("could not load config: {e}")))
}

/// Chooses the server to run on, or `None` for the local ledger.
///
/// # Errors
///
/// Returns [`CliError::Arg`] for what [`Remote::select`] refuses, or when
/// `--db-path` names a local ledger while a server is selected.
fn choose_remote(global: &GlobalArgs, settings: &bc_config::Settings) -> CliResult<Option<Remote>> {
    let flag = global.server.as_deref();
    // The local ledger needs no home directory to keep tokens in.
    let selected = match remote::address(flag, settings) {
        Some(_) => Remote::select(flag, settings, &Credentials::locate()?)?,
        None => None,
    };
    match (&selected, &global.db_path) {
        (Some(remote), Some(_)) => Err(CliError::Arg(format!(
            "--db-path names a ledger on this machine, but commands run on {}. To use the local \
             ledger, add --server \"\"",
            remote.url
        ))),
        _ => Ok(selected),
    }
}
