//! CLI-level error and result types.

/// Result alias for all CLI operations.
pub type CliResult<T> = Result<T, CliError>;

/// Top-level error type for the `borrow-checker` CLI.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum CliError {
    /// An error from the command layer the CLI shares with the server, which
    /// is how every ledger error arrives.
    #[error("{}", service_message(.0))]
    Service(#[from] bc_api::BcError),

    /// An I/O error (file reading/writing, stdout).
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    /// A JSON serialisation or deserialisation error.
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    /// An invalid command-line argument.
    #[error("{0}")]
    Arg(String),

    /// An import committed what parsed, but some of its source files did not
    /// read or parse. Or an upload stored some files and refused others.
    #[error("{0}")]
    FilesFailed(String),

    /// A file was refused whole before anything was written.
    #[error("{0}")]
    Preflight(String),
}

/// The text to show for a command's error.
///
/// [`bc_api::BcError`] prefixes some variants with their kind, for a client
/// that shows no other context. Their detail already reads as a whole message
/// on a terminal.
fn service_message(error: &bc_api::BcError) -> String {
    if let bc_api::BcError::Validation(detail)
    | bc_api::BcError::Conflict(detail)
    | bc_api::BcError::Internal(detail) = error
    {
        return detail.clone();
    }
    error.to_string()
}

/// Returns the exit code for `error`, which a script can branch on.
///
/// | Code | Meaning |
/// | --- | --- |
/// | 2 | Nothing has the given ID or name. |
/// | 3 | The account is already in the state asked for. |
/// | 4 | The account is not in the state the operation requires. |
/// | 5 | Fix the input files and run again. |
/// | 1 | Anything else. |
///
/// From an import, 5 means the import committed but some source files did not
/// read or parse. From `import upload`, it means at least one file was refused
/// and the others are stored. From `transaction apply`, it means the whole file
/// was refused and nothing was written.
///
/// # Arguments
///
/// * `error` - The error that ended the command.
///
/// # Returns
///
/// The process exit code, never 0.
#[must_use = "returns the exit code without exiting"]
pub fn exit_code(error: &CliError) -> i32 {
    use bc_api::BcError as Service;

    match error {
        CliError::Service(Service::NotFound(_)) => 2,
        CliError::Service(Service::AlreadyArchived(_) | Service::AlreadyClosed(_)) => 3,
        CliError::Service(Service::NotArchived(_) | Service::NotClosed(_)) => 4,
        CliError::FilesFailed(_)
        | CliError::Preflight(_)
        | CliError::Service(Service::Preflight(_)) => 5,
        CliError::Service(_) | CliError::Io(_) | CliError::Json(_) | CliError::Arg(_) => 1,
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_api::BcError;
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::not_found(BcError::NotFound("a".to_owned()), 2_i32, "not found: a")]
    #[case::already_archived(
        BcError::AlreadyArchived("a".to_owned()),
        3_i32,
        "account already archived: a"
    )]
    #[case::already_closed(BcError::AlreadyClosed("a".to_owned()), 3_i32, "account already closed: a")]
    #[case::not_archived(BcError::NotArchived("a".to_owned()), 4_i32, "account is not archived: a")]
    #[case::not_closed(BcError::NotClosed("a".to_owned()), 4_i32, "account is not closed: a")]
    #[case::preflight(BcError::Preflight("a".to_owned()), 5_i32, "a")]
    #[case::validation(BcError::Validation("a".to_owned()), 1_i32, "a")]
    #[case::conflict(BcError::Conflict("a".to_owned()), 1_i32, "a")]
    #[case::internal(BcError::Internal("a".to_owned()), 1_i32, "a")]
    #[case::query(
        BcError::Query(vec![bc_api::QueryProblem::new("a", 0, 1)]),
        1_i32,
        "invalid query: a"
    )]
    #[case::signed_out(
        BcError::SignedOut,
        1_i32,
        "your sign-in has expired. Open this site in a new tab to sign in, then try again."
    )]
    fn a_service_error_has_its_exit_code_and_text(
        #[case] error: BcError,
        #[case] code: i32,
        #[case] text: &str,
    ) {
        let shown = CliError::from(error);

        assert_eq!(
            (exit_code(&shown), shown.to_string()),
            (code, text.to_owned())
        );
    }
}
