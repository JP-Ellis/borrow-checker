//! `token`: makes, lists and revokes the tokens that sign in to a server.
//!
//! With a server selected, the commands act on the caller's own tokens. Without
//! one, `list` and `revoke` work on the sign-in data beside the ledger, which
//! holds everybody's.

use std::collections::BTreeSet;
use std::path::Path;
use std::path::PathBuf;

use bc_api::CreatedToken;
use bc_api::NewToken;
use bc_api::Reply;
use bc_api::TokenInfo;
use bc_api::TokenKind;
use bc_config::Settings;
use bc_server::auth::Account;
use bc_server::auth::AuthStore;
use bc_server::auth::StoreError;
use jiff::Span;
use jiff::Timestamp;
use jiff::ZonedDateTime;
use jiff::tz::TimeZone;
use reqwest::StatusCode;
use serde::Serialize;

use crate::auth_client::AuthClient;
use crate::auth_client::AuthError;
use crate::auth_client::printable;
use crate::commands::login::is_login;
use crate::commands::login::no_sign_in;
use crate::credentials::Credentials;
use crate::error::CliError;
use crate::error::CliResult;
use crate::output::print_json;
use crate::output::print_table;
use crate::remote::Remote;
use crate::remote::TokenSource;

/// Arguments for the `token` subcommand.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct Args {
    /// What to do with tokens.
    #[command(subcommand)]
    pub command: Command,
}

/// The `token` subcommands.
#[non_exhaustive]
#[derive(Debug, clap::Subcommand)]
pub enum Command {
    /// Make a machine token for a program, such as a backup job.
    ///
    /// The token alone goes to stdout, and it cannot be shown again. This needs
    /// a server, signed in to with `borrow-checker login`.
    Create {
        /// What to call the token. No other live machine token of yours may
        /// have the name.
        name: String,

        /// How long the token lasts, such as `90d`, `6mo` or `1y`.
        #[arg(
            long,
            value_name = "SPAN",
            default_value = "1y",
            allow_hyphen_values = true
        )]
        expires: String,
    },
    /// List tokens.
    List,
    /// Revoke a token, or everything that signs one person in.
    Revoke {
        /// The token's name, or the ID that `token list` prints.
        #[arg(
            value_name = "NAME|ID",
            required_unless_present_any = ["user", "user_id"],
            conflicts_with_all = ["user", "user_id"]
        )]
        target: Option<String>,

        /// End every browser session and token of the person with this name.
        /// It works only on the server's own machine.
        #[arg(long, value_name = "NAME", conflicts_with = "user_id")]
        user: Option<String>,

        /// As `--user`, for the person with this ID. `--user` lists the IDs
        /// when a name is shared.
        #[arg(long, value_name = "ID")]
        user_id: Option<i64>,
    },
}

/// A token as `list` and `revoke` show it.
#[derive(Debug, Clone, Serialize)]
struct Listed {
    /// Whose it is, which only the server's own machine says.
    #[serde(skip_serializing_if = "Option::is_none")]
    user: Option<String>,
    /// The token.
    #[serde(flatten)]
    info: TokenInfo,
}

impl Listed {
    /// Takes the control characters out of a token's texts, which come from a
    /// server or its file.
    fn new(user: Option<&str>, mut info: TokenInfo) -> Self {
        info.id = printable(&info.id);
        info.name = printable(&info.name);
        Self {
            user: user.map(printable),
            info,
        }
    }
}

/// The person that `revoke` ends everything of.
enum Who {
    /// `--user`: by display name.
    Name(String),
    /// `--user-id`: by the store's ID.
    Id(i64),
}

/// What `revoke --user` ended.
#[derive(Debug, Serialize)]
struct Ended {
    /// The person's name.
    user: String,
    /// How many sessions and tokens.
    ended: u64,
}

/// Where the tokens are.
enum Tokens {
    /// On a server, which holds the caller's.
    Server(Box<Server>),
    /// In the sign-in data beside a ledger on this machine, at this path.
    Machine(PathBuf),
}

