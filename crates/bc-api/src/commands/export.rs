//! Arguments of the export and apply commands.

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

/// Arguments for the `apply_transactions` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct ApplyTransactionsArgs {
    /// What messages call the file. It names no file on the server.
    pub file_name: String,
    /// The text of the edited working export.
    pub contents: String,
    /// The sidecar text the export came with.
    pub sidecar: String,
    /// Report what would happen, writing nothing.
    pub dry_run: bool,
    /// Flag each edited or created transaction for review. Otherwise an edited
    /// one keeps its review state and a created one is unreconciled.
    pub flag: bool,
}
