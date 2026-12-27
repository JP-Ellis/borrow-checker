//! Arguments of the account commands.

/// Arguments for the `get_account_detail` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct GetAccountDetailArgs {
    /// Account ID, or colon path such as `Assets:Bank`.
    pub id: String,
}

/// Arguments for the `create_account` command.
#[derive(bon::Builder, Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct CreateAccountArgs {
    /// Display name.
    pub name: String,
    /// Parent account ID, or `None` for a root.
    pub parent_id: Option<String>,
    /// Account type; a child must match its parent's.
    pub account_type: crate::AccountType,
    /// Free-text description.
    pub description: Option<String>,
    /// Allowed commodity codes, in order; the first is the display default.
    pub commodity_codes: Vec<String>,
    /// Tag IDs to attach.
    pub tag_ids: Vec<String>,
    /// Date the account opened, or `None` to leave it undeclared.
    #[ts(as = "Option<crate::typescript::IsoDate>")]
    pub opened_on: Option<jiff::civil::Date>,
    /// Acquisition record, for an account that tracks a physical asset.
    pub acquisition: Option<crate::AcquisitionDto>,
}

/// Arguments for the `create_account_path` command.
#[derive(bon::Builder, Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct CreateAccountPathArgs {
    /// Colon path of the account, such as `Assets:Bank:Checking`.
    pub path: String,
    /// Account type, or `None` to take the root's. A new root's type follows
    /// from its name: Assets, Liabilities, Equity, Income or Expenses.
    pub account_type: Option<crate::AccountType>,
    /// Free-text description.
    pub description: Option<String>,
    /// Colon paths of existing tags to attach.
    pub tags: Vec<String>,
    /// Date the account opened, or `None` to leave it undeclared.
    #[ts(as = "Option<crate::typescript::IsoDate>")]
    pub opened_on: Option<jiff::civil::Date>,
    /// Acquisition record, for an account that tracks a physical asset.
    pub acquisition: Option<crate::AcquisitionDto>,
}

/// Arguments for the `update_account` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct UpdateAccountArgs {
    /// Account ID.
    pub id: String,
    /// The account's event count when the editor loaded it.
    pub expected_events: u64,
    /// The changes to apply.
    pub patch: crate::AccountPatchDto,
}

/// Arguments for the `close_account` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct CloseAccountArgs {
    /// Account ID.
    pub id: String,
    /// The closing date.
    #[ts(as = "crate::typescript::IsoDate")]
    pub on: jiff::civil::Date,
    /// Close the open descendants too, rather than refusing.
    pub cascade: bool,
}

/// Arguments for the `reopen_account` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct ReopenAccountArgs {
    /// Account ID.
    pub id: String,
}

/// Arguments for the `archive_account` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct ArchiveAccountArgs {
    /// Account ID.
    pub id: String,
    /// Archive the active descendants too, rather than refusing.
    pub cascade: bool,
}

/// Arguments for the `unarchive_account` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct UnarchiveAccountArgs {
    /// Account ID.
    pub id: String,
}

/// Arguments for the `preview_close_account` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct PreviewCloseAccountArgs {
    /// Account ID.
    pub id: String,
    /// The prospective closing date.
    #[ts(as = "crate::typescript::IsoDate")]
    pub on: jiff::civil::Date,
}

/// Arguments for the `preview_archive_account` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct PreviewArchiveAccountArgs {
    /// Account ID.
    pub id: String,
}
