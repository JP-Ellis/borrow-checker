//! Where a command runs: this process, or a server.

use bc_api::BcError;
use bc_api::Command;
use bc_api::Reply;
use bc_api::StoredUpload;
use bc_service::AppState;
use bc_service::Handle;

use crate::error::CliError;
use crate::error::CliResult;
use crate::remote::Failure;
use crate::remote::RemoteClient;

/// The note after output that holds a path from the ledger's machine.
pub const SERVER_PATH: &str = "the path is on the server, not on this machine";

/// Where the CLI runs its commands.
#[non_exhaustive]
pub enum Backend {
    /// This process, on the local ledger.
    Local(Box<AppState>),
    /// A server, on the ledger it holds.
    Remote(Box<RemoteClient>),
}

impl Backend {
    /// Runs command `C`.
    ///
    /// # Arguments
    ///
    /// * `args` - The command's typed arguments.
    ///
    /// # Returns
    ///
    /// The command's output, with any warnings the call raised.
    ///
    /// # Errors
    ///
    /// Returns the command's own [`BcError`], or that of
    /// [`RemoteClient::call`].
    pub async fn call<C>(&self, args: C::Args) -> Result<Reply<C::Output>, BcError>
    where
        C: Command,
        AppState: Handle<C>,
    {
        match self {
            Self::Local(state) => state.call::<C>(args).await,
            Self::Remote(client) => client.call::<C>(args).await,
        }
    }

    /// Stores a statement where an import profile reads its files.
    ///
    /// # Arguments
    ///
    /// * `profile` - The import profile's name.
    /// * `file_name` - The name to store the statement under.
    /// * `bytes` - The statement.
    ///
    /// # Returns
    ///
    /// The name, and whether the same file was already there.
    ///
    /// # Errors
    ///
    /// Returns the error of [`AppState::store_upload`] as
    /// [`Failure::Refused`], or the failure of [`RemoteClient::store_upload`].
    pub async fn store_upload(
        &self,
        profile: &str,
        file_name: &str,
        bytes: Vec<u8>,
    ) -> Result<Reply<StoredUpload>, Failure> {
        match self {
            Self::Local(state) => state
                .store_upload(profile, file_name, bytes)
                .await
                .map_err(Failure::Refused),
            Self::Remote(client) => client.store_upload(profile, file_name, bytes).await,
        }
    }

    /// Returns the in-process state, for an operation that only works on the
    /// machine holding the ledger.
    ///
    /// # Arguments
    ///
    /// * `operation` - The operation as the user typed it, such as
    ///   `backup rekey`.
    ///
    /// # Errors
    ///
    /// Returns [`CliError::Arg`] naming `operation` when commands run on a
    /// server.
    pub fn local(&self, operation: &str) -> CliResult<&AppState> {
        match self {
            Self::Local(state) => {
                tracing::debug!(operation, "running on the local ledger");
                Ok(state)
            }
            Self::Remote(client) => Err(CliError::Arg(format!(
                "`{operation}` works only on a local ledger, and this command would run on {}. \
                 To run it on this machine's ledger, add --server \"\"",
                client.url()
            ))),
        }
    }

    /// Whether commands run on a server.
    #[must_use = "returns where commands run and changes nothing"]
    pub fn is_remote(&self) -> bool {
        matches!(self, Self::Remote(_))
    }

    /// Prints `note` on stderr when commands run on a server.
    ///
    /// It explains stdout text that a user would take to be about this machine.
    ///
    /// # Arguments
    ///
    /// * `note` - The sentence to print.
    #[expect(clippy::print_stderr, reason = "CLI output")]
    pub fn note_if_remote(&self, note: &str) {
        if self.is_remote() {
            eprintln!("note: {note}");
        }
    }
}
