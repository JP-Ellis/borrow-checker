//! Read-only access to the ledger, and the trait a report plugin implements.

#[cfg(target_family = "wasm")]
use crate::__report_bindings::borrow_checker::sdk::ledger as host;
use crate::Amount;
use crate::Cost;
use crate::Date;
use crate::MetaEntry;
use crate::Quote;
use crate::Reconciliation;
use crate::report::Params;
use crate::report::Report;
use crate::report::ReportError;
use crate::report::ReportInfo;
#[cfg(target_family = "wasm")]
use crate::report::wire::ledger as wire;

/// One leg of a [`Transaction`].
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Posting {
    /// The posting id.
    #[builder(into)]
    pub id: String,
    /// Account path, e.g. `"Assets:Bank:Offset"`.
    #[builder(into)]
    pub account: String,
    /// The amount. An elided posting carries the derived one. It is `None`
    /// when more than one commodity remains, or when none does.
    pub amount: Option<Amount>,
    /// The posting is elided and `amount` is the derived one.
    #[builder(default)]
    pub derived: bool,
    /// The posting's own tag paths, segments joined by `:`.
    #[builder(default)]
    pub tags: Vec<String>,
    /// Typed key-value metadata, in display order.
    #[builder(default)]
    pub metadata: Vec<MetaEntry>,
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
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Transaction {
    /// The transaction id.
    #[builder(into)]
    pub id: String,
    /// The transaction's date.
    pub date: Date,
    /// The transaction's description.
    #[builder(into)]
    pub description: String,
    /// How far the transaction is confirmed.
    pub reconciliation: Reconciliation,
    /// The transaction's tag paths, segments joined by `:`.
    #[builder(default)]
    pub tags: Vec<String>,
    /// Typed key-value metadata, in display order.
    #[builder(default)]
    pub metadata: Vec<MetaEntry>,
    /// The id of the transaction this one reverses.
    #[builder(into)]
    pub reverses: Option<String>,
    /// The legs, in order.
    #[builder(default)]
    pub postings: Vec<Posting>,
    /// The ids of the postings the query's leg-level terms held on.
    #[builder(default)]
    pub matched_postings: Vec<String>,
}

/// The kind of an account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AccountType {
    /// Something owned.
    Asset,
    /// Something owed.
    Liability,
    /// Net worth, such as opening balances.
    Equity,
    /// Where money comes from.
    Income,
    /// Where money goes.
    Expense,
}

/// An account of the ledger.
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Account {
    /// The account id.
    #[builder(into)]
    pub id: String,
    /// Account path, e.g. `"Assets:Bank:Offset"`.
    #[builder(into)]
    pub path: String,
    /// The kind of the account.
    pub account_type: AccountType,
    /// The account's tag paths, segments joined by `:`.
    #[builder(default)]
    pub tags: Vec<String>,
    /// Commodity codes the account is declared to hold, the first being its
    /// default.
    #[builder(default)]
    pub commodities: Vec<String>,
    /// The day the account opened.
    pub opened_on: Option<Date>,
    /// The day the account closed.
    pub closed_on: Option<Date>,
    /// The account is archived.
    #[builder(default)]
    pub archived: bool,
}

/// An account's balance at the end of a day.
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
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
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Settings {
    /// The host's date.
    pub today: Date,
    /// The commodity code figures are shown in.
    #[builder(into)]
    pub display_commodity: String,
    /// The month the financial year starts, 1–12.
    pub financial_year_start_month: u8,
    /// The day of that month the financial year starts, 1–31.
    pub financial_year_start_day: u8,
    /// A first day of a fortnight, if configured.
    pub fortnightly_anchor: Option<Date>,
}

/// Why a ledger read failed.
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

impl From<LedgerError> for ReportError {
    #[inline]
    fn from(e: LedgerError) -> Self {
        Self::Ledger(e.to_string())
    }
}

/// Read-only access to the ledger. Accounts and tags are named by path,
/// segments joined by `:`.
pub trait Ledger {
    /// The transactions matching `query`, oldest first.
    ///
    /// # Arguments
    ///
    /// * `query` - A query in the transaction query language, of at most
    ///   64 KiB.
    ///
    /// # Errors
    ///
    /// Returns [`LedgerError::InvalidQuery`] when `query` does not parse, and
    /// [`LedgerError::Other`] when it is too long or the read fails.
    fn transactions(&self, query: &str) -> Result<Vec<Transaction>, LedgerError>;

    /// Every account, archived and closed included.
    ///
    /// # Errors
    ///
    /// Returns [`LedgerError::Other`] when the read fails.
    fn accounts(&self) -> Result<Vec<Account>, LedgerError>;

