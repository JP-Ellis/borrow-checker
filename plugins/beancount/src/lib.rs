//! Beancount importer and exporter plugin for BorrowChecker.
//!
//! Implements [`bc_sdk::Importer`] for Beancount plain-text accounting files
//! and [`bc_sdk::Exporter`] to write a ledger snapshot back as Beancount
//! text. `#[bc_sdk::importer(exporter)]` on the `impl Importer for
//! BeancountImporter` block generates the WASM export glue for both.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]

mod ast;
mod config;
mod parser;
mod source;
mod writer;

use std::rc::Rc;

pub use ast::BudgetPeriod;
use bc_sdk::AccountClose;
use bc_sdk::AccountOpen;
use bc_sdk::Amount;
use bc_sdk::ExportError;
use bc_sdk::ExportFile;
use bc_sdk::ExportSnapshot;
use bc_sdk::ImportConfig;
use bc_sdk::ImportError;
use bc_sdk::ImportOutput;
use bc_sdk::MetaEntry;
use bc_sdk::NativePosting;
use bc_sdk::NativeTransaction;
use bc_sdk::RawPosting;
use bc_sdk::RawTransaction;
use bc_sdk::Reconciliation;
use bc_sdk::SourceLocation;
use bc_sdk::SourceOutcome;
use bc_sdk::StatementLocation;

use crate::ast::Directive;
use crate::ast::PostingAmount;
use crate::ast::TxFlag;
use crate::config::Config;
use crate::source::Sourced;
use crate::writer::SYNTHETIC_ACCOUNT;
use crate::writer::SYNTHETIC_KEY;

/// Implements [`bc_sdk::Importer`] and [`bc_sdk::Exporter`] for the Beancount
/// plain-text accounting format.
///
/// The importer parses Beancount-formatted files and emits their
/// transaction, `open` and `close` directives in source order. Every other
/// directive is skipped; an unrecognised keyword or a malformed
/// `custom "budget"` line is skipped with a warning. A transaction carrying
/// a reserved `bc` or `bc-` key brings a native block: its handle, its
/// flag as reconciliation, and each leg's tags and spread. A `/` in a tag
/// nests it: `#trip/2024` names the tag path `trip:2024`.
///
/// The exporter writes the text the importer reads back.
#[derive(Debug, Default)]
pub struct BeancountImporter;

#[bc_sdk::importer(exporter)]
impl bc_sdk::Importer for BeancountImporter {
    /// Returns the stable identifier for this importer.
    #[inline]
    fn name(&self) -> &str {
        "beancount"
    }

    /// Parses `cfg.source_file` as a Beancount file and returns its directives.
    ///
    /// # Arguments
    ///
    /// * `config` - Importer configuration; must supply `source_file`.
    ///
    /// # Returns
    ///
    /// One directive per `open`, `close` and transaction with postings, in
    /// source order. A transaction carries one [`RawPosting`] per source
    /// posting leg. A leg keeps its explicit amount when the source specifies
    /// one; a leg the source leaves elided (Beancount lets the tool derive it
    /// so the transaction balances) maps to a `None` amount.
    ///
    /// Every file that yielded a directive, the root and its includes, is
    /// reported as a parsed source with its count. A file that fails fails
    /// the whole import, so no source is ever reported as failed.
    ///
    /// # Errors
    ///
    /// Returns [`ImportError::BadValue`] if `source_file` or any file it
    /// includes cannot be read — naming the include that referred to it — if
    /// the includes form a cycle, or if they nest deeper than the loader's
    /// limit. Returns [`ImportError::Parse`] if a file is not valid UTF-8, a
    /// parse error is encountered, or a posting annotation the parser rejects
    /// (a lot selection, a negative figure) appears.
    ///
    /// A transaction directive with no postings is skipped with a warning
    /// naming its line: Beancount accepts one, and it carries nothing an
    /// import could post.
    #[inline]
    fn import(&self, config: ImportConfig) -> Result<ImportOutput, ImportError> {
        let cfg: Config = config.as_typed()?;
        let loaded = source::load(&cfg.source_file)?;
        for warning in &loaded.warnings {
            bc_sdk::warn!("beancount ledger warning"; detail = warning);
        }
        Ok(convert(&cfg, loaded.directives))
    }

    /// Rejects a malformed `commodity_aliases` entry, and warns about one that
    /// is usable but probably not what was meant.
    ///
    /// # Errors
    ///
    /// Returns [`ImportError::InvalidConfig`] listing every problem
    /// [`bc_sdk::alias::problems`] finds, or the underlying error if `config`
    /// does not deserialise.
    #[inline]
    fn validate(&self, config: ImportConfig) -> Result<(), ImportError> {
        let cfg: Config = config.as_typed()?;
        bc_sdk::alias::warn_advisories(&cfg.commodity_aliases);
        let problems = bc_sdk::alias::problems(&cfg.commodity_aliases);
        if problems.is_empty() {
            Ok(())
        } else {
            Err(ImportError::InvalidConfig(problems.join("; ")))
        }
    }

    /// Returns the directory of `source_file`, and its name as the only one read.
    #[inline]
    fn source_location(&self, config: ImportConfig) -> Result<StatementLocation, ImportError> {
        let cfg: Config = config.as_typed()?;
        source::location(&cfg.source_file)
    }
}

