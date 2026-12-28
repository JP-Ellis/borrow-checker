//! Runs commands over HTTP on a BorrowChecker server.

use core::net::IpAddr;
use core::time::Duration;
use std::sync::Once;

use bc_api::BcError;
use bc_api::Command;
use bc_api::Reply;
use bc_config::Token;
use bc_config::TokenFor;
use reqwest::StatusCode;
use reqwest::Url;
use reqwest::header;

use crate::error::CliError;
use crate::error::CliResult;

/// How long to wait for a connection. The answer has no limit, because an
/// import can take minutes.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// What a failed write says when the server may have carried it out.
const UNCERTAIN: &str =
    "The change may have been made. Check the ledger before you run the command again.";

// MARK: Selection

/// The server a command runs on, and the token to send it.
///
/// [`bc_config::RemoteSection::token_for`] decides whether this server may
/// receive the configured token.
#[derive(Debug, Clone)]
pub struct Remote {
    /// The server's address, which holds no credentials.
    pub url: Url,
    /// `BC_TOKEN`, or the `[remote] token` meant for this server.
    pub token: Option<Token>,
    /// Whether the config file holds a token for another server.
    pub token_withheld: bool,
}

impl Remote {
    /// Chooses the server: `--server`, else `BC_SERVER`, else `[remote] url`.
    ///
    /// # Arguments
    ///
    /// * `flag` - The value of `--server`, if given.
    /// * `settings` - Settings whose `[remote]` table includes the environment.
    ///
    /// # Returns
    ///
    /// The server, or `None` for the local ledger. An empty value of either
    /// source selects the local ledger.
    ///
    /// # Errors
    ///
    /// Returns [`CliError::Arg`] for an address [`parse_url`] refuses.
    pub fn select(flag: Option<&str>, settings: &bc_config::Settings) -> CliResult<Option<Self>> {
        let (raw, source) = match flag {
            Some(raw) => (raw, "--server"),
            None => (
                settings.remote().url().unwrap_or_default(),
                "BC_SERVER or [remote] url",
            ),
        };
        if raw.is_empty() {
            return Ok(None);
        }
        let url = parse_url(raw, source)?;
        let (token, token_withheld) = match settings.remote().token_for(&url) {
            TokenFor::Send(token) => (Some(token.clone()), false),
            TokenFor::Withheld => (None, true),
            TokenFor::Unset => (None, false),
        };
        Ok(Some(Self {
            url,
            token,
            token_withheld,
        }))
    }

    /// Says on stderr that the configured token is not sent, if that is so.
    #[expect(clippy::print_stderr, reason = "CLI output")]
    pub fn note_withheld_token(&self) {
        if self.token_withheld {
            eprintln!(
                "note: the token in the config file goes only to the [remote] url beside it, so \
                 {} gets none. To send this server a token, set BC_TOKEN.",
                self.url
            );
        }
    }
}

/// Parses a server's address.
///
/// No error quotes `raw`, which may hold a password.
///
/// # Arguments
///
/// * `raw` - The address as given.
/// * `source` - Where it was given, for the error.
///
/// # Errors
///
/// Returns [`CliError::Arg`] unless `raw` is an `http` or `https` URL without
/// credentials, a query or a fragment.
fn parse_url(raw: &str, source: &str) -> CliResult<Url> {
    let refuse = |why: &str| {
        Err(CliError::Arg(format!(
            "the server address in {source} {why}"
        )))
    };
    if raw.contains('@') {
        return refuse(
            "must not hold a user name or password; put the server's token in BC_TOKEN or \
             [remote] token",
        );
    }
    let url = match Url::parse(raw) {
        Ok(url) if matches!(url.scheme(), "http" | "https") => url,
        Err(e) if raw.contains("://") => return refuse(&format!("is not a valid URL: {e}")),
        _ => return refuse("must start with http:// or https://"),
    };
    if url.query().is_some() || url.fragment().is_some() {
        return refuse("must end after the host, port and path");
    }
    Ok(url)
}

