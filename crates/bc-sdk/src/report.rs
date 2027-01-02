//! Types for the reporter interface: the document a report returns and the
//! parameters a run takes.
//!
//! These mirror the `report-types` WIT interface. Dates, amounts and the
//! decimal type are the importer-side ones.

mod document;
mod params;

pub use document::Align;
pub use document::Block;
pub use document::Cell;
pub use document::Chart;
pub use document::ChartKind;
pub use document::Column;
pub use document::Group;
pub use document::Item;
pub use document::Note;
pub use document::Point;
pub use document::Report;
pub use document::Row;
pub use document::Section;
pub use document::Series;
pub use document::Stat;
pub use document::Table;
pub use document::Tone;
pub use document::TransactionGroups;
pub use params::ChoiceOption;
pub use params::ParamKind;
pub use params::ParamSpec;
pub use params::ParamValue;
pub use params::Params;
#[expect(
    clippy::module_name_repetitions,
    reason = "named after the WIT record it mirrors"
)]
pub use params::ReportInfo;

/// Why a report produced nothing.
#[expect(
    clippy::module_name_repetitions,
    reason = "named after the WIT variant it mirrors"
)]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReportError {
    /// The saved config is incoherent.
    #[error("invalid configuration: {0}")]
    InvalidConfig(String),
    /// A parameter is absent or unusable.
    #[error("invalid parameter: {0}")]
    InvalidParam(String),
    /// A ledger read failed.
    #[error("ledger: {0}")]
    Ledger(String),
    /// Any other failure, described for a person.
    #[error("report failed: {0}")]
    Other(String),
}

impl From<serde_json::Error> for ReportError {
    /// A config is the only JSON a report parses.
    #[inline]
    fn from(e: serde_json::Error) -> Self {
        Self::InvalidConfig(e.to_string())
    }
}