/// Converts parsed directives into the importer's output.
///
/// # Arguments
///
/// * `cfg` - The importer configuration, for its aliases.
/// * `loaded` - The parsed directives with their files, in source order.
///
/// # Returns
///
/// The directives the importer emits, with each file's count.
fn convert(cfg: &Config, loaded: Vec<Sourced>) -> ImportOutput {
    let mut directives = Vec::new();
    // Each file's directive count, in the order its first directive appears.
    let mut counts: Vec<(Rc<str>, usize)> = Vec::new();

    for Sourced { file, directive } in loaded {
        let emitted = directives.len();
        match directive {
            Directive::Transaction(mut tx) => {
                tx.postings
                    .retain(|posting| !is_synthetic(&posting.metadata));
                if tx.postings.is_empty() {
                    bc_sdk::warn!(
                        "transaction has no postings, skipping it";
                        location = format!("{file}:{}", tx.line)
                    );
                    continue;
                }

                let mut tx_meta = tx.metadata;
                let mut leg_natives = Vec::with_capacity(tx.postings.len());
                let mut round_trip = tx_meta.iter().any(is_reserved);
                let mut legs = tx.postings;
                for posting in &mut legs {
                    let reserved = take_reserved(&mut posting.metadata);
                    round_trip |= !reserved.is_empty();
                    leg_natives.push(reserved);
                }
                let tx_reserved = take_reserved(&mut tx_meta);

                let mut postings = Vec::with_capacity(legs.len());
                for (posting, reserved) in legs.into_iter().zip(leg_natives) {
                    let (native, tags) = if round_trip && !reserved.is_empty() {
                        posting_native(&reserved)
                    } else {
                        (None, Vec::new())
                    };
                    let amount = posting.amount.map(|PostingAmount { value, currency }| {
                        Amount::new(value, alias(cfg, &currency, &tx.date))
                    });
                    let price = posting.price.map(|quote| alias_quote(cfg, quote, &tx.date));
                    let cost = posting.cost.map(|mut cost| {
                        cost.basis = alias_quote(cfg, cost.basis, &tx.date);
                        cost
                    });
                    postings.push(
                        RawPosting::builder()
                            .account(posting.account)
                            .maybe_amount(amount)
                            .maybe_price(price)
                            .maybe_cost(cost)
                            .metadata(meta_entries(cfg, posting.metadata, &tx.date))
                            .tags(tags)
                            .maybe_native(native)
                            .build(),
                    );
                }

                // The payee leads, then the file's own metadata lines in
                // source order.
                let mut metadata: Vec<MetaEntry> = tx
                    .payee
                    .into_iter()
                    .map(|name| MetaEntry::text("payee", name))
                    .collect();
                metadata.extend(meta_entries(cfg, tx_meta, &tx.date));
                let native = round_trip.then(|| transaction_native(tx.flag, &tx_reserved));

                directives.push(bc_sdk::Directive::from(
                    RawTransaction::builder()
                        .date(tx.date)
                        .description(tx.narration)
                        .metadata(metadata)
                        .tags(tx.tags.iter().map(|tag| tag_path(tag)).collect())
                        .source_location(
                            SourceLocation::builder()
                                .display(format!("{file}:{}", tx.line))
                                .build(),
                        )
                        .postings(postings)
                        .maybe_native(native)
                        .build(),
                ));
            }
            // The archive writer opens the synthetic account for its own legs.
            Directive::Open { ref account, .. } | Directive::Close { ref account, .. }
                if account == SYNTHETIC_ACCOUNT => {}
            Directive::Open {
                date,
                account,
                currencies,
                line,
            } => {
                let commodities = currencies
                    .iter()
                    .map(|code| alias(cfg, code, &date).to_owned())
                    .collect();
                directives.push(bc_sdk::Directive::Open(
                    AccountOpen::builder()
                        .date(date)
                        .account(account)
                        .commodities(commodities)
                        .source_location(
                            SourceLocation::builder()
                                .display(format!("{file}:{line}"))
                                .build(),
                        )
                        .build(),
                ));
            }
            Directive::Close {
                date,
                account,
                line,
            } => {
                directives.push(bc_sdk::Directive::Close(
                    AccountClose::builder()
                        .date(date)
                        .account(account)
                        .source_location(
                            SourceLocation::builder()
                                .display(format!("{file}:{line}"))
                                .build(),
                        )
                        .build(),
                ));
            }
            _ => {}
        }
        if directives.len() > emitted {
            match counts.iter_mut().find(|(seen, _)| *seen == file) {
                Some((_, count)) => *count = count.saturating_add(1),
                None => counts.push((file, 1)),
            }
        }
    }

    let sources = counts
        .into_iter()
        .map(|(file, count)| SourceOutcome::parsed(&*file, count))
        .collect();
    ImportOutput::new(directives, sources)
}

/// Parses ledger text without touching the filesystem, as a one-file import
/// with no aliases would.
///
/// # Errors
///
/// Returns [`ImportError::Parse`] when the text does not parse.
#[cfg(test)]
pub(crate) fn parse_text(text: &str) -> Result<Vec<bc_sdk::Directive>, ImportError> {
    let file: Rc<str> = Rc::from("text.bean");
    let loaded = parser::parse(text)
        .map_err(ImportError::Parse)?
        .into_iter()
        .map(|directive| Sourced {
            file: Rc::clone(&file),
            directive,
        })
        .collect();
    Ok(convert(&Config::default(), loaded).directives)
}

/// Applies the configured aliases to one code on one date.
///
/// # Arguments
///
/// * `cfg` - The importer configuration, for its aliases.
/// * `code` - The commodity code as the ledger writes it.
/// * `on` - The date of the directive carrying the code.
///
/// # Returns
///
/// The aliased code, or `code` itself when no entry applies.
fn alias<'a>(cfg: &'a Config, code: &'a str, on: &bc_sdk::Date) -> &'a str {
    bc_sdk::alias::resolve(&cfg.commodity_aliases, code, on)
}

/// Applies the configured aliases to the commodity of a price or cost figure.
///
/// # Arguments
///
/// * `cfg` - The importer configuration, for its aliases.
/// * `quote` - The per-unit or total figure.
/// * `on` - The date of the transaction carrying the figure.
///
/// # Returns
///
/// The same figure with its commodity aliased.
fn alias_quote(cfg: &Config, quote: bc_sdk::Quote, on: &bc_sdk::Date) -> bc_sdk::Quote {
    match quote {
        bc_sdk::Quote::PerUnit(amount) => {
            bc_sdk::Quote::PerUnit(Amount::new(amount.value, alias(cfg, &amount.commodity, on)))
        }
        bc_sdk::Quote::Total(amount) => {
            bc_sdk::Quote::Total(Amount::new(amount.value, alias(cfg, &amount.commodity, on)))
        }
        other => other,
    }
}

impl bc_sdk::Exporter for BeancountImporter {
    /// Renders `snapshot` as Beancount text.
    ///
    /// A working-level snapshot yields one file, `export.bean`. An
    /// archive-level snapshot yields `main.bean`, which includes
    /// `accounts.bean`, `budgets.bean` and one `YYYY-MM.bean` per month. A
    /// narrowed archive's `main.bean` opens with a comment that its balance
    /// assertions count only the exported transactions.
    ///
    /// # Arguments
    ///
    /// * `snapshot` - Everything the export covers.
    ///
    /// # Returns
    ///
    /// The files to write, with paths relative to the export root.
    ///
    /// # Errors
    ///
    /// Returns [`ExportError::Unspellable`] listing every name Beancount's
    /// grammar cannot hold, and [`ExportError::Other`] for a level or value
    /// the writer cannot spell.
    #[inline]
    fn export(&self, snapshot: ExportSnapshot) -> Result<Vec<ExportFile>, ExportError> {
        writer::write(&snapshot)
    }
}

/// Reports whether a metadata key belongs to BorrowChecker's own round-trip
/// vocabulary: `bc` itself, or any key starting `bc-`.
fn is_reserved(entry: &ast::MetaEntry) -> bool {
    entry.key == "bc" || entry.key.starts_with("bc-")
}

/// Reports whether `entries` mark a leg the archive writer added to balance
/// a transaction.
fn is_synthetic(entries: &[ast::MetaEntry]) -> bool {
    entries
        .iter()
        .any(|entry| entry.key == SYNTHETIC_KEY && entry.value == ast::MetaValue::Boolean(true))
}

