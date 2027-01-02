//! WIT wire types for the BorrowChecker plugin SDK.
//!
//! These types are a simplified, WASM-portable representation of the domain
//! types in `bc_core` / `bc_models`. They are intentionally different: dates
//! are plain `{year, month, day}` integers; amounts carry their commodity as
//! a source-supplied string rather than a validated commodity code. The
//! conversion layer in `bc_plugins::translate` bridges between these wire
//! types and the host's domain types.
//!
//! If you change a type here, verify that `bc_plugins::translate` still compiles
//! and produces correct values.

use rust_decimal::Decimal;
use serde::de::DeserializeOwned;

/// A calendar date.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Date {
    /// Full year, e.g. 2025.
    pub year: i32,
    /// Month 1–12.
    pub month: u8,
    /// Day 1–31.
    pub day: u8,
}

impl Date {
    /// Creates a new [`Date`].
    ///
    /// # Arguments
    ///
    /// * `year` - Full year, e.g. `2025`.
    /// * `month` - Month 1–12.
    /// * `day` - Day 1–31.
    ///
    /// # Returns
    ///
    /// A new [`Date`] with the given fields.
    #[inline]
    #[must_use = "constructs a `Date` without validating or storing it"]
    pub fn new(year: i32, month: u8, day: u8) -> Self {
        Self { year, month, day }
    }

    /// Creates a new [`Date`], returning an error if the values are out of range.
    ///
    /// Validates that `month` is 1–12 and `day` is valid for the given month and year
    /// (including leap-year handling for February).
    ///
    /// # Arguments
    ///
    /// * `year` - Full year, e.g. `2025`.
    /// * `month` - Month 1–12.
    /// * `day` - Day 1–31.
    ///
    /// # Returns
    ///
    /// A new [`Date`] with the given fields.
    ///
    /// # Errors
    ///
    /// Returns a [`String`] error message if `month` or `day` is out of range.
    #[inline]
    pub fn try_new(year: i32, month: u8, day: u8) -> Result<Self, String> {
        if month == 0 || month > 12 {
            return Err(format!("month {month} is out of range (must be 1–12)"));
        }
        let max_day = days_in_month(year, month);
        if day == 0 || day > max_day {
            return Err(format!(
                "day {day} is out of range for {year}-{month:02} (max {max_day})"
            ));
        }
        Ok(Self { year, month, day })
    }

    /// Parses a `YYYY-MM-DD` date.
    ///
    /// # Errors
    ///
    /// Returns a message when the text is not three dash-separated numbers
    /// naming a real calendar date.
    #[inline]
    pub fn parse_iso(text: &str) -> Result<Self, String> {
        let mut parts = text.splitn(3, '-');
        let (Some(y), Some(m), Some(d)) = (parts.next(), parts.next(), parts.next()) else {
            return Err(format!("'{text}' is not YYYY-MM-DD"));
        };
        let bad = |e: core::num::ParseIntError| format!("'{text}' is not YYYY-MM-DD: {e}");
        Self::try_new(
            y.parse().map_err(bad)?,
            m.parse().map_err(bad)?,
            d.parse().map_err(bad)?,
        )
    }
}

/// Returns the number of days in the given month for the given year.
#[inline]
#[expect(
    clippy::integer_division_remainder_used,
    reason = "Gregorian leap-year rule requires modulo arithmetic"
)]
fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// A monetary amount, carried as an exact decimal rather than minor units.
///
/// Example: AUD 10.50 → `value = dec!(10.50)`, `commodity = "AUD"`.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Amount {
    /// The exact decimal value. Negative for debits.
    pub value: Decimal,
    /// Commodity code as the source names it, e.g. `"AUD"`, `"BTC"`.
    pub commodity: String,
}

impl Amount {
    /// Creates a new [`Amount`].
    ///
    /// # Arguments
    ///
    /// * `value` - The exact decimal value. Negative for debits.
    /// * `commodity` - Commodity code as the source names it, e.g. `"AUD"`.
    ///
    /// # Returns
    ///
    /// A new [`Amount`] with the given fields.
    #[inline]
    #[must_use = "constructs an `Amount` without storing it anywhere"]
    pub fn new(value: Decimal, commodity: impl Into<String>) -> Self {
        Self {
            value,
            commodity: commodity.into(),
        }
    }
}

/// A figure stated against a posting's amount, per unit or in total.
///
/// Beancount's `@ 332 AUD` is per-unit and `@@ 6.37 AUD` is total; a cost
/// basis uses the same pair as `{105 AUD}` and `{{210 AUD}}`. Carry the form
/// the source stated: a total has no exact per-unit form in general, and the
/// host weighs either form exactly. Both forms are stated without sign; the
/// host rejects a negative figure.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Quote {
    /// One unit of the posting's amount is worth this much.
    PerUnit(Amount),
    /// The whole posting is worth this much.
    Total(Amount),
}

/// A posting's cost basis: what the leg was acquired for, as a lot.
///
/// Beancount's `{105 AUD}` (per unit) or `{{210 AUD}}` (total), with the
/// optional lot date and label. The host weighs a leg at cost for balancing;
/// it does not book lots.
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Cost {
    /// The acquisition cost, per unit or in total.
    pub basis: Quote,
    /// The lot's acquisition date, if the source states one.
    pub date: Option<Date>,
    /// The lot's label, if the source states one.
    #[builder(into)]
    pub label: Option<String>,
}

/// A typed metadata value an importer states.
///
/// The host decides what a key's type actually is. A value whose type differs
/// from the key's registered type is coerced where it can be and kept as
/// flagged text where it cannot, so nothing an importer states is lost.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MetaValue {
    /// Free text.
    Text(String),
    /// An exact decimal number.
    Number(Decimal),
    /// A boolean flag.
    Boolean(bool),
    /// A calendar date.
    Date(Date),
    /// An instant in time, in RFC 3339 form.
    ///
    /// Carried as text because `jiff` is not a plugin dependency, and the wire
    /// format is RFC 3339 either way.
    Timestamp(String),
    /// A value paired with a commodity code.
    Amount(Amount),
    /// An account path, e.g. `"Assets:Bank:Checking"`.
    ///
    /// The host resolves it against the account tree at persist time. A path
    /// naming no account is kept as text.
    Account(String),
}

