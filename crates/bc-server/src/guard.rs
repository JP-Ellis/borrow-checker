//! Request guards: who may call, and protection against DNS rebinding and
//! cross-site calls.
//!
//! A page on another site must not reach the server through the visitor's
//! browser. [`host`] refuses a `Host` that a rebinding attack would carry.
//! [`rpc`] and [`upload`] then check a bearer token when the request has one.
//! Otherwise they require a session when sign-in is on, and refuse what a
//! browser would send cross-site without a CORS preflight. Last, they refuse a
//! client that says it was built from another API contract.
//!
//! Each refusal is a `BcError` JSON body under its own status (401, 403, 409
//! or 415), so a client decodes it like any other error.

use std::net::Ipv4Addr;
use std::net::Ipv6Addr;
use std::sync::Arc;

use axum::body::HttpBody as _;
use axum::extract::Request;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::HeaderValue;
use axum::http::StatusCode;
use axum::http::header;
use axum::http::uri::Authority;
use axum::middleware::Next;
use axum::response::IntoResponse as _;
use axum::response::Response;
use bc_api::BcError;
use bc_config::Token;
use subtle::ConstantTimeEq as _;

use crate::Shared;
use crate::auth::Auth;
use crate::auth::Caller;
use crate::auth::caller::caller;
use crate::auth::caller::unauthorized as sign_in_needed;

// MARK: Middleware

/// Refuses a request unless its `Host`, and every `X-Forwarded-Host` entry,
/// is an IP literal, `localhost`, one of the configured `allowed-hosts` or the
/// host of `[server.auth] public-url`, with any port.
///
/// A DNS-rebinding page reaches the server under the attacker's hostname,
/// so its `Host` names that hostname. Behind a reverse proxy that rewrites
/// `Host` to name its backend, the attacker's hostname moves to
/// `X-Forwarded-Host`.
pub(crate) async fn host(State(shared): State<Arc<Shared>>, req: Request, next: Next) -> Response {
    let answers = |h: &str| {
        HostPort::parse(h).is_some_and(|a| {
            a.is_ip()
                || a.host == "localhost"
                || shared.allowed_hosts.contains(&a.host)
                || shared
                    .auth
                    .as_ref()
                    .is_some_and(|auth| auth.is_public_host(&a.host))
        })
    };
    let forwarded_ok = req
        .headers()
        .get_all("x-forwarded-host")
        .iter()
        .all(|value| {
            value
                .to_str()
                .is_ok_and(|v| v.split(',').map(str::trim).all(answers))
        });
    let allowed = request_host(&req).is_some_and(answers) && forwarded_ok;
    if allowed {
        next.run(req).await
    } else {
        refuse(
            StatusCode::FORBIDDEN,
            "the Host header names a host this server does not answer; add it to \
             [server] allowed-hosts",
        )
    }
}

/// Refuses an RPC request that has a wrong bearer token, needs a session, is
/// cross-site or is not JSON.
///
/// With sign-in on, a request without a bearer token must have a live session
/// (401), and the handler finds the [`Caller`] in the request's extensions.
///
/// A request with a bearer token passes or fails on it: a wrong one is 401
/// however same-origin the request looks. The right one stands in for the
/// same-origin check, and the client must then send the hash of this server's
/// API contract (409). Without a token the hash may be absent, as from a
/// browser or `curl`, but a different one is still 409.
///
/// A cross-site HTML form or `fetch` without a preflight can send only
/// `text/plain`, `multipart/form-data` or `application/x-www-form-urlencoded`.
/// Requiring `application/json` forces a preflight, which the server never
/// answers. The `Sec-Fetch-Site` and `Origin` checks refuse a cross-site
/// request outright. An `Origin` must match `Host` or `X-Forwarded-Host`.
pub(crate) async fn rpc(
    State(shared): State<Arc<Shared>>,
    mut req: Request,
    next: Next,
) -> Response {
    if let Some(response) = refusal(&shared, &mut req).await {
        return response;
    }
    if !is_json(req.headers()) {
        return not_json("RPC requests must have Content-Type: application/json");
    }
    next.run(req).await
}

/// Refuses an upload that has a wrong bearer token, needs a session or is
/// cross-site, as [`rpc`] does.
///
/// It takes any content type. A browser sends a cross-site `PUT` only after a
/// preflight.
pub(crate) async fn upload(
    State(shared): State<Arc<Shared>>,
    mut req: Request,
    next: Next,
) -> Response {
    match refusal(&shared, &mut req).await {
        Some(response) => response,
        None => next.run(req).await,
    }
}

