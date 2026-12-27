//! Command handlers for asset valuation, depreciation and loans.

use std::collections::HashMap;

use bc_api::Reply;

use crate::AppState;
use crate::Handle;

/// Records a market valuation, posting the gap against the counterpart.
///
/// # Errors
///
/// As [`AppState::resolve_account`] for either account;
/// [`bc_api::BcError::Validation`] for an account that is not an asset, a
/// value that is not positive or a counterpart equal to the account; or
/// [`bc_api::BcError::Internal`] if the write fails.
impl Handle<bc_api::commands::RecordValuation> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::RecordValuationArgs,
    ) -> Result<Reply<String>, bc_api::BcError> {
        let bc_api::commands::RecordValuationArgs {
            account,
            counterpart,
            value,
            source,
            date,
        } = args;
        let account_id = self.resolve_account(&account).await?;
        let counterpart_id = self.resolve_account(&counterpart).await?;
        let warned = self
            .assets
            .record_valuation(
                &account_id,
                value.value,
                &value.currency_code,
                source.into(),
                date,
                &counterpart_id,
            )
            .await?;
        Ok(Reply::with_warnings(
            warned.value.to_string(),
            &warned.warnings,
        ))
    }
}

/// Calculates and records depreciation up to a date.
///
/// # Errors
///
/// As [`AppState::resolve_account`] for either account;
/// [`bc_api::BcError::Validation`] for an account that is not an asset, has no
/// complete acquisition record or is already depreciated past the date; or
/// [`bc_api::BcError::Internal`] if the write fails.
impl Handle<bc_api::commands::RecordDepreciation> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::RecordDepreciationArgs,
    ) -> Result<Reply<()>, bc_api::BcError> {
        let bc_api::commands::RecordDepreciationArgs {
            account,
            expense_account,
            commodity,
            as_of,
        } = args;
        let account_id = self.resolve_account(&account).await?;
        let expense_id = self.resolve_account(&expense_account).await?;
        self.assets
            .record_depreciation(&account_id, &commodity, as_of, &expense_id)
            .await?;
        Ok(Reply::new(()))
    }
}

/// Sets an account's loan terms.
///
/// # Errors
///
/// As [`AppState::resolve_account`] for the account and each offset account;
/// [`bc_api::BcError::Validation`] for an account that is not an asset, or
/// terms core refuses; or [`bc_api::BcError::Internal`] if the write fails.
impl Handle<bc_api::commands::SetLoanTerms> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::SetLoanTermsArgs,
    ) -> Result<Reply<()>, bc_api::BcError> {
        let bc_api::commands::SetLoanTermsArgs {
            account,
            principal,
            annual_rate,
            start_date,
            term_months,
            repayment_frequency,
            compounding_frequency,
            offset_accounts,
        } = args;
        let account_id = self.resolve_account(&account).await?;
        let mut offset_ids = Vec::with_capacity(offset_accounts.len());
        for raw in &offset_accounts {
            offset_ids.push(self.resolve_account(raw).await?);
        }
        let terms = bc_models::LoanTerms::builder()
            .account_id(account_id)
            .principal(principal.value)
            .annual_rate(annual_rate)
            .start_date(start_date)
            .term_months(term_months)
            .repayment_frequency(repayment_frequency)
            .compounding_frequency(compounding_frequency.into())
            .offset_account_ids(offset_ids)
            .commodity(principal.currency_code)
            .build();
        self.loans.set_loan_terms(&terms).await?;
        Ok(Reply::new(()))
    }
}

/// Computes a loan's repayment schedule, with each offset account at its
/// current balance in the loan's commodity.
///
/// # Errors
///
/// As [`AppState::resolve_account`]; [`bc_api::BcError::NotFound`] for an
/// account without loan terms; [`bc_api::BcError::Validation`] for terms that
/// give no schedule; or [`bc_api::BcError::Internal`] if a lookup fails.
impl Handle<bc_api::commands::AmortizationSchedule> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::AmortizationScheduleArgs,
    ) -> Result<Reply<bc_api::AmortizationSchedule>, bc_api::BcError> {
        let account_id = self.resolve_account(&args.account).await?;
        let terms = self
            .loans
            .loan_terms_for(&account_id)
            .await?
            .ok_or_else(|| bc_api::BcError::NotFound(format!("loan terms for {account_id}")))?;
        let mut offset_balances = HashMap::new();
        for offset_id in terms.offset_account_ids() {
            let balance = self
                .balance_engine
                .balance_for(offset_id, terms.commodity())
                .await?;
            offset_balances.insert(offset_id.clone(), balance.value());
        }
        let rows = self
            .loans
            .amortization_schedule(&account_id, offset_balances)
            .await?;
        Ok(Reply::new(
            bc_api::AmortizationSchedule::builder()
                .commodity(terms.commodity())
                .rows(rows.iter().map(bc_api::AmortizationPayment::from).collect())
                .build(),
        ))
    }
}