/// One metadata key-value pair on a raw transaction or posting.
///
/// A key crosses the boundary exactly as an importer writes it; the host is
/// what normalises. It lowercases first, so `Payee` and `payee` are one key,
/// then requires `[a-z][a-z0-9_-]*` and at most 64 bytes. A key that still
/// fails costs its own entry and nothing else — the rest of the row is kept.
/// Repeated keys are permitted, and entries stay in the order stated.
///
/// # Example
///
/// ```rust
/// use bc_sdk::MetaEntry;
///
/// let entry = MetaEntry::text("payee", "Generic Grocer");
/// assert_eq!(entry.key, "payee");
/// ```
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetaEntry {
    /// The key this value is filed under.
    pub key: String,
    /// The value.
    pub value: MetaValue,
}

impl MetaEntry {
    /// Files an already-typed value under `key`.
    ///
    /// The per-type constructors below are shorter wherever the type is known
    /// at the call site. Reach for this one when the type comes from a
    /// profile or from the source rather than from the code.
    ///
    /// # Arguments
    ///
    /// * `key` - The metadata key.
    /// * `value` - The value.
    #[inline]
    #[must_use = "constructs a metadata entry without attaching it to anything"]
    pub fn new(key: impl Into<String>, value: MetaValue) -> Self {
        Self {
            key: key.into(),
            value,
        }
    }

    /// Files a free-text value under `key`.
    ///
    /// # Arguments
    ///
    /// * `key` - The metadata key.
    /// * `text` - The value.
    #[inline]
    #[must_use = "constructs a text metadata entry without attaching it"]
    pub fn text(key: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: MetaValue::Text(text.into()),
        }
    }

    /// Files a decimal number under `key`.
    ///
    /// # Arguments
    ///
    /// * `key` - The metadata key.
    /// * `number` - The value. Trailing zeros survive to the host.
    #[inline]
    #[must_use = "constructs a number metadata entry without attaching it"]
    pub fn number(key: impl Into<String>, number: Decimal) -> Self {
        Self {
            key: key.into(),
            value: MetaValue::Number(number),
        }
    }

    /// Files a boolean flag under `key`.
    ///
    /// # Arguments
    ///
    /// * `key` - The metadata key.
    /// * `flag` - The value.
    #[inline]
    #[must_use = "constructs a boolean metadata entry without attaching it"]
    pub fn boolean(key: impl Into<String>, flag: bool) -> Self {
        Self {
            key: key.into(),
            value: MetaValue::Boolean(flag),
        }
    }

    /// Files a calendar date under `key`.
    ///
    /// # Arguments
    ///
    /// * `key` - The metadata key.
    /// * `date` - The value.
    #[inline]
    #[must_use = "constructs a date metadata entry without attaching it"]
    pub fn date(key: impl Into<String>, date: Date) -> Self {
        Self {
            key: key.into(),
            value: MetaValue::Date(date),
        }
    }

    /// Files an RFC 3339 timestamp under `key`.
    ///
    /// # Arguments
    ///
    /// * `key` - The metadata key.
    /// * `timestamp` - The value, e.g. `"2026-01-15T09:30:00Z"`. The host
    ///   rejects text it cannot read as RFC 3339.
    #[inline]
    #[must_use = "constructs a timestamp metadata entry without attaching it"]
    pub fn timestamp(key: impl Into<String>, timestamp: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: MetaValue::Timestamp(timestamp.into()),
        }
    }

    /// Files a monetary amount under `key`.
    ///
    /// # Arguments
    ///
    /// * `key` - The metadata key.
    /// * `amount` - The value.
    #[inline]
    #[must_use = "constructs an amount metadata entry without attaching it"]
    pub fn amount(key: impl Into<String>, amount: Amount) -> Self {
        Self {
            key: key.into(),
            value: MetaValue::Amount(amount),
        }
    }

    /// Files an account path under `key`.
    ///
    /// # Arguments
    ///
    /// * `key` - The metadata key.
    /// * `path` - The account path, e.g. `"Assets:Bank:Checking"`.
    #[inline]
    #[must_use = "constructs an account metadata entry without attaching it"]
    pub fn account(key: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: MetaValue::Account(path.into()),
        }
    }
}

/// How far a transaction has been confirmed against a statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Reconciliation {
    /// Not confirmed against any statement.
    Unreconciled,
    /// Flagged for attention.
    Flagged,
    /// Confirmed against a statement.
    Reconciled,
}

/// BorrowChecker-only fields of a transaction, for an importer that
/// round-trips them through its format.
///
/// Import applies `reconciliation` and ignores `handle` and `delete`.
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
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

/// BorrowChecker-only fields of a posting, for an importer that round-trips
/// them through its format.
///
/// Import applies the spread and ignores `handle`.
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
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
#[derive(bon::Builder, Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct RawPosting {
    /// Account path this leg credits/debits, e.g. `"Assets:Bank:Checking"`.
    #[builder(into)]
    pub account: String,
    /// Leg amount. `None` means elided — the residual that balances the transaction.
    pub amount: Option<Amount>,
    /// Per-account running balance after this leg, if the source reports it.
    pub balance: Option<Amount>,
    /// Price annotation as the source stated it (`@` per unit, `@@` total).
    /// The host rejects a negative figure.
    pub price: Option<Quote>,
    /// Cost basis as the source stated it (`{}` per unit, `{{}}` total).
    /// The host rejects a negative figure.
    pub cost: Option<Cost>,
    /// Tag names applied to this leg.
    #[builder(default)]
    pub tags: Vec<String>,
    /// Typed key-value metadata for this leg, in display order.
    #[builder(default)]
    pub metadata: Vec<MetaEntry>,
    /// BorrowChecker-only fields, if the importer carries them.
    pub native: Option<NativePosting>,
}

