//! Arguments of the transaction commands.

/// Arguments for the `amend_transaction` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct AmendTransactionArgs {
    /// The transaction to change.
    pub target: crate::TransactionTarget,
    /// Changes to the transaction itself.
    pub changes: crate::TransactionChanges,
    /// Changes to its postings, applied in order. Each selector reads the
    /// postings as stored, and one posting may be named once.
    pub postings: Vec<crate::PostingStep>,
}

/// Arguments for the `record_transaction` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct RecordTransactionArgs {
    /// Transaction date.
    #[ts(as = "crate::typescript::IsoDate")]
    pub date: jiff::civil::Date,
    /// Free-text description.
    pub description: String,
    /// Metadata in display order. A key may repeat.
    pub metadata: Vec<crate::TypedMeta>,
    /// Tags, each by ID or path. A path naming no tag creates it.
    pub tags: Vec<String>,
    /// The postings, in display order.
    pub postings: Vec<crate::PostingDraft>,
}