/// Reports an account's book value.
///
/// # Errors
///
/// As [`AppState::resolve_account`], or [`bc_api::BcError`] if the lookup
/// fails.
impl Handle<bc_api::commands::BookValue> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::BookValueArgs,
    ) -> Result<Reply<Option<bc_api::Amount>>, bc_api::BcError> {
        let bc_api::commands::BookValueArgs { account, commodity } = args;
        let account_id = self.resolve_account(&account).await?;
        let value = self.assets.book_value(&account_id, &commodity).await?;
        Ok(Reply::new(value.map(|v| bc_api::Amount::new(v, commodity))))
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_api::Amount;
    use bc_api::BcError;
    use bc_api::commands;
    use pretty_assertions::assert_eq;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;
    use tempfile::TempDir;

    use crate::AppState;

    /// A state holding a loan account, an offset account and a counterpart.
    async fn open_state(dir: &TempDir) -> AppState {
        let mut settings = bc_config::Settings::default();
        settings.set_db_path(dir.path().join("ledger.db"));
        settings.set_backup_dir(dir.path().join("backups"));
        let state = AppState::open(&settings).await.expect("open");
        for path in ["Assets:Loan", "Assets:Offset", "Equity:Opening"] {
            state
                .call::<commands::CreateAccountPath>(
                    commands::CreateAccountPathArgs::builder()
                        .path(path.to_owned())
                        .tags(Vec::new())
                        .build(),
                )
                .await
                .expect(path);
        }
        state
    }

    /// Values the offset account at `value` AUD.
    async fn fund_offset(state: &AppState, value: Decimal) {
        state
            .call::<commands::RecordValuation>(commands::RecordValuationArgs {
                account: "Assets:Offset".to_owned(),
                counterpart: "Equity:Opening".to_owned(),
                value: Amount::new(value, "AUD"),
                source: bc_api::ValuationSource::ManualEstimate,
                date: jiff::civil::date(2026, 1, 1),
            })
            .await
            .expect("fund the offset account");
    }

    /// The first repayment's interest on `Assets:Loan`.
    async fn first_interest(state: &AppState) -> Decimal {
        let schedule = state
            .call::<commands::AmortizationSchedule>(commands::AmortizationScheduleArgs {
                account: "Assets:Loan".to_owned(),
            })
            .await
            .expect("schedule")
            .value;
        assert_eq!(schedule.commodity, "AUD");
        schedule.rows.first().expect("a repayment").interest
    }

    #[tokio::test]
    async fn a_schedule_charges_interest_net_of_the_offset_balance() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let missing = state
            .call::<commands::AmortizationSchedule>(commands::AmortizationScheduleArgs {
                account: "Assets:Loan".to_owned(),
            })
            .await;
        assert!(
            matches!(missing, Err(BcError::NotFound(_))),
            "no terms yet: {missing:?}"
        );
        state
            .call::<commands::SetLoanTerms>(
                commands::SetLoanTermsArgs::builder()
                    .account("Assets:Loan")
                    .principal(Amount::new(dec!(12000.00), "AUD"))
                    .annual_rate(dec!(0.06))
                    .start_date(jiff::civil::date(2026, 1, 1))
                    .term_months(12)
                    .repayment_frequency(bc_api::Period::Monthly)
                    .compounding_frequency(bc_api::CompoundingFrequency::Monthly)
                    .offset_accounts(vec!["Assets:Offset".to_owned()])
                    .build(),
            )
            .await
            .expect("set terms");

        let unfunded = first_interest(&state).await;
        fund_offset(&state, dec!(4000.00)).await;
        let funded = first_interest(&state).await;

        assert_eq!((unfunded, funded), (dec!(60.00), dec!(40.00)));
    }
}