/// Whether `url` names this machine, so that nothing crosses a network.
fn is_loopback(url: &Url) -> bool {
    url.host_str().is_some_and(|host| {
        host == "localhost"
            || host
                .trim_matches(['[', ']'])
                .parse::<IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
    })
}

// MARK: Client

/// Sends commands to a server's `POST /rpc/{name}`.
#[non_exhaustive]
pub struct RemoteClient {
    /// Follows no redirect and repeats no request.
    http: reqwest::Client,
    /// The server, and the token to send it.
    remote: Remote,
    /// Done once the user knows that the connection is not encrypted, or that
    /// the configured token is not sent.
    warned: Once,
    /// Done once the user knows which server a write goes to.
    announced: Once,
}

impl RemoteClient {
    /// Prepares a client, without connecting.
    ///
    /// It goes straight to the server: the proxy variables of the environment
    /// are ignored, since a proxy could repeat a write or read the token.
    ///
    /// # Arguments
    ///
    /// * `remote` - The server and the token to send it.
    ///
    /// # Errors
    ///
    /// Returns [`CliError::Arg`] if the TLS setup fails.
    pub fn new(remote: Remote) -> CliResult<Self> {
        let http = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            // A redirect could carry the token to another server.
            .redirect(reqwest::redirect::Policy::none())
            // A second attempt could record a transaction twice. The HTTP
            // library also repeats a request when a connection it kept from an
            // earlier one turns out to be closed, so it keeps none.
            .retry(reqwest::retry::never())
            .pool_max_idle_per_host(0)
            .no_proxy()
            .build()
            .map_err(|e| {
                CliError::Arg(format!("cannot set up the HTTP client: {}", root_cause(&e)))
            })?;
        Ok(Self {
            http,
            remote,
            warned: Once::new(),
            announced: Once::new(),
        })
    }

    /// The server's address.
    #[must_use = "returns the address without connecting to it"]
    pub fn url(&self) -> &Url {
        &self.remote.url
    }

    /// Runs command `C` on the server, sending it at most once.
    ///
    /// The first call says on stderr when the configured token is not sent, and
    /// warns about a server elsewhere over `http://`. The first write prints the
    /// server's address there.
    ///
    /// # Arguments
    ///
    /// * `args` - The command's typed arguments.
    ///
    /// # Returns
    ///
    /// The command's output, with any warnings the call raised.
    ///
    /// # Errors
    ///
    /// Returns the command's own [`BcError`], or a [`BcError::Internal`] that
    /// says what went wrong between here and the server. After a write whose
    /// outcome is unknown, the message says so.
    pub async fn call<C>(&self, args: C::Args) -> Result<Reply<C::Output>, BcError>
    where
        C: Command,
    {
        let body = serde_json::to_vec(&args)
            .map_err(|e| BcError::Internal(format!("cannot encode the request: {e}")))?;
        self.announce::<C>();
        let mut request = self
            .http
            .post(self.endpoint(C::NAME))
            .header(header::CONTENT_TYPE, "application/json")
            .header(bc_api::CONTRACT_HASH_HEADER, bc_api::contract_hash())
            .body(body);
        if let Some(token) = &self.remote.token {
            request = request.bearer_auth(token.expose());
        }
        tracing::debug!(command = C::NAME, url = %self.url(), "running on the server");
        let response = request.send().await.map_err(|e| self.unanswered::<C>(&e))?;
        let status = response.status();
        let location = response.headers().get(header::LOCATION).cloned();
        let bytes = response
            .bytes()
            .await
            .map_err(|e| self.unanswered::<C>(&e))?;
        if status.is_success() {
            return serde_json::from_slice(&bytes).map_err(|_not_a_reply| {
                failure::<C>(
                    format!(
                        "{} answered with something other than a BorrowChecker reply. Check the \
                         address, and that both machines have the same version.",
                        self.url()
                    ),
                    true,
                )
            });
        }
        if status.is_redirection() {
            return Err(self.redirected(location.as_ref()));
        }
        Err(self.refused::<C>(status, serde_json::from_slice(&bytes).ok()))
    }