/// Where a [`RawTransaction`] came from, for diagnostics.
///
/// A source is not always a file — a plugin may call an API or read a database —
/// so `display` carries free-form human-facing text and `uri` carries an
/// optional addressable form. The host prints `display` verbatim in diagnostics.
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SourceLocation {
    /// Human-readable location, e.g. `"statements/june.csv row 14"`.
    #[builder(into)]
    pub display: String,
    /// Optional machine-addressable form, e.g. `"file:///june.csv#row=14"`.
    #[builder(into)]
    pub uri: Option<String>,
}

/// A parsed transaction prior to account binding. Carries one or more postings.
#[derive(bon::Builder, Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct RawTransaction {
    /// The transaction date.
    pub date: Date,
    /// A free-text description or memo.
    #[builder(into)]
    pub description: String,
    /// An institution-provided reference, if available (a dedup input).
    #[builder(into)]
    pub reference: Option<String>,
    /// Transaction-level tag names (e.g. Beancount `#alice`).
    #[builder(default)]
    pub tags: Vec<String>,
    /// Typed key-value metadata for this transaction, in display order.
    ///
    /// Everything an importer knows beyond the structural fields belongs here:
    /// a payee under `payee`, a memo under `note`, a settlement date under a
    /// key of its own.
    #[builder(default)]
    pub metadata: Vec<MetaEntry>,
    /// Where this transaction came from, if the importer can report it.
    pub source_location: Option<SourceLocation>,
    /// One or more posting legs. Single-account importers emit exactly one.
    ///
    /// Required: a transaction with no legs is meaningless, so plugin authors
    /// must supply at least one posting.
    pub postings: Vec<RawPosting>,
    /// BorrowChecker-only fields, if the importer carries them.
    pub native: Option<NativeTransaction>,
}

/// An account coming into existence on a date.
#[derive(bon::Builder, Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct AccountOpen {
    /// The business date the account opened.
    pub date: Date,
    /// Account path, e.g. `"Assets:Bank:Checking"`.
    #[builder(into)]
    pub account: String,
    /// Commodity codes the account may hold, the first being its default.
    ///
    /// Codes are final: the importer applies its own renaming before emitting
    /// them, and the host resolves each one as given. An empty list states
    /// nothing about the account's commodities.
    #[builder(default)]
    pub commodities: Vec<String>,
    /// Where this declaration came from, if the importer can report it.
    pub source_location: Option<SourceLocation>,
}

/// An account ceasing to exist on a date.
#[derive(bon::Builder, Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct AccountClose {
    /// The business date the account closed.
    pub date: Date,
    /// Account path, e.g. `"Assets:Bank:Checking"`.
    #[builder(into)]
    pub account: String,
    /// Where this declaration came from, if the importer can report it.
    pub source_location: Option<SourceLocation>,
}

/// One item an importer produces, in source order.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Directive {
    /// A transaction.
    Transaction(RawTransaction),
    /// An account opening.
    Open(AccountOpen),
    /// An account closing.
    Close(AccountClose),
}

impl From<RawTransaction> for Directive {
    #[inline]
    fn from(t: RawTransaction) -> Self {
        Self::Transaction(t)
    }
}

impl Directive {
    /// Returns the transaction this directive carries, if it is one.
    #[must_use = "consumes the directive; any transaction survives only in the result"]
    #[inline]
    pub fn into_transaction(self) -> Option<RawTransaction> {
        match self {
            Self::Transaction(t) => Some(t),
            Self::Open(_) | Self::Close(_) => None,
        }
    }
}

/// How one source fared in an import.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SourceStatus {
    /// Read and parsed.
    Parsed {
        /// Directives the source yielded.
        directives: usize,
    },
    /// Not read, or not parsed. The source yielded no directives.
    Failed {
        /// Why, for a person to read.
        reason: String,
    },
}

/// One source an import touched, and how it fared.
///
/// An importer reading several sources reports each one, so a source it gave
/// up on reaches the host as a failure instead of as rows that never appear.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SourceOutcome {
    /// The source, e.g. `"statements/2025-06.csv"`.
    pub source: SourceLocation,
    /// Whether it parsed.
    pub status: SourceStatus,
}

impl SourceOutcome {
    /// Records a source that parsed into `directives` directives.
    ///
    /// # Arguments
    ///
    /// * `display` - The source as a person reads it, e.g. a file path.
    /// * `directives` - How many directives it yielded.
    #[inline]
    #[must_use = "constructs a parsed-source outcome without recording it anywhere"]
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
    /// * `display` - The source as a person reads it, e.g. a file path.
    /// * `reason` - Why it failed.
    #[inline]
    #[must_use = "constructs a failed-source outcome without reporting it anywhere"]
    pub fn failed(display: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            source: SourceLocation::builder().display(display).build(),
            status: SourceStatus::Failed {
                reason: reason.into(),
            },
        }
    }
}

/// Which file names an importer reads from its directory.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SourceName {
    /// The one file of this name.
    Exact(String),
    /// Every file whose name [`crate::glob::matches`] this pattern.
    Glob(String),
}

/// Where an import profile's statements live.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct StatementLocation {
    /// The directory, relative to the documents root. `.` is the root.
    pub directory: String,
    /// The file names the importer reads there.
    pub accepts: SourceName,
}