/// Refuses a request to an `/auth/` route whose sender is not signed in or is a
/// machine token, that is cross-site, or whose body is not JSON. Answers 404
/// when sign-in is off.
///
/// Every route that manages tokens is behind this, so a leaked machine token
/// cannot extend itself.
///
/// The contract hash is not checked, so that a client of another version can
/// still sign out. The handler finds the [`Caller`] in the request's
/// extensions.
pub(crate) async fn signed_in(
    State(shared): State<Arc<Shared>>,
    mut req: Request,
    next: Next,
) -> Response {
    let Some(auth) = &shared.auth else {
        return no_sign_in();
    };
    let from = match identify(auth, &mut req).await {
        Ok(from) => from,
        Err(response) => return response,
    };
    if from == Credential::Machine {
        return refuse(
            StatusCode::FORBIDDEN,
            "a machine token cannot sign out or manage tokens",
        );
    }
    if from == Credential::Session
        && let Some(response) = cross_site(&req)
    {
        return response;
    }
    if !req.body().is_end_stream() && !is_json(req.headers()) {
        return not_json("a request body must have Content-Type: application/json");
    }
    next.run(req).await
}

/// The answer to a request whose caller, contract hash or origin is refused.
async fn refusal(shared: &Shared, req: &mut Request) -> Option<Response> {
    if let Some(auth) = &shared.auth {
        return match identify(auth, req).await {
            Ok(Credential::Session) => browser_refusal(req),
            Ok(Credential::Login | Credential::Machine) => contract_mismatch(req.headers()),
            Err(response) => Some(response),
        };
    }
    let headers = req.headers();
    match bearer(headers, shared.token.as_ref()) {
        Bearer::Absent => browser_refusal(req),
        Bearer::Valid => contract_mismatch(headers),
        Bearer::Invalid => Some(unauthorized(shared.token.is_some())),
    }
}

/// The answer to a request without a bearer token whose origin or contract
/// hash is refused. The hash may be absent.
fn browser_refusal(req: &Request) -> Option<Response> {
    let headers = req.headers();
    cross_site(req).or_else(|| {
        headers
            .contains_key(bc_api::CONTRACT_HASH_HEADER)
            .then(|| contract_mismatch(headers))?
    })
}

// MARK: Framing

/// Forbids any page to frame a response. An app on a sibling subdomain is
/// same-site, so its frame would hold a live session.
///
/// Every response gets it, so no page can be left out.
pub(crate) async fn no_framing(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("frame-ancestors 'none'"),
    );
    response
}

// MARK: Sign-in

/// What a signed-in request proved its caller with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Credential {
    /// The cookie of a browser session, which a browser also sends along with
    /// another site's request.
    Session,
    /// The bearer token of a person's computer.
    Login,
    /// The bearer token of a program.
    Machine,
}

/// Finds the [`Caller`] of a request and puts it in the request's extensions.
///
/// # Errors
///
/// Returns the 401 for a request without a valid session or token, and the 500
/// for a store that cannot be read.
async fn identify(auth: &Auth, req: &mut Request) -> Result<Credential, Response> {
    let found = caller(auth, req.headers())
        .await?
        .ok_or_else(|| sign_in_needed(auth))?;
    let credential = match found {
        Caller::Session { .. } => Credential::Session,
        Caller::Login { .. } => Credential::Login,
        Caller::Machine { .. } => Credential::Machine,
    };
    req.extensions_mut().insert(found);
    Ok(credential)
}

// MARK: Bearer token

/// What a request's `Authorization` headers amount to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bearer {
    /// No bearer token. Another scheme counts as none, because a browser
    /// repeats the `Basic` sign-in of a proxy in front of the server.
    Absent,
    /// The server's token.
    Valid,
    /// Some other token, or any token when the server has none.
    Invalid,
}

/// Compares every bearer token in `headers` with the server's.
fn bearer(headers: &HeaderMap, token: Option<&Token>) -> Bearer {
    let mut found = Bearer::Absent;
    for value in headers.get_all(header::AUTHORIZATION) {
        let Some(presented) = bearer_value(value) else {
            continue;
        };
        // Takes the same time wherever the two first differ. Only a difference
        // in length shows.
        let matches = token.is_some_and(|t| bool::from(t.expose().as_bytes().ct_eq(presented)));
        if !matches {
            return Bearer::Invalid;
        }
        found = Bearer::Valid;
    }
    found
}

