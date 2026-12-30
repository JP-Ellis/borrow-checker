//! Calls a server's `/auth/` routes.

use core::time::Duration;

use bc_api::AuthInfo;
use bc_api::BcError;
use bc_api::CreatedToken;
use bc_api::DeviceCode;
use bc_api::DevicePoll;
use bc_api::DevicePollSecret;
use bc_api::DeviceStart;
use bc_api::NewToken;
use bc_api::TokenInfo;
use bc_config::Token;
use reqwest::Method;
use reqwest::StatusCode;
use reqwest::Url;
use reqwest::header;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::CliError;
use crate::error::CliResult;
use crate::remote::endpoint;
use crate::remote::http_client;
use crate::remote::root_cause;

/// How long to wait for a whole answer. None of these routes takes long.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// Why a call got no answer to use. No variant holds a secret.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum AuthError {
    /// There was no connection, or it was lost before the whole answer.
    #[error("cannot reach {url}: {cause}")]
    Unreached {
        /// The server's address.
        url: Url,
        /// What went wrong.
        cause: String,
    },
    /// The answer was an error status.
    #[error(
        "{url} answered HTTP {status}{}",
        .detail.as_ref().map_or_else(
            || ", which did not come from BorrowChecker. Check the address".to_owned(),
            |words| format!(": {words}"),
        )
    )]
    Refused {
        /// The server's address.
        url: Url,
        /// The status of the answer.
        status: StatusCode,
        /// The server's own words, or `None` if the body was not BorrowChecker's.
        detail: Option<String>,
    },
    /// A successful answer did not hold what the route gives.
    #[error("{url} gave an answer that is not BorrowChecker's. Check the address")]
    Unreadable {
        /// The server's address.
        url: Url,
    },
}

impl AuthError {
    /// Whether the answer had the status `expected`.
    #[must_use = "compares without changing anything"]
    pub fn is_status(&self, expected: StatusCode) -> bool {
        matches!(self, Self::Refused { status, .. } if *status == expected)
    }

    /// Whether the server itself answered with the status `expected`. A proxy
    /// in front of it can give the same status.
    #[must_use = "compares without changing anything"]
    pub fn is_own_status(&self, expected: StatusCode) -> bool {
        matches!(
            self,
            Self::Refused { status, detail: Some(_), .. } if *status == expected
        )
    }
}

impl From<AuthError> for CliError {
    fn from(error: AuthError) -> Self {
        Self::Arg(error.to_string())
    }
}

