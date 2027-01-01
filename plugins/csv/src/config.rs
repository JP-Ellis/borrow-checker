//! Configuration types for the CSV importer.

use std::borrow::Cow;
use std::collections::BTreeMap;

use serde::Deserialize as _;

/// How a column is addressed within a CSV row.
///
/// Deserializes from either a bare JSON string (matched case-insensitively
/// against the header row) or a bare non-negative JSON integer (a zero-based
/// physical position). Both forms are accepted wherever a column is named:
///
/// ```json
/// { "date_column": "Date" }
/// { "date_column": 0 }
/// ```
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColumnRef {
    /// Matched case-insensitively against the header row.
    Name(String),
    /// Zero-based physical position within the row.
    Index(usize),
}

impl ColumnRef {
    /// Returns the column name when this reference is name-based.
    ///
    /// # Returns
    ///
    /// `Some(name)` for [`ColumnRef::Name`], `None` for [`ColumnRef::Index`].
    #[must_use = "returns the column name, or `None` for an index reference"]
    #[inline]
    pub fn as_name(&self) -> Option<&str> {
        match *self {
            Self::Name(ref name) => Some(name.as_str()),
            Self::Index(_) => None,
        }
    }

    /// Returns a human-readable description for use in error messages.
    ///
    /// # Returns
    ///
    /// `'Date'` for a name reference, `column 3` for an index reference.
    #[must_use = "returns the quoted column description for an error message"]
    #[inline]
    pub fn describe(&self) -> String {
        match *self {
            Self::Name(ref name) => format!("'{name}'"),
            Self::Index(index) => format!("column {index}"),
        }
    }

    /// Returns the column as [`ImportError::BadValue`]'s `field`, which the
    /// error quotes itself.
    ///
    /// # Returns
    ///
    /// `Date` for a name reference, `column 3` for an index reference.
    ///
    /// [`ImportError::BadValue`]: bc_sdk::ImportError::BadValue
    #[must_use = "returns the unquoted column label for `ImportError::BadValue`"]
    #[inline]
    pub fn field(&self) -> String {
        match *self {
            Self::Name(ref name) => name.clone(),
            Self::Index(index) => format!("column {index}"),
        }
    }

    /// Returns the key under which two references address the same column.
    ///
    /// This mirrors resolution: names are folded case-insensitively, indices
    /// compare by value. A name and an index never share a key, because which
    /// physical column a name denotes is unknown until the header is read.
    /// Note this is a finer relation than the derived [`PartialEq`], which
    /// treats `"Amount"` and `"amount"` as distinct.
    fn dedup_key(&self) -> String {
        match *self {
            Self::Name(ref name) => format!("name:{}", name.to_ascii_lowercase()),
            Self::Index(index) => format!("index:{index}"),
        }
    }
}

impl serde::Serialize for ColumnRef {
    #[inline]
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match *self {
            Self::Name(ref name) => serializer.serialize_str(name),
            Self::Index(index) => {
                let as_u64 = u64::try_from(index).map_err(|_| {
                    serde::ser::Error::custom(format!("column index {index} exceeds u64"))
                })?;
                serializer.serialize_u64(as_u64)
            }
        }
    }
}

/// Serde visitor accepting either a column name or a zero-based column index.
struct ColumnRefVisitor;

impl serde::de::Visitor<'_> for ColumnRefVisitor {
    type Value = ColumnRef;

    fn expecting(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("a column name string, or a non-negative zero-based column index")
    }

    fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
    where
        E: serde::de::Error,
    {
        Ok(ColumnRef::Name(value.to_owned()))
    }

    fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
    where
        E: serde::de::Error,
    {
        usize::try_from(value)
            .map(ColumnRef::Index)
            .map_err(|_| E::custom(format!("column index {value} is too large")))
    }

    fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E>
    where
        E: serde::de::Error,
    {
        if value < 0 {
            return Err(E::custom(format!(
                "column index {value} must not be negative; indices are zero-based"
            )));
        }
        usize::try_from(value)
            .map(ColumnRef::Index)
            .map_err(|_| E::custom(format!("column index {value} is too large")))
    }
}

impl<'de> serde::Deserialize<'de> for ColumnRef {
    #[inline]
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        deserializer.deserialize_any(ColumnRefVisitor)
    }
}

/// Where a row's commodity code comes from.
///
/// Bank statements carry one currency for the whole file; exchange exports name
/// the asset per row. Deserializes from a bare JSON string as [`Self::Fixed`],
/// so profiles written before per-row commodities load unchanged:
///
/// ```json
/// { "commodity": "AUD" }
/// { "commodity": { "source": "fixed",  "code": "AUD" } }
/// { "commodity": { "source": "column", "column": "Coin" } }
/// ```
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "source", rename_all = "snake_case")]
pub enum CommoditySource {
    /// One code applies to every row in the file.
    Fixed {
        /// The commodity code, e.g. `"AUD"`.
        code: String,
    },
    /// Each row names its own code in a column.
    Column {
        /// The column holding the code.
        column: ColumnRef,
    },
}

impl<'de> serde::Deserialize<'de> for CommoditySource {
    #[inline]
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        /// The tagged form, mirroring `CommoditySource`'s own shape.
        #[derive(serde::Deserialize)]
        #[serde(tag = "source", rename_all = "snake_case")]
        enum Tagged {
            Fixed { code: String },
            Column { column: ColumnRef },
        }

        impl From<Tagged> for CommoditySource {
            fn from(tagged: Tagged) -> Self {
                match tagged {
                    Tagged::Fixed { code } => Self::Fixed { code },
                    Tagged::Column { column } => Self::Column { column },
                }
            }
        }

        /// Accepts a bare string (the pre-per-row-commodity spelling of
        /// `Fixed`) or the tagged map form, deserializing the latter through
        /// `Tagged` so a malformed map keeps `Tagged`'s own diagnostic (e.g.
        /// the unknown-variant or missing-field message) instead of being
        /// flattened into a generic "did not match any variant" error.
        struct CommoditySourceVisitor;

        impl<'de> serde::de::Visitor<'de> for CommoditySourceVisitor {
            type Value = CommoditySource;

            fn expecting(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                f.write_str(
                    "a bare commodity code string, or a map with a \"source\" of \"fixed\" or \"column\"",
                )
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                Ok(CommoditySource::Fixed {
                    code: value.to_owned(),
                })
            }

            fn visit_map<A>(self, map: A) -> Result<Self::Value, A::Error>
            where
                A: serde::de::MapAccess<'de>,
            {
                Tagged::deserialize(serde::de::value::MapAccessDeserializer::new(map))
                    .map(Into::into)
            }
        }

        deserializer.deserialize_any(CommoditySourceVisitor)
    }
}

/// Describes how many lines of leading metadata precede the CSV data.
///
/// Many bank exports include banner or metadata rows before anything useful.
/// This enum declares only what to *discard*; whether a header row follows is
/// described separately by [`Header`].
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "strategy", rename_all = "snake_case")]
pub enum Preamble {
    /// No preamble — the data (or its header) starts at the first line.
    None,
    /// Discard exactly `lines` lines.
    SkipLines {
        /// The number of lines to skip.
        lines: u32,
        /// Keys stated in this block that this importer does not read.
        ///
        /// Captured so that [`Config::warn_profile_advisories`] can warn about
        /// each one by name. A unit variant holds no map, so a stray key
        /// beside `"strategy": "none"` is not reported.
        #[serde(flatten, default, skip_serializing)]
        unknown: BTreeMap<String, UnknownField>,
    },
}

impl Default for Preamble {
    #[inline]
    fn default() -> Self {
        Self::None
    }
}

/// Describes whether the file has a header row, and how to find it.
///
/// This is independent of [`Preamble`]: a file may have metadata lines to
/// discard *and* no header row, or neither, or both.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Header {
    /// The first line after the preamble is the header row.
    Present,
    /// Scan forward from the first line *after* the preamble; the first line
    /// whose fields all match the configured column names (case-insensitive)
    /// is the header. Lines scanned before it are discarded.
    AutoDetect {
        /// Maximum number of lines to scan before giving up.
        ///
        /// Counted from the end of the preamble, not from the start of the
        /// file, so lines already discarded by [`Preamble`] do not consume the
        /// budget. Must be non-zero.
        max_scan_lines: u32,
    },
    /// There is no header row; columns are addressed by index.
    Absent,
}

impl Default for Header {
    #[inline]
    fn default() -> Self {
        Self::Present
    }
}

/// Describes how monetary amounts are represented in the CSV.
///
/// Some files use a single signed column; others use separate debit and credit
/// columns where both values are always positive.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "style", rename_all = "snake_case")]
pub enum AmountColumns {
    /// Single signed column: positive = credit (in), negative = debit (out).
    Single {
        /// The amount column.
        column: ColumnRef,
    },
    /// Separate columns; both always positive; exactly one populated per row.
    SplitDebitCredit {
        /// The debit (money out) column.
        debit_column: ColumnRef,
        /// The credit (money in) column.
        credit_column: ColumnRef,
    },
}

impl Default for AmountColumns {
    #[inline]
    fn default() -> Self {
        Self::Single {
            column: ColumnRef::Name("Amount".to_owned()),
        }
    }
}

/// One additional posting emitted per row, beyond the primary leg.
///
/// Exchange trade exports put both sides of a trade — and often a fee — in one
/// row. Each extra leg names its own account, amount column(s), and commodity.
///
/// A blank amount cell means the leg is absent for that row, which is the
/// normal shape of a fee column, and is not reported as a problem.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LegSpec {
    /// Account path this leg posts to, e.g. `"Expenses:Fees"`.
    pub account: String,
    /// Which column(s) hold this leg's amount.
    pub amount_columns: AmountColumns,
    /// Where this leg's commodity code comes from.
    pub commodity: CommoditySource,
    /// Negate the parsed amount, for exports printing a cost as a positive
    /// figure on both buys and sells.
    #[serde(default)]
    pub negate: bool,
    /// Keys stated on this leg that this importer does not read.
    ///
    /// Captured so that [`Config::warn_profile_advisories`] can warn about
    /// each one by name, prefixed `extra_legs[{index}].`.
    #[serde(flatten, default, skip_serializing)]
    pub(crate) unknown: BTreeMap<String, UnknownField>,
}

/// The type a metadata column's cells are read as.
///
/// The host holds the authoritative type for a key. A profile states what the
/// column contains; a cell that does not carry it is filed as text and the
/// host flags it against the key's registered type.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MetaColumnType {
    /// Free text. The default, and where every unparsable cell lands.
    #[default]
    Text,
    /// A decimal number, read with the profile's separators.
    Number,
    /// `true` or `false`, matched case-insensitively.
    Boolean,
    /// A calendar date, read with the profile's `date_format`.
    Date,
    /// An RFC 3339 instant.
    Timestamp,
    /// A decimal paired with the row's commodity.
    Amount,
    /// An account path, e.g. `"Assets:Bank:Savings"`.
    Account,
}

