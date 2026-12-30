//! The OIDC provider that signs people in.
//!
//! The flow is the authorisation code one, with PKCE, `state` and `nonce`. The
//! provider is first contacted when somebody signs in, so the server starts
//! without it.

use core::error::Error;
use core::pin::Pin;
use core::time::Duration;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::PoisonError;
use std::time::Instant;

use axum::http::Response;
use axum::http::StatusCode;
use bc_api::BcError;
use bc_config::ServerAuth;
use openidconnect::AsyncHttpClient;
use openidconnect::AuthorizationCode;
use openidconnect::ClaimsVerificationError;
use openidconnect::Client;
use openidconnect::ClientId;
use openidconnect::ClientSecret;
use openidconnect::CsrfToken;
use openidconnect::DiscoveryError;
use openidconnect::EmptyExtraTokenFields;
use openidconnect::EndpointMaybeSet;
use openidconnect::EndpointNotSet;
use openidconnect::EndpointSet;
use openidconnect::HttpRequest;
use openidconnect::HttpResponse;
use openidconnect::IdTokenFields;
use openidconnect::IssuerUrl;
use openidconnect::Nonce;
use openidconnect::PkceCodeChallenge;
use openidconnect::PkceCodeVerifier;
use openidconnect::RedirectUrl;
use openidconnect::RequestTokenError;
use openidconnect::Scope;
use openidconnect::SignatureVerificationError;
use openidconnect::StandardErrorResponse;
use openidconnect::StandardTokenResponse;
use openidconnect::TokenResponse as _;
use openidconnect::core::CoreAuthDisplay;
use openidconnect::core::CoreAuthPrompt;
use openidconnect::core::CoreAuthenticationFlow;
use openidconnect::core::CoreErrorResponseType;
use openidconnect::core::CoreGenderClaim;
use openidconnect::core::CoreJsonWebKey;
use openidconnect::core::CoreJweContentEncryptionAlgorithm;
use openidconnect::core::CoreJwsSigningAlgorithm;
use openidconnect::core::CoreProviderMetadata;
use openidconnect::core::CoreRevocableToken;
use openidconnect::core::CoreRevocationErrorResponse;
use openidconnect::core::CoreTokenIntrospectionResponse;
use openidconnect::core::CoreTokenType;
use url::Url;

use crate::auth::visible;

/// How long the provider may take to answer one request.
const TIMEOUT: Duration = Duration::from_secs(10);

/// How long a person may take to sign in at the provider.
pub(crate) const PENDING_LIFETIME: Duration = Duration::from_mins(10);

/// Most sign-ins in progress. A new one replaces the oldest.
const MAX_PENDING: usize = 1024;

/// Random bytes in a `state` and a `nonce`.
const RANDOM_BYTES: u32 = 32;

/// The error codes of OAuth 2.0 and OIDC that a log may repeat.
const ERROR_CODES: [&str; 17] = [
    "access_denied",
    "account_selection_required",
    "consent_required",
    "interaction_required",
    "invalid_client",
    "invalid_grant",
    "invalid_request",
    "invalid_request_object",
    "invalid_request_uri",
    "invalid_scope",
    "login_required",
    "request_not_supported",
    "server_error",
    "temporarily_unavailable",
    "unauthorized_client",
    "unsupported_grant_type",
    "unsupported_response_type",
];

/// Why the provider did not sign somebody in.
///
/// The text is for the log. It never holds a code, token or other secret.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ProviderError {
    /// The provider does not answer, or answers that it is not working.
    #[error("cannot reach the provider: {0}")]
    Unreachable(String),
    /// The provider refused, or its answer cannot be trusted.
    #[error("{0}")]
    Refused(String),
}

/// A person the provider has signed in.
#[derive(Debug)]
pub(crate) struct Person {
    /// The provider's ID for the person.
    pub subject: String,
    /// What to call them.
    pub name: String,
    /// The groups they belong to.
    pub groups: Vec<String>,
}

/// The `groups` claim, which is not a standard one.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct Groups {
    /// The groups, empty when the provider sends no such claim.
    #[serde(default)]
    groups: Vec<String>,
}

impl openidconnect::AdditionalClaims for Groups {}

/// The answer to a code exchange, whose ID token has a `groups` claim.
type TokenAnswer = StandardTokenResponse<
    IdTokenFields<
        Groups,
        EmptyExtraTokenFields,
        CoreGenderClaim,
        CoreJweContentEncryptionAlgorithm,
        CoreJwsSigningAlgorithm,
    >,
    CoreTokenType,
