//! Sign-in settings from the `[server.auth]` table.

use std::path::Path;
use std::path::PathBuf;

use url::Host;
use url::Url;

use crate::ConfigError;

/// Raw deserialized `[server.auth]` settings. Every key is optional here, so
/// that a missing one is reported by its full name.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) struct RawServerAuth {
    /// URL of the OIDC issuer.
    issuer: Option<String>,
    /// OIDC client ID.
    client_id: Option<String>,
    /// File holding the OIDC client secret.
    client_secret_file: Option<String>,
    /// URL the browser uses to reach the server.
    public_url: Option<String>,
    /// Group a person must belong to.
    group: Option<String>,
}

/// How the server signs people in, from the `[server.auth]` section.
#[derive(Debug, Clone, serde::Serialize)]
#[non_exhaustive]
pub struct ServerAuth {
    /// URL of the OIDC issuer, as configured.
    issuer: String,
    /// OIDC client ID.
    client_id: String,
    /// File holding the OIDC client secret.
    client_secret_file: PathBuf,
    /// URL the browser uses to reach the server, with no path.
    public_url: Url,
    /// Group a person must belong to.
    group: String,
}

impl ServerAuth {
    /// Returns the URL of the OIDC issuer, exactly as configured.
    ///
    /// It is text because OIDC compares issuers as strings, and [`Url`] would
    /// add a slash to one without a path.
    #[inline]
    #[must_use = "returns the issuer URL without contacting it"]
    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    /// Returns the OIDC client ID.
    #[inline]
    #[must_use = "returns the OIDC client ID and changes nothing"]
    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    /// Returns the absolute path of the file holding the client secret.
    #[inline]
    #[must_use = "returns the secret file's path without reading it"]
    pub fn client_secret_file(&self) -> &Path {
        &self.client_secret_file
    }

    /// Returns the URL the browser uses to reach the server.
    ///
    /// # Returns
    ///
    /// An `https` URL, or an `http` one on loopback, with the path `/`.
    #[inline]
    #[must_use = "returns the public URL without connecting to it"]
    pub fn public_url(&self) -> &Url {
        &self.public_url
    }

    /// Returns the group a person must belong to.
    #[inline]
    #[must_use = "returns the required group and checks nothing"]
    pub fn group(&self) -> &str {
        &self.group
    }
}

impl RawServerAuth {
    /// Checks that every key is set and parses the URLs and path.
    ///
    /// The secret file is not read.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::Validation`] naming the first key that is
    /// missing, empty or not valid.
    pub(crate) fn validate(self) -> Result<ServerAuth, ConfigError> {
        let issuer = required("issuer", self.issuer)?;
        check_issuer(&issuer)?;
        let client_id = required("client-id", self.client_id)?;
        let client_secret_file =
            PathBuf::from(required("client-secret-file", self.client_secret_file)?);
        if !client_secret_file.is_absolute() {
            return Err(invalid("client-secret-file", "must be an absolute path"));
        }
        let public_url = parse_public_url(&required("public-url", self.public_url)?)?;
        let group = required("group", self.group)?;
        Ok(ServerAuth {
            issuer,
            client_id,
            client_secret_file,
            public_url,
            group,
        })
    }
}

/// Returns an error about `server.auth.{key}`.
///
/// # Arguments
///
/// * `key` - The key within `[server.auth]`.
/// * `problem` - What is wrong with it, without quoting its value.
///
/// # Returns
///
/// A [`ConfigError::Validation`].
fn invalid(key: &str, problem: &str) -> ConfigError {
    ConfigError::Validation(format!("server.auth.{key} {problem}"))
}

/// Returns the value of a key that must be set.
///
/// # Arguments
///
/// * `key` - The key within `[server.auth]`.
/// * `value` - The configured value, if any.
///
/// # Returns
///
/// The value.
///
/// # Errors
///
/// Returns [`ConfigError::Validation`] when the value is missing or empty.
fn required(key: &str, value: Option<String>) -> Result<String, ConfigError> {
    value
        .filter(|v| !v.is_empty())
        .ok_or_else(|| invalid(key, "must be set"))
}

/// Parses the URL at `key`, whose value the error does not quote.
///
/// # Arguments
///
/// * `key` - The key within `[server.auth]`.
/// * `raw` - The configured value.
///
/// # Returns
///
/// The parsed URL.
///
/// # Errors
///
/// Returns [`ConfigError::Validation`] when `raw` is not an absolute URL.
fn parse_url(key: &str, raw: &str) -> Result<Url, ConfigError> {
    Url::parse(raw).map_err(|e| invalid(key, &format!("is not a URL: {e}")))
}

/// Checks that the URL at `key` is `https`, or `http` on loopback.
///
/// # Arguments
///
/// * `key` - The key within `[server.auth]`.
/// * `url` - The parsed value.
///
/// # Errors
///
/// Returns [`ConfigError::Validation`] for any other URL.
fn require_https(key: &str, url: &Url) -> Result<(), ConfigError> {
    let loopback = match url.host() {
        Some(Host::Domain(name)) => name == "localhost",
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    };
    if url.scheme() == "https" || url.scheme() == "http" && loopback {
        Ok(())
    } else {
        Err(invalid(key, "must be https, except on loopback"))
    }
}

/// Checks `server.auth.issuer`.
///
/// The issuer is compared as text at sign-in, so it must already be the URL
/// that the parser reads it as. The one exception is a bare host, which the
/// parser ends with a slash.
///
/// # Arguments
///
/// * `raw` - The configured value.
///
/// # Errors
///
/// Returns [`ConfigError::Validation`] when `raw` is not a URL, is not `https`
/// (or `http` on loopback), holds a user name, password, query or fragment, or
/// differs from the URL it parses to.
fn check_issuer(raw: &str) -> Result<(), ConfigError> {
    let url = parse_url("issuer", raw)?;
    require_https("issuer", &url)?;
    if has_user_info(&url) || url.query().is_some() || url.fragment().is_some() {
        return Err(invalid(
            "issuer",
            "must not hold a user name, query or fragment",
        ));
    }
    let bare_host = url.path() == "/" && url.as_str().strip_suffix('/') == Some(raw);
    if url.as_str() != raw && !bare_host {
        return Err(invalid(
            "issuer",
            "must be written as a normal URL, such as https://host/path",
        ));
    }
    Ok(())
}

/// Whether `url` holds a user name or password.
///
/// # Arguments
///
/// * `url` - The parsed value.
///
/// # Returns
///
/// `true` when it holds either.
fn has_user_info(url: &Url) -> bool {
    !url.username().is_empty() || url.password().is_some()
}

/// Parses `server.auth.public-url`.
///
/// # Arguments
///
/// * `raw` - The configured value.
///
/// # Returns
///
/// The URL, whose path is `/`.
///
/// # Errors
///
/// Returns [`ConfigError::Validation`] when `raw` is not a URL, is not `https`
/// (or `http` on loopback), or holds more than a scheme, host and port.
fn parse_public_url(raw: &str) -> Result<Url, ConfigError> {
    let url = parse_url("public-url", raw)?;
    require_https("public-url", &url)?;
    if url.path() != "/" || url.query().is_some() || url.fragment().is_some() || has_user_info(&url)
    {
        return Err(invalid("public-url", "must end after the host and port"));
    }
    Ok(url)
}
