//! Arguments of the transaction commands.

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
