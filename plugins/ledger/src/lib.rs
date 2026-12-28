//! BorrowChecker plugin for the Ledger plain-text accounting format.
//!
//! This crate implements [`bc_sdk::Importer`] for Ledger files and is compiled
//! to a WASM component for use with the BorrowChecker plugin host.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]

use bc_sdk::Amount;
use bc_sdk::Directive;
use bc_sdk::ImportConfig;
use bc_sdk::ImportError;
use bc_sdk::ImportOutput;
use bc_sdk::MetaEntry;
use bc_sdk::RawPosting;
use bc_sdk::RawTransaction;
use bc_sdk::SourceLocation;
use bc_sdk::StatementLocation;

mod ast;
mod config;
mod parser;

use ast::Entry;
use config::Config;
use parser::parse;

/// Implements [`bc_sdk::Importer`] for the Ledger plain-text accounting format.
#[non_exhaustive]
pub struct LedgerImporter;

impl LedgerImporter {
    /// Creates a new [`LedgerImporter`].
    #[inline]
    #[must_use = "constructs a `LedgerImporter` without importing anything"]
    pub fn new() -> Self {
        Self
    }
}

impl Default for LedgerImporter {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

#[bc_sdk::importer]
impl bc_sdk::Importer for LedgerImporter {
    #[inline]
    fn name(&self) -> &str {
        "ledger"
    }

    /// Parses `cfg.source_file` as a Ledger file and returns the transactions.
    ///
    /// # Arguments
    ///
    /// * `config` - Importer configuration; must supply `source_file`.
    ///
    /// # Returns
    ///
    /// Directives parsed from the ledger entries, with `source_file` as the
    /// one parsed source.
    ///
    /// # Errors
    ///
    /// Returns [`ImportError::BadValue`] if `source_file` cannot be read, or
    /// [`ImportError::Parse`] if the file is not valid UTF-8, if a parse
    /// error is encountered, or if a transaction entry has no postings.
    #[inline]
    fn import(&self, config: ImportConfig) -> Result<ImportOutput, ImportError> {
        let cfg: Config = config.as_typed()?;
        let bytes = std::fs::read(&cfg.source_file).map_err(|e| ImportError::BadValue {
            field: "source_file".to_owned(),
            detail: format!("cannot read {:?}: {e}", cfg.source_file),
        })?;
        let text = core::str::from_utf8(&bytes)
            .map_err(|e| ImportError::Parse(format!("file is not valid UTF-8: {e}")))?;

        let entries = parse(text).map_err(ImportError::Parse)?;
        let file = &cfg.source_file;

        let mut raw_txs = Vec::new();

        for entry in entries {
            let Entry::Transaction(tx) = entry else {
                continue;
            };

            if tx.postings.is_empty() {
                return Err(ImportError::Parse("transaction has no postings".into()));
            }

            let mut postings = Vec::with_capacity(tx.postings.len());
            for posting in tx.postings {
                let amount = posting
                    .amount
                    .map(|ast::PostingAmount { value, commodity }| Amount::new(value, commodity));
                postings.push(
                    RawPosting::builder()
                        .account(posting.account)
                        .maybe_amount(amount)
                        .build(),
                );
            }

            let payee = if tx.payee.is_empty() {
                None
            } else {
                Some(tx.payee.clone())
            };
            let description = tx.comment.unwrap_or(tx.payee);

            raw_txs.push(
                RawTransaction::builder()
                    .date(tx.date)
                    .description(description)
                    .metadata(
                        payee
                            .into_iter()
                            .map(|name| MetaEntry::text("payee", name))
                            .collect(),
                    )
                    .source_location(
                        SourceLocation::builder()
                            .display(format!("{file}:{}", tx.line))
                            .build(),
                    )
                    .postings(postings)
                    .build(),
            );
        }

        Ok(ImportOutput::single(
            file,
            raw_txs.into_iter().map(Directive::from).collect(),
        ))
    }

    /// Accepts every configuration without checking it.
    ///
    /// Config validation rules for the ledger importer are not implemented
    /// yet; see [issue #361](https://github.com/JP-Ellis/borrow-checker/issues/361).
    #[inline]
    fn validate(&self, _config: ImportConfig) -> Result<(), ImportError> {
        Ok(())
    }

