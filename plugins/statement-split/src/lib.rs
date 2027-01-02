//! BorrowChecker report plugin that splits one credit card statement between
//! the people who share it.
//!
//! This crate implements [`bc_sdk::report::Reporter`] and is compiled to a WASM
//! component for use with the BorrowChecker plugin host.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]

use bc_sdk::report::Ledger;
use bc_sdk::report::Params;
use bc_sdk::report::Report;
use bc_sdk::report::ReportError;
use bc_sdk::report::ReportInfo;
use bc_sdk::report::Reporter;

mod calendar;
mod classify;
mod config;
mod ownership;
mod placement;
mod render;
mod split;
#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod testing;

use config::Config;
use split::History;

/// A saved config with what it selects from the ledger.
struct Card {
    /// The config.
    config: Config,
    /// The commodity the report counts in.
    commodity: String,
    /// The card's transactions.
    history: History,
}

impl Card {
    /// Reads the card's history.
    ///
    /// # Arguments
    ///
    /// * `ledger` - The ledger to read.
    /// * `config` - The saved config, as JSON.
    ///
    /// # Returns
    ///
    /// The config, the card's default commodity and every transaction on it.
    ///
    /// # Errors
    ///
    /// Returns [`ReportError::InvalidConfig`] when the config is incoherent, an
    /// account it names is not in the ledger or the card lists no commodity,
    /// and [`ReportError::Ledger`] when a read fails.
    fn read(ledger: &dyn Ledger, config: &str) -> Result<Self, ReportError> {
        let config = Config::parse(config)?;
        let accounts = ledger.accounts()?;
        let find = |path: &str| {
            accounts
                .iter()
                .find(|account| account.path == path)
                .ok_or_else(|| {
                    ReportError::InvalidConfig(format!("account `{path}` is not in the ledger"))
                })
        };
        let card = find(&config.account)?;
        find(&config.funding)?;
        for owner in &config.owners {
            find(&owner.envelope)?;
        }
        let commodity = card.commodities.first().cloned().ok_or_else(|| {
            ReportError::InvalidConfig(format!(
                "account `{}` lists no commodity; add one in the account's settings",
                card.path
            ))
        })?;

        let quoted = config.account.replace('\\', r"\\").replace('"', r#"\""#);
        let transactions = ledger.transactions(&format!(r#"account:="{quoted}""#))?;
        let history = History::build(&transactions, &accounts, &config, &commodity);
        Ok(Self {
            config,
            commodity,
            history,
        })
    }
}

/// Implements [`bc_sdk::report::Reporter`] for the statement split report.
#[non_exhaustive]
#[derive(Default)]
pub struct StatementSplitReport;

#[bc_sdk::reporter]
impl Reporter for StatementSplitReport {
    #[inline]
    fn name(&self) -> &str {
        "statement-split"
    }

    #[inline]
    fn validate(&self, config: &str) -> Result<(), ReportError> {
        Config::parse(config).map(|_config| ())
    }

    #[inline]
    fn describe(&self, ledger: &dyn Ledger, config: &str) -> Result<ReportInfo, ReportError> {
        let card = Card::read(ledger, config)?;
        Ok(render::info(
            &card.history,
            &card.config,
            ledger.settings().today,
        ))
    }

    #[inline]
    fn run(
        &self,
        ledger: &dyn Ledger,
        config: &str,
        params: &Params,
    ) -> Result<Report, ReportError> {
        let card = Card::read(ledger, config)?;
        let chosen = params.choice(render::STATEMENT)?;
        let today = ledger.settings().today;
        let mut report = if chosen == render::OVERVIEW {
            render::overview_report(&card.history, &card.config, &card.commodity, today)
        } else {
            let statement = card
                .history
                .statements(today, &card.config)
                .into_iter()
                .find(|statement| statement.label() == chosen)
                .ok_or_else(|| {
                    ReportError::InvalidParam(format!(
                        "{}: `{chosen}` is not a statement of the card",
                        render::STATEMENT
                    ))
                })?;
            let split = card.history.split(statement, &card.config);
            render::statement_report(&split, &card.config, &card.commodity)
        };
        report
            .warnings
            .extend(render::unmatched_tags(&card.config, &ledger.tags()?));
        Ok(report)
    }
}
