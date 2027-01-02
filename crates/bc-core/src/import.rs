//! Shared import types for the BorrowChecker import pipeline.
//!
//! These types form the contract between `bc-core` and the format-specific parser
//! crates (`bc-format-csv`, `bc-format-ledger`, `bc-format-beancount`,
//! `bc-format-ofx`).  Each format crate produces [`RawTransaction`] values and
//! implements the [`Importer`] trait; the core engine drives the import via
//! [`Config`].

pub(crate) mod account_path;
pub(crate) mod batch;
pub(crate) mod commodity;
pub(crate) mod declare;
pub(crate) mod discard;
pub(crate) mod engine;
pub(crate) mod fill;
pub(crate) mod profile;
pub(crate) mod registry;

use bc_models::Amount;
use bc_models::Cost;
use bc_models::MetaKey;
use bc_models::MetaValue;
use bc_models::Quote;
use bc_models::Reconciliation;
use jiff::civil::Date;

/// A metadata value an importer stated, prior to account resolution.
///
/// Six of the seven metadata types are self-contained, so an importer states
/// them in full. The seventh names an account, and only by path: a plugin has
/// no account tree, and neither does the translation boundary that reads it.
/// The path travels as far as `crate::import_exec`, which holds the same
/// [`crate::AccountResolver`] that binds `RawPosting::account`.
///
/// Re-exported from the crate root as [`crate::RawMetaValue`].
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub enum RawMetaValue {
    /// A value the importer stated in full.
    Resolved(MetaValue),
    /// An account named by path, e.g. `"Assets:Bank:Checking"`. A path naming
    /// no account is kept as text, so the entry survives to be repaired.
    AccountPath(String),
}

/// One metadata key-value pair an importer stated.
///
/// The key is already validated: a syntactically invalid key is dropped at the
/// translation boundary, so nothing downstream has to consider one.
///
/// Re-exported from the crate root as [`crate::RawMetaEntry`].
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq)]
pub struct RawMetaEntry {
    /// The key this value is filed under, normalised to lowercase.
    pub key: MetaKey,
    /// The value.
    pub value: RawMetaValue,
}

impl RawMetaEntry {
    /// Pairs a key with a value the importer stated in full.
    ///
    /// # Arguments
    ///
    /// * `key` - The key to file the value under.
    /// * `value` - The value.
    #[inline]
    #[must_use = "constructs a resolved metadata entry without attaching it"]
    pub fn resolved(key: MetaKey, value: MetaValue) -> Self {
        Self {
            key,
            value: RawMetaValue::Resolved(value),
        }
    }

    /// Pairs a key with an account named by path.
    ///
    /// # Arguments
    ///
    /// * `key` - The key to file the account under.
    /// * `path` - The account path, e.g. `"Assets:Bank:Checking"`.
    #[inline]
    #[must_use = "constructs an account-path metadata entry without attaching it"]
    pub fn account_path(key: MetaKey, path: impl Into<String>) -> Self {
        Self {
            key,
            value: RawMetaValue::AccountPath(path.into()),
        }
    }
}

/// BorrowChecker-only fields of a raw transaction, for an importer that
/// round-trips them through its format.
///
/// Import applies `reconciliation` and ignores `handle` and `delete`.
///
/// Re-exported from the crate root as [`crate::NativeTransaction`].
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
pub struct NativeTransaction {
    /// Opaque identifier that round-trip apply resolves, through the export's
    /// sidecar, to a stored transaction. Import ignores it.
    #[builder(into)]
    pub handle: Option<String>,
    /// The reconciliation state to store; `None` leaves it unreconciled.
    pub reconciliation: Option<Reconciliation>,
    /// Round-trip apply removes the stored transaction that `handle` names.
    /// Import ignores the flag.
    #[builder(default)]
    pub delete: bool,
}

