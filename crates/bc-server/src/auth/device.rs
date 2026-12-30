//! Computers that sign in through a browser elsewhere.
//!
//! A computer gets a short code to show and a long secret to poll with. A
//! person enters the code in a signed-in browser and approves. The next poll
//! then collects the approval, once. All of this is held in memory, so a
//! restart ends the logins in progress.

use core::time::Duration;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::time::Instant;

use bc_api::DeviceRequest;
use bc_config::Token;

use crate::auth::User;
use crate::auth::oidc::lock;
use crate::auth::secret;

/// How long a login lasts from its start until its token is collected.
const LIFETIME: Duration = Duration::from_mins(10);

/// Most logins in progress.
const MAX_LOGINS: usize = 100;

/// Most wrong codes a user may enter in [`WRONG_CODE_WINDOW`].
const MAX_WRONG_CODES: usize = 10;

/// How long a wrong code counts against a user.
const WRONG_CODE_WINDOW: Duration = Duration::from_mins(10);

/// The SHA-256 of a code or poll secret.
type Hash = [u8; 32];

/// The signed-in browser that approves a login.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Approver {
    /// The person, as whom the computer signs in.
    pub user: User,
    /// The hash of the browser session's secret.
    pub session: Hash,
}

/// Why a code cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CodeError {
    /// No login waits for an answer under this code.
    Unknown,
    /// The user has entered too many wrong codes.
    TooMany,
}

/// How a login stands when its computer asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Nobody has answered.
    Pending,
    /// The login was refused, and is now over.
    Denied,
    /// There is no such login.
    Expired,
    /// The login was approved, and is now over.
    Approved {
        /// Who approved it.
        by: Approver,
        /// The computer's name.
        host: String,
    },
}

/// What a person said about a login.
enum Answer {
    /// Nothing yet.
    None,
    /// The computer may not sign in.
    Denied,
    /// The computer may sign in while this browser's session is live.
    Approved(Approver),
}

/// A login in progress.
struct Login {
    /// The computer and where it asked from.
    request: DeviceRequest,
    /// When it asked.
    begun: Instant,
    /// What a person said.
    answer: Answer,
}

/// The logins in progress, and the wrong codes entered.
#[derive(Default)]
struct State {
    /// The logins, by the hash of their poll secret.
    logins: HashMap<Hash, Login>,
    /// The poll secret's hash of each login that waits for an answer, by the
    /// hash of its code.
    codes: HashMap<Hash, Hash>,
    /// When each user entered a wrong code, by the user's ID.
    wrong_codes: HashMap<i64, Vec<Instant>>,
}

impl State {
    /// Forgets the logins and wrong codes that are too old at `now`.
    fn expire(&mut self, now: Instant) {
        self.logins
            .retain(|_, login| now.duration_since(login.begun) < LIFETIME);
        let logins = &self.logins;
        self.codes.retain(|_, secret| logins.contains_key(secret));
        self.wrong_codes.retain(|_, entered| {
            entered.retain(|&at| now.duration_since(at) < WRONG_CODE_WINDOW);
            !entered.is_empty()
        });
    }

    /// Finds the login that waits under `code`, and counts a wrong code.
    ///
    /// # Returns
    ///
    /// The hashes of the code and of the login's poll secret.
    fn find(&mut self, user: i64, code: &str, now: Instant) -> Result<(Hash, Hash), CodeError> {
        let entered = self.wrong_codes.get(&user).map_or(0, Vec::len);
        if entered >= MAX_WRONG_CODES {
            return Err(CodeError::TooMany);
        }
        let code_hash = hash_code(code);
        let Some(&secret_hash) = self.codes.get(&code_hash) else {
            self.wrong_codes.entry(user).or_default().push(now);
            return Err(CodeError::Unknown);
        };
        Ok((code_hash, secret_hash))
    }
}

/// The logins of computers.
#[derive(Default)]
pub(crate) struct DeviceLogins {
    /// The logins in progress, and the wrong codes entered.
    state: Mutex<State>,
}

