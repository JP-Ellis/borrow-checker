//! Runs commands over HTTP on a BorrowChecker server.

use core::net::IpAddr;
use core::time::Duration;
use std::sync::Once;

use bc_api::BcError;
use bc_api::Command;
use bc_api::Reply;
use bc_api::StoredUpload;
use bc_config::Token;
use bc_config::TokenFor;
use percent_encoding::AsciiSet;
use percent_encoding::NON_ALPHANUMERIC;
use percent_encoding::utf8_percent_encode;
use reqwest::StatusCode;
use reqwest::Url;
use reqwest::header;

use crate::credentials::Credentials;
use crate::error::CliError;
use crate::error::CliResult;

/// How long to wait for a connection. The answer has no limit, because an
/// import can take minutes.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// What a URL path segment percent-encodes: all but RFC 3986's unreserved
/// characters.
const SEGMENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

// MARK: Selection

/// Where the token for a server came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TokenSource {
    /// `BC_TOKEN`, or `[remote] token`.
    Configured,
    /// The [`Credentials`] file.
    Stored,
    /// There is no token.
    None,
}

/// The server a command runs on, and the token to send it.
///
/// [`bc_config::RemoteSection::token_for`] decides whether this server may
/// receive the configured token. The stored token is used when no configured
/// one is sent.
#[derive(Debug, Clone)]
pub struct Remote {
    /// The server's address, which holds no credentials.
    pub url: Url,
    /// The token to send.
    pub token: Option<Token>,
    /// Where [`token`](Self::token) came from.
    pub source: TokenSource,
    /// Whether the config file holds a token for another server, and this one
    /// gets none.
    pub token_withheld: bool,
}

impl Remote {
    /// Chooses the server: `--server`, else `BC_SERVER`, else `[remote] url`.
    ///
    /// # Arguments
    ///
    /// * `flag` - The value of `--server`, if given.
    /// * `settings` - Settings whose `[remote]` table includes the environment.
    /// * `credentials` - The stored tokens, read only if a server is selected
    ///   and no configured token goes to it.
    ///
    /// # Returns
    ///
    /// The server, or `None` for the local ledger. An empty value of either
    /// source selects the local ledger.
    ///
    /// # Errors
    ///
    /// Returns [`CliError::Arg`] for an address [`parse_url`] refuses, or a
    /// credentials file that [`Credentials::get`] refuses.
    pub fn select(
        flag: Option<&str>,
        settings: &bc_config::Settings,
        credentials: &Credentials,
    ) -> CliResult<Option<Self>> {
        let Some((raw, named_by)) = address(flag, settings) else {
            return Ok(None);
        };
        let url = parse_url(raw, named_by)?;
        let configured = settings.remote().token_for(&url);
        let (token, source) = if let TokenFor::Send(token) = configured {
            (Some(token.clone()), TokenSource::Configured)
        } else if let Some(stored) = credentials.get(&url)? {
            (Some(stored.token), TokenSource::Stored)
        } else {
            (None, TokenSource::None)
        };
        let token_withheld = token.is_none() && matches!(configured, TokenFor::Withheld);
        Ok(Some(Self {
            url,
            token,
            source,
            token_withheld,
        }))
    }