/// `text` without its control characters, which could drive a terminal. Every
/// text from a server goes through this before it is shown or stored.
#[must_use = "returns the cleaned text"]
pub fn printable(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

/// A client of one server's sign-in routes, with at most one token.
pub struct AuthClient {
    /// Follows no redirect and repeats no request.
    http: reqwest::Client,
    /// The server's address.
    url: Url,
    /// The token to send, if any.
    token: Option<Token>,
}

impl AuthClient {
    /// Prepares a client, without connecting.
    ///
    /// # Arguments
    ///
    /// * `url` - The server's address.
    /// * `token` - The token to send with every call.
    ///
    /// # Errors
    ///
    /// Returns [`CliError::Arg`] if the TLS setup fails.
    pub fn new(url: Url, token: Option<Token>) -> CliResult<Self> {
        Ok(Self {
            http: http_client()?,
            url,
            token,
        })
    }

    /// `GET /auth/me`: who the token signs in as.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError`], with status 401 for a token the server refuses.
    pub async fn me(&self) -> Result<AuthInfo, AuthError> {
        self.read(self.request(Method::GET, &["auth", "me"])).await
    }

    /// `POST /auth/device`: asks to sign this computer in.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError`], with status 404 on a server without sign-in and
    /// 429 when too many computers are signing in.
    pub async fn start(&self, computer: &DeviceStart) -> Result<DeviceCode, AuthError> {
        self.post(&["auth", "device"], computer).await
    }

    /// `POST /auth/device/poll`: asks how a login stands.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError`].
    pub async fn poll(&self, login: &DevicePollSecret) -> Result<DevicePoll, AuthError> {
        self.post(&["auth", "device", "poll"], login).await
    }

    /// `GET /auth/tokens`: lists the caller's tokens.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError`].
    #[expect(dead_code, reason = "no command lists tokens")]
    pub async fn tokens(&self) -> Result<Vec<TokenInfo>, AuthError> {
        self.read(self.request(Method::GET, &["auth", "tokens"]))
            .await
    }

    /// `POST /auth/tokens`: makes a machine token.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError`].
    #[expect(dead_code, reason = "no command makes tokens")]
    pub async fn create(&self, token: &NewToken) -> Result<CreatedToken, AuthError> {
        self.post(&["auth", "tokens"], token).await
    }

    /// `DELETE /auth/tokens/{id}`: revokes one of the caller's tokens.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError`].
    #[expect(dead_code, reason = "no command revokes a token by ID")]
    pub async fn revoke(&self, id: &str) -> Result<(), AuthError> {
        self.send(self.request(Method::DELETE, &["auth", "tokens", id]))
            .await
            .map(drop)
    }

    /// `POST /auth/logout`: ends the client's own login token.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError`].
    pub async fn logout(&self) -> Result<(), AuthError> {
        self.send(self.request(Method::POST, &["auth", "logout"]))
            .await
            .map(drop)
    }

    /// `POST /auth/everywhere`: ends every session and token of the caller.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError`].
    pub async fn everywhere(&self) -> Result<(), AuthError> {
        self.send(self.request(Method::POST, &["auth", "everywhere"]))
            .await
            .map(drop)
    }

    /// A request to the path `segments`, with the token.
    fn request(&self, method: Method, segments: &[&str]) -> reqwest::RequestBuilder {
        let request = self
            .http
            .request(method, endpoint(&self.url, segments))
            .timeout(REQUEST_TIMEOUT);
        match &self.token {
            Some(token) => request.bearer_auth(token.expose()),
            None => request,
        }
    }

    /// Posts `body` as JSON and reads the answer.
    async fn post<B, T>(&self, segments: &[&str], body: &B) -> Result<T, AuthError>
    where
        B: Serialize,
        T: DeserializeOwned,
    {
        let json = serde_json::to_vec(body).map_err(|_unencodable| self.unreadable())?;
        let request = self
            .request(Method::POST, segments)
            .header(header::CONTENT_TYPE, "application/json")
            .body(json);
        self.read(request).await
    }

    /// Sends `request` and reads its JSON answer.
    async fn read<T>(&self, request: reqwest::RequestBuilder) -> Result<T, AuthError>
    where
        T: DeserializeOwned,
    {
        let body = self.send(request).await?;
        serde_json::from_slice(&body).map_err(|_not_ours| self.unreadable())
    }

    /// Sends `request` once, and returns the body of a successful answer.
    async fn send(&self, request: reqwest::RequestBuilder) -> Result<Vec<u8>, AuthError> {
        let unreached = |e: reqwest::Error| AuthError::Unreached {
            url: self.url.clone(),
            cause: root_cause(&e),
        };
        let response = request.send().await.map_err(unreached)?;
        let status = response.status();
        let body = response.bytes().await.map_err(unreached)?;
        if status.is_success() {
            return Ok(body.into());
        }
        let detail = serde_json::from_slice::<BcError>(&body)
            .ok()
            .map(|error| printable(&CliError::from(error).to_string()));
        Err(AuthError::Refused {
            url: self.url.clone(),
            status,
            detail,
        })
    }

    /// The error for an answer that cannot be read.
    fn unreadable(&self) -> AuthError {
        AuthError::Unreadable {
            url: self.url.clone(),
        }
    }
}
