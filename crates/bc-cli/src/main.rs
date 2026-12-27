//! BorrowChecker CLI entry point.
//!
//! Parses arguments, opens the database, and dispatches to the appropriate
//! command module.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]

mod cli;
mod commands;
mod context;
mod error;
mod external;
mod logging;
mod output;
mod period;

use crate::cli::Commands;
use crate::context::AppContext;
use crate::error::CliError;

#[expect(
    clippy::print_stderr,
    reason = "CLI binary: stderr is the intended channel for error messages"
)]
#[tokio::main]
async fn main() {
    let cli = crate::cli::Cli::parse_with_externals();

    if matches!(cli.command, Commands::External(_)) {
        let Commands::External(args) = cli.command else {
            unreachable!("just matched Commands::External")
        };
        external::run(args, cli.global.db_path.as_deref());
    }

    // A config that fails to load could name a different database; running
    // on defaults would silently open the wrong one.
    let mut settings = match bc_config::Settings::load() {
        Ok(settings) => settings,
        Err(e) => {
            #[expect(
                clippy::print_stderr,
                reason = "CLI binary: tracing is not initialised before config loads"
            )]
            {
                eprintln!("error: could not load config: {e}");
            }
            std::process::exit(1_i32);
        }
    };

    let _otel_guard =
        logging::setup_tracing(cli.global.verbose, cli.global.quiet, settings.cli().log());

    if let Some(db_path) = cli.global.db_path.clone() {
        settings.set_db_path(db_path);
    }

    let json = cli.global.json || settings.cli().json();
    let ctx = match AppContext::open(&settings, json).await {
        Ok(ctx) => ctx,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1_i32);
        }
    };

    let result: crate::error::CliResult<()> = match cli.command {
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
        Commands::Completions(args) => commands::completions::execute(args),
        Commands::Merge(args) => commands::transfer::merge(args, &ctx).await,
        Commands::Unmerge(args) => commands::transfer::unmerge(args, &ctx).await,
        Commands::SuggestTransfers(args) => commands::transfer::suggest(args, &ctx).await,
        Commands::External(_) => unreachable!("handled before the database opens"),
    };

    if let Err(e) = result {
        eprintln!("error: {e}");
        // Exit codes a script can branch on: 2 is "no such account", 3 is "the
        // account is already in the state you asked for", 4 is "the account
        // is not in the state the operation requires", and 5 is "fix the
        // input files and re-run". From an import, 5 means the import
        // committed but some source files did not read or parse. From
        // `transaction apply`, it means pre-flight refused the whole file and
        // nothing was written. Everything else is 1.
        let code = match &e {
            CliError::Core(bc_core::BcError::NotFound(_)) => 2_i32,
            CliError::Core(
                bc_core::BcError::AlreadyArchived(_) | bc_core::BcError::AlreadyClosed(_),
            ) => 3_i32,
            CliError::Core(bc_core::BcError::NotClosed(_) | bc_core::BcError::NotArchived(_)) => {
                4_i32
            }
            CliError::FilesFailed(_) | CliError::Preflight(_) => 5_i32,
            CliError::Core(_)
            | CliError::Service(_)
            | CliError::Io(_)
            | CliError::Json(_)
            | CliError::Export(_)
            | CliError::Arg(_) => 1_i32,
        };
        std::process::exit(code);
    }
}