/// BorrowChecker-only fields of a raw posting, for an importer that
/// round-trips them through its format.
///
/// Import applies the spread and ignores `handle`.
///
/// Re-exported from the crate root as [`crate::NativePosting`].
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
pub struct NativePosting {
    /// Opaque identifier that round-trip apply resolves, through the export's
    /// sidecar, to a stored posting. Import ignores it.
    #[builder(into)]
    pub handle: Option<String>,
    /// First day over which the posting's amount accrues.
    pub spread_from: Option<Date>,
    /// Last day over which the posting's amount accrues, inclusive.
    pub spread_until: Option<Date>,
}

/// A single posting leg of a raw transaction, prior to account-id resolution.
///
/// Format-specific parser crates construct these directly from raw input.
/// The core engine then resolves the account path to an [`bc_models::AccountId`]
/// and persists the result.
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq)]
pub struct RawPosting {
    /// Account path this leg credits/debits, e.g. `"Assets:Bank:Checking"`.
    #[builder(into)]
    pub account: String,
    /// Leg amount. `None` means elided — the residual that balances the transaction.
    pub amount: Option<Amount>,
    /// Per-account running balance after this leg, if the source reports it.
    pub balance: Option<Amount>,
    /// Price annotation as the source stated it (`@` per unit, `@@` total).
    pub price: Option<Quote>,
    /// Cost basis as the source stated it (`{}` per unit, `{{}}` total).
    pub cost: Option<Cost>,
    /// Tag names applied to this leg.
    #[builder(default)]
    pub tags: Vec<String>,
    /// Typed key-value metadata for this leg, in display order.
    #[builder(default)]
    pub metadata: Vec<RawMetaEntry>,
    /// BorrowChecker-only fields, if the importer carries them.
    pub native: Option<NativePosting>,
}

/// Where a [`RawTransaction`] came from, for diagnostics.
///
/// A source is not always a file — a plugin may call an API or read a database —
/// so `display` carries free-form human-facing text and `uri` carries an
/// optional addressable form. Import diagnostics print `display` verbatim.
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
pub struct SourceLocation {
    /// Human-readable location, e.g. `"statements/june.csv row 14"`.
    #[builder(into)]
    pub display: String,
    /// Optional machine-addressable form, e.g. `"file:///june.csv#row=14"`.
    #[builder(into)]
    pub uri: Option<String>,
}

/// A parsed transaction prior to account binding.
///
/// Format-specific parser crates construct these directly from raw input.
/// The core engine then resolves accounts and persists the results.
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq)]
pub struct RawTransaction {
    /// The transaction date.
    pub date: Date,
    /// A free-text description or memo for the transaction.
    #[builder(into)]
    pub description: String,
    /// An institution-provided reference or check number, if available.
    #[builder(into)]
    pub reference: Option<String>,
    /// Transaction-level tag names (e.g. Beancount `#alice`).
    #[builder(default)]
    pub tags: Vec<String>,
    /// Typed key-value metadata for this transaction, in display order.
    ///
    /// Everything an importer knows beyond the structural fields arrives here:
    /// a payee under `payee`, a memo under `note`, a settlement date under a
    /// key of its own.
    #[builder(default)]
    pub metadata: Vec<RawMetaEntry>,
    /// Where this transaction came from, if the importer reported it.
    pub source_location: Option<SourceLocation>,
    /// One or more posting legs. Single-account importers emit exactly one.
    ///
    /// Required: the WIT→core boundary rejects a transaction with no legs, and
    /// every constructed [`RawTransaction`] must carry at least one posting.
    pub postings: Vec<RawPosting>,
    /// BorrowChecker-only fields, if the importer carries them.
    pub native: Option<NativeTransaction>,
}

/// An account coming into existence, as an importer declared it.
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq)]
pub struct AccountOpen {
    /// The business date the account opened.
    pub date: Date,
    /// Account path, e.g. `"Assets:Bank:Checking"`, still unresolved.
    #[builder(into)]
    pub account: String,
    /// Commodity codes the account may hold, first is the default. Empty
    /// states nothing about the account's commodities.
    #[builder(default)]
    pub commodities: Vec<String>,
    /// Where the declaration came from, if the importer reported it.
    pub source_location: Option<SourceLocation>,
}

