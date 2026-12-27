//! Where a command runs: the in-process command layer.

use bc_api::BcError;
use bc_api::Command;
use bc_api::Reply;
use bc_service::AppState;
use bc_service::Handle;

use crate::error::CliResult;

/// Where the CLI runs its commands.
#[non_exhaustive]
pub enum Backend {
    /// This process, on the local ledger.
    Local(Box<AppState>),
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
    /// Returns the command's own [`BcError`].
    pub async fn call<C>(&self, args: C::Args) -> Result<Reply<C::Output>, BcError>
    where
        C: Command,
        AppState: Handle<C>,
    {
        match self {
            Self::Local(state) => state.call::<C>(args).await,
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
    /// Returns a [`crate::error::CliError`] naming `operation` when this
    /// backend has no in-process state. [`Self::Local`] always has one.
    #[expect(
        clippy::unnecessary_wraps,
        reason = "callers handle the refusal of a backend that is not local"
    )]
    pub fn local(&self, operation: &str) -> CliResult<&AppState> {
        match self {
            Self::Local(state) => {
                tracing::debug!(operation, "running on the local ledger");
                Ok(state)
            }
        }
    }
}
