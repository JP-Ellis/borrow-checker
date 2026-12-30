//! Clap CLI definition: top-level [`Cli`] struct and [`Commands`] enum.

use std::ffi::OsString;
use std::path::PathBuf;

use clap::CommandFactory as _;
use clap::FromArgMatches as _;

use crate::commands::account;
use crate::commands::asset;
use crate::commands::backup;
use crate::commands::budget;
use crate::commands::commodity;
use crate::commands::completions;
use crate::commands::export;
use crate::commands::import;
use crate::commands::login;
use crate::commands::logout;
use crate::commands::meta;
use crate::commands::plugin;
use crate::commands::profile;
use crate::commands::report;
use crate::commands::restore;
use crate::commands::serve;
use crate::commands::sync;
use crate::commands::tag;
use crate::commands::token;
use crate::commands::transaction;
use crate::commands::transfer;

/// BorrowChecker — personal finance with ledger/beancount compatibility.
#[non_exhaustive]
#[derive(Debug, clap::Parser)]
#[command(name = "borrow-checker", version, about, long_about = None)]
pub struct Cli {
    /// Global flags shared across all subcommands.
    #[command(flatten)]
    pub global: GlobalArgs,

    /// The subcommand to run.
    #[command(subcommand)]
    pub command: Commands,
}

impl Cli {
    /// Parses the process arguments. The help ends with the external
    /// subcommands found beside the CLI or on `PATH`, which clap cannot list
    /// itself.
    ///
    /// # Returns
    ///
    /// The parsed CLI; exits with clap's usage error when parsing fails.
    pub fn parse_with_externals() -> Self {
        let names = crate::external::discover(
            crate::external::exe_dir().as_deref(),
            std::env::var_os("PATH").as_deref(),
        );
        let mut cmd = Self::command();
        if !names.is_empty() {
            let mut help = String::from("External subcommands:");
            for name in &names {
                help.push_str("\n  ");
                help.push_str(name);
            }
            cmd = cmd.after_help(help);
        }
        let matches = cmd.get_matches_mut();
        Self::from_arg_matches(&matches).unwrap_or_else(|e| e.format(&mut cmd).exit())
    }
}

/// Global flags available on every subcommand.
///
/// An external subcommand receives `--db-path` as `BC_DB__PATH` and the chosen
/// server as `BC_SERVER` and `BC_TOKEN`. The other flags are dropped.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct GlobalArgs {
    /// Emit machine-readable JSON instead of human-readable output.
    #[arg(long, global = true, env = "BC_JSON")]
    pub json: bool,

    /// Path to the SQLite database file.
    ///
    /// Overrides `db.path` from the config file, the `BC_DB__PATH`
    /// environment variable and the platform default.
    #[arg(long, global = true)]
    pub db_path: Option<PathBuf>,

    /// Run the command on the BorrowChecker server at this URL.
    ///
    /// Overrides `BC_SERVER` and `[remote] url` in the config file. An empty
    /// value selects the local ledger, which `--db-path` requires. The server's
    /// token comes from `BC_TOKEN`, or from `[remote] token` if the server is the
    /// one at `[remote] url`, or else from what `borrow-checker login` stored.
    #[arg(long, global = true, value_name = "URL")]
    pub server: Option<String>,

    /// Increase log verbosity.
    ///
    /// Pass once for info (`-v`), twice for debug (`-vv`), three times for
    /// trace (`-vvv`). Use `RUST_LOG` for fine-grained per-crate control.
    #[arg(short, long, global = true, action = clap::ArgAction::Count)]
    pub verbose: u8,

    /// Decrease log verbosity.
    ///
    /// Pass once for error-only output (`-q`). Use `RUST_LOG` for
    /// fine-grained per-crate control.
    #[arg(short, long, global = true, action = clap::ArgAction::Count)]
    pub quiet: u8,
}

/// Top-level subcommands.
#[derive(Debug, clap::Subcommand)]
#[non_exhaustive]
pub enum Commands {
    /// Manage accounts.
    Account(account::Args),
    /// Manage assets.
    Asset(asset::Args),
    /// Snapshot the database to a backup file.
    Backup(backup::Args),
    /// Manage transactions.
    Transaction(transaction::Args),
    /// Manage imports.
    Import(import::Args),
    /// Run one import profile or every profile through the shared engine.
    ///
    /// A committing run that cannot read or parse one of a profile's source
    /// files imports the files that parsed, names the one that did not, and
    /// exits 5.
    Sync(sync::Args),
    /// Export the ledger, or a slice of it, through an exporter plugin.
    Export(export::Args),
    /// Generate financial reports.
    Report(report::Args),
    /// Restore the database from a backup file.
    Restore(restore::Args),
    /// Sign in to a server and keep its token.
    ///
    /// It shows a code to enter in a signed-in browser, and waits for the
    /// approval. It does not change which ledger commands use. There is no
    /// result to print, so `--json` changes nothing.
    Login(login::Args),
    /// Sign out of a server and forget its token.
    ///
    /// There is no result to print, so `--json` changes nothing.
    Logout(logout::Args),
    /// Make, list and revoke tokens.
    ///
    /// With a server, `list` and `revoke` cover your own tokens. On the
    /// server's own machine, without a server, they cover everybody's.
    Token(token::Args),
    /// Serve the ledger on this machine to browsers and other machines.
    ///
    /// It runs until Ctrl-C or SIGTERM. After a restore it exits with status 75,
    /// so that a supervisor starts it again and the restore applies.
    ///
    /// The log goes to stderr, at level info unless `-v`, `-q` or `RUST_LOG`
    /// says otherwise. There is no result to print, so `--json` changes
    /// nothing. `BC_SERVER` and `[remote] url` are ignored, and `--server` is
    /// refused.
    Serve(serve::Args),
    /// Manage budgets.
    Budget(budget::Args),
    /// Manage tags.
    Tag(tag::Args),
    /// Manage the metadata key registry.
    Meta(meta::Args),
    /// Manage commodities.
    Commodity(commodity::Args),
    /// Manage plugins.
    Plugin(plugin::Args),
    /// Manage import profiles.
    Profile(profile::Args),
    /// Generate shell completion scripts.
    Completions(completions::Args),
    /// Merge two transactions (e.g. the two legs of a transfer) into one.
    Merge(transfer::MergeArgs),
    /// Reverse a previous merge, splitting a transaction back into two.
    Unmerge(transfer::UnmergeArgs),
    /// Suggest candidate transfer pairs to merge.
    SuggestTransfers(transfer::SuggestArgs),
    /// Runs the `borrow-checker-<name>` found beside the CLI or on `PATH`.
    #[command(external_subcommand)]
    External(Vec<OsString>),
}

/// Reports an unresolvable external subcommand with clap's own usage error.
///
/// # Arguments
///
/// * `name` - The subcommand name that did not resolve to a binary.
pub(crate) fn external_subcommand_error(name: &str) -> ! {
    Cli::command()
        .error(
            clap::error::ErrorKind::InvalidSubcommand,
            format!("unrecognized subcommand '{name}'"),
        )
        .exit()
}
