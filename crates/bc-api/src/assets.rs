//! Asset valuation and loan types.

use jiff::civil::Date;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde::Serialize;
use ts_rs::TS;

/// Who or what a recorded market value comes from, matching
/// `bc_models::ValuationSource` 1:1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ValuationSource {
    /// An estimate by the owner.
    ManualEstimate,
    /// A formal appraisal by a qualified professional.
    ProfessionalAppraisal,
    /// A government tax assessment.
    TaxAssessment,
    /// Market data, such as an exchange price or comparable sales.
    MarketData,
    /// A value agreed between parties.
    AgreedValue,
}

#[cfg(feature = "models")]
impl From<ValuationSource> for bc_models::ValuationSource {
    #[inline]
    fn from(value: ValuationSource) -> Self {
        match value {
            ValuationSource::ManualEstimate => Self::ManualEstimate,
            ValuationSource::ProfessionalAppraisal => Self::ProfessionalAppraisal,
            ValuationSource::TaxAssessment => Self::TaxAssessment,
            ValuationSource::MarketData => Self::MarketData,
            ValuationSource::AgreedValue => Self::AgreedValue,
        }
    }
}

/// How often a loan's interest compounds, matching
/// `bc_models::CompoundingFrequency` 1:1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum CompoundingFrequency {
    /// Interest accrues daily, as on an Australian mortgage.
    Daily,
    /// Interest accrues once per repayment period.
    Monthly,
}

#[cfg(feature = "models")]
impl From<CompoundingFrequency> for bc_models::CompoundingFrequency {
    #[inline]
    fn from(value: CompoundingFrequency) -> Self {
        match value {
            CompoundingFrequency::Daily => Self::Daily,
            CompoundingFrequency::Monthly => Self::Monthly,
        }
    }
}

/// A loan's repayments, in the loan's commodity.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[builder(on(String, into))]
#[non_exhaustive]
pub struct AmortizationSchedule {
    /// Commodity code of every figure in `rows`.
    pub commodity: String,
    /// The repayments, in order.
    pub rows: Vec<AmortizationPayment>,
}

/// One scheduled loan repayment.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct AmortizationPayment {
    /// Sequential payment number, starting at 1.
    pub payment_number: u32,
    /// Due date.
    #[ts(as = "crate::typescript::IsoDate")]
    pub date: Date,
    /// Principal and interest together.
    #[ts(as = "crate::typescript::DecimalString")]
    pub total_payment: Decimal,
    /// Principal portion.
    #[ts(as = "crate::typescript::DecimalString")]
    pub principal: Decimal,
    /// Interest portion.
    #[ts(as = "crate::typescript::DecimalString")]
    pub interest: Decimal,
    /// Principal left after this payment.
    #[ts(as = "crate::typescript::DecimalString")]
    pub remaining_balance: Decimal,
}

#[cfg(feature = "models")]
impl From<&bc_models::AmortizationRow> for AmortizationPayment {
    #[inline]
    fn from(row: &bc_models::AmortizationRow) -> Self {
        Self {
            payment_number: row.payment_number,
            date: row.date,
            total_payment: row.total_payment,
            principal: row.principal,
            interest: row.interest,
            remaining_balance: row.remaining_balance,
        }
    }
}
