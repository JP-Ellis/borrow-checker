//! The SQLite file beside the ledger that holds users, sessions and tokens.
//!
//! The server and the CLI on its machine open the file at the same time. Every
//! check that decides a write is part of that write's statement or transaction.
//! Secrets are stored only as their SHA-256, and times as Unix seconds.

use std::io;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt as _;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;
use std::time::Instant;

use bc_api::TokenKind;
use bc_config::Token;
use jiff::Timestamp;
use sqlx::SqlitePool;
use sqlx::migrate::Migrator;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::sqlite::SqliteJournalMode;

use crate::auth::Account;
use crate::auth::Caller;
use crate::auth::LOGIN_IDLE_DAYS;
use crate::auth::Proof;
use crate::auth::SESSION_DAYS;
use crate::auth::TokenRecord;
use crate::auth::User;
use crate::auth::secret;

/// The migrations of the auth file, which are separate from the ledger's.
static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

/// How long to wait for another process to release the file.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// How long to wait before trying again to open a busy file.
const OPEN_RETRY_PAUSE: Duration = Duration::from_millis(20);

/// Seconds in a day.
const DAY_SECS: i64 = 24 * 60 * 60;

/// Seconds a browser session lasts.
const SESSION_SECS: i64 = SESSION_DAYS * DAY_SECS;

/// Seconds a login token lasts without use.
const LOGIN_IDLE_SECS: i64 = LOGIN_IDLE_DAYS * DAY_SECS;

/// Seconds an expired token stays listed.
const EXPIRED_KEPT_SECS: i64 = 30 * DAY_SECS;

/// Seconds between writes of a token's last use.
const LAST_USE_GRAIN_SECS: i64 = 60 * 60;

/// Why the store refused or failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum StoreError {
    /// The user has a live machine token of this name.
    #[error("a machine token named {0:?} already exists")]
    NameTaken(String),
    /// A machine token's expiry is not in the future.
    #[error("the expiry must be in the future")]
    Expired,
    /// The session or login token that a new token relies on has ended.
    #[error("the session or token that asked for the new token has ended")]
    CredentialEnded,
    /// The file cannot be read or written.
    #[error("cannot use the sign-in database: {0}")]
    Database(#[from] sqlx::Error),
}

/// A token's kind as the database stores it.
const fn kind_text(kind: TokenKind) -> &'static str {
    match kind {
        TokenKind::Login => "login",
        TokenKind::Machine => "machine",
    }
}

/// What a token's secret starts with.
const fn prefix(kind: TokenKind) -> &'static str {
    match kind {
        TokenKind::Login => "bcl_",
        TokenKind::Machine => "bcm_",
    }
}

/// A row of `tokens`, with its owner.
#[derive(sqlx::FromRow)]
struct TokenRow {
    /// `tokens.id`.
    id: String,
    /// `users.id`.
    user_id: i64,
    /// `users.name`.
    user_name: String,
    /// `tokens.kind`.
    kind: String,
    /// `tokens.name`.
    name: String,
    /// `tokens.created_at`.
    created_at: i64,
    /// `tokens.last_used_at`.
    last_used_at: Option<i64>,
    /// `tokens.expires_at`, null for a login token.
    expires_at: Option<i64>,
}

impl TokenRow {
    /// The second from which the token no longer works.
    fn expiry(&self) -> i64 {
        self.expires_at.unwrap_or_else(|| {
            self.last_used_at
                .unwrap_or(self.created_at)
                .saturating_add(LOGIN_IDLE_SECS)
        })
    }

    /// The row as callers see it.
    fn record(self) -> Result<TokenRecord, StoreError> {
        let expires_at = timestamp(self.expiry())?;
        let Some(kind) = [TokenKind::Login, TokenKind::Machine]
            .into_iter()
            .find(|kind| kind_text(*kind) == self.kind)
        else {
            let problem = format!("unknown token kind {:?}", self.kind);
            return Err(sqlx::Error::Decode(problem.into()).into());
        };
        Ok(TokenRecord {
            id: self.id,
            user: self.user_name,
            kind,
            name: self.name,
            created_at: timestamp(self.created_at)?,
            last_used_at: self.last_used_at.map(timestamp).transpose()?,
            expires_at,
        })
    }
}

/// Users, browser sessions and tokens.
#[derive(Debug, Clone)]
pub struct AuthStore {
    /// Connections to the auth file.
    pool: SqlitePool,
}

impl AuthStore {
    /// Where the auth file of a ledger lives.
    ///
    /// # Arguments
    ///
    /// * `db_path` - The ledger's database file.
    ///
    /// # Returns
    ///
    /// `db_path` with `.auth` appended to its file name.
    #[inline]
    #[must_use = "returns the path without touching the file"]
    pub fn path_for(db_path: &Path) -> PathBuf {
        with_suffix(db_path, ".auth")
    }

    /// Opens the auth file, creating it if there is none, and migrates it.
    ///
    /// The file is readable by its owner alone.
    ///
    /// # Arguments
    ///
    /// * `path` - The auth file.
    ///
    /// # Returns
    ///
    /// The store.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the file cannot be created, made
    /// private, opened or migrated.
    #[inline]
    pub async fn open(path: &Path) -> Result<Self, StoreError> {
        create_private(path).map_err(sqlx::Error::Io)?;
        make_private(path).map_err(sqlx::Error::Io)?;
        Self::connect(path).await
    }

    /// Opens the auth file if there is one, and migrates it.
    ///
    /// # Arguments
    ///
    /// * `path` - The auth file.
    ///
    /// # Returns
    ///
    /// The store, or `None` when there is no file.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the file cannot be made private,
    /// opened or migrated.
    #[inline]
    pub async fn open_existing(path: &Path) -> Result<Option<Self>, StoreError> {
        match make_private(path) {
            Ok(()) => Self::connect(path).await.map(Some),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(sqlx::Error::Io(error).into()),
        }
    }