/// The token of a `Bearer` credential, or `None` under another scheme.
pub(crate) fn bearer_value(value: &HeaderValue) -> Option<&[u8]> {
    let bytes = value.as_bytes();
    let (scheme, rest) =
        bytes.split_at(bytes.iter().position(|&b| b == b' ').unwrap_or(bytes.len()));
    scheme
        .eq_ignore_ascii_case(b"bearer")
        .then(|| rest.trim_ascii())
}

/// The 401 for a wrong token, which neither the body nor the log repeats.
fn unauthorized(configured: bool) -> Response {
    let message = if configured {
        "the bearer token is not this server's [server] token"
    } else {
        "this server accepts no bearer token; set [server] token in its config"
    };
    tracing::warn!("refused a request: {message}");
    let mut response = refuse(StatusCode::UNAUTHORIZED, message);
    response
        .headers_mut()
        .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    response
}

/// The 409 for a client whose contract hash is missing or not this server's.
fn contract_mismatch(headers: &HeaderMap) -> Option<Response> {
    let problem = match headers.get(bc_api::CONTRACT_HASH_HEADER) {
        Some(hash) if hash == bc_api::contract_hash() => return None,
        Some(_) => "the client and the server were built from different versions",
        None => "the request has no X-Contract-Hash header",
    };
    let error = BcError::ContractMismatch(format!(
        "{problem}; install the same BorrowChecker version on both machines"
    ));
    Some((crate::status_for(&error), axum::Json(error)).into_response())
}

// MARK: Same origin

/// The 403 for a request that another site made through a browser.
fn cross_site(req: &Request) -> Option<Response> {
    let headers = req.headers();
    if header_str(headers, "sec-fetch-site").is_some_and(|s| s.eq_ignore_ascii_case("cross-site")) {
        return Some(refuse(
            StatusCode::FORBIDDEN,
            "cross-site requests are refused",
        ));
    }
    if headers.contains_key(header::ORIGIN) {
        let origin = header_str(headers, header::ORIGIN.as_str());
        // A reverse proxy may rewrite `Host` and name the browser's host in
        // `X-Forwarded-Host`. A cross-site page cannot set that header without
        // a preflight, which the server never answers.
        let forwarded = header_str(headers, "x-forwarded-host")
            .and_then(|h| h.split(',').next())
            .map(str::trim);
        let same = origin.is_some_and(|o| {
            request_host(req)
                .into_iter()
                .chain(forwarded)
                .any(|h| same_origin(o, h))
        });
        if !same {
            return Some(refuse(
                StatusCode::FORBIDDEN,
                "the Origin header does not match the Host; cross-origin requests are refused",
            ));
        }
    }
    None
}

// MARK: Helpers

/// A `BcError::Validation` JSON body under `status`.
pub(crate) fn refuse(status: StatusCode, message: &str) -> Response {
    (status, axum::Json(BcError::Validation(message.to_owned()))).into_response()
}

/// The 404 of an `/auth/` route when the server signs nobody in.
pub(crate) fn no_sign_in() -> Response {
    let error = BcError::NotFound("this server has no sign-in".to_owned());
    (crate::status_for(&error), axum::Json(error)).into_response()
}

/// The 415 for a request that is not JSON.
fn not_json(message: &str) -> Response {
    refuse(StatusCode::UNSUPPORTED_MEDIA_TYPE, message)
}

/// The header's value, when present and visible ASCII.
fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}

/// The `Host` header, or the URI authority an HTTP/2 request carries instead.
pub(crate) fn request_host(req: &Request) -> Option<&str> {
    header_str(req.headers(), header::HOST.as_str())
        .or_else(|| req.uri().authority().map(Authority::as_str))
}

/// Whether `Content-Type` is `application/json`, parameters allowed.
fn is_json(headers: &HeaderMap) -> bool {
    header_str(headers, header::CONTENT_TYPE.as_str()).is_some_and(|ct| {
        ct.split(';')
            .next()
            .is_some_and(|essence| essence.trim().eq_ignore_ascii_case("application/json"))
    })
}

