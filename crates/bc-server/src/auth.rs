//! Sign-in: users, browser sessions and tokens.

pub(crate) mod caller;
mod device;
mod oidc;
pub(crate) mod routes;
mod secret;
mod store;

use std::path::Path;

use bc_api::BcError;
use bc_api::TokenInfo;
use bc_api::TokenKind;
use bc_config::ServerAuth;
use jiff::Timestamp;
use openidconnect::ClientSecret;
use url::Url;

use crate::auth::device::DeviceLogins;
use crate::auth::oidc::Provider;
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

/// Signs people in, and knows who has.
#[non_exhaustive]
pub struct Auth {
    /// Users, sessions and tokens.
    store: AuthStore,
    /// The OIDC provider.
    provider: Provider,
    /// Computers that are signing in.
    devices: DeviceLogins,
    /// The provider's URL, which identifies a user together with their ID
    /// there.
    issuer: String,
    /// The group a person must belong to.
    group: String,
    /// Where browsers reach the server.
    public_url: Url,
}

impl Auth {
    /// Reads the client secret and opens the auth file of a ledger.
    ///
    /// The provider is not contacted, so it may be down.
    ///
    /// # Arguments
    ///
    /// * `config` - The `[server.auth]` settings.
    /// * `db_path` - The ledger's database file.
    ///
    /// # Returns
    ///
    /// The sign-in state for [`Shared::new`](crate::Shared::new).
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Internal`] if the secret file cannot be read or is
    /// empty, the auth file cannot be opened, or the HTTP client cannot be set
    /// up.
    #[inline]
    pub async fn open(config: &ServerAuth, db_path: &Path) -> Result<Self, BcError> {
        let secret_file = config.client_secret_file();
        let unusable = |problem: &str| {
            BcError::Internal(format!(
                "cannot use server.auth.client-secret-file {}: {problem}",
                secret_file.display()
            ))
        };
        let contents = tokio::fs::read_to_string(secret_file)
            .await
            .map_err(|e| unusable(&e.to_string()))?;
        let secret = contents.trim();
        if secret.is_empty() {
            return Err(unusable("it is empty"));
        }
        let provider = Provider::new(config, ClientSecret::new(secret.to_owned()))?;
        let store = AuthStore::open(&AuthStore::path_for(db_path))
            .await
            .map_err(|e| BcError::Internal(e.to_string()))?;
        Ok(Self {
            store,
            provider,
            devices: DeviceLogins::default(),
            issuer: config.issuer().to_owned(),
            group: config.group().to_owned(),
            public_url: config.public_url().clone(),
        })
    }

    /// Returns the store of users, sessions and tokens.
    #[inline]
    #[must_use = "returns the store and changes nothing"]
    pub fn store(&self) -> &AuthStore {
        &self.store
    }

    /// Whether browsers reach the server over `https`.
    fn is_secure(&self) -> bool {
        self.public_url.scheme() == "https"
    }

    /// Where browsers reach the server, without a trailing slash.
    fn origin(&self) -> String {
        self.public_url.origin().ascii_serialization()
    }

    /// Whether `host` is the host of the public URL.
    ///
    /// # Arguments
    ///
    /// * `host` - A hostname in lowercase, without a root dot.
    ///
    /// # Returns
    ///
    /// `true` when browsers reach the server under that name.
    pub(crate) fn is_public_host(&self, host: &str) -> bool {
        self.public_url
            .host_str()
            .is_some_and(|public| public.trim_end_matches('.') == host)
    }
}

/// `raw` without control characters, the characters that [`is_invisible`]
/// lists, or surrounding spaces.
pub(crate) fn visible(raw: &str) -> String {
    let kept: String = raw
        .chars()
        .filter(|&c| !c.is_control() && !is_invisible(c))
        .collect();
    kept.trim().to_owned()
}

/// Whether `c` is drawn as nothing or as a blank, breaks a line, or changes the
/// direction of the text around it. With one, a name could read as another.
const fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{34f}'
            | '\u{61c}'
            | '\u{115f}'..='\u{1160}'
            | '\u{180e}'
            | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206f}'
            | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{ffa0}'
            | '\u{e0000}'..='\u{e007f}'
            | '\u{e0100}'..='\u{e01ef}'
    )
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

/// A person in the store, and what of theirs still works.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Account {
    /// The person.
    pub user: User,
    /// The identity provider they signed in through.
    pub issuer: String,
    /// How many of their browser sessions are live.
    pub sessions: u64,
    /// How many of their tokens are live.
    pub tokens: u64,
}

/// Who a request comes from, and by what credential.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Caller {
    /// A signed-in browser.
    Session {
        /// The person who signed in.
        user: User,
        /// The hash of the session's secret. A row ID would not do, because
        /// SQLite gives the ID of a deleted session to a later one.
        session: [u8; 32],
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

impl Caller {
    /// The person behind the request.
    pub(crate) fn user(&self) -> &User {
        match self {
            Self::Session { user, .. } | Self::Login { user, .. } | Self::Machine { user, .. } => {
                user
            }
        }
    }
}

/// What names a session or login token whose holder makes a new token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Proof {
    /// The hash of a browser session's secret.
    Session([u8; 32]),
    /// The ID of a login token, which is random and never given again.
    Login(String),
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

impl From<TokenRecord> for TokenInfo {
    #[inline]
    fn from(record: TokenRecord) -> Self {
        Self::builder()
            .id(record.id)
            .kind(record.kind)
            .name(record.name)
            .created_at(record.created_at)
            .maybe_last_used_at(record.last_used_at)
            .expires_at(record.expires_at)
            .build()
    }
}
