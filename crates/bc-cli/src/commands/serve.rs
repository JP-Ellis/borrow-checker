//! Serving the local ledger over HTTP.

use core::net::SocketAddr;

use bc_server::ServeExit;
use bc_server::ServeOptions;

use crate::error::CliResult;

/// Exit status after a restore: a supervisor starts the server again, which
/// applies the restore (`EX_TEMPFAIL`).
const RESTART_EXIT: i32 = 75;

/// Arguments for the `serve` subcommand.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct Args {
    /// Address and port to listen on; port 0 picks a free one.
    ///
    /// Overrides `[server] bind` and `BC_SERVER__BIND`. Without
    /// `[server.auth]`, browsers do not sign in, so listen only on an interface
    /// you trust.
    #[arg(long, value_name = "ADDR")]
    pub bind: Option<SocketAddr>,

    /// Open the web app in the default browser once the server listens.
    #[arg(long)]
    pub open: bool,
}

/// Serves the ledger named by `settings` until a signal or a restore.
///
/// # Arguments
///
/// * `args` - The listen address, and whether to open a browser.
/// * `settings` - Application settings, with `--db-path` applied.
///
/// # Returns
///
/// The process exit status.
///
/// # Errors
///
/// Returns [`crate::error::CliError::Service`] if the server cannot start or
/// fails.
#[inline]
pub async fn execute(args: Args, settings: &bc_config::Settings) -> CliResult<i32> {
    let options = ServeOptions {
        bind: args.bind,
        open: args.open,
    };
    Ok(match bc_server::run(settings, options).await? {
        ServeExit::Stopped => 0_i32,
        ServeExit::Restart => RESTART_EXIT,
    })
}