impl StatementLocation {
    /// The location of an importer that reads the one file at `path`.
    ///
    /// # Arguments
    ///
    /// * `path` - The profile's `source_file`, relative to the documents root.
    ///
    /// # Errors
    ///
    /// Returns [`ImportError::BadValue`] if `path` names no file, such as an
    /// empty path or one that ends in `/` or `..`.
    #[inline]
    pub fn of_file(path: &str) -> Result<Self, ImportError> {
        let (directory, name) = path.rsplit_once('/').map_or((".", path), |(dir, name)| {
            (if dir.is_empty() { "/" } else { dir }, name)
        });
        if matches!(name, "" | "." | "..") {
            return Err(ImportError::BadValue {
                field: "source_file".to_owned(),
                detail: format!("{path:?} names no file"),
            });
        }
        Ok(Self {
            directory: directory.to_owned(),
            accepts: SourceName::Exact(name.to_owned()),
        })
    }

    /// The location of an importer that reads every matching file in a
    /// directory.
    ///
    /// # Arguments
    ///
    /// * `directory` - The directory, relative to the documents root.
    /// * `pattern` - The pattern, as [`crate::glob::matches`] reads it.
    #[inline]
    #[must_use = "constructs a location without reading the directory"]
    pub fn of_glob(directory: impl Into<String>, pattern: impl Into<String>) -> Self {
        Self {
            directory: directory.into(),
            accepts: SourceName::Glob(pattern.into()),
        }
    }
}

/// What a successful [`crate::Importer::import`] returns: the directives, and
/// how each source it touched fared.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct ImportOutput {
    /// Every directive, in source order.
    pub directives: Vec<Directive>,
    /// Every source the import touched, in the order it read them.
    ///
    /// An importer that fails as a whole on any bad source may leave this
    /// empty; one that skips a bad source and carries on must list it here as
    /// [`SourceStatus::Failed`].
    pub sources: Vec<SourceOutcome>,
}

impl ImportOutput {
    /// Builds an output from directives and source outcomes.
    ///
    /// # Arguments
    ///
    /// * `directives` - Every directive, in source order.
    /// * `sources` - Every source's outcome, in read order.
    #[inline]
    #[must_use = "constructs the import output; return it to the host"]
    pub fn new(directives: Vec<Directive>, sources: Vec<SourceOutcome>) -> Self {
        Self {
            directives,
            sources,
        }
    }

    /// Builds the output of an import that read one source, all of which
    /// parsed.
    ///
    /// # Arguments
    ///
    /// * `display` - The source as a person reads it, e.g. a file path.
    /// * `directives` - Every directive it yielded, in source order.
    #[inline]
    #[must_use = "constructs a one-source import output; return it to the host"]
    pub fn single(display: impl Into<String>, directives: Vec<Directive>) -> Self {
        let outcome = SourceOutcome::parsed(display, directives.len());
        Self::new(directives, vec![outcome])
    }

    /// Returns the transactions among [`Self::directives`], in source order.
    #[inline]
    #[must_use = "consumes the output; other directives and outcomes are dropped"]
    pub fn into_transactions(self) -> Vec<RawTransaction> {
        self.directives
            .into_iter()
            .filter_map(Directive::into_transaction)
            .collect()
    }
}

/// Opaque JSON configuration blob passed to an importer from the import profile.
///
/// Use [`ImportConfig::as_typed`] to deserialize into a format-specific struct.
#[non_exhaustive]
#[derive(Debug, Clone)]
pub struct ImportConfig(String);

impl ImportConfig {
    /// Constructs an [`ImportConfig`] from a raw JSON string.
    ///
    /// This is called by the generated WASM export glue — plugin authors
    /// should not need to call this directly.
    ///
    /// # Arguments
    ///
    /// * `s` - A raw JSON string.
    ///
    /// # Returns
    ///
    /// A new [`ImportConfig`] wrapping the given string.
    #[inline]
    #[must_use = "constructs an `ImportConfig` without parsing the JSON"]
    pub fn from_json_string(s: String) -> Self {
        Self(s)
    }

    /// Deserialises this config into a typed value.
    ///
    /// # Errors
    ///
    /// Returns [`serde_json::Error`] if the stored JSON does not match `T`'s schema.
    ///
    /// # Example
    ///
    /// ```rust
    /// use bc_sdk::ImportConfig;
    /// use serde::Deserialize;
    ///
    /// #[derive(Deserialize)]
    /// struct MyCfg { delimiter: char }
    ///
    /// let cfg = ImportConfig::from_json_string(r#"{"delimiter":","}"#.to_owned());
    /// let typed: MyCfg = cfg.as_typed().expect("valid config");
    /// assert_eq!(typed.delimiter, ',');
    /// ```
    #[inline]
    pub fn as_typed<T>(&self) -> Result<T, serde_json::Error>
    where
        T: DeserializeOwned,
    {
        serde_json::from_str(&self.0)
    }

    /// Returns the raw JSON string.
    ///
    /// # Returns
    ///
    /// The raw JSON string stored in this config.
    #[inline]
    #[must_use = "returns the raw JSON text without parsing it"]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for ImportConfig {
    /// Returns an [`ImportConfig`] wrapping an empty JSON object (`{}`).
    #[inline]
    fn default() -> Self {
        Self("{}".to_owned())
    }
}

/// Errors produced during an import operation.
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    /// The supplied configuration could not be deserialised.
    #[error("invalid import configuration: {0}")]
    InvalidConfig(String),
    /// A parse error with a human-readable message.
    #[error("parse error: {0}")]
    Parse(String),
    /// A required field was absent in the input.
    #[error("missing required field: {0}")]
    MissingField(String),
    /// A field contained an unexpected or out-of-range value.
    #[error("bad value for field '{field}': {detail}")]
    BadValue {
        /// The name of the field.
        field: String,
        /// A human-readable explanation.
        detail: String,
    },
}

impl From<serde_json::Error> for ImportError {
    #[inline]
    fn from(e: serde_json::Error) -> Self {
        Self::InvalidConfig(e.to_string())
    }
}

