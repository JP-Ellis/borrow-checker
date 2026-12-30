//! The tokens kept for servers, in a file only its owner can read.
//!
//! An entry belongs to a server's origin: its scheme, host and port.

use std::io::Write as _;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::path::PathBuf;

use bc_config::Token;
use reqwest::Url;
use serde::Deserialize;
use serde::Serialize;

use crate::error::CliError;
use crate::error::CliResult;

/// The token kept for one server.
#[derive(Debug, Clone)]
pub struct Stored {
    /// The secret to send the server.
    pub token: Token,
    /// The user it signs in as, if the server named one.
    pub user: Option<String>,
}

/// The credentials file. It is read and written anew by every method.
#[derive(Debug, Clone)]
pub struct Credentials {
    /// Where the file is, or will be.
    path: PathBuf,
}

/// The file's contents. There is no `Debug`, since it holds secrets.
#[derive(Serialize, Deserialize)]
struct Contents {
    /// One table for each server.
    #[serde(default)]
    server: Vec<Entry>,
}

/// A `[[server]]` table.
#[derive(Serialize, Deserialize)]
struct Entry {
    /// The server's scheme, host and port.
    origin: String,
    /// The user the token signs in as.
    #[serde(skip_serializing_if = "Option::is_none")]
    user: Option<String>,
    /// The secret, as text: a [`Token`] serialises as `[redacted]`.
    token: String,
}

impl Credentials {
    /// The user's file: `borrow-checker/credentials.toml` under
    /// `$XDG_STATE_HOME`, or under `~/.local/state` when that variable holds no
    /// absolute path.
    ///
    /// # Errors
    ///
    /// Returns [`CliError::Arg`] if neither directory is known.
    pub fn locate() -> CliResult<Self> {
        let state = std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| {
                directories::BaseDirs::new()
                    .map(|dirs| dirs.home_dir().join(".local").join("state"))
            })
            .ok_or_else(|| {
                CliError::Arg(
                    "cannot find where tokens are kept: set XDG_STATE_HOME or HOME".to_owned(),
                )
            })?;
        Ok(Self::at(
            state.join("borrow-checker").join("credentials.toml"),
        ))
    }

    /// The file at `path`, whose directory is private to the CLI.
    ///
    /// # Arguments
    ///
    /// * `path` - Where the file is, or will be.
    #[must_use = "returns the handle without reading the file"]
    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }

    /// Looks up the token for `server`.
    ///
    /// # Arguments
    ///
    /// * `server` - The server's address. Only its origin counts.
    ///
    /// # Returns
    ///
    /// The token, or `None` if none is kept or there is no file.
    ///
    /// # Errors
    ///
    /// Returns [`CliError::Arg`] if the file cannot be read, is open to other
    /// users or is not a credentials file.
    pub fn get(&self, server: &Url) -> CliResult<Option<Stored>> {
        let origin = origin(server);
        Ok(self
            .read()?
            .into_iter()
            .find_map(|(kept, stored)| (kept == origin).then_some(stored)))
    }

    /// Keeps `stored` for `server`, in place of any token it had.
    ///
    /// # Arguments
    ///
    /// * `server` - The server's address. Only its origin counts.
    /// * `stored` - The token to keep.
    ///
    /// # Errors
    ///
    /// Returns [`CliError::Arg`] if the file cannot be read, as for
    /// [`get`](Self::get), or cannot be written.
    #[cfg_attr(not(test), expect(dead_code, reason = "no command signs in"))]
    pub fn set(&self, server: &Url, stored: &Stored) -> CliResult<()> {
        let origin = origin(server);
        let mut entries = self.read()?;
        entries.retain(|(kept, _)| *kept != origin);
        entries.push((origin, stored.clone()));
        self.write(&entries)
    }

    /// Forgets the token for `server`.
    ///
    /// # Arguments
    ///
    /// * `server` - The server's address. Only its origin counts.
    ///
    /// # Returns
    ///
    /// The token that was kept, or `None`, which leaves the file as it was.
    ///
    /// # Errors
    ///
    /// As for [`set`](Self::set).
    #[cfg_attr(not(test), expect(dead_code, reason = "no command signs out"))]
    pub fn remove(&self, server: &Url) -> CliResult<Option<Stored>> {
        let origin = origin(server);
        let (removed, left): (Vec<_>, Vec<_>) = self
            .read()?
            .into_iter()
            .partition(|(kept, _)| *kept == origin);
        let Some((_, stored)) = removed.into_iter().next() else {
            return Ok(None);
        };
        self.write(&left)?;
        Ok(Some(stored))
    }

    /// Reads every entry as an origin and its token. A missing file has none.
    ///
    /// No error quotes the file's text, which holds secrets.
    ///
    /// # Errors
    ///
    /// As for [`get`](Self::get).
    fn read(&self) -> CliResult<Vec<(String, Stored)>> {
        let text = match std::fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(self.failed("read", &e)),
        };
        // Without Unix modes, the user's profile protects the file.
        #[cfg(unix)]
        self.check_private()?;
        let contents: Contents = toml::from_str(&text).map_err(|e| {
            let line = e
                .span()
                .and_then(|span| text.get(..span.start))
                .map(|before| before.matches('\n').count().saturating_add(1));
            self.corrupt(line)
        })?;
        contents
            .server
            .into_iter()
            .map(|entry| {
                let token = Token::new(entry.token).map_err(|_unusable| self.corrupt(None))?;
                let user = entry.user;
                Ok((entry.origin, Stored { token, user }))
            })
            .collect()
    }

    /// Refuses a file that other users can read or change.
    ///
    /// # Errors
    ///
    /// Returns [`CliError::Arg`] with the `chmod` that fixes it.
    #[cfg(unix)]
    fn check_private(&self) -> CliResult<()> {
        let metadata = std::fs::metadata(&self.path).map_err(|e| self.failed("read", &e))?;
        if metadata.permissions().mode() & 0o077 != 0 {
            let path = self.path.display().to_string();
            // Quoted for a shell, where `'\''` stands for a quote.
            let quoted = path.replace('\'', r"'\''");
            return Err(CliError::Arg(format!(
                "{path} holds tokens and is open to other users. Run chmod 600 '{quoted}'"
            )));
        }
        Ok(())
    }

    /// Replaces the file, so that a reader sees the old one or the new one.
    ///
    /// # Errors
    ///
    /// Returns [`CliError::Arg`] if the directory or the file cannot be written.
    fn write(&self, entries: &[(String, Stored)]) -> CliResult<()> {
        let contents = Contents {
            server: entries
                .iter()
                .map(|(origin, stored)| Entry {
                    origin: origin.clone(),
                    user: stored.user.clone(),
                    token: stored.token.expose().to_owned(),
                })
                .collect(),
        };
        let text = toml::to_string(&contents).map_err(|e| self.failed("write", &e))?;
        replace(&self.path, &text).map_err(|e| self.failed("write", &e))
    }

    /// The error for a file that could not be `action`ed.
    fn failed(&self, action: &str, cause: &dyn core::error::Error) -> CliError {
        CliError::Arg(format!("cannot {action} {}: {cause}", self.path.display()))
    }

    /// The error for a file that does not parse, at `line` if that is known.
    fn corrupt(&self, line: Option<usize>) -> CliError {
        let at = line.map_or_else(String::new, |n| format!(" at line {n}"));
        CliError::Arg(format!(
            "{} is not a credentials file{at}. Correct it or delete it.",
            self.path.display()
        ))
    }
}

