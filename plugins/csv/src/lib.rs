//! CSV importer plugin for BorrowChecker.
//!
//! Implements the [`bc_sdk::Importer`] trait for delimited text (CSV) files.
//! Apply `#[bc_sdk::importer]` to the `impl Importer for CsvImporter` block
//! to generate the required WASM export glue.
//!
//! # Scope
//!
//! This importer reads **transaction lists**: files whose rows are movements,
//! each with a date and an amount, optionally carrying a running balance to
//! reconcile against. Bank and card exports have this shape.
//!
//! It does not read **periodic statements**: files whose rows are a balance at
//! a point in time plus an accrual over the period, often alongside a valuation
//! of a non-fiat holding in a second commodity. That shape inverts the model
//! here — the balance is the primary datum and there is no movement to post —
//! and belongs to an importer of its own rather than a mode of this one.
//!
//! Nothing here sniffs a file to tell the two apart. A profile is a statement
//! about the file it points at, and guessing against it would turn a mismatch
//! into plausible-looking wrong data instead of an error.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]

mod config;
mod glob;
mod header;
mod number;
mod overlap;
mod preamble;

use bc_sdk::Amount;
use bc_sdk::Date;
use bc_sdk::Directive;
use bc_sdk::ImportConfig;
use bc_sdk::ImportError;
use bc_sdk::ImportOutput;
use bc_sdk::MetaEntry;
use bc_sdk::MetaValue;
use bc_sdk::RawPosting;
use bc_sdk::RawTransaction;
use bc_sdk::SourceLocation;
use bc_sdk::SourceOutcome;
use bc_sdk::StatementLocation;
use rust_decimal::Decimal;

use crate::config::AmountColumns;
use crate::config::ColumnRef;
use crate::config::CommoditySource;
use crate::config::Config;
use crate::config::Header;
use crate::config::MetaColumnType;
use crate::header::HeaderMap;
use crate::number::DenominationCheck;
use crate::number::DenominationMismatch;
use crate::number::parse_amount_cell;
use crate::preamble::find_csv_start;

/// Imports transactions from delimited text (CSV) files.
///
/// Implements [`bc_sdk::Importer`] and is registered under the name `"csv"`.
/// Configuration is provided via a `Config` JSON blob.
#[derive(Debug, Default)]
pub struct CsvImporter;

#[bc_sdk::importer]
impl bc_sdk::Importer for CsvImporter {
    #[inline]
    fn name(&self) -> &str {
        "csv"
    }

    #[inline]
    fn import(&self, config: ImportConfig) -> Result<ImportOutput, ImportError> {
        // Validate before touching the filesystem. The host also validates
        // before calling in, but `import` is a public trait method: reached
        // directly, an incoherent config would otherwise fail every file in
        // the loop below one by one, burying the one cause under N failures.
        let cfg: Config = config.as_typed()?;
        cfg.validate()?;

        let files = crate::glob::matching_files(&cfg.source_dir, &cfg.source_glob)?;
        if files.is_empty() {
            return Err(ImportError::BadValue {
                field: "source_glob".to_owned(),
                detail: format!(
                    "no files under {:?} match {:?}",
                    cfg.source_dir, cfg.source_glob
                ),
            });
        }

        // A file that fails is reported and skipped, so the other files still
        // import. The host turns a failed outcome into a blocker and a
        // non-zero exit, which keeps the dropped rows visible.
        let mut parsed_files = Vec::with_capacity(files.len());
        let mut sources = Vec::with_capacity(files.len());
        for path in files {
            let display = path.display().to_string();
            let parsed = std::fs::read(&path)
                .map_err(|e| format!("cannot read file: {e}"))
                .and_then(|bytes| {
                    self.parse_bytes(&bytes, &cfg, &display)
                        .map_err(|e| e.to_string())
                });
            match parsed {
                Ok(txs) => {
                    sources.push(SourceOutcome::parsed(display, txs.len()));
                    parsed_files.push(txs);
                }
                Err(reason) => {
                    bc_sdk::error!("skipping import file"; path = display, reason = reason);
                    sources.push(SourceOutcome::failed(display, reason));
                }
            }
        }
        if cfg.files_overlap {
            parsed_files = crate::overlap::merge(parsed_files);
        }
        let directives = parsed_files
            .into_iter()
            .flatten()
            .map(Directive::from)
            .collect();
        Ok(ImportOutput::new(directives, sources))
    }

    #[inline]
    fn validate(&self, config: ImportConfig) -> Result<(), ImportError> {
        let cfg: Config = config.as_typed()?;
        // Warned here and not in `Config::validate`, which `import` calls
        // again: the host runs `validate` before `parse` for every import, so
        // emitting from both would report each stray key twice.
        cfg.warn_profile_advisories();
        cfg.validate()
    }

    /// Returns `source_dir`, and `source_glob` as the names read from it.
    #[inline]
    fn source_location(&self, config: ImportConfig) -> Result<StatementLocation, ImportError> {
        let cfg: Config = config.as_typed()?;
        Ok(StatementLocation::of_glob(cfg.source_dir, cfg.source_glob))
    }
}

impl CsvImporter {
    /// Parses one file's `bytes` into raw transactions using `cfg`.
    ///
    /// Contains the delimiter validation, preamble skipping, header mapping,
    /// and row loop.
    ///
    /// # Arguments
    ///
    /// * `bytes` - The raw file content.
    /// * `cfg` - The CSV import configuration.
    /// * `file` - The file's display path, used to build each transaction's
    ///   [`SourceLocation`].
    ///
    /// # Errors
    ///
    /// Returns [`ImportError`] on delimiter, header, or row parse failures.
    fn parse_bytes(
        &self,
        bytes: &[u8],
        cfg: &Config,
        file: &str,
    ) -> Result<Vec<RawTransaction>, ImportError> {
        if !cfg.delimiter.is_ascii() {
            return Err(ImportError::BadValue {
                field: "delimiter".to_owned(),
                detail: format!(
                    "delimiter must be a single printable ASCII character, got {:?}",
                    cfg.delimiter
                ),
            });
        }

        let required = cfg.required_column_names();
        let csv_bytes =
            find_csv_start(bytes, &cfg.preamble, &cfg.header, cfg.delimiter, &required)?;

        // SAFETY: non-ASCII delimiters are rejected above, so this truncation
        // is always lossless for printable ASCII characters.
        #[expect(
            clippy::as_conversions,
            reason = "delimiter is guaranteed ASCII by the is_ascii() guard above"
        )]
        let delimiter_byte = cfg.delimiter as u8;

        let has_header_row = !matches!(cfg.header, Header::Absent);

        let mut reader = csv::ReaderBuilder::new()
            .delimiter(delimiter_byte)
            .has_headers(has_header_row)
            .flexible(true)
            .trim(csv::Trim::All)
            .from_reader(csv_bytes);

        // The header row's own record, cloned because `Reader::headers`
        // borrows the reader mutably and the row loop needs it afterwards.
        let header_record = if has_header_row {
            Some(
                reader
                    .headers()
                    .map_err(|e| ImportError::Parse(e.to_string()))?
                    .clone(),
            )
        } else {
            None
        };

        let (columns, warnings) = HeaderMap::build(header_record.as_ref(), &cfg.column_refs())?;
        for detail in warnings {
            bc_sdk::warn!("duplicate column name in header"; path = file, detail = detail);
        }

        // Resolved before the row loop for the sake of a file carrying no data
        // rows. `cell` resolves the date column again on every row, and the
        // first failure ends the file, so this repeats no error. What it adds
        // is the error on a file whose row loop never runs.
        columns.resolve(&cfg.date_column)?;

        let commodity_source = cfg
            .commodity
            .as_ref()
            .ok_or_else(|| ImportError::BadValue {
                field: "commodity".to_owned(),
                detail: "commodity is not set; give a code or a column".to_owned(),
            })?;

        let mut transactions = Vec::new();
        let mut denominations = DenominationCheck::new();

        // The file's data-row width, learned from its first data row rather
        // than from the header: a header carrying trailing prose is wider than
        // every row, and trusting it would flag the whole file instead of the
        // one malformed line.
        let mut expected_width: Option<usize> = None;

        // The widest data row in the file, which is the only exact evidence
        // that a column index is beyond *every* row.
        let mut widest_row = 0_usize;

        for (row_idx, result) in reader.records().enumerate() {
            let row = row_idx.saturating_add(1);
            let record = result.map_err(|e| ImportError::Parse(e.to_string()))?;
            widest_row = widest_row.max(record.len());

            let expected = match expected_width {
                None => {
                    expected_width = Some(record.len());
                    if let Some(detail) =
                        crate::header::header_width_warning(columns.width(), record.len())
                    {
                        bc_sdk::warn!("csv header width differs from data rows"; path = file, detail = detail);
                    }
                    record.len()
                }
                Some(expected) => {
                    if let Some(detail) =
                        crate::header::row_width_warning(expected, record.len(), row)
                    {
                        bc_sdk::warn!("ragged csv row"; path = file, detail = detail);
                    }
                    expected
                }
            };

            let Some(date_str) = cell(&record, &columns, &cfg.date_column, expected)? else {
                bc_sdk::warn!(
                    "csv row states no date; skipping the row";
                    path = file,
                    row = row.to_string()
                );
                continue;
            };
            let parsed =
                cfg.date_format
                    .parse(date_str)
                    .map_err(|detail| ImportError::BadValue {
                        field: cfg.date_column.field(),
                        detail: format!("row {row}: {detail}"),
                    })?;
            let date = Date::new(
                parsed.year() as i32,
                parsed.month() as u8,
                parsed.day() as u8,
            );

            let commodity =
                row_commodity(commodity_source, cfg, parsed, &record, &columns, expected)?;

            let amount = parse_amount(&cfg.amount_columns, cfg, &record, &columns, expected)?
                .ok_or_else(|| match cfg.amount_columns {
                    AmountColumns::SplitDebitCredit {
                        ref debit_column,
                        ref credit_column,
                    } => ImportError::MissingField(format!(
                        "{} or {}",
                        debit_column.describe(),
                        credit_column.describe()
                    )),
                    AmountColumns::Single { ref column } => {
                        ImportError::MissingField(column.describe())
                    }
                })?;
            let mut ctx = RowContext {
                file,
                row,
                date: parsed,
                cfg,
                denominations: &mut denominations,
            };
            ctx.check(&amount.field, amount.denomination.as_deref(), &commodity);
            let amount_value = amount.value;

            let balance = if let Some(column) = cfg.balance_column.as_ref() {
                match optional_text(&record, &columns, Some(column), expected)? {
                    None => None,
                    Some(raw) => {
                        let (val, denomination) =
                            parse_amount_cell(&raw, cfg.decimal_separator, cfg.thousands_separator)
                                .map_err(|e| ImportError::BadValue {
                                    field: column.field(),
                                    detail: e,
                                })?;
                        ctx.check(&column.describe(), denomination.as_deref(), &commodity);
                        Some(Amount::new(val, commodity.clone()))
                    }
                }
            } else {
                None
            };

            let metadata = row_metadata(cfg, &record, &columns, expected, &commodity, &mut ctx)?;
            let description =
                optional_text(&record, &columns, cfg.description_column.as_ref(), expected)?
                    .unwrap_or_default();
            let reference =
                optional_text(&record, &columns, cfg.reference_column.as_ref(), expected)?;

            let mut postings = vec![
                RawPosting::builder()
                    .account(cfg.account.clone())
                    .amount(Amount::new(amount_value, commodity.clone()))
                    .maybe_balance(balance)
                    .build(),
            ];

            for leg in &cfg.extra_legs {
                let Some(leg_amount) =
                    parse_amount(&leg.amount_columns, cfg, &record, &columns, expected)?
                else {
                    // A blank cell, or a row too short to reach the column,
                    // means this leg is absent for this row, which is the
                    // normal shape of a fee column.
                    continue;
                };
                let code =
                    match row_commodity(&leg.commodity, cfg, parsed, &record, &columns, expected) {
                        Ok(code) => code,
                        // A blank or short-row cell means this row does not name
                        // the leg's commodity, which is a per-row omission. An
                        // unresolvable column reference, or one beyond every row,
                        // is a profile that does not match the file, and would drop
                        // the leg from every row silently.
                        Err(e @ ImportError::BadValue { .. }) => {
                            bc_sdk::warn!(
                                "extra leg has an amount but no commodity; dropping the leg";
                                account = leg.account.clone(),
                                row = row.to_string(),
                                reason = e.to_string()
                            );
                            continue;
                        }
                        Err(e) => return Err(e),
                    };
                ctx.check(&leg_amount.field, leg_amount.denomination.as_deref(), &code);
                let value = if leg.negate {
                    -leg_amount.value
                } else {
                    leg_amount.value
                };
                postings.push(
                    RawPosting::builder()
                        .account(leg.account.clone())
                        .amount(Amount::new(value, code))
                        .build(),
                );
            }

            transactions.push(
                RawTransaction::builder()
                    .date(date)
                    .description(description)
                    .metadata(metadata)
                    .maybe_reference(reference)
                    .source_location(
                        SourceLocation::builder()
                            .display(format!("{file} data row {row}"))
                            .build(),
                    )
                    .postings(postings)
                    .build(),
            );
        }

        // A file with no data rows says nothing about which columns it carries,
        // so there is nothing to hold the profile against.
        if expected_width.is_some() {
            unreachable_names(cfg, &columns, widest_row)?;
        }

        Ok(transactions)
    }
}