/// An account ceasing to exist, as an importer declared it.
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq)]
pub struct AccountClose {
    /// The business date the account closed.
    pub date: Date,
    /// Account path, still unresolved.
    #[builder(into)]
    pub account: String,
    /// Where the declaration came from, if the importer reported it.
    pub source_location: Option<SourceLocation>,
}

/// One item an importer produced, in source order.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub enum Directive {
    /// A transaction.
    Transaction(RawTransaction),
    /// An account declaration: open.
    Open(AccountOpen),
    /// An account declaration: close.
    Close(AccountClose),
}

/// How one source fared in an import.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceStatus {
    /// Read and parsed.
    Parsed {
        /// Directives the source yielded.
        directives: usize,
    },
    /// Not read, or not parsed; the source yielded nothing.
    Failed {
        /// Why, as the importer put it.
        reason: String,
    },
}

/// One source an importer touched, and how it fared.
///
/// An importer that gives up on one source and carries on with the rest
/// reports the one it gave up on here, so its rows are known to be missing.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceOutcome {
    /// The source, e.g. `"statements/2025-06.csv"`.
    pub source: SourceLocation,
    /// Whether it parsed.
    pub status: SourceStatus,
}

impl SourceOutcome {
    /// Records how `source` fared.
    ///
    /// # Arguments
    ///
    /// * `source` - The source.
    /// * `status` - Whether it parsed.
    #[must_use = "constructs a `SourceOutcome` without recording it anywhere"]
    #[inline]
    pub fn new(source: SourceLocation, status: SourceStatus) -> Self {
        Self { source, status }
    }

    /// Records a source that parsed into `directives` directives.
    ///
    /// # Arguments
    ///
    /// * `display` - The source as a person reads it.
    /// * `directives` - How many directives it yielded.
    #[must_use = "returns a parsed-source outcome; nothing is stored by this call"]
    #[inline]
    pub fn parsed(display: impl Into<String>, directives: usize) -> Self {
        Self {
            source: SourceLocation::builder().display(display).build(),
            status: SourceStatus::Parsed { directives },
        }
    }

    /// Records a source that could not be read or parsed.
    ///
    /// # Arguments
    ///
    /// * `display` - The source as a person reads it.
    /// * `reason` - Why it failed.
    #[must_use = "returns a failed-source outcome; nothing is reported by this call"]
    #[inline]
    pub fn failed(display: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            source: SourceLocation::builder().display(display).build(),
            status: SourceStatus::Failed {
                reason: reason.into(),
            },
        }
    }

    /// Returns why the source failed, or `None` when it parsed.
    #[must_use = "returns why the source failed, or `None` if it parsed"]
    #[inline]
    pub fn failure(&self) -> Option<&str> {
        match &self.status {
            SourceStatus::Failed { reason } => Some(reason),
            SourceStatus::Parsed { .. } => None,
        }
    }
}

/// Which file names an importer reads from its directory.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceName {
    /// The one file of this name.
    Exact(String),
    /// Every file whose name matches this pattern, by the rules of
    /// `bc_sdk::glob`.
    Glob(String),
}

/// Where an import profile's statements live.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementLocation {
    /// The directory, relative to the documents root, as the importer stated
    /// it. Nothing has checked that it lies inside the root.
    pub directory: String,
    /// The file names the importer reads there.
    pub accepts: SourceName,
}

impl StatementLocation {
    /// Pairs a directory with the file names read from it.
    ///
    /// # Arguments
    ///
    /// * `directory` - The directory, relative to the documents root.
    /// * `accepts` - The file names the importer reads there.
    #[must_use = "constructs a location without checking the directory"]
    #[inline]
    pub fn new(directory: impl Into<String>, accepts: SourceName) -> Self {
        Self {
            directory: directory.into(),
            accepts,
        }
    }
}

/// What a successful [`Importer::import`] yields: the directives, and how each
/// source fared.
///
/// Re-exported from the crate root as [`crate::ImportOutput`].
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Output {
    /// Every directive, in source order.
    pub directives: Vec<Directive>,
    /// Every source the importer touched, in read order. Empty for an importer
    /// that reports none.
    pub sources: Vec<SourceOutcome>,
}