/// One column mapped onto a metadata key.
///
/// ```json
/// { "key": "payee",   "column": "Description" }
/// { "key": "invoice", "column": 7, "type": "number" }
/// ```
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MetadataColumn {
    /// The metadata key the cell is filed under. The host normalises it to
    /// lowercase and drops an entry whose key is not `[a-z][a-z0-9_-]*`.
    pub key: String,
    /// The column to read.
    pub column: ColumnRef,
    /// What the column contains. Defaults to text.
    #[serde(rename = "type", default)]
    pub ty: MetaColumnType,
}

/// The date formats a profile reads its date cells with, tried in order.
///
/// Deserializes from a single jiff `strptime` format string or from an array
/// of them. Some exports spell one month in full and abbreviate the rest
/// (`01 June 26`, `02 Feb 26`), and jiff's `%B` and `%b` each accept only one
/// spelling, so no single format reads every row:
///
/// ```json
/// { "date_format": "%d/%m/%Y" }
/// { "date_format": ["%d %b %y", "%d %B %y"] }
/// ```
///
/// `%b` also reads `Sept`, the one common English abbreviation with four
/// letters.
///
/// Serializes back to a bare string when it holds one format. An empty array
/// deserializes, and [`Config::validate`] rejects it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DateFormats(Vec<String>);

impl DateFormats {
    /// Returns the formats in the order they are tried.
    #[must_use = "returns the date formats in the order to try them"]
    #[inline]
    pub fn as_slice(&self) -> &[String] {
        &self.0
    }

    /// Parses `raw` with the first format that accepts it.
    ///
    /// # Arguments
    ///
    /// * `raw` - The cell text.
    ///
    /// # Returns
    ///
    /// The date the first matching format reads.
    ///
    /// # Errors
    ///
    /// Returns a description naming `raw` and, for each format tried, the
    /// reason it failed, when no format accepts the cell.
    #[inline]
    pub fn parse(&self, raw: &str) -> Result<jiff::civil::Date, String> {
        let cell = shorten_sept(raw);
        let mut failures: Vec<String> = Vec::with_capacity(self.0.len());
        for format in &self.0 {
            match jiff::civil::Date::strptime(format, cell.as_ref()) {
                Ok(parsed) => return Ok(parsed),
                Err(e) => failures.push(format!("\"{format}\": {e}")),
            }
        }
        Err(match failures.as_slice() {
            [] => format!("'{raw}' cannot be read: no date format is configured"),
            [only] => format!("'{raw}' does not match {only}"),
            _ => format!(
                "'{raw}' matches none of the date formats: {}",
                failures.join("; ")
            ),
        })
    }
}

/// Rewrites the month `Sept` as `Sep`, because jiff's `%b` reads exactly three
/// letters. `September` and every other cell come back unchanged.
fn shorten_sept(raw: &str) -> Cow<'_, str> {
    // ASCII lowercasing keeps every byte offset, so `at` also indexes `raw`.
    let Some(at) = raw.to_ascii_lowercase().find("sept") else {
        return Cow::Borrowed(raw);
    };
    let (before, rest) = raw.split_at(at);
    let (month, after) = rest.split_at("sept".len());
    if before.ends_with(char::is_alphabetic) || after.starts_with(char::is_alphabetic) {
        return Cow::Borrowed(raw);
    }
    Cow::Owned(format!(
        "{before}{}{after}",
        month.trim_end_matches(['t', 'T'])
    ))
}

impl From<&str> for DateFormats {
    #[inline]
    fn from(format: &str) -> Self {
        Self(vec![format.to_owned()])
    }
}

impl From<Vec<String>> for DateFormats {
    #[inline]
    fn from(formats: Vec<String>) -> Self {
        Self(formats)
    }
}

impl serde::Serialize for DateFormats {
    #[inline]
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match self.0.as_slice() {
            [only] => serializer.serialize_str(only),
            formats => formats.serialize(serializer),
        }
    }
}

/// Serde visitor accepting either one format string or an array of them.
struct DateFormatsVisitor;

impl<'de> serde::de::Visitor<'de> for DateFormatsVisitor {
    type Value = DateFormats;

    fn expecting(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("a date format string, or an array of date format strings")
    }

    fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
    where
        E: serde::de::Error,
    {
        Ok(DateFormats::from(value))
    }

    fn visit_seq<A>(self, seq: A) -> Result<Self::Value, A::Error>
    where
        A: serde::de::SeqAccess<'de>,
    {
        Vec::<String>::deserialize(serde::de::value::SeqAccessDeserializer::new(seq))
            .map(DateFormats)
    }
}

impl<'de> serde::Deserialize<'de> for DateFormats {
    #[inline]
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        deserializer.deserialize_any(DateFormatsVisitor)
    }
}

/// Full configuration for the CSV importer.
///
/// Supports configurable delimiters, date formats, amount representations,
/// preamble handling, and columns addressed either by header name or by
/// zero-based position (see [`ColumnRef`]) for bank-style CSV exports.
///
/// Not every syntactically valid combination is meaningful — addressing a
/// column by name in a file with no header row, for instance. [`Config::validate`]
/// rejects those without reading a file.
///
/// Construct using [`Config::default()`] and then set individual fields,
/// or deserialize from JSON.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Config {
    /// Account path this statement's rows post to, e.g. `"Assets:Bank:Checking"`.
    /// Stamped onto every emitted posting.
    pub account: String,
    /// Directory holding this account's statement files, relative to the
    /// host-preopened documents root (e.g. `"Assets/Bank/Checking"`).
    pub source_dir: String,
    /// Filename pattern selecting statement files in `source_dir`, supporting a
    /// single `*` wildcard (e.g. `"*.csv"`). Defaults to `"*"` (all files).
    #[serde(default = "default_source_glob")]
    pub source_glob: String,
    /// Whether the files cover overlapping periods, as successive
    /// full-history exports do. Defaults to `false`: every row of every file
    /// counts.
    ///
    /// When `true`, a row that several files hold counts as often as it does
    /// in the file that repeats it most. Two rows are the same when they agree
    /// on date, description, reference and every posting's account and amount.
    /// Each file must list all the rows of every day it covers. Otherwise two
    /// equal purchases on a day split between files count as one.
    #[serde(default)]
    pub files_overlap: bool,
    /// How to skip over metadata lines before the data begins.
    #[serde(default)]
    pub preamble: Preamble,
    /// Whether the file has a header row, and how to locate it.
    #[serde(default)]
    pub header: Header,
    /// The field delimiter character.
    #[serde(default = "default_delimiter")]
    pub delimiter: char,
    /// The column containing the transaction date.
    ///
    /// A row whose date cell is blank, or which is too short to reach the
    /// column, states no date. That row is skipped with a warning and the rest
    /// of the file still imports.
    #[serde(default = "default_date_column")]
    pub date_column: ColumnRef,
    /// The date format (jiff `strptime` syntax, e.g. `"%Y-%m-%d"`), or an
    /// array of them tried in order until one parses (see [`DateFormats`]).
    /// Date-typed metadata columns read with the same formats.
    ///
    /// Each format must consume the whole cell, so it has to match the value in
    /// both directions. A column carrying a datetime is read by naming the time
    /// directives too: `"%Y-%m-%d %H:%M:%S"` reads `2025-03-15 00:00:00` as
    /// `2025-03-15`, discarding the time.
    #[serde(default = "default_date_format")]
    pub date_format: DateFormats,
    /// Which column(s) hold the monetary amount.
    #[serde(default)]
    pub amount_columns: AmountColumns,
    /// Columns mapped onto metadata keys, in the order stated.
    ///
    /// Any column can carry any key: the payee is one entry among others
    /// rather than a field of its own.
    #[serde(default)]
    pub metadata_columns: Vec<MetadataColumn>,
    /// Optional column for the free-text description.
    pub description_column: Option<ColumnRef>,
    /// Optional column for an institution-supplied reference number.
    pub reference_column: Option<ColumnRef>,
    /// Optional column for the running balance after each transaction.
    pub balance_column: Option<ColumnRef>,
    /// Where each row's commodity code comes from. Required — [`Config::validate`]
    /// rejects a profile without one.
    #[serde(default)]
    pub commodity: Option<CommoditySource>,
    /// The character used as the decimal separator in numeric fields.
    #[serde(default = "default_decimal_separator")]
    pub decimal_separator: char,
    /// Optional thousands-separator character to strip from numeric fields.
    pub thousands_separator: Option<char>,
    /// Additional postings emitted per row, beyond the primary leg. Empty for
    /// single-account statements, which is every bank export.
    #[serde(default)]
    pub extra_legs: Vec<LegSpec>,
    /// Renames applied to every commodity code the importer resolves — a
    /// fixed code, a commodity column cell, or a denomination stated on a
    /// numeric cell. Empty when the file's spellings are the ledger's.
    #[serde(default)]
    pub commodity_aliases: Vec<bc_sdk::CommodityAlias>,
    /// Top-level keys the profile states and this importer does not read.
    ///
    /// Captured rather than dropped so that [`Config::validate`] can warn about
    /// each one: serde ignores an unknown key silently, which would let a
    /// profile written against an older version import with a field quietly
    /// doing nothing. Nested blocks hold their own map.
    #[serde(flatten, default, skip_serializing)]
    pub(crate) unknown: BTreeMap<String, UnknownField>,
}

/// A profile key this importer does not know.
///
/// Deserializes any value and keeps none of it: the key name is the map key,
/// and that is all a warning needs. Retaining the value would mean carrying a
/// self-describing value type into the WASM build for a string nothing reads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct UnknownField;

impl<'de> serde::Deserialize<'de> for UnknownField {
    #[inline]
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        serde::de::IgnoredAny::deserialize(deserializer).map(|_ignored| Self)
    }
}

/// Returns the warning text for a profile key this importer does not know.
///
/// A key a previous version accepted gets a message naming its replacement: a
/// profile carrying one was written against a version where it worked, and its
/// author needs the migration rather than the observation.
///
/// # Arguments
///
/// * `key` - The unrecognised key as the profile spelled it.
///
/// # Returns
///
/// The warning text.
fn unknown_key_warning(key: &str) -> String {
    match key {
        "payee_column" => "payee_column is retired and is ignored. The payee is now one \
             metadata key among others: replace it with \
             {\"metadata_columns\":[{\"key\":\"payee\",\"column\":\"Payee\"}]}, naming the \
             same column."
            .to_owned(),
        other => format!(
            "{other} is not a key this importer reads, and is ignored. Check it for a typo \
             against the profile's documented fields."
        ),
    }
}