// These `From` impls convert bc_sdk ergonomic types → WIT-generated types.
// They are used by the #[importer] proc-macro generated code.
// Bring generated types into scope to avoid absolute paths (clippy::absolute_paths).
use crate::__bindings::borrow_checker::sdk::types::AccountClose as WitAccountClose;
use crate::__bindings::borrow_checker::sdk::types::AccountOpen as WitAccountOpen;
use crate::__bindings::borrow_checker::sdk::types::Amount as WitAmount;
use crate::__bindings::borrow_checker::sdk::types::Cost as WitCost;
use crate::__bindings::borrow_checker::sdk::types::Date as WitDate;
use crate::__bindings::borrow_checker::sdk::types::Directive as WitDirective;
use crate::__bindings::borrow_checker::sdk::types::ImportOutput as WitImportOutput;
use crate::__bindings::borrow_checker::sdk::types::MetaEntry as WitMetaEntry;
use crate::__bindings::borrow_checker::sdk::types::MetaValue as WitMetaValue;
use crate::__bindings::borrow_checker::sdk::types::NativePosting as WitNativePosting;
use crate::__bindings::borrow_checker::sdk::types::NativeTransaction as WitNativeTransaction;
use crate::__bindings::borrow_checker::sdk::types::Quote as WitQuote;
use crate::__bindings::borrow_checker::sdk::types::RawPosting as WitRawPosting;
use crate::__bindings::borrow_checker::sdk::types::RawTransaction as WitRawTransaction;
use crate::__bindings::borrow_checker::sdk::types::Reconciliation as WitReconciliation;
use crate::__bindings::borrow_checker::sdk::types::SourceLocation as WitSourceLocation;
use crate::__bindings::borrow_checker::sdk::types::SourceName as WitSourceName;
use crate::__bindings::borrow_checker::sdk::types::SourceOutcome as WitSourceOutcome;
use crate::__bindings::borrow_checker::sdk::types::SourceStatus as WitSourceStatus;
use crate::__bindings::borrow_checker::sdk::types::StatementLocation as WitStatementLocation;
use crate::__bindings::exports::borrow_checker::sdk::importer::ImportError as WitImportError;

#[doc(hidden)]
impl From<StatementLocation> for WitStatementLocation {
    #[inline]
    fn from(l: StatementLocation) -> Self {
        Self {
            directory: l.directory,
            accepts: match l.accepts {
                SourceName::Exact(name) => WitSourceName::Exact(name),
                SourceName::Glob(pattern) => WitSourceName::Glob(pattern),
            },
        }
    }
}

#[doc(hidden)]
impl From<Date> for WitDate {
    #[inline]
    fn from(d: Date) -> Self {
        Self {
            year: d.year,
            month: d.month,
            day: d.day,
        }
    }
}

#[doc(hidden)]
impl From<Quote> for WitQuote {
    #[inline]
    fn from(q: Quote) -> Self {
        match q {
            Quote::PerUnit(amount) => Self::PerUnit(amount.into()),
            Quote::Total(amount) => Self::Total(amount.into()),
        }
    }
}

#[doc(hidden)]
impl From<Cost> for WitCost {
    #[inline]
    fn from(c: Cost) -> Self {
        Self {
            basis: c.basis.into(),
            date: c.date.map(Into::into),
            label: c.label,
        }
    }
}

#[doc(hidden)]
impl From<MetaValue> for WitMetaValue {
    #[inline]
    fn from(v: MetaValue) -> Self {
        match v {
            MetaValue::Text(text) => Self::Text(text),
            MetaValue::Number(number) => Self::Number(number.to_string()),
            MetaValue::Boolean(flag) => Self::Boolean(flag),
            MetaValue::Date(date) => Self::Date(date.into()),
            MetaValue::Timestamp(stamp) => Self::Timestamp(stamp),
            MetaValue::Amount(amount) => Self::Amount(amount.into()),
            MetaValue::Account(path) => Self::Account(path),
        }
    }
}

#[doc(hidden)]
impl From<MetaEntry> for WitMetaEntry {
    #[inline]
    fn from(e: MetaEntry) -> Self {
        Self {
            key: e.key,
            value: e.value.into(),
        }
    }
}

#[doc(hidden)]
impl From<Reconciliation> for WitReconciliation {
    #[inline]
    fn from(r: Reconciliation) -> Self {
        match r {
            Reconciliation::Unreconciled => Self::Unreconciled,
            Reconciliation::Flagged => Self::Flagged,
            Reconciliation::Reconciled => Self::Reconciled,
        }
    }
}

#[doc(hidden)]
impl From<NativeTransaction> for WitNativeTransaction {
    #[inline]
    fn from(n: NativeTransaction) -> Self {
        Self {
            handle: n.handle,
            reconciliation: n.reconciliation.map(Into::into),
            delete: n.delete,
        }
    }
}

#[doc(hidden)]
impl From<NativePosting> for WitNativePosting {
    #[inline]
    fn from(n: NativePosting) -> Self {
        Self {
            handle: n.handle,
            spread_from: n.spread_from.map(Into::into),
            spread_until: n.spread_until.map(Into::into),
        }
    }
}

#[doc(hidden)]
impl From<RawPosting> for WitRawPosting {
    #[inline]
    fn from(p: RawPosting) -> Self {
        Self {
            account: p.account,
            amount: p.amount.map(Into::into),
            balance: p.balance.map(Into::into),
            price: p.price.map(Into::into),
            cost: p.cost.map(Into::into),
            tags: p.tags,
            metadata: p.metadata.into_iter().map(Into::into).collect(),
            native: p.native.map(Into::into),
        }
    }
}

#[doc(hidden)]
impl From<SourceLocation> for WitSourceLocation {
    #[inline]
    fn from(l: SourceLocation) -> Self {
        Self {
            display: l.display,
            uri: l.uri,
        }
    }
}