/// A server, and the token that was sent to it.
struct Server {
    /// Calls the server.
    client: AuthClient,
    /// The server and its token.
    remote: Remote,
}

/// Runs a `token` subcommand.
///
/// # Arguments
///
/// * `args` - The subcommand.
/// * `remote` - The selected server, or `None` to work on this machine.
/// * `settings` - Says where the ledger is, with `--db-path` applied.
/// * `json` - Whether to print JSON.
///
/// # Errors
///
/// Returns [`CliError::Arg`] if `--expires` is not a span of time from now, the
/// subcommand needs the other place, the server cannot be reached or refuses,
/// a name fits several tokens or people, or the sign-in data cannot be used.
/// Returns [`bc_api::BcError::NotFound`] if no token or person has the name.
pub async fn execute(
    args: Args,
    remote: Option<Remote>,
    settings: &Settings,
    json: bool,
) -> CliResult<()> {
    let tokens = match remote {
        Some(selected) => Tokens::Server(Box::new(Server::new(selected)?)),
        None => Tokens::Machine(AuthStore::path_for(&settings.db_path())),
    };
    match args.command {
        Command::Create { name, expires } => create(&tokens, &name, &expires, json).await,
        Command::List => list(&tokens, json).await,
        Command::Revoke {
            user: Some(name), ..
        } => revoke_user(&tokens, &Who::Name(name), json).await,
        Command::Revoke {
            user_id: Some(id), ..
        } => revoke_user(&tokens, &Who::Id(id), json).await,
        Command::Revoke { target, .. } => revoke(&tokens, &target.unwrap_or_default(), json).await,
    }
}

// MARK: Commands

/// Makes a machine token and prints it.
#[expect(clippy::print_stdout, clippy::print_stderr, reason = "CLI output")]
async fn create(tokens: &Tokens, name: &str, expires: &str, json: bool) -> CliResult<()> {
    let expires_at = expiry(expires)?;
    let Tokens::Server(server) = tokens else {
        return Err(CliError::Arg(
            "`token create` needs a signed-in user, so it works only on a server. Run \
             borrow-checker login <URL>, then pass --server <URL> or set [remote] url."
                .to_owned(),
        ));
    };
    let made = server
        .client
        .create(&NewToken::new(name, expires_at))
        .await
        .map_err(|e| server.create_failed(e))?;
    let secret = printable(&made.token);
    let info = Listed::new(None, made.info).info;
    eprintln!(
        "Made the machine token {}. It is shown this once, and expires on {}.",
        info.name,
        date(info.expires_at)
    );
    if json {
        return print_json(&Reply::new(CreatedToken::new(secret, info)));
    }
    println!("{secret}");
    Ok(())
}

/// Prints the tokens.
#[expect(clippy::print_stdout, clippy::print_stderr, reason = "CLI output")]
async fn list(tokens: &Tokens, json: bool) -> CliResult<()> {
    let found = match tokens {
        Tokens::Server(server) => server.tokens().await?,
        Tokens::Machine(path) => {
            if let Some(store) = open(path).await? {
                everybodys(&store, path).await?
            } else {
                eprintln!(
                    "There is no sign-in data at {}, so there are no tokens.",
                    path.display()
                );
                if !json {
                    return Ok(());
                }
                Vec::new()
            }
        }
    };
    if json {
        return print_json(&Reply::new(found));
    }
    if found.is_empty() {
        println!("No tokens.");
        return Ok(());
    }
    let owners = matches!(tokens, Tokens::Machine(_));
    let mut headers = vec!["ID", "KIND", "NAME", "LAST USE", "EXPIRES"];
    if owners {
        headers.insert(3, "USER");
    }
    let now = Timestamp::now();
    let rows: Vec<Vec<String>> = found
        .into_iter()
        .map(|Listed { user, info }| {
            let last_use = info.last_used_at.map_or_else(|| "never".to_owned(), date);
            let expires = if info.expires_at > now {
                date(info.expires_at)
            } else {
                "expired".to_owned()
            };
            let mut row = vec![
                info.id,
                kind(info.kind).to_owned(),
                info.name,
                last_use,
                expires,
            ];
            if owners {
                row.insert(3, user.unwrap_or_default());
            }
            row
        })
        .collect();
    print_table(&headers, &rows);
    Ok(())
}

