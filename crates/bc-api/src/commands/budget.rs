//! Arguments of the budget commands.

/// Arguments for the `get_budget_overview` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct GetBudgetOverviewArgs {
    /// Display period.
    pub period_type: crate::Period,
    /// Display period start.
    #[ts(as = "crate::typescript::IsoDate")]
    pub period_start: jiff::civil::Date,
    /// Global transaction filter.
    pub filter: Option<crate::Filter>,
}

/// Arguments for the `get_native_periods` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct GetNativePeriodsArgs {
    /// Budget ID.
    pub budget_id: String,
    /// Inclusive display start.
    #[ts(as = "crate::typescript::IsoDate")]
    pub display_start: jiff::civil::Date,
    /// Exclusive display end.
    #[ts(as = "crate::typescript::IsoDate")]
    pub display_end: jiff::civil::Date,
    /// Global transaction filter.
    pub filter: Option<crate::Filter>,
}

/// Arguments for the `get_budget_row_transactions` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct GetBudgetRowTransactionsArgs {
    /// Budget tree row ID.
    pub row_id: String,
    /// Display period.
    pub period_type: crate::Period,
    /// Display period start.
    #[ts(as = "crate::typescript::IsoDate")]
    pub period_start: jiff::civil::Date,
    /// Global transaction filter.
    pub filter: Option<crate::Filter>,
}

/// Arguments for the `list_budget_revisions` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct ListBudgetRevisionsArgs {
    /// Budget ID.
    pub budget_id: String,
    /// Inclusive display start.
    #[ts(as = "crate::typescript::IsoDate")]
    pub display_start: jiff::civil::Date,
    /// Exclusive display end.
    #[ts(as = "crate::typescript::IsoDate")]
    pub display_end: jiff::civil::Date,
}

/// Arguments for the `resolve_effective_date` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct ResolveEffectiveDateArgs {
    /// Budget ID.
    pub budget_id: String,
    /// Requested date.
    #[ts(as = "crate::typescript::IsoDate")]
    pub date: jiff::civil::Date,
    /// Revision to ignore while resolving.
    pub exclude_revision_id: Option<String>,
}

/// The date `resolve_effective_date` settled on.
// [`Command::Output`] needs `TS`, which `jiff`'s own type lacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(transparent)]
pub struct EffectiveDate(#[ts(as = "crate::typescript::IsoDate")] pub jiff::civil::Date);

/// Arguments for the `revise_budget` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct ReviseBudgetArgs {
    /// Budget ID.
    pub budget_id: String,
    /// Revision to amend, or `None` to add one.
    pub revision_id: Option<String>,
    /// Revision start.
    #[ts(as = "crate::typescript::IsoDate")]
    pub effective_from: jiff::civil::Date,
    /// Display name.
    pub name: Option<String>,
    /// Target expression.
    pub target: Option<String>,
    /// Target currency.
    pub target_currency: Option<String>,
    /// Spend or save intent.
    pub intent: Option<crate::BudgetIntent>,
    /// Rollover policy.
    pub rollover: crate::RolloverPolicy,
    /// Budget period.
    pub period: crate::Period,
    /// Tag filter, or `None` if unfiltered; only the ID is read.
    pub tag_filter: Option<crate::TagInfo>,
}

/// Arguments for the `remove_budget_revision` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct RemoveBudgetRevisionArgs {
    /// Budget ID.
    pub budget_id: String,
    /// Revision ID.
    pub revision_id: String,
}

/// Arguments for the `archive_budget` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct ArchiveBudgetArgs {
    /// Budget ID.
    pub budget_id: String,
}

/// Arguments for the `create_budget` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct CreateBudgetArgs {
    /// Account the budget covers.
    pub account_id: String,
    /// First revision's start.
    #[ts(as = "crate::typescript::IsoDate")]
    pub effective_from: jiff::civil::Date,
    /// Display name.
    pub name: Option<String>,
    /// Target expression.
    pub target: Option<String>,
    /// Target currency.
    pub target_currency: Option<String>,
    /// Spend or save intent.
    pub intent: Option<crate::BudgetIntent>,
    /// Budget period.
    pub period: crate::Period,
    /// Rollover policy.
    pub rollover: crate::RolloverPolicy,
    /// Tag filter, or `None` if unfiltered; only the ID is read.
    pub tag_filter: Option<crate::TagInfo>,
}

/// Arguments for the `list_budgets` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct ListBudgetsArgs {
    /// Date each budget's governing revision is read at.
    #[ts(as = "crate::typescript::IsoDate")]
    pub as_of: jiff::civil::Date,
}

/// Arguments for the `budget_status` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct BudgetStatusArgs {
    /// Date whose period each budget reports.
    #[ts(as = "crate::typescript::IsoDate")]
    pub as_of: jiff::civil::Date,
}

/// Arguments for the `amend_budget` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct AmendBudgetArgs {
    /// Budget ID.
    pub budget_id: String,
    /// Date whose governing revision is amended.
    #[ts(as = "crate::typescript::IsoDate")]
    pub as_of: jiff::civil::Date,
    /// The changes.
    pub patch: crate::BudgetPatch,
}