#[doc(hidden)]
impl From<RawTransaction> for WitRawTransaction {
    #[inline]
    fn from(t: RawTransaction) -> Self {
        Self {
            date: t.date.into(),
            description: t.description,
            reference: t.reference,
            tags: t.tags,
            metadata: t.metadata.into_iter().map(Into::into).collect(),
            source_location: t.source_location.map(Into::into),
            postings: t.postings.into_iter().map(Into::into).collect(),
            native: t.native.map(Into::into),
        }
    }
}

#[doc(hidden)]
impl From<AccountOpen> for WitAccountOpen {
    #[inline]
    fn from(o: AccountOpen) -> Self {
        Self {
            date: o.date.into(),
            account: o.account,
            commodities: o.commodities,
            source_location: o.source_location.map(Into::into),
        }
    }
}

#[doc(hidden)]
impl From<AccountClose> for WitAccountClose {
    #[inline]
    fn from(c: AccountClose) -> Self {
        Self {
            date: c.date.into(),
            account: c.account,
            source_location: c.source_location.map(Into::into),
        }
    }
}

#[doc(hidden)]
impl From<Directive> for WitDirective {
    #[inline]
    fn from(d: Directive) -> Self {
        match d {
            Directive::Transaction(t) => Self::Transaction(t.into()),
            Directive::Open(o) => Self::Open(o.into()),
            Directive::Close(c) => Self::Close(c.into()),
        }
    }
}

#[doc(hidden)]
impl From<SourceStatus> for WitSourceStatus {
    #[inline]
    fn from(s: SourceStatus) -> Self {
        match s {
            // A source yielding over four billion directives is not one a
            // 32-bit guest could hold in memory, so saturating loses nothing.
            SourceStatus::Parsed { directives } => {
                Self::Parsed(u32::try_from(directives).unwrap_or(u32::MAX))
            }
            SourceStatus::Failed { reason } => Self::Failed(reason),
        }
    }
}

#[doc(hidden)]
impl From<SourceOutcome> for WitSourceOutcome {
    #[inline]
    fn from(o: SourceOutcome) -> Self {
        Self {
            source: o.source.into(),
            status: o.status.into(),
        }
    }
}

#[doc(hidden)]
impl From<ImportOutput> for WitImportOutput {
    #[inline]
    fn from(o: ImportOutput) -> Self {
        Self {
            directives: o.directives.into_iter().map(Into::into).collect(),
            sources: o.sources.into_iter().map(Into::into).collect(),
        }
    }
}

#[doc(hidden)]
impl From<Amount> for WitAmount {
    #[inline]
    fn from(a: Amount) -> Self {
        Self {
            value: a.value.to_string(),
            commodity: a.commodity,
        }
    }
}