    /// Connects to the file at `path`, which exists, and migrates it.
    ///
    /// A new file is switched to WAL on its first connection, and that switch
    /// fails at once, without the busy timeout, when another process is making
    /// it too. A busy file is therefore tried again for [`BUSY_TIMEOUT`].
    async fn connect(path: &Path) -> Result<Self, StoreError> {
        let started = Instant::now();
        loop {
            match Self::try_connect(path).await {
                Err(StoreError::Database(error))
                    if is_busy(&error) && started.elapsed() < BUSY_TIMEOUT =>
                {
                    tokio::time::sleep(OPEN_RETRY_PAUSE).await;
                }
                outcome => return outcome,
            }
        }
    }

    /// Makes one attempt at [`Self::connect`].
    async fn try_connect(path: &Path) -> Result<Self, StoreError> {
        // `synchronous` stays at its `FULL` default, so that a power cut cannot
        // bring a revoked token back.
        let options = SqliteConnectOptions::new()
            .filename(path)
            .journal_mode(SqliteJournalMode::Wal)
            .busy_timeout(BUSY_TIMEOUT)
            .foreign_keys(true);
        let pool = SqlitePool::connect_with(options).await?;
        // The write lock is taken before the applied migrations are read, so a
        // second process waits and then finds nothing to apply.
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        MIGRATOR
            .run_direct(None, &mut *tx, false)
            .await
            .map_err(sqlx::Error::from)?;
        tx.commit().await?;
        Ok(Self { pool })
    }

    /// Records a sign-in by the person an issuer calls `subject`.
    ///
    /// # Arguments
    ///
    /// * `issuer` - The identity provider.
    /// * `subject` - The provider's ID for the person.
    /// * `name` - Their display name, which replaces any stored one.
    ///
    /// # Returns
    ///
    /// The user, with the same ID on every sign-in.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the user cannot be written.
    #[inline]
    pub async fn upsert_user(
        &self,
        issuer: &str,
        subject: &str,
        name: &str,
    ) -> Result<User, StoreError> {
        let id = sqlx::query_scalar(
            "INSERT INTO users (issuer, subject, name) VALUES (?, ?, ?)
             ON CONFLICT (issuer, subject) DO UPDATE SET name = excluded.name
             RETURNING id",
        )
        .bind(issuer)
        .bind(subject)
        .bind(name)
        .fetch_one(&self.pool)
        .await?;
        Ok(User {
            id,
            name: name.to_owned(),
        })
    }

    /// Starts a browser session lasting [`SESSION_DAYS`].
    ///
    /// # Arguments
    ///
    /// * `user` - The user's ID.
    /// * `now` - The time of sign-in.
    ///
    /// # Returns
    ///
    /// The session's secret, which cannot be read back.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if there is no such user or the session
    /// cannot be written.
    #[inline]
    pub async fn create_session(&self, user: i64, now: Timestamp) -> Result<Token, StoreError> {
        let token = secret::generate("bcs_");
        sqlx::query("INSERT INTO sessions (user_id, hash, expires_at) VALUES (?, ?, ?)")
            .bind(user)
            .bind(secret::hash(token.expose()).as_slice())
            .bind(now.as_second().saturating_add(SESSION_SECS))
            .execute(&self.pool)
            .await?;
        Ok(token)
    }