    /// The balance of an account at the end of each date, in the order of
    /// `dates`.
    ///
    /// Each date has one amount, zero included, per commodity the account or
    /// any descendant included lists, then one, by code, per other commodity
    /// with a posting there on or before the latest date.
    ///
    /// # Arguments
    ///
    /// * `account` - The account path, of at most 4 KiB.
    /// * `dates` - The days to report, at most 4,096.
    /// * `subtree` - Adds every descendant of the account.
    ///
    /// # Errors
    ///
    /// Returns [`LedgerError::UnknownAccount`] when no account has the path,
    /// and [`LedgerError::Other`] when `account` or `dates` is too long or the
    /// read fails.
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
    fn settings(&self) -> Settings;
}

/// The trait that every report plugin must implement.
///
/// Apply `#[bc_sdk::reporter]` to the `impl` block to generate the WASM export
/// glue, which makes the reporter with [`Default`] for each call.
pub trait Reporter: Default {
    /// A short, stable identifier for this reporter, unique across plugins.
    fn name(&self) -> &str;

    /// Checks a saved config for coherence, without reading the ledger.
    ///
    /// # Arguments
    ///
    /// * `config` - Opaque JSON from the saved report definition.
    ///
    /// # Errors
    ///
    /// Returns [`ReportError::InvalidConfig`] when the config is incoherent.
    fn validate(&self, config: &str) -> Result<(), ReportError>;

    /// Says what the report is and the parameters a run takes.
    ///
    /// # Arguments
    ///
    /// * `ledger` - The ledger, so that a choice can list what it holds.
    /// * `config` - Opaque JSON from the saved report definition.
    ///
    /// # Errors
    ///
    /// Returns [`ReportError`] when the config is unusable or a ledger read
    /// fails.
    fn describe(&self, ledger: &dyn Ledger, config: &str) -> Result<ReportInfo, ReportError>;

    /// Builds the report.
    ///
    /// # Arguments
    ///
    /// * `ledger` - The ledger to report on.
    /// * `config` - Opaque JSON from the saved report definition.
    /// * `params` - The values of this run.
    ///
    /// # Errors
    ///
    /// Returns [`ReportError`] when the config or a parameter is unusable, or
    /// a ledger read fails.
    fn run(
        &self,
        ledger: &dyn Ledger,
        config: &str,
        params: &Params,
    ) -> Result<Report, ReportError>;
}

// MARK: Host ledger

/// The ledger behind the host's `ledger` import.
#[cfg(target_family = "wasm")]
pub(super) struct HostLedger;

#[cfg(target_family = "wasm")]
impl Ledger for HostLedger {
    fn transactions(&self, query: &str) -> Result<Vec<Transaction>, LedgerError> {
        host::transactions(query)
            .map_err(wire::error)?
            .into_iter()
            .map(wire::transaction)
            .collect()
    }

    fn accounts(&self) -> Result<Vec<Account>, LedgerError> {
        let accounts = host::accounts().map_err(wire::error)?;
        Ok(accounts.into_iter().map(wire::account).collect())
    }

    fn balances(
        &self,
        account: &str,
        dates: &[Date],
        subtree: bool,
    ) -> Result<Vec<DatedBalance>, LedgerError> {
        let days: Vec<_> = dates.iter().copied().map(Into::into).collect();
        host::balances(account, &days, subtree)
            .map_err(wire::error)?
            .into_iter()
            .map(wire::dated_balance)
            .collect()
    }

    fn tags(&self) -> Result<Vec<String>, LedgerError> {
        host::tags().map_err(wire::error)
    }

    fn settings(&self) -> Settings {
        wire::settings(host::settings())
    }
}

/// What a ledger read answers in a native build.
#[cfg(not(target_family = "wasm"))]
const NO_HOST: &str = "no host ledger off wasm";

/// Takes the host's place in a native build, where wit-bindgen lowers every
/// import to `unreachable!()`.
#[cfg(not(target_family = "wasm"))]
pub(super) struct NoLedger;

#[cfg(not(target_family = "wasm"))]
impl Ledger for NoLedger {
    fn transactions(&self, _query: &str) -> Result<Vec<Transaction>, LedgerError> {
        Err(LedgerError::Other(NO_HOST.to_owned()))
    }

    fn accounts(&self) -> Result<Vec<Account>, LedgerError> {
        Err(LedgerError::Other(NO_HOST.to_owned()))
    }

    fn balances(
        &self,
        _account: &str,
        _dates: &[Date],
        _subtree: bool,
    ) -> Result<Vec<DatedBalance>, LedgerError> {
        Err(LedgerError::Other(NO_HOST.to_owned()))
    }

    fn tags(&self) -> Result<Vec<String>, LedgerError> {
        Err(LedgerError::Other(NO_HOST.to_owned()))
    }

    /// Panics, because settings have no error to answer with.
    #[expect(clippy::panic, reason = "`settings` cannot return an error")]
    fn settings(&self) -> Settings {
        panic!("{NO_HOST}: a native test passes a `MemoryLedger` to its reporter")
    }
}