/// Emits one warning per key in `unknown`, each named with `prefix` in front.
///
/// The prefixed name is what [`unknown_key_warning`] sees, so a nested key
/// (`extra_legs[0].payee_column`) can only take its generic arm: the
/// retired-key message describes the top-level field alone.
///
/// # Arguments
///
/// * `prefix` - Empty for a top-level key, else the path to the block the
///   key sits in, e.g. `"extra_legs[0]."`.
/// * `unknown` - The captured keys.
fn warn_unknown_keys_in(prefix: &str, unknown: &BTreeMap<String, UnknownField>) {
    for key in unknown.keys() {
        let path = format!("{prefix}{key}");
        bc_sdk::warn!(
            "unknown csv profile key";
            key = path,
            detail = unknown_key_warning(&path)
        );
    }
}

/// Returns the default field delimiter.
#[inline]
fn default_delimiter() -> char {
    ','
}

/// Default source glob: match every file in the source directory.
#[inline]
fn default_source_glob() -> String {
    "*".to_owned()
}

/// Returns the default date column reference.
#[inline]
fn default_date_column() -> ColumnRef {
    ColumnRef::Name("Date".to_owned())
}

/// Returns the default date format.
#[inline]
fn default_date_format() -> DateFormats {
    DateFormats::from("%Y-%m-%d")
}

/// Returns the default decimal separator character.
#[inline]
fn default_decimal_separator() -> char {
    '.'
}

impl Default for Config {
    #[inline]
    fn default() -> Self {
        Self {
            account: String::new(),
            source_dir: String::new(),
            source_glob: default_source_glob(),
            files_overlap: false,
            preamble: Preamble::default(),
            header: Header::default(),
            delimiter: default_delimiter(),
            date_column: default_date_column(),
            date_format: default_date_format(),
            amount_columns: AmountColumns::default(),
            metadata_columns: Vec::new(),
            description_column: None,
            reference_column: None,
            balance_column: None,
            commodity: Some(CommoditySource::Fixed {
                code: "AUD".to_owned(),
            }),
            decimal_separator: default_decimal_separator(),
            thousands_separator: None,
            extra_legs: Vec::new(),
            commodity_aliases: Vec::new(),
            unknown: BTreeMap::new(),
        }
    }
}