>;

/// The library's client for a discovered provider.
type OidcClient = Client<
    Groups,
    CoreAuthDisplay,
    CoreGenderClaim,
    CoreJweContentEncryptionAlgorithm,
    CoreJsonWebKey,
    CoreAuthPrompt,
    StandardErrorResponse<CoreErrorResponseType>,
    TokenAnswer,
    CoreTokenIntrospectionResponse,
    CoreRevocableToken,
    CoreRevocationErrorResponse,
    EndpointSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointMaybeSet,
    EndpointMaybeSet,
>;

// MARK: Provider

/// The configured provider, and the sign-ins in progress there.
pub(crate) struct Provider {
    /// Sends the requests to the provider.
    http: HttpClient,
    /// The provider's URL, exactly as configured.
    issuer: IssuerUrl,
    /// The client ID.
    client_id: ClientId,
    /// The client secret.
    client_secret: ClientSecret,
    /// Where the provider sends the browser back to.
    callback: RedirectUrl,
    /// What discovery found, once it has succeeded.
    discovered: Mutex<Option<Arc<OidcClient>>>,
    /// Sign-ins in progress.
    pending: Mutex<PendingSignIns>,
}

impl Provider {
    /// Prepares to sign people in, without contacting the provider.
    ///
    /// # Arguments
    ///
    /// * `config` - The sign-in settings.
    /// * `client_secret` - The secret of the configured client.
    ///
    /// # Returns
    ///
    /// The provider.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Internal`] if a configured URL is not valid or the
    /// HTTP client cannot be set up.
    pub(crate) fn new(config: &ServerAuth, client_secret: ClientSecret) -> Result<Self, BcError> {
        let issuer = IssuerUrl::new(config.issuer().to_owned())
            .map_err(|e| BcError::Internal(format!("server.auth.issuer is not a URL: {e}")))?;
        let callback = config
            .public_url()
            .join("auth/callback")
            .map_err(|e| BcError::Internal(format!("server.auth.public-url has no path: {e}")))?;
        // A redirect could send the client secret to another server.
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(TIMEOUT)
            .build()
            .map_err(|e| {
                BcError::Internal(format!("cannot set up the sign-in client: {}", chain(&e)))
            })?;
        Ok(Self {
            http: HttpClient(http),
            issuer,
            client_id: ClientId::new(config.client_id().to_owned()),
            client_secret,
            callback: RedirectUrl::from_url(callback),
            discovered: Mutex::new(None),
            pending: Mutex::new(PendingSignIns::default()),
        })
    }

    /// Begins a sign-in.
    ///
    /// # Arguments
    ///
    /// * `return_to` - The local path to open once signed in.
    ///
    /// # Returns
    ///
    /// The provider's page to send the browser to, and the `state` that the
    /// browser must hold when it comes back.
    ///
    /// # Errors
    ///
    /// Returns [`ProviderError`] if the provider has not been discovered yet
    /// and cannot be now.
    pub(crate) async fn begin(&self, return_to: &str) -> Result<(Url, String), ProviderError> {
        let client = self.client().await?;
        let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
        let (url, state, nonce) = client
            .authorize_url(
                CoreAuthenticationFlow::AuthorizationCode,
                || CsrfToken::new_random_len(RANDOM_BYTES),
                || Nonce::new_random_len(RANDOM_BYTES),
            )
            .add_scope(Scope::new("profile".to_owned()))
            .set_pkce_challenge(challenge)
            .url();
        let sign_in = PendingSignIn {
            state: state.secret().clone(),
            nonce,
            verifier,
            return_to: return_to.to_owned(),
            begun: Instant::now(),
        };
        lock(&self.pending).insert(sign_in);
        Ok((url, state.into_secret()))
    }

    /// Takes the sign-in in progress that `state` names, which ends it.
    ///
    /// # Arguments
    ///
    /// * `state` - The value [`begin`](Self::begin) returned.
    ///
    /// # Returns
    ///
    /// The sign-in, or `None` when there is none or it began too long ago.
    pub(crate) fn take(&self, state: &str) -> Option<PendingSignIn> {
        lock(&self.pending).take(state, Instant::now())
    }

