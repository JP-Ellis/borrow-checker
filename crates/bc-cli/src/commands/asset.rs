//! Asset management sub-commands: record-valuation, depreciate, set-loan-terms, amortization, book-value.

use core::str::FromStr as _;

use bc_api::Amount;
use bc_api::CompoundingFrequency;
use bc_api::Period;
use bc_api::ValuationSource;
use bc_api::commands;
use clap::Subcommand;
use jiff::civil::Date;
use rust_decimal::Decimal;

use crate::commands::parse_date_or_today;
use crate::context::AppContext;
use crate::error::CliError;
use crate::error::CliResult;
use crate::output::emit;

/// Arguments for the `asset` subcommand.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct Args {
    /// The asset operation to perform.
    #[command(subcommand)]
    pub command: Command,
}

/// Available asset operations.
#[derive(Debug, Subcommand)]
#[non_exhaustive]
pub enum Command {
    /// Record a point-in-time market valuation for an asset account.
    RecordValuation {
        /// ID or colon-path of the account to record a valuation for.
        #[arg(long)]
        account: String,
        /// Market value (decimal, in the account's commodity).
        #[arg(long)]
        amount: String,
        /// Commodity code (e.g. AUD).
        #[arg(long)]
        commodity: String,
        /// Valuation source.
        #[arg(long, value_enum)]
        source: SourceArg,
        /// Business date of the valuation (YYYY-MM-DD, defaults to today).
        #[arg(long, value_name = "YYYY-MM-DD")]
        date: Option<String>,
        /// ID or colon-path of the counterpart account, taking the opposite posting of the valuation gap.
        #[arg(long)]
        counterpart: String,
    },
    /// Calculate and record depreciation for an asset account.
    Depreciate {
        /// ID or colon-path of the account to depreciate.
        #[arg(long)]
        account: String,
        /// Commodity code (e.g. AUD).
        #[arg(long)]
        commodity: String,
        /// End date of the depreciation period (YYYY-MM-DD, defaults to today).
        #[arg(long, value_name = "YYYY-MM-DD")]
        date: Option<String>,
        /// ID or colon-path of the expense account to debit (e.g. an `Expenses:Depreciation:*` account).
        #[arg(long)]
        expense_account: String,
    },
    /// Set or update loan terms for an asset account.
    SetLoanTerms {
        /// ID or colon-path of the account to attach loan terms to.
        #[arg(long)]
        account: String,
        /// Original principal amount.
        #[arg(long)]
        principal: String,
        /// Annual interest rate as a fraction (e.g. 0.065 = 6.5%).
        #[arg(long)]
        rate: String,
        /// Loan start date (YYYY-MM-DD).
        #[arg(long, value_name = "YYYY-MM-DD")]
        start: String,
        /// Total term in months.
        #[arg(long)]
        term_months: u32,
        /// Repayment frequency.
        #[arg(long, value_enum, default_value = "monthly")]
        frequency: FrequencyArg,
        /// Commodity code (e.g. AUD).
        #[arg(long)]
        commodity: String,
        /// Number of days in a custom repayment period (required when --frequency custom).
        #[arg(long, required_if_eq("frequency", "custom"))]
        period_days: Option<u32>,
        /// How interest compounds (default: daily, standard AU mortgage).
        #[arg(long, value_enum, default_value = "daily")]
        compounding_frequency: CompoundingFrequencyArg,
        /// ID or colon-path of an offset account (may be repeated).
        #[arg(long = "offset-account", value_name = "ACCOUNT")]
        offset_accounts: Vec<String>,
    },
    /// Display the full amortization schedule for an asset account.
    Amortization {
        /// ID or colon-path of the account with loan terms set.
        #[arg(long)]
        account: String,
    },
    /// Display the book value for an asset account.
    ///
    /// `book_value = acquisition_cost - SUM(recorded depreciation amounts)`.
    /// Returns nothing if no acquisition cost has been set.
    BookValue {
        /// ID or colon-path of the account to query.
        #[arg(long)]
        account: String,
        /// Commodity code (e.g. AUD).
        #[arg(long)]
        commodity: String,
    },
}

/// CLI representation of [`ValuationSource`].
#[non_exhaustive]
#[derive(Debug, Clone, clap::ValueEnum)]
pub enum SourceArg {
    /// An estimate by the owner.
    #[value(name = "manual-estimate")]
    ManualEstimate,
    /// A formal appraisal by a qualified professional.
    #[value(name = "professional-appraisal")]
    ProfessionalAppraisal,
    /// A government tax assessment.
    #[value(name = "tax-assessment")]
    TaxAssessment,
    /// Market data (exchange price, comparable sales).
    #[value(name = "market-data")]
    MarketData,
    /// An agreed value between parties.
    #[value(name = "agreed-value")]
    AgreedValue,
}

