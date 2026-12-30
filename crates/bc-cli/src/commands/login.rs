//! `login`: signs in to a server and keeps its token.

use core::time::Duration;
use std::io::Read as _;
use std::time::Instant;

use bc_api::DevicePoll;
use bc_api::DevicePollSecret;
use bc_api::DeviceStart;
use bc_config::Settings;
use bc_config::Token;
use bc_config::TokenFor;
use reqwest::StatusCode;
use reqwest::Url;

use crate::auth_client::AuthClient;
use crate::auth_client::AuthError;
use crate::auth_client::printable;
use crate::cli::GlobalArgs;
use crate::credentials::Credentials;
use crate::credentials::Stored;
use crate::error::CliError;
use crate::error::CliResult;
use crate::remote;
use crate::remote::is_loopback;
use crate::remote::parse_url;

/// How long a code lasts.
const LOGIN_LIFETIME: Duration = Duration::from_mins(10);

/// The shortest wait between polls, whatever the server asks for.
const MIN_PAUSE: Duration = Duration::from_millis(100);

/// Arguments for the `login` subcommand.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct Args {
    /// The server's URL. Defaults to `--server`, `BC_SERVER` or `[remote] url`.
    pub url: Option<String>,

    /// Read a token from stdin and store it, instead of signing in with a code.
    #[arg(long)]
    pub with_token: bool,
}

/// Signs in to a server, stores the token and revokes the one it replaces.
///
/// Everything it says goes to stderr.
///
/// # Arguments
///
/// * `args` - The server and how to get the token.
/// * `global` - Holds `--server`.
/// * `settings` - Holds `[remote]`, including the environment.
///
/// # Errors
///
/// Returns [`CliError::Arg`] if no server is named or it is refused, the server
/// has no sign-in or cannot be reached, the login is not approved, or the
/// credentials file cannot be read or written.
#[expect(clippy::print_stderr, reason = "CLI output")]
pub async fn execute(args: Args, global: &GlobalArgs, settings: &Settings) -> CliResult<()> {
    let url = server_for(args.url.as_deref(), global, settings)?;
    let credentials = Credentials::locate()?;
    // Read first, so that an unusable file is reported before anybody approves.
    let old = credentials.get(&url)?;
    let stored = if args.with_token {
        from_stdin(&url).await?
    } else {
        with_code(&url).await?
    };
    if let Err(error) = credentials.set(&url, &stored) {
        // A token from stdin is the user's to keep. One that was just issued
        // would otherwise live on with nobody holding it.
        if !args.with_token {
            discard(&url, stored.token).await?;
        }
        return Err(error);
    }
    if let Some(replaced) = old {
        revoke(&url, replaced.token, &stored.token).await?;
    }

    let user = stored.user.as_deref().unwrap_or("an unnamed user");
    if is_login(&stored.token) {
        eprintln!("Signed in as {user}. Expires after 30 days unused.");
    } else {
        eprintln!("Signed in as {user}.");
    }
    if matches!(settings.remote().token_for(&url), TokenFor::Send(_)) {
        eprintln!(
            "warning: the token in BC_TOKEN or [remote] token is used first for {url}, so the \
             stored one is not sent while it is set"
        );
    }
    suggest_config(&url, settings);
    Ok(())
}

/// The server that `login` and `logout` act on: the argument, else `--server`,
/// else `BC_SERVER`, else `[remote] url`.
///
/// # Arguments
///
/// * `url` - The command's argument.
/// * `global` - Holds `--server`.
/// * `settings` - Holds `[remote]`, including the environment.
///
/// # Errors
///
/// Returns [`CliError::Arg`] if no server is named, the address is refused by
/// [`parse_url`], or it is `http://` anywhere but on this machine.
pub(crate) fn server_for(
    url: Option<&str>,
    global: &GlobalArgs,
    settings: &Settings,
) -> CliResult<Url> {
    let (raw, named_by) = match url.filter(|raw| !raw.is_empty()) {
        Some(raw) => (raw, "the URL argument"),
        None => remote::address(global.server.as_deref(), settings).ok_or_else(|| {
            CliError::Arg(
                "name a server: give its URL, pass --server, or set BC_SERVER or [remote] url"
                    .to_owned(),
            )
        })?,
    };
    let server = parse_url(raw, named_by)?;
    if server.scheme() == "http" && !is_loopback(&server) {
        return Err(CliError::Arg(format!(
            "{server} needs https: the token would cross the network in clear. Only a server on \
             this machine may use http."
        )));
    }
    Ok(server)
}

/// Whether `token` is a login token, which expires when it goes unused.
pub(crate) fn is_login(token: &Token) -> bool {
    token.expose().starts_with("bcl_")
}

/// Whether `token` is a machine token, which cannot sign out.
pub(crate) fn is_machine(token: &Token) -> bool {
    token.expose().starts_with("bcm_")
}

/// The error for a server that signs nobody in.
pub(crate) fn no_sign_in(url: &Url) -> CliError {
    CliError::Arg(format!(
        "{url} has no sign-in. If it has a [server] token, put that token in BC_TOKEN or \
         [remote] token."
    ))
}

/// This computer's name, which the server gives to its login token.
fn hostname() -> String {
    gethostname::gethostname().to_string_lossy().into_owned()
}

/// Revokes a new login token that could not be stored. A failure is only
/// reported, so that the reason it could not be stored is still returned.
#[expect(clippy::print_stderr, reason = "CLI output")]
async fn discard(url: &Url, token: Token) -> CliResult<()> {
    if let Err(e) = AuthClient::new(url.clone(), Some(token))?.logout().await {
        eprintln!(
            "warning: {e}. The new token was not stored, and a token named {} may stay valid \
             until it expires or is revoked.",
            printable(&hostname())
        );
    }
    Ok(())
}