    /// Exchanges a code for the person who signed in.
    ///
    /// # Arguments
    ///
    /// * `sign_in` - The sign-in, from [`take`](Self::take).
    /// * `code` - The code the provider gave the browser.
    ///
    /// # Returns
    ///
    /// The person, as the verified ID token describes them.
    ///
    /// # Errors
    ///
    /// Returns [`ProviderError::Unreachable`] if the provider does not answer,
    /// and [`ProviderError::Refused`] if it refuses the code or its ID token
    /// does not verify.
    pub(crate) async fn finish(
        &self,
        sign_in: PendingSignIn,
        code: String,
    ) -> Result<Person, ProviderError> {
        let client = self.client().await?;
        let answer = client
            .exchange_code(AuthorizationCode::new(code))
            .map_err(|_e| refused("the provider names no token endpoint"))?
            .set_pkce_verifier(sign_in.verifier)
            .request_async(&self.http)
            .await
            .map_err(exchange_error)?;
        let id_token = answer
            .id_token()
            .ok_or_else(|| refused("the provider sent no ID token"))?;

        let first = id_token.claims(&client.id_token_verifier(), &sign_in.nonce);
        // The provider may have changed its keys since discovery.
        let renewed;
        let outcome = if matches!(
            first,
            Err(ClaimsVerificationError::SignatureVerification(
                SignatureVerificationError::NoMatchingKey
            ))
        ) {
            renewed = self.discover().await?;
            id_token.claims(&renewed.id_token_verifier(), &sign_in.nonce)
        } else {
            first
        };
        let claims = outcome.map_err(|e| verification_error(&e))?;
        let subject = claims.subject().to_string();
        let name = claims
            .preferred_username()
            .map(|sent| visible(sent))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| subject.clone());
        Ok(Person {
            name,
            subject,
            groups: claims.additional_claims().groups.clone(),
        })
    }

    /// The client for the provider, which is discovered on first use.
    async fn client(&self) -> Result<Arc<OidcClient>, ProviderError> {
        let known = lock(&self.discovered).clone();
        match known {
            Some(client) => Ok(client),
            None => self.discover().await,
        }
    }

    /// Fetches the provider's endpoints and keys, and remembers them.
    async fn discover(&self) -> Result<Arc<OidcClient>, ProviderError> {
        let metadata = CoreProviderMetadata::discover_async(self.issuer.clone(), &self.http)
            .await
            .map_err(|e| discovery_error(&e))?;
        let client = Arc::new(
            Client::from_provider_metadata(
                metadata,
                self.client_id.clone(),
                Some(self.client_secret.clone()),
            )
            .set_redirect_uri(self.callback.clone()),
        );
        *lock(&self.discovered) = Some(Arc::clone(&client));
        Ok(client)
    }
}

/// Locks `mutex`. A panic elsewhere cannot leave its value half-changed.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

// MARK: Sign-ins in progress

/// A sign-in that waits for the browser to come back from the provider.
pub(crate) struct PendingSignIn {
    /// The value that names the sign-in.
    state: String,
    /// The value that the ID token must repeat.
    nonce: Nonce,
    /// The secret half of the PKCE challenge.
    verifier: PkceCodeVerifier,
    /// The local path to open once signed in.
    return_to: String,
    /// When it began.
    begun: Instant,
}

impl PendingSignIn {
    /// Returns the local path to open once signed in.
    pub(crate) fn return_to(&self) -> &str {
        &self.return_to
    }
}

/// Sign-ins in progress, oldest first.
#[derive(Default)]
struct PendingSignIns(VecDeque<PendingSignIn>);

impl PendingSignIns {
    /// Adds `sign_in`, dropping the oldest when there are too many.
    fn insert(&mut self, sign_in: PendingSignIn) {
        self.drop_expired(sign_in.begun);
        if self.0.len() >= MAX_PENDING {
            self.0.pop_front();
        }
        self.0.push_back(sign_in);
    }

    /// Removes the sign-in that `state` names, unless it has expired by `now`.
    fn take(&mut self, state: &str, now: Instant) -> Option<PendingSignIn> {
        self.drop_expired(now);
        let index = self.0.iter().position(|sign_in| sign_in.state == state)?;
        self.0.remove(index)
    }

    /// Drops the sign-ins that have expired by `now`.
    fn drop_expired(&mut self, now: Instant) {
        while self
            .0
            .front()
            .is_some_and(|oldest| now.saturating_duration_since(oldest.begun) >= PENDING_LIFETIME)
        {
            self.0.pop_front();
        }
    }
}

// MARK: Errors

/// A [`ProviderError::Refused`] with this text.
fn refused(reason: &str) -> ProviderError {
    ProviderError::Refused(reason.to_owned())
}