impl DeviceLogins {
    /// Locks the state, without what is too old at `now`.
    fn at(&self, now: Instant) -> MutexGuard<'_, State> {
        let mut state = lock(&self.state);
        state.expire(now);
        state
    }

    /// Starts a login.
    ///
    /// # Arguments
    ///
    /// * `request` - The computer and where it asks from.
    /// * `now` - The time of the request.
    ///
    /// # Returns
    ///
    /// The code to show and the secret to poll with, or `None` when too many
    /// logins are in progress.
    pub(crate) fn start(&self, request: DeviceRequest, now: Instant) -> Option<(String, Token)> {
        let mut state = self.at(now);
        if state.logins.len() >= MAX_LOGINS {
            return None;
        }
        let (code, code_hash) = loop {
            let code = secret::code();
            let code_hash = hash_code(&code);
            if !state.codes.contains_key(&code_hash) {
                break (code, code_hash);
            }
        };
        let poll_secret = secret::generate("bcd_");
        let secret_hash = secret::hash(poll_secret.expose());
        state.codes.insert(code_hash, secret_hash);
        let login = Login {
            request,
            begun: now,
            answer: Answer::None,
        };
        state.logins.insert(secret_hash, login);
        Some((code, poll_secret))
    }

    /// Describes the computer that waits under a code.
    ///
    /// # Arguments
    ///
    /// * `user` - The ID of the user who entered the code.
    /// * `code` - The code, in any case, with or without its hyphen.
    /// * `now` - The time of the request.
    ///
    /// # Returns
    ///
    /// The computer and where it asked from.
    ///
    /// # Errors
    ///
    /// Returns [`CodeError`] if the code is wrong or the user has entered too
    /// many wrong ones.
    pub(crate) fn look_up(
        &self,
        user: i64,
        code: &str,
        now: Instant,
    ) -> Result<DeviceRequest, CodeError> {
        let mut state = self.at(now);
        let (_, secret_hash) = state.find(user, code, now)?;
        state
            .logins
            .get(&secret_hash)
            .map(|login| login.request.clone())
            .ok_or(CodeError::Unknown)
    }

    /// Approves or denies the login under a code, which ends the code.
    ///
    /// # Arguments
    ///
    /// * `by` - Who answers, and in which session.
    /// * `code` - The code, in any case, with or without its hyphen.
    /// * `approve` - Whether the computer may sign in.
    /// * `now` - The time of the request.
    ///
    /// # Errors
    ///
    /// Returns [`CodeError`] if the code is wrong or the user has entered too
    /// many wrong ones.
    pub(crate) fn answer(
        &self,
        by: Approver,
        code: &str,
        approve: bool,
        now: Instant,
    ) -> Result<(), CodeError> {
        let mut state = self.at(now);
        let (code_hash, secret_hash) = state.find(by.user.id, code, now)?;
        state.codes.remove(&code_hash);
        let login = state
            .logins
            .get_mut(&secret_hash)
            .ok_or(CodeError::Unknown)?;
        login.answer = if approve {
            Answer::Approved(by)
        } else {
            Answer::Denied
        };
        Ok(())
    }

    /// Says how a login stands. Once it has an answer, this ends it.
    ///
    /// # Arguments
    ///
    /// * `poll_secret` - The secret that [`start`](Self::start) returned.
    /// * `now` - The time of the request.
    ///
    /// # Returns
    ///
    /// The outcome. Only one call gets [`Outcome::Approved`].
    pub(crate) fn poll(&self, poll_secret: &str, now: Instant) -> Outcome {
        let mut state = self.at(now);
        let secret_hash = secret::hash(poll_secret);
        let Some(login) = state.logins.remove(&secret_hash) else {
            return Outcome::Expired;
        };
        match login.answer {
            Answer::None => {
                state.logins.insert(secret_hash, login);
                Outcome::Pending
            }
            Answer::Denied => Outcome::Denied,
            Answer::Approved(by) => Outcome::Approved {
                by,
                host: login.request.host,
            },
        }
    }
}

/// Hashes a code as a person typed it, without its case, hyphen and spaces.
fn hash_code(code: &str) -> Hash {
    let letters: String = code
        .chars()
        .filter(|&c| c != '-' && !c.is_whitespace())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    secret::hash(&letters)
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    /// The browser that answers.
    fn alex() -> Approver {
        Approver {
            user: User {
                id: 1,
                name: "alex".to_owned(),
            },
            session: [0; 32],
        }
    }

    /// `seconds` after `start`.
    fn after(start: Instant, seconds: u64) -> Instant {
        start
            .checked_add(Duration::from_secs(seconds))
            .expect("in range")
    }

    #[rstest]
    #[case::just_before(599, Ok(()), Outcome::Approved { by: alex(), host: "laptop".to_owned() })]
    #[case::at_ten_minutes(600, Err(CodeError::Unknown), Outcome::Expired)]
    fn a_code_ends_after_ten_minutes(
        #[case] seconds: u64,
        #[case] answered: Result<(), CodeError>,
        #[case] outcome: Outcome,
    ) {
        let logins = DeviceLogins::default();
        let start = Instant::now();
        let request = DeviceRequest::new("laptop", "192.0.2.5");
        let (code, poll_secret) = logins.start(request, start).expect("a login");
        let now = after(start, seconds);

        assert_eq!(logins.answer(alex(), &code, true, now), answered);
        assert_eq!(logins.poll(poll_secret.expose(), now), outcome);
    }

    #[test]
    fn a_wrong_code_counts_for_ten_minutes() {
        let logins = DeviceLogins::default();
        let start = Instant::now();
        let at = |seconds| logins.look_up(1, "AAAA-AAAA", after(start, seconds));

        for second in 0..10 {
            assert_eq!(at(second), Err(CodeError::Unknown));
        }

        assert_eq!(at(599), Err(CodeError::TooMany));
        // The first has stopped counting. This one takes its place.
        assert_eq!(at(600), Err(CodeError::Unknown));
        assert_eq!(at(600), Err(CodeError::TooMany));
    }
}