    /// Finds the live session with this secret.
    ///
    /// # Arguments
    ///
    /// * `secret` - The value the browser sent.
    /// * `now` - The time of the request.
    ///
    /// # Returns
    ///
    /// A [`Caller::Session`], or `None` when the secret is not a session's or
    /// the session has ended.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the file cannot be read.
    #[inline]
    pub async fn session(
        &self,
        secret: &str,
        now: Timestamp,
    ) -> Result<Option<Caller>, StoreError> {
        let session = secret::hash(secret);
        let row: Option<(i64, String)> = sqlx::query_as(
            "SELECT users.id, users.name
             FROM sessions JOIN users ON users.id = sessions.user_id
             WHERE sessions.hash = ? AND sessions.expires_at > ?",
        )
        .bind(session.as_slice())
        .bind(now.as_second())
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|(id, name)| Caller::Session {
            user: User { id, name },
            session,
        }))
    }

    /// Ends a browser session. A session already gone is not an error.
    ///
    /// # Arguments
    ///
    /// * `session` - The hash of the session's secret.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the session cannot be deleted.
    #[inline]
    pub async fn end_session(&self, session: &[u8; 32]) -> Result<(), StoreError> {
        sqlx::query("DELETE FROM sessions WHERE hash = ?")
            .bind(session.as_slice())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Makes a login token without a session behind it, which only tests do.
    /// Login tokens may share a name.
    ///
    /// The server makes one with `create_approved_login`, which checks that the
    /// session that approved it is still live.
    ///
    /// # Arguments
    ///
    /// * `user` - The owner's ID.
    /// * `name` - What to call the token.
    /// * `now` - The time of creation.
    ///
    /// # Returns
    ///
    /// The token's secret, which cannot be read back, and its record.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if there is no such user or the token
    /// cannot be written.
    #[inline]
    pub async fn create_login(
        &self,
        user: i64,
        name: &str,
        now: Timestamp,
    ) -> Result<(Token, TokenRecord), StoreError> {
        self.create_token(user, TokenKind::Login, name, None, now, None)
            .await
    }

    /// Makes a login token that a browser session approved, if the session is
    /// still live.
    ///
    /// The insert itself checks the session. Whoever ends the session, in this
    /// process or another, therefore finds the token or prevents it.
    ///
    /// # Arguments
    ///
    /// * `user` - The owner's ID, who must also own the session.
    /// * `session` - The hash of the session's secret.
    /// * `name` - What to call the token.
    /// * `now` - The time of creation.
    ///
    /// # Returns
    ///
    /// The token's secret, which cannot be read back, and its record.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::CredentialEnded`] if the user has no such live
    /// session, and [`StoreError::Database`] if there is no such user or the
    /// token cannot be written.
    pub(crate) async fn create_approved_login(
        &self,
        user: i64,
        session: &[u8; 32],
        name: &str,
        now: Timestamp,
    ) -> Result<(Token, TokenRecord), StoreError> {
        let proof = Proof::Session(*session);
        self.create_token(user, TokenKind::Login, name, None, now, Some(&proof))
            .await
    }

    /// Makes a machine token without a credential behind it, which only tests
    /// do. The server makes one with `create_machine_for`.
    ///
    /// # Arguments
    ///
    /// * `user` - The owner's ID.
    /// * `name` - What to call the token.
    /// * `expires_at` - When it stops working.
    /// * `now` - The time of creation.
    ///
    /// # Returns
    ///
    /// The token's secret, which cannot be read back, and its record.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Expired`] if `expires_at` is not after `now`,
    /// [`StoreError::NameTaken`] if the user has a live machine token called
    /// `name`, and [`StoreError::Database`] if there is no such user or the
    /// token cannot be written.
    #[inline]
    pub async fn create_machine(
        &self,
        user: i64,
        name: &str,
        expires_at: Timestamp,
        now: Timestamp,
    ) -> Result<(Token, TokenRecord), StoreError> {
        let expiry = Some(expires_at.as_second());
        self.create_token(user, TokenKind::Machine, name, expiry, now, None)
            .await
    }

    /// Makes a machine token for the holder of a session or login token, if
    /// that is still live.
    ///
    /// The holder decides how long the request takes after the server has
    /// checked who sent it. The insert therefore checks the credential again.
    ///
    /// # Arguments
    ///
    /// * `user` - The owner's ID, who must also own the credential.
    /// * `proof` - The session or login token that the request came with.
    /// * `name` - What to call the token.
    /// * `expires_at` - When it stops working.
    /// * `now` - The time of creation.
    ///
    /// # Returns
    ///
    /// The token's secret, which cannot be read back, and its record.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::CredentialEnded`] if the user has no such live
    /// session or login token, and otherwise fails as
    /// [`create_machine`](Self::create_machine) does.
    pub(crate) async fn create_machine_for(
        &self,
        user: i64,
        proof: &Proof,
        name: &str,
        expires_at: Timestamp,
        now: Timestamp,
    ) -> Result<(Token, TokenRecord), StoreError> {
        let expiry = Some(expires_at.as_second());
        self.create_token(user, TokenKind::Machine, name, expiry, now, Some(proof))
            .await
    }

    /// Stores a new token, unless its expiry has passed, it is a machine token
    /// whose name is taken, or the credential in `proof` is not live.
    async fn create_token(
        &self,
        user: i64,
        kind: TokenKind,
        name: &str,
        expires_at: Option<i64>,
        now: Timestamp,
        proof: Option<&Proof>,
    ) -> Result<(Token, TokenRecord), StoreError> {
        if expires_at.is_some_and(|expiry| expiry <= now.as_second()) {
            return Err(StoreError::Expired);
        }
        let (session, login) = proof_columns(proof);
        let user_name: String = sqlx::query_scalar("SELECT name FROM users WHERE id = ?")
            .bind(user)
            .fetch_one(&self.pool)
            .await?;
        let token = secret::generate(prefix(kind));
        let row = TokenRow {
            id: secret::id(),
            user_id: user,
            user_name,
            kind: kind_text(kind).to_owned(),
            name: name.to_owned(),
            created_at: now.as_second(),
            last_used_at: None,
            expires_at,
        };
        let inserted = sqlx::query(
            "INSERT INTO tokens (id, user_id, kind, name, hash, created_at, expires_at)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7
             WHERE (?3 <> 'machine' OR NOT EXISTS (
                 SELECT 1 FROM tokens
                 WHERE user_id = ?2 AND kind = 'machine' AND name = ?4 AND expires_at > ?6
             )) AND ((?8 IS NULL AND ?9 IS NULL) OR EXISTS (
                 SELECT 1 FROM sessions
                 WHERE hash = ?8 AND user_id = ?2 AND expires_at > ?6
             ) OR EXISTS (
                 SELECT 1 FROM tokens
                 WHERE id = ?9 AND user_id = ?2 AND kind = 'login'
                     AND coalesce(last_used_at, created_at) + ?10 > ?6
             ))",
        )
        .bind(&row.id)
        .bind(row.user_id)
        .bind(&row.kind)
        .bind(&row.name)
        .bind(secret::hash(token.expose()).as_slice())
        .bind(row.created_at)
        .bind(row.expires_at)
        .bind(session)
        .bind(login)
        .bind(LOGIN_IDLE_SECS)
        .execute(&self.pool)
        .await?;
        if inserted.rows_affected() == 0 {
            // The insert does not say which of its conditions failed.
            return Err(match proof {
                Some(ended) if !self.is_live(user, ended, now).await? => {
                    StoreError::CredentialEnded
                }
                Some(_) | None => StoreError::NameTaken(row.name),
            });
        }
        Ok((token, row.record()?))
    }

    /// Whether `user` holds the credential in `proof` and it has not ended.
    async fn is_live(&self, user: i64, proof: &Proof, now: Timestamp) -> Result<bool, StoreError> {
        let (session, login) = proof_columns(Some(proof));
        let live = sqlx::query_scalar(
            "SELECT EXISTS (
                 SELECT 1 FROM sessions
                 WHERE hash = ?1 AND user_id = ?3 AND expires_at > ?4
             ) OR EXISTS (
                 SELECT 1 FROM tokens
                 WHERE id = ?2 AND user_id = ?3 AND kind = 'login'
                     AND coalesce(last_used_at, created_at) + ?5 > ?4
             )",
        )
        .bind(session)
        .bind(login)
        .bind(user)
        .bind(now.as_second())
        .bind(LOGIN_IDLE_SECS)
        .fetch_one(&self.pool)
        .await?;
        Ok(live)
    }

    /// Finds the live token with this secret and records its use.
    ///
    /// The use is written at most once an hour. A use that cannot be written is
    /// logged, and the token still works.
    ///
    /// # Arguments
    ///
    /// * `secret` - The bearer token sent.
    /// * `now` - The time of the request.
    ///
    /// # Returns
    ///
    /// A [`Caller::Login`] or [`Caller::Machine`], or `None` when the secret is
    /// not a token's or the token has expired or been revoked.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the file cannot be read.
    #[inline]
    pub async fn token(&self, secret: &str, now: Timestamp) -> Result<Option<Caller>, StoreError> {
        let Some(kind) = [TokenKind::Login, TokenKind::Machine]
            .into_iter()
            .find(|kind| secret.starts_with(prefix(*kind)))
        else {
            return Ok(None);
        };
        let found: Option<TokenRow> = sqlx::query_as(
            "SELECT tokens.id, user_id, users.name AS user_name, kind, tokens.name,
                    created_at, last_used_at, expires_at
             FROM tokens JOIN users ON users.id = tokens.user_id
             WHERE hash = ? AND kind = ?",
        )
        .bind(secret::hash(secret).as_slice())
        .bind(kind_text(kind))
        .fetch_optional(&self.pool)
        .await?;
        let seconds = now.as_second();
        let Some(row) = found.filter(|row| row.expiry() > seconds) else {
            return Ok(None);
        };
        // Checked here first so that most requests take no write lock. The
        // statement repeats the check against a use recorded meanwhile.
        let stale = seconds.saturating_sub(LAST_USE_GRAIN_SECS);
        if row.last_used_at.is_none_or(|used| used <= stale) {
            let written = sqlx::query(
                "UPDATE tokens SET last_used_at = ?
                 WHERE id = ? AND (last_used_at IS NULL OR last_used_at <= ?)",
            )
            .bind(seconds)
            .bind(&row.id)
            .bind(stale)
            .execute(&self.pool)
            .await;
            if let Err(error) = written {
                tracing::warn!(%error, token = %row.id, "cannot record the use of a token");
            }
        }
        let user = User {
            id: row.user_id,
            name: row.user_name,
        };
        let token = row.id;
        Ok(Some(match kind {
            TokenKind::Login => Caller::Login { user, token },
            TokenKind::Machine => Caller::Machine { user, token },
        }))
    }

    /// Lists tokens, oldest first, expired ones included.
    ///
    /// # Arguments
    ///
    /// * `user` - Whose tokens to list, or `None` for everyone's.
    ///
    /// # Returns
    ///
    /// Their records.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the file cannot be read.
    #[inline]
    pub async fn tokens(&self, user: Option<i64>) -> Result<Vec<TokenRecord>, StoreError> {
        let rows: Vec<TokenRow> = sqlx::query_as(
            "SELECT tokens.id, user_id, users.name AS user_name, kind, tokens.name,
                    created_at, last_used_at, expires_at
             FROM tokens JOIN users ON users.id = tokens.user_id
             WHERE ?1 IS NULL OR user_id = ?1
             ORDER BY created_at, tokens.id",
        )
        .bind(user)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(TokenRow::record).collect()
    }

    /// Deletes a token, live or expired.
    ///
    /// # Arguments
    ///
    /// * `user` - The owner the token must have, or `None` for any.
    /// * `id` - The token's ID.
    ///
    /// # Returns
    ///
    /// Whether there was such a token.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the token cannot be deleted.
    #[inline]
    pub async fn revoke(&self, user: Option<i64>, id: &str) -> Result<bool, StoreError> {
        let deleted =
            sqlx::query("DELETE FROM tokens WHERE id = ?1 AND (?2 IS NULL OR user_id = ?2)")
                .bind(id)
                .bind(user)
                .execute(&self.pool)
                .await?;
        Ok(deleted.rows_affected() > 0)
    }

    /// Deletes every session and token of a user.
    ///
    /// # Arguments
    ///
    /// * `user` - The user's ID.
    ///
    /// # Returns
    ///
    /// How many sessions and tokens were deleted.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if they cannot be deleted, in which
    /// case all of them remain.
    #[inline]
    pub async fn revoke_everything(&self, user: i64) -> Result<u64, StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let sessions = sqlx::query("DELETE FROM sessions WHERE user_id = ?")
            .bind(user)
            .execute(&mut *tx)
            .await?;
        let tokens = sqlx::query("DELETE FROM tokens WHERE user_id = ?")
            .bind(user)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(sessions
            .rows_affected()
            .saturating_add(tokens.rows_affected()))
    }

    /// Lists everybody who has signed in, in the order of their first sign-in.
    /// Display names need not be unique.
    ///
    /// # Arguments
    ///
    /// * `now` - The time at which to count what is live.
    ///
    /// # Returns
    ///
    /// Each user, their provider and how many of their sessions and tokens
    /// are live.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the file cannot be read.
    #[inline]
    pub async fn users(&self, now: Timestamp) -> Result<Vec<Account>, StoreError> {
        let rows: Vec<(i64, String, String, i64, i64)> = sqlx::query_as(
            "SELECT users.id, users.name, users.issuer,
                    (SELECT count(*) FROM sessions
                     WHERE user_id = users.id AND expires_at > ?1),
                    (SELECT count(*) FROM tokens
                     WHERE user_id = users.id
                         AND coalesce(expires_at, coalesce(last_used_at, created_at) + ?2) > ?1)
             FROM users ORDER BY users.id",
        )
        .bind(now.as_second())
        .bind(LOGIN_IDLE_SECS)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(id, name, issuer, sessions, tokens)| Account {
                user: User { id, name },
                issuer,
                sessions: sessions.unsigned_abs(),
                tokens: tokens.unsigned_abs(),
            })
            .collect())
    }

    /// Deletes expired sessions, and tokens that expired over 30 days ago.
    ///
    /// A token stays that long so that the list can show it as expired.
    ///
    /// # Arguments
    ///
    /// * `now` - The current time.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if they cannot be deleted.
    #[inline]
    pub async fn purge(&self, now: Timestamp) -> Result<(), StoreError> {
        sqlx::query("DELETE FROM sessions WHERE expires_at <= ?")
            .bind(now.as_second())
            .execute(&self.pool)
            .await?;
        sqlx::query(
            "DELETE FROM tokens
             WHERE coalesce(expires_at, coalesce(last_used_at, created_at) + ?) < ?",
        )
        .bind(LOGIN_IDLE_SECS)
        .bind(now.as_second().saturating_sub(EXPIRED_KEPT_SECS))
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

/// The `sessions.hash` and the `tokens.id` that a proof names, at most one of
/// which is set.
fn proof_columns(proof: Option<&Proof>) -> (Option<&[u8]>, Option<&str>) {
    match proof {
        Some(Proof::Session(hash)) => (Some(hash.as_slice()), None),
        Some(Proof::Login(id)) => (None, Some(id)),
        None => (None, None),
    }
}

/// Whether `error` says that another connection holds the file.
///
/// # Arguments
///
/// * `error` - What SQLite or `sqlx` reported.
///
/// # Returns
///
/// `true` for `SQLITE_BUSY`, `SQLITE_LOCKED` and their extended codes.
fn is_busy(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(sqlx::error::DatabaseError::code)
        .and_then(|code| code.parse::<u32>().ok())
        // The low byte of an extended code is its primary code.
        .is_some_and(|code| matches!(code & 0xff, 5 | 6))
}

/// Reads a stored time.
fn timestamp(seconds: i64) -> Result<Timestamp, StoreError> {
    Timestamp::from_second(seconds).map_err(|error| sqlx::Error::Decode(Box::new(error)).into())
}

/// `path` with `suffix` appended to its file name.
fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Creates an empty file readable by its owner alone, if there is none.
///
/// This happens before SQLite opens the file, so that the WAL takes its mode.
/// An existing file is not opened: closing any handle to a database drops the
/// locks this process holds on it.
fn create_private(path: &Path) -> io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    match options.open(path) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => Err(error),
        Ok(_) | Err(_) => Ok(()),
    }
}