/// Rejects name-addressed columns that no data row in the file reaches.
///
/// A name resolves against the header, which a trailing-prose line makes wider
/// than every data row, so a name can denote a column the data never carries.
/// [`cell`] cannot catch that per row — a short row is a per-row omission — and
/// the width it works from is learned from one possibly-unrepresentative row.
/// The widest row in the file is exact, so the check [`cell`] applies eagerly to
/// a positional reference lands here for a name.
///
/// # Arguments
///
/// * `cfg` - The CSV import configuration, for its column references.
/// * `columns` - The file's header map.
/// * `widest_row` - The field count of the widest data row in the file.
///
/// # Returns
///
/// `Ok(())` when every name-addressed column is within the widest row.
///
/// # Errors
///
/// Returns [`ImportError::BadValue`] naming the first configuration field whose
/// column no row reaches, because the profile does not match the file.
fn unreachable_names(
    cfg: &Config,
    columns: &HeaderMap,
    widest_row: usize,
) -> Result<(), ImportError> {
    for (field, column) in cfg.column_refs() {
        if column.as_name().is_none() {
            continue;
        }
        let idx = columns.resolve(column)?;
        if idx >= widest_row {
            return Err(ImportError::BadValue {
                field: field.into_owned(),
                detail: format!(
                    "the header names {} at column {idx}, but no data row is that \
                     wide; the profile does not match the file",
                    column.describe()
                ),
            });
        }
    }
    Ok(())
}

/// Returns the trimmed text of a configured column, or `None` when it is absent
/// from this row or blank.
///
/// This is the single short-row policy every column whose absence is tolerable
/// obeys, so that "absent from this row" and "absent from every row" mean the
/// same thing wherever such a cell is read, the date column included: a row
/// that names no date cannot become a transaction, so it is skipped with a
/// warning rather than failing the file.
///
/// A column absent from *this* row because the row is short is a per-row
/// omission and yields `None`, indistinguishable from a blank cell. A
/// positional reference whose index lies beyond the file's data-row width is
/// absent from *every* row, which means the profile does not match the file,
/// and is an error. A name reference is exempt from that check, because the
/// width comes from one possibly-unrepresentative row and a name that resolved
/// against the header is evidence against overruling it; the exact form of the
/// same check runs over the whole file in [`unreachable_names`].
///
/// # Arguments
///
/// * `record` - The CSV record to read from.
/// * `columns` - The file's header map.
/// * `column` - The column reference to read.
/// * `expected` - The file's data-row width.
///
/// # Returns
///
/// The trimmed cell text, or `None` when the cell is absent from this row or
/// blank.
///
/// # Errors
///
/// Returns [`ImportError::MissingField`] when the reference does not resolve,
/// or when a positional reference resolves beyond the file's data-row width.
#[inline]
fn cell<'record>(
    record: &'record csv::StringRecord,
    columns: &HeaderMap,
    column: &ColumnRef,
    expected: usize,
) -> Result<Option<&'record str>, ImportError> {
    let idx = columns.resolve(column)?;
    // A name that resolved came from the header, which is itself proof the
    // profile matches the file. Only a positional reference needs the width
    // guard.
    if column.as_name().is_none() && idx >= expected {
        return Err(ImportError::MissingField(column.describe()));
    }
    let Some(raw) = record.get(idx) else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    Ok((!trimmed.is_empty()).then_some(trimmed))
}

/// Returns the trimmed text of an optional column, or `None` when it is absent
/// or blank.
///
/// A thin wrapper over [`cell`] that also accepts an unconfigured field.
///
/// # Arguments
///
/// * `record` - The CSV record to read from.
/// * `columns` - The file's header map.
/// * `column` - The column reference, or `None` when the field is unconfigured.
/// * `expected` - The file's data-row width.
///
/// # Returns
///
/// The trimmed cell text, or `None` when unconfigured, absent, or blank.
///
/// # Errors
///
/// Returns whatever [`cell`] returns for a configured column.
#[inline]
fn optional_text(
    record: &csv::StringRecord,
    columns: &HeaderMap,
    column: Option<&ColumnRef>,
    expected: usize,
) -> Result<Option<String>, ImportError> {
    let Some(column) = column else {
        return Ok(None);
    };
    Ok(cell(record, columns, column, expected)?.map(str::to_owned))
}

/// Builds one row's metadata from the profile's column mappings.
///
/// A blank or absent cell states nothing, so it yields no entry. A populated
/// cell that will not carry the type the profile claims for it is filed as
/// text and warned about: an annotation is worth less than the row, so a
/// malformed one must not cost the row its amount. The host then reads that
/// text against the key's registered type and flags it for repair.
///
/// # Arguments
///
/// * `cfg` - The profile, for its mappings and numeric and date formats.
/// * `record` - The CSV record being read.
/// * `columns` - The file's header map.
/// * `expected` - The file's data-row width.
/// * `commodity` - The row's commodity, which an `amount` column posts in.
/// * `ctx` - The row's number, file, and denomination check.
///
/// # Returns
///
/// One entry per populated mapped column, in the order the profile states
/// them.
///
/// # Errors
///
/// Returns [`ImportError::MissingField`] when a mapped column does not resolve
/// or lies beyond every row. That is a profile that does not match the file,
/// not one row's omission.
fn row_metadata(
    cfg: &Config,
    record: &csv::StringRecord,
    columns: &HeaderMap,
    expected: usize,
    commodity: &str,
    ctx: &mut RowContext<'_>,
) -> Result<Vec<MetaEntry>, ImportError> {
    let mut entries = Vec::with_capacity(cfg.metadata_columns.len());
    for mapping in &cfg.metadata_columns {
        let Some(raw) = cell(record, columns, &mapping.column, expected)? else {
            continue;
        };
        let field = mapping.column.describe();
        let value = match meta_value(mapping.ty, raw, cfg, commodity, &field, ctx) {
            Ok(value) => value,
            Err(detail) => {
                bc_sdk::warn!(
                    "metadata cell does not carry the type the profile states; filing it as text";
                    key = mapping.key.clone(),
                    row = ctx.row.to_string(),
                    detail = detail
                );
                MetaValue::Text(raw.to_owned())
            }
        };
        entries.push(MetaEntry::new(mapping.key.clone(), value));
    }
    Ok(entries)
}

/// Reads one cell as the type a profile states for its column.
///
/// # Arguments
///
/// * `ty` - The stated type.
/// * `raw` - The trimmed cell text, known to be non-empty.
/// * `cfg` - The profile, for its numeric separators and date format.
/// * `commodity` - The row's commodity, which an `amount` cell posts in.
/// * `field` - The mapped column, for the denomination check.
/// * `ctx` - The row's number, file, and denomination check.
///
/// # Returns
///
/// The typed value.
///
/// # Errors
///
/// Returns the reason the cell does not carry `ty`, for the caller to log.
fn meta_value(
    ty: MetaColumnType,
    raw: &str,
    cfg: &Config,
    commodity: &str,
    field: &str,
    ctx: &mut RowContext<'_>,
) -> Result<MetaValue, String> {
    match ty {
        MetaColumnType::Text => Ok(MetaValue::Text(raw.to_owned())),
        MetaColumnType::Account => Ok(MetaValue::Account(raw.to_owned())),
        MetaColumnType::Number => {
            parse_amount_cell(raw, cfg.decimal_separator, cfg.thousands_separator).and_then(
                |(value, denomination)| match denomination {
                    Some(denomination) => Err(format!(
                        "'{raw}' names a denomination ({denomination}), so it is an amount, \
                         not a number"
                    )),
                    None => Ok(MetaValue::Number(value)),
                },
            )
        }
        MetaColumnType::Amount => {
            parse_amount_cell(raw, cfg.decimal_separator, cfg.thousands_separator).map(
                |(value, denomination)| {
                    ctx.check(field, denomination.as_deref(), commodity);
                    MetaValue::Amount(Amount::new(value, commodity.to_owned()))
                },
            )
        }
        MetaColumnType::Boolean => match raw.to_ascii_lowercase().as_str() {
            "true" => Ok(MetaValue::Boolean(true)),
            "false" => Ok(MetaValue::Boolean(false)),
            _other => Err(format!("'{raw}' is neither 'true' nor 'false'")),
        },
        MetaColumnType::Date => cfg.date_format.parse(raw).map(|parsed| {
            MetaValue::Date(Date::new(
                i32::from(parsed.year()),
                parsed.month().unsigned_abs(),
                parsed.day().unsigned_abs(),
            ))
        }),
        // The host takes an unparsable timestamp as the plugin's own defect
        // and fails the whole file, so a cell that is not RFC 3339 has to be
        // caught here, where it costs one annotation instead of the import.
        MetaColumnType::Timestamp => raw
            .parse::<jiff::Timestamp>()
            .map(|_parsed| MetaValue::Timestamp(raw.to_owned()))
            .map_err(|e| e.to_string()),
    }
}

/// Resolves the commodity code that applies to one row.
///
/// The profile's aliases are applied here, so no caller can skip them.
///
/// # Arguments
///
/// * `source` - Where the code comes from.
/// * `cfg` - The profile, for its aliases.
/// * `on` - The row's date, which selects among dated aliases.
/// * `record` - The CSV record being processed.
/// * `columns` - The header map, for resolving column references.
/// * `expected` - The file's data-row width, for [`cell`]'s short-row policy.
///
/// # Returns
///
/// The commodity code for this row.
///
/// # Errors
///
/// Returns [`ImportError::MissingField`] when a column reference does not
/// resolve or lies beyond every row, or [`ImportError::BadValue`] when a
/// column-sourced cell is blank or absent from this row — a `Column` source
/// asserts that every row names its commodity, and callers that tolerate a
/// per-row omission match on `BadValue`.
#[inline]
fn row_commodity(
    source: &CommoditySource,
    cfg: &Config,
    on: jiff::civil::Date,
    record: &csv::StringRecord,
    columns: &HeaderMap,
    expected: usize,
) -> Result<String, ImportError> {
    let code = match *source {
        CommoditySource::Fixed { ref code } => code.as_str(),
        CommoditySource::Column { ref column } => cell(record, columns, column, expected)?
            .ok_or_else(|| ImportError::BadValue {
                field: column.field(),
                detail: "the commodity cell is blank or missing from this row; every row \
                         must name its commodity"
                    .to_owned(),
            })?,
    };
    Ok(cfg.alias(code, on).to_owned())
}

/// One leg's parsed amount, with what the cell said about itself.
#[derive(Debug)]
struct ParsedAmount {
    /// The value, debits negated.
    value: Decimal,
    /// The denomination the populated cell states, if any.
    denomination: Option<String>,
    /// The populated column, for diagnostics.
    field: String,
}

/// What one row's cells are checked against, beyond the record itself.
struct RowContext<'a> {
    /// The file's display path, for diagnostics.
    file: &'a str,
    /// The 1-based data-row number.
    row: usize,
    /// The row's date, which selects among dated aliases.
    date: jiff::civil::Date,
    /// The profile, for its aliases.
    cfg: &'a Config,
    /// The file's once-per-triple denomination check.
    denominations: &'a mut DenominationCheck,
}

impl RowContext<'_> {
    /// Compares a cell's denomination, after aliasing, with the commodity it
    /// posts in, and warns on the first disagreement seen for this file.
    ///
    /// # Arguments
    ///
    /// * `field` - The configured column the cell came from.
    /// * `cell` - The cell's denomination as written, if it states one.
    /// * `commodity` - The commodity the cell posts in.
    fn check(&mut self, field: &str, cell: Option<&str>, commodity: &str) {
        let cell = cell.map(|code| self.cfg.alias(code, self.date));
        if let Some(mismatch) = self.denominations.check(field, cell, commodity, self.row) {
            warn_denomination(self.file, &mismatch);
        }
    }
}

/// Emits the warning for a cell whose denomination differs from its commodity.
///
/// # Arguments
///
/// * `file` - The file's display path.
/// * `mismatch` - The first sighting of the triple in this file.
fn warn_denomination(file: &str, mismatch: &DenominationMismatch) {
    bc_sdk::warn!(
        "cell denomination differs from the configured commodity";
        path = file,
        field = mismatch.field.clone(),
        cell = mismatch.cell.clone(),
        commodity = mismatch.commodity.clone(),
        row = mismatch.row.to_string()
    );
}

