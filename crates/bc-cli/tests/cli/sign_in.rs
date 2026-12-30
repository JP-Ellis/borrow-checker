//! A server with sign-in, and a person who is signed in to it in a browser.

use std::path::Path;

use bc_server::auth::AuthStore;
use jiff::SignedDuration;
use jiff::Timestamp;
use pretty_assertions::assert_eq;
use reqwest::blocking::Client;
use reqwest::header;

use crate::common::TestContext;
use crate::remote::Server;

/// A person with a browser session.
pub(crate) struct Person {
    /// Their ID.
    pub id: i64,
    /// The `Cookie` header of their browser.
    pub cookie: String,
}

/// An invented person with a browser session, on a server with sign-in.
pub(crate) struct SignIn {
    /// The server.
    server: Server,
    /// The machine that holds the ledger.
    machine: TestContext,
    /// Runs the calls of the store.
    runtime: tokio::runtime::Runtime,
    /// The server's users, sessions and tokens.
    store: AuthStore,
    /// The person's ID.
    user: i64,
    /// The `Cookie` header of their browser.
    cookie: String,
}

impl SignIn {
    /// Starts the server and signs `alex` in to it.
    #[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
    pub(crate) fn start() -> Self {
        let machine = TestContext::new();
        let server = Server::start_signing_in(&machine);
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let store = runtime
            .block_on(AuthStore::open(&AuthStore::path_for(&machine.db_path)))
            .expect("open the store");
        let mut signing = Self {
            server,
            machine,
            runtime,
            store,
            user: 0,
            cookie: String::new(),
        };
        let alex = signing.person("subject-1", "alex");
        signing.user = alex.id;
        signing.cookie = alex.cookie;
        signing
    }

    /// Signs another person in to a browser.
    #[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
    pub(crate) fn person(&self, subject: &str, name: &str) -> Person {
        self.runtime.block_on(async {
            let user = self
                .store
                .upsert_user("http://127.0.0.1:9", subject, name)
                .await
                .expect("a user");
            let session = self
                .store
                .create_session(user.id, Timestamp::now())
                .await
                .expect("a session");
            Person {
                id: user.id,
                cookie: format!("bc_session={}", session.expose()),
            }
        })
    }

    /// The ledger the server serves.
    pub(crate) fn db_path(&self) -> &Path {
        &self.machine.db_path
    }

    /// The `Cookie` header of the browser of `alex`.
    pub(crate) fn cookie(&self) -> &str {
        &self.cookie
    }

    /// The ID of `alex`.
    pub(crate) fn user(&self) -> i64 {
        self.user
    }

    /// Where the server listens.
    pub(crate) fn url(&self) -> &str {
        self.server.url()
    }

    /// Approves or denies the computer that waits under `code`.
    #[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
    pub(crate) fn answer(&self, code: &str, approve: bool) {
        let response = Client::new()
            .post(format!("{}/auth/device/{code}", self.url()))
            .header(header::COOKIE, &self.cookie)
            .header(header::CONTENT_TYPE, "application/json")
            .body(format!("{{\"approve\":{approve}}}"))
            .send()
            .expect("answer the code");
        assert_eq!(response.status().as_u16(), 204);
    }

    /// Makes a machine token of `alex`, and returns its secret.
    pub(crate) fn machine_token(&self, name: &str) -> String {
        self.machine_token_of(self.user, name).0
    }

    /// Makes a machine token of `user`, and returns its secret and ID.
    #[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
    pub(crate) fn machine_token_of(&self, user: i64, name: &str) -> (String, String) {
        let now = Timestamp::now();
        let expires = now
            .checked_add(SignedDuration::from_hours(1))
            .expect("in range");
        let (token, record) = self
            .runtime
            .block_on(self.store.create_machine(user, name, expires, now))
            .expect("a machine token");
        (token.expose().to_owned(), record.id)
    }

    /// Makes a machine token of `alex` that has expired, and returns its ID.
    #[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
    pub(crate) fn expired_token(&self, name: &str) -> String {
        let now = Timestamp::now();
        let (created, expires) = (
            now.checked_sub(SignedDuration::from_hours(2)),
            now.checked_sub(SignedDuration::from_hours(1)),
        );
        let (_, record) = self
            .runtime
            .block_on(self.store.create_machine(
                self.user,
                name,
                expires.expect("in range"),
                created.expect("in range"),
            ))
            .expect("a machine token");
        record.id
    }

    /// Makes a login token of `alex`, and returns its secret and ID.
    #[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
    pub(crate) fn login_token(&self, name: &str) -> (String, String) {
        let (token, record) = self
            .runtime
            .block_on(self.store.create_login(self.user, name, Timestamp::now()))
            .expect("a login token");
        (token.expose().to_owned(), record.id)
    }

    /// The status of a request with `token`: 200 while it works, else 401.
    pub(crate) fn status_of(&self, token: &str) -> u16 {
        self.me(header::AUTHORIZATION, &format!("Bearer {token}"))
    }

    /// The status of a request with the session `cookie`: 200 while it works,
    /// else 401.
    pub(crate) fn status_of_session(&self, cookie: &str) -> u16 {
        self.me(header::COOKIE, cookie)
    }

    /// The status of `GET /auth/me` with one header.
    #[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
    fn me(&self, name: header::HeaderName, value: &str) -> u16 {
        Client::new()
            .get(format!("{}/auth/me", self.url()))
            .header(name, value)
            .send()
            .expect("ask who is signed in")
            .status()
            .as_u16()
    }
}