/// Whether `origin` (`scheme://host[:port]`) names the same host and port as
/// `host`, taking the scheme's default port where either omits it.
pub(crate) fn same_origin(origin: &str, host: &str) -> bool {
    let Some((scheme, rest)) = origin.split_once("://") else {
        return false;
    };
    let default = if scheme.eq_ignore_ascii_case("http") {
        80
    } else if scheme.eq_ignore_ascii_case("https") {
        443
    } else {
        return false;
    };
    match (HostPort::parse(rest), HostPort::parse(host)) {
        (Some(o), Some(h)) => {
            o.host == h.host && o.port.unwrap_or(default) == h.port.unwrap_or(default)
        }
        _ => false,
    }
}

/// A `host[:port]` pair from `Host`, `Origin` or `X-Forwarded-Host`, with the
/// host lowercased and any trailing root dot removed. An IPv6 host keeps its
/// brackets.
#[derive(Debug, PartialEq, Eq)]
struct HostPort {
    /// The hostname or IP literal.
    host: String,
    /// The port, when given.
    port: Option<u16>,
}

impl HostPort {
    /// Parses `host`, `host:port`, `[v6]` or `[v6]:port`; `None` when
    /// malformed.
    fn parse(s: &str) -> Option<Self> {
        // The port starts after the IPv6 literal's `]`, or at the last `:`.
        let split = if s.starts_with('[') {
            s.find(']')?.checked_add(1)?
        } else {
            s.rfind(':').unwrap_or(s.len())
        };
        let (raw_host, raw_port) = s.split_at_checked(split)?;
        let port = match raw_port {
            "" => None,
            p => Some(p.strip_prefix(':')?.parse().ok()?),
        };
        let host = raw_host.trim_end_matches('.').to_ascii_lowercase();
        (!host.is_empty()).then_some(Self { host, port })
    }

    /// Whether the host is an IPv4 literal or a bracketed IPv6 literal.
    fn is_ip(&self) -> bool {
        match self
            .host
            .strip_prefix('[')
            .and_then(|h| h.strip_suffix(']'))
        {
            Some(v6) => v6.parse::<Ipv6Addr>().is_ok(),
            None => self.host.parse::<Ipv4Addr>().is_ok(),
        }
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::name("Ledger.Example.", Some(("ledger.example", None)))]
    #[case::name_port("nas:7171", Some(("nas", Some(7171))))]
    #[case::v4("127.0.0.1:80", Some(("127.0.0.1", Some(80))))]
    #[case::v6("[::1]:7171", Some(("[::1]", Some(7171))))]
    #[case::v6_no_port("[::1]", Some(("[::1]", None)))]
    #[case::bad_port("nas:http", None)]
    #[case::empty("", None)]
    #[case::unclosed("[::1", None)]
    fn authorities_parse(#[case] s: &str, #[case] parts: Option<(&str, Option<u16>)>) {
        let expected = parts.map(|(host, port)| HostPort {
            host: host.to_owned(),
            port,
        });
        assert_eq!(HostPort::parse(s), expected);
    }

    #[rstest]
    #[case::v4("192.168.1.5:7171", true)]
    #[case::v6("[fd7a:115c:a1e0::1]", true)]
    #[case::unbracketed_v6("::1", false)]
    #[case::name("evil.example", false)]
    #[case::numeric_name("127.0.0.1.evil.example", false)]
    fn ip_literals_are_recognised(#[case] s: &str, #[case] expected: bool) {
        assert_eq!(HostPort::parse(s).is_some_and(|a| a.is_ip()), expected);
    }

    #[rstest]
    #[case::same("http://127.0.0.1:7171", "127.0.0.1:7171", true)]
    #[case::default_port("http://nas", "nas:80", true)]
    #[case::case("http://NAS:7171", "nas:7171", true)]
    #[case::other_port("http://127.0.0.1:1420", "127.0.0.1:7171", false)]
    #[case::other_host("http://evil.example:7171", "127.0.0.1:7171", false)]
    #[case::https_default("https://nas", "nas:80", false)]
    #[case::null("null", "127.0.0.1:7171", false)]
    #[case::scheme("file://x", "x", false)]
    fn origins_compare_by_host_and_port(
        #[case] origin: &str,
        #[case] host: &str,
        #[case] expected: bool,
    ) {
        assert_eq!(same_origin(origin, host), expected);
    }
}
