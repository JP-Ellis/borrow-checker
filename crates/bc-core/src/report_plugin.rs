//! The report plugin contract: the trait a reporter implements, the read-only
//! ledger it reads, the checks on a run's parameters and the checks on the
//! document it returns.
//!
//! The types mirror those of the plugin SDK's `report` module, built on the
//! `bc-models` types. Accounts and tags are named by path, segments joined by
//! `:`.

#[cfg(feature = "api")]
pub(crate) mod api;
mod definition;
mod document;
mod params;
mod reader;

use std::sync::Arc;

use bc_models::AccountId;
use bc_models::AccountType;
use bc_models::Amount;
use bc_models::CommodityCode;
use bc_models::Cost;
use bc_models::PostingId;
use bc_models::Quote;
use bc_models::Reconciliation;
use bc_models::TransactionId;
pub use definition::ReportDefinition;
pub use definition::Service as DefinitionService;
pub use document::Align;
pub use document::Block;
pub use document::Cell;
pub use document::Chart;
pub use document::ChartKind;
pub use document::Column;
pub use document::Document;
pub use document::Group;
pub use document::Item;
pub use document::Note;
pub use document::Point;
pub use document::Row;
pub use document::Section;
pub use document::Series;
pub use document::Stat;
pub use document::Table;
pub use document::Tone;
pub use document::TransactionGroups;
pub use document::excerpt;
pub use document::transaction_ids;
pub use document::validate_document;
use jiff::civil::Date;
pub use params::ChoiceOption;
pub use params::Info;
pub use params::ParamKind;
pub use params::ParamSpec;
pub use params::ParamValue;
pub use params::check_params;
pub use reader::LedgerReader;

use crate::RawMetaEntry;

/// Opaque JSON configuration of a saved report definition.
///
/// Re-exported from the crate root as [`crate::ReportConfig`].
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct Config(serde_json::Value);

impl Config {
    /// Wraps a JSON value.
    #[inline]
    #[must_use = "constructs a report config wrapping the JSON value"]
    pub fn from_value(value: serde_json::Value) -> Self {
        Self(value)
    }

    /// The wrapped JSON value.
    #[inline]
    #[must_use = "returns the raw JSON behind this config and changes nothing"]
    pub fn as_value(&self) -> &serde_json::Value {
        &self.0
    }

    /// The config as JSON text, which is the form a plugin receives.
    #[inline]
    #[must_use = "renders the config and changes nothing"]
    pub fn to_json_string(&self) -> String {
        self.0.to_string()
    }
}

impl Default for Config {
    /// An empty JSON object (`{}`).
    #[inline]
    fn default() -> Self {
        Self(serde_json::Value::Object(serde_json::Map::new()))
    }
}

/// Why a report produced nothing.
///
/// Re-exported from the crate root as [`crate::ReporterError`].
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[expect(
    clippy::error_impl_error,
    reason = "re-exported as ReporterError; the name is unambiguous at the crate root"
)]
pub enum Error {
    /// The saved config is incoherent.
    #[error("invalid report configuration: {0}")]
    InvalidConfig(String),
    /// A parameter is absent or unusable.
    #[error("invalid parameter: {0}")]
    InvalidParam(String),
    /// A ledger read failed.
    #[error("ledger: {0}")]
    Ledger(String),
    /// The plugin failed or returned something unusable. The message names
    /// the plugin.
    #[error("{0}")]
    Plugin(String),
    /// A call exceeded its time or memory limit. The message names the plugin.
    #[error("{0}")]
    Limit(String),
}

/// Why a ledger read failed.
///
/// Re-exported from the crate root as [`crate::ReportLedgerError`].
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LedgerError {
    /// The query does not parse. Holds the problem's message.
    #[error("invalid query: {0}")]
    InvalidQuery(String),
    /// No account has this path.
    #[error("unknown account: {0}")]
    UnknownAccount(String),
    /// Any other failure, described for a person.
    #[error("{0}")]
    Other(String),
}

/// One leg of a [`LedgerTransaction`].
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq)]
pub struct LedgerPosting {
    /// The posting id.
    pub id: PostingId,
    /// Account path.
    #[builder(into)]
    pub account: String,
    /// The amount. An elided posting carries the derived one, and `None` when
    /// no amount can be derived.
    pub amount: Option<Amount>,
    /// The posting is elided and `amount` is the derived one.
    #[builder(default)]
    pub derived: bool,
    /// The posting's own tag paths.
    #[builder(default)]
    pub tags: Vec<String>,
    /// Typed key-value metadata, in display order.
    #[builder(default)]
    pub metadata: Vec<RawMetaEntry>,
    /// Price annotation, per unit or total.
    pub price: Option<Quote>,
    /// Cost basis, per unit or total.
    pub cost: Option<Cost>,
    /// First day over which the posting's amount accrues.
    pub spread_from: Option<Date>,
    /// Last day over which the posting's amount accrues, inclusive.
    pub spread_until: Option<Date>,
}

/// A transaction a query matched.
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq)]
pub struct LedgerTransaction {
    /// The transaction id.
    pub id: TransactionId,
    /// The transaction's date.
    pub date: Date,
    /// The transaction's description.
    #[builder(into)]
    pub description: String,
    /// How far the transaction is confirmed.
    pub reconciliation: Reconciliation,
    /// The transaction's tag paths.
    #[builder(default)]
    pub tags: Vec<String>,
    /// Typed key-value metadata, in display order.
    #[builder(default)]
    pub metadata: Vec<RawMetaEntry>,
    /// The id of the transaction this one reverses.
    pub reverses: Option<TransactionId>,
    /// The legs, in order.
    #[builder(default)]
    pub postings: Vec<LedgerPosting>,
    /// The ids of the postings the query's leg-level terms held on.
    #[builder(default)]
    pub matched_postings: Vec<PostingId>,
}