/// The scheme, host and port of `server`, leaving out the scheme's own port.
fn origin(server: &Url) -> String {
    server.origin().ascii_serialization()
}

/// Writes `text` to a new file of mode `600` beside `path`, then renames it to
/// `path`. The directory is made mode `700`.
///
/// # Errors
///
/// Returns the first I/O error. The new file is then removed.
fn replace(path: &Path, text: &str) -> std::io::Result<()> {
    let dir = path.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    // Removed on drop unless it is renamed. It is created with mode `600`.
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(text.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use tempfile::TempDir;

    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).expect("a valid URL")
    }

    fn credentials(dir: &TempDir) -> (PathBuf, Credentials) {
        let path = dir.path().join("state").join("credentials.toml");
        (path.clone(), Credentials::at(path))
    }

    fn stored(token: &str) -> Stored {
        Stored {
            token: Token::new(token).expect("a valid token"),
            user: Some("alex".to_owned()),
        }
    }

    /// The token and user kept for `server`.
    fn kept(credentials: &Credentials, server: &str) -> Option<(String, Option<String>)> {
        credentials
            .get(&url(server))
            .expect("readable")
            .map(|found| (found.token.expose().to_owned(), found.user))
    }

    /// What [`kept`] finds after [`stored`] was set.
    fn invented(token: &str) -> (String, Option<String>) {
        (token.to_owned(), Some("alex".to_owned()))
    }

    #[cfg(unix)]
    fn set_mode(path: &Path, mode: u32) {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("chmod");
    }

    #[cfg(unix)]
    fn mode(path: &Path) -> u32 {
        std::fs::metadata(path)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777
    }

    #[rstest]
    #[case::another_path("https://a.example/path", true)]
    #[case::the_default_port("https://a.example:443", true)]
    #[case::another_scheme("http://a.example", false)]
    #[case::another_port("https://a.example:8443", false)]
    #[case::another_host("https://b.example", false)]
    fn a_token_goes_only_to_its_own_origin(#[case] server: &str, #[case] found: bool) {
        let dir = TempDir::new().expect("tempdir");
        let (_, credentials) = credentials(&dir);

        credentials
            .set(&url("https://a.example"), &stored("token-a"))
            .expect("set");

        assert_eq!(
            kept(&credentials, server),
            found.then(|| invented("token-a"))
        );
    }

    #[test]
    fn servers_keep_separate_tokens() {
        let dir = TempDir::new().expect("tempdir");
        let (_, credentials) = credentials(&dir);
        let (a, b) = ("https://a.example", "https://b.example");
        credentials.set(&url(a), &stored("token-a")).expect("set");
        credentials.set(&url(b), &stored("token-b")).expect("set");

        credentials.set(&url(a), &stored("token-c")).expect("set");
        assert_eq!(
            (kept(&credentials, a), kept(&credentials, b)),
            (Some(invented("token-c")), Some(invented("token-b")))
        );

        let removed = credentials.remove(&url(a)).expect("remove");
        assert_eq!(
            removed.map(|r| r.token.expose().to_owned()),
            Some("token-c".to_owned())
        );
        assert_eq!(
            (kept(&credentials, a), kept(&credentials, b)),
            (None, Some(invented("token-b")))
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_file_and_its_directory_are_private() {
        let dir = TempDir::new().expect("tempdir");
        let (path, credentials) = credentials(&dir);
        let parent = path.parent().expect("parent");
        std::fs::create_dir_all(parent).expect("mkdir");
        set_mode(parent, 0o755);
        set_mode(dir.path(), 0o755);

        credentials
            .set(&url("https://a.example"), &stored("token-a"))
            .expect("set");

        assert_eq!(
            (mode(&path), mode(parent), mode(dir.path())),
            (0o600, 0o700, 0o755)
        );
        let left: Vec<_> = std::fs::read_dir(parent)
            .expect("read dir")
            .map(|entry| entry.expect("entry").path())
            .collect();
        assert_eq!(left, [path]);
    }

    #[cfg(unix)]
    #[test]
    fn a_file_others_can_read_is_refused() {
        let dir = TempDir::with_prefix("a space ").expect("tempdir");
        let (path, credentials) = credentials(&dir);
        let server = url("https://a.example");
        credentials.set(&server, &stored("token-a")).expect("set");
        set_mode(&path, 0o644);

        let refused = credentials.get(&server).expect_err("refused").to_string();

        let fix = format!("chmod 600 '{}'", path.display());
        assert!(refused.ends_with(&fix), "{refused}");
    }

    #[cfg(unix)]
    #[test]
    fn a_relative_xdg_state_home_is_ignored() {
        for (name, value) in [
            ("HOME", "/invented/home"),
            ("XDG_STATE_HOME", "relative/state"),
        ] {
            // SAFETY: nextest runs each test in its own process, and this one
            // has no other thread that reads the environment.
            unsafe { std::env::set_var(name, value) }
        }

        let located = Credentials::locate().expect("located");

        assert_eq!(
            located.path,
            Path::new("/invented/home/.local/state/borrow-checker/credentials.toml")
        );
    }

    #[rstest]
    #[case::not_toml("[[server]]\ntoken = \"hunter2")]
    #[case::wrong_type("[[server]]\norigin = \"https://a.example\"\ntoken = 123456789\n")]
    #[case::unusable_token("[[server]]\norigin = \"https://a.example\"\ntoken = \"hunter 2\"\n")]
    fn a_corrupt_file_is_named_and_kept(#[case] text: &str) {
        let dir = TempDir::new().expect("tempdir");
        let (path, credentials) = credentials(&dir);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(&path, text).expect("write");
        #[cfg(unix)]
        set_mode(&path, 0o600);
        let server = url("https://a.example");

        let read = credentials.get(&server).expect_err("get fails");
        let written = credentials
            .set(&server, &stored("token-a"))
            .expect_err("set fails");

        for error in [format!("{read} {read:?}"), format!("{written} {written:?}")] {
            assert!(error.contains("credentials.toml"), "{error}");
            for secret in ["hunter", "123456789", "a.example"] {
                assert!(!error.contains(secret), "{error}");
            }
        }
        assert_eq!(std::fs::read_to_string(&path).expect("read"), text);
    }
}
