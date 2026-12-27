//! Core error types.

use bc_models::AccountId;
use bc_models::ImportBatchId;
use bc_models::TransactionId;

use crate::DiscardDependant;

/// The result type used throughout `bc-core`.
pub type BcResult<T> = Result<T, BcError>;

/// Errors produced by the BorrowChecker core engine.
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum BcError {
    /// An entity with the given ID was not found.
    #[error("not found: {0}")]
    NotFound(String),
    /// Another BorrowChecker process holds the database's lock file.
    #[error("database is in use by another BorrowChecker process (lock: {})", .0.display())]
    DatabaseInUse(std::path::PathBuf),
    /// The account has already been archived and cannot be archived again.
    #[error("account already archived: {0}")]
    AlreadyArchived(AccountId),
    /// The account has already been closed and cannot be closed again.
    #[error("account already closed: {0}")]
    AlreadyClosed(AccountId),
    /// The account is not archived and cannot be unarchived.
    #[error("account is not archived: {0}")]
    NotArchived(AccountId),
    /// The account is not closed and cannot be reopened.
    #[error("account is not closed: {0}")]
    NotClosed(AccountId),
    /// An operation is not valid for the given account type.
    #[error("invalid account type for {operation}: account {account_id} is {account_type:?}")]
    InvalidAccountType {
        /// The operation that was attempted.
        operation: &'static str,
        /// The account that was rejected.
        account_id: bc_models::AccountId,
        /// The type that was found.
        account_type: bc_models::AccountType,
    },
    /// A supplied parameter violates a business rule.
    #[error("invalid input: {0}")]
    InvalidInput(String),
    /// A value could not be parsed from its stored representation.
    #[error("data error: {0}")]
    BadData(String),
    /// A tag could not be deleted because it is still referenced by a budget filter.
    #[error("tag in use: {0}")]
    TagInUse(String),
    /// An import batch cannot be discarded because later batches built on
    /// it. One that owns legs on its transactions would be left describing
    /// money from nowhere once its legs go, and one that edited or deleted a
    /// transaction it created or edited must be taken back first. Discard the
    /// dependants first, newest first.
    #[error("{}", blocked_message(batch, dependants))]
    DiscardBlocked {
        /// The batch that was refused.
        batch: ImportBatchId,
        /// The batches that built on it, newest first: the order to discard
        /// them in.
        dependants: Vec<DiscardDependant>,
    },
    /// A commodity marker (code, symbol, or alias) collides with another commodity.
    #[error("marker conflict: '{marker}' already maps to {existing}")]
    MarkerConflict {
        /// The colliding marker string.
        marker: String,
        /// The canonical code of the commodity that already owns the marker.
        existing: String,
    },
    /// A commodity could not be deleted because it is still referenced.
    #[error("commodity in use: {0}")]
    CommodityInUse(String),
    /// A commodity code was empty or contained only whitespace.
    #[error("commodity code must not be empty or blank")]
    EmptyCommodityCode,
    /// Two transactions cannot be merged (posting count, elided or zero amount, or commodity).
    #[error("not mergeable: {reason}")]
    NotMergeable {
        /// Human-readable reason the merge was rejected.
        reason: String,
    },
    /// A transaction has no merge history to reverse.
    #[error("not merged: {0}")]
    NotMerged(TransactionId),
    /// A merge cannot be reversed because the absorbed leg changed while merged.
    #[error("not unmergeable: {reason}")]
    NotUnmergeable {
        /// Human-readable reason the unmerge was rejected.
        reason: String,
    },
    /// Query text did not parse or resolve; each diagnostic carries the span
    /// of the text it concerns.
    #[error("invalid query: {}", query_message(.0))]
    Query(Vec<bc_query::Diagnostic>),
    /// A file could not be read or written.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    /// A database error.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// A JSON serialisation or deserialisation error.
    #[error("serialisation error: {0}")]
    Serialisation(#[from] serde_json::Error),
    /// A database migration error.
    #[error("migration error: {0}")]
    Migration(#[from] sqlx::migrate::MigrateError),
    /// A whole-transaction edit was computed from a version that has since
    /// changed.
    #[error("transaction {0} changed since it was opened")]
    Conflict(String),
    /// An account edit was computed from a version that has since changed:
    /// the account's event count no longer matches the caller's.
    #[error("account {0} changed since it was opened")]
    AccountConflict(AccountId),
}

/// Joins a query's error messages for [`BcError::Query`]'s display.
///
/// # Arguments
///
/// * `problems` - The query's error diagnostics.
///
/// # Returns
///
/// The messages, separated by `; `.
fn query_message(problems: &[bc_query::Diagnostic]) -> String {
    problems
        .iter()
        .map(|d| d.message.as_str())
        .collect::<Vec<_>>()
        .join("; ")
}

/// Renders the one-line message for [`BcError::DiscardBlocked`].
///
/// # Arguments
///
/// * `batch` - The batch that was refused.
/// * `dependants` - The batches that built on it, newest first.
///
/// # Returns
///
/// The message, naming the first batch to discard.
fn blocked_message(batch: &ImportBatchId, dependants: &[DiscardDependant]) -> String {
    let noun = if dependants.len() == 1 {
        "batch"
    } else {
        "batches"
    };
    let first = dependants
        .first()
        .map_or_else(String::new, |d| format!("; discard {} first", d.batch_id));
    format!(
        "import batch {batch} cannot be discarded: {} later {noun} built on its \
         transactions{first}",
        dependants.len()
    )
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn not_found_error_displays_id() {
        let err = BcError::NotFound("account_01j".to_owned());
        assert!(err.to_string().contains("account_01j"));
    }

    #[test]
    fn invalid_input_error_displays() {
        let err = BcError::InvalidInput("bad param".to_owned());
        assert!(err.to_string().contains("bad param"));
    }

    #[test]
    fn already_archived_error_displays_id() {
        let id = AccountId::new();
        let err = BcError::AlreadyArchived(id.clone());
        assert!(err.to_string().contains(&id.to_string()));
    }

    fn dependant(importer: &str) -> DiscardDependant {
        DiscardDependant {
            batch_id: ImportBatchId::new(),
            importer: importer.to_owned(),
            started_at: jiff::Timestamp::UNIX_EPOCH,
            postings: 1,
            transactions: 1,
            edited: 0,
        }
    }

    #[test]
    fn discard_blocked_names_the_count_and_the_first_dependant() {
        let batch = ImportBatchId::new();
        let newest = dependant("ledger");
        let first = newest.batch_id.clone();
        let err = BcError::DiscardBlocked {
            batch: batch.clone(),
            dependants: vec![newest, dependant("csv")],
        };
        assert_eq!(
            err.to_string(),
            format!(
                "import batch {batch} cannot be discarded: 2 later batches built on \
                 its transactions; discard {first} first"
            )
        );
    }

    #[test]
    fn discard_blocked_with_one_dependant_is_singular() {
        let batch = ImportBatchId::new();
        let only = dependant("ledger");
        let first = only.batch_id.clone();
        let err = BcError::DiscardBlocked {
            batch: batch.clone(),
            dependants: vec![only],
        };
        assert_eq!(
            err.to_string(),
            format!(
                "import batch {batch} cannot be discarded: 1 later batch built on \
                 its transactions; discard {first} first"
            )
        );
    }
}
