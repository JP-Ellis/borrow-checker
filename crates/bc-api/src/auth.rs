//! Sign-in and tokens, as the server's `/auth/` routes carry them.
//!
//! A type that holds a secret has no `Debug`, so that none reaches a log.

use jiff::Timestamp;
use serde::Deserialize;
use serde::Serialize;
use ts_rs::TS;

/// The answer to `GET /auth/me`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct AuthInfo {
    /// Whether the server signs people in.
    pub enabled: bool,
    /// The display name of who is signed in; `null` when `enabled` is false.
    pub user: Option<String>,
}

impl AuthInfo {
    /// Describes a server that signs nobody in.
    ///
    /// # Returns
    ///
    /// The answer, which names no user.
    #[must_use = "describes the server without asking it"]
    #[inline]
    pub const fn disabled() -> Self {
        Self {
            enabled: false,
            user: None,
        }
    }

    /// Describes who is signed in.
    ///
    /// # Arguments
    ///
    /// * `user` - Their display name.
    ///
    /// # Returns
    ///
    /// The answer of a server that signs people in.
    #[must_use = "describes a user without signing them in"]
    #[inline]
    pub fn signed_in(user: impl Into<String>) -> Self {
        Self {
            enabled: true,
            user: Some(user.into()),
        }
    }
}

// MARK: Tokens

/// What a token is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[expect(
    clippy::exhaustive_enums,
    reason = "the server stores and limits each kind, so a new one must reach it"
)]
pub enum TokenKind {
    /// Held by a person's computer. It expires when it goes unused.
    Login,
    /// Held by a program. It expires on a fixed date.
    Machine,
}

/// A token, without its secret.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[builder(on(String, into))]
#[non_exhaustive]
pub struct TokenInfo {
    /// The token's ID, which revokes it and is not a secret.
    pub id: String,
    /// What the token is for.
    pub kind: TokenKind,
    /// What its owner calls it. For a login token this is the computer's name.
    pub name: String,
    /// When it was made.
    #[ts(as = "crate::typescript::IsoTimestamp")]
    pub created_at: Timestamp,
    /// When it was last used, to within an hour; `null` when it never was.
    #[ts(as = "Option<crate::typescript::IsoTimestamp>")]
    pub last_used_at: Option<Timestamp>,
    /// When it stops working. Each use of a login token moves this on.
    #[ts(as = "crate::typescript::IsoTimestamp")]
    pub expires_at: Timestamp,
}

/// The body of `POST /auth/tokens`, which makes a machine token.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct NewToken {
    /// What to call it, which none of the user's live machine tokens may share.
    /// Control and invisible characters are dropped, and so is all after 64
    /// characters.
    pub name: String,
    /// When it stops working.
    #[ts(as = "crate::typescript::IsoTimestamp")]
    pub expires_at: Timestamp,
}

impl NewToken {
    /// Describes a machine token to make.
    ///
    /// # Arguments
    ///
    /// * `name` - What to call it.
    /// * `expires_at` - When it stops working.
    #[must_use = "describes a token without making it"]
    #[inline]
    pub fn new(name: impl Into<String>, expires_at: Timestamp) -> Self {
        Self {
            name: name.into(),
            expires_at,
        }
    }
}

/// The answer to `POST /auth/tokens`, which alone holds the token's secret.
#[derive(Clone, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct CreatedToken {
    /// The secret, which cannot be read again.
    pub token: String,
    /// The token.
    pub info: TokenInfo,
}

impl CreatedToken {
    /// Pairs a new token with its secret.
    ///
    /// # Arguments
    ///
    /// * `token` - The secret.
    /// * `info` - The token.
    #[must_use = "holds the only copy of the secret"]
    #[inline]
    pub fn new(token: impl Into<String>, info: TokenInfo) -> Self {
        Self {
            token: token.into(),
            info,
        }
    }
}

// MARK: Device login

/// The body of `POST /auth/device`, with which a computer asks to sign in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct DeviceStart {
    /// The computer's name, which becomes its token's. It is cleaned as a
    /// [`NewToken`]'s is, and an empty one becomes `unnamed computer`.
    pub host: String,
}

impl DeviceStart {
    /// Names the computer that asks.
    ///
    /// # Arguments
    ///
    /// * `host` - The computer's name.
    #[must_use = "describes a login without starting it"]
    #[inline]
    pub fn new(host: impl Into<String>) -> Self {
        Self { host: host.into() }
    }
}

/// The answer to `POST /auth/device`: how to approve the login and collect its
/// token, within 10 minutes.
#[derive(bon::Builder, Clone, Serialize, Deserialize, TS)]
#[builder(on(String, into))]
#[non_exhaustive]
pub struct DeviceCode {
    /// The code that the person enters, such as `WDJB-MJHT`.
    pub user_code: String,
    /// The page to enter it on.
    pub verify_url: String,
    /// The secret that the computer polls with, which nobody else may see.
    pub poll_secret: String,
    /// Seconds to wait between polls.
    pub interval_secs: u32,
}

/// The answer to `GET /auth/device/{code}`: which computer asks to sign in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct DeviceRequest {
    /// The name the computer gave itself.
    pub host: String,
    /// The IP address the request came from, or `unknown`.
    pub address: String,
}

impl DeviceRequest {
    /// Describes a computer that asks to sign in.
    ///
    /// # Arguments
    ///
    /// * `host` - The name it gave itself.
    /// * `address` - The IP address it asked from.
    #[must_use = "describes a login without approving it"]
    #[inline]
    pub fn new(host: impl Into<String>, address: impl Into<String>) -> Self {
        Self {
            host: host.into(),
            address: address.into(),
        }
    }
}

/// The body of `POST /auth/device/{code}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct DeviceAnswer {
    /// Whether the computer may sign in as the person who answers.
    pub approve: bool,
}

impl DeviceAnswer {
    /// Approves or denies a login.
    ///
    /// # Arguments
    ///
    /// * `approve` - Whether the computer may sign in.
    #[must_use = "holds an answer without sending it"]
    #[inline]
    pub const fn new(approve: bool) -> Self {
        Self { approve }
    }
}

/// The body of `POST /auth/device/poll`.
///
/// Only a computer that signs in sends it, so the browser's client has no type
/// for it.
#[derive(Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct DevicePollSecret {
    /// The secret from [`DeviceCode`].
    pub poll_secret: String,
}

impl DevicePollSecret {
    /// Names the login to ask about.
    ///
    /// # Arguments
    ///
    /// * `poll_secret` - The secret from [`DeviceCode`].
    #[must_use = "holds a secret without sending it"]
    #[inline]
    pub fn new(poll_secret: impl Into<String>) -> Self {
        Self {
            poll_secret: poll_secret.into(),
        }
    }
}

/// The answer to `POST /auth/device/poll`.
///
/// `Denied` and `Approved` are each given once. The login is then over, and a
/// later poll gets `Expired`.
#[derive(Clone, Serialize, Deserialize, TS)]
#[serde(tag = "status", rename_all = "snake_case")]
#[expect(
    clippy::exhaustive_enums,
    reason = "a client that polls must act on every answer"
)]
pub enum DevicePoll {
    /// Nobody has answered yet.
    Pending,
    /// Somebody refused the login, or the browser session that approved it has
    /// ended since.
    Denied,
    /// The login timed out, is over, or never was.
    Expired,
    /// The computer is signed in.
    Approved {
        /// The new login token's secret, which cannot be read again.
        token: String,
        /// The display name of who approved it.
        user: String,
    },
}