impl Config {
    /// Returns an amount-columns-and-commodity reference group, field names
    /// prefixed for the caller's context.
    ///
    /// Shared by [`Self::required_column_refs`], [`Self::leg_column_refs`],
    /// and [`Self::extra_leg_column_refs`], each of which supplies its own
    /// `amount_columns` and `commodity` — the primary leg's fields for the
    /// first two, one extra leg's for the third — and its own field-name
    /// prefix (empty for the primary leg, `extra_legs[{index}].` for an
    /// extra one).
    ///
    /// # Arguments
    ///
    /// * `prefix` - Prepended to every field name, e.g. `"extra_legs[0]."`.
    /// * `amount_columns` - The amount column(s) to describe.
    /// * `commodity` - The commodity source to describe, when column-sourced.
    ///
    /// # Returns
    ///
    /// A `Vec` of `(field name, reference)` pairs.
    #[inline]
    fn amount_and_commodity_refs<'config>(
        prefix: &str,
        amount_columns: &'config AmountColumns,
        commodity: Option<&'config CommoditySource>,
    ) -> Vec<(Cow<'static, str>, &'config ColumnRef)> {
        let mut refs: Vec<(Cow<'static, str>, &ColumnRef)> = Vec::new();
        match *amount_columns {
            AmountColumns::Single { ref column } => {
                refs.push((Cow::Owned(format!("{prefix}amount_columns.column")), column));
            }
            AmountColumns::SplitDebitCredit {
                ref debit_column,
                ref credit_column,
            } => {
                refs.push((
                    Cow::Owned(format!("{prefix}amount_columns.debit_column")),
                    debit_column,
                ));
                refs.push((
                    Cow::Owned(format!("{prefix}amount_columns.credit_column")),
                    credit_column,
                ));
            }
        }
        if let Some(CommoditySource::Column { column }) = commodity {
            refs.push((Cow::Owned(format!("{prefix}commodity.column")), column));
        }
        refs
    }

    /// Returns the column references that must resolve for any import, paired
    /// with their config field names.
    ///
    /// These are the date column, the amount column(s), and — when the
    /// commodity is column-sourced — the commodity column: the ones without
    /// which a row cannot become a posting.
    ///
    /// # Returns
    ///
    /// A `Vec` of `(field name, reference)` pairs.
    #[must_use = "returns the columns every import must resolve; checks nothing"]
    #[inline]
    pub fn required_column_refs(&self) -> Vec<(Cow<'static, str>, &ColumnRef)> {
        let mut refs: Vec<(Cow<'static, str>, &ColumnRef)> =
            vec![(Cow::Borrowed("date_column"), &self.date_column)];
        refs.extend(Self::amount_and_commodity_refs(
            "",
            &self.amount_columns,
            self.commodity.as_ref(),
        ));
        refs
    }

    /// Returns the column references describing the transaction as a whole,
    /// paired with their config field names.
    ///
    /// These name one value per row however many postings the row produces, so
    /// they form their own distinctness group. Metadata mappings are not among
    /// them — see [`Self::metadata_column_refs`].
    ///
    /// # Returns
    ///
    /// A `Vec` of `(field name, reference)` pairs for whichever are configured.
    #[must_use = "returns the transaction-level column references; checks nothing"]
    #[inline]
    pub fn transaction_column_refs(&self) -> Vec<(Cow<'static, str>, &ColumnRef)> {
        let mut refs: Vec<(Cow<'static, str>, &ColumnRef)> =
            vec![(Cow::Borrowed("date_column"), &self.date_column)];
        for (field, maybe_ref) in [
            ("description_column", &self.description_column),
            ("reference_column", &self.reference_column),
        ] {
            if let Some(column) = maybe_ref.as_ref() {
                refs.push((Cow::Borrowed(field), column));
            }
        }
        refs
    }

    /// Returns the column references of the metadata mappings, paired with
    /// their config field names.
    ///
    /// These belong to no distinctness group. A structural field reading the
    /// same cell as another structural field means one of the two is
    /// misconfigured; a metadata mapping only annotates, so any number of keys
    /// may quote one cell, and a key may quote the cell a structural field
    /// already reads — a bank statement carrying one narrative column wants it
    /// as both the description and the payee.
    ///
    /// They still take part in header resolution through
    /// [`Self::column_refs`], because a mapping naming a header the file does
    /// not carry is a profile that does not match the file.
    ///
    /// # Returns
    ///
    /// A `Vec` of `(field name, reference)` pairs, one per mapping.
    #[must_use = "returns the metadata column references; checks nothing"]
    #[inline]
    pub fn metadata_column_refs(&self) -> Vec<(Cow<'static, str>, &ColumnRef)> {
        self.metadata_columns
            .iter()
            .enumerate()
            .map(|(index, mapping)| {
                (
                    Cow::Owned(format!("metadata_columns[{index}].column")),
                    &mapping.column,
                )
            })
            .collect()
    }

    /// Returns the primary leg's column references, paired with their config
    /// field names.
    ///
    /// A leg's references must be distinct from each other and from the
    /// transaction-level group, but two *different* legs may share a column —
    /// a fee leg and a total leg legitimately read one quote-currency column.
    ///
    /// # Returns
    ///
    /// A `Vec` of `(field name, reference)` pairs.
    #[must_use = "returns the primary leg's column references; checks nothing"]
    #[inline]
    pub fn leg_column_refs(&self) -> Vec<(Cow<'static, str>, &ColumnRef)> {
        let mut refs =
            Self::amount_and_commodity_refs("", &self.amount_columns, self.commodity.as_ref());
        if let Some(column) = self.balance_column.as_ref() {
            refs.push((Cow::Borrowed("balance_column"), column));
        }
        refs
    }

    /// Returns one extra leg's column references, paired with their config
    /// field names.
    ///
    /// # Arguments
    ///
    /// * `index` - The leg's position in [`Config::extra_legs`], used to build
    ///   field names a profile author can locate.
    ///
    /// # Returns
    ///
    /// A `Vec` of `(field name, reference)` pairs, empty when `index` is out
    /// of range.
    #[must_use = "returns the extra leg's column references, empty if out of range"]
    #[inline]
    pub fn extra_leg_column_refs(&self, index: usize) -> Vec<(Cow<'static, str>, &ColumnRef)> {
        let Some(leg) = self.extra_legs.get(index) else {
            return Vec::new();
        };
        Self::amount_and_commodity_refs(
            &format!("extra_legs[{index}]."),
            &leg.amount_columns,
            Some(&leg.commodity),
        )
    }

    /// Returns every configured column reference, paired with its config field
    /// name.
    ///
    /// The union of [`Self::transaction_column_refs`],
    /// [`Self::metadata_column_refs`], [`Self::leg_column_refs`] and every
    /// extra leg's [`Self::extra_leg_column_refs`], used where the grouping
    /// does not matter — the headerless check, for instance, which rejects a
    /// name wherever it appears.
    ///
    /// # Returns
    ///
    /// A `Vec` of `(field name, reference)` pairs.
    #[must_use = "returns every configured column reference; checks nothing"]
    #[inline]
    pub fn column_refs(&self) -> Vec<(Cow<'static, str>, &ColumnRef)> {
        let mut refs = self.transaction_column_refs();
        refs.extend(self.metadata_column_refs());
        refs.extend(self.leg_column_refs());
        for index in 0..self.extra_legs.len() {
            refs.extend(self.extra_leg_column_refs(index));
        }
        refs
    }

    /// Applies [`Self::commodity_aliases`] to one code on one row date.
    ///
    /// # Arguments
    ///
    /// * `code` - The code as resolved from the profile or the file.
    /// * `on` - The row's date.
    ///
    /// # Returns
    ///
    /// The aliased code, or `code` itself when no entry applies. An entry
    /// whose `since` does not parse is skipped here; [`Self::validate`]
    /// rejects it before any row is read.
    #[must_use = "returns the aliased code; `code` itself is not modified"]
    #[inline]
    pub fn alias<'a>(&'a self, code: &'a str, on: jiff::civil::Date) -> &'a str {
        let on = bc_sdk::Date::new(
            on.year().into(),
            on.month().unsigned_abs(),
            on.day().unsigned_abs(),
        );
        bc_sdk::alias::resolve(&self.commodity_aliases, code, &on)
    }

    /// Warns about each profile key this importer does not read, wherever it
    /// sits: at the top level, inside `preamble`, or on an `extra_legs` or
    /// `commodity_aliases` entry, and about an alias that maps a code to
    /// itself.
    ///
    /// A key nothing reads leaves a usable profile, so this warns where
    /// [`Self::validate`] would reject.
    ///
    /// It sits outside `validate` because `Importer::import` calls `validate`
    /// again after the host has already called `Importer::validate`. Emitting
    /// from inside would report every stray key twice per import.
    #[inline]
    pub(crate) fn warn_profile_advisories(&self) {
        warn_unknown_keys_in("", &self.unknown);
        if let Preamble::SkipLines { ref unknown, .. } = self.preamble {
            warn_unknown_keys_in("preamble.", unknown);
        }
        for (index, leg) in self.extra_legs.iter().enumerate() {
            warn_unknown_keys_in(&format!("extra_legs[{index}]."), &leg.unknown);
        }
        bc_sdk::alias::warn_advisories(&self.commodity_aliases);
    }

    /// Returns the column names required to identify the CSV header row.
    ///
    /// Used by [`Header::AutoDetect`] to locate the header line. Index-based
    /// references contribute no name and are omitted; [`Config::validate`]
    /// rejects the configurations where that would leave nothing to match on.
    ///
    /// # Returns
    ///
    /// A `Vec` of column name string slices.
    #[must_use = "returns the header names to look for when detecting the header"]
    #[inline]
    pub fn required_column_names(&self) -> Vec<&str> {
        self.required_column_refs()
            .into_iter()
            .filter_map(|(_, column)| column.as_name())
            .collect()
    }

    /// Checks the configuration for internal coherence.
    ///
    /// This inspects the configuration only; it reads no files. Problems that
    /// depend on file contents — an index past the end of a row, for instance —
    /// remain parse-time errors.
    ///
    /// All violations are reported together rather than one per call, because
    /// a headerless profile converted from a name-based one typically has
    /// several at once.
    ///
    /// A key this importer does not read is accepted here.
    /// [`Self::warn_profile_advisories`] reports it separately, because ignoring one
    /// can still change what a row carries: a profile setting the retired
    /// `payee_column` imports every transaction with no payee.
    ///
    /// # Returns
    ///
    /// `Ok(())` when the configuration is coherent.
    ///
    /// # Errors
    ///
    /// Returns [`bc_sdk::ImportError::InvalidConfig`] listing every violation:
    /// - an empty `date_format` array, which leaves no format to read a date
    ///   with;
    /// - no commodity configured, or a fixed commodity whose code is blank, so
    ///   rows would have no commodity to post in;
    /// - a name-based column reference when the file has no header row;
    /// - an index-based required column (including a column-sourced commodity)
    ///   under [`Header::AutoDetect`], which matches the header line against
    ///   column names;
    /// - [`Header::AutoDetect`] with `max_scan_lines` of zero, which can never
    ///   find a header;
    /// - two configuration fields within the same distinctness group
    ///   addressing the same column.
    #[inline]
    pub fn validate(&self) -> Result<(), bc_sdk::ImportError> {
        let mut problems: Vec<String> = Vec::new();

        match self.commodity {
            None => problems.push(
                "commodity is not set, so rows have no commodity to post in. Set it to a \
                 code (\"AUD\"), or to {\"source\":\"column\",\"column\":\"Coin\"} when each \
                 row names its own."
                    .to_owned(),
            ),
            Some(CommoditySource::Fixed { ref code }) if code.trim().is_empty() => problems.push(
                "commodity names an empty code, so every row would post in no commodity. \
                 Give a code (\"AUD\"), or use {\"source\":\"column\",\"column\":\"Coin\"} \
                 when each row names its own."
                    .to_owned(),
            ),
            Some(_) => {}
        }

        if self.date_format.as_slice().is_empty() {
            problems.push(
                "date_format is an empty array, so no date can be read. Give one format \
                 (\"%Y-%m-%d\"), or several to try in order."
                    .to_owned(),
            );
        }

        for (index, mapping) in self.metadata_columns.iter().enumerate() {
            if mapping.key.trim().is_empty() {
                problems.push(format!(
                    "metadata_columns[{index}].key is empty, so the column has nothing to \
                     be filed under."
                ));
            }
        }

        for (index, leg) in self.extra_legs.iter().enumerate() {
            if matches!(leg.commodity, CommoditySource::Fixed { ref code } if code.trim().is_empty())
            {
                problems.push(format!(
                    "extra_legs[{index}].commodity names an empty code, so this leg would \
                     post in no commodity."
                ));
            }
        }

        problems.extend(bc_sdk::alias::problems(&self.commodity_aliases));

        /// Records the fields sharing a column within one distinctness group.
        fn collect_duplicates(
            group: &[(Cow<'static, str>, &ColumnRef)],
            problems: &mut Vec<String>,
        ) {
            let mut by_column: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for &(ref field, column) in group {
                by_column
                    .entry(column.dedup_key())
                    .or_default()
                    .push(field.clone().into_owned());
            }
            for (_, fields) in by_column.iter().filter(|&(_, g)| g.len() > 1) {
                problems.push(format!(
                    "these fields all address the same column: {}. \
                     Each column reference must denote a distinct column.",
                    fields.join(", ")
                ));
            }
        }

        // Each leg forms its own distinctness group with the transaction-level
        // fields; legs are deliberately never compared against each other. Two
        // legs sharing a column is a real profile shape — a fee leg and a total
        // leg read one quote-currency column, and a two-sided transfer reads one
        // amount column with `negate` set on the far side.
        let mut transaction_and_primary = self.transaction_column_refs();
        transaction_and_primary.extend(self.leg_column_refs());
        collect_duplicates(&transaction_and_primary, &mut problems);

        for index in 0..self.extra_legs.len() {
            let mut group = self.transaction_column_refs();
            group.extend(self.extra_leg_column_refs(index));
            collect_duplicates(&group, &mut problems);
        }

        match self.header {
            Header::Absent => {
                let named: Vec<String> = self
                    .column_refs()
                    .into_iter()
                    .filter(|&(_, column)| column.as_name().is_some())
                    .map(|(field, _)| field.into_owned())
                    .collect();
                if !named.is_empty() {
                    problems.push(format!(
                        "header.kind is \"absent\", so there are no column names to match, \
                         but these fields are addressed by name: {}. \
                         Use zero-based integer indices instead.",
                        named.join(", ")
                    ));
                }
            }
            Header::AutoDetect { max_scan_lines } => {
                if max_scan_lines == 0 {
                    problems.push(
                        "header.kind is \"auto_detect\" with max_scan_lines of 0, so no line \
                         is ever examined and the header can never be found. Raise it, or \
                         use a different header.kind."
                            .to_owned(),
                    );
                }

                let positional: Vec<String> = self
                    .required_column_refs()
                    .into_iter()
                    .filter(|&(_, column)| column.as_name().is_none())
                    .map(|(field, _)| field.into_owned())
                    .collect();
                if !positional.is_empty() {
                    problems.push(format!(
                        "header.kind is \"auto_detect\", which finds the header by matching \
                         column names, but these required fields are addressed by index: {}. \
                         Name them, or use a different header.kind.",
                        positional.join(", ")
                    ));
                }
            }
            Header::Present => {}
        }

        if problems.is_empty() {
            Ok(())
        } else {
            Err(bc_sdk::ImportError::InvalidConfig(problems.join("; ")))
        }
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    /// The minimum JSON `validate` accepts: `account` and `source_dir` have
    /// no default, and `commodity` is required by `validate` even though it
    /// deserializes to `None` when absent.
    fn base_profile_json() -> serde_json::Value {
        serde_json::json!({
            "account": "Assets:Bank:Checking",
            "source_dir": "Assets/Bank/Checking",
            "commodity": "AUD",
        })
    }

    #[test]
    fn unknown_keys_are_captured_and_do_not_block_the_profile() {
        // Serde ignores an unknown key silently, so a profile written against
        // an older version imports with a field quietly doing nothing. The keys
        // are captured here and warned about in `validate`.
        let mut json = base_profile_json();
        let object = json.as_object_mut().expect("a JSON object");
        object.insert("payee_column".to_owned(), serde_json::json!("Payee"));
        object.insert("narrative_column".to_owned(), serde_json::json!("Details"));

        let cfg: Config = serde_json::from_value(json).expect("deserialize");

        assert_eq!(
            cfg.unknown.keys().map(String::as_str).collect::<Vec<_>>(),
            vec!["narrative_column", "payee_column"],
            "both stray keys are captured, in sorted order"
        );
        cfg.validate()
            .expect("a stray key informs; it does not gatekeep");
    }

    #[test]
    fn a_stray_key_in_a_preamble_block_is_captured() {
        let mut json = base_profile_json();
        json.as_object_mut().expect("a JSON object").insert(
            "preamble".to_owned(),
            serde_json::json!({"strategy": "skip_lines", "lines": 2, "line": 3}),
        );

        let cfg: Config = serde_json::from_value(json).expect("deserialize");

        let Preamble::SkipLines { lines, ref unknown } = cfg.preamble else {
            panic!("skip_lines was stated: {:?}", cfg.preamble);
        };
        assert_eq!(lines, 2);
        assert_eq!(
            unknown.keys().map(String::as_str).collect::<Vec<_>>(),
            vec!["line"]
        );
        cfg.validate()
            .expect("a stray nested key informs; it does not gatekeep");
    }

    #[test]
    fn a_stray_key_in_an_extra_leg_is_captured() {
        let mut json = base_profile_json();
        json.as_object_mut().expect("a JSON object").insert(
            "extra_legs".to_owned(),
            serde_json::json!([{
                "account": "Expenses:Fees",
                "amount_columns": {"style": "single", "column": "Fee"},
                "commodity": "AUD",
                "comodity": "AUD"
            }]),
        );

        let cfg: Config = serde_json::from_value(json).expect("deserialize");

        assert_eq!(
            cfg.extra_legs[0]
                .unknown
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            vec!["comodity"]
        );
        cfg.validate()
            .expect("a stray nested key informs; it does not gatekeep");
    }

    #[test]
    fn a_nested_stray_key_never_gets_the_retired_key_message() {
        // The retired-key arm matches the bare top-level spelling only. A
        // nested key arrives prefixed, so it can only take the generic arm.
        let warning = unknown_key_warning("extra_legs[0].payee_column");
        assert!(
            warning.contains("extra_legs[0].payee_column is not a key"),
            "generic message for a nested key: {warning}"
        );
    }

    #[test]
    fn known_keys_still_deserialize_through_the_flattened_catch_all() {
        // Flattening routes every field through serde's content buffer, so the
        // defaults and the typed fields must be checked to still work.
        let cfg: Config = serde_json::from_value(base_profile_json()).expect("deserialize");

        assert!(cfg.unknown.is_empty(), "nothing stray in a clean profile");
        assert_eq!(cfg.account, "Assets:Bank:Checking");
        assert_eq!(cfg.delimiter, ',', "a defaulted field still fills in");
        assert_eq!(cfg.date_column, ColumnRef::Name("Date".to_owned()));
        assert_eq!(cfg.source_glob, "*");
    }

    #[test]
    fn a_fully_populated_profile_deserializes_through_the_flattened_catch_all() {
        // Flattening routes every field through serde's content buffer, which
        // is where `deserialize_any` semantics can differ from a direct
        // deserializer. `known_keys_still_deserialize_through_the_flattened_catch_all`
        // only exercises defaults plus a bare string and a bare integer; this
        // covers a `char` field, an index-form `ColumnRef`, an
        // internally-tagged nested struct (`header`, `preamble`, and
        // `commodity`'s tagged form), `amount_columns`, and `extra_legs`.
        let json = serde_json::json!({
            "account": "Assets:Bank:Checking",
            "source_dir": "Assets/Bank/Checking",
            "source_glob": "*.csv",
            "preamble": {"strategy": "skip_lines", "lines": 2},
            "header": {"kind": "auto_detect", "max_scan_lines": 5},
            "delimiter": ";",
            "date_column": 3,
            "date_format": "%d/%m/%Y",
            "amount_columns": {
                "style": "split_debit_credit",
                "debit_column": "Debit",
                "credit_column": "Credit"
            },
            "metadata_columns": [
                {"key": "payee", "column": "Description", "type": "text"}
            ],
            "description_column": "Description",
            "reference_column": "Reference",
            "balance_column": "Balance",
            "commodity": {"source": "fixed", "code": "AUD"},
            "decimal_separator": ",",
            "thousands_separator": ".",
            "extra_legs": [
                {
                    "account": "Expenses:Fees",
                    "amount_columns": {"style": "single", "column": "Fee"},
                    "commodity": {"source": "fixed", "code": "AUD"},
                    "negate": true
                }
            ],
            "commodity_aliases": [
                {"from": "$", "to": "AUD"},
                {"from": "FOO", "to": "BAR", "since": "2024-01-01"}
            ]
        });

        let cfg: Config = serde_json::from_value(json).expect("deserialize");

        assert!(cfg.unknown.is_empty(), "nothing stray in a clean profile");
        assert_eq!(cfg.account, "Assets:Bank:Checking");
        assert_eq!(cfg.source_dir, "Assets/Bank/Checking");
        assert_eq!(cfg.source_glob, "*.csv");
        assert_eq!(
            cfg.preamble,
            Preamble::SkipLines {
                lines: 2,
                unknown: BTreeMap::new()
            }
        );
        assert_eq!(cfg.header, Header::AutoDetect { max_scan_lines: 5 });
        assert_eq!(cfg.delimiter, ';');
        assert_eq!(cfg.date_column, ColumnRef::Index(3));
        assert_eq!(cfg.date_format, DateFormats::from("%d/%m/%Y"));
        assert_eq!(
            cfg.amount_columns,
            AmountColumns::SplitDebitCredit {
                debit_column: ColumnRef::Name("Debit".to_owned()),
                credit_column: ColumnRef::Name("Credit".to_owned()),
            }
        );
        assert_eq!(
            cfg.metadata_columns,
            vec![MetadataColumn {
                key: "payee".to_owned(),
                column: ColumnRef::Name("Description".to_owned()),
                ty: MetaColumnType::Text,
            }]
        );
        assert_eq!(
            cfg.description_column,
            Some(ColumnRef::Name("Description".to_owned()))
        );
        assert_eq!(
            cfg.reference_column,
            Some(ColumnRef::Name("Reference".to_owned()))
        );
        assert_eq!(
            cfg.balance_column,
            Some(ColumnRef::Name("Balance".to_owned()))
        );
        assert_eq!(
            cfg.commodity,
            Some(CommoditySource::Fixed {
                code: "AUD".to_owned()
            })
        );
        assert_eq!(cfg.decimal_separator, ',');
        assert_eq!(cfg.thousands_separator, Some('.'));
        assert_eq!(
            cfg.extra_legs,
            vec![LegSpec {
                account: "Expenses:Fees".to_owned(),
                amount_columns: AmountColumns::Single {
                    column: ColumnRef::Name("Fee".to_owned()),
                },
                commodity: CommoditySource::Fixed {
                    code: "AUD".to_owned()
                },
                negate: true,
                unknown: BTreeMap::new(),
            }]
        );
        assert!(cfg.extra_legs[0].unknown.is_empty());
        assert_eq!(
            cfg.commodity_aliases,
            vec![
                alias_entry("$", "AUD", None),
                alias_entry("FOO", "BAR", Some("2024-01-01")),
            ]
        );
    }

    /// Builds a commodity alias entry; the SDK type is `#[non_exhaustive]`.
    fn alias_entry(from: &str, to: &str, since: Option<&str>) -> bc_sdk::CommodityAlias {
        serde_json::from_value(serde_json::json!({ "from": from, "to": to, "since": since }))
            .expect("alias deserialises")
    }

    /// A profile with the given alias entries and nothing else of note.
    fn aliased(entries: &[(&str, &str, Option<&str>)]) -> Config {
        Config {
            commodity_aliases: entries
                .iter()
                .map(|&(from, to, since)| alias_entry(from, to, since))
                .collect(),
            ..Config::default()
        }
    }

    #[test]
    fn alias_leaves_an_unmapped_code_alone() {
        let cfg = aliased(&[("$", "AUD", None)]);
        assert_eq!(cfg.alias("BTC", date(2025, 1, 1)), "BTC");
    }

    #[test]
    fn alias_maps_an_undated_entry_on_every_date() {
        let cfg = aliased(&[("$", "AUD", None)]);
        assert_eq!(cfg.alias("$", date(1990, 1, 1)), "AUD");
        assert_eq!(cfg.alias("$", date(2030, 1, 1)), "AUD");
    }

    #[test]
    fn alias_picks_the_latest_dated_entry_at_or_before_the_row() {
        let cfg = aliased(&[
            ("FOO", "BAR", Some("2024-01-01")),
            ("FOO", "BAZ", Some("2025-06-01")),
        ]);
        assert_eq!(cfg.alias("FOO", date(2023, 12, 31)), "FOO");
        assert_eq!(
            cfg.alias("FOO", date(2024, 1, 1)),
            "BAR",
            "since is inclusive"
        );
        assert_eq!(cfg.alias("FOO", date(2025, 5, 31)), "BAR");
        assert_eq!(cfg.alias("FOO", date(2025, 6, 1)), "BAZ");
    }

    #[test]
    fn alias_without_since_ranks_below_a_dated_match() {
        let cfg = aliased(&[("FOO", "OLD", None), ("FOO", "NEW", Some("2024-01-01"))]);
        assert_eq!(cfg.alias("FOO", date(2023, 1, 1)), "OLD");
        assert_eq!(cfg.alias("FOO", date(2024, 1, 1)), "NEW");
    }

    #[test]
    fn alias_does_not_chain() {
        let cfg = aliased(&[("A", "B", None), ("B", "C", None)]);
        assert_eq!(cfg.alias("A", date(2025, 1, 1)), "B");
    }

    #[rstest]
    #[case("", "AUD", None, "commodity_aliases[0].from is empty")]
    #[case("$", "", None, "commodity_aliases[0].to is empty")]
    #[case("$", "AUD", Some("01/02/2024"), "commodity_aliases[0].since")]
    fn validate_rejects_a_malformed_alias(
        #[case] from: &str,
        #[case] to: &str,
        #[case] since: Option<&str>,
        #[case] expected: &str,
    ) {
        let err = aliased(&[(from, to, since)])
            .validate()
            .expect_err("rejected");
        assert!(err.to_string().contains(expected), "{err}");
    }

    #[test]
    fn validate_rejects_two_aliases_for_one_code_from_the_same_date() {
        let err = aliased(&[("FOO", "BAR", None), ("FOO", "BAZ", None)])
            .validate()
            .expect_err("rejected");
        assert!(
            err.to_string()
                .contains("commodity_aliases[0] and commodity_aliases[1] both map \"FOO\""),
            "{err}"
        );
    }

    /// A `since` that will not parse is already reported; it must not also
    /// read as "undated" and collide with an entry that really is.
    #[test]
    fn validate_does_not_pair_a_malformed_since_with_an_undated_alias() {
        let err = aliased(&[("FOO", "BAR", Some("01/02/2024")), ("FOO", "BAZ", None)])
            .validate()
            .expect_err("rejected");
        let text = err.to_string();
        assert!(text.contains("commodity_aliases[0].since"), "{text}");
        assert!(!text.contains("from the same date"), "{text}");
    }

    #[test]
    fn validate_accepts_two_aliases_for_one_code_from_different_dates() {
        aliased(&[("FOO", "BAR", None), ("FOO", "BAZ", Some("2024-01-01"))])
            .validate()
            .expect("distinct dates are a timeline, not a conflict");
    }

    #[test]
    fn validate_accepts_an_identity_alias() {
        aliased(&[("AUD", "AUD", None)])
            .validate()
            .expect("an identity alias is advisory only");
    }

    #[test]
    fn a_stray_key_in_a_commodity_alias_is_captured() {
        let mut json = base_profile_json();
        json.as_object_mut().expect("a JSON object").insert(
            "commodity_aliases".to_owned(),
            serde_json::json!([{"from": "$", "to": "AUD", "until": "2024-12-31"}]),
        );

        let cfg: Config = serde_json::from_value(json).expect("deserialize");

        assert_eq!(
            cfg.commodity_aliases[0]
                .extra
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            vec!["until"]
        );
        cfg.validate()
            .expect("a stray nested key informs; it does not gatekeep");
    }

    #[test]
    fn a_retired_key_warns_with_its_replacement() {
        let warning = unknown_key_warning("payee_column");
        assert!(
            warning.contains("payee_column") && warning.contains("metadata_columns"),
            "should name the replacement: {warning}"
        );
    }

    #[test]
    fn an_unrecognised_key_warns_by_name() {
        let warning = unknown_key_warning("narrative_column");
        assert!(
            warning.contains("narrative_column"),
            "should name the key: {warning}"
        );
    }

    #[test]
    fn captured_keys_do_not_survive_reserialization() {
        let mut json = base_profile_json();
        json.as_object_mut()
            .expect("a JSON object")
            .insert("payee_column".to_owned(), serde_json::json!("Payee"));
        let cfg: Config = serde_json::from_value(json).expect("deserialize");

        let round_tripped = serde_json::to_string(&cfg).expect("serialize");

        assert!(
            !round_tripped.contains("payee_column"),
            "a stray key is not written back out: {round_tripped}"
        );
    }

    #[test]
    fn validate_rejects_a_metadata_column_with_no_key() {
        let cfg = Config {
            metadata_columns: vec![MetadataColumn {
                key: String::new(),
                column: ColumnRef::Name("Payee".to_owned()),
                ty: MetaColumnType::Text,
            }],
            ..Config::default()
        };
        let msg = cfg
            .validate()
            .expect_err("a column with no key is filed nowhere")
            .to_string();
        assert!(
            msg.contains("metadata_columns[0].key"),
            "should name the offending mapping: {msg}"
        );
    }

    #[test]
    fn a_metadata_column_defaults_to_text() {
        let mapping: MetadataColumn =
            serde_json::from_str(r#"{"key":"payee","column":"Payee"}"#).expect("valid mapping");
        assert_eq!(mapping.ty, MetaColumnType::Text);
        assert_eq!(mapping.column, ColumnRef::Name("Payee".to_owned()));
    }

    #[test]
    fn a_metadata_column_reads_its_stated_type() {
        let mapping: MetadataColumn =
            serde_json::from_str(r#"{"key":"invoice","column":7,"type":"number"}"#)
                .expect("valid mapping");
        assert_eq!(mapping.ty, MetaColumnType::Number);
        assert_eq!(mapping.column, ColumnRef::Index(7));
    }

    #[test]
    fn validate_accepts_a_default_config() {
        Config::default()
            .validate()
            .expect("the default config is coherent");
    }

    #[test]
    fn validate_accepts_positional_columns_on_a_headerless_file() {
        let cfg = Config {
            header: Header::Absent,
            date_column: ColumnRef::Index(0),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Index(1),
            },
            ..Config::default()
        };
        cfg.validate()
            .expect("all-positional on a headerless file is coherent");
    }

    #[test]
    fn validate_accepts_mixed_addressing_when_a_header_is_present() {
        // Headers exist but one is blank or duplicated, so it is addressed by index.
        let cfg = Config {
            header: Header::Present,
            date_column: ColumnRef::Name("Date".to_owned()),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Index(3),
            },
            ..Config::default()
        };
        cfg.validate()
            .expect("mixed addressing is legitimate with a header");
    }

    #[test]
    fn validate_rejects_named_columns_on_a_headerless_file() {
        let cfg = Config {
            header: Header::Absent,
            date_column: ColumnRef::Name("Date".to_owned()),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Index(1),
            },
            metadata_columns: vec![MetadataColumn {
                key: "payee".to_owned(),
                column: ColumnRef::Name("Merchant".to_owned()),
                ty: MetaColumnType::Text,
            }],
            ..Config::default()
        };
        let err = cfg.validate().expect_err("named refs need a header row");
        let msg = err.to_string();
        assert!(
            msg.contains("date_column"),
            "should name date_column: {msg}"
        );
        assert!(
            msg.contains("metadata_columns[0].column"),
            "should name the mapped column: {msg}"
        );
        assert!(
            !msg.contains("amount_columns"),
            "should not name the positional amount column: {msg}"
        );
    }

    #[test]
    fn validate_reports_every_named_column_at_once() {
        // A headerless profile typically has several; fixing them one run at a
        // time would be miserable, so all are reported together.
        let cfg = Config {
            header: Header::Absent,
            date_column: ColumnRef::Name("Date".to_owned()),
            amount_columns: AmountColumns::SplitDebitCredit {
                debit_column: ColumnRef::Name("Debit".to_owned()),
                credit_column: ColumnRef::Name("Credit".to_owned()),
            },
            description_column: Some(ColumnRef::Name("Details".to_owned())),
            ..Config::default()
        };
        let msg = cfg
            .validate()
            .expect_err("named refs need a header row")
            .to_string();
        for field in [
            "date_column",
            "amount_columns.debit_column",
            "amount_columns.credit_column",
            "description_column",
        ] {
            assert!(msg.contains(field), "should name {field}: {msg}");
        }
    }

    #[test]
    fn validate_rejects_auto_detect_with_positional_required_columns() {
        // Auto-detection matches a line against column *names*. With none, the
        // match set is empty, `.all()` is vacuously true, and the first data row
        // is silently eaten as the header.
        let cfg = Config {
            header: Header::AutoDetect { max_scan_lines: 10 },
            date_column: ColumnRef::Index(0),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Index(1),
            },
            ..Config::default()
        };
        let msg = cfg
            .validate()
            .expect_err("auto-detect needs names to match on")
            .to_string();
        assert!(
            msg.contains("date_column"),
            "should name date_column: {msg}"
        );
        assert!(
            msg.contains("amount_columns.column"),
            "should name the amount column: {msg}"
        );
    }

    /// R2 rejects *any* positional required column, not only the all-positional
    /// case.
    ///
    /// A weaker rule that fired only when every required ref was positional
    /// would pass the two neighbouring tests, so this pins the intermediate
    /// case: one name to match the header on, one index that cannot be checked.
    #[test]
    fn validate_rejects_auto_detect_with_one_positional_required_column() {
        let cfg = Config {
            header: Header::AutoDetect { max_scan_lines: 10 },
            date_column: ColumnRef::Name("Date".to_owned()),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Index(1),
            },
            ..Config::default()
        };
        let msg = cfg
            .validate()
            .expect_err("a single positional required column is enough to fail")
            .to_string();
        assert!(
            msg.contains("amount_columns.column"),
            "should name the positional amount column: {msg}"
        );
        assert!(
            !msg.contains("date_column"),
            "should not name the correctly-addressed date column: {msg}"
        );
    }

    #[test]
    fn validate_rejects_auto_detect_with_zero_scan_lines() {
        let cfg = Config {
            header: Header::AutoDetect { max_scan_lines: 0 },
            ..Config::default()
        };
        let msg = cfg
            .validate()
            .expect_err("scanning zero lines can never find a header")
            .to_string();
        assert!(
            msg.contains("max_scan_lines"),
            "should name max_scan_lines: {msg}"
        );
    }

    #[test]
    fn validate_rejects_two_fields_addressing_the_same_index() {
        let cfg = Config {
            header: Header::Absent,
            date_column: ColumnRef::Index(0),
            amount_columns: AmountColumns::SplitDebitCredit {
                debit_column: ColumnRef::Index(1),
                credit_column: ColumnRef::Index(1),
            },
            ..Config::default()
        };
        let msg = cfg
            .validate()
            .expect_err("debit and credit cannot be the same column")
            .to_string();
        assert!(
            msg.contains("amount_columns.debit_column")
                && msg.contains("amount_columns.credit_column"),
            "should name both colliding fields: {msg}"
        );
    }

    /// Duplicate detection folds case, because resolution does.
    ///
    /// The derived `PartialEq` on [`ColumnRef`] would treat these as distinct,
    /// which is why [`ColumnRef::dedup_key`] exists.
    #[test]
    fn validate_rejects_names_differing_only_in_case() {
        let cfg = Config {
            header: Header::Present,
            date_column: ColumnRef::Name("Date".to_owned()),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Name("Amount".to_owned()),
            },
            description_column: Some(ColumnRef::Name("amount".to_owned())),
            ..Config::default()
        };
        let msg = cfg
            .validate()
            .expect_err("'Amount' and 'amount' resolve to the same column")
            .to_string();
        assert!(
            msg.contains("amount_columns.column") && msg.contains("description_column"),
            "should name both colliding fields: {msg}"
        );
    }

    /// A metadata mapping only annotates, so nothing stops two keys quoting
    /// one cell, or a key quoting the cell a structural field already reads —
    /// the design's own example maps `payee` onto a column named
    /// `Description`.
    #[test]
    fn validate_lets_metadata_mappings_share_a_column() {
        let cfg = Config {
            header: Header::Present,
            date_column: ColumnRef::Name("Date".to_owned()),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Name("Amount".to_owned()),
            },
            description_column: Some(ColumnRef::Name("Description".to_owned())),
            metadata_columns: vec![
                MetadataColumn {
                    key: "payee".to_owned(),
                    column: ColumnRef::Name("Description".to_owned()),
                    ty: MetaColumnType::Text,
                },
                MetadataColumn {
                    key: "merchant".to_owned(),
                    column: ColumnRef::Name("Description".to_owned()),
                    ty: MetaColumnType::Text,
                },
            ],
            ..Config::default()
        };
        cfg.validate()
            .expect("annotating one column twice is a profile, not a mistake");
    }

    /// Sharing a column is legal; naming one the file does not carry is not,
    /// so a mapping still takes part in header resolution.
    #[test]
    fn validate_still_rejects_a_metadata_column_named_on_a_headerless_file() {
        let cfg = Config {
            header: Header::Absent,
            date_column: ColumnRef::Index(0),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Index(1),
            },
            metadata_columns: vec![MetadataColumn {
                key: "payee".to_owned(),
                column: ColumnRef::Name("Merchant".to_owned()),
                ty: MetaColumnType::Text,
            }],
            ..Config::default()
        };
        let msg = cfg
            .validate()
            .expect_err("a named ref needs a header row")
            .to_string();
        assert!(
            msg.contains("metadata_columns[0].column"),
            "should name the mapped column: {msg}"
        );
    }

    /// A name and an index never collide, since a name's physical position is
    /// unknown until the header is read.
    #[test]
    fn validate_does_not_treat_a_name_and_an_index_as_duplicates() {
        let cfg = Config {
            header: Header::Present,
            date_column: ColumnRef::Name("Date".to_owned()),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Index(0),
            },
            ..Config::default()
        };
        cfg.validate()
            .expect("a name and an index are not comparable");
    }

    #[test]
    fn validate_rejects_a_missing_commodity() {
        let cfg = Config {
            commodity: None,
            ..Config::default()
        };
        let msg = cfg
            .validate()
            .expect_err("a profile must say what commodity its rows are in")
            .to_string();
        assert!(msg.contains("commodity"), "should name the field: {msg}");
    }

    /// A blank fixed code is caught at validation time, mirroring the blank
    /// cell a `Column` source rejects per row.
    #[test]
    fn validate_rejects_a_blank_fixed_commodity() {
        let cfg = Config {
            commodity: Some(CommoditySource::Fixed {
                code: "  ".to_owned(),
            }),
            ..Config::default()
        };
        let msg = cfg
            .validate()
            .expect_err("an empty code leaves rows in no commodity")
            .to_string();
        assert!(msg.contains("empty code"), "should say why: {msg}");
    }

    #[test]
    fn validate_rejects_a_blank_fixed_commodity_on_an_extra_leg() {
        let cfg = Config {
            extra_legs: vec![LegSpec {
                account: "Expenses:Fees".to_owned(),
                amount_columns: AmountColumns::Single {
                    column: ColumnRef::Name("Fees".to_owned()),
                },
                commodity: CommoditySource::Fixed {
                    code: String::new(),
                },
                negate: false,
                unknown: BTreeMap::new(),
            }],
            ..Config::default()
        };
        let msg = cfg
            .validate()
            .expect_err("an empty code leaves the leg in no commodity")
            .to_string();
        assert!(
            msg.contains("extra_legs[0].commodity"),
            "should locate the leg: {msg}"
        );
    }

    #[test]
    fn validate_rejects_a_named_commodity_column_on_a_headerless_file() {
        let cfg = Config {
            header: Header::Absent,
            date_column: ColumnRef::Index(0),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Index(1),
            },
            commodity: Some(CommoditySource::Column {
                column: ColumnRef::Name("Coin".to_owned()),
            }),
            ..Config::default()
        };
        let msg = cfg
            .validate()
            .expect_err("a named ref needs a header row")
            .to_string();
        assert!(
            msg.contains("commodity.column"),
            "should name the commodity column: {msg}"
        );
    }

    /// Auto-detection finds the header by matching column *names*, so every
    /// required column must contribute one — the commodity column included.
    #[test]
    fn validate_rejects_an_indexed_commodity_column_under_auto_detect() {
        let cfg = Config {
            header: Header::AutoDetect { max_scan_lines: 10 },
            commodity: Some(CommoditySource::Column {
                column: ColumnRef::Index(4),
            }),
            ..Config::default()
        };
        let msg = cfg
            .validate()
            .expect_err("auto-detect needs a name to match on")
            .to_string();
        assert!(
            msg.contains("commodity.column"),
            "should name the commodity column: {msg}"
        );
    }

    #[test]
    fn required_column_names_includes_a_named_commodity_column() {
        let cfg = Config {
            commodity: Some(CommoditySource::Column {
                column: ColumnRef::Name("Coin".to_owned()),
            }),
            ..Config::default()
        };
        assert_eq!(cfg.required_column_names(), vec!["Date", "Amount", "Coin"]);
    }

    #[test]
    fn required_column_names_omits_a_fixed_commodity() {
        let cfg = Config::default();
        assert_eq!(cfg.required_column_names(), vec!["Date", "Amount"]);
    }

    #[test]
    fn validate_rejects_a_commodity_column_colliding_with_the_amount_column() {
        let cfg = Config {
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Name("Amount".to_owned()),
            },
            commodity: Some(CommoditySource::Column {
                column: ColumnRef::Name("amount".to_owned()),
            }),
            ..Config::default()
        };
        let msg = cfg
            .validate()
            .expect_err("one column cannot be both the amount and the commodity")
            .to_string();
        assert!(
            msg.contains("amount_columns.column") && msg.contains("commodity.column"),
            "should name both colliding fields: {msg}"
        );
    }

    /// The old `Preamble::AutoDetect` spelling must fail loudly rather than
    /// deserializing into something with a different meaning.
    #[test]
    fn preamble_rejects_the_old_auto_detect_variant() {
        let err = serde_json::from_str::<Preamble>(r#"{"strategy":"auto_detect"}"#)
            .expect_err("auto_detect moved to header.kind");
        assert!(
            err.to_string().contains("auto_detect"),
            "error should name the removed variant: {err}"
        );
    }

    #[test]
    fn validate_allows_auto_detect_with_positional_optional_columns() {
        // Only the required columns must be named; optional ones may be positional.
        let cfg = Config {
            header: Header::AutoDetect { max_scan_lines: 10 },
            date_column: ColumnRef::Name("Date".to_owned()),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Name("Amount".to_owned()),
            },
            balance_column: Some(ColumnRef::Index(6)),
            ..Config::default()
        };
        cfg.validate()
            .expect("optional positional columns do not affect header detection");
    }

    #[test]
    fn default_config_has_expected_values() {
        let cfg = Config::default();
        assert_eq!(cfg.delimiter, ',');
        assert_eq!(cfg.date_column, ColumnRef::Name("Date".to_owned()));
        assert_eq!(cfg.date_format, DateFormats::from("%Y-%m-%d"));
        assert_eq!(cfg.decimal_separator, '.');
        assert!(cfg.thousands_separator.is_none());
        assert_eq!(
            cfg.commodity,
            Some(CommoditySource::Fixed {
                code: "AUD".to_owned()
            })
        );
    }

    #[test]
    fn required_column_names_single() {
        let cfg = Config::default();
        assert_eq!(cfg.required_column_names(), vec!["Date", "Amount"]);
    }

    #[test]
    fn required_column_names_omits_positional_refs() {
        // Index refs have no name to match a header line against.
        let cfg = Config {
            date_column: ColumnRef::Index(0),
            ..Config::default()
        };
        assert_eq!(cfg.required_column_names(), vec!["Amount"]);
    }

    /// `column_refs` is the union of `transaction_column_refs` (date,
    /// whichever of description/reference are set, and every mapped metadata
    /// column), `leg_column_refs`
    /// (amount, commodity column, balance), and every extra leg's
    /// `extra_leg_column_refs` — the grouping `Config::validate` relies on to
    /// check distinctness per group, not a required-then-optional ordering.
    #[test]
    fn column_refs_lists_transaction_fields_then_leg_fields() {
        let cfg = Config {
            date_column: ColumnRef::Index(0),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Index(1),
            },
            description_column: Some(ColumnRef::Index(2)),
            ..Config::default()
        };
        let fields: Vec<String> = cfg
            .column_refs()
            .into_iter()
            .map(|(field, _)| field.into_owned())
            .collect();
        assert_eq!(
            fields,
            vec!["date_column", "description_column", "amount_columns.column"]
        );
    }

    #[test]
    fn column_refs_omits_unset_optional_columns() {
        let cfg = Config::default();
        let fields: Vec<String> = cfg
            .column_refs()
            .into_iter()
            .map(|(field, _)| field.into_owned())
            .collect();
        assert_eq!(fields, vec!["date_column", "amount_columns.column"]);
    }

    #[test]
    fn column_refs_names_both_split_amount_columns() {
        let cfg = Config {
            amount_columns: AmountColumns::SplitDebitCredit {
                debit_column: ColumnRef::Index(1),
                credit_column: ColumnRef::Index(2),
            },
            ..Config::default()
        };
        let fields: Vec<String> = cfg
            .column_refs()
            .into_iter()
            .map(|(field, _)| field.into_owned())
            .collect();
        assert_eq!(
            fields,
            vec![
                "date_column",
                "amount_columns.debit_column",
                "amount_columns.credit_column"
            ]
        );
    }

    #[test]
    fn column_ref_deserializes_string_as_name() {
        let r: ColumnRef = serde_json::from_str(r#""Date""#).expect("string is a valid ColumnRef");
        assert_eq!(r, ColumnRef::Name("Date".to_owned()));
    }

    #[test]
    fn column_ref_deserializes_integer_as_index() {
        let r: ColumnRef = serde_json::from_str("3").expect("integer is a valid ColumnRef");
        assert_eq!(r, ColumnRef::Index(3));
    }

    #[test]
    fn column_ref_deserializes_zero_as_index() {
        let r: ColumnRef = serde_json::from_str("0").expect("zero is a valid column index");
        assert_eq!(r, ColumnRef::Index(0));
    }

    #[test]
    fn column_ref_rejects_negative_index() {
        let err = serde_json::from_str::<ColumnRef>("-1").expect_err("negative index is invalid");
        assert!(
            err.to_string().contains("negative"),
            "error should explain the sign problem, got: {err}"
        );
    }

    #[test]
    fn column_ref_rejects_fractional_index() {
        serde_json::from_str::<ColumnRef>("1.5").expect_err("fractional index is invalid");
    }

    #[test]
    fn column_ref_rejects_object() {
        serde_json::from_str::<ColumnRef>(r#"{"name": "Date"}"#).expect_err("object is invalid");
    }

    #[test]
    fn column_ref_round_trips_through_json() {
        let name = ColumnRef::Name("Amount".to_owned());
        assert_eq!(
            serde_json::to_string(&name).expect("serialize"),
            r#""Amount""#
        );
        let index = ColumnRef::Index(2);
        assert_eq!(serde_json::to_string(&index).expect("serialize"), "2");
    }

    #[test]
    fn column_ref_as_name_distinguishes_variants() {
        assert_eq!(ColumnRef::Name("Date".to_owned()).as_name(), Some("Date"));
        assert_eq!(ColumnRef::Index(0).as_name(), None);
    }

    #[test]
    fn required_column_names_split() {
        let cfg = Config {
            amount_columns: AmountColumns::SplitDebitCredit {
                debit_column: ColumnRef::Name("Debit".to_owned()),
                credit_column: ColumnRef::Name("Credit".to_owned()),
            },
            ..Config::default()
        };
        assert_eq!(cfg.required_column_names(), vec!["Date", "Debit", "Credit"]);
    }

    #[test]
    fn preamble_default_is_none() {
        assert_eq!(Preamble::default(), Preamble::None);
    }

    #[test]
    fn header_default_is_present() {
        assert_eq!(Header::default(), Header::Present);
    }

    #[test]
    fn header_deserializes_present() {
        let h: Header = serde_json::from_str(r#"{"kind": "present"}"#).expect("valid header");
        assert_eq!(h, Header::Present);
    }

    #[test]
    fn header_deserializes_absent() {
        let h: Header = serde_json::from_str(r#"{"kind": "absent"}"#).expect("valid header");
        assert_eq!(h, Header::Absent);
    }

    #[test]
    fn header_deserializes_auto_detect_with_scan_limit() {
        let h: Header = serde_json::from_str(r#"{"kind": "auto_detect", "max_scan_lines": 5}"#)
            .expect("valid header");
        assert_eq!(h, Header::AutoDetect { max_scan_lines: 5 });
    }

    #[test]
    fn config_defaults_to_a_present_header() {
        assert_eq!(Config::default().header, Header::Present);
    }

    #[test]
    fn amount_columns_default_is_single_amount() {
        assert_eq!(
            AmountColumns::default(),
            AmountColumns::Single {
                column: ColumnRef::Name("Amount".to_owned())
            }
        );
    }

    /// Every profile written before per-row commodities spells this as a bare
    /// string. They must keep deserializing untouched.
    #[test]
    fn commodity_deserializes_a_bare_string_as_fixed() {
        let cfg: Config = serde_json::from_str(
            r#"{"account":"Assets:Bank","source_dir":"Bank","commodity":"AUD"}"#,
        )
        .expect("a bare string is a valid commodity");
        assert_eq!(
            cfg.commodity,
            Some(CommoditySource::Fixed {
                code: "AUD".to_owned()
            })
        );
    }

    #[test]
    fn commodity_deserializes_the_tagged_fixed_form() {
        let c: CommoditySource =
            serde_json::from_str(r#"{"source":"fixed","code":"AUD"}"#).expect("valid");
        assert_eq!(
            c,
            CommoditySource::Fixed {
                code: "AUD".to_owned()
            }
        );
    }

    #[test]
    fn commodity_deserializes_a_named_column() {
        let c: CommoditySource =
            serde_json::from_str(r#"{"source":"column","column":"Coin"}"#).expect("valid");
        assert_eq!(
            c,
            CommoditySource::Column {
                column: ColumnRef::Name("Coin".to_owned())
            }
        );
    }

    /// Headerless files address every column by index, this one included.
    #[test]
    fn commodity_deserializes_an_indexed_column() {
        let c: CommoditySource =
            serde_json::from_str(r#"{"source":"column","column":4}"#).expect("valid");
        assert_eq!(
            c,
            CommoditySource::Column {
                column: ColumnRef::Index(4)
            }
        );
    }

    #[test]
    fn commodity_always_serializes_tagged() {
        let fixed = CommoditySource::Fixed {
            code: "AUD".to_owned(),
        };
        assert_eq!(
            serde_json::to_string(&fixed).expect("serialize"),
            r#"{"source":"fixed","code":"AUD"}"#
        );
        let column = CommoditySource::Column {
            column: ColumnRef::Name("Coin".to_owned()),
        };
        assert_eq!(
            serde_json::to_string(&column).expect("serialize"),
            r#"{"source":"column","column":"Coin"}"#
        );
    }

    #[test]
    fn commodity_absent_deserializes_as_none() {
        let cfg: Config = serde_json::from_str(r#"{"account":"Assets:Bank","source_dir":"Bank"}"#)
            .expect("commodity is optional at the serde layer");
        assert!(cfg.commodity.is_none());
    }

    /// A hand-edited profile with an invalid tag must get a message naming
    /// the unknown variant, not the generic "did not match any variant" a
    /// naive untagged fallback would produce.
    #[test]
    fn commodity_rejects_an_unknown_source_tag() {
        let err = serde_json::from_str::<CommoditySource>(r#"{"source":"bogus","column":"Coin"}"#)
            .expect_err("an unrecognized source tag is not a valid commodity");
        let msg = err.to_string();
        assert!(
            msg.contains("unknown variant") && msg.contains("bogus"),
            "should name the unknown variant: {msg}"
        );
    }

    /// A `fixed` source with no `code` must get a message naming the missing
    /// field.
    #[test]
    fn commodity_rejects_a_fixed_source_missing_code() {
        let err = serde_json::from_str::<CommoditySource>(r#"{"source":"fixed"}"#)
            .expect_err("a fixed commodity without a code is malformed");
        let msg = err.to_string();
        assert!(
            msg.contains("missing field") && msg.contains("code"),
            "should name the missing field: {msg}"
        );
    }

    #[test]
    fn extra_legs_default_to_empty() {
        let cfg: Config = serde_json::from_str(
            r#"{"account":"Assets:Bank","source_dir":"Bank","commodity":"AUD"}"#,
        )
        .expect("valid");
        assert!(cfg.extra_legs.is_empty());
    }

    #[test]
    fn extra_leg_deserializes_with_negate_defaulting_to_false() {
        let leg: LegSpec = serde_json::from_str(
            r#"{"account":"Assets:Crypto:Exchange",
                "amount_columns":{"style":"single","column":"Total"},
                "commodity":{"source":"column","column":"Quote"}}"#,
        )
        .expect("valid");
        assert_eq!(leg.account, "Assets:Crypto:Exchange");
        assert!(!leg.negate);
    }

    /// A trade row's fee leg and total leg legitimately read one quote-currency
    /// column. The old global dedup rule rejected exactly this profile.
    #[test]
    fn validate_allows_two_legs_sharing_a_commodity_column() {
        let cfg = Config {
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Name("Quantity".to_owned()),
            },
            commodity: Some(CommoditySource::Column {
                column: ColumnRef::Name("Base".to_owned()),
            }),
            extra_legs: vec![
                LegSpec {
                    account: "Assets:Crypto:Exchange".to_owned(),
                    amount_columns: AmountColumns::Single {
                        column: ColumnRef::Name("Total".to_owned()),
                    },
                    commodity: CommoditySource::Column {
                        column: ColumnRef::Name("Quote".to_owned()),
                    },
                    negate: true,
                    unknown: BTreeMap::new(),
                },
                LegSpec {
                    account: "Expenses:Fees".to_owned(),
                    amount_columns: AmountColumns::Single {
                        column: ColumnRef::Name("Fees".to_owned()),
                    },
                    commodity: CommoditySource::Column {
                        column: ColumnRef::Name("Quote".to_owned()),
                    },
                    negate: false,
                    unknown: BTreeMap::new(),
                },
            ],
            ..Config::default()
        };
        cfg.validate()
            .expect("two legs may read the same commodity column");
    }

    #[test]
    fn validate_rejects_a_collision_within_one_extra_leg() {
        let cfg = Config {
            extra_legs: vec![LegSpec {
                account: "Expenses:Fees".to_owned(),
                amount_columns: AmountColumns::Single {
                    column: ColumnRef::Name("Fees".to_owned()),
                },
                commodity: CommoditySource::Column {
                    column: ColumnRef::Name("fees".to_owned()),
                },
                negate: false,
                unknown: BTreeMap::new(),
            }],
            ..Config::default()
        };
        let msg = cfg
            .validate()
            .expect_err("one column cannot be both a leg's amount and its commodity")
            .to_string();
        assert!(
            msg.contains("extra_legs[0].amount_columns.column")
                && msg.contains("extra_legs[0].commodity.column"),
            "should name both colliding fields with their leg index: {msg}"
        );
    }

    #[test]
    fn validate_rejects_a_named_extra_leg_column_on_a_headerless_file() {
        let cfg = Config {
            header: Header::Absent,
            date_column: ColumnRef::Index(0),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Index(1),
            },
            commodity: Some(CommoditySource::Column {
                column: ColumnRef::Index(2),
            }),
            extra_legs: vec![LegSpec {
                account: "Expenses:Fees".to_owned(),
                amount_columns: AmountColumns::Single {
                    column: ColumnRef::Name("Fees".to_owned()),
                },
                commodity: CommoditySource::Column {
                    column: ColumnRef::Index(4),
                },
                negate: false,
                unknown: BTreeMap::new(),
            }],
            ..Config::default()
        };
        let msg = cfg
            .validate()
            .expect_err("named refs need a header row")
            .to_string();
        assert!(
            msg.contains("extra_legs[0].amount_columns.column"),
            "should name the offending field: {msg}"
        );
    }

    // MARK: Date formats

    #[rstest]
    #[case::single_string(serde_json::json!("%d/%m/%Y"), &["%d/%m/%Y"])]
    #[case::one_element_array(serde_json::json!(["%d/%m/%Y"]), &["%d/%m/%Y"])]
    #[case::several(
        serde_json::json!(["%d %b %y", "%d %B %y"]),
        &["%d %b %y", "%d %B %y"]
    )]
    #[case::empty_array(serde_json::json!([]), &[])]
    fn date_format_deserializes_from_a_string_or_an_array(
        #[case] value: serde_json::Value,
        #[case] expected: &[&str],
    ) {
        let mut json = base_profile_json();
        json.as_object_mut()
            .expect("a JSON object")
            .insert("date_format".to_owned(), value);

        let cfg: Config = serde_json::from_value(json).expect("deserialize");

        assert_eq!(cfg.date_format.as_slice(), expected);
    }

    #[rstest]
    #[case::number(serde_json::json!(5))]
    #[case::array_of_numbers(serde_json::json!([5]))]
    fn date_format_rejects_a_non_string(#[case] value: serde_json::Value) {
        let mut json = base_profile_json();
        json.as_object_mut()
            .expect("a JSON object")
            .insert("date_format".to_owned(), value);

        serde_json::from_value::<Config>(json).expect_err("a format is a string");
    }

    #[rstest]
    #[case::single(DateFormats::from("%d/%m/%Y"), serde_json::json!("%d/%m/%Y"))]
    #[case::several(
        DateFormats::from(vec!["%d %b %y".to_owned(), "%d %B %y".to_owned()]),
        serde_json::json!(["%d %b %y", "%d %B %y"])
    )]
    fn date_format_serializes_back_to_its_shape(
        #[case] formats: DateFormats,
        #[case] expected: serde_json::Value,
    ) {
        assert_eq!(serde_json::to_value(&formats).expect("serialize"), expected);
    }

    #[test]
    fn validate_rejects_an_empty_date_format_array() {
        let cfg = Config {
            date_format: DateFormats::from(Vec::new()),
            ..Config::default()
        };

        let err = cfg.validate().expect_err("no format can read a date");

        assert!(
            matches!(err, bc_sdk::ImportError::InvalidConfig(ref msg) if msg.contains("date_format")),
            "names the field: {err}"
        );
    }

    #[rstest]
    #[case::day_first_wins(&["%d/%m/%Y", "%m/%d/%Y"], date(2025, 2, 1))]
    #[case::month_first_wins(&["%m/%d/%Y", "%d/%m/%Y"], date(2025, 1, 2))]
    fn the_first_format_that_parses_wins(
        #[case] formats: &[&str],
        #[case] expected: jiff::civil::Date,
    ) {
        let formats = DateFormats::from(
            formats
                .iter()
                .map(|&format| format.to_owned())
                .collect::<Vec<_>>(),
        );

        assert_eq!(formats.parse("01/02/2025"), Ok(expected));
    }

    #[rstest]
    #[case::full_month("01 June 26", date(2026, 6, 1))]
    #[case::abbreviated_month("02 Feb 26", date(2026, 2, 2))]
    fn mixed_month_spellings_each_find_a_format(
        #[case] raw: &str,
        #[case] expected: jiff::civil::Date,
    ) {
        let formats = DateFormats::from(vec!["%d %b %y".to_owned(), "%d %B %y".to_owned()]);

        assert_eq!(formats.parse(raw), Ok(expected));
    }

    #[rstest]
    #[case::spaced("%d %b %y", "30 Sept 26")]
    #[case::unseparated("%d%b%y", "30Sept26")]
    #[case::leading("%b %d, %Y", "Sept 30, 2026")]
    #[case::uppercase("%d-%b-%Y", "30-SEPT-2026")]
    #[case::with_a_time("%Y-%b-%dT%H:%M", "2026-Sept-30T09:15")]
    #[case::three_letters("%d %b %y", "30 Sep 26")]
    #[case::full_name("%d %B %y", "30 September 26")]
    fn september_reads_in_each_spelling(#[case] format: &str, #[case] raw: &str) {
        assert_eq!(DateFormats::from(format).parse(raw), Ok(date(2026, 9, 30)));
    }

    #[test]
    fn a_single_format_failure_names_the_cell_and_the_format() {
        let msg = DateFormats::from("%Y-%m-%d")
            .parse("15/01/2026")
            .expect_err("the format does not match");

        assert!(
            msg.starts_with("'15/01/2026' does not match \"%Y-%m-%d\": "),
            "{msg}"
        );
    }

    #[test]
    fn every_failure_is_listed_when_no_format_matches() {
        let msg = DateFormats::from(vec!["%d %b %y".to_owned(), "%d %B %y".to_owned()])
            .parse("2026-02-02")
            .expect_err("neither format reads an ISO date");

        assert!(
            msg.starts_with("'2026-02-02' matches none of the date formats: \"%d %b %y\": "),
            "{msg}"
        );
        assert!(msg.contains("; \"%d %B %y\": "), "{msg}");
    }
}
