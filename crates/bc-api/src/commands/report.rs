//! Arguments of the report commands.

/// Arguments for the `net_worth` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct NetWorthArgs {
    /// Commodity to report in, as typed. `None` takes the `display-commodity`
    /// setting.
    pub commodity: Option<String>,
}

/// Arguments for the `category_report` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct CategoryReportArgs {
    /// First day of the window.
    #[ts(as = "crate::typescript::IsoDate")]
    pub start: jiff::civil::Date,
    /// Exclusive end of the window.
    #[ts(as = "crate::typescript::IsoDate")]
    pub end: jiff::civil::Date,
    /// Accounts to report on, each with its descendants, named by ID or colon
    /// path. Empty reports on every account.
    pub accounts: Vec<String>,
    /// Tags to report on, named by colon path; a posting with any of them
    /// counts. Empty applies no tag filter.
    pub tags: Vec<String>,
    /// Commodity to report in, as typed. `None` takes the `display-commodity`
    /// setting.
    pub commodity: Option<String>,
}