impl From<SourceArg> for ValuationSource {
    #[inline]
    fn from(arg: SourceArg) -> Self {
        match arg {
            SourceArg::ManualEstimate => Self::ManualEstimate,
            SourceArg::ProfessionalAppraisal => Self::ProfessionalAppraisal,
            SourceArg::TaxAssessment => Self::TaxAssessment,
            SourceArg::MarketData => Self::MarketData,
            SourceArg::AgreedValue => Self::AgreedValue,
        }
    }
}

/// CLI representation of [`Period`] repayment frequency.
#[non_exhaustive]
#[derive(Debug, Clone, clap::ValueEnum)]
pub enum FrequencyArg {
    /// Daily payments.
    Daily,
    /// Weekly payments.
    Weekly,
    /// Fortnightly payments.
    Fortnightly,
    /// Monthly payments.
    Monthly,
    /// Quarterly payments.
    Quarterly,
    /// A custom repayment period.
    #[value(name = "custom")]
    Custom,
}

/// CLI representation of [`CompoundingFrequency`].
#[non_exhaustive]
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub enum CompoundingFrequencyArg {
    /// Daily interest accrual (standard for Australian mortgages).
    Daily,
    /// Traditional: one compounding event per repayment period.
    Monthly,
}

impl From<CompoundingFrequencyArg> for CompoundingFrequency {
    #[inline]
    fn from(arg: CompoundingFrequencyArg) -> Self {
        match arg {
            CompoundingFrequencyArg::Daily => Self::Daily,
            CompoundingFrequencyArg::Monthly => Self::Monthly,
        }
    }
}

/// Executes the `asset` subcommand.
///
/// # Errors
///
/// Propagates any [`CliError`] from the core engine or output layer.
#[inline]
pub async fn execute(args: Args, ctx: &AppContext) -> CliResult<()> {
    match args.command {
        Command::RecordValuation {
            account,
            amount,
            commodity,
            source,
            date,
            counterpart,
        } => record_valuation(ctx, account, amount, commodity, source, date, counterpart).await,
        Command::Depreciate {
            account,
            commodity,
            date,
            expense_account,
        } => depreciate(ctx, account, commodity, date, expense_account).await,
        Command::SetLoanTerms {
            account,
            principal,
            rate,
            start,
            term_months,
            frequency,
            commodity,
            period_days,
            compounding_frequency,
            offset_accounts,
        } => {
            set_loan_terms(
                ctx,
                account,
                principal,
                rate,
                start,
                term_months,
                frequency,
                commodity,
                period_days,
                compounding_frequency,
                offset_accounts,
            )
            .await
        }
        Command::Amortization { account } => amortization(ctx, account).await,
        Command::BookValue { account, commodity } => book_value(ctx, account, commodity).await,
    }
}

/// Parses the decimal given for the flag that `what` describes.
///
/// # Errors
///
/// Returns [`CliError::Arg`] naming `what` if `raw` is not a decimal.
fn parse_decimal(what: &str, raw: &str) -> CliResult<Decimal> {
    raw.parse()
        .map_err(|e| CliError::Arg(format!("invalid {what} '{raw}': {e}")))
}

/// Records a market valuation for an asset account.
///
/// # Errors
///
/// Returns [`CliError::Arg`] for an invalid amount or date. Propagates
/// [`CliError`] from the backend.
async fn record_valuation(
    ctx: &AppContext,
    account: String,
    amount: String,
    commodity: String,
    source: SourceArg,
    date: Option<String>,
    counterpart: String,
) -> CliResult<()> {
    let value = Amount::new(parse_decimal("amount", &amount)?, commodity);
    let recorded_at = parse_date_or_today(date.as_deref())?;
    let args = commands::RecordValuationArgs {
        account,
        counterpart,
        value: value.clone(),
        source: source.into(),
        date: recorded_at,
    };
    let reply = ctx.backend.call::<commands::RecordValuation>(args).await?;
    emit(ctx, &reply, |id| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!(
                "Valuation recorded: {} {} on {recorded_at} (ID: {id})",
                value.value, value.currency_code
            );
        }
    })
}

/// Calculates and records depreciation for an asset account.
///
/// # Errors
///
/// Returns [`CliError::Arg`] for an invalid date. Propagates [`CliError`] from
/// the backend.
async fn depreciate(
    ctx: &AppContext,
    account: String,
    commodity: String,
    date: Option<String>,
    expense_account: String,
) -> CliResult<()> {
    let as_of = parse_date_or_today(date.as_deref())?;
    let args = commands::RecordDepreciationArgs {
        account: account.clone(),
        expense_account,
        commodity,
        as_of,
    };
    let reply = ctx
        .backend
        .call::<commands::RecordDepreciation>(args)
        .await?;
    emit(ctx, &reply, |&()| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Depreciation recorded for {account} up to {as_of}");
        }
    })
}