/// Takes away any access to the database and its WAL files beyond the owner's
/// reading and writing.
///
/// Fails with [`io::ErrorKind::NotFound`] when there is no database.
#[cfg(unix)]
fn make_private(path: &Path) -> io::Result<()> {
    let tighten = |file: &Path| -> io::Result<()> {
        let mode = std::fs::metadata(file)?.permissions().mode() & 0o777;
        if mode & !0o600 != 0 {
            std::fs::set_permissions(file, std::fs::Permissions::from_mode(mode & 0o600))?;
        }
        Ok(())
    };
    tighten(path)?;
    for suffix in ["-wal", "-shm"] {
        match tighten(&with_suffix(path, suffix)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            Ok(()) | Err(_) => {}
        }
    }
    Ok(())
}

/// Checks that the database exists. Its access is the directory's.
#[cfg(not(unix))]
fn make_private(path: &Path) -> io::Result<()> {
    std::fs::metadata(path).map(drop)
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use std::path::Path;

    use bc_config::Token;
    use jiff::Timestamp;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use sqlx::Connection as _;
    use sqlx::SqliteConnection;
    use tempfile::TempDir;

    use super::*;
    use crate::auth::Account;
    use crate::auth::Caller;
    use crate::auth::TokenRecord;
    use crate::auth::User;

    const MINUTE: i64 = 60;
    const HOUR: i64 = 60 * MINUTE;
    const DAY: i64 = 24 * HOUR;

    /// The instant `seconds` after the tests' fixed now.
    fn at(seconds: i64) -> Timestamp {
        Timestamp::from_second(1_800_000_000_i64.saturating_add(seconds)).expect("in range")
    }

    /// An empty store holding the user `alex`.
    async fn fixture() -> (TempDir, AuthStore, User) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = AuthStore::open(&dir.path().join("ledger.db.auth"))
            .await
            .expect("open store");
        let alex = user(&store, "alex").await;
        (dir, store, alex)
    }

    async fn user(store: &AuthStore, name: &str) -> User {
        store
            .upsert_user("https://id.example", name, name)
            .await
            .expect("user")
    }

    async fn login(store: &AuthStore, user: &User) -> (Token, TokenRecord) {
        store
            .create_login(user.id, "laptop", at(0))
            .await
            .expect("login token")
    }

    async fn machine(
        store: &AuthStore,
        user: &User,
        expires: i64,
        now: i64,
    ) -> Result<(Token, TokenRecord), StoreError> {
        store
            .create_machine(user.id, "laptop", at(expires), at(now))
            .await
    }

    async fn found(store: &AuthStore, secret: &Token, seconds: i64) -> Option<Caller> {
        store
            .token(secret.expose(), at(seconds))
            .await
            .expect("look up token")
    }

    #[tokio::test]
    async fn a_session_ends_after_seven_days() {
        let (_dir, store, alex) = fixture().await;
        let secret = store.create_session(alex.id, at(0)).await.expect("session");

        let before = store.session(secret.expose(), at(7 * DAY - 1)).await;
        let after = store.session(secret.expose(), at(7 * DAY)).await;

        assert!(
            matches!(&before, Ok(Some(Caller::Session { user, .. })) if *user == alex),
            "{before:?}"
        );
        assert_eq!(after.expect("look up session"), None);
    }

    #[tokio::test]
    async fn an_ended_session_is_gone() {
        let (_dir, store, alex) = fixture().await;
        let secret = store.create_session(alex.id, at(0)).await.expect("session");
        let caller = store
            .session(secret.expose(), at(1))
            .await
            .expect("look up");
        let Some(Caller::Session { session, .. }) = caller else {
            panic!("{caller:?}");
        };

        store.end_session(&session).await.expect("end");

        let gone = store
            .session(secret.expose(), at(1))
            .await
            .expect("look up");
        assert_eq!(gone, None);
    }

    #[tokio::test]
    async fn ending_a_session_spares_the_one_that_took_its_row() {
        let (_dir, store, alex) = fixture().await;
        let old = store.create_session(alex.id, at(0)).await.expect("session");
        let caller = store.session(old.expose(), at(1)).await.expect("look up");
        let Some(Caller::Session { session, .. }) = caller else {
            panic!("{caller:?}");
        };
        store.end_session(&session).await.expect("end");
        // SQLite gives the new session the row ID of the one just deleted.
        let new = store.create_session(alex.id, at(1)).await.expect("session");

        store.end_session(&session).await.expect("end again");

        let left = store.session(new.expose(), at(2)).await.expect("look up");
        assert!(left.is_some());
    }

    #[tokio::test]
    async fn sessions_and_tokens_are_not_interchangeable() {
        let (_dir, store, alex) = fixture().await;
        let session = store.create_session(alex.id, at(0)).await.expect("session");
        let (token, _) = login(&store, &alex).await;

        let as_token = found(&store, &session, 1).await;
        let as_session = store.session(token.expose(), at(1)).await;

        assert_eq!(as_token, None);
        assert_eq!(as_session.expect("look up session"), None);
    }

    #[tokio::test]
    async fn a_login_token_renews_by_use() {
        let (_dir, store, alex) = fixture().await;
        let (secret, record) = login(&store, &alex).await;
        let caller = Some(Caller::Login {
            user: alex,
            token: record.id,
        });

        assert_eq!(found(&store, &secret, 29 * DAY).await, caller);
        assert_eq!(found(&store, &secret, 58 * DAY).await, caller);
        assert_eq!(found(&store, &secret, 88 * DAY).await, None);
    }

    #[tokio::test]
    async fn a_machine_token_keeps_its_expiry() {
        let (_dir, store, alex) = fixture().await;
        let (secret, record) = machine(&store, &alex, DAY, 0).await.expect("token");

        let used = found(&store, &secret, 23 * HOUR).await;
        let expired = found(&store, &secret, DAY).await;

        assert_eq!(
            used,
            Some(Caller::Machine {
                user: alex,
                token: record.id,
            })
        );
        assert_eq!(expired, None);
    }

    #[rstest]
    #[case::now(0)]
    #[case::past(-1)]
    #[tokio::test]
    async fn a_machine_expiry_must_be_after_now(#[case] expires: i64) {
        let (_dir, store, alex) = fixture().await;

        let refused = machine(&store, &alex, expires, 0).await;

        assert!(matches!(refused, Err(StoreError::Expired)), "{refused:?}");
    }

    #[tokio::test]
    async fn last_use_is_recorded_at_most_hourly() {
        let (_dir, store, alex) = fixture().await;
        let (secret, _) = login(&store, &alex).await;
        let mut recorded = Vec::new();

        for minutes in [0, 59, 61] {
            found(&store, &secret, minutes * MINUTE).await;
            let listed = store.tokens(None).await.expect("list");
            recorded.extend(listed.into_iter().map(|record| record.last_used_at));
        }

        assert_eq!(recorded, [Some(at(0)), Some(at(0)), Some(at(61 * MINUTE))]);
    }

    #[tokio::test]
    async fn a_live_machine_name_is_unique_per_user() {
        let (_dir, store, alex) = fixture().await;
        let sam = user(&store, "sam").await;
        let (_, first) = machine(&store, &alex, DAY, 0).await.expect("first");

        let repeat = machine(&store, &alex, DAY, 1).await;
        assert!(
            matches!(&repeat, Err(StoreError::NameTaken(name)) if name == "laptop"),
            "{repeat:?}"
        );
        machine(&store, &sam, DAY, 1).await.expect("another user");
        login(&store, &alex).await;
        assert!(store.revoke(None, &first.id).await.expect("revoke"));
        machine(&store, &alex, DAY, 1)
            .await
            .expect("after a revoke");
        machine(&store, &alex, 2 * DAY, DAY)
            .await
            .expect("after expiry");
    }

    #[tokio::test]
    async fn revoking_needs_the_owner() {
        let (_dir, store, alex) = fixture().await;
        let sam = user(&store, "sam").await;
        let (secret, record) = login(&store, &alex).await;

        assert!(
            !store
                .revoke(Some(sam.id), &record.id)
                .await
                .expect("revoke")
        );
        assert!(found(&store, &secret, 1).await.is_some());
        assert!(store.revoke(None, &record.id).await.expect("revoke"));
        assert_eq!(found(&store, &secret, 1).await, None);
    }

    #[tokio::test]
    async fn revoke_everything_spares_other_users() {
        let (_dir, store, alex) = fixture().await;
        let sam = user(&store, "sam").await;
        for owner in [&alex, &sam] {
            store
                .create_session(owner.id, at(0))
                .await
                .expect("session");
            login(&store, owner).await;
        }

        let revoked = store.revoke_everything(alex.id).await.expect("revoke");

        assert_eq!(revoked, 2);
        assert_eq!(store.tokens(Some(alex.id)).await.expect("list"), []);
        assert_eq!(store.tokens(Some(sam.id)).await.expect("list").len(), 1);
        assert_eq!(store.revoke_everything(sam.id).await.expect("revoke"), 2);
    }

    #[tokio::test]
    async fn a_user_keeps_their_id_when_renamed() {
        let (_dir, store, alex) = fixture().await;

        let renamed = store
            .upsert_user("https://id.example", "alex", "Alexandra")
            .await
            .expect("rename");

        assert_eq!(renamed.id, alex.id);
        let users = store.users(at(0)).await.expect("list");
        let names: Vec<_> = users.into_iter().map(|account| account.user).collect();
        assert_eq!(names, [renamed]);
    }

    #[tokio::test]
    async fn users_are_listed_with_what_of_theirs_still_works() {
        let (_dir, store, alex) = fixture().await;
        let sam = user(&store, "sam").await;
        store.create_session(alex.id, at(0)).await.expect("session");
        login(&store, &alex).await;
        machine(&store, &alex, DAY, 0).await.expect("token");

        let users = store.users(at(2 * DAY)).await.expect("list");

        let account = |user: User, sessions, tokens| Account {
            user,
            issuer: "https://id.example".to_owned(),
            sessions,
            tokens,
        };
        // The machine token has expired by then.
        assert_eq!(users, [account(alex, 1, 1), account(sam, 0, 0)]);
    }

    #[tokio::test]
    async fn purge_keeps_tokens_that_expired_recently() {
        let (_dir, store, alex) = fixture().await;
        login(&store, &alex).await;
        machine(&store, &alex, DAY, 0).await.expect("token");
        let kinds = async || -> Vec<TokenKind> {
            let listed = store.tokens(None).await.expect("list");
            listed.into_iter().map(|record| record.kind).collect()
        };

        store.purge(at(31 * DAY)).await.expect("purge");
        let both = kinds().await;
        store.purge(at(31 * DAY + 1)).await.expect("purge");
        let login_only = kinds().await;
        store.purge(at(60 * DAY + 1)).await.expect("purge");

        assert_eq!(both.len(), 2);
        assert_eq!(login_only, [TokenKind::Login]);
        assert_eq!(kinds().await, []);
    }

    /// The bytes of `path`, or nothing when there is no such file.
    fn bytes_of(path: &Path) -> Vec<u8> {
        std::fs::read(path).unwrap_or_default()
    }

    #[tokio::test]
    async fn the_file_holds_no_secret() {
        let (dir, store, alex) = fixture().await;
        let session = store.create_session(alex.id, at(0)).await.expect("session");
        let (token, _) = login(&store, &alex).await;

        let mut stored = bytes_of(&dir.path().join("ledger.db.auth"));
        stored.extend(bytes_of(&dir.path().join("ledger.db.auth-wal")));
        let holds = |text: &str| {
            stored
                .windows(text.len())
                .any(|window| window == text.as_bytes())
        };

        assert!(holds("laptop"), "the token's row is in the bytes read");
        for secret in [session, token] {
            let (_, hex) = secret.expose().split_once('_').expect("prefix");
            assert!(!holds(secret.expose()) && !holds(hex));
        }
    }

    #[cfg(unix)]
    #[rstest]
    #[case::new(None)]
    #[case::wider(Some(0o644))]
    #[tokio::test]
    async fn the_file_is_private(#[case] existing: Option<u32>) {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("ledger.db.auth");
        if let Some(mode) = existing {
            std::fs::write(&path, []).expect("create");
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode))
                .expect("set mode");
        }

        let store = AuthStore::open(&path).await.expect("open");
        user(&store, "alex").await;

        for name in ["ledger.db.auth", "ledger.db.auth-wal"] {
            let metadata = std::fs::metadata(dir.path().join(name)).expect("metadata");
            assert_eq!(metadata.permissions().mode() & 0o777, 0o600, "{name}");
        }
    }

    #[tokio::test]
    async fn open_existing_creates_nothing() {
        let dir = tempfile::tempdir().expect("tempdir");

        let store = AuthStore::open_existing(&dir.path().join("ledger.db.auth"))
            .await
            .expect("look for the store");

        assert!(store.is_none());
        assert_eq!(std::fs::read_dir(dir.path()).expect("list").count(), 0);
    }

    #[tokio::test]
    async fn open_existing_reads_what_open_wrote() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = AuthStore::path_for(&dir.path().join("ledger.db"));
        let written = AuthStore::open(&path).await.expect("open");
        let alex = user(&written, "alex").await;

        let store = AuthStore::open_existing(&path)
            .await
            .expect("open existing")
            .expect("the file exists");

        assert_eq!(path, dir.path().join("ledger.db.auth"));
        let users = store.users(at(0)).await.expect("list");
        assert_eq!(users.first().map(|account| &account.user), Some(&alex));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 8)]
    async fn a_new_file_can_be_opened_by_several_at_once() {
        for _ in 0_u8..20 {
            let dir = tempfile::tempdir().expect("tempdir");
            let path = dir.path().join("ledger.db.auth");
            let opening: Vec<_> = core::iter::repeat_with(|| {
                let file = path.clone();
                tokio::spawn(async move { AuthStore::open(&file).await.map(drop) })
            })
            .take(8)
            .collect();

            for opened in opening {
                opened.await.expect("the task finishes").expect("open");
            }
        }
    }

    #[tokio::test]
    async fn a_token_works_when_its_use_cannot_be_written() {
        let (dir, store, alex) = fixture().await;
        let (secret, record) = login(&store, &alex).await;
        let options = SqliteConnectOptions::new().filename(dir.path().join("ledger.db.auth"));
        let mut other = SqliteConnection::connect_with(&options)
            .await
            .expect("connect");
        let _lock = other
            .begin_with("BEGIN IMMEDIATE")
            .await
            .expect("take the write lock");

        let caller = store.token(secret.expose(), at(1)).await;

        assert_eq!(
            caller.expect("the token is read"),
            Some(Caller::Login {
                user: alex,
                token: record.id,
            })
        );
    }

    #[rstest]
    #[case::one_second_before(30 * DAY - 1, true)]
    #[case::at_thirty_days(30 * DAY, false)]
    #[tokio::test]
    async fn an_unused_login_token_lasts_thirty_days(#[case] seconds: i64, #[case] live: bool) {
        let (_dir, store, alex) = fixture().await;
        let (secret, _) = login(&store, &alex).await;

        assert_eq!(found(&store, &secret, seconds).await.is_some(), live);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn open_existing_takes_away_wider_access() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("ledger.db.auth");
        let written = AuthStore::open(&path).await.expect("open");
        user(&written, "alex").await;
        let files = ["", "-wal", "-shm"].map(|suffix| with_suffix(&path, suffix));
        for file in &files {
            std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o644))
                .expect("set mode");
        }

        let _store = AuthStore::open_existing(&path)
            .await
            .expect("open existing");

        for file in &files {
            let metadata = std::fs::metadata(file).expect("metadata");
            assert_eq!(metadata.permissions().mode() & 0o777, 0o600, "{file:?}");
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn two_stores_cannot_both_take_a_machine_name() {
        let (dir, first, alex) = fixture().await;
        let second = AuthStore::open(&dir.path().join("ledger.db.auth"))
            .await
            .expect("open a second store");

        for round in 0_u8..20 {
            let name = format!("backup-{round}");
            let (one, two) = tokio::join!(
                first.create_machine(alex.id, &name, at(DAY), at(0)),
                second.create_machine(alex.id, &name, at(DAY), at(0)),
            );
            let outcomes = [one, two].map(|made| match made {
                Ok(_) => "made",
                Err(StoreError::NameTaken(_)) => "taken",
                Err(error) => panic!("{error}"),
            });
            assert!(
                outcomes.contains(&"made") && outcomes.contains(&"taken"),
                "{outcomes:?}"
            );
        }
    }

    #[rstest]
    #[case::live("alex", 7 * DAY - 1, true)]
    #[case::expired("alex", 7 * DAY, false)]
    #[case::of_another_user("sam", 0, false)]
    #[tokio::test]
    async fn an_approved_login_needs_the_users_live_session(
        #[case] owner: &str,
        #[case] seconds: i64,
        #[case] made: bool,
    ) {
        let (_dir, store, alex) = fixture().await;
        let approver = user(&store, owner).await;
        let session = store
            .create_session(approver.id, at(0))
            .await
            .expect("session");
        let hash = secret::hash(session.expose());

        let login = store
            .create_approved_login(alex.id, &hash, "laptop", at(seconds))
            .await;

        assert_eq!(login.is_ok(), made);
        let listed = store.tokens(None).await.expect("list");
        assert_eq!(listed.len(), usize::from(made));
    }

    /// What happens to a credential between the check of a request's sender and
    /// the insert of the token it asks for.
    enum Meanwhile {
        /// Nothing, for this many seconds.
        Waits(i64),
        /// Its owner's access is revoked.
        Revoked,
        /// The request names it as another user's.
        Stolen,
    }

    #[rstest]
    #[case::live_session(true, Meanwhile::Waits(7 * DAY - 1), true)]
    #[case::live_login(false, Meanwhile::Waits(30 * DAY - 1), true)]
    #[case::expired_session(true, Meanwhile::Waits(7 * DAY), false)]
    #[case::expired_login(false, Meanwhile::Waits(30 * DAY), false)]
    #[case::revoked_session(true, Meanwhile::Revoked, false)]
    #[case::revoked_login(false, Meanwhile::Revoked, false)]
    #[case::another_users_session(true, Meanwhile::Stolen, false)]
    #[case::another_users_login(false, Meanwhile::Stolen, false)]
    #[tokio::test]
    async fn a_machine_token_needs_the_users_live_credential(
        #[case] by_session: bool,
        #[case] meanwhile: Meanwhile,
        #[case] made: bool,
    ) {
        let (_dir, store, alex) = fixture().await;
        let proof = if by_session {
            let session = store.create_session(alex.id, at(0)).await.expect("session");
            Proof::Session(secret::hash(session.expose()))
        } else {
            Proof::Login(login(&store, &alex).await.1.id)
        };
        let mut owner = alex.id;
        let mut seconds = 0;
        match meanwhile {
            Meanwhile::Waits(waited) => seconds = waited,
            Meanwhile::Revoked => {
                store.revoke_everything(alex.id).await.expect("revoke");
                // SQLite may give this session the ID of the one that ended.
                store.create_session(alex.id, at(0)).await.expect("session");
            }
            Meanwhile::Stolen => owner = user(&store, "sam").await.id,
        }

        let created = store
            .create_machine_for(owner, &proof, "nas", at(60 * DAY), at(seconds))
            .await;

        if made {
            created.expect("a token");
        } else {
            assert!(matches!(created, Err(StoreError::CredentialEnded)));
        }
        let listed = store.tokens(None).await.expect("list");
        assert_eq!(listed.iter().any(|token| token.name == "nas"), made);
    }
}