    /// Returns the directory of `source_file`, and its name as the only one read.
    #[inline]
    fn source_location(&self, config: ImportConfig) -> Result<StatementLocation, ImportError> {
        let cfg: Config = config.as_typed()?;
        StatementLocation::of_file(&cfg.source_file)
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use std::io::Write as _;

    use bc_sdk::Importer as _;
    use bc_sdk::MetaValue;
    use pretty_assertions::assert_eq;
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

    /// Writes `text` to a fresh ledger file inside a fresh temp directory
    /// named after `test_name` and returns an [`ImportConfig`] pointing at it.
    fn test_config(test_name: &str, text: &str) -> ImportConfig {
        // Kept on disk: the returned config names a file inside it.
        let dir = tempfile::Builder::new()
            .prefix(&format!("bc-ledger-{test_name}-"))
            .tempdir()
            .expect("tempdir")
            .keep();
        let path = dir.join("ledger.dat");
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

    #[test]
    #[expect(
        clippy::indexing_slicing,
        reason = "test indices are known to be valid"
    )]
    fn imports_simple_transaction() {
        let input = "2025-01-15 * Woolworths\n    Expenses:Food    50.00 AUD\n    Assets:Bank   -50.00 AUD\n";
        let txs = transactions(
            LedgerImporter
                .import(test_config("imports_simple_transaction", input))
                .expect("import"),
        );
        assert_eq!(txs.len(), 1);
        assert_eq!(payee_of(&txs[0]), Some("Woolworths"));
        assert_eq!(txs[0].date, bc_sdk::Date::new(2025_i32, 1_u8, 15_u8));
        assert_eq!(txs[0].postings.len(), 2);
        assert_eq!(txs[0].postings[0].account, "Expenses:Food");
        assert_eq!(
            txs[0].postings[0].amount,
            Some(Amount::new(dec!(50.00), "AUD"))
        );
        assert_eq!(txs[0].postings[1].account, "Assets:Bank");
        assert_eq!(
            txs[0].postings[1].amount,
            Some(Amount::new(dec!(-50.00), "AUD"))
        );
    }

    #[test]
    #[expect(
        clippy::indexing_slicing,
        reason = "test indices are known to be valid"
    )]
    fn elided_posting_maps_to_none_amount() {
        let input = "2025-01-17 Rent\n    Expenses:Rent    1500.00 AUD\n    Assets:Bank\n";
        let txs = transactions(
            LedgerImporter
                .import(test_config("elided_posting_maps_to_none_amount", input))
                .expect("import"),
        );
        assert_eq!(txs.len(), 1);
        assert_eq!(txs[0].postings.len(), 2);
        assert_eq!(txs[0].postings[0].account, "Expenses:Rent");
        assert_eq!(
            txs[0].postings[0].amount,
            Some(Amount::new(dec!(1500.00), "AUD"))
        );
        assert_eq!(txs[0].postings[1].account, "Assets:Bank");
        assert_eq!(txs[0].postings[1].amount, None);
    }

    #[test]
    fn comments_and_blank_lines_ignored() {
        let input = "; comment\n\n2025-01-15 * A\n    X    1.00 AUD\n    Y   -1.00 AUD\n";
        let txs = transactions(
            LedgerImporter
                .import(test_config("comments_and_blank_lines_ignored", input))
                .expect("import"),
        );
        assert_eq!(txs.len(), 1);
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
        let input = "; opening comment\n\n2025-01-15 * Woolworths\n    Expenses:Food    50.00 AUD\n    Assets:Bank   -50.00 AUD\n";
        let config = test_config("source_location_names_the_file", input);
        let expected = format!("{}:3", source_file(&config));

        let txs = transactions(LedgerImporter.import(config).expect("import"));
        assert_eq!(txs.len(), 1);
        let location = txs[0]
            .source_location
            .as_ref()
            .expect("the ledger plugin reports where each transaction came from");
        assert_eq!(location.display, expected);
        assert!(
            location.uri.is_none(),
            "the ledger plugin does not populate a uri"
        );
    }
}
