//! Arguments of the asset commands.
//!
//! Every account is named by its ID or its colon path, such as `Assets:Car`.

/// Arguments for the `record_valuation` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct RecordValuationArgs {
    /// The account to value.
    pub account: String,
    /// The account taking the opposite posting of the valuation gap.
    pub counterpart: String,
    /// The market value; must be positive.
    pub value: crate::Amount,
    /// Who or what the value comes from.
    pub source: crate::ValuationSource,
    /// Business date of the valuation.
    #[ts(as = "crate::typescript::IsoDate")]
    pub date: jiff::civil::Date,
}

/// Arguments for the `record_depreciation` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct RecordDepreciationArgs {
    /// The account to depreciate.
    pub account: String,
    /// The expense account to debit.
    pub expense_account: String,
    /// Commodity code of the depreciation.
    pub commodity: String,
    /// Last day of the depreciation period.
    #[ts(as = "crate::typescript::IsoDate")]
    pub as_of: jiff::civil::Date,
}

/// Arguments for the `set_loan_terms` command.
#[derive(bon::Builder, Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[builder(on(String, into))]
pub struct SetLoanTermsArgs {
    /// The account holding the loan.
    pub account: String,
    /// Original principal; its commodity is the loan's.
    pub principal: crate::Amount,
    /// Annual interest rate as a fraction, such as `0.065` for 6.5 %.
    #[ts(as = "crate::typescript::DecimalString")]
    pub annual_rate: rust_decimal::Decimal,
    /// Date the loan started.
    #[ts(as = "crate::typescript::IsoDate")]
    pub start_date: jiff::civil::Date,
    /// Total term in months.
    pub term_months: u32,
    /// How often repayments fall due.
    pub repayment_frequency: crate::Period,
    /// How interest compounds.
    pub compounding_frequency: crate::CompoundingFrequency,
    /// Accounts whose balances reduce the principal that accrues interest.
    pub offset_accounts: Vec<String>,
}

/// Arguments for the `amortization_schedule` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct AmortizationScheduleArgs {
    /// The account whose loan to schedule.
    pub account: String,
}

/// Arguments for the `book_value` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct BookValueArgs {
    /// The account to report on.
    pub account: String,
    /// Commodity code of the depreciation to subtract.
    pub commodity: String,
}