/// Reports whether a reserved entry's value has the type its key carries:
/// a string or number for `bc`, a string for `bc-tags`, a date for either
/// spread bound and a boolean for `bc-delete`. Any other reserved key reads.
fn is_readable(entry: &ast::MetaEntry) -> bool {
    match entry.key.as_str() {
        "bc" => matches!(
            entry.value,
            ast::MetaValue::Text(_) | ast::MetaValue::Number(_)
        ),
        "bc-tags" => matches!(entry.value, ast::MetaValue::Text(_)),
        "bc-spread-from" | "bc-spread-until" => matches!(entry.value, ast::MetaValue::Date(_)),
        "bc-delete" => matches!(entry.value, ast::MetaValue::Boolean(_)),
        _ => true,
    }
}

/// Removes the readable reserved round-trip entries from `entries` and
/// returns them in source order.
///
/// A reserved entry whose value does not read stays in `entries`, so that
/// apply refuses the file naming the key rather than reading the entry as
/// absent.
fn take_reserved(entries: &mut Vec<ast::MetaEntry>) -> Vec<ast::MetaEntry> {
    let (reserved, kept) = core::mem::take(entries)
        .into_iter()
        .partition(|entry| is_reserved(entry) && is_readable(entry));
    *entries = kept;
    reserved
}

/// Reads a reserved entry's value as text; a bare number reads as its digits.
fn reserved_text(entries: &[ast::MetaEntry], key: &str) -> Option<String> {
    entries
        .iter()
        .find(|entry| entry.key == key)
        .and_then(|entry| match entry.value {
            ast::MetaValue::Text(ref text) => Some(text.clone()),
            ast::MetaValue::Number(number) => Some(number.to_string()),
            _ => None,
        })
}

/// Reads a reserved entry's value as a date.
fn reserved_date(entries: &[ast::MetaEntry], key: &str) -> Option<bc_sdk::Date> {
    entries
        .iter()
        .find(|entry| entry.key == key)
        .and_then(|entry| match entry.value {
            ast::MetaValue::Date(ref date) => Some(date.clone()),
            _ => None,
        })
}

/// Builds the native block of a transaction from its flag and reserved
/// entries.
///
/// `*` reads as reconciled, `!` as flagged and the `txn` keyword as
/// unreconciled. `bc-delete: TRUE` marks the transaction for removal.
fn transaction_native(flag: TxFlag, reserved: &[ast::MetaEntry]) -> NativeTransaction {
    let reconciliation = match flag {
        TxFlag::Complete => Reconciliation::Reconciled,
        TxFlag::Incomplete => Reconciliation::Flagged,
        TxFlag::Txn => Reconciliation::Unreconciled,
    };
    let delete = reserved
        .iter()
        .any(|entry| entry.key == "bc-delete" && entry.value == ast::MetaValue::Boolean(true));
    NativeTransaction::builder()
        .maybe_handle(reserved_text(reserved, "bc"))
        .reconciliation(reconciliation)
        .delete(delete)
        .build()
}

/// Builds the native block and tag list of a posting from its reserved
/// entries.
///
/// `bc-tags` is one string of space-separated tags, spelled as on a header.
fn posting_native(reserved: &[ast::MetaEntry]) -> (Option<NativePosting>, Vec<String>) {
    let tags = reserved_text(reserved, "bc-tags")
        .map(|text| text.split_whitespace().map(tag_path).collect())
        .unwrap_or_default();
    let native = NativePosting::builder()
        .maybe_handle(reserved_text(reserved, "bc"))
        .maybe_spread_from(reserved_date(reserved, "bc-spread-from"))
        .maybe_spread_until(reserved_date(reserved, "bc-spread-until"))
        .build();
    (Some(native), tags)
}

/// The tag path a Beancount tag names. Beancount nests a tag with `/` and
/// BorrowChecker with `:`, which Beancount's tag grammar never holds, so the
/// rewrite loses nothing.
fn tag_path(tag: &str) -> String {
    tag.replace('/', ":")
}

/// Converts parsed metadata lines into the SDK's entries.
///
/// A beancount date and amount each become the matching typed value; a
/// timestamp has no beancount spelling, so no entry ever produces one here.
/// An amount's commodity is aliased as a posting's is.
///
/// # Arguments
///
/// * `cfg` - The importer configuration, for its aliases.
/// * `entries` - The parsed entries, in source order.
/// * `on` - The date of the transaction carrying the entries.
///
/// # Returns
///
/// The same entries in the same order.
fn meta_entries(cfg: &Config, entries: Vec<ast::MetaEntry>, on: &bc_sdk::Date) -> Vec<MetaEntry> {
    entries
        .into_iter()
        .map(|entry| {
            let value = match entry.value {
                ast::MetaValue::Text(text) => bc_sdk::MetaValue::Text(text),
                ast::MetaValue::Number(number) => bc_sdk::MetaValue::Number(number),
                ast::MetaValue::Boolean(flag) => bc_sdk::MetaValue::Boolean(flag),
                ast::MetaValue::Date(date) => bc_sdk::MetaValue::Date(date),
                ast::MetaValue::Amount(PostingAmount { value, currency }) => {
                    bc_sdk::MetaValue::Amount(Amount::new(value, alias(cfg, &currency, on)))
                }
                ast::MetaValue::Account(path) => bc_sdk::MetaValue::Account(path),
            };
            MetaEntry::new(entry.key, value)
        })
        .collect()
}

/// One Fava budget directive with its source location.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Budget {
    /// The directive date.
    pub date: bc_sdk::Date,
    /// The colon-separated account path.
    pub account: String,
    /// The period word, in Fava's vocabulary.
    pub period: BudgetPeriod,
    /// The evaluated amount.
    pub amount: rust_decimal::Decimal,
    /// The raw amount text, when it is an expression rather than a literal.
    pub expression: Option<String>,
    /// The commodity code.
    pub currency: String,
    /// `file:line`, as the importer reports transactions.
    pub location: String,
}