/// An account of the ledger.
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
pub struct LedgerAccount {
    /// The account id.
    pub id: AccountId,
    /// Account path.
    #[builder(into)]
    pub path: String,
    /// The kind of the account.
    pub account_type: AccountType,
    /// The account's tag paths.
    #[builder(default)]
    pub tags: Vec<String>,
    /// Commodities the account is declared to hold, the first being its
    /// default.
    #[builder(default)]
    pub commodities: Vec<CommodityCode>,
    /// The day the account opened.
    pub opened_on: Option<Date>,
    /// The day the account closed.
    pub closed_on: Option<Date>,
    /// The account is archived.
    #[builder(default)]
    pub archived: bool,
}

/// An account's balance at the end of a day.
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
pub struct DatedBalance {
    /// The day.
    pub date: Date,
    /// The same commodities on every date of a reply: those the
    /// account, or any descendant included, lists, then by code any other with a
    /// posting on or before the latest date. Zeros are included.
    #[builder(default)]
    pub amounts: Vec<Amount>,
}

/// The ledger's settings a report needs.
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
pub struct LedgerSettings {
    /// The host's date.
    pub today: Date,
    /// The commodity figures are shown in.
    pub display_commodity: CommodityCode,
    /// The month the financial year starts, 1–12.
    pub financial_year_start_month: u8,
    /// The day of that month the financial year starts, 1–31.
    pub financial_year_start_day: u8,
    /// A first day of a fortnight, if configured.
    pub fortnightly_anchor: Option<Date>,
}

/// The read-only access to the ledger that a reporter is given.
pub trait ReportLedger: Send + Sync + 'static {
    /// The transactions matching `query`, oldest first.
    ///
    /// # Errors
    ///
    /// Returns [`LedgerError::InvalidQuery`] when `query` does not parse, and
    /// [`LedgerError::Other`] when the read fails.
    fn transactions(&self, query: &str) -> Result<Vec<LedgerTransaction>, LedgerError>;

    /// Every account, archived and closed included.
    ///
    /// # Errors
    ///
    /// Returns [`LedgerError::Other`] when the read fails.
    fn accounts(&self) -> Result<Vec<LedgerAccount>, LedgerError>;

    /// The balance of an account at the end of each date, in the order of
    /// `dates`. `subtree` adds every descendant.
    ///
    /// Each date has one amount, zero included, per commodity the account or
    /// any descendant included lists, then one, by code, per other commodity
    /// with a posting there on or before the latest date.
    ///
    /// # Errors
    ///
    /// Returns [`LedgerError::UnknownAccount`] when no account has the path,
    /// and [`LedgerError::Other`] when the read fails.
    fn balances(
        &self,
        account: &str,
        dates: &[Date],
        subtree: bool,
    ) -> Result<Vec<DatedBalance>, LedgerError>;

    /// Every tag path.
    ///
    /// # Errors
    ///
    /// Returns [`LedgerError::Other`] when the read fails.
    fn tags(&self) -> Result<Vec<String>, LedgerError>;

    /// The ledger's settings a report needs.
    fn settings(&self) -> LedgerSettings;
}

/// A report, implemented by each report plugin.
///
/// The methods parallel those of `bc_sdk::report::Reporter`, and
/// `bc-plugins` translates between the two.
pub trait Reporter: Send + Sync + 'static {
    /// A short, stable identifier for this reporter.
    fn name(&self) -> &str;

    /// Checks a saved config for coherence, without reading the ledger.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] describing why the configuration is incoherent.
    fn validate(&self, config: &Config) -> Result<(), Error>;

    /// Says what the report is and the parameters a run takes.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] when the config is unusable, a ledger read fails or
    /// the plugin fails.
    fn describe(&self, ledger: Arc<dyn ReportLedger>, config: &Config) -> Result<Info, Error>;

    /// Builds the report.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] when the config or a parameter is unusable, a ledger
    /// read fails or the plugin fails.
    fn run(
        &self,
        ledger: Arc<dyn ReportLedger>,
        config: &Config,
        params: &[(String, ParamValue)],
    ) -> Result<Document, Error>;
}

/// The loaded reporters, looked up by name.
///
/// Re-exported from the crate root as [`crate::ReporterRegistry`].
#[non_exhaustive]
#[derive(Default)]
pub struct Registry {
    /// The reporters, in registration order.
    reporters: Vec<Arc<dyn Reporter>>,
}

impl core::fmt::Debug for Registry {
    #[inline]
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Registry")
            .field("names", &self.names().collect::<Vec<_>>())
            .finish()
    }
}

impl Registry {
    /// Creates an empty registry.
    #[inline]
    #[must_use = "constructs an empty registry with no reporters"]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a reporter, returning `&mut self` for chaining.
    #[inline]
    pub fn register(&mut self, reporter: Arc<dyn Reporter>) -> &mut Self {
        self.reporters.push(reporter);
        self
    }

    /// The first reporter registered under `name`.
    #[inline]
    #[must_use = "looks a reporter up and changes nothing"]
    pub fn get(&self, name: &str) -> Option<Arc<dyn Reporter>> {
        self.reporters
            .iter()
            .find(|reporter| reporter.name() == name)
            .map(Arc::clone)
    }

    /// The registered names, in registration order.
    #[inline]
    pub fn names(&self) -> impl Iterator<Item = &str> + '_ {
        self.reporters.iter().map(|reporter| reporter.name())
    }
}