    /// Says on stderr what the user must know before a request goes to this
    /// server: that the configured token is not sent, and that a server
    /// elsewhere over `http://` is not encrypted.
    #[expect(clippy::print_stderr, reason = "CLI output")]
    pub fn warn_before_sending(&self) {
        self.note_withheld_token();
        let url = &self.url;
        if url.scheme() == "http" && !is_loopback(url) {
            let exposed = if self.token.is_some() {
                "the token and the ledger's data cross"
            } else {
                "the ledger's data crosses"
            };
            eprintln!("warning: {url} is not encrypted, so {exposed} the network in clear");
        }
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

/// The address of the selected server and where it was given, or `None` for
/// the local ledger. The arguments are those of [`Remote::select`].
pub fn address<'a>(
    flag: Option<&'a str>,
    settings: &'a bc_config::Settings,
) -> Option<(&'a str, &'static str)> {
    let (raw, named_by) = match flag {
        Some(raw) => (raw, "--server"),
        None => (
            settings.remote().url().unwrap_or_default(),
            "BC_SERVER or [remote] url",
        ),
    };
    (!raw.is_empty()).then_some((raw, named_by))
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
pub(crate) fn parse_url(raw: &str, source: &str) -> CliResult<Url> {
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
pub(crate) fn is_loopback(url: &Url) -> bool {
    url.host_str().is_some_and(|host| {
        host == "localhost"
            || host
                .trim_matches(['[', ']'])
                .parse::<IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
    })
}

// MARK: Failure

/// Why a request to a server got no reply, by what it means for the next one.
///
/// Each holds the error to show the user.
#[derive(Debug)]
#[non_exhaustive]
pub enum Failure {
    /// The server refused this request, and may accept another.
    Refused(BcError),
    /// The server refuses this client, or the address is not a BorrowChecker
    /// server. Every request would fail so.
    Rejected(BcError),
    /// There was no connection, so nothing was sent.
    Unreached(BcError),
    /// The server may have carried the request out.
    Unknown(BcError),
}

impl Failure {
    /// The error to show the user.
    fn into_error(self) -> BcError {
        match self {
            Self::Refused(error)
            | Self::Rejected(error)
            | Self::Unreached(error)
            | Self::Unknown(error) => error,
        }
    }
}

/// What a request does, as far as its failures are worded by it.
struct Operation {
    /// Whether it changes stored data.
    writes: bool,
    /// What to do when a write may have been carried out.
    uncertain: &'static str,
    /// What was too large, and what to do about it.
    too_large: &'static str,
}

impl Operation {
    /// Storing a statement.
    const UPLOAD: Self = Self {
        writes: true,
        uncertain: "The file may have been stored. Run the same command again: it accepts a \
                    file that is already there. If the connection is lost again, check the \
                    token and the size of the file.",
        too_large: "the file as too large. Split the statement into smaller files, or copy it \
                    into the documents folder on the server. A proxy in front of the server can \
                    have a lower limit than the server.",
    };

    /// Running command `C`.
    const fn command<C>() -> Self
    where
        C: Command,
    {
        Self {
            writes: C::WRITES,
            uncertain: "The change may have been made. Check the ledger before you run the \
                        command again.",
            too_large: "the request as too large. To apply an edited export, export a smaller \
                        window with --from and --until, and apply that.",
        }
    }

    /// The failure that says `problem`, and that a write may have happened.
    fn unknown(&self, problem: &str) -> Failure {
        Failure::Unknown(BcError::Internal(if self.writes {
            format!("{problem} {}", self.uncertain)
        } else {
            problem.to_owned()
        }))
    }
}

// MARK: Client

/// Sends commands to a server's `POST /rpc/{name}`, and statements to its
/// `PUT /uploads/{profile}/{filename}`.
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
    /// Prepares a client, without connecting. It uses [`http_client`].
    ///
    /// # Arguments
    ///
    /// * `remote` - The server and the token to send it.
    ///
    /// # Errors
    ///
    /// Returns [`CliError::Arg`] if the TLS setup fails.
    pub fn new(remote: Remote) -> CliResult<Self> {
        let http = http_client()?;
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
    /// The first request says on stderr when the configured token is not sent,
    /// and warns about a server elsewhere over `http://`. The first write prints
    /// the server's address there.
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
    /// Returns the command's own [`BcError`], or one that says what went wrong
    /// between here and the server. After a write whose outcome is unknown, the
    /// message says so.
    pub async fn call<C>(&self, args: C::Args) -> Result<Reply<C::Output>, BcError>
    where
        C: Command,
    {
        let body = serde_json::to_vec(&args)
            .map_err(|e| BcError::Internal(format!("cannot encode the request: {e}")))?;
        let request = self
            .http
            .post(endpoint(self.url(), &["rpc", C::NAME]))
            .header(header::CONTENT_TYPE, "application/json")
            .body(body);
        tracing::debug!(command = C::NAME, url = %self.url(), "running on the server");
        self.send(request, &Operation::command::<C>())
            .await
            .map_err(Failure::into_error)
    }

    /// Stores a statement on the server, sending it at most once.
    ///
    /// It prints the same notes on stderr as [`Self::call`].
    ///
    /// # Arguments
    ///
    /// * `profile` - The import profile's name.
    /// * `file_name` - The name to store the statement under.
    /// * `bytes` - The statement.
    ///
    /// # Returns
    ///
    /// The name, and whether the same file was already there.
    ///
    /// # Errors
    ///
    /// Returns the [`Failure`], which tells a refusal of this file from one
    /// that the next file would meet too.
    pub async fn store_upload(
        &self,
        profile: &str,
        file_name: &str,
        bytes: Vec<u8>,
    ) -> Result<Reply<StoredUpload>, Failure> {
        // A URL drops these segments, even percent-encoded.
        if matches!(profile, "" | "." | "..") {
            return Err(Failure::Rejected(BcError::Validation(format!(
                "a server cannot be sent the profile name {profile:?}"
            ))));
        }
        let request = self
            .http
            .put(endpoint(self.url(), &["uploads", profile, file_name]))
            .body(bytes);
        tracing::debug!(profile, file_name, url = %self.url(), "uploading to the server");
        self.send(request, &Operation::UPLOAD).await
    }

    /// Sends `request` once, with the token and the contract hash.
    ///
    /// # Errors
    ///
    /// Returns the [`Failure`], worded for `operation`.
    async fn send<T>(
        &self,
        request: reqwest::RequestBuilder,
        operation: &Operation,
    ) -> Result<Reply<T>, Failure>
    where
        T: serde::de::DeserializeOwned,
    {
        self.announce(operation);
        let mut stamped = request.header(bc_api::CONTRACT_HASH_HEADER, bc_api::contract_hash());
        if let Some(token) = &self.remote.token {
            stamped = stamped.bearer_auth(token.expose());
        }
        let response = stamped
            .send()
            .await
            .map_err(|e| self.unanswered(operation, &e))?;
        let status = response.status();
        let location = response.headers().get(header::LOCATION).cloned();
        let bytes = response
            .bytes()
            .await
            .map_err(|e| self.unanswered(operation, &e))?;
        if status.is_success() {
            return serde_json::from_slice(&bytes).map_err(|_not_a_reply| {
                operation.unknown(&format!(
                    "{} answered with something other than a BorrowChecker reply. Check the \
                     address, and that both machines have the same version.",
                    self.url()
                ))
            });
        }
        if status.is_redirection() {
            return Err(Failure::Rejected(self.redirected(location.as_ref())));
        }
        Err(self.refused(operation, status, serde_json::from_slice(&bytes).ok()))
    }

    /// Prints what the user must know before `operation` is sent, once each.
    #[expect(clippy::print_stderr, reason = "CLI output")]
    fn announce(&self, operation: &Operation) {
        self.warned.call_once(|| self.remote.warn_before_sending());
        if operation.writes {
            self.announced
                .call_once(|| eprintln!("server: {}", self.url()));
        }
    }

    // MARK: Failures

    /// The failure of a request that got no whole answer.
    fn unanswered(&self, operation: &Operation, error: &reqwest::Error) -> Failure {
        let cause = root_cause(error);
        if error.is_connect() {
            return Failure::Unreached(BcError::Internal(format!(
                "cannot connect to {}: {cause}",
                self.url()
            )));
        }
        operation.unknown(&format!("lost the connection to {}: {cause}.", self.url()))
    }

    /// The failure for an answer of `status`, with the server's own error if
    /// the body held one.
    fn refused(
        &self,
        operation: &Operation,
        status: StatusCode,
        error: Option<BcError>,
    ) -> Failure {
        let url = self.url();
        let problem = match (status, error) {
            (StatusCode::UNAUTHORIZED, _) if self.remote.source == TokenSource::Configured => {
                format!(
                    "{url} refused the token in BC_TOKEN or [remote] token. It must be the \
                     server's own [server] token or a token from borrow-checker token create."
                )
            }
            (StatusCode::UNAUTHORIZED, _) => {
                format!("{url} wants you to sign in. Run borrow-checker login {url}")
            }
            // The client sends no `Origin`, so the server's own 403 is about the
            // host name.
            (StatusCode::FORBIDDEN, Some(_)) => format!(
                "{url} does not answer to the name {}. Add it to [server] allowed-hosts in \
                 the server's config.",
                url.host_str().unwrap_or_default()
            ),
            (StatusCode::PAYLOAD_TOO_LARGE, _) => {
                return Failure::Refused(BcError::Validation(format!(
                    "{url} refused {}",
                    operation.too_large
                )));
            }
            (_, Some(own @ BcError::ContractMismatch(_))) => return Failure::Rejected(own),
            (_, Some(own)) => return Failure::Refused(own),
            (_, None) => {
                let foreign = format!(
                    "{url} answered HTTP {status}, which did not come from BorrowChecker. Check \
                     the address and any proxy in front of the server."
                );
                // A proxy can give up on a server that is still at work.
                if status.is_server_error() {
                    return operation.unknown(&foreign);
                }
                foreign
            }
        };
        Failure::Rejected(BcError::Internal(problem))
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

/// The HTTP client that every request to a server goes through.
///
/// It goes straight to the server: the proxy variables of the environment are
/// ignored, since a proxy could repeat a write or read the token.
///
/// # Errors
///
/// Returns [`CliError::Arg`] if the TLS setup fails.
pub(crate) fn http_client() -> CliResult<reqwest::Client> {
    reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        // A redirect could carry the token to another server.
        .redirect(reqwest::redirect::Policy::none())
        // A second attempt could record a transaction twice. The HTTP library
        // also repeats a request when a connection it kept from an earlier one
        // turns out to be closed, so it keeps none.
        .retry(reqwest::retry::never())
        .pool_max_idle_per_host(0)
        .no_proxy()
        .build()
        .map_err(|e| CliError::Arg(format!("cannot set up the HTTP client: {}", root_cause(&e))))
}

/// The URL of the path `segments`, below any path in `base`.
pub(crate) fn endpoint(base: &Url, segments: &[&str]) -> Url {
    let mut url = base.clone();
    let mut path = url.path().trim_end_matches('/').to_owned();
    for segment in segments {
        path.push('/');
        path.extend(utf8_percent_encode(segment, SEGMENT));
    }
    url.set_path(&path);
    url
}

/// The text of the innermost error, which names the cause and no URL.
pub(crate) fn root_cause(error: &reqwest::Error) -> String {
    let mut cause: &dyn core::error::Error = error;
    while let Some(source) = cause.source() {
        cause = source;
    }
    cause.to_string()
}