/// Revokes the one token that `target` names.
#[expect(clippy::print_stdout, reason = "CLI output")]
async fn revoke(tokens: &Tokens, target: &str, json: bool) -> CliResult<()> {
    let revoked = match tokens {
        Tokens::Server(server) => {
            let token = only(server.tokens().await?, target)?;
            server
                .client
                .revoke(&token.info.id)
                .await
                .map_err(|e| server.revoke_failed(e, target))?;
            token
        }
        Tokens::Machine(path) => {
            let store = open(path).await?.ok_or_else(|| no_data(path))?;
            name_the_file(path);
            let token = only(everybodys(&store, path).await?, target)?;
            let found = store
                .revoke(None, &token.info.id)
                .await
                .map_err(|e| unusable(path, &e))?;
            if !found {
                return Err(no_token(target));
            }
            token
        }
    };
    if json {
        return print_json(&Reply::new(revoked));
    }
    let owner = revoked
        .user
        .map_or_else(String::new, |user| format!(" of {user}"));
    println!(
        "Revoked the {} token {} ({}){owner}.",
        kind(revoked.info.kind),
        revoked.info.name,
        revoked.info.id
    );
    Ok(())
}

/// Ends every session and token of one person.
#[expect(clippy::print_stdout, reason = "CLI output")]
async fn revoke_user(tokens: &Tokens, who: &Who, json: bool) -> CliResult<()> {
    let path = match tokens {
        Tokens::Machine(path) => path,
        Tokens::Server(server) => {
            let flag = match who {
                Who::Name(_) => "--user",
                Who::Id(_) => "--user-id",
            };
            return Err(CliError::Arg(format!(
                "`token revoke {flag}` works only on the server's own machine, and this command \
                 would run on {}. Run it there, with --server \"\" if a server is configured.",
                server.remote.url
            )));
        }
    };
    let store = open(path).await?.ok_or_else(|| no_data(path))?;
    name_the_file(path);
    let accounts = store
        .users(Timestamp::now())
        .await
        .map_err(|e| unusable(path, &e))?;
    let account = one_person(&accounts, who)?;
    let ended = store
        .revoke_everything(account.user.id)
        .await
        .map_err(|e| unusable(path, &e))?;
    let owner = printable(&account.user.name);
    if json {
        return print_json(&Reply::new(Ended { user: owner, ended }));
    }
    println!("Ended {ended} sessions and tokens of {owner}.");
    Ok(())
}

// MARK: Server

impl Server {
    /// Prepares a client for `remote`, without connecting.
    fn new(remote: Remote) -> CliResult<Self> {
        remote.note_withheld_token();
        let client = AuthClient::new(remote.url.clone(), remote.token.clone())?;
        Ok(Self { client, remote })
    }

    /// The caller's tokens.
    async fn tokens(&self) -> CliResult<Vec<Listed>> {
        let found = self.client.tokens().await.map_err(|e| {
            if e.is_own_status(StatusCode::NOT_FOUND) {
                no_sign_in(&self.remote.url)
            } else {
                self.failed(e)
            }
        })?;
        Ok(found
            .into_iter()
            .map(|info| Listed::new(None, info))
            .collect())
    }

    /// The error for a call that got no answer to use.
    fn failed(&self, error: AuthError) -> CliError {
        // The server has other reasons for a 403, so its words are read too.
        let for_a_machine = matches!(
            &error,
            AuthError::Refused { status, detail: Some(words), .. }
                if *status == StatusCode::FORBIDDEN && words.contains("machine token")
        );
        if for_a_machine {
            machine_refused(&self.remote)
        } else {
            error.into()
        }
    }