/// The error code `code`, or a fixed text when it is not a known one.
///
/// # Arguments
///
/// * `code` - What the provider or the browser sent as `error`.
///
/// # Returns
///
/// A text that is safe to log.
pub(crate) fn known_code(code: &str) -> &'static str {
    ERROR_CODES
        .into_iter()
        .find(|&known| known == code)
        .unwrap_or("an unknown error code")
}

/// Why discovery failed. The answers it reads hold no secret.
fn discovery_error(error: &DiscoveryError<HttpError>) -> ProviderError {
    if let DiscoveryError::Request(e) = error {
        ProviderError::Unreachable(chain(e))
    } else {
        ProviderError::Refused(format!("discovery failed: {}", chain(error)))
    }
}

/// Why a code exchange failed.
///
/// The provider's own text is left out, because it may quote the code or a
/// token.
fn exchange_error(
    error: RequestTokenError<HttpError, StandardErrorResponse<CoreErrorResponseType>>,
) -> ProviderError {
    match error {
        RequestTokenError::Request(e) => ProviderError::Unreachable(chain(&e)),
        RequestTokenError::ServerResponse(answer) => ProviderError::Refused(format!(
            "the provider refused the code: {}",
            known_code(answer.error().as_ref())
        )),
        RequestTokenError::Parse(..) | RequestTokenError::Other(_) => {
            refused("the provider's answer to the code cannot be read")
        }
    }
}

/// Why an ID token does not verify, without the nonce or the token.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the text of any other failure is not known to be free of secrets"
)]
fn verification_error(error: &ClaimsVerificationError) -> ProviderError {
    match error {
        ClaimsVerificationError::InvalidNonce(_) => {
            refused("the ID token belongs to another sign-in")
        }
        ClaimsVerificationError::Expired(_)
        | ClaimsVerificationError::InvalidAudience(_)
        | ClaimsVerificationError::InvalidIssuer(_)
        | ClaimsVerificationError::SignatureVerification(_) => {
            ProviderError::Refused(format!("the ID token does not verify: {}", chain(error)))
        }
        _ => refused("the ID token does not verify"),
    }
}

/// An error's text followed by that of each of its causes.
fn chain(error: &dyn Error) -> String {
    core::iter::successors(Some(error), |&e| e.source())
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(": ")
}

// MARK: HTTP

/// The workspace's `reqwest`, which is newer than the one the library can use.
struct HttpClient(reqwest::Client);

/// Why a request to the provider got no usable answer.
#[derive(Debug, thiserror::Error)]
enum HttpError {
    /// The request or its answer did not get through.
    #[error(transparent)]
    Transport(#[from] reqwest::Error),
    /// The provider, or a proxy in front of it, is not working.
    #[error("it answered {0}")]
    Unavailable(StatusCode),
}

impl<'c> AsyncHttpClient<'c> for HttpClient {
    type Error = HttpError;
    type Future = Pin<Box<dyn Future<Output = Result<HttpResponse, HttpError>> + Send + 'c>>;

    fn call(&'c self, request: HttpRequest) -> Self::Future {
        Box::pin(async move {
            let mut answer = self.0.execute(request.try_into()?).await?;
            if answer.status().is_server_error() {
                return Err(HttpError::Unavailable(answer.status()));
            }
            let status = answer.status();
            let headers = core::mem::take(answer.headers_mut());
            let mut response = Response::new(answer.bytes().await?.to_vec());
            *response.status_mut() = status;
            *response.headers_mut() = headers;
            Ok(response)
        })
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    /// A sign-in named `state` that began at `begun`.
    fn sign_in(state: usize, begun: Instant) -> PendingSignIn {
        PendingSignIn {
            state: state.to_string(),
            nonce: Nonce::new(String::new()),
            verifier: PkceCodeVerifier::new(String::new()),
            return_to: "/".to_owned(),
            begun,
        }
    }

    #[rstest]
    #[case::in_time(1, Duration::from_secs(599), true)]
    #[case::too_late(1, Duration::from_mins(10), false)]
    #[case::one_of_the_most_kept(MAX_PENDING, Duration::ZERO, true)]
    #[case::displaced(MAX_PENDING + 1, Duration::ZERO, false)]
    fn the_first_sign_in_is_kept(
        #[case] begun: usize,
        #[case] elapsed: Duration,
        #[case] kept: bool,
    ) {
        let start = Instant::now();
        let mut pending = PendingSignIns::default();
        for state in 0..begun {
            pending.insert(sign_in(state, start));
        }
        let now = start.checked_add(elapsed).expect("a time soon");
        assert_eq!(pending.take("0", now).is_some(), kept);
    }
}