/// Parses the monetary amount for one leg from a record, using the given
/// amount-column strategy.
///
/// # Arguments
///
/// * `amount_columns` - The amount-column strategy to apply — the primary
///   leg's `cfg.amount_columns` or an extra leg's `LegSpec::amount_columns`.
/// * `cfg` - The CSV import configuration, for number-formatting settings.
/// * `record` - The CSV record being processed.
/// * `columns` - The header map, for resolving column references.
/// * `expected` - The file's data-row width, for [`cell`]'s short-row policy.
///
/// # Returns
///
/// `Ok(Some(amount))` with the parsed value, debits negated, the cell's
/// denomination, and the populated column, when at least one configured
/// cell is populated. `Ok(None)` when every
/// configured cell for these columns is blank or absent from this row — the
/// normal shape of a leg that is absent for this row (e.g. an unfee'd trade,
/// or a ragged export that drops its trailing fee column). A required leg
/// turns that `None` into an error at its call site; an extra leg skips.
///
/// # Errors
///
/// Returns [`ImportError`] if a configured column does not resolve, lies
/// beyond every row, or a populated cell cannot be parsed as a number.
#[inline]
fn parse_amount(
    amount_columns: &AmountColumns,
    cfg: &Config,
    record: &csv::StringRecord,
    columns: &HeaderMap,
    expected: usize,
) -> Result<Option<ParsedAmount>, ImportError> {
    match *amount_columns {
        AmountColumns::Single { ref column } => {
            let Some(trimmed) = cell(record, columns, column, expected)? else {
                return Ok(None);
            };
            parse_amount_cell(trimmed, cfg.decimal_separator, cfg.thousands_separator)
                .map(|(value, denomination)| {
                    Some(ParsedAmount {
                        value,
                        denomination,
                        field: column.field(),
                    })
                })
                .map_err(|e| ImportError::BadValue {
                    field: column.field(),
                    detail: e,
                })
        }
        AmountColumns::SplitDebitCredit {
            ref debit_column,
            ref credit_column,
        } => {
            // Both references must resolve and lie within the file; only the
            // *cells* may be empty, since exactly one of the pair is populated
            // per row.
            let debit_raw = cell(record, columns, debit_column, expected)?;
            let credit_raw = cell(record, columns, credit_column, expected)?;

            match (debit_raw, credit_raw) {
                (Some(d), None) => {
                    let (val, denomination) =
                        parse_amount_cell(d, cfg.decimal_separator, cfg.thousands_separator)
                            .map_err(|e| ImportError::BadValue {
                                field: debit_column.field(),
                                detail: e,
                            })?;
                    // Negate: a positive debit figure means money going out.
                    Ok(Some(ParsedAmount {
                        value: -val,
                        denomination,
                        field: debit_column.field(),
                    }))
                }
                (None, Some(c)) => {
                    parse_amount_cell(c, cfg.decimal_separator, cfg.thousands_separator)
                        .map(|(value, denomination)| {
                            Some(ParsedAmount {
                                value,
                                denomination,
                                field: credit_column.field(),
                            })
                        })
                        .map_err(|e| ImportError::BadValue {
                            field: credit_column.field(),
                            detail: e,
                        })
                }
                (Some(_), Some(_)) => Err(ImportError::Parse(format!(
                    "both {} and {} are populated in the same row",
                    debit_column.describe(),
                    credit_column.describe()
                ))),
                (None, None) => Ok(None),
            }
        }
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use std::collections::BTreeMap;
    use std::io::Write as _;

    use bc_sdk::Importer as _;
    use bc_sdk::MetaValue;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal_macros::dec;

    use super::*;
    use crate::config::LegSpec;
    use crate::config::MetaColumnType;
    use crate::config::MetadataColumn;

    /// Builds a commodity alias entry; the SDK type is `#[non_exhaustive]`.
    fn alias(from: &str, to: &str, since: Option<&str>) -> bc_sdk::CommodityAlias {
        serde_json::from_value(serde_json::json!({ "from": from, "to": to, "since": since }))
            .expect("alias deserialises")
    }

    /// Keeps the transactions among an importer's directives, in order.
    fn transactions(output: ImportOutput) -> Vec<RawTransaction> {
        output.into_transactions()
    }

    /// Reads the first `payee` metadata entry, when the row states one.
    fn payee_of(tx: &RawTransaction) -> Option<&str> {
        tx.metadata.iter().find_map(|entry| match entry.value {
            MetaValue::Text(ref text) if entry.key == "payee" => Some(text.as_str()),
            _ => None,
        })
    }

    /// Maps `column` onto the `payee` metadata key.
    fn payee_map(column: ColumnRef) -> MetadataColumn {
        MetadataColumn {
            key: "payee".to_owned(),
            column,
            ty: MetaColumnType::Text,
        }
    }

    #[test]
    fn import_simple_csv() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path();

        let csv = b"Date,Amount,Description,Payee\n\
                    2025-03-15,50.00,Coffee shop,Java Hut\n\
                    2025-03-16,-120.00,Groceries,\n";
        let mut f = std::fs::File::create(dir.join("statement.csv")).expect("create");
        f.write_all(csv).expect("write");

        let config_json = serde_json::json!({
            "commodity": "AUD",
            "account": "Assets:Bank:Checking",
            "source_dir": dir.to_str().expect("utf8"),
            "source_glob": "*.csv",
            "date_column": "Date",
            "date_format": "%Y-%m-%d",
            "amount_columns": {"style": "single", "column": "Amount"},
            "description_column": "Description",
            "metadata_columns": [{"key": "payee", "column": "Payee"}]
        });
        let config = ImportConfig::from_json_string(config_json.to_string());

        let importer = CsvImporter;
        let txns = transactions(importer.import(config).expect("import should succeed"));

        assert_eq!(txns.len(), 2);

        let t0 = &txns[0];
        assert_eq!(t0.date, Date::new(2025, 3, 15));
        assert_eq!(t0.postings.len(), 1);
        assert_eq!(t0.postings[0].account, "Assets:Bank:Checking");
        assert_eq!(t0.postings[0].amount, Some(Amount::new(dec!(50.00), "AUD")));
        assert_eq!(t0.postings[0].balance, None);
        assert_eq!(t0.description, "Coffee shop");
        assert_eq!(payee_of(t0), Some("Java Hut"));

        let t1 = &txns[1];
        assert_eq!(t1.date, Date::new(2025, 3, 16));
        assert_eq!(t1.postings.len(), 1);
        assert_eq!(t1.postings[0].account, "Assets:Bank:Checking");
        assert_eq!(
            t1.postings[0].amount,
            Some(Amount::new(dec!(-120.00), "AUD"))
        );
        assert_eq!(t1.description, "Groceries");
        assert_eq!(payee_of(t1), None);
    }

    #[test]
    fn source_location_names_file_and_data_row_after_preamble() {
        // Two metadata lines precede the header, skipped via `SkipLines`. The
        // `display` string must count data rows (post-preamble, post-header),
        // not physical file lines — this pins that documented scheme end to
        // end rather than trusting the preamble skip to be a no-op.
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path();

        let csv = b"Statement export\nGenerated 2025-03-01\n\
                    Date,Amount,Description,Payee\n\
                    2025-03-15,50.00,Coffee shop,COFFEE\n\
                    2025-03-16,-120.00,Groceries,ACME\n";
        let path = dir.join("statement.csv");
        let mut f = std::fs::File::create(&path).expect("create");
        f.write_all(csv).expect("write");

        let config_json = serde_json::json!({
            "commodity": "AUD",
            "account": "Assets:Bank:Checking",
            "source_dir": dir.to_str().expect("utf8"),
            "source_glob": "*.csv",
            "preamble": {"strategy": "skip_lines", "lines": 2},
            "date_column": "Date",
            "date_format": "%Y-%m-%d",
            "amount_columns": {"style": "single", "column": "Amount"},
            "description_column": "Description",
            "metadata_columns": [{"key": "payee", "column": "Payee"}]
        });
        let config = ImportConfig::from_json_string(config_json.to_string());

        let importer = CsvImporter;
        let txns = transactions(importer.import(config).expect("import should succeed"));

        assert_eq!(txns.len(), 2);
        let display_path = path.display().to_string();

        let location0 = txns[0]
            .source_location
            .as_ref()
            .expect("source location should be set");
        assert_eq!(location0.display, format!("{display_path} data row 1"));

        let location1 = txns[1]
            .source_location
            .as_ref()
            .expect("source location should be set");
        assert_eq!(location1.display, format!("{display_path} data row 2"));
    }

    #[test]
    fn imports_all_matching_files_in_sorted_order() {
        // Exercises the multi-file loop in `import`: two files match the glob
        // and both parse, so their rows are unioned across files.
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path();

        let header = "Date,Amount,Account Number,,Transaction Type,Transaction Details,Balance,Category,Merchant Name\n";
        let june = format!(
            "{header}27 Jun 25,-4321.00,123456789, ,TRANSFER DEBIT,ACME,0.00,Transfers out,\n"
        );
        let july =
            format!("{header}05 Jul 25,120.00,123456789, ,TRANSFER CREDIT,SALARY,120.00,Income,\n");
        let mut f = std::fs::File::create(dir.join("2025-06.csv")).expect("create june");
        f.write_all(june.as_bytes()).expect("write june");
        let mut g = std::fs::File::create(dir.join("2025-07.csv")).expect("create july");
        g.write_all(july.as_bytes()).expect("write july");

        let cfg = serde_json::json!({
            "account": "Assets:Bank:Checking",
            "source_dir": dir.to_str().expect("utf8"),
            "source_glob": "*.csv",
            "date_column": "Date",
            "date_format": "%d %b %y",
            "amount_columns": { "style": "single", "column": "Amount" },
            "description_column": "Transaction Details",
            "balance_column": "Balance",
            "commodity": "AUD"
        });
        let importer = CsvImporter;
        let txs = transactions(
            importer
                .import(ImportConfig::from_json_string(cfg.to_string()))
                .expect("import"),
        );
        assert_eq!(txs.len(), 2, "one row from each matching file");
        assert_eq!(txs[0].date, Date::new(2025, 6, 27));
        assert_eq!(txs[1].date, Date::new(2025, 7, 5));
    }

    /// An October export, then a full-history one that adds a backdated fee
    /// and drops the estimate. The newer name sorts first.
    const GROWING: [(&str, &str); 2] = [
        ("10102026.csv", "2026-10-10,-5,Estimate\n2026-09-29,7,Pay"),
        (
            "01012027.csv",
            "2026-11-05,9,Pay\n2026-09-30,-1,Fee\n2026-09-29,7,Pay",
        ),
    ];

    #[rstest]
    #[case::separate_by_default(
        false,
        &GROWING,
        &["2026-11-05 Pay", "2026-09-30 Fee", "2026-09-29 Pay", "2026-10-10 Estimate", "2026-09-29 Pay"],
    )]
    #[case::shared_rows_count_once(
        true,
        &GROWING,
        &["2026-11-05 Pay", "2026-09-30 Fee", "2026-09-29 Pay", "2026-10-10 Estimate"],
    )]
    #[case::repeats_within_a_file_stay(
        true,
        &[
            ("a.csv", "2026-01-02,-4,Coffee"),
            ("b.csv", "2026-01-02,-4,Coffee\n2026-01-02,-4,Coffee"),
        ],
        &["2026-01-02 Coffee", "2026-01-02 Coffee"],
    )]
    #[case::the_longest_file_keeps_its_order(
        true,
        &[
            ("a.csv", "2026-01-02,-4,Coffee"),
            ("b.csv", "2026-01-02,-6,Lunch\n2026-01-02,-4,Coffee"),
        ],
        &["2026-01-02 Lunch", "2026-01-02 Coffee"],
    )]
    #[case::a_different_amount_is_another_row(
        true,
        &[
            ("a.csv", "2026-01-02,-4,Coffee"),
            ("b.csv", "2026-01-02,-5,Coffee"),
        ],
        &["2026-01-02 Coffee", "2026-01-02 Coffee"],
    )]
    fn rows_shared_by_overlapping_files(
        #[case] files_overlap: bool,
        #[case] files: &[(&str, &str)],
        #[case] expected: &[&str],
    ) {
        let tmp = tempfile::tempdir().expect("tempdir");
        for (name, rows) in files {
            let text = format!("Date,Amount,Description\n{rows}\n");
            std::fs::write(tmp.path().join(name), text).expect("write statement");
        }
        let cfg = serde_json::json!({
            "account": "Assets:Bank:Checking",
            "source_dir": tmp.path().to_str().expect("utf8"),
            "description_column": "Description",
            "commodity": "AUD",
            "files_overlap": files_overlap,
        });

        let output = CsvImporter
            .import(ImportConfig::from_json_string(cfg.to_string()))
            .expect("import");

        let rows: Vec<String> = transactions(output)
            .iter()
            .map(|tx| {
                let Date {
                    year, month, day, ..
                } = tx.date;
                format!("{year}-{month:02}-{day:02} {}", tx.description)
            })
            .collect();
        assert_eq!(rows, expected);
    }

    #[test]
    fn a_bad_file_is_reported_failed_beside_the_good_one() {
        // One good file and one that matches the glob but is not parseable for
        // this config. The good file's rows still import; the bad file must
        // come back as a failed outcome, or its rows vanish without a trace.
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path();

        let header = "Date,Amount,Account Number,,Transaction Type,Transaction Details,Balance,Category,Merchant Name\n";
        let good = format!(
            "{header}27 Jun 25,-4321.00,123456789, ,TRANSFER DEBIT,ACME,0.00,Transfers out,\n"
        );
        let bad = format!(
            "{header}2025-07-05,120.00,123456789, ,TRANSFER CREDIT,SALARY,120.00,Income,\n"
        );
        let good_path = dir.join("2025-06.csv");
        let bad_path = dir.join("2025-07.csv");
        std::fs::write(&good_path, good).expect("write good");
        std::fs::write(&bad_path, bad).expect("write bad");

        let cfg = serde_json::json!({
            "account": "Assets:Bank:Checking",
            "source_dir": dir.to_str().expect("utf8"),
            "source_glob": "*.csv",
            "date_column": "Date",
            "date_format": "%d %b %y",
            "amount_columns": { "style": "single", "column": "Amount" },
            "description_column": "Transaction Details",
            "balance_column": "Balance",
            "commodity": "AUD"
        });
        let output = CsvImporter
            .import(ImportConfig::from_json_string(cfg.to_string()))
            .expect("import succeeds despite the bad file");

        assert_eq!(output.sources.len(), 2, "one outcome per matching file");
        assert_eq!(
            output.sources[0],
            SourceOutcome::parsed(good_path.display().to_string(), 1)
        );
        let failed = &output.sources[1];
        assert_eq!(failed.source.display, bad_path.display().to_string());
        assert!(
            matches!(
                &failed.status,
                bc_sdk::SourceStatus::Failed { reason } if reason.contains("'Date'")
            ),
            "the bad file fails, naming the column that broke it: {failed:?}"
        );

        let txs = transactions(output);
        assert_eq!(txs.len(), 1, "one row from the good file");
        assert_eq!(txs[0].date, Date::new(2025, 6, 27));
    }

    #[test]
    fn parse_bytes_errors_on_unparsable_content() {
        // `import`'s skip-and-continue path depends on `parse_bytes` returning
        // `Err` for a file that matches the glob but is not valid CSV for the
        // configured columns. This checks that underlying failure directly;
        // `a_bad_file_is_reported_failed_beside_the_good_one` covers the end-to-end skip.
        let importer = CsvImporter;
        let cfg = Config {
            account: "Assets:Bank:Checking".to_owned(),
            date_column: ColumnRef::Name("Date".to_owned()),
            commodity: Some(CommoditySource::Fixed {
                code: "AUD".to_owned(),
            }),
            ..Config::default()
        };
        let result = importer.parse_bytes(b"\x00\x00 not csv", &cfg, "statement.csv");
        assert!(result.is_err());
    }

    /// A profile reading `Date` and `Amount` by name, posting in a fixed
    /// commodity — the shape the row-level date tests exercise.
    fn dated_rows_config() -> Config {
        Config {
            account: "Assets:Bank:Checking".to_owned(),
            date_column: ColumnRef::Name("Date".to_owned()),
            date_format: "%Y-%m-%d".into(),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Name("Amount".to_owned()),
            },
            commodity: Some(CommoditySource::Fixed {
                code: "AUD".to_owned(),
            }),
            ..Config::default()
        }
    }

    #[test]
    fn parse_bytes_skips_an_undated_opening_balance_row() {
        // Real broker exports open with a balance-carrying row that states no
        // date. It is one row's omission, not a broken file.
        let csv = b"Date,Amount,Balance\n\
                    ,,1000.00\n\
                    2025-03-15,50.00,1050.00\n\
                    2025-03-16,-120.00,930.00\n";
        let cfg = Config {
            balance_column: Some(ColumnRef::Name("Balance".to_owned())),
            ..dated_rows_config()
        };

        let txns = CsvImporter
            .parse_bytes(csv, &cfg, "statement.csv")
            .expect("an undated row must not fail the file");

        assert_eq!(txns.len(), 2, "the undated row is skipped, the rest import");
        assert_eq!(txns[0].date, Date::new(2025, 3, 15));
        assert_eq!(txns[1].date, Date::new(2025, 3, 16));
    }

    /// The skip for a dateless row must come *after* the row loop's
    /// `expected_width`/`widest_row` bookkeeping, so an undated first row
    /// still teaches the loop the file's width.
    ///
    /// The undated opening row is wider (3 fields) than the dated rows that
    /// follow (2 fields, no balance). Skipping after bookkeeping (correct)
    /// learns `expected = 3`, so the later, narrower rows resolve the
    /// out-of-range balance column to `None` rather than erroring. Skipping
    /// before bookkeeping would instead learn `expected = 2` from the first
    /// *dated* row, and `cell`'s `idx >= expected` guard would then reject
    /// every row's balance column, failing the whole file.
    #[test]
    fn parse_bytes_learns_row_width_from_an_undated_first_row() {
        let importer = CsvImporter;
        let cfg = Config {
            account: "Liabilities:Bank:Card".to_owned(),
            header: Header::Absent,
            date_column: ColumnRef::Index(0),
            date_format: "%d/%m/%Y".into(),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Index(1),
            },
            balance_column: Some(ColumnRef::Index(2)),
            commodity: Some(CommoditySource::Fixed {
                code: "AUD".to_owned(),
            }),
            ..Config::default()
        };
        let csv = b",,1000.00\n\
                    01/02/2025,50.00\n\
                    02/02/2025,-10.00\n";

        let txns = importer
            .parse_bytes(csv, &cfg, "statement.csv")
            .expect("width learned from the undated row must not fail the file");

        assert_eq!(txns.len(), 2, "the undated opening row is skipped");
        assert_eq!(txns[0].date, Date::new(2025, 2, 1));
        assert_eq!(txns[1].date, Date::new(2025, 2, 2));
    }

    #[test]
    fn parse_bytes_skips_an_undated_row_mid_file() {
        let csv = b"Date,Amount\n\
                    2025-03-15,50.00\n\
                    ,75.00\n\
                    2025-03-16,-120.00\n";

        let txns = CsvImporter
            .parse_bytes(csv, &dated_rows_config(), "statement.csv")
            .expect("an undated row must not fail the file");

        assert_eq!(txns.len(), 2);
        assert_eq!(txns[0].date, Date::new(2025, 3, 15));
        assert_eq!(txns[1].date, Date::new(2025, 3, 16));
    }

    #[test]
    fn parse_bytes_skips_a_row_too_short_to_reach_the_date() {
        // The date sits in the second column, so a one-field row never reaches
        // it. That is the same per-row omission as a blank cell.
        let csv = b"Amount,Date\n\
                    50.00\n\
                    -120.00,2025-03-16\n";

        let txns = CsvImporter
            .parse_bytes(csv, &dated_rows_config(), "statement.csv")
            .expect("a short row must not fail the file");

        assert_eq!(txns.len(), 1);
        assert_eq!(txns[0].date, Date::new(2025, 3, 16));
    }

    #[test]
    fn parse_bytes_still_fails_on_an_unparsable_date() {
        // A date that is present but will not parse is a profile whose
        // date_format does not match the file, which is wrong for every row.
        let csv = b"Date,Amount\n\
                    not-a-date,50.00\n";

        let err = CsvImporter
            .parse_bytes(csv, &dated_rows_config(), "statement.csv")
            .expect_err("an unparsable date is a profile mismatch");

        assert!(
            err.to_string().contains("Date"),
            "the error should name the date column: {err}"
        );
    }

    #[test]
    fn parse_bytes_reads_a_datetime_date_column() {
        // Some exports put a midnight timestamp in the date column. Naming the
        // time directives consumes it; jiff discards the time.
        let csv = b"Date,Amount\n\
                    2025-03-15 00:00:00,50.00\n";
        let cfg = Config {
            date_format: "%Y-%m-%d %H:%M:%S".into(),
            ..dated_rows_config()
        };

        let txns = CsvImporter
            .parse_bytes(csv, &cfg, "statement.csv")
            .expect("a datetime column parses under a datetime format");

        assert_eq!(txns.len(), 1);
        assert_eq!(txns[0].date, Date::new(2025, 3, 15));
    }

    #[test]
    fn parse_bytes_rejects_a_datetime_under_a_bare_date_format() {
        // strptime must consume the whole cell, so the format has to match the
        // value in both directions. This is the diagnostic a profile author
        // meets before reaching for the datetime format above.
        let csv = b"Date,Amount\n\
                    2025-03-15 00:00:00,50.00\n";

        let err = CsvImporter
            .parse_bytes(csv, &dated_rows_config(), "statement.csv")
            .expect_err("a bare date format leaves the time unparsed");

        assert!(
            err.to_string().contains("Date"),
            "the error should name the date column: {err}"
        );
    }

    /// The formats a card issuer's export needs: it spells June in full and
    /// abbreviates every other month, and jiff's `%b` reads only the
    /// abbreviation.
    fn mixed_month_formats() -> crate::config::DateFormats {
        vec!["%d %b %y".to_owned(), "%d %B %y".to_owned()].into()
    }

    #[test]
    fn parse_bytes_reads_mixed_month_spellings_with_several_formats() {
        let csv = b"Date,Amount\n\
                    01 June 26,12.50\n\
                    02 Feb 26,-7.25\n";
        let cfg = Config {
            date_format: mixed_month_formats(),
            ..dated_rows_config()
        };

        let txns = CsvImporter
            .parse_bytes(csv, &cfg, "statement.csv")
            .expect("each row matches one of the formats");

        assert_eq!(txns.len(), 2);
        assert_eq!(txns[0].date, Date::new(2026, 6, 1));
        assert_eq!(txns[1].date, Date::new(2026, 2, 2));
    }

    #[test]
    fn parse_bytes_names_the_cell_and_every_format_when_none_match() {
        let csv = b"Date,Amount\n\
                    2026-02-02,12.50\n";
        let cfg = Config {
            date_format: mixed_month_formats(),
            ..dated_rows_config()
        };

        let err = CsvImporter
            .parse_bytes(csv, &cfg, "statement.csv")
            .expect_err("no format reads an ISO date");

        let msg = err.to_string();
        assert!(
            msg.starts_with("bad value for field 'Date': row 1: '2026-02-02' "),
            "names the column once quoted, the row and the cell: {msg}"
        );
        assert!(
            msg.contains("\"%d %b %y\""),
            "names the first format: {msg}"
        );
        assert!(
            msg.contains("\"%d %B %y\""),
            "names the second format: {msg}"
        );
    }

    #[test]
    fn a_date_metadata_cell_tries_each_format() {
        let cfg = Config {
            date_format: vec!["%d/%m/%Y".to_owned(), "%Y-%m-%d".to_owned()].into(),
            ..typed_third_column_config(crate::config::MetaColumnType::Date)
        };

        let txs = CsvImporter
            .parse_bytes(b"01/02/2025,120.00,2026-01-15\n", &cfg, "statement.csv")
            .expect("the row should import");

        let tx = txs.first().expect("one transaction");
        assert_eq!(tx.date, Date::new(2025, 2, 1));
        assert_eq!(
            tx.metadata.first().expect("one metadata entry").value,
            bc_sdk::MetaValue::Date(Date::new(2026, 1, 15))
        );
    }

    #[test]
    fn import_headerless_csv_by_index() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path();

        let csv = b"01/02/2025,120.00,GENERIC GROCER\n\
                    02/02/2025,-45.00,ACME HARDWARE\n";
        let mut f = std::fs::File::create(dir.join("statement.csv")).expect("create");
        f.write_all(csv).expect("write");

        let config_json = serde_json::json!({
            "commodity": "AUD",
            "account": "Liabilities:Bank:Card",
            "source_dir": dir.to_str().expect("utf8"),
            "source_glob": "*.csv",
            "header": {"kind": "absent"},
            "date_column": 0,
            "date_format": "%d/%m/%Y",
            "amount_columns": {"style": "single", "column": 1},
            "description_column": 2
        });

        let importer = CsvImporter;
        let txns = transactions(
            importer
                .import(ImportConfig::from_json_string(config_json.to_string()))
                .expect("import should succeed"),
        );

        assert_eq!(txns.len(), 2, "no row should be consumed as a header");
        assert_eq!(txns[0].date, Date::new(2025, 2, 1));
        assert_eq!(
            txns[0].postings[0].amount,
            Some(Amount::new(dec!(120.00), "AUD"))
        );
        assert_eq!(txns[0].description, "GENERIC GROCER");
        assert_eq!(txns[1].date, Date::new(2025, 2, 2));
        assert_eq!(
            txns[1].postings[0].amount,
            Some(Amount::new(dec!(-45.00), "AUD"))
        );
    }

    #[test]
    fn import_rejects_named_columns_on_a_headerless_file() {
        // The failure must arrive from config validation, not from the per-file
        // loop — which logs and skips, silently yielding zero transactions.
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path();
        let mut f = std::fs::File::create(dir.join("statement.csv")).expect("create");
        f.write_all(b"01/02/2025,120.00,GENERIC GROCER\n")
            .expect("write");

        let config_json = serde_json::json!({
            "commodity": "AUD",
            "account": "Liabilities:Bank:Card",
            "source_dir": dir.to_str().expect("utf8"),
            "source_glob": "*.csv",
            "header": {"kind": "absent"},
            "date_column": "Date",
            "date_format": "%d/%m/%Y",
            "amount_columns": {"style": "single", "column": 1}
        });

        let importer = CsvImporter;
        let err = importer
            .import(ImportConfig::from_json_string(config_json.to_string()))
            .expect_err("a named column on a headerless file is not importable");
        assert!(
            err.to_string().contains("date_column"),
            "error should name the offending field, got: {err}"
        );
    }

    #[test]
    fn validate_rejects_named_columns_on_a_headerless_file() {
        // Same incoherent combination as `import_rejects_named_columns_on_a_headerless_file`,
        // but exercised through `validate` directly: no file is read, so this
        // must fail from config coherence alone.
        let config_json = serde_json::json!({
            "commodity": "AUD",
            "account": "Liabilities:Bank:Card",
            "source_dir": "unused",
            "source_glob": "*.csv",
            "header": {"kind": "absent"},
            "date_column": "Date",
            "date_format": "%d/%m/%Y",
            "amount_columns": {"style": "single", "column": 1}
        });

        let importer = CsvImporter;
        let err = importer
            .validate(ImportConfig::from_json_string(config_json.to_string()))
            .expect_err("a named column on a headerless file is not importable");
        assert!(
            err.to_string().contains("date_column"),
            "error should name the offending field, got: {err}"
        );
    }

    #[test]
    fn validate_accepts_a_coherent_headerless_config() {
        let config_json = serde_json::json!({
            "commodity": "AUD",
            "account": "Liabilities:Bank:Card",
            "source_dir": "unused",
            "source_glob": "*.csv",
            "header": {"kind": "absent"},
            "date_column": 0,
            "date_format": "%d/%m/%Y",
            "amount_columns": {"style": "single", "column": 1},
            "description_column": 2
        });

        let importer = CsvImporter;
        importer
            .validate(ImportConfig::from_json_string(config_json.to_string()))
            .expect("coherent headerless config should validate");
    }

    #[test]
    fn import_errors_when_no_files_match_glob() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path();

        let cfg = serde_json::json!({
            "account": "Assets:Bank:Checking",
            "source_dir": dir.to_str().expect("utf8"),
            "source_glob": "*.csv",
            "commodity": "AUD"
        });
        let importer = CsvImporter;
        let result = importer.import(ImportConfig::from_json_string(cfg.to_string()));
        assert!(result.is_err());
    }

    #[test]
    fn import_headerless_four_column_with_running_balance() {
        // Shape: date, signed amount, description, running balance. dd/mm/yyyy,
        // quoted fields, a leading '+' on credits.
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path();

        let csv = "01/02/2025,\"+120.00\",\"Repayment/Payment\",\"-1234.56\"\n\
                   02/02/2025,\"-45.00\",\"GENERIC GROCER\",\"-1279.56\"\n";
        let mut f = std::fs::File::create(dir.join("statement.csv")).expect("create");
        f.write_all(csv.as_bytes()).expect("write");

        let config_json = serde_json::json!({
            "commodity": "AUD",
            "account": "Liabilities:Bank:Card",
            "source_dir": dir.to_str().expect("utf8"),
            "source_glob": "*.csv",
            "header": {"kind": "absent"},
            "date_column": 0,
            "date_format": "%d/%m/%Y",
            "amount_columns": {"style": "single", "column": 1},
            "description_column": 2,
            "balance_column": 3
        });

        let importer = CsvImporter;
        let txns = transactions(
            importer
                .import(ImportConfig::from_json_string(config_json.to_string()))
                .expect("import should succeed"),
        );

        assert_eq!(txns.len(), 2);
        assert_eq!(txns[0].date, Date::new(2025, 2, 1));
        assert_eq!(
            txns[0].postings[0].amount,
            Some(Amount::new(dec!(120.00), "AUD"))
        );
        assert_eq!(
            txns[0].postings[0].balance,
            Some(Amount::new(dec!(-1234.56), "AUD"))
        );
        assert_eq!(txns[0].description, "Repayment/Payment");
        assert_eq!(
            txns[1].postings[0].amount,
            Some(Amount::new(dec!(-45.00), "AUD"))
        );
    }

    #[test]
    fn import_headerless_three_column_without_balance() {
        // Shape: date, signed amount, description. Unquoted description with
        // runs of internal whitespace, which `Trim::All` must not collapse.
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path();

        let csv = "03/02/2025,\"-33.03\",GENERIC GROCER - SUBURB    SUBURB NORTH\n";
        let mut f = std::fs::File::create(dir.join("statement.csv")).expect("create");
        f.write_all(csv.as_bytes()).expect("write");

        let config_json = serde_json::json!({
            "commodity": "AUD",
            "account": "Liabilities:Bank:Card",
            "source_dir": dir.to_str().expect("utf8"),
            "source_glob": "*.csv",
            "header": {"kind": "absent"},
            "date_column": 0,
            "date_format": "%d/%m/%Y",
            "amount_columns": {"style": "single", "column": 1},
            "description_column": 2
        });

        let importer = CsvImporter;
        let txns = transactions(
            importer
                .import(ImportConfig::from_json_string(config_json.to_string()))
                .expect("import should succeed"),
        );

        assert_eq!(txns.len(), 1);
        assert_eq!(txns[0].date, Date::new(2025, 2, 3));
        assert_eq!(
            txns[0].postings[0].amount,
            Some(Amount::new(dec!(-33.03), "AUD"))
        );
        assert_eq!(
            txns[0].description,
            "GENERIC GROCER - SUBURB    SUBURB NORTH"
        );
        assert_eq!(txns[0].postings[0].balance, None);
    }

    #[test]
    fn import_headerless_with_a_preamble_to_skip() {
        // The two axes are independent: discard a banner *and* have no header.
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path();

        let csv = "Statement export\n\
                   01/02/2025,120.00,GENERIC GROCER\n";
        let mut f = std::fs::File::create(dir.join("statement.csv")).expect("create");
        f.write_all(csv.as_bytes()).expect("write");

        let config_json = serde_json::json!({
            "commodity": "AUD",
            "account": "Liabilities:Bank:Card",
            "source_dir": dir.to_str().expect("utf8"),
            "source_glob": "*.csv",
            "preamble": {"strategy": "skip_lines", "lines": 1},
            "header": {"kind": "absent"},
            "date_column": 0,
            "date_format": "%d/%m/%Y",
            "amount_columns": {"style": "single", "column": 1},
            "description_column": 2
        });

        let importer = CsvImporter;
        let txns = transactions(
            importer
                .import(ImportConfig::from_json_string(config_json.to_string()))
                .expect("import should succeed"),
        );

        assert_eq!(
            txns.len(),
            1,
            "the banner is discarded, the data row is kept"
        );
        assert_eq!(txns[0].date, Date::new(2025, 2, 1));
    }

    #[test]
    fn import_mixes_named_and_positional_columns_with_a_header() {
        // The header has a blank name, which cannot be addressed by name at all.
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path();

        let csv = "Date,Amount,,Details\n\
                   2025-02-01,120.00,IGNORED,GENERIC GROCER\n";
        let mut f = std::fs::File::create(dir.join("statement.csv")).expect("create");
        f.write_all(csv.as_bytes()).expect("write");

        let config_json = serde_json::json!({
            "commodity": "AUD",
            "account": "Assets:Bank:Checking",
            "source_dir": dir.to_str().expect("utf8"),
            "source_glob": "*.csv",
            "date_column": "Date",
            "date_format": "%Y-%m-%d",
            "amount_columns": {"style": "single", "column": "Amount"},
            "description_column": 3
        });

        let importer = CsvImporter;
        let txns = transactions(
            importer
                .import(ImportConfig::from_json_string(config_json.to_string()))
                .expect("import should succeed"),
        );

        assert_eq!(txns.len(), 1);
        assert_eq!(txns[0].description, "GENERIC GROCER");
        assert_eq!(
            txns[0].postings[0].amount,
            Some(Amount::new(dec!(120.00), "AUD"))
        );
    }

    #[test]
    fn parse_bytes_errors_on_out_of_range_index() {
        // Out-of-range is a parse-time error by design: it cannot be known from
        // the config alone, so `validate` does not and cannot catch it.
        let importer = CsvImporter;
        let cfg = Config {
            account: "Liabilities:Bank:Card".to_owned(),
            header: Header::Absent,
            date_column: ColumnRef::Index(0),
            date_format: "%d/%m/%Y".into(),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Index(9),
            },
            commodity: Some(CommoditySource::Fixed {
                code: "AUD".to_owned(),
            }),
            ..Config::default()
        };
        let result = importer.parse_bytes(b"01/02/2025,120.00\n", &cfg, "statement.csv");
        let err = result.expect_err("column 9 does not exist in a two-column row");
        assert_eq!(err.to_string(), "missing required field: column 9");
    }

    /// The same out-of-range guard applies to a positional *date* column, not
    /// only the amount column: it is what stops the move to `cell` from
    /// turning a misconfigured profile into silently dropped rows.
    #[test]
    fn parse_bytes_errors_on_out_of_range_date_index() {
        let importer = CsvImporter;
        let cfg = Config {
            account: "Liabilities:Bank:Card".to_owned(),
            header: Header::Absent,
            date_column: ColumnRef::Index(5),
            date_format: "%d/%m/%Y".into(),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Index(1),
            },
            commodity: Some(CommoditySource::Fixed {
                code: "AUD".to_owned(),
            }),
            ..Config::default()
        };
        let result = importer.parse_bytes(b"01/02/2025,120.00\n", &cfg, "statement.csv");
        let err = result.expect_err("column 5 does not exist in a two-column row");
        assert_eq!(err.to_string(), "missing required field: column 5");
    }

    /// An out-of-range index on an *optional* column must fail like a required
    /// one, rather than importing a silently blank value.
    ///
    /// Hand-counting indices off a headerless file makes an off-by-one the
    /// likeliest mistake this addressing mode introduces.
    fn headerless_two_column_config() -> Config {
        Config {
            account: "Liabilities:Bank:Card".to_owned(),
            header: Header::Absent,
            date_column: ColumnRef::Index(0),
            date_format: "%d/%m/%Y".into(),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Index(1),
            },
            commodity: Some(CommoditySource::Fixed {
                code: "AUD".to_owned(),
            }),
            ..Config::default()
        }
    }

    /// A three-column headerless profile whose third column carries `ty`
    /// under the key `thing`.
    fn typed_third_column_config(ty: crate::config::MetaColumnType) -> Config {
        Config {
            metadata_columns: vec![crate::config::MetadataColumn {
                key: "thing".to_owned(),
                column: ColumnRef::Index(2),
                ty,
            }],
            ..headerless_two_column_config()
        }
    }

    /// Imports one row and returns the value filed under `thing`.
    fn typed_cell(ty: crate::config::MetaColumnType, cell: &str) -> bc_sdk::MetaValue {
        let cfg = typed_third_column_config(ty);
        let row = format!("01/02/2025,120.00,{cell}\n");
        let txs = CsvImporter
            .parse_bytes(row.as_bytes(), &cfg, "statement.csv")
            .expect("the row should import");
        let tx = txs.first().expect("one transaction");
        tx.metadata
            .first()
            .expect("one metadata entry")
            .value
            .clone()
    }

    #[test]
    fn a_column_is_read_as_the_type_the_profile_states() {
        use crate::config::MetaColumnType as T;

        assert_eq!(
            typed_cell(T::Text, "Java Hut"),
            bc_sdk::MetaValue::Text("Java Hut".to_owned())
        );
        assert_eq!(
            typed_cell(T::Number, "1502.50"),
            bc_sdk::MetaValue::Number(dec!(1502.50))
        );
        assert_eq!(
            typed_cell(T::Boolean, "TRUE"),
            bc_sdk::MetaValue::Boolean(true)
        );
        assert_eq!(
            typed_cell(T::Date, "15/01/2026"),
            bc_sdk::MetaValue::Date(Date::new(2026, 1, 15))
        );
        assert_eq!(
            typed_cell(T::Timestamp, "2026-01-15T09:30:00Z"),
            bc_sdk::MetaValue::Timestamp("2026-01-15T09:30:00Z".to_owned())
        );
        assert_eq!(
            typed_cell(T::Amount, "42.00"),
            bc_sdk::MetaValue::Amount(Amount::new(dec!(42.00), "AUD"))
        );
        assert_eq!(
            typed_cell(T::Account, "Assets:Bank:Savings"),
            bc_sdk::MetaValue::Account("Assets:Bank:Savings".to_owned())
        );
    }

    /// An annotation is worth less than the row it annotates, so a cell that
    /// will not carry its stated type is filed as text. The host then reads
    /// that text against the key's registered type and flags it for repair.
    #[test]
    fn a_cell_that_will_not_carry_its_stated_type_is_filed_as_text() {
        assert_eq!(
            typed_cell(crate::config::MetaColumnType::Number, "not-a-number"),
            bc_sdk::MetaValue::Text("not-a-number".to_owned())
        );
    }

    /// A number is a bare quantity; a cell naming what it counts is an
    /// amount, and only the `amount` type reads a denomination.
    #[test]
    fn a_denominated_cell_is_not_a_number() {
        assert_eq!(
            typed_cell(crate::config::MetaColumnType::Number, "5 BTC"),
            bc_sdk::MetaValue::Text("5 BTC".to_owned())
        );
        assert_eq!(
            typed_cell(crate::config::MetaColumnType::Number, "$5"),
            bc_sdk::MetaValue::Text("$5".to_owned())
        );
        assert_eq!(
            typed_cell(crate::config::MetaColumnType::Amount, "5 AUD"),
            bc_sdk::MetaValue::Amount(Amount::new(dec!(5), "AUD"))
        );
    }

    /// The host reads a stated timestamp strictly and takes an unparsable one
    /// as the plugin's own defect, failing the whole file. The cell has to be
    /// read here so that one bad annotation costs only itself.
    #[test]
    fn a_timestamp_cell_that_is_not_rfc_3339_is_filed_as_text() {
        assert_eq!(
            typed_cell(crate::config::MetaColumnType::Timestamp, "15/01/2026"),
            bc_sdk::MetaValue::Text("15/01/2026".to_owned())
        );
    }

    #[test]
    fn a_blank_mapped_cell_states_nothing() {
        let cfg = typed_third_column_config(crate::config::MetaColumnType::Text);
        let txs = CsvImporter
            .parse_bytes(b"01/02/2025,120.00,\n", &cfg, "statement.csv")
            .expect("the row should import");
        assert_eq!(txs.first().expect("one transaction").metadata, vec![]);
    }

    #[test]
    fn mapped_columns_keep_the_order_the_profile_states() {
        let cfg = Config {
            metadata_columns: vec![
                payee_map(ColumnRef::Index(2)),
                crate::config::MetadataColumn {
                    key: "note".to_owned(),
                    column: ColumnRef::Index(3),
                    ty: crate::config::MetaColumnType::Text,
                },
            ],
            ..headerless_two_column_config()
        };
        let txs = CsvImporter
            .parse_bytes(
                b"01/02/2025,120.00,Java Hut,paid by card\n",
                &cfg,
                "statement.csv",
            )
            .expect("the row should import");
        let keys: Vec<&str> = txs
            .first()
            .expect("one transaction")
            .metadata
            .iter()
            .map(|e| e.key.as_str())
            .collect();
        assert_eq!(keys, vec!["payee", "note"]);
    }

    /// One cell can be filed under two keys: a mapping annotates rather than
    /// claiming a column, so the second mapping is not redundant.
    #[test]
    fn one_column_can_be_filed_under_two_keys() {
        let cfg = Config {
            metadata_columns: vec![
                payee_map(ColumnRef::Index(2)),
                crate::config::MetadataColumn {
                    key: "merchant".to_owned(),
                    column: ColumnRef::Index(2),
                    ty: crate::config::MetaColumnType::Text,
                },
            ],
            ..headerless_two_column_config()
        };
        let txs = CsvImporter
            .parse_bytes(b"01/02/2025,120.00,Java Hut\n", &cfg, "statement.csv")
            .expect("the row should import");
        let entries: Vec<(&str, &str)> = txs
            .first()
            .expect("one transaction")
            .metadata
            .iter()
            .filter_map(|entry| match entry.value {
                MetaValue::Text(ref text) => Some((entry.key.as_str(), text.as_str())),
                _ => None,
            })
            .collect();
        assert_eq!(
            entries,
            vec![("payee", "Java Hut"), ("merchant", "Java Hut")]
        );
    }

    #[test]
    fn parse_bytes_errors_on_out_of_range_payee_index() {
        let cfg = Config {
            metadata_columns: vec![payee_map(ColumnRef::Index(9))],
            ..headerless_two_column_config()
        };
        let result = CsvImporter.parse_bytes(b"01/02/2025,120.00\n", &cfg, "statement.csv");
        let err = result.expect_err("column 9 does not exist in a two-column row");
        assert_eq!(err.to_string(), "missing required field: column 9");
    }

    #[test]
    fn parse_bytes_errors_on_out_of_range_description_index() {
        let cfg = Config {
            description_column: Some(ColumnRef::Index(9)),
            ..headerless_two_column_config()
        };
        let result = CsvImporter.parse_bytes(b"01/02/2025,120.00\n", &cfg, "statement.csv");
        let err = result.expect_err("column 9 does not exist in a two-column row");
        assert_eq!(err.to_string(), "missing required field: column 9");
    }

    #[test]
    fn parse_bytes_errors_on_out_of_range_reference_index() {
        let cfg = Config {
            reference_column: Some(ColumnRef::Index(9)),
            ..headerless_two_column_config()
        };
        let result = CsvImporter.parse_bytes(b"01/02/2025,120.00\n", &cfg, "statement.csv");
        let err = result.expect_err("column 9 does not exist in a two-column row");
        assert_eq!(err.to_string(), "missing required field: column 9");
    }

    /// A name-addressed optional column absent from the header is likewise a
    /// configuration error rather than a silently blank value.
    #[test]
    fn parse_bytes_errors_on_an_absent_optional_column_name() {
        let cfg = Config {
            account: "Liabilities:Bank:Card".to_owned(),
            header: Header::Present,
            date_column: ColumnRef::Name("Date".to_owned()),
            date_format: "%d/%m/%Y".into(),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Name("Amount".to_owned()),
            },
            description_column: Some(ColumnRef::Name("Narrative".to_owned())),
            commodity: Some(CommoditySource::Fixed {
                code: "AUD".to_owned(),
            }),
            ..Config::default()
        };
        let result =
            CsvImporter.parse_bytes(b"Date,Amount\n01/02/2025,120.00\n", &cfg, "statement.csv");
        let err = result.expect_err("'Narrative' is not in the header");
        assert_eq!(err.to_string(), "missing required field: 'Narrative'");
    }

    /// An optional column that resolves but holds an empty cell is still
    /// absent, not an error — only unresolvable references fail.
    #[test]
    fn parse_bytes_treats_an_empty_optional_cell_as_absent() {
        let importer = CsvImporter;
        let cfg = Config {
            account: "Liabilities:Bank:Card".to_owned(),
            header: Header::Absent,
            date_column: ColumnRef::Index(0),
            date_format: "%d/%m/%Y".into(),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Index(1),
            },
            metadata_columns: vec![payee_map(ColumnRef::Index(2))],
            commodity: Some(CommoditySource::Fixed {
                code: "AUD".to_owned(),
            }),
            ..Config::default()
        };

        let txs = importer
            .parse_bytes(b"01/02/2025,120.00,\n", &cfg, "statement.csv")
            .expect("an empty payee cell is not an error");
        assert_eq!(txs.len(), 1);
        assert_eq!(payee_of(&txs[0]), None);
    }

    /// Split debit/credit columns must work under positional addressing.
    #[test]
    fn parse_bytes_handles_headerless_split_debit_credit() {
        let importer = CsvImporter;
        let cfg = Config {
            account: "Liabilities:Bank:Card".to_owned(),
            header: Header::Absent,
            date_column: ColumnRef::Index(0),
            date_format: "%d/%m/%Y".into(),
            amount_columns: AmountColumns::SplitDebitCredit {
                debit_column: ColumnRef::Index(1),
                credit_column: ColumnRef::Index(2),
            },
            commodity: Some(CommoditySource::Fixed {
                code: "AUD".to_owned(),
            }),
            ..Config::default()
        };

        let data = b"01/02/2025,33.03,\n02/02/2025,,369.00\n";
        let txs = importer
            .parse_bytes(data, &cfg, "statement.csv")
            .expect("split debit/credit by index should parse");

        assert_eq!(txs.len(), 2);
        // A positive debit figure is money out, so it is negated.
        assert_eq!(
            txs[0].postings[0].amount,
            Some(Amount::new(dec!(-33.03), "AUD"))
        );
        assert_eq!(
            txs[1].postings[0].amount,
            Some(Amount::new(dec!(369.00), "AUD"))
        );
    }

    /// Both split columns populated in one row is a per-row parse error, and
    /// the message must name the columns by their positional description.
    #[test]
    fn parse_bytes_rejects_both_split_columns_populated_by_index() {
        let importer = CsvImporter;
        let cfg = Config {
            account: "Liabilities:Bank:Card".to_owned(),
            header: Header::Absent,
            date_column: ColumnRef::Index(0),
            date_format: "%d/%m/%Y".into(),
            amount_columns: AmountColumns::SplitDebitCredit {
                debit_column: ColumnRef::Index(1),
                credit_column: ColumnRef::Index(2),
            },
            commodity: Some(CommoditySource::Fixed {
                code: "AUD".to_owned(),
            }),
            ..Config::default()
        };

        let result = importer.parse_bytes(b"01/02/2025,33.03,369.00\n", &cfg, "statement.csv");
        let err = result.expect_err("a row cannot be both a debit and a credit");
        assert_eq!(
            err.to_string(),
            "parse error: both column 1 and column 2 are populated in the same row"
        );
    }

    /// Neither split column populated names both columns in the error.
    #[test]
    fn parse_bytes_rejects_neither_split_column_populated_by_index() {
        let importer = CsvImporter;
        let cfg = Config {
            account: "Liabilities:Bank:Card".to_owned(),
            header: Header::Absent,
            date_column: ColumnRef::Index(0),
            date_format: "%d/%m/%Y".into(),
            amount_columns: AmountColumns::SplitDebitCredit {
                debit_column: ColumnRef::Index(1),
                credit_column: ColumnRef::Index(2),
            },
            commodity: Some(CommoditySource::Fixed {
                code: "AUD".to_owned(),
            }),
            ..Config::default()
        };

        let result = importer.parse_bytes(b"01/02/2025,,\n", &cfg, "statement.csv");
        let err = result.expect_err("a row must be either a debit or a credit");
        assert_eq!(
            err.to_string(),
            "missing required field: column 1 or column 2"
        );
    }

    #[test]
    fn import_takes_the_commodity_from_a_named_column() {
        let csv = "Date,Coin,Change\n\
                   2025-01-02,BTC,0.25000000\n\
                   2025-01-03,ETH,-1.50000000\n";
        let cfg = Config {
            account: "Assets:Crypto:Exchange".to_owned(),
            date_column: ColumnRef::Name("Date".to_owned()),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Name("Change".to_owned()),
            },
            commodity: Some(CommoditySource::Column {
                column: ColumnRef::Name("Coin".to_owned()),
            }),
            ..Config::default()
        };
        let txs = CsvImporter
            .parse_bytes(csv.as_bytes(), &cfg, "test.csv")
            .expect("parses");
        assert_eq!(
            txs[0].postings[0].amount,
            Some(Amount::new(dec!(0.25000000), "BTC"))
        );
        assert_eq!(
            txs[1].postings[0].amount,
            Some(Amount::new(dec!(-1.50000000), "ETH"))
        );
    }

    #[test]
    fn import_takes_the_commodity_from_an_indexed_column() {
        let csv = "2025-01-02,BTC,0.25\n";
        let cfg = Config {
            account: "Assets:Crypto:Exchange".to_owned(),
            header: Header::Absent,
            date_column: ColumnRef::Index(0),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Index(2),
            },
            commodity: Some(CommoditySource::Column {
                column: ColumnRef::Index(1),
            }),
            ..Config::default()
        };
        let txs = CsvImporter
            .parse_bytes(csv.as_bytes(), &cfg, "test.csv")
            .expect("parses");
        assert_eq!(
            txs[0].postings[0].amount,
            Some(Amount::new(dec!(0.25), "BTC"))
        );
    }

    /// `Column` asserts every row names a commodity, so a blank cell is
    /// malformed input rather than a default.
    #[test]
    fn import_rejects_a_blank_commodity_cell() {
        let csv = "Date,Coin,Change\n2025-01-02,,0.25\n";
        let cfg = Config {
            account: "Assets:Crypto:Exchange".to_owned(),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Name("Change".to_owned()),
            },
            commodity: Some(CommoditySource::Column {
                column: ColumnRef::Name("Coin".to_owned()),
            }),
            ..Config::default()
        };
        let msg = CsvImporter
            .parse_bytes(csv.as_bytes(), &cfg, "test.csv")
            .expect_err("a blank commodity cell is malformed")
            .to_string();
        assert!(msg.contains("Coin"), "should name the column: {msg}");
    }

    #[test]
    fn import_still_applies_a_fixed_commodity_to_every_row() {
        let csv = "Date,Amount\n2025-01-02,50.00\n2025-01-03,-20.00\n";
        let cfg = Config {
            account: "Assets:Bank:Checking".to_owned(),
            ..Config::default()
        };
        let txs = CsvImporter
            .parse_bytes(csv.as_bytes(), &cfg, "test.csv")
            .expect("parses");
        assert_eq!(
            txs[0].postings[0].amount,
            Some(Amount::new(dec!(50.00), "AUD"))
        );
        assert_eq!(
            txs[1].postings[0].amount,
            Some(Amount::new(dec!(-20.00), "AUD"))
        );
    }

    /// The old i64 minor-units wire format could not carry this; real exports do.
    #[test]
    fn import_carries_an_eighteen_decimal_amount_above_the_old_ceiling() {
        let csv = "Date,Coin,Change\n2025-01-02,ETH,123.456789012345678\n";
        let cfg = Config {
            account: "Assets:Crypto:Exchange".to_owned(),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Name("Change".to_owned()),
            },
            commodity: Some(CommoditySource::Column {
                column: ColumnRef::Name("Coin".to_owned()),
            }),
            ..Config::default()
        };
        let txs = CsvImporter
            .parse_bytes(csv.as_bytes(), &cfg, "test.csv")
            .expect("parses");
        let amount = txs[0].postings[0].amount.as_ref().expect("has an amount");
        assert_eq!(amount.value.to_string(), "123.456789012345678");
    }

    /// A split column addressed by a name absent from the header is a
    /// configuration error, not an empty cell that collapses to "neither".
    #[test]
    fn parse_bytes_errors_when_a_split_column_name_is_absent() {
        let importer = CsvImporter;
        let cfg = Config {
            account: "Liabilities:Bank:Card".to_owned(),
            header: Header::Present,
            date_column: ColumnRef::Name("Date".to_owned()),
            date_format: "%d/%m/%Y".into(),
            amount_columns: AmountColumns::SplitDebitCredit {
                debit_column: ColumnRef::Name("Debit".to_owned()),
                credit_column: ColumnRef::Name("Missing".to_owned()),
            },
            commodity: Some(CommoditySource::Fixed {
                code: "AUD".to_owned(),
            }),
            ..Config::default()
        };

        let result = importer.parse_bytes(b"Date,Debit\n01/02/2025,33.03\n", &cfg, "statement.csv");
        let err = result.expect_err("the credit column is not in the header");
        assert_eq!(err.to_string(), "missing required field: 'Missing'");
    }

    /// A trade row: base quantity in, quote total out, fee in the quote asset.
    #[test]
    fn import_emits_a_posting_per_configured_leg() {
        let csv = "Date,Base,Quote,Quantity,Total,Fees\n\
                   2025-01-02,BTC,AUD,0.50000000,32000.00,25.00\n";
        let cfg = Config {
            account: "Assets:Crypto:Exchange".to_owned(),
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
        let txs = CsvImporter
            .parse_bytes(csv.as_bytes(), &cfg, "test.csv")
            .expect("parses");
        assert_eq!(txs[0].postings.len(), 3);
        assert_eq!(
            txs[0].postings[0].amount,
            Some(Amount::new(dec!(0.50000000), "BTC"))
        );
        assert_eq!(
            txs[0].postings[1].amount,
            Some(Amount::new(dec!(-32000.00), "AUD"))
        );
        assert_eq!(txs[0].postings[1].account, "Assets:Crypto:Exchange");
        assert_eq!(
            txs[0].postings[2].amount,
            Some(Amount::new(dec!(25.00), "AUD"))
        );
        assert_eq!(txs[0].postings[2].account, "Expenses:Fees");
    }

    /// A blank fee cell is the normal shape of a fee column, not an error.
    #[test]
    fn import_omits_an_extra_leg_whose_amount_cell_is_blank() {
        let csv = "Date,Base,Quote,Quantity,Fees\n\
                   2025-01-02,BTC,AUD,0.50000000,\n";
        let cfg = Config {
            account: "Assets:Crypto:Exchange".to_owned(),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Name("Quantity".to_owned()),
            },
            commodity: Some(CommoditySource::Column {
                column: ColumnRef::Name("Base".to_owned()),
            }),
            extra_legs: vec![LegSpec {
                account: "Expenses:Fees".to_owned(),
                amount_columns: AmountColumns::Single {
                    column: ColumnRef::Name("Fees".to_owned()),
                },
                commodity: CommoditySource::Column {
                    column: ColumnRef::Name("Quote".to_owned()),
                },
                negate: false,
                unknown: BTreeMap::new(),
            }],
            ..Config::default()
        };
        let txs = CsvImporter
            .parse_bytes(csv.as_bytes(), &cfg, "test.csv")
            .expect("parses");
        assert_eq!(txs[0].postings.len(), 1);
    }

    /// A cell's own code is stripped, and the row posts in the configured
    /// commodity whether the two agree or not. The disagreement is a warning,
    /// which is not observable here; the parsed values are.
    #[test]
    fn import_reads_cells_that_state_a_denomination() {
        let csv = "Date,Amount\n\
                   2025-01-02,USD 5.00\n\
                   2025-01-03,500 AUD\n";
        let cfg = Config {
            account: "Assets:Bank:Checking".to_owned(),
            ..Config::default()
        };
        let txs = CsvImporter
            .parse_bytes(csv.as_bytes(), &cfg, "test.csv")
            .expect("parses");
        assert_eq!(
            txs[0].postings[0].amount,
            Some(Amount::new(dec!(5.00), "AUD"))
        );
        assert_eq!(
            txs[1].postings[0].amount,
            Some(Amount::new(dec!(500), "AUD"))
        );
    }

    #[test]
    fn import_reads_a_balance_cell_that_states_a_denomination() {
        let csv = "Date,Amount,Balance\n\
                   2025-01-02,5.00,AUD 105.00\n";
        let cfg = Config {
            account: "Assets:Bank:Checking".to_owned(),
            balance_column: Some(ColumnRef::Name("Balance".to_owned())),
            ..Config::default()
        };
        let txs = CsvImporter
            .parse_bytes(csv.as_bytes(), &cfg, "test.csv")
            .expect("parses");
        assert_eq!(
            txs[0].postings[0].balance,
            Some(Amount::new(dec!(105.00), "AUD"))
        );
    }

    #[test]
    fn import_reads_an_amount_metadata_cell_that_states_a_denomination() {
        let csv = "Date,Amount,Fee\n\
                   2025-01-02,5.00,$0.10\n";
        let cfg = Config {
            account: "Assets:Bank:Checking".to_owned(),
            metadata_columns: vec![MetadataColumn {
                key: "fee".to_owned(),
                column: ColumnRef::Name("Fee".to_owned()),
                ty: MetaColumnType::Amount,
            }],
            ..Config::default()
        };
        let txs = CsvImporter
            .parse_bytes(csv.as_bytes(), &cfg, "test.csv")
            .expect("parses");
        assert_eq!(
            txs[0].metadata[0].value,
            MetaValue::Amount(Amount::new(dec!(0.10), "AUD"))
        );
    }

    /// The alias table applies to the primary commodity column, by row date.
    #[test]
    fn import_aliases_a_column_commodity_by_row_date() {
        let csv = "Date,Coin,Quantity\n\
                   2023-06-01,FOO,1.0\n\
                   2024-06-01,FOO,2.0\n";
        let cfg = Config {
            account: "Assets:Crypto:Exchange".to_owned(),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Name("Quantity".to_owned()),
            },
            commodity: Some(CommoditySource::Column {
                column: ColumnRef::Name("Coin".to_owned()),
            }),
            commodity_aliases: vec![alias("FOO", "BAR", Some("2024-01-01"))],
            ..Config::default()
        };
        let txs = CsvImporter
            .parse_bytes(csv.as_bytes(), &cfg, "test.csv")
            .expect("parses");
        assert_eq!(
            txs[0].postings[0].amount,
            Some(Amount::new(dec!(1.0), "FOO"))
        );
        assert_eq!(
            txs[1].postings[0].amount,
            Some(Amount::new(dec!(2.0), "BAR"))
        );
    }

    #[test]
    fn import_aliases_a_fixed_commodity() {
        let csv = "Date,Amount\n2025-01-02,5.00\n";
        let cfg = Config {
            account: "Assets:Bank:Checking".to_owned(),
            commodity: Some(CommoditySource::Fixed {
                code: "$".to_owned(),
            }),
            commodity_aliases: vec![alias("$", "AUD", None)],
            ..Config::default()
        };
        let txs = CsvImporter
            .parse_bytes(csv.as_bytes(), &cfg, "test.csv")
            .expect("parses");
        assert_eq!(
            txs[0].postings[0].amount,
            Some(Amount::new(dec!(5.00), "AUD"))
        );
    }

    #[test]
    fn import_aliases_an_extra_leg_column_commodity() {
        let csv = "Date,Base,Quote,Quantity,Fees\n\
                   2025-01-02,BTC,$,0.50000000,25.00\n";
        let cfg = Config {
            account: "Assets:Crypto:Exchange".to_owned(),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Name("Quantity".to_owned()),
            },
            commodity: Some(CommoditySource::Column {
                column: ColumnRef::Name("Base".to_owned()),
            }),
            commodity_aliases: vec![alias("$", "AUD", None)],
            extra_legs: vec![LegSpec {
                account: "Expenses:Fees".to_owned(),
                amount_columns: AmountColumns::Single {
                    column: ColumnRef::Name("Fees".to_owned()),
                },
                commodity: CommoditySource::Column {
                    column: ColumnRef::Name("Quote".to_owned()),
                },
                negate: false,
                unknown: BTreeMap::new(),
            }],
            ..Config::default()
        };
        let txs = CsvImporter
            .parse_bytes(csv.as_bytes(), &cfg, "test.csv")
            .expect("parses");
        assert_eq!(
            txs[0].postings[1].amount,
            Some(Amount::new(dec!(25.00), "AUD"))
        );
    }

    #[test]
    fn import_negates_an_extra_leg_when_configured() {
        let csv = "Date,Base,Quote,Quantity,Total\n\
                   2025-01-02,BTC,AUD,0.50000000,32000.00\n";
        let cfg = Config {
            account: "Assets:Crypto:Exchange".to_owned(),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Name("Quantity".to_owned()),
            },
            commodity: Some(CommoditySource::Column {
                column: ColumnRef::Name("Base".to_owned()),
            }),
            extra_legs: vec![LegSpec {
                account: "Assets:Crypto:Exchange".to_owned(),
                amount_columns: AmountColumns::Single {
                    column: ColumnRef::Name("Total".to_owned()),
                },
                commodity: CommoditySource::Column {
                    column: ColumnRef::Name("Quote".to_owned()),
                },
                negate: true,
                unknown: BTreeMap::new(),
            }],
            ..Config::default()
        };
        let txs = CsvImporter
            .parse_bytes(csv.as_bytes(), &cfg, "test.csv")
            .expect("parses");
        assert_eq!(
            txs[0].postings[1].amount,
            Some(Amount::new(dec!(-32000.00), "AUD"))
        );
    }

    /// An extra leg with an amount but no commodity is malformed; it costs the
    /// leg, not the row.
    #[test]
    fn import_drops_an_extra_leg_with_a_blank_commodity_cell() {
        let csv = "Date,Base,Quote,Quantity,Fees\n\
                   2025-01-02,BTC,,0.50000000,25.00\n";
        let cfg = Config {
            account: "Assets:Crypto:Exchange".to_owned(),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Name("Quantity".to_owned()),
            },
            commodity: Some(CommoditySource::Column {
                column: ColumnRef::Name("Base".to_owned()),
            }),
            extra_legs: vec![LegSpec {
                account: "Expenses:Fees".to_owned(),
                amount_columns: AmountColumns::Single {
                    column: ColumnRef::Name("Fees".to_owned()),
                },
                commodity: CommoditySource::Column {
                    column: ColumnRef::Name("Quote".to_owned()),
                },
                negate: false,
                unknown: BTreeMap::new(),
            }],
            ..Config::default()
        };
        let txs = CsvImporter
            .parse_bytes(csv.as_bytes(), &cfg, "test.csv")
            .expect("the row still parses");
        assert_eq!(txs[0].postings.len(), 1);
    }

    #[test]
    fn parses_a_header_carrying_trailing_prose() {
        // Broker A's export glues explanatory prose onto the last column name,
        // and the prose contains an unquoted comma: the header parses as 5
        // fields where every data row has 4. The last real column name is
        // corrupted too ("Balance <as at settlement date"), so the balance must
        // be addressed by index — mixed addressing, legal under Header::Present.
        let csv =
            b"Date,Description,Amount,Balance <as at settlement date, includes pending items>\n\
                    2025-03-15,Alpha Holdings purchase,-500.00,1234.56\n\
                    2025-03-16,Delta Corp dividend,25.00,1259.56\n";

        let cfg = Config {
            account: "Assets:BrokerA:123456789".to_owned(),
            date_column: ColumnRef::Name("Date".to_owned()),
            description_column: Some(ColumnRef::Name("Description".to_owned())),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Name("Amount".to_owned()),
            },
            balance_column: Some(ColumnRef::Index(3)),
            ..Config::default()
        };

        let txns = CsvImporter
            .parse_bytes(csv, &cfg, "brokera.csv")
            .expect("a ragged header must not fail the file");

        assert_eq!(txns.len(), 2);
        assert_eq!(txns[0].date, Date::new(2025, 3, 15));
        assert_eq!(
            txns[0].postings[0].amount,
            Some(Amount::new(dec!(-500.00), "AUD"))
        );
        assert_eq!(
            txns[0].postings[0].balance,
            Some(Amount::new(dec!(1234.56), "AUD"))
        );
        assert_eq!(txns[1].description, "Delta Corp dividend");
        assert_eq!(
            txns[1].postings[0].balance,
            Some(Amount::new(dec!(1259.56), "AUD"))
        );
    }

    #[test]
    fn an_optional_column_absent_from_a_short_row_is_none() {
        // Under strict parsing a row could never be short, so this is new
        // territory rather than a regression. Warn, don't block.
        let csv = b"Date,Amount,Payee\n\
                    2025-03-15,50.00,Java Hut\n\
                    2025-03-16,-20.00\n";

        let cfg = Config {
            account: "Assets:Bank:Checking".to_owned(),
            metadata_columns: vec![payee_map(ColumnRef::Name("Payee".to_owned()))],
            ..Config::default()
        };

        let txns = CsvImporter
            .parse_bytes(csv, &cfg, "short.csv")
            .expect("a short row must not fail the file");

        assert_eq!(txns.len(), 2);
        assert_eq!(payee_of(&txns[0]), Some("Java Hut"));
        assert_eq!(payee_of(&txns[1]), None);
    }

    #[test]
    fn a_ragged_first_row_sets_the_expected_width_wrongly() {
        // Stated limitation: the expected width is learned from the first data
        // row, so if that row is the outlier the rest of the file warns. The
        // per-row warnings make this loud rather than silent, and no known
        // export has this shape. Rows still parse; only the diagnostics suffer.
        let csv = b"Date,Amount,Payee\n\
                    2025-03-15,50.00\n\
                    2025-03-16,-20.00,Java Hut\n";

        let cfg = Config {
            account: "Assets:Bank:Checking".to_owned(),
            metadata_columns: vec![payee_map(ColumnRef::Name("Payee".to_owned()))],
            ..Config::default()
        };

        let txns = CsvImporter
            .parse_bytes(csv, &cfg, "outlier.csv")
            .expect("rows still parse");

        assert_eq!(txns.len(), 2);
        assert_eq!(payee_of(&txns[0]), None);
        assert_eq!(payee_of(&txns[1]), Some("Java Hut"));
    }

    #[test]
    fn a_ragged_first_row_fails_a_positional_optional_column() {
        // The positional half of `a_ragged_first_row_sets_the_expected_width_wrongly`
        // on the identical file. A name resolved from the header proves the
        // profile matches the file, so the width guard is skipped and the rows
        // parse; a bare index has no such proof, so the too-narrow width learned
        // from the outlier first row makes column 2 look absent from every row.
        // The asymmetry is deliberate: exempting indices too would resurrect the
        // silent-wrong-data failure `an_optional_column_beyond_every_row_is_an_error`
        // pins.
        let csv = b"Date,Amount,Payee\n\
                    2025-03-15,50.00\n\
                    2025-03-16,-20.00,Java Hut\n";

        let cfg = Config {
            account: "Assets:Bank:Checking".to_owned(),
            metadata_columns: vec![payee_map(ColumnRef::Index(2))],
            ..Config::default()
        };

        let err = CsvImporter
            .parse_bytes(csv, &cfg, "outlier.csv")
            .expect_err("a positional column beyond the learned width must fail");

        assert_eq!(err.to_string(), "missing required field: column 2");
    }

    #[test]
    fn an_optional_column_beyond_every_row_is_an_error() {
        // Absent from *one* row is a per-row omission; absent from *every* row
        // means the profile does not match the file. Degrading that to None
        // would resurrect the silent-wrong-data failure #397 is about.
        let csv = b"Date,Amount\n\
                    2025-03-15,50.00\n";

        let cfg = Config {
            account: "Assets:Bank:Checking".to_owned(),
            metadata_columns: vec![payee_map(ColumnRef::Index(5))],
            ..Config::default()
        };

        let err = CsvImporter
            .parse_bytes(csv, &cfg, "narrow.csv")
            .expect_err("a column present in no row must fail");

        assert_eq!(err.to_string(), "missing required field: column 5");
    }

    #[test]
    fn a_named_column_beyond_every_row_is_an_error() {
        // The positional half of this is `an_optional_column_beyond_every_row_is_an_error`.
        // A name resolves against the header, which trailing prose makes wider
        // than the data, so a name can denote a column no row carries. Reading
        // it as a per-row omission would leave `payee` silently None for the
        // whole file — the silent-wrong-data failure #397 is about.
        let csv = b"Date,Amount,Notes prose, more prose\n\
                    2025-03-15,50.00,ok\n\
                    2025-03-16,-20.00,ok\n";

        let cfg = Config {
            account: "Assets:Bank:Checking".to_owned(),
            metadata_columns: vec![payee_map(ColumnRef::Name("more prose".to_owned()))],
            ..Config::default()
        };

        let err = CsvImporter
            .parse_bytes(csv, &cfg, "prose.csv")
            .expect_err("a named column present in no row must fail");

        assert_eq!(
            err.to_string(),
            "bad value for field 'metadata_columns[0].column': the header names 'more prose' at \
             column 3, but no data row is that wide; the profile does not match the file"
        );
    }

    #[test]
    fn a_named_extra_leg_column_beyond_every_row_is_an_error() {
        // The same guard reaching an extra leg, where a silent None is worse
        // still: `parse_amount` returning None drops the leg from every row
        // without a diagnostic. Mirrors
        // `import_fails_when_extra_leg_split_columns_are_beyond_every_row` for
        // names.
        let csv = b"Date,Quantity,Fees prose, more prose\n\
                    2025-01-02,0.50000000,ok\n";

        let cfg = Config {
            account: "Assets:Crypto:Exchange".to_owned(),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Name("Quantity".to_owned()),
            },
            extra_legs: vec![LegSpec {
                account: "Expenses:Fees".to_owned(),
                amount_columns: AmountColumns::Single {
                    column: ColumnRef::Name("more prose".to_owned()),
                },
                commodity: CommoditySource::Fixed {
                    code: "AUD".to_owned(),
                },
                negate: false,
                unknown: BTreeMap::new(),
            }],
            ..Config::default()
        };

        let err = CsvImporter
            .parse_bytes(csv, &cfg, "prose.csv")
            .expect_err("a named leg column present in no row must fail");

        assert!(
            err.to_string()
                .contains("extra_legs[0].amount_columns.column"),
            "the error must name the leg's field, got: {err}"
        );
    }

    #[test]
    fn a_duplicate_header_name_a_field_addresses_fails_the_import() {
        // #397's shape, end to end: the unit tests pin HeaderMap::build, this
        // pins the wiring that carries its error out of parse_bytes.
        let csv = b"Date,Balance,Income,Value,Income\n\
                    2025-03-15,1000.00,50.00,10.00,25.00\n";

        let cfg = Config {
            account: "Assets:Bank:Checking".to_owned(),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Name("Income".to_owned()),
            },
            ..Config::default()
        };

        let err = CsvImporter
            .parse_bytes(csv, &cfg, "duplicate.csv")
            .expect_err("an addressed duplicate must fail the file");

        assert_eq!(
            err.to_string(),
            "invalid import configuration: amount_columns.column names 'Income', which \
             appears at columns 2 and 4; address it by zero-based index instead"
        );
    }

    #[test]
    fn a_duplicate_header_name_no_field_addresses_still_imports() {
        // The other half of the wiring: an unaddressed duplicate only warns, so
        // a header carrying unnamed empty columns cannot reject a file.
        let csv = b"Date,,Amount,\n\
                    2025-03-15,,50.00,\n";

        let cfg = Config {
            account: "Assets:Bank:Checking".to_owned(),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Name("Amount".to_owned()),
            },
            ..Config::default()
        };

        let txns = CsvImporter
            .parse_bytes(csv, &cfg, "duplicate.csv")
            .expect("an unaddressed duplicate must not fail the file");

        assert_eq!(txns.len(), 1);
        assert_eq!(
            txns[0].postings[0].amount,
            Some(Amount::new(dec!(50.00), "AUD"))
        );
    }

    #[test]
    fn a_required_column_absent_from_a_short_row_is_an_error() {
        // A row that cannot yield an amount cannot become a posting.
        let csv = b"Date,Amount\n\
                    2025-03-15,50.00\n\
                    2025-03-16\n";

        let cfg = Config {
            account: "Assets:Bank:Checking".to_owned(),
            ..Config::default()
        };

        CsvImporter
            .parse_bytes(csv, &cfg, "short.csv")
            .expect_err("a row with no amount must fail");
    }

    /// A short row is morally identical to a blank cell for an extra leg: the
    /// leg is absent for this row only, which is the normal shape of a ragged
    /// export that drops its trailing fee column.
    #[test]
    fn import_omits_an_extra_leg_whose_amount_column_is_off_a_short_row() {
        let csv = "Date,Base,Quote,Quantity,Fees\n\
                   2025-01-02,BTC,AUD,0.50000000,25.00\n\
                   2025-01-03,BTC,AUD,0.25000000\n";
        let cfg = Config {
            account: "Assets:Crypto:Exchange".to_owned(),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Name("Quantity".to_owned()),
            },
            commodity: Some(CommoditySource::Column {
                column: ColumnRef::Name("Base".to_owned()),
            }),
            extra_legs: vec![LegSpec {
                account: "Expenses:Fees".to_owned(),
                amount_columns: AmountColumns::Single {
                    column: ColumnRef::Name("Fees".to_owned()),
                },
                commodity: CommoditySource::Column {
                    column: ColumnRef::Name("Quote".to_owned()),
                },
                negate: false,
                unknown: BTreeMap::new(),
            }],
            ..Config::default()
        };
        let txs = CsvImporter
            .parse_bytes(csv.as_bytes(), &cfg, "test.csv")
            .expect("a short row must not fail the file");
        assert_eq!(txs.len(), 2);
        assert_eq!(txs[0].postings.len(), 2);
        assert_eq!(txs[1].postings.len(), 1, "the fee leg is absent, not fatal");
    }

    /// A commodity column off the end of *one* row is a per-row omission, and
    /// costs the leg rather than the file — the same treatment a blank cell
    /// gets.
    #[test]
    fn import_drops_an_extra_leg_whose_commodity_is_off_a_short_row() {
        let csv = "Date,Base,Quantity,Fees,Quote\n\
                   2025-01-02,BTC,0.50000000,25.00,AUD\n\
                   2025-01-03,BTC,0.25000000,25.00\n";
        let cfg = Config {
            account: "Assets:Crypto:Exchange".to_owned(),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Name("Quantity".to_owned()),
            },
            commodity: Some(CommoditySource::Column {
                column: ColumnRef::Name("Base".to_owned()),
            }),
            extra_legs: vec![LegSpec {
                account: "Expenses:Fees".to_owned(),
                amount_columns: AmountColumns::Single {
                    column: ColumnRef::Name("Fees".to_owned()),
                },
                commodity: CommoditySource::Column {
                    column: ColumnRef::Name("Quote".to_owned()),
                },
                negate: false,
                unknown: BTreeMap::new(),
            }],
            ..Config::default()
        };
        let txs = CsvImporter
            .parse_bytes(csv.as_bytes(), &cfg, "test.csv")
            .expect("a short row must not fail the file");
        assert_eq!(txs.len(), 2);
        assert_eq!(txs[0].postings.len(), 2);
        assert_eq!(
            txs[1].postings.len(),
            1,
            "the fee leg is dropped, not fatal"
        );
    }

    /// The inverse of `import_omits_an_extra_leg_whose_amount_column_is_off_a_short_row`:
    /// split columns beyond *every* row would otherwise drop the leg from every
    /// row with no diagnostic, which is the failure #397 exists to kill.
    #[test]
    fn import_fails_when_extra_leg_split_columns_are_beyond_every_row() {
        let csv = "Date,Base,Quantity\n\
                   2025-01-02,BTC,0.50000000\n";
        let cfg = Config {
            account: "Assets:Crypto:Exchange".to_owned(),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Name("Quantity".to_owned()),
            },
            commodity: Some(CommoditySource::Column {
                column: ColumnRef::Name("Base".to_owned()),
            }),
            extra_legs: vec![LegSpec {
                account: "Expenses:Fees".to_owned(),
                amount_columns: AmountColumns::SplitDebitCredit {
                    debit_column: ColumnRef::Index(5),
                    credit_column: ColumnRef::Index(6),
                },
                commodity: CommoditySource::Fixed {
                    code: "AUD".to_owned(),
                },
                negate: false,
                unknown: BTreeMap::new(),
            }],
            ..Config::default()
        };
        let err = CsvImporter
            .parse_bytes(csv.as_bytes(), &cfg, "test.csv")
            .expect_err("split columns present in no row must fail");
        assert_eq!(err.to_string(), "missing required field: column 5");
    }

    /// A blank cell omits one leg on one row, but a commodity column the file
    /// does not have is a profile that does not match the file: dropping the
    /// leg would silently discard it from every row.
    #[test]
    fn import_fails_when_an_extra_leg_commodity_column_is_absent() {
        let csv = "Date,Base,Quantity,Fees\n\
                   2025-01-02,BTC,0.50000000,25.00\n";
        let cfg = Config {
            account: "Assets:Crypto:Exchange".to_owned(),
            amount_columns: AmountColumns::Single {
                column: ColumnRef::Name("Quantity".to_owned()),
            },
            commodity: Some(CommoditySource::Column {
                column: ColumnRef::Name("Base".to_owned()),
            }),
            extra_legs: vec![LegSpec {
                account: "Expenses:Fees".to_owned(),
                amount_columns: AmountColumns::Single {
                    column: ColumnRef::Name("Fees".to_owned()),
                },
                commodity: CommoditySource::Column {
                    column: ColumnRef::Name("Quote".to_owned()),
                },
                negate: false,
                unknown: BTreeMap::new(),
            }],
            ..Config::default()
        };
        let err = CsvImporter
            .parse_bytes(csv.as_bytes(), &cfg, "test.csv")
            .expect_err("an unresolvable commodity column aborts the import");
        assert!(
            matches!(err, ImportError::MissingField(ref field) if field.contains("Quote")),
            "expected a MissingField naming Quote, got {err:?}"
        );
    }
}
