//! Sign-in: users, browser sessions and tokens.

mod secret;
mod store;

use jiff::Timestamp;

#[expect(
    clippy::module_name_repetitions,
    reason = "the type is re-exported at `auth`, where the prefix says which store"
)]
pub use crate::auth::store::AuthStore;
pub use crate::auth::store::StoreError;

/// Days from sign-in until a browser session ends.
pub const SESSION_DAYS: i64 = 7;

/// Days a login token lasts after its last use.
pub const LOGIN_IDLE_DAYS: i64 = 30;

/// What a token is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TokenKind {
    /// Held by a person's computer. It expires when it goes unused.
    Login,
    /// Held by a program. It expires on a fixed date.
    Machine,
}

impl TokenKind {
    /// The kind as the database stores it.
    const fn as_str(self) -> &'static str {
        match self {
            Self::Login => "login",
            Self::Machine => "machine",
        }
    }

    /// What a secret of this kind starts with.
    const fn prefix(self) -> &'static str {
        match self {
            Self::Login => "bcl_",
            Self::Machine => "bcm_",
        }
    }
}

/// A person who has signed in.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct User {
    /// The store's ID for the person.
    pub id: i64,
    /// The display name given at the last sign-in.
    pub name: String,
}

/// Who a request comes from, and by what credential.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Caller {
    /// A signed-in browser.
    Session {
        /// The person who signed in.
        user: User,
        /// The session's ID.
        session: i64,
    },
    /// A login token.
    Login {
        /// The token's owner.
        user: User,
        /// The token's ID.
        token: String,
    },
    /// A machine token.
    Machine {
        /// The token's owner.
        user: User,
        /// The token's ID.
        token: String,
    },
}

/// A stored token, without its secret.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct TokenRecord {
    /// The token's ID.
    pub id: String,
    /// The owner's display name.
    pub user: String,
    /// What the token is for.
    pub kind: TokenKind,
    /// What its owner calls it.
    pub name: String,
    /// When it was made.
    pub created_at: Timestamp,
    /// When it was last used, to within an hour.
    pub last_used_at: Option<Timestamp>,
    /// When it stops working. For a login token this is
    /// [`LOGIN_IDLE_DAYS`] after its last use, or after its creation.
    pub expires_at: Timestamp,
}