/// Reads every Fava budget directive reachable from `root`, in document order.
///
/// A native-only companion to [`BeancountImporter`]: the importer ABI carries
/// transactions, opens and closes alone, so a tool that wants the ledger's budgets calls this
/// directly. Includes are followed the same way.
///
/// # Arguments
///
/// * `root` - Path to the ledger's root file.
///
/// # Returns
///
/// The budget directives, in document order across the include graph.
///
/// # Errors
///
/// Returns [`ImportError`] if a file cannot be read or fails to parse, or
/// [`ImportError::Parse`] naming the first `custom "budget"` line that does
/// not read as a budget. The importer skips such a line with a warning; a
/// caller asking for budgets gets the whole set or nothing. A line that only
/// lacks its amount, as an archive writes a tracking-only budget, is the
/// exception: it is skipped with a warning and the rest still read.
#[inline]
pub fn budgets(root: &str) -> Result<Vec<Budget>, ImportError> {
    let loaded = source::load(root)?;
    let malformed = loaded
        .directives
        .iter()
        .find_map(|Sourced { file, directive }| {
            #[expect(
                clippy::wildcard_enum_match_arm,
                reason = "only the malformed-budget carrier is wanted"
            )]
            match directive {
                Directive::MalformedBudget {
                    line,
                    reason,
                    amountless: false,
                } => Some(format!("{file}:{line}: {reason}")),
                _ => None,
            }
        });
    if let Some(message) = malformed {
        return Err(ImportError::Parse(message));
    }
    for warning in &loaded.warnings {
        bc_sdk::warn!("beancount ledger warning"; detail = warning);
    }
    Ok(loaded
        .directives
        .into_iter()
        .filter_map(|Sourced { file, directive }| {
            #[expect(
                clippy::wildcard_enum_match_arm,
                reason = "only the budget variant is wanted"
            )]
            match directive {
                Directive::Budget(budget) => Some(Budget {
                    date: budget.date,
                    account: budget.account,
                    period: budget.period,
                    amount: budget.amount,
                    expression: budget.expression,
                    currency: budget.currency,
                    location: format!("{file}:{}", budget.line),
                }),
                _ => None,
            }
        })
        .collect())
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use std::io::Write as _;

    use bc_sdk::Amount;
    use bc_sdk::Cost;
    use bc_sdk::Date;
    use bc_sdk::ImportConfig;
    use bc_sdk::Importer as _;
    use bc_sdk::MetaValue;
    use bc_sdk::Quote;
    use bc_sdk::Reconciliation;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal_macros::dec;

    use super::*;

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

    /// Writes `text` to a fresh `.bean` file inside a fresh temp directory
    /// named after `test_name` and returns an [`ImportConfig`] pointing at it.
    fn test_config(test_name: &str, text: &str) -> ImportConfig {
        // Kept on disk: the returned config names a file inside it.
        let dir = tempfile::Builder::new()
            .prefix(&format!("bc-beancount-{test_name}-"))
            .tempdir()
            .expect("tempdir")
            .keep();
        let path = dir.join("ledger.bean");
        let mut f = std::fs::File::create(&path).expect("create");
        f.write_all(text.as_bytes()).expect("write");
        let source_file = path.to_str().expect("utf8 path").to_owned();
        ImportConfig::from_json_string(
            serde_json::json!({ "source_file": source_file }).to_string(),
        )
    }

    /// The `source_file` a test config points at.
    fn source_file(config: &ImportConfig) -> String {
        let value: serde_json::Value = config.as_typed().expect("config json");
        value["source_file"]
            .as_str()
            .expect("source_file")
            .to_owned()
    }

    /// The motivating example from the design: metadata at both levels, and a
    /// key repeated across two legs.
    #[test]
    #[expect(
        clippy::indexing_slicing,
        reason = "test code: panicking on wrong index is the desired behaviour"
    )]
    fn metadata_reaches_both_the_transaction_and_its_legs() {
        let input = "2026-01-15 * \"Some transaction\"\n\
                     \x20 note: hello!\n\
                     \x20 invoice: 1502\n\
                     \x20 Expenses:Health   100.00 AUD\n\
                     \x20   note: appointment\n\
                     \x20 Expenses:Health    50.00 AUD\n\
                     \x20   note: medication\n\
                     \x20 Assets:Bank      -150.00 AUD\n";
        let txs = transactions(
            BeancountImporter
                .import(test_config("metadata_reaches_both_levels", input))
                .expect("import"),
        );
        let tx = txs.first().expect("one transaction");

        assert_eq!(
            tx.metadata,
            vec![
                MetaEntry::text("note", "hello!"),
                MetaEntry::number("invoice", dec!(1502)),
            ],
            "a file with no payee states no payee entry"
        );
        assert_eq!(
            tx.postings[0].metadata,
            vec![MetaEntry::text("note", "appointment")]
        );
        assert_eq!(
            tx.postings[1].metadata,
            vec![MetaEntry::text("note", "medication")]
        );
        assert_eq!(tx.postings[2].metadata, vec![]);
    }

    /// The payee leads, so the file's own entries follow it.
    #[test]
    fn the_payee_precedes_the_file_s_own_entries() {
        let input = "2026-01-15 * \"Generic Grocer\" \"Weekly shop\"\n\
                     \x20 settled: 2026-01-17\n\
                     \x20 Assets:Bank    -50.00 AUD\n";
        let txs = transactions(
            BeancountImporter
                .import(test_config("payee_precedes_own_entries", input))
                .expect("import"),
        );

        assert_eq!(
            txs.first().expect("one transaction").metadata,
            vec![
                MetaEntry::text("payee", "Generic Grocer"),
                MetaEntry::date("settled", Date::new(2026, 1, 17)),
            ]
        );
    }

    #[test]
    fn imports_transaction_payee_and_narration() {
        let input = "2025-01-15 * \"Acme\" \"Salary\"\n  Assets:Bank:Checking   4321.00 AUD\n  Income:Salary:Acme  -4321.00 AUD\n";
        let txs = transactions(
            BeancountImporter
                .import(test_config(
                    "imports_transaction_payee_and_narration",
                    input,
                ))
                .expect("import"),
        );
        assert_eq!(txs.len(), 1);
        let tx = txs.first().expect("should have one transaction");
        assert_eq!(payee_of(tx), Some("Acme"));
        assert_eq!(tx.description, "Salary");
        assert_eq!(tx.date, Date::new(2025, 1, 15));
        assert_eq!(tx.postings.len(), 2);
        assert_eq!(tx.postings[0].account, "Assets:Bank:Checking");
        assert_eq!(
            tx.postings[0].amount,
            Some(Amount::new(dec!(4321.00), "AUD"))
        );
        assert_eq!(tx.postings[1].account, "Income:Salary:Acme");
        assert_eq!(
            tx.postings[1].amount,
            Some(Amount::new(dec!(-4321.00), "AUD"))
        );
    }

    #[test]
    fn imports_narration_only() {
        let input = "2025-01-15 * \"Transfer\"\n  A:B   1.00 AUD\n  A:C  -1.00 AUD\n";
        let txs = transactions(
            BeancountImporter
                .import(test_config("imports_narration_only", input))
                .expect("import"),
        );
        let tx = txs.first().expect("should have one transaction");
        assert_eq!(payee_of(tx), None);
        assert_eq!(tx.description, "Transfer");
        assert_eq!(tx.postings.len(), 2);
        assert_eq!(tx.postings[0].account, "A:B");
        assert_eq!(tx.postings[0].amount, Some(Amount::new(dec!(1.00), "AUD")));
        assert_eq!(tx.postings[1].account, "A:C");
        assert_eq!(tx.postings[1].amount, Some(Amount::new(dec!(-1.00), "AUD")));
    }

    /// Writes `text` as a ledger like [`test_config`], with `aliases` as the
    /// `commodity_aliases` config value.
    fn aliased_config(test_name: &str, text: &str, aliases: &serde_json::Value) -> ImportConfig {
        let base = test_config(test_name, text);
        let mut value: serde_json::Value = base.as_typed().expect("config json");
        value["commodity_aliases"] = aliases.clone();
        ImportConfig::from_json_string(value.to_string())
    }

    #[test]
    fn emits_open_and_close_in_source_order() {
        let input = "2025-01-01 open Assets:Bank:Checking AUD\n\
                     2025-01-15 * \"X\"\n  A:B   1.00 AUD\n  A:C  -1.00 AUD\n\
                     2025-02-01 close Assets:Bank:Checking\n";
        let config = test_config("emits_open_and_close_in_source_order", input);
        let ledger = source_file(&config);
        let directives = BeancountImporter.import(config).expect("import").directives;
        let at = |line: u32| {
            Some(
                SourceLocation::builder()
                    .display(format!("{ledger}:{line}"))
                    .build(),
            )
        };

        let [
            bc_sdk::Directive::Open(open),
            bc_sdk::Directive::Transaction(tx),
            bc_sdk::Directive::Close(close),
        ] = directives.as_slice()
        else {
            panic!("expected [Open, Transaction, Close], got {directives:?}");
        };
        assert_eq!(open.date, Date::new(2025, 1, 1));
        assert_eq!(open.account, "Assets:Bank:Checking");
        assert_eq!(open.commodities, vec!["AUD".to_owned()]);
        assert_eq!(open.source_location, at(1));
        assert_eq!(tx.source_location, at(2));
        assert_eq!(close.date, Date::new(2025, 2, 1));
        assert_eq!(close.account, "Assets:Bank:Checking");
        assert_eq!(close.source_location, at(5));
    }

    #[test]
    fn include_keeps_source_order() {
        let tmp = tempfile::Builder::new()
            .prefix("bc-beancount-include-keeps-order-")
            .tempdir()
            .expect("tempdir");
        let dir = tmp.path();
        std::fs::write(
            dir.join("main.bean"),
            "2025-01-01 open Assets:Bank:Checking AUD\n\
             include \"part.bean\"\n\
             2025-03-01 close Assets:Bank:Checking\n",
        )
        .expect("write root");
        std::fs::write(
            dir.join("part.bean"),
            "2025-02-01 * \"Generic Store\"\n  Expenses:Food   5.00 AUD\n  Assets:Bank:Checking\n\
             2025-02-02 open Expenses:Food AUD,XTS\n",
        )
        .expect("write included");
        let source_file = dir.join("main.bean").to_str().expect("utf8").to_owned();
        let config = ImportConfig::from_json_string(
            serde_json::json!({ "source_file": source_file }).to_string(),
        );

        let output = BeancountImporter.import(config).expect("import");

        // Each file is a source, counted by the directives it yielded.
        let sources: Vec<(String, usize)> = output
            .sources
            .iter()
            .map(|outcome| {
                let bc_sdk::SourceStatus::Parsed { directives } = outcome.status else {
                    panic!("a loaded file parsed: {outcome:?}");
                };
                let name = std::path::Path::new(&outcome.source.display)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .expect("utf8 file name")
                    .to_owned();
                (name, directives)
            })
            .collect();
        assert_eq!(
            sources,
            vec![("main.bean".to_owned(), 2), ("part.bean".to_owned(), 2)]
        );

        let directives = output.directives;
        insta::with_settings!({
            // Debug escapes a Windows separator as `\\`.
            filters => vec![(r#"[^\s"]*bc-beancount-include-keeps-order-[^\s"/\\]*(?:/|\\\\)"#, "[DIR]/")],
        }, {
            insta::assert_debug_snapshot!(directives);
        });
    }

    #[test]
    fn aliases_apply_to_every_code() {
        let input = "2023-06-01 open Assets:Broker AUD,XTS\n\
                     2024-02-01 * \"Buy\"\n  \
                     Assets:Broker  2 XTS {10 XTS} @ 12 XTS\n  \
                     Assets:Broker  1 XTS {{10 XTS}} @@ 12 XTS\n  \
                     Assets:Bank  -50 AUD\n";
        let aliases = serde_json::json!([
            { "from": "XTS", "to": "XTS.CRYPTO", "since": "2024-01-01" }
        ]);
        let directives = BeancountImporter
            .import(aliased_config(
                "aliases_apply_to_every_code",
                input,
                &aliases,
            ))
            .expect("import")
            .directives;

        let [
            bc_sdk::Directive::Open(open),
            bc_sdk::Directive::Transaction(tx),
        ] = directives.as_slice()
        else {
            panic!("expected [Open, Transaction], got {directives:?}");
        };
        assert_eq!(
            open.commodities,
            vec!["AUD".to_owned(), "XTS".to_owned()],
            "the open predates the alias"
        );
        let per_unit = tx.postings.first().expect("first leg");
        assert_eq!(per_unit.amount, Some(Amount::new(dec!(2), "XTS.CRYPTO")));
        assert_eq!(
            per_unit.price,
            Some(Quote::PerUnit(Amount::new(dec!(12), "XTS.CRYPTO")))
        );
        assert_eq!(
            per_unit.cost,
            Some(
                Cost::builder()
                    .basis(Quote::PerUnit(Amount::new(dec!(10), "XTS.CRYPTO")))
                    .build()
            )
        );
        let total = tx.postings.get(1).expect("second leg");
        assert_eq!(total.amount, Some(Amount::new(dec!(1), "XTS.CRYPTO")));
        assert_eq!(
            total.price,
            Some(Quote::Total(Amount::new(dec!(12), "XTS.CRYPTO")))
        );
        assert_eq!(
            total.cost,
            Some(
                Cost::builder()
                    .basis(Quote::Total(Amount::new(dec!(10), "XTS.CRYPTO")))
                    .build()
            )
        );
        assert_eq!(
            tx.postings.get(2).expect("third leg").amount,
            Some(Amount::new(dec!(-50), "AUD")),
            "a code with no alias crosses unchanged"
        );
    }

    /// A metadata amount is aliased at its transaction's date, at both
    /// levels, as a posting amount is.
    #[test]
    fn metadata_amounts_are_aliased() {
        let input = "2023-06-01 * \"Before\"\n\
                     \x20 fee: 1 XTS\n\
                     \x20 Assets:Bank  -1 AUD\n\
                     2024-02-01 * \"After\"\n\
                     \x20 fee: 2 XTS\n\
                     \x20 Assets:Bank  -2 AUD\n\
                     \x20   fee: 3 XTS\n";
        let aliases = serde_json::json!([
            { "from": "XTS", "to": "XTS.CRYPTO", "since": "2024-01-01" }
        ]);
        let txs = transactions(
            BeancountImporter
                .import(aliased_config(
                    "metadata_amounts_are_aliased",
                    input,
                    &aliases,
                ))
                .expect("import"),
        );
        let [before, after] = txs.as_slice() else {
            panic!("expected two transactions, got {txs:?}");
        };
        let fee = |value| {
            vec![MetaEntry::new(
                "fee",
                bc_sdk::MetaValue::Amount(Amount::new(value, "XTS.CRYPTO")),
            )]
        };

        assert_eq!(
            before.metadata,
            vec![MetaEntry::new(
                "fee",
                bc_sdk::MetaValue::Amount(Amount::new(dec!(1), "XTS")),
            )],
            "a transaction before the alias keeps the code"
        );
        assert_eq!(after.metadata, fee(dec!(2)));
        assert_eq!(
            after.postings.first().expect("one leg").metadata,
            fee(dec!(3))
        );
    }

    #[test]
    fn an_open_on_or_after_the_since_date_is_aliased() {
        let aliases = serde_json::json!([
            { "from": "XTS", "to": "XTS.CRYPTO", "since": "2024-01-01" }
        ]);
        let directives = BeancountImporter
            .import(aliased_config(
                "open_on_since_date",
                "2024-01-01 open Assets:Broker XTS\n",
                &aliases,
            ))
            .expect("import")
            .directives;
        let [bc_sdk::Directive::Open(open)] = directives.as_slice() else {
            panic!("expected one open, got {directives:?}");
        };
        assert_eq!(open.commodities, vec!["XTS.CRYPTO".to_owned()]);
    }

    #[rstest]
    #[case::bad_since(
        serde_json::json!([
            { "from": "XTS", "to": "XTS.CRYPTO", "since": "2024-01-01" },
            { "from": "AAA", "to": "BBB", "since": "last tuesday" }
        ]),
        "commodity_aliases[1].since"
    )]
    #[case::empty_from(
        serde_json::json!([{ "from": "", "to": "XTS" }]),
        "commodity_aliases[0].from is empty"
    )]
    #[case::same_date(
        serde_json::json!([
            { "from": "XTS", "to": "AAA", "since": "2024-01-01" },
            { "from": "XTS", "to": "BBB", "since": "2024-01-01" }
        ]),
        "commodity_aliases[0] and commodity_aliases[1] both map \"XTS\""
    )]
    fn validate_rejects_a_malformed_alias(
        #[case] aliases: serde_json::Value,
        #[case] expected: &str,
    ) {
        let config = aliased_config("validate_malformed_alias", "", &aliases);
        let err = BeancountImporter
            .validate(config)
            .expect_err("a malformed alias is rejected");
        let ImportError::InvalidConfig(message) = err else {
            panic!("expected InvalidConfig, got {err:?}");
        };
        assert!(message.contains(expected), "{message}");
    }

    #[test]
    fn commodity_and_balance_still_skipped() {
        let input = "2025-01-01 commodity AUD\n\
                     2025-01-02 balance Assets:Bank 0 AUD\n\
                     2025-01-15 * \"X\"\n  A:B   1.00 AUD\n  A:C  -1.00 AUD\n";
        let directives = BeancountImporter
            .import(test_config("commodity_and_balance_still_skipped", input))
            .expect("import")
            .directives;
        assert!(
            matches!(directives.as_slice(), [bc_sdk::Directive::Transaction(_)]),
            "{directives:?}"
        );
    }

    #[test]
    fn import_multi_currency_transaction_emits_all_postings() {
        let input =
            "2025-01-15 * \"FX Purchase\"\n  Assets:USD   100.00 USD\n  Assets:AUD  -150.00 AUD\n";
        let txs = transactions(
            BeancountImporter
                .import(test_config(
                    "import_multi_currency_transaction_emits_all_postings",
                    input,
                ))
                .expect("import should succeed even for multi-currency"),
        );
        let tx = txs.first().expect("should have one transaction");
        assert_eq!(tx.description, "FX Purchase");
        assert_eq!(tx.postings.len(), 2);
        assert_eq!(tx.postings[0].account, "Assets:USD");
        assert_eq!(
            tx.postings[0].amount,
            Some(Amount::new(dec!(100.00), "USD"))
        );
        assert_eq!(tx.postings[1].account, "Assets:AUD");
        assert_eq!(
            tx.postings[1].amount,
            Some(Amount::new(dec!(-150.00), "AUD"))
        );
    }

    #[test]
    #[expect(
        clippy::indexing_slicing,
        reason = "test code: panicking on wrong index is the desired behaviour"
    )]
    fn a_priced_and_a_costed_leg_reach_the_raw_posting() {
        let input = "2026-06-01 * \"Sell 2 AAPL\"\n  \
            Assets:Shares  -2 AAPL {105 AUD, 2024-03-01, \"lot-a\"} @ 150 AUD\n  \
            Assets:Bank  290 AUD\n  \
            Income:Gains\n";
        let txs = transactions(
            BeancountImporter
                .import(test_config(
                    "a_priced_and_a_costed_leg_reach_the_raw_posting",
                    input,
                ))
                .expect("import"),
        );
        let tx = txs.first().expect("one transaction");
        assert_eq!(tx.postings.len(), 3);
        let shares = &tx.postings[0];
        assert_eq!(shares.amount, Some(Amount::new(dec!(-2), "AAPL")));
        assert_eq!(
            shares.cost,
            Some(
                Cost::builder()
                    .basis(Quote::PerUnit(Amount::new(dec!(105), "AUD")))
                    .date(Date::new(2024, 3, 1))
                    .label("lot-a")
                    .build()
            )
        );
        assert_eq!(
            shares.price,
            Some(Quote::PerUnit(Amount::new(dec!(150), "AUD")))
        );
        assert_eq!(tx.postings[1].price, None);
        assert_eq!(tx.postings[1].cost, None);
        assert_eq!(tx.postings[2].amount, None);
    }

    #[test]
    fn import_elided_posting_maps_to_none_amount() {
        let input =
            "2025-01-15 * \"Payee\" \"Elided leg\"\n  Expenses:Food   50.00 AUD\n  Assets:Bank\n";
        let txs = transactions(
            BeancountImporter
                .import(test_config(
                    "import_elided_posting_maps_to_none_amount",
                    input,
                ))
                .expect("import"),
        );
        let tx = txs.first().expect("should have one transaction");
        assert_eq!(tx.postings.len(), 2);
        assert_eq!(tx.postings[0].account, "Expenses:Food");
        assert_eq!(tx.postings[0].amount, Some(Amount::new(dec!(50.00), "AUD")));
        assert_eq!(tx.postings[1].account, "Assets:Bank");
        assert_eq!(tx.postings[1].amount, None);
    }

    #[test]
    fn import_transaction_header_tags_carry_into_raw_transaction() {
        let input = "2025-06-27 * \"Payee\" \"Narration\" #alice #groceries\n  A:B   1.00 AUD\n  A:C  -1.00 AUD\n";
        let txs = transactions(
            BeancountImporter
                .import(test_config(
                    "import_transaction_header_tags_carry_into_raw_transaction",
                    input,
                ))
                .expect("import"),
        );
        let tx = txs.first().expect("should have one transaction");
        assert_eq!(tx.tags, vec!["alice".to_owned(), "groceries".to_owned()]);
    }

    #[test]
    fn a_slash_in_a_plain_file_s_tag_nests_it() {
        let tx = only_transaction(
            "a_slash_in_a_plain_file_s_tag_nests_it",
            "2024-03-02 * \"Qantas\" \"Flights\" #trip/2024 #work\n  Expenses:Travel  320.00 AUD\n  Assets:Bank\n",
        );
        assert_eq!(tx.tags, vec!["trip:2024".to_owned(), "work".to_owned()]);
        assert_eq!(tx.native, None);
    }

    #[test]
    fn import_transaction_with_no_postings_is_skipped() {
        // Beancount accepts a transaction directive with zero postings, and a
        // ledger extracted from statements can hold hundreds of them. One
        // must not stop the import of everything around it.
        let input = "2025-01-15 * \"Payee\" \"No postings\"\n\
                     2025-01-16 * \"Generic Store\" \"Groceries\"\n  \
                     Expenses:Food   50.00 AUD\n  \
                     Assets:Bank   -50.00 AUD\n";
        let txs = transactions(
            BeancountImporter
                .import(test_config(
                    "import_transaction_with_no_postings_is_skipped",
                    input,
                ))
                .expect("the empty directive is skipped, not fatal"),
        );
        assert_eq!(txs.len(), 1);
        assert_eq!(
            txs.first().expect("one transaction").description,
            "Groceries"
        );
    }

    #[test]
    fn root_of_includes_imports_the_included_transactions() {
        // This is #401: a root file carrying only options and includes used to
        // import zero transactions and report success.
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path();
        std::fs::write(
            dir.join("main.bean"),
            "option \"title\" \"Household\"\n\ninclude \"2025-01.bean\"\n",
        )
        .expect("write root");
        std::fs::write(
            dir.join("2025-01.bean"),
            "2025-01-15 * \"Generic Store\" \"Groceries\"\n  Expenses:Food   50.00 AUD\n  Assets:Bank   -50.00 AUD\n",
        )
        .expect("write included");

        let source_file = dir.join("main.bean").to_str().expect("utf8").to_owned();
        let config = ImportConfig::from_json_string(
            serde_json::json!({ "source_file": source_file }).to_string(),
        );

        let txs = transactions(BeancountImporter.import(config).expect("import"));
        assert_eq!(txs.len(), 1);
        let tx = txs.first().expect("one transaction");
        assert_eq!(tx.description, "Groceries");
        let location = tx
            .source_location
            .as_ref()
            .expect("transactions carry a source location");
        assert!(
            location.display.contains("2025-01.bean:1"),
            "the location names the file the transaction actually came from, \
             not the root that included it: {}",
            location.display
        );
    }

    #[test]
    #[expect(
        clippy::indexing_slicing,
        reason = "test indices are known to be valid"
    )]
    fn source_location_names_the_file_and_the_header_line() {
        // A comment and a blank line precede the transaction, and its postings
        // follow the header, so a location naming line 1 or the posting's line
        // would both be wrong.
        let input = "; opening comment\n\n2025-01-15 * \"Woolworths\" \"Groceries\"\n    Expenses:Food    50.00 AUD\n    Assets:Bank   -50.00 AUD\n";
        let config = test_config("source_location_names_the_file", input);
        let expected = format!("{}:3", source_file(&config));

        let txs = transactions(BeancountImporter.import(config).expect("import"));
        assert_eq!(txs.len(), 1);
        let location = txs[0]
            .source_location
            .as_ref()
            .expect("the beancount plugin reports where each transaction came from");
        assert_eq!(location.display, expected);
        assert!(
            location.uri.is_none(),
            "the beancount plugin does not populate a uri"
        );
    }

    #[test]
    fn budgets_follows_includes_and_reports_locations() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path();
        std::fs::write(
            dir.join("main.bean"),
            "option \"title\" \"Household\"\n\ninclude \"budgets.bean\"\n",
        )
        .expect("write root");
        std::fs::write(
            dir.join("budgets.bean"),
            "2026-01-01 custom \"budget\" Expenses:Widgets \"monthly\" 500.00 AUD\n\
             2026-02-01 * \"Generic Store\" \"Widgets\"\n  Expenses:Widgets   50.00 AUD\n  Assets:Bank\n\
             2026-03-01 custom \"budget\" Expenses:Widgets \"yearly\" (6 * 100) AUD\n",
        )
        .expect("write included");

        let root = dir.join("main.bean").to_str().expect("utf8").to_owned();
        let found = budgets(&root).expect("budgets");
        assert_eq!(found.len(), 2);
        let first = found.first().expect("first");
        assert_eq!(first.account, "Expenses:Widgets");
        assert_eq!(first.period, BudgetPeriod::Monthly);
        assert_eq!(first.amount, rust_decimal_macros::dec!(500.00));
        assert_eq!(first.currency, "AUD");
        assert!(
            first.location.ends_with("budgets.bean:1"),
            "{}",
            first.location
        );
        // the literal budget
        assert_eq!(first.expression, None);
        let second = found.get(1).expect("second");
        assert_eq!(second.amount, rust_decimal_macros::dec!(600));
        assert!(
            second.location.ends_with("budgets.bean:5"),
            "{}",
            second.location
        );
        // the `(6 * 100)` budget
        assert_eq!(second.expression.as_deref(), Some("(6 * 100)"));
    }

    #[test]
    fn budgets_fails_on_a_malformed_budget_line() {
        let config = test_config(
            "budgets_fails_on_malformed",
            "2026-01-01 custom \"budget\" Expenses:Widgets \"monthly\" 500.00 AUD\n\
             2026-02-01 custom \"budget\" Expenses:Widgets \"fortnightly\" 5.00 AUD\n",
        );
        let cfg: Config = config.as_typed().expect("config");
        let err = budgets(&cfg.source_file).expect_err("a malformed budget fails budgets()");
        let ImportError::Parse(message) = err else {
            panic!("expected a parse error, got {err:?}");
        };
        assert!(
            message.contains("ledger.bean:2") && message.contains("fortnightly"),
            "{message}"
        );
    }

    #[test]
    fn budgets_skips_an_amountless_budget_line() {
        let config = test_config(
            "budgets_skips_amountless",
            "2026-01-01 custom \"budget\" Expenses:Widgets \"monthly\"\n  bc-intent: \"track\"\n\
             2026-02-01 custom \"budget\" Expenses:Widgets \"monthly\" 5.00 AUD\n",
        );
        let cfg: Config = config.as_typed().expect("config");
        let found = budgets(&cfg.source_file).expect("the amountless line is skipped");
        assert_eq!(found.len(), 1);
        let budget = found.first().expect("one budget");
        assert_eq!(budget.amount, rust_decimal_macros::dec!(5.00));
        assert!(
            budget.location.ends_with("ledger.bean:3"),
            "{}",
            budget.location
        );
    }

    #[test]
    fn import_skips_a_malformed_budget_line() {
        let config = test_config(
            "import_skips_malformed_budget",
            "2026-01-01 custom \"budget\" Expenses:Widgets \"monthly\"\n\
             2026-01-02 * \"Generic Store\" \"Widgets\"\n  Expenses:Widgets  5.00 AUD\n  Assets:Bank\n",
        );
        let txs = transactions(
            BeancountImporter
                .import(config)
                .expect("the transaction still imports"),
        );
        assert_eq!(txs.len(), 1);
    }

    /// Imports `input` and returns its only transaction.
    fn only_transaction(name: &str, input: &str) -> RawTransaction {
        let mut txs = transactions(
            BeancountImporter
                .import(test_config(name, input))
                .expect("import"),
        );
        assert_eq!(txs.len(), 1);
        txs.remove(0)
    }

    #[test]
    fn plain_star_file_has_no_native_block() {
        let tx = only_transaction(
            "plain_star_no_native",
            "2026-01-02 * \"Generic Store\" \"Widgets\"\n  Expenses:Widgets  5.00 AUD\n  Assets:Bank\n",
        );
        assert_eq!(tx.native, None);
        assert!(tx.postings.iter().all(|posting| posting.native.is_none()));
    }

    #[rstest]
    #[case("*", Reconciliation::Reconciled)]
    #[case("!", Reconciliation::Flagged)]
    #[case("txn", Reconciliation::Unreconciled)]
    fn flag_maps_when_bc_key_present(#[case] flag: &str, #[case] expected: Reconciliation) {
        let input = format!(
            "2026-01-02 {flag} \"Generic Store\" \"Widgets\"\n  bc: \"abc123\"\n  Expenses:Widgets  5.00 AUD\n  Assets:Bank\n"
        );
        let tx = only_transaction(
            &format!(
                "flag_maps_{}",
                flag.replace('*', "star").replace('!', "bang")
            ),
            &input,
        );
        let native = tx.native.expect("a bc key brings a native block");
        assert_eq!(native.handle.as_deref(), Some("abc123"));
        assert_eq!(native.reconciliation, Some(expected));
        assert!(!native.delete);
    }

    #[test]
    fn a_posting_bc_key_alone_brings_the_native_block() {
        let tx = only_transaction(
            "posting_bc_alone",
            "2026-01-02 ! \"Generic Store\" \"Widgets\"\n  Expenses:Widgets  5.00 AUD\n    bc: \"p1\"\n  Assets:Bank\n",
        );
        let native = tx.native.expect("native block");
        assert_eq!(native.handle, None);
        assert_eq!(native.reconciliation, Some(Reconciliation::Flagged));
    }

    #[test]
    fn bc_keys_are_stripped_from_metadata() {
        let tx = only_transaction(
            "bc_keys_stripped",
            "2026-01-02 * \"Generic Store\" \"Widgets\"\n  bc: \"abc123\"\n  bc-delete: FALSE\n  bcc: \"kept\"\n  note: hello\n  Expenses:Widgets  5.00 AUD\n    bc: \"p1\"\n    bc-tags: \"a\"\n    memo: \"kept\"\n  Assets:Bank\n",
        );
        assert_eq!(
            tx.metadata,
            vec![
                MetaEntry::text("payee", "Generic Store"),
                MetaEntry::text("bcc", "kept"),
                MetaEntry::text("note", "hello"),
            ]
        );
        assert_eq!(
            tx.postings.first().expect("leg").metadata,
            vec![MetaEntry::text("memo", "kept")]
        );
    }

    #[test]
    fn posting_bc_keys_fill_tags_and_spread() {
        let tx = only_transaction(
            "posting_bc_keys",
            "2026-01-02 * \"Generic Store\" \"Widgets\"\n  bc: \"abc123\"\n  Expenses:Widgets  5.00 AUD\n    bc: \"p1\"\n    bc-spread-from: 2026-01-01\n    bc-spread-until: 2026-03-31\n    bc-tags: \"Owner/Alice Holiday\"\n  Assets:Bank\n",
        );
        let leg = tx.postings.first().expect("leg");
        assert_eq!(
            leg.tags,
            vec!["Owner:Alice".to_owned(), "Holiday".to_owned()]
        );
        let native = leg.native.as_ref().expect("posting native");
        assert_eq!(native.handle.as_deref(), Some("p1"));
        assert_eq!(native.spread_from, Some(Date::new(2026, 1, 1)));
        assert_eq!(native.spread_until, Some(Date::new(2026, 3, 31)));
        assert_eq!(tx.postings.get(1).expect("leg").native, None);
    }

    #[test]
    fn bc_delete_sets_delete() {
        let tx = only_transaction(
            "bc_delete",
            "2026-01-02 * \"Generic Store\" \"Widgets\"\n  bc: \"abc123\"\n  bc-delete: TRUE\n  Expenses:Widgets  5.00 AUD\n  Assets:Bank\n",
        );
        assert!(tx.native.expect("native").delete);
    }

    /// An unreadable reserved value stays in the metadata, where apply's
    /// pre-flight reports it, and fills no native field.
    #[rstest]
    #[case::quoted_spread_date(
        "unreadable_spread",
        "  bc: \"abc123\"\n  Expenses:Widgets  5.00 AUD\n    bc-spread-from: \"2025-07-01\"\n",
        true,
        MetaEntry::text("bc-spread-from", "2025-07-01")
    )]
    #[case::lowercase_delete(
        "unreadable_delete_lowercase",
        "  bc: \"abc123\"\n  bc-delete: true\n  Expenses:Widgets  5.00 AUD\n",
        false,
        MetaEntry::text("bc-delete", "true")
    )]
    #[case::non_boolean_delete(
        "unreadable_delete_text",
        "  bc: \"abc123\"\n  bc-delete: \"yes\"\n  Expenses:Widgets  5.00 AUD\n",
        false,
        MetaEntry::text("bc-delete", "yes")
    )]
    #[case::boolean_handle(
        "unreadable_handle",
        "  bc: TRUE\n  Expenses:Widgets  5.00 AUD\n",
        false,
        MetaEntry::boolean("bc", true)
    )]
    fn an_unreadable_reserved_value_stays_in_the_metadata(
        #[case] name: &str,
        #[case] body: &str,
        #[case] on_posting: bool,
        #[case] kept: MetaEntry,
    ) {
        let tx = only_transaction(
            name,
            &format!("2026-01-02 * \"Generic Store\" \"Widgets\"\n{body}  Assets:Bank\n"),
        );
        let native = tx
            .native
            .clone()
            .expect("a reserved key brings a native block");
        assert!(!native.delete);
        let leg = tx.postings.first().expect("leg");
        if on_posting {
            assert_eq!(leg.metadata, vec![kept]);
            assert_eq!(
                leg.native.as_ref().and_then(|n| n.spread_from.clone()),
                None
            );
        } else {
            assert!(tx.metadata.contains(&kept), "{:?}", tx.metadata);
        }
    }

    #[test]
    fn escaped_strings_round_trip() {
        let tx = only_transaction(
            "escaped_strings",
            "2026-01-02 * \"Café \\\"Le Petit\\\" \\\\ 2\" \"Café \\\"Le Petit\\\" \\\\ 2\"\n  Expenses:Widgets  5.00 AUD\n  Assets:Bank\n",
        );
        assert_eq!(tx.description, "Café \"Le Petit\" \\ 2");
        assert_eq!(payee_of(&tx), Some("Café \"Le Petit\" \\ 2"));
    }
}
