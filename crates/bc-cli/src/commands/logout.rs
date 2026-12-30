//! `logout`: ends a stored token and forgets it.

use bc_config::Settings;
use reqwest::StatusCode;
use reqwest::Url;

use crate::auth_client::AuthClient;
use crate::cli::GlobalArgs;
use crate::commands::login::is_machine;
use crate::commands::login::server_for;
use crate::credentials::Credentials;
use crate::credentials::Stored;
use crate::error::CliError;
use crate::error::CliResult;

/// Arguments for the `logout` subcommand.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct Args {
    /// The server's URL. Defaults to `--server`, `BC_SERVER` or `[remote] url`.
    pub url: Option<String>,

    /// End all your browser sessions, login tokens and machine tokens on the
    /// server.
    #[arg(long)]
    pub everywhere: bool,
}

/// Revokes the stored login token and deletes it.
///
/// A machine token is deleted and not revoked. Without `--everywhere`, the token
/// is deleted even if the server cannot be told. Everything it says goes to
/// stderr.
///
/// # Arguments
///
/// * `args` - The server and how much to end.
/// * `global` - Holds `--server`.
/// * `settings` - Holds `[remote]`, including the environment.
///
/// # Errors
///
/// Returns [`CliError::Arg`] if no server is named or it is refused, or the
/// credentials file cannot be read or written. With `--everywhere`, also if no
/// login token is stored or the server does not end everything; the stored
/// token is then kept.
#[expect(clippy::print_stderr, reason = "CLI output")]
pub async fn execute(args: Args, global: &GlobalArgs, settings: &Settings) -> CliResult<()> {
    let url = server_for(args.url.as_deref(), global, settings)?;
    let credentials = Credentials::locate()?;
    let Some(stored) = credentials.get(&url)? else {
        if args.everywhere {
            return Err(CliError::Arg(format!(
                "no token is stored for {url}, and --everywhere needs a login token. Run \
                 borrow-checker login {url} first."
            )));
        }
        eprintln!("There is nothing to sign out of: no token is stored for {url}.");
        return Ok(());
    };
    if args.everywhere {
        everywhere(&url, stored).await?;
        credentials.remove(&url)?;
        eprintln!("Ended every session and token you had on {url}.");
        return Ok(());
    }
    if is_machine(&stored.token) {
        credentials.remove(&url)?;
        eprintln!(
            "Removed the machine token for {url}. It stays valid until it expires or is revoked."
        );
        return Ok(());
    }
    let ended = AuthClient::new(url.clone(), Some(stored.token))?
        .logout()
        .await;
    credentials.remove(&url)?;
    match ended {
        Ok(()) => eprintln!("Signed out of {url}."),
        // The server no longer accepts the token.
        Err(e) if e.is_own_status(StatusCode::UNAUTHORIZED) => eprintln!("Signed out of {url}."),
        Err(e) => eprintln!(
            "warning: {e}. The token is deleted here, and may stay valid until it expires or \
             is revoked."
        ),
    }
    Ok(())
}

/// Ends every session and token of the owner of `stored`.
async fn everywhere(url: &Url, stored: Stored) -> CliResult<()> {
    let again = format!("Run borrow-checker login {url}, then logout --everywhere.");
    if is_machine(&stored.token) {
        return Err(CliError::Arg(format!(
            "a machine token cannot end your sessions and tokens. {again}"
        )));
    }
    AuthClient::new(url.clone(), Some(stored.token))?
        .everywhere()
        .await
        .map_err(|e| {
            CliError::Arg(if e.is_own_status(StatusCode::UNAUTHORIZED) {
                format!("nothing was ended: {url} refused the stored token. {again}")
            } else {
                // The request may have arrived even if its answer did not.
                format!(
                    "your sessions and tokens may not have been ended: {e}. The token is \
                     still stored."
                )
            })
        })
}
