//! What a server says about sign-in.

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