impl Output {
    /// Builds an output from directives and source outcomes.
    ///
    /// # Arguments
    ///
    /// * `directives` - Every directive, in source order.
    /// * `sources` - Every source's outcome, in read order.
    #[must_use = "constructs an importer output from directives and sources"]
    #[inline]
    pub fn new(directives: Vec<Directive>, sources: Vec<SourceOutcome>) -> Self {
        Self {
            directives,
            sources,
        }
    }
}

impl From<Vec<Directive>> for Output {
    /// Wraps directives from an importer that reports no sources.
    #[inline]
    fn from(directives: Vec<Directive>) -> Self {
        Self::new(directives, Vec::new())
    }
}

/// An account declaration, split out of a directive list.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub enum Declaration {
    /// An account opening.
    Open(AccountOpen),
    /// An account closing.
    Close(AccountClose),
}

/// Splits directives into declarations and transactions, keeping source order
/// within each.
#[must_use = "returns the directives split into declarations and transactions"]
#[inline]
pub fn split(directives: Vec<Directive>) -> (Vec<Declaration>, Vec<RawTransaction>) {
    let mut declarations = Vec::new();
    let mut transactions = Vec::new();
    for directive in directives {
        match directive {
            Directive::Transaction(t) => transactions.push(t),
            Directive::Open(o) => declarations.push(Declaration::Open(o)),
            Directive::Close(c) => declarations.push(Declaration::Close(c)),
        }
    }
    (declarations, transactions)
}

/// Opaque JSON configuration blob passed to an [`Importer`].
///
/// Format crates define their own typed configuration structs and use
/// [`Config::from_typed`] / [`Config::into_typed`] to convert.
/// The core engine stores and retrieves the raw [`serde_json::Value`] without
/// needing to know the format-specific schema.
///
/// Re-exported from the crate root as [`crate::ImportConfig`].
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct Config(serde_json::Value);

impl Config {
    /// Serialises a typed configuration value into a [`Config`].
    ///
    /// # Arguments
    ///
    /// * `value` - Any value that implements [`serde::Serialize`].
    ///
    /// # Returns
    ///
    /// A [`Config`] wrapping the serialised JSON representation.
    ///
    /// # Errors
    ///
    /// Returns [`serde_json::Error`] if serialisation fails.
    ///
    /// # Example
    ///
    /// ```rust
    /// use bc_core::ImportConfig as Config;
    /// use serde::Serialize;
    ///
    /// #[derive(Serialize)]
    /// struct MyCfg { delimiter: char }
    ///
    /// let cfg = Config::from_typed(&MyCfg { delimiter: ',' }).expect("serialisation is infallible for this type");
    /// ```
    #[inline]
    pub fn from_typed<T>(value: &T) -> Result<Self, serde_json::Error>
    where
        T: serde::Serialize,
    {
        let v = serde_json::to_value(value)?;
        Ok(Self(v))
    }

    /// Deserialises this config into a typed value.
    ///
    /// # Returns
    ///
    /// The deserialised value of type `T`.
    ///
    /// # Errors
    ///
    /// Returns [`serde_json::Error`] if the stored JSON does not match `T`'s schema.
    ///
    /// # Example
    ///
    /// ```rust
    /// use bc_core::ImportConfig as Config;
    /// use serde::{Deserialize, Serialize};
    ///
    /// #[derive(Debug, PartialEq, Serialize, Deserialize)]
    /// struct MyCfg { delimiter: char }
    ///
    /// let original = MyCfg { delimiter: ',' };
    /// let cfg = Config::from_typed(&original).expect("serialisation is infallible for this type");
    /// let back: MyCfg = cfg.into_typed().expect("deserialisation should succeed");
    /// assert_eq!(back, original);
    /// ```
    #[inline]
    pub fn into_typed<T>(self) -> Result<T, serde_json::Error>
    where
        T: serde::de::DeserializeOwned,
    {
        serde_json::from_value(self.0)
    }