/// Sets or updates loan terms for an asset account.
///
/// # Errors
///
/// Returns [`CliError::Arg`] for an invalid amount, date or repayment period.
/// Propagates [`CliError`] from the backend.
#[expect(
    clippy::too_many_arguments,
    reason = "all parameters come from CLI flags"
)]
async fn set_loan_terms(
    ctx: &AppContext,
    account: String,
    principal: String,
    rate: String,
    start: String,
    term_months: u32,
    frequency: FrequencyArg,
    commodity: String,
    period_days: Option<u32>,
    compounding_frequency: CompoundingFrequencyArg,
    offset_accounts: Vec<String>,
) -> CliResult<()> {
    let start_date = Date::from_str(&start)
        .map_err(|e| CliError::Arg(format!("invalid start date '{start}': {e}")))?;
    let args = commands::SetLoanTermsArgs {
        account: account.clone(),
        principal: Amount::new(parse_decimal("principal", &principal)?, commodity),
        annual_rate: parse_decimal("rate", &rate)?,
        start_date,
        term_months,
        repayment_frequency: repayment_period(&frequency, period_days, start_date)?,
        compounding_frequency: compounding_frequency.into(),
        offset_accounts,
    };
    let reply = ctx.backend.call::<commands::SetLoanTerms>(args).await?;
    emit(ctx, &reply, |&()| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Loan terms set for account: {account}");
        }
    })
}

/// Pairs `--frequency` with `--period-days`.
///
/// # Arguments
///
/// * `frequency` - The `--frequency` value.
/// * `period_days` - The `--period-days` value, for a custom frequency.
/// * `start_date` - The loan's start, which anchors a fortnightly period.
///
/// # Errors
///
/// Returns [`CliError::Arg`] if a custom frequency has no days, or zero.
fn repayment_period(
    frequency: &FrequencyArg,
    period_days: Option<u32>,
    start_date: Date,
) -> CliResult<Period> {
    Ok(match frequency {
        FrequencyArg::Daily => Period::Daily,
        FrequencyArg::Weekly => Period::Weekly,
        FrequencyArg::Fortnightly => Period::Fortnightly { anchor: start_date },
        FrequencyArg::Monthly => Period::Monthly,
        FrequencyArg::Quarterly => Period::Quarterly,
        FrequencyArg::Custom => {
            let days = period_days.ok_or_else(|| {
                CliError::Arg("--period-days required when --frequency custom".into())
            })?;
            if days == 0 {
                return Err(CliError::Arg(
                    "--period-days must be at least 1 when --frequency custom".into(),
                ));
            }
            Period::Custom {
                days: Some(days),
                weeks: None,
                months: None,
            }
        }
    })
}

/// Displays the full amortization schedule for an asset account.
///
/// # Errors
///
/// Propagates [`CliError`] from the backend or JSON serialisation.
async fn amortization(ctx: &AppContext, account: String) -> CliResult<()> {
    let args = commands::AmortizationScheduleArgs { account };
    let reply = ctx
        .backend
        .call::<commands::AmortizationSchedule>(args)
        .await?;
    emit(ctx, &reply, |schedule| {
        if schedule.rows.is_empty() {
            #[expect(clippy::print_stdout, reason = "CLI output")]
            {
                println!("No amortization schedule (no loan terms set).");
            }
            return;
        }
        let rows: Vec<Vec<String>> = schedule
            .rows
            .iter()
            .map(|r| {
                vec![
                    r.payment_number.to_string(),
                    r.date.to_string(),
                    r.total_payment.to_string(),
                    r.principal.to_string(),
                    r.interest.to_string(),
                    r.remaining_balance.to_string(),
                ]
            })
            .collect();
        crate::output::print_table(
            &["#", "DATE", "TOTAL", "PRINCIPAL", "INTEREST", "BALANCE"],
            &rows,
        );
    })
}

/// Displays the book value for an asset account.
///
/// # Errors
///
/// Propagates [`CliError`] from the backend or JSON serialisation.
async fn book_value(ctx: &AppContext, account: String, commodity: String) -> CliResult<()> {
    let args = commands::BookValueArgs { account, commodity };
    let reply = ctx.backend.call::<commands::BookValue>(args).await?;
    emit(ctx, &reply, |value| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            match value {
                Some(amount) => println!("Book value: {} {}", amount.value, amount.currency_code),
                None => println!("No acquisition cost set for this account."),
            }
        }
    })
}
