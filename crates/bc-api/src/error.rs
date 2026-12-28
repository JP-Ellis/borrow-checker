//! Serialisable error types returned by commands.

use serde::Deserialize;
use serde::Serialize;
use thiserror::Error;
use ts_rs::TS;

/// Serialisable error type returned by every command.
///
/// Every payload is owned data, so the type stays `Send + Sync` and
/// serialises cleanly across the API boundary without native-only error sources.
///
/// On the wire it is `{"kind": "not_found", "detail": "account-001"}`, so a
/// client branches on `kind` without parsing text. [`Error::SignedOut`] has no
/// `detail`.
///
/// # Example
///
/// ```rust
/// use bc_api::BcError;
/// let e = BcError::NotFound("account-001".to_owned());
/// assert_eq!(e.to_string(), "not found: account-001");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, Error)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
#[ts(rename = "BcError")]
#[non_exhaustive]
#[expect(
    clippy::error_impl_error,
    reason = "named `Error` internally; re-exported as `BcError` at the crate root following workspace convention"
)]
pub enum Error {
    /// A requested resource could not be found.
    #[error("not found: {0}")]
    NotFound(String),

    /// An argument or field failed validation.
    #[error("validation error: {0}")]
    Validation(String),

    /// The target changed since the client loaded it; the write was refused.
    #[error("conflict: {0}")]
    Conflict(String),

    /// The account, named by its ID, is already archived.
    #[error("account already archived: {0}")]
    AlreadyArchived(String),

    /// The account, named by its ID, is already closed.
    #[error("account already closed: {0}")]
    AlreadyClosed(String),

    /// The account, named by its ID, is not archived.
    #[error("account is not archived: {0}")]
    NotArchived(String),

    /// The account, named by its ID, is not closed.
    #[error("account is not closed: {0}")]
    NotClosed(String),

    /// A file was refused whole before anything was written.
    #[error("{0}")]
    Preflight(String),

    /// The client was built from a different API contract than the server, so
    /// the call was refused before its arguments were read.
    #[error("API contract mismatch: {0}")]
    ContractMismatch(String),

    /// An unexpected internal error occurred.
    #[error("internal error: {0}")]
    Internal(String),

    /// Query text did not parse or resolve.
    #[error("invalid query: {}", joined(.0))]
    Query(Vec<QueryProblem>),

    /// The sign-in in front of the server has expired.
    ///
    /// A new tab keeps this page, and any unsaved edit, open while signing in.
    #[error("your sign-in has expired. Open this site in a new tab to sign in, then try again.")]
    SignedOut,
}

/// One problem with query text: what is wrong, and the byte range
/// `[start, end)` of the text it concerns.
///
/// The range indexes the `query` of the request that failed. The stats,
/// sparkline and budget pages send a reprint with some top-level conjuncts
/// stripped, so slice that text, never the stored filter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct QueryProblem {
    /// What is wrong.
    pub message: String,
    /// Byte offset of the first character concerned.
    pub start: usize,
    /// Byte offset one past the last character concerned.
    pub end: usize,
}

impl QueryProblem {
    /// Creates a problem.
    ///
    /// # Arguments
    ///
    /// * `message` - What is wrong.
    /// * `start` - Byte offset of the first character concerned.
    /// * `end` - Byte offset one past the last.
    #[must_use = "constructs a `QueryProblem` without raising or reporting it"]
    pub fn new(message: impl Into<String>, start: usize, end: usize) -> Self {
        Self {
            message: message.into(),
            start,
            end,
        }
    }
}

/// Joins problems' messages for [`Error::Query`]'s display.
fn joined(problems: &[QueryProblem]) -> String {
    problems
        .iter()
        .map(|p| p.message.as_str())
        .collect::<Vec<_>>()
        .join("; ")
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use serde_json::json;

    use super::*;

    #[test]
    fn not_found_display() {
        let e = Error::NotFound("account-001".to_owned());
        assert_eq!(e.to_string(), "not found: account-001");
    }

    #[test]
    fn validation_display() {
        let e = Error::Validation("amount must be positive".to_owned());
        assert_eq!(e.to_string(), "validation error: amount must be positive");
    }

    #[test]
    fn conflict_display() {
        let e = Error::Conflict("transaction tx-1 changed since it was opened".to_owned());
        assert_eq!(
            e.to_string(),
            "conflict: transaction tx-1 changed since it was opened"
        );
    }

    #[test]
    fn query_display_joins_messages() {
        let e = Error::Query(vec![
            QueryProblem::new("unknown key '@pyee' (did you mean '@payee'?)", 0, 5),
            QueryProblem::new("unclosed group", 8, 9),
        ]);
        assert_eq!(
            e.to_string(),
            "invalid query: unknown key '@pyee' (did you mean '@payee'?); unclosed group"
        );
    }

    #[rstest]
    #[case::detail(
        Error::NotFound("account-001".to_owned()),
        json!({ "kind": "not_found", "detail": "account-001" })
    )]
    #[case::structured_detail(
        Error::Query(vec![QueryProblem::new("unclosed group", 8, 9)]),
        json!({
            "kind": "query",
            "detail": [{ "message": "unclosed group", "start": 8_i32, "end": 9_i32 }],
        })
    )]
    #[case::preflight(
        Error::Preflight("2 problems".to_owned()),
        json!({ "kind": "preflight", "detail": "2 problems" })
    )]
    #[case::no_detail(Error::SignedOut, json!({ "kind": "signed_out" }))]
    fn wire_shape(#[case] error: Error, #[case] wire: serde_json::Value) {
        assert_eq!(serde_json::to_value(&error).expect("serialises"), wire);
        let read: Error = serde_json::from_value(wire).expect("deserialises");
        assert_eq!(read, error);
    }

    #[test]
    fn is_send_sync() {
        fn assert_send_sync<T>()
        where
            T: Send + Sync,
        {
        }
        assert_send_sync::<Error>();
    }
}