    /// The error for a token that may or may not have been made.
    fn create_failed(&self, error: AuthError) -> CliError {
        if error.is_own_status(StatusCode::NOT_FOUND) {
            return no_sign_in(&self.remote.url);
        }
        if !may_have_happened(&error) {
            return self.failed(error);
        }
        // The server cleans and cuts a name, so only its list says what the
        // token is called.
        let url = &self.remote.url;
        CliError::Arg(format!(
            "{error}. A machine token may exist. Run `borrow-checker --server {url} token list`, \
             then `borrow-checker --server {url} token revoke <ID>` if it is there."
        ))
    }

    /// The error for a revocation that got no answer to use.
    fn revoke_failed(&self, error: AuthError, target: &str) -> CliError {
        if error.is_own_status(StatusCode::NOT_FOUND) {
            no_token(target)
        } else {
            self.failed(error)
        }
    }
}

/// Whether the server may have done what it was asked, though the call failed.
fn may_have_happened(error: &AuthError) -> bool {
    match error {
        AuthError::Unreached {
            may_have_arrived, ..
        } => *may_have_arrived,
        // A proxy gives such an answer when it loses the server's.
        AuthError::Refused { status, detail, .. } => detail.is_none() && status.is_server_error(),
        AuthError::Unreadable { .. } => true,
    }
}

/// The error for a machine token that was sent to manage tokens.
fn machine_refused(remote: &Remote) -> CliError {
    let url = &remote.url;
    let configured = remote.source == TokenSource::Configured;
    let stored_login = configured
        && Credentials::locate()
            .and_then(|credentials| credentials.get(url))
            .ok()
            .flatten()
            .is_some_and(|stored| is_login(&stored.token));
    let instead = if stored_login {
        "The one in BC_TOKEN or [remote] token was sent, and your stored login token was not. \
         Unset it and run the command again."
            .to_owned()
    } else if configured {
        format!("Run borrow-checker login {url}, and unset BC_TOKEN or [remote] token.")
    } else {
        format!("Run borrow-checker login {url}.")
    };
    CliError::Arg(format!("a machine token cannot manage tokens. {instead}"))
}

// MARK: Sign-in data

/// Opens the sign-in data at `path`, or returns `None` when there is no file.
async fn open(path: &Path) -> CliResult<Option<AuthStore>> {
    AuthStore::open_existing(path)
        .await
        .map_err(|e| unusable(path, &e))
}

/// Everybody's tokens.
async fn everybodys(store: &AuthStore, path: &Path) -> CliResult<Vec<Listed>> {
    let records = store.tokens(None).await.map_err(|e| unusable(path, &e))?;
    Ok(records
        .into_iter()
        .map(|record| {
            let user = record.user.clone();
            Listed::new(Some(&user), record.into())
        })
        .collect())
}

/// The error for sign-in data that cannot be read or changed.
fn unusable(path: &Path, error: &StoreError) -> CliError {
    CliError::Arg(format!(
        "cannot use the sign-in data in {}: {error}",
        path.display()
    ))
}

/// The error for a name to revoke where there is no sign-in data.
fn no_data(path: &Path) -> CliError {
    bc_api::BcError::NotFound(format!("there is no sign-in data at {}", path.display())).into()
}

// MARK: Choosing and showing

/// The one token that `target` names: the one with that ID, else the live one
/// with that name, else the expired one.
fn only(tokens: Vec<Listed>, target: &str) -> CliResult<Listed> {
    let now = Timestamp::now();
    let (mut found, others): (Vec<_>, Vec<_>) = tokens
        .into_iter()
        .partition(|token| token.info.id == target);
    if found.is_empty() {
        let (live, expired): (Vec<_>, Vec<_>) = others
            .into_iter()
            .filter(|token| token.info.name == target)
            .partition(|token| token.info.expires_at > now);
        found = if live.is_empty() { expired } else { live };
    }
    if found.len() > 1 {
        let lines: Vec<String> = found.iter().map(one_line).collect();
        return Err(CliError::Arg(format!(
            "{} tokens are named {target:?}, so none was revoked. Revoke one by its ID:\n  {}",
            found.len(),
            lines.join("\n  ")
        )));
    }
    found.pop().ok_or_else(|| no_token(target))
}

