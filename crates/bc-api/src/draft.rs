//! Transactions and postings as a person names them: accounts and tags by path
//! or ID, metadata values as text.
//!
//! The service looks the names up and types the values, so a client needs no
//! account tree, tag list or metadata key registry of its own.

use jiff::civil::Date;
use serde::Deserialize;
use serde::Serialize;
use ts_rs::TS;

use crate::Amount;
use crate::Cost;
use crate::Quote;
use crate::Transaction;

/// One metadata entry with its value as typed.
///
/// The value takes the key's registered type. A key the registry does not hold
/// takes the type the text reads as.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct TypedMeta {
    /// The key, in any case.
    pub key: String,
    /// The value as typed.
    pub value: String,
}

impl TypedMeta {
    /// Creates a new [`TypedMeta`].
    ///
    /// # Arguments
    ///
    /// * `key` - The key, in any case.
    /// * `value` - The value as typed.
    #[must_use = "constructs a `TypedMeta` without storing it"]
    #[inline]
    pub fn new(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
        }
    }
}

/// The dates a posting accrues over, both included.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct Spread {
    /// The first day.
    #[ts(as = "crate::typescript::IsoDate")]
    pub from: Date,
    /// The last day.
    #[ts(as = "crate::typescript::IsoDate")]
    pub until: Date,
}

impl Spread {
    /// Creates a new [`Spread`].
    ///
    /// # Arguments
    ///
    /// * `from` - The first day.
    /// * `until` - The last day.
    #[must_use = "constructs a `Spread` without attaching it to a posting"]
    #[inline]
    pub const fn new(from: Date, until: Date) -> Self {
        Self { from, until }
    }
}

/// A posting to write.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[builder(on(String, into))]
#[non_exhaustive]
pub struct PostingDraft {
    /// The account, by ID or colon path such as `Assets:Bank`.
    pub account: String,
    /// The amount, or `None` to elide it.
    pub amount: Option<Amount>,
    /// Price annotation, or `None`.
    pub price: Option<Quote>,
    /// Cost basis, or `None`.
    pub cost: Option<Cost>,
    /// Accrual spread, or `None`.
    pub spread: Option<Spread>,
    /// Metadata in display order. A key may repeat.
    #[builder(default)]
    pub metadata: Vec<TypedMeta>,
    /// Tags, each by ID or path. A path naming no tag creates it.
    #[builder(default)]
    pub tags: Vec<String>,
}

/// What `record_transaction` wrote.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct RecordedTransaction {
    /// The transaction as stored.
    pub transaction: Transaction,
    /// The tag paths the call created, sorted.
    pub created_tags: Vec<String>,
}

impl RecordedTransaction {
    /// Creates a new [`RecordedTransaction`].
    ///
    /// # Arguments
    ///
    /// * `transaction` - The transaction as stored.
    /// * `created_tags` - The tag paths the call created, sorted.
    #[must_use = "constructs a `RecordedTransaction` reply; writes nothing"]
    #[inline]
    pub const fn new(transaction: Transaction, created_tags: Vec<String>) -> Self {
        Self {
            transaction,
            created_tags,
        }
    }
}
