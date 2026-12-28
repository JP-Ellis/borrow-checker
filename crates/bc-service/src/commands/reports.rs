//! Command handlers for reports.

use bc_api::BcError;
use bc_api::Reply;
use bc_core::api::AccountRefs;
use bc_core::api::balances_to_amounts;

use crate::AppState;
use crate::Handle;
use crate::commands::accounts::resolve_tag_paths;
use crate::currencies::CREATE_FIRST;
use crate::currencies::Currencies;

impl AppState {
    /// Resolves the commodity a report is in to its registered spelling.
    ///
    /// Core compares codes exactly, so a misspelt one would match nothing and
    /// report a plausible zero.
    ///
    /// # Arguments
    ///
    /// * `typed` - The commodity as typed, or `None` for the
    ///   `display-commodity` setting.
    ///
    /// # Returns
    ///
    /// The registered code.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::NotFound`] if no commodity has the code, symbol or
    /// alias, or [`BcError::Internal`] if the registry fails to load.
    async fn report_commodity(&self, typed: Option<&str>) -> Result<String, BcError> {
        let text = typed.unwrap_or(&self.settings.display_commodity).trim();
        Currencies::load(&self.commodities)
            .await?
            .marked(text)
            .map(str::to_owned)
            .ok_or_else(|| {
                let source = if typed.is_some() {
                    ""
                } else {
                    ", the display-commodity setting"
                };
                BcError::NotFound(format!("currency '{text}'{source}; {CREATE_FIRST}"))
            })
    }
}

/// Reports net worth over the asset and liability accounts, archived included.
///
/// # Errors
///
/// As [`AppState::report_commodity`], or [`BcError::Internal`] if a lookup
/// fails or a sum overflows.
impl Handle<bc_api::commands::NetWorth> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::NetWorthArgs,
    ) -> Result<Reply<bc_api::NetWorth>, BcError> {
        let commodity = self.report_commodity(args.commodity.as_deref()).await?;
        let report = self
            .balance_engine
            .net_worth(&commodity, self.fx.as_ref())
            .await?;
        let accounts = self.accounts.list_all().await?;
        let refs = AccountRefs::new(&accounts);
        let holdings = report
            .rows
            .iter()
            .map(|row| {
                bc_api::NetWorthHolding::builder()
                    .account(refs.get(&row.account_id))
                    .archived(row.archived)
                    .balance(bc_api::Amount::from(&row.balance))
                    .valuation(bc_api::HoldingValuation::from(&row.valuation))
                    .build()
            })
            .collect();
        Ok(Reply::new(
            bc_api::NetWorth::builder()
                .total(bc_api::Amount::from(&report.total))
                .holdings(holdings)
                .converted(balances_to_amounts(&report.converted))
                .unvalued(balances_to_amounts(&report.unvalued))
                .build(),
        ))
    }
}

/// Totals postings by account over a window, rolled up the account tree.
///
/// # Errors
///
/// As [`AppState::report_commodity`] and [`AppState::resolve_account`];
/// [`BcError::NotFound`] for a tag path naming no tag;
/// [`BcError::Validation`] for a malformed one; or [`BcError::Internal`] if a
/// lookup fails or a sum overflows.
impl Handle<bc_api::commands::CategoryReport> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::CategoryReportArgs,
    ) -> Result<Reply<bc_api::CategoryReport>, BcError> {
        let bc_api::commands::CategoryReportArgs {
            start,
            end,
            accounts,
            tags,
            commodity,
        } = args;
        let mut account_ids = Vec::with_capacity(accounts.len());
        for raw in &accounts {
            account_ids.push(self.resolve_account(raw).await?);
        }
        let tag_ids = resolve_tag_paths(self, &tags).await?;
        let code = self.report_commodity(commodity.as_deref()).await?;

        let query = bc_core::search::TransactionQuery::windowed(
            Some(start),
            Some(end),
            &account_ids,
            &tag_ids,
        );
        let report =
            bc_core::category_totals(&self.transactions, &self.accounts, &query, &code).await?;
        let all = self.accounts.list_all().await?;
        let refs = AccountRefs::new(&all);
        let rows = report
            .rows
            .iter()
            .map(|row| {
                bc_api::CategoryRow::builder()
                    .account(refs.get(&row.account_id))
                    .depth(count(row.depth))
                    .own(bc_api::Amount::from(&row.own))
                    .rolled_up(bc_api::Amount::from(&row.rolled_up))
                    .build()
            })
            .collect();
        Ok(Reply::new(
            bc_api::CategoryReport::builder()
                .start(start)
                .end(end)
                .rows(rows)
                .total(bc_api::Amount::from(&report.total))
                .excluded_postings(count(report.excluded_postings))
                .ambiguous_transactions(count(report.ambiguous_transactions))
                .build(),
        ))
    }
}

/// Converts a count for the wire. One past `u32::MAX` stays at the maximum.
fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}