    /// Constructs a [`Config`] directly from a [`serde_json::Value`].
    ///
    /// # Arguments
    ///
    /// * `value` - The JSON value to wrap.
    ///
    /// # Returns
    ///
    /// A [`Config`] wrapping the given value.
    #[must_use = "constructs an importer `Config` wrapping the JSON value"]
    #[inline]
    pub fn from_value(value: serde_json::Value) -> Self {
        Self(value)
    }

    /// Deserialises this config into a typed value without consuming it.
    ///
    /// Unlike [`into_typed`](Self::into_typed), this method borrows `self` and
    /// clones the inner [`serde_json::Value`] to perform the conversion.
    /// Prefer this over `config.clone().into_typed()` at call sites that need
    /// to retain the original config.
    ///
    /// # Returns
    ///
    /// The deserialised value of type `T`.
    ///
    /// # Errors
    ///
    /// Returns [`serde_json::Error`] if the stored JSON does not match `T`'s schema.
    ///
    /// # Example
    ///
    /// ```rust
    /// use bc_core::ImportConfig as Config;
    /// use serde::{Deserialize, Serialize};
    ///
    /// #[derive(Debug, PartialEq, Serialize, Deserialize)]
    /// struct MyCfg { delimiter: char }
    ///
    /// let original = MyCfg { delimiter: ',' };
    /// let cfg = Config::from_typed(&original).expect("serialisation should succeed");
    /// let back: MyCfg = cfg.as_typed().expect("deserialisation should succeed");
    /// assert_eq!(back, original);
    /// ```
    #[inline]
    pub fn as_typed<T>(&self) -> Result<T, serde_json::Error>
    where
        T: serde::de::DeserializeOwned,
    {
        serde_json::from_value(self.0.clone())
    }

    /// Returns a reference to the underlying [`serde_json::Value`].
    ///
    /// # Returns
    ///
    /// A reference to the raw JSON value.
    #[must_use = "returns the raw JSON behind this config and changes nothing"]
    #[inline]
    pub fn as_value(&self) -> &serde_json::Value {
        &self.0
    }
}

impl Default for Config {
    /// Returns a [`Config`] wrapping an empty JSON object (`{}`).
    #[inline]
    fn default() -> Self {
        Self(serde_json::Value::Object(serde_json::Map::new()))
    }
}

/// Errors produced during an import operation.
///
/// Re-exported from the crate root as [`crate::ImportError`].
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
#[expect(
    clippy::error_impl_error,
    reason = "re-exported as ImportError; the name is unambiguous at the crate root"
)]
pub enum Error {
    /// The supplied configuration could not be deserialised.
    #[error("invalid import configuration: {0}")]
    InvalidConfig(#[from] serde_json::Error),
    /// A parse error with a human-readable message.
    #[error("parse error: {0}")]
    Parse(String),
    /// A required field was absent in the input.
    #[error("missing required field: {0}")]
    MissingField(String),
    /// A field contained an unexpected or out-of-range value.
    #[error("bad value for field '{field}': {detail}")]
    BadValue {
        /// The name of the field that contained the bad value.
        field: String,
        /// A human-readable explanation of why the value was rejected.
        detail: String,
    },
}

/// An object-safe trait implemented by every format-specific importer.
///
/// Implementors are expected to be `Send + Sync + 'static` so they can be
/// stored in `Arc<dyn Importer>` and used across async tasks.
///
/// ## Compatibility invariant
///
/// This trait is intentionally parallel to `bc_sdk::Importer` in method
/// shape. If you change either trait's method signatures (names, parameter
/// types, return types), you must update the other and update the translation
/// layer in `bc_plugins::translate`. The two traits use different types
/// (`bc_core` domain types vs. `bc_sdk` WIT wire types) and cannot share a
/// definition; `bc_plugins::translate` is the authoritative bridge.
///
/// # Example
///
/// ```rust,ignore
/// struct CsvImporter;
///
/// impl bc_core::Importer for CsvImporter {
///     fn name(&self) -> &str { "csv" }
///
///     fn import(
///         &self,
///         config: &bc_core::ImportConfig,
///     ) -> Result<bc_core::ImportOutput, bc_core::ImportError> {
///         todo!()
///     }
///
///     fn validate(&self, config: &bc_core::ImportConfig) -> Result<(), bc_core::ImportError> {
///         Ok(())
///     }
///
///     fn source_location(
///         &self,
///         config: &bc_core::ImportConfig,
///     ) -> Result<bc_core::StatementLocation, bc_core::ImportError> {
///         todo!()
///     }
/// }
/// ```
pub trait Importer: Send + Sync + 'static {
    /// A short, stable identifier for this importer (e.g. `"csv"`, `"ofx"`).
    fn name(&self) -> &str;