#[doc(hidden)]
impl From<ImportError> for WitImportError {
    #[inline]
    fn from(e: ImportError) -> Self {
        match e {
            ImportError::InvalidConfig(s) => Self::InvalidConfig(s),
            ImportError::Parse(s) => Self::Parse(s),
            ImportError::MissingField(s) => Self::MissingField(s),
            ImportError::BadValue { field, detail } => Self::BadValue(format!("{field}: {detail}")),
        }
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;
    use serde::Deserialize;

    use super::*;
    use crate::__bindings::borrow_checker::sdk::types::Amount as WitAmount;
    use crate::__bindings::borrow_checker::sdk::types::Cost as WitCost;
    use crate::__bindings::borrow_checker::sdk::types::Directive as WitDirective;
    use crate::__bindings::borrow_checker::sdk::types::Quote as WitQuote;
    use crate::__bindings::borrow_checker::sdk::types::RawPosting as WitRawPosting;
    use crate::__bindings::borrow_checker::sdk::types::RawTransaction as WitRawTransaction;
    use crate::__bindings::borrow_checker::sdk::types::Reconciliation as WitReconciliation;
    use crate::__bindings::borrow_checker::sdk::types::SourceStatus as WitSourceStatus;

    #[rstest]
    #[case::nested("Bank/2025/june.ofx", Some(("Bank/2025", "june.ofx")))]
    #[case::at_the_root("june.ofx", Some((".", "june.ofx")))]
    #[case::absolute("/june.ofx", Some(("/", "june.ofx")))]
    #[case::climbing("../june.ofx", Some(("..", "june.ofx")))]
    #[case::empty("", None)]
    #[case::directory("Bank/", None)]
    #[case::parent("Bank/..", None)]
    fn a_file_path_splits_into_directory_and_name(
        #[case] path: &str,
        #[case] expected: Option<(&str, &str)>,
    ) {
        let found = StatementLocation::of_file(path).ok();
        assert_eq!(
            found,
            expected.map(|(directory, name)| StatementLocation {
                directory: directory.to_owned(),
                accepts: SourceName::Exact(name.to_owned()),
            })
        );
    }

    #[test]
    fn amount_carries_a_decimal_and_a_commodity() {
        let a = Amount::new(dec!(10.50), "AUD");
        assert_eq!(a.value, dec!(10.50));
        assert_eq!(a.commodity, "AUD");
    }

    /// The old i64 minor-units wire format capped an 18-decimal value at ±9.223.
    /// Real exchange exports exceed that, so the string form must carry it intact.
    #[test]
    fn amount_survives_eighteen_decimal_places_above_the_old_i64_ceiling() {
        let big = Decimal::from_str_exact("123.456789012345678").expect("valid decimal");
        let wit: WitAmount = Amount::new(big, "ETH").into();
        assert_eq!(wit.value, "123.456789012345678");
        assert_eq!(wit.commodity, "ETH");
    }

    /// Trailing zeros are significant: they are the source's stated precision.
    #[test]
    fn amount_preserves_trailing_zeros_on_the_wire() {
        let wit: WitAmount = Amount::new(dec!(50.00), "AUD").into();
        assert_eq!(wit.value, "50.00");
    }

    #[test]
    fn import_config_as_typed_round_trips() {
        #[derive(Debug, PartialEq, Deserialize)]
        struct Cfg {
            delimiter: char,
        }
        let cfg = ImportConfig::from_json_string(r#"{"delimiter":","}"#.to_owned());
        let typed: Cfg = cfg.as_typed().expect("valid config");
        assert_eq!(typed.delimiter, ',');
    }

    #[test]
    fn import_config_as_typed_errors_on_wrong_schema() {
        let cfg = ImportConfig::from_json_string("not-json".to_owned());
        let result: Result<serde_json::Value, _> = cfg.as_typed();
        result.expect_err("invalid JSON should fail to parse");
    }

    #[test]
    fn import_config_default_is_empty_object() {
        let cfg = ImportConfig::default();
        assert_eq!(cfg.as_str(), "{}");
    }

    #[test]
    fn date_new_stores_fields() {
        let d = Date::new(2025_i32, 3_u8, 15_u8);
        assert_eq!(d.year, 2025_i32);
        assert_eq!(d.month, 3_u8);
        assert_eq!(d.day, 15_u8);
    }

    #[test]
    fn date_try_new_accepts_valid_dates() {
        Date::try_new(2025, 1, 1).expect("2025-01-01 is valid");
        Date::try_new(2025, 12, 31).expect("2025-12-31 is valid");
        Date::try_new(2024, 2, 29).expect("2024-02-29 is valid (leap year)");
        Date::try_new(2025, 2, 28).expect("2025-02-28 is valid");
    }

    #[test]
    fn date_try_new_rejects_invalid_dates() {
        Date::try_new(2025, 0, 15).expect_err("month 0 is invalid");
        Date::try_new(2025, 13, 15).expect_err("month 13 is invalid");
        Date::try_new(2025, 1, 0).expect_err("day 0 is invalid");
        Date::try_new(2025, 1, 32).expect_err("day 32 is invalid");
        Date::try_new(2025, 4, 31).expect_err("April has 30 days");
        Date::try_new(2025, 2, 29).expect_err("2025 is not a leap year");
        Date::try_new(2025, 2, 31).expect_err("February never has 31 days");
    }

    #[test]
    fn raw_transaction_builder_stores_fields() {
        let tx = RawTransaction::builder()
            .date(Date::new(2025, 6, 27))
            .description("Coffee")
            .postings(vec![
                RawPosting::builder()
                    .account("Assets:Bank:Checking")
                    .maybe_amount(Some(Amount::new(dec!(-5.00), "AUD")))
                    .build(),
            ])
            .build();
        assert_eq!(tx.date, Date::new(2025, 6, 27));
        assert_eq!(tx.description, "Coffee");
        assert_eq!(tx.postings.len(), 1);
        let posting = tx.postings.first().expect("one posting");
        assert_eq!(posting.account, "Assets:Bank:Checking");
        assert_eq!(posting.amount, Some(Amount::new(dec!(-5.00), "AUD")));
    }

    #[test]
    fn meta_entry_constructors_cover_every_type() {
        let built = [
            MetaEntry::text("payee", "Generic Grocer"),
            MetaEntry::number("invoice", dec!(1502)),
            MetaEntry::boolean("reimbursable", true),
            MetaEntry::date("settled", Date::new(2026, 1, 15)),
            MetaEntry::timestamp("posted-at", "2026-01-15T09:30:00Z"),
            MetaEntry::amount("fee", Amount::new(dec!(1.50), "AUD")),
            MetaEntry::account("counterparty", "Assets:Bank:Savings"),
        ];

        let values: Vec<MetaValue> = built.iter().map(|e| e.value.clone()).collect();
        assert_eq!(
            values,
            vec![
                MetaValue::Text("Generic Grocer".to_owned()),
                MetaValue::Number(dec!(1502)),
                MetaValue::Boolean(true),
                MetaValue::Date(Date::new(2026, 1, 15)),
                MetaValue::Timestamp("2026-01-15T09:30:00Z".to_owned()),
                MetaValue::Amount(Amount::new(dec!(1.50), "AUD")),
                MetaValue::Account("Assets:Bank:Savings".to_owned()),
            ]
        );
        let keys: Vec<&str> = built.iter().map(|e| e.key.as_str()).collect();
        assert_eq!(
            keys,
            vec![
                "payee",
                "invoice",
                "reimbursable",
                "settled",
                "posted-at",
                "fee",
                "counterparty"
            ]
        );
    }

    /// A number crosses the boundary as text, so the scale the source stated
    /// must survive the conversion the same way an amount's does.
    #[test]
    fn meta_number_keeps_trailing_zeros_on_the_wire() {
        let wit: WitMetaValue = MetaValue::Number(dec!(1.500)).into();
        let WitMetaValue::Number(text) = wit else {
            panic!("a number must reach the wire as a number");
        };
        assert_eq!(text, "1.500");
    }

    #[test]
    fn a_transaction_states_no_metadata_by_default() {
        let tx = RawTransaction::builder()
            .date(Date::new(2026, 1, 15))
            .description("Coffee")
            .postings(vec![
                RawPosting::builder()
                    .account("Assets:Bank:Checking")
                    .build(),
            ])
            .build();
        assert_eq!(tx.metadata, vec![]);
        assert_eq!(tx.postings.first().expect("one posting").metadata, vec![]);
    }

    #[test]
    fn metadata_reaches_the_wire_in_the_stated_order() {
        let tx = RawTransaction::builder()
            .date(Date::new(2026, 1, 15))
            .description("Coffee")
            .metadata(vec![
                MetaEntry::text("note", "first"),
                MetaEntry::text("payee", "Generic Grocer"),
                MetaEntry::text("note", "second"),
            ])
            .postings(vec![
                RawPosting::builder()
                    .account("Assets:Bank:Checking")
                    .build(),
            ])
            .build();

        let wit: WitRawTransaction = tx.into();
        let keys: Vec<&str> = wit.metadata.iter().map(|e| e.key.as_str()).collect();
        assert_eq!(keys, vec!["note", "payee", "note"]);
    }

    #[test]
    fn quote_crosses_the_wire_in_its_stated_form() {
        let per_unit: WitQuote = Quote::PerUnit(Amount::new(dec!(332), "AUD")).into();
        let WitQuote::PerUnit(amount) = per_unit else {
            panic!("per-unit form must stay per-unit");
        };
        assert_eq!(amount.value, "332");
        assert_eq!(amount.commodity, "AUD");

        let total: WitQuote = Quote::Total(Amount::new(dec!(6.37), "AUD")).into();
        let WitQuote::Total(total_amount) = total else {
            panic!("total form must stay total");
        };
        assert_eq!(total_amount.value, "6.37");
    }

    #[test]
    fn cost_carries_its_lot_date_and_label() {
        let cost = Cost::builder()
            .basis(Quote::PerUnit(Amount::new(dec!(105), "AUD")))
            .date(Date::new(2024, 3, 1))
            .label("lot-a")
            .build();
        let wit: WitCost = cost.into();
        assert_eq!(
            wit.date.map(|d| (d.year, d.month, d.day)),
            Some((2024_i32, 3_u8, 1_u8))
        );
        assert_eq!(wit.label.as_deref(), Some("lot-a"));
        let WitQuote::PerUnit(amount) = wit.basis else {
            panic!("per-unit basis");
        };
        assert_eq!(amount.value, "105");
    }

    #[test]
    fn a_posting_without_annotations_crosses_with_both_absent() {
        let wit: WitRawPosting = RawPosting::builder()
            .account("Assets:Bank")
            .amount(Amount::new(dec!(-6.37), "AUD"))
            .build()
            .into();
        assert!(wit.price.is_none());
        assert!(wit.cost.is_none());
    }

    #[test]
    fn a_priced_posting_crosses_with_its_price() {
        let wit: WitRawPosting = RawPosting::builder()
            .account("Expenses:Software")
            .amount(Amount::new(dec!(4.00), "USD"))
            .price(Quote::Total(Amount::new(dec!(6.37), "AUD")))
            .build()
            .into();
        let Some(WitQuote::Total(amount)) = wit.price else {
            panic!("total price crosses");
        };
        assert_eq!(amount.value, "6.37");
        assert_eq!(amount.commodity, "AUD");
    }

    #[test]
    fn a_native_block_crosses_on_a_transaction_and_its_posting() {
        let tx = RawTransaction::builder()
            .date(Date::new(2025_i32, 6_u8, 27_u8))
            .description("Insurance")
            .postings(vec![
                RawPosting::builder()
                    .account("Expenses:Insurance")
                    .native(
                        NativePosting::builder()
                            .handle("p1")
                            .spread_from(Date::new(2025_i32, 7_u8, 1_u8))
                            .spread_until(Date::new(2026_i32, 6_u8, 30_u8))
                            .build(),
                    )
                    .build(),
            ])
            .native(
                NativeTransaction::builder()
                    .handle("a1b")
                    .reconciliation(Reconciliation::Flagged)
                    .delete(true)
                    .build(),
            )
            .build();

        let wit = WitRawTransaction::from(tx);

        let native = wit.native.expect("transaction block crosses");
        assert_eq!(native.handle.as_deref(), Some("a1b"));
        assert!(matches!(
            native.reconciliation,
            Some(WitReconciliation::Flagged)
        ));
        assert!(native.delete);
        let leg = wit
            .postings
            .first()
            .and_then(|p| p.native.as_ref())
            .expect("posting block crosses");
        assert_eq!(leg.handle.as_deref(), Some("p1"));
        assert_eq!(leg.spread_from.as_ref().map(|d| d.month), Some(7));
        assert_eq!(leg.spread_until.as_ref().map(|d| d.day), Some(30));
    }

    #[test]
    fn a_transaction_without_a_native_block_crosses_without_one() {
        let wit = WitRawTransaction::from(
            RawTransaction::builder()
                .date(Date::new(2025_i32, 6_u8, 27_u8))
                .description("Coffee")
                .postings(vec![
                    RawPosting::builder().account("Expenses:Coffee").build(),
                ])
                .build(),
        );
        assert!(wit.native.is_none());
        assert!(wit.postings.iter().all(|p| p.native.is_none()));
    }

    #[test]
    fn an_open_crosses_field_for_field() {
        let open = AccountOpen::builder()
            .date(Date::new(2024_i32, 3_u8, 1_u8))
            .account("Assets:Bank:Checking")
            .commodities(vec!["AUD".to_owned(), "XTS".to_owned()])
            .source_location(SourceLocation::builder().display("ledger line 4").build())
            .build();

        let WitDirective::Open(wit) = WitDirective::from(Directive::Open(open)) else {
            panic!("an open directive must cross as an open");
        };

        assert_eq!(wit.account, "Assets:Bank:Checking");
        assert_eq!(wit.commodities, ["AUD", "XTS"]);
        assert_eq!(wit.date.year, 2024_i32);
        assert_eq!(wit.date.month, 3);
        assert_eq!(wit.date.day, 1);
        assert_eq!(
            wit.source_location.map(|l| l.display),
            Some("ledger line 4".to_owned())
        );
    }

    #[test]
    fn a_failed_source_crosses_with_its_reason() {
        let wit = WitSourceStatus::from(
            SourceOutcome::failed("statements/2025-06.csv", "row 2: bad date").status,
        );
        assert!(
            matches!(&wit, WitSourceStatus::Failed(reason) if reason == "row 2: bad date"),
            "the reason must cross intact, got {wit:?}"
        );
    }

    #[test]
    fn a_single_source_output_counts_its_directives() {
        let output = ImportOutput::single("ledger.beancount", Vec::new());
        assert_eq!(
            output.sources,
            vec![SourceOutcome::parsed("ledger.beancount", 0)]
        );
    }
}