/// What tells a token apart from others of its name.
fn one_line(Listed { user, info }: &Listed) -> String {
    let owner = user
        .as_ref()
        .map_or_else(String::new, |name| format!(", user {name}"));
    format!(
        "{}  {}{owner}, expires {}",
        info.id,
        kind(info.kind),
        date(info.expires_at)
    )
}

/// The one person that `who` names.
fn one_person<'a>(accounts: &'a [Account], who: &Who) -> CliResult<&'a Account> {
    let name = match who {
        Who::Name(name) => name,
        Who::Id(id) => {
            return accounts
                .iter()
                .find(|account| account.user.id == *id)
                .ok_or_else(|| {
                    bc_api::BcError::NotFound(format!("no user has the ID {id}")).into()
                });
        }
    };
    // Compared as shown, since that is what can be typed.
    let found: Vec<&Account> = accounts
        .iter()
        .filter(|account| printable(&account.user.name) == *name)
        .collect();
    match found.as_slice() {
        [account] => Ok(account),
        [] => {
            // The name sorts them, and the ID tells two of a name apart.
            let known: BTreeSet<(String, i64)> = accounts
                .iter()
                .map(|account| (printable(&account.user.name), account.user.id))
                .collect();
            let names = if known.is_empty() {
                "Nobody has signed in.".to_owned()
            } else {
                let joined: Vec<String> = known
                    .into_iter()
                    .map(|(known_name, id)| format!("{known_name} (ID {id})"))
                    .collect();
                format!("Known users: {}", joined.join(", "))
            };
            Err(bc_api::BcError::NotFound(format!("no user is called {name:?}. {names}")).into())
        }
        several => {
            let lines: Vec<String> = several
                .iter()
                .map(|account| {
                    format!(
                        "{}  {}  live sessions: {}, live tokens: {}",
                        account.user.id,
                        printable(&account.issuer),
                        account.sessions,
                        account.tokens
                    )
                })
                .collect();
            Err(CliError::Arg(format!(
                "more than one user is called {name:?}, so nothing was ended. End one with \
                 `token revoke --user-id <ID>`:\n  {}",
                lines.join("\n  ")
            )))
        }
    }
}

/// Says which file a revocation changes, which need not be the one that the
/// server reads.
#[expect(clippy::print_stderr, reason = "CLI output")]
fn name_the_file(path: &Path) {
    eprintln!("Sign-in data: {}", path.display());
}

/// The error for a name or ID that no token has.
fn no_token(target: &str) -> CliError {
    bc_api::BcError::NotFound(format!("no token has the ID or name {target:?}")).into()
}

/// When a token made now with `--expires span` stops working, by the calendar
/// of this machine's time zone.
fn expiry(span: &str) -> CliResult<Timestamp> {
    let refused = || {
        CliError::Arg(format!(
            "--expires {span:?} is not a span of time from now, such as 90d or 1y"
        ))
    };
    let parsed: Span = span.parse().map_err(|_not_a_span| refused())?;
    if !parsed.is_positive() {
        return Err(refused());
    }
    let end = ZonedDateTime::now()
        .checked_add(parsed)
        .map_err(|_too_far| refused())?;
    Ok(end.timestamp())
}

/// The day of `time` on this machine.
fn date(time: Timestamp) -> String {
    time.to_zoned_datetime(TimeZone::system())
        .date()
        .to_string()
}

/// The word for a kind of token.
const fn kind(kind: TokenKind) -> &'static str {
    match kind {
        TokenKind::Login => "login",
        TokenKind::Machine => "machine",
    }
}