    /// Reads and parses this importer's configured sources.
    ///
    /// The importer resolves its own file paths from `config` and reads them
    /// from the host-preopened documents root.
    ///
    /// # Arguments
    ///
    /// * `config` - Format-specific configuration.
    ///
    /// # Returns
    ///
    /// Directives in source order, and each source's outcome. A source the
    /// importer gave up on appears there as [`SourceStatus::Failed`] and
    /// contributes no directives.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] on configuration, I/O, parse, or field errors that
    /// fail the import as a whole.
    ///
    /// Implementations run [`Importer::validate`] before parsing, so a config
    /// error surfaces here too rather than only through a separate call.
    fn import(&self, config: &Config) -> Result<Output, Error>;

    /// Checks a configuration for coherence without reading any files.
    ///
    /// Importers whose configuration admits combinations that are syntactically
    /// valid but meaningless should reject them here. This runs before every
    /// [`Importer::import`], and on its own whenever the CLI saves a profile,
    /// so a broken config warns before any import runs.
    ///
    /// An importer with nothing to check yet should still implement this
    /// explicitly, returning `Ok(())`. There is deliberately no default body:
    /// a delegate wrapper that forgets to forward this method must fail to
    /// compile rather than silently skip validation.
    ///
    /// Implementations must not perform I/O.
    ///
    /// # Arguments
    ///
    /// * `config` - Format-specific configuration.
    ///
    /// # Returns
    ///
    /// `Ok(())` when the configuration is coherent.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] describing why the configuration is incoherent.
    fn validate(&self, config: &Config) -> Result<(), Error>;

    /// Says where a configuration makes [`Importer::import`] look for
    /// statements.
    ///
    /// An uploaded statement is stored there. Like [`Importer::validate`], it
    /// has no default body and must not perform I/O.
    ///
    /// # Arguments
    ///
    /// * `config` - Format-specific configuration.
    ///
    /// # Returns
    ///
    /// The directory and the file names read from it.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] if the configuration names no file, or the importer
    /// reads none.
    fn source_location(&self, config: &Config) -> Result<StatementLocation, Error>;
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_models::CommodityCode;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use pretty_assertions::assert_ne;
    use rust_decimal_macros::dec;
    use serde::Deserialize;
    use serde::Serialize;

    use super::*;

    /// Helper that constructs a minimal [`RawTransaction`] with a single posting.
    fn make_raw_transaction() -> RawTransaction {
        RawTransaction::builder()
            .date(date(2024, 3, 15))
            .description("Morning coffee")
            .metadata(vec![RawMetaEntry::resolved(
                MetaKey::new("payee").expect("valid key"),
                MetaValue::Text("Coffee Shop".to_owned()),
            )])
            .reference("REF001")
            .postings(vec![
                RawPosting::builder()
                    .account("Assets:Bank")
                    .maybe_amount(Some(Amount::new(dec!(42.50), CommodityCode::new("USD"))))
                    .maybe_balance(Some(Amount::new(dec!(1_000.00), CommodityCode::new("USD"))))
                    .build(),
            ])
            .build()
    }