    /// The URL of the command called `name`, below any path in the address.
    fn endpoint(&self, name: &str) -> Url {
        let mut url = self.url().clone();
        let path = format!("{}/rpc/{name}", url.path().trim_end_matches('/'));
        url.set_path(&path);
        url
    }

    /// Prints what the user must know before `C` is sent, once each.
    #[expect(clippy::print_stderr, reason = "CLI output")]
    fn announce<C>(&self)
    where
        C: Command,
    {
        let url = self.url();
        self.warned.call_once(|| {
            self.remote.note_withheld_token();
            if url.scheme() == "http" && !is_loopback(url) {
                let exposed = if self.remote.token.is_some() {
                    "the token and the ledger's data cross"
                } else {
                    "the ledger's data crosses"
                };
                eprintln!("warning: {url} is not encrypted, so {exposed} the network in clear");
            }
        });
        if C::WRITES {
            self.announced.call_once(|| eprintln!("server: {url}"));
        }
    }

    // MARK: Failures

    /// The error for a request that got no whole answer.
    fn unanswered<C>(&self, error: &reqwest::Error) -> BcError
    where
        C: Command,
    {
        let cause = root_cause(error);
        if error.is_connect() {
            return BcError::Internal(format!("cannot connect to {}: {cause}", self.url()));
        }
        failure::<C>(
            format!("lost the connection to {}: {cause}.", self.url()),
            true,
        )
    }

    /// The error for an answer of `status`, with the server's own error if the
    /// body held one.
    fn refused<C>(&self, status: StatusCode, error: Option<BcError>) -> BcError
    where
        C: Command,
    {
        let url = self.url();
        let (problem, may_have_run) = match (status, error) {
            (StatusCode::UNAUTHORIZED, _) if self.remote.token.is_some() => (
                format!(
                    "{url} refused the token in BC_TOKEN or [remote] token. It must be the \
                     server's own [server] token."
                ),
                false,
            ),
            (StatusCode::UNAUTHORIZED, _) => (
                format!(
                    "{url} wants a token. Put the server's [server] token in BC_TOKEN, or in \
                     [remote] token beside this server's [remote] url."
                ),
                false,
            ),
            // The client sends no `Origin`, so the server's own 403 is about the
            // host name.
            (StatusCode::FORBIDDEN, Some(_)) => (
                format!(
                    "{url} does not answer to the name {}. Add it to [server] allowed-hosts in \
                     the server's config.",
                    url.host_str().unwrap_or_default()
                ),
                false,
            ),
            (StatusCode::PAYLOAD_TOO_LARGE, _) => (
                format!(
                    "{url} refused the request as too large. To apply an edited export, export \
                     a smaller window with --from and --until, and apply that."
                ),
                false,
            ),
            (_, Some(own)) => return own,
            (_, None) => (
                format!(
                    "{url} answered HTTP {status}, which did not come from BorrowChecker. Check \
                     the address and any proxy in front of the server."
                ),
                // A proxy can give up on a server that is still at work.
                status.is_server_error(),
            ),
        };
        failure::<C>(problem, may_have_run)
    }

    /// The error for a redirect, naming the site it points at.
    fn redirected(&self, location: Option<&header::HeaderValue>) -> BcError {
        let target = location
            .and_then(|value| self.url().join(value.to_str().ok()?).ok())
            .map_or_else(String::new, |url| {
                format!(" to {}", url.origin().ascii_serialization())
            });
        BcError::Internal(format!(
            "{} redirects{target}, and the CLI follows no redirect. Give the server's own address.",
            self.url()
        ))
    }
}

/// The error that says `problem`, and whether a write may have happened.
fn failure<C>(problem: String, may_have_run: bool) -> BcError
where
    C: Command,
{
    if C::WRITES && may_have_run {
        BcError::Internal(format!("{problem} {UNCERTAIN}"))
    } else {
        BcError::Internal(problem)
    }
}

/// The text of the innermost error, which names the cause and no URL.
fn root_cause(error: &reqwest::Error) -> String {
    let mut cause: &dyn core::error::Error = error;
    while let Some(source) = cause.source() {
        cause = source;
    }
    cause.to_string()
}
