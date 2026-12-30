//! A server with sign-in, and a person who is signed in to it in a browser.

use bc_server::auth::AuthStore;
use jiff::SignedDuration;
use jiff::Timestamp;
use pretty_assertions::assert_eq;
use reqwest::blocking::Client;
use reqwest::header;

use crate::common::TestContext;
use crate::remote::Server;

/// An invented person with a browser session, on a server with sign-in.
pub(crate) struct SignIn {
    /// The server.
    server: Server,
    /// The machine that holds the ledger, kept for its directory.
    _machine: TestContext,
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
        let (store, user, cookie) = runtime.block_on(async {
            let store = AuthStore::open(&AuthStore::path_for(&machine.db_path))
                .await
                .expect("open the store");
            let user = store
                .upsert_user("http://127.0.0.1:9", "subject-1", "alex")
                .await
                .expect("a user");
            let session = store
                .create_session(user.id, Timestamp::now())
                .await
                .expect("a session");
            (store, user.id, format!("bc_session={}", session.expose()))
        });
        Self {
            server,
            _machine: machine,
            runtime,
            store,
            user,
            cookie,
        }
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

    /// Makes a machine token of the person's, and returns its secret.
    #[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
    pub(crate) fn machine_token(&self, name: &str) -> String {
        let now = Timestamp::now();
        let expires = now
            .checked_add(SignedDuration::from_hours(1))
            .expect("in range");
        let (token, _) = self
            .runtime
            .block_on(self.store.create_machine(self.user, name, expires, now))
            .expect("a machine token");
        token.expose().to_owned()
    }

    /// The status of a request with `token`: 200 while it works, else 401.
    #[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
    pub(crate) fn status_of(&self, token: &str) -> u16 {
        Client::new()
            .get(format!("{}/auth/me", self.url()))
            .bearer_auth(token)
            .send()
            .expect("ask who is signed in")
            .status()
            .as_u16()
    }
}