    #[test]
    fn split_separates_declarations_from_transactions_in_source_order() {
        let tx = |description: &str| {
            let mut t = make_raw_transaction();
            t.description = description.to_owned();
            t
        };
        let open = AccountOpen::builder()
            .date(date(2024, 1, 1))
            .account("Assets:Bank:Checking")
            .build();
        let close = AccountClose::builder()
            .date(date(2024, 6, 30))
            .account("Assets:Bank:Checking")
            .build();

        let (declarations, transactions) = split(vec![
            Directive::Open(open.clone()),
            Directive::Transaction(tx("one")),
            Directive::Close(close.clone()),
            Directive::Transaction(tx("two")),
        ]);

        assert_eq!(
            declarations,
            vec![Declaration::Open(open), Declaration::Close(close)]
        );
        assert_eq!(transactions, vec![tx("one"), tx("two")]);
    }

    #[test]
    fn raw_transaction_fields_are_accessible() {
        let tx = make_raw_transaction();

        assert_eq!(tx.date, date(2024, 3, 15));
        assert_eq!(tx.postings.len(), 1);
        let posting = tx.postings.first().expect("one posting");
        assert_eq!(
            posting.amount,
            Some(Amount::new(dec!(42.50), CommodityCode::new("USD")))
        );
        assert_eq!(
            posting.balance,
            Some(Amount::new(dec!(1_000.00), CommodityCode::new("USD")))
        );
        assert_eq!(
            tx.metadata,
            vec![RawMetaEntry::resolved(
                MetaKey::new("payee").expect("valid key"),
                MetaValue::Text("Coffee Shop".to_owned()),
            )]
        );
        assert_eq!(tx.description, "Morning coffee");
        assert_eq!(tx.reference.as_deref(), Some("REF001"));
    }

    #[test]
    fn raw_transaction_optional_fields_can_be_none() {
        let tx = RawTransaction::builder()
            .date(date(2024, 1, 1))
            .description("Unknown")
            .postings(vec![
                RawPosting::builder()
                    .account("Assets:Bank")
                    .maybe_amount(Some(Amount::new(dec!(10.00), CommodityCode::new("EUR"))))
                    .build(),
            ])
            .build();

        assert_eq!(tx.metadata, vec![]);
        assert!(tx.reference.is_none());
        assert!(tx.postings.first().expect("one posting").balance.is_none());
    }

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct TestConfig {
        delimiter: char,
        skip_rows: u32,
    }

    #[test]
    fn import_config_round_trips_through_typed() {
        let original = TestConfig {
            delimiter: ';',
            skip_rows: 2,
        };

        let cfg =
            Config::from_typed(&original).expect("serialisation of TestConfig should succeed");
        let back: TestConfig = cfg.into_typed().expect("deserialisation should succeed");

        assert_eq!(back, original);
    }

    #[test]
    fn import_config_default_is_empty_object() {
        let cfg = Config::default();
        assert_eq!(
            cfg.as_value(),
            &serde_json::Value::Object(serde_json::Map::default())
        );
    }

    #[test]
    fn import_config_as_value_returns_inner_json() {
        let original = TestConfig {
            delimiter: ',',
            skip_rows: 0,
        };
        let cfg = Config::from_typed(&original).expect("serialisation should succeed");
        let value = cfg.as_value();
        assert_eq!(
            value.get("delimiter").and_then(serde_json::Value::as_str),
            Some(",")
        );
    }

    #[test]
    fn import_error_invalid_config_displays() {
        // Deserialising a JSON string as TestConfig should fail.
        let cfg = Config(serde_json::Value::String("bad".to_owned()));
        let err: Result<TestConfig, _> = cfg.into_typed();
        let import_err = Error::InvalidConfig(err.expect_err("should fail"));
        assert_ne!(import_err.to_string(), "");
    }

    #[test]
    fn import_error_parse_displays() {
        let err = Error::Parse("unexpected token".to_owned());
        assert!(err.to_string().contains("unexpected token"));
    }

    #[test]
    fn import_error_missing_field_displays() {
        let err = Error::MissingField("date".to_owned());
        assert!(err.to_string().contains("date"));
    }

    #[test]
    fn import_error_bad_value_displays() {
        let err = Error::BadValue {
            field: "amount".to_owned(),
            detail: "must be positive".to_owned(),
        };
        assert!(err.to_string().contains("amount"));
        assert!(err.to_string().contains("must be positive"));
    }
}
