//! Arguments of the export command.

/// Arguments for the `export_ledger` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct ExportLedgerArgs {
    /// The name of a loaded exporter plugin, such as `beancount`.
    pub format: String,
    /// How much bookkeeping to export.
    pub level: crate::ExportLevel,
    /// First day to export; `None` for no lower bound.
    #[ts(as = "Option<crate::typescript::IsoDate>")]
    pub from: Option<jiff::civil::Date>,
    /// Exclusive end; `None` for no upper bound.
    #[ts(as = "Option<crate::typescript::IsoDate>")]
    pub until: Option<jiff::civil::Date>,
    /// Query text a transaction must match; `None` matches every one.
    pub query: Option<String>,
}