/// Reads a token from stdin and asks the server whose it is.
async fn from_stdin(url: &Url) -> CliResult<Stored> {
    let mut text = String::new();
    std::io::stdin().read_to_string(&mut text)?;
    let token =
        Token::new(text.trim()).map_err(|e| CliError::Arg(format!("the token on stdin {e}")))?;
    let client = AuthClient::new(url.clone(), Some(token.clone()))?;
    let info = client.me().await.map_err(|e| {
        if e.is_status(StatusCode::UNAUTHORIZED) {
            CliError::Arg(format!("{url} refused the token on stdin"))
        } else {
            e.into()
        }
    })?;
    if !info.enabled {
        return Err(no_sign_in(url));
    }
    let user = info.user.as_deref().map(printable);
    Ok(Stored { token, user })
}

/// The error for a login that the server would not start.
fn start_failed(url: &Url, error: AuthError) -> CliError {
    // A 404 from anything else says nothing about sign-in.
    if error.is_own_status(StatusCode::NOT_FOUND) {
        no_sign_in(url)
    } else if error.is_status(StatusCode::TOO_MANY_REQUESTS) {
        CliError::Arg(format!(
            "too many computers are signing in to {url}. Try again in a few minutes."
        ))
    } else {
        error.into()
    }
}

/// Shows a code and waits for somebody to approve it in a browser.
#[expect(clippy::print_stderr, reason = "CLI output")]
async fn with_code(url: &Url) -> CliResult<Stored> {
    let client = AuthClient::new(url.clone(), None)?;
    let code = client
        .start(&DeviceStart::new(hostname()))
        .await
        .map_err(|e| start_failed(url, e))?;
    let page = Url::parse(&printable(&code.verify_url))
        .ok()
        .filter(|page| matches!(page.scheme(), "http" | "https"))
        .ok_or_else(|| {
            CliError::Arg(format!(
                "{url} gave a sign-in page that is not a web address"
            ))
        })?;
    eprintln!("Open {page} and enter {}", printable(&code.user_code));

    let again = format!("Run borrow-checker login {url} to try again.");
    let started = Instant::now();
    let pause = Duration::from_secs(u64::from(code.interval_secs)).max(MIN_PAUSE);
    let login = DevicePollSecret::new(code.poll_secret);
    // An answer that is lost may have carried the token.
    let mut lost = false;
    loop {
        let left = LOGIN_LIFETIME.saturating_sub(started.elapsed());
        if left.is_zero() {
            break;
        }
        tokio::time::sleep(pause.min(left)).await;
        match client.poll(&login).await {
            Ok(DevicePoll::Pending) => {}
            // A lost connection says nothing about the login, so ask again.
            Err(AuthError::Unreached { .. }) => lost = true,
            Ok(DevicePoll::Approved {
                token: secret,
                user: name,
            }) => {
                let token = Token::new(secret).map_err(|e| {
                    CliError::Arg(format!("the token that {url} sent {e}. {again}"))
                })?;
                let user = Some(printable(&name));
                return Ok(Stored { token, user });
            }
            Ok(DevicePoll::Denied) => {
                return Err(CliError::Arg(format!("the sign-in was denied. {again}")));
            }
            Ok(DevicePoll::Expired) => break,
            // The server may have issued a token whose answer this was.
            Err(e) => {
                return Err(CliError::Arg(format!(
                    "the sign-in failed: {e}. {} {again}",
                    may_exist(url)
                )));
            }
        }
    }
    let issued = if lost {
        format!(" The connection was lost while waiting. {}", may_exist(url))
    } else {
        String::new()
    };
    Err(CliError::Arg(format!(
        "the code expired before the sign-in finished.{issued} {again}"
    )))
}

/// What to say when the answer that carried the login token may be lost.
fn may_exist(url: &Url) -> String {
    format!(
        "A token named {} may exist; `borrow-checker --server {url} token list` shows it once \
         you are signed in.",
        printable(&hostname())
    )
}

/// Revokes the login token that `new` replaced. A failure is only reported,
/// since the new token is already stored.
#[expect(clippy::print_stderr, reason = "CLI output")]
async fn revoke(url: &Url, old: Token, new: &Token) -> CliResult<()> {
    if is_machine(&old) || old.expose() == new.expose() {
        return Ok(());
    }
    match AuthClient::new(url.clone(), Some(old))?.logout().await {
        Ok(()) => {}
        // It had already ended.
        Err(e) if e.is_own_status(StatusCode::UNAUTHORIZED) => {}
        Err(e) => eprintln!(
            "warning: {e}. The previous token for this server may stay valid until it \
             expires or is revoked."
        ),
    }
    Ok(())
}

/// Prints the config that makes `url` the default, unless it already is.
#[expect(clippy::print_stderr, reason = "CLI output")]
fn suggest_config(url: &Url, settings: &Settings) {
    let named = settings
        .remote()
        .url()
        .and_then(|raw| Url::parse(raw).ok())
        .is_some_and(|configured| configured.origin() == url.origin());
    if named {
        return;
    }
    // A later file overrides an earlier one, so the last that exists wins.
    let paths: Vec<_> = bc_config::config_file_paths().collect();
    let path = paths
        .iter()
        .rev()
        .find(|path| path.exists())
        .or_else(|| paths.first())
        .map_or_else(
            || "config.toml".to_owned(),
            |path| path.display().to_string(),
        );
    let value = toml::Value::from(url.as_str().trim_end_matches('/'));
    eprintln!("To use this server by default, add to {path}:\n  [remote]\n  url = {value}");
}
