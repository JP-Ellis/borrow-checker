//! Budget management sub-commands: list, create, revise, revisions, archive,
//! status.

use bc_api::BudgetIntent;
use bc_api::BudgetPatch;
use bc_api::BudgetRevisionView;
use bc_api::BudgetTargetText;
use bc_api::Period;
use bc_api::RolloverPolicy;
use bc_api::commands;
use clap::Subcommand;
use jiff::civil::Date;
use rust_decimal::Decimal;

use crate::commands::parse_date_or_today;
use crate::context::AppContext;
use crate::error::CliError;
use crate::error::CliResult;
use crate::output::emit;
use crate::period::PeriodArg;
use crate::period::PeriodInputs;

/// Arguments for the `budget` subcommand.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct Args {
    /// The budget operation to perform.
    #[command(subcommand)]
    pub command: Command,
}

/// Available budget operations.
#[non_exhaustive]
#[derive(Debug, Subcommand)]
pub enum Command {
    /// List all active budgets.
    List,
    /// Create a new budget anchored to an account.
    Create {
        /// Account ID to anchor this budget to.
        #[arg(long)]
        account: String,
        /// Optional tag filter ID (descendant-or-equal matching).
        #[arg(long)]
        tag_filter: Option<String>,
        /// Display name (defaults to the account name).
        #[arg(long)]
        name: Option<String>,
        /// Target per period: a number or an expression such as '(30.00 / 4)'.
        #[arg(long)]
        target: Option<String>,
        /// Commodity code for the target (e.g. AUD, USD). Required when --target is set.
        #[arg(long)]
        commodity: Option<String>,
        /// What the target is for; defaults by account type (Expense: limit, else: goal).
        #[arg(long, value_enum)]
        intent: Option<IntentArg>,
        /// Budget period type.
        #[arg(long, default_value = "monthly")]
        period: PeriodArg,
        /// Days component of a custom period duration.
        #[arg(long)]
        duration_days: Option<u32>,
        /// Weeks component of a custom period duration.
        #[arg(long)]
        duration_weeks: Option<u32>,
        /// Months component of a custom period duration.
        #[arg(long)]
        duration_months: Option<u32>,
        /// Month the financial year starts in. Overrides the configured value.
        #[arg(long)]
        fy_start_month: Option<u8>,
        /// Day the financial year starts on. Overrides the configured value.
        #[arg(long)]
        fy_start_day: Option<u8>,
        /// Rollover policy.
        #[arg(long, value_enum, default_value = "reset-to-zero")]
        rollover: RolloverArg,
        /// Date the initial revision takes effect (YYYY-MM-DD); defaults to today.
        /// Inside a calendar period, the first target counts for the days left.
        #[arg(long)]
        effective: Option<String>,
    },
    /// Change a budget from a date on, keeping its earlier figures.
    ///
    /// Adds a revision in force from --effective until the next one. Budget
    /// periods follow the calendar, so a date inside a period splits it: each
    /// revision's target counts for its share of the days. A change of --period
    /// starts a new period on that date, as any custom period does. A field
    /// left out keeps its value in the revision in force on that date, or in
    /// the first revision when the date precedes them all. A date that already
    /// starts a revision is refused.
    Revise(ReviseArgs),
    /// List every revision of a budget, oldest first.
    ///
    /// Each target is the stored figure for one period of its revision. The
    /// revision in force today is marked.
    Revisions {
        /// Budget ID to list.
        id: String,
    },
    /// Archive a budget (hides it; data is preserved).
    Archive {
        /// Budget ID to archive.
        id: String,
    },
    /// Show budget status for all active budgets.
    Status {
        /// Date to evaluate status as of (YYYY-MM-DD). Defaults to today.
        #[arg(long)]
        as_of: Option<String>,
    },
    /// Update a budget's name, target, or rollover policy.
    Update {
        /// Budget ID to update.
        #[arg(long)]
        id: String,
        /// New display name (omit to keep existing).
        #[arg(long)]
        name: Option<String>,
        /// Clear the display name.
        #[arg(long, conflicts_with = "name")]
        clear_name: bool,
        /// New target per period: a number or an expression such as '(30.00 / 4)'.
        #[arg(long)]
        target: Option<String>,
        /// Commodity code for the new target (required when --target is set).
        #[arg(long)]
        commodity: Option<String>,
        /// Clear the allocation target (make tracking-only).
        #[arg(long, conflicts_with_all = ["target", "commodity"])]
        clear_target: bool,
        /// New rollover policy.
        #[arg(long, value_enum)]
        rollover: Option<RolloverArg>,
        /// What the target is for (omit to keep the stored intent).
        #[arg(long, value_enum)]
        intent: Option<IntentArg>,
    },
}

/// Arguments for `budget revise`.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct ReviseArgs {
    /// Budget ID to revise.
    pub id: String,
    /// Date the revision takes effect (YYYY-MM-DD).
    #[arg(long)]
    pub effective: Date,
    /// New display name.
    #[arg(long)]
    pub name: Option<String>,
    /// New target per period: a number or an expression such as '(30.00 / 4)'.
    #[arg(long)]
    pub target: Option<String>,
    /// Commodity code for the new target (required when --target is set).
    #[arg(long)]
    pub commodity: Option<String>,
    /// Clear the allocation target (make tracking-only).
    #[arg(long, conflicts_with_all = ["target", "commodity"])]
    pub clear_target: bool,
    /// What the target is for.
    #[arg(long, value_enum)]
    pub intent: Option<IntentArg>,
    /// New budget period type.
    #[arg(long)]
    pub period: Option<PeriodArg>,
    /// Days component of a custom period duration.
    #[arg(long, requires = "period")]
    pub duration_days: Option<u32>,
    /// Weeks component of a custom period duration.
    #[arg(long, requires = "period")]
    pub duration_weeks: Option<u32>,
    /// Months component of a custom period duration.
    #[arg(long, requires = "period")]
    pub duration_months: Option<u32>,
    /// Month the financial year starts in. Overrides the configured value.
    #[arg(long, requires = "period")]
    pub fy_start_month: Option<u8>,
    /// Day the financial year starts on. Overrides the configured value.
    #[arg(long, requires = "period")]
    pub fy_start_day: Option<u8>,
    /// New rollover policy.
    #[arg(long, value_enum)]
    pub rollover: Option<RolloverArg>,
}

/// CLI representation of budget intents.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub enum IntentArg {
    /// Stay within the target: spending, a drawdown.
    Limit,
    /// Reach at least the target: savings, expected income.
    Goal,
    /// Land near the target: interest accrual, a known bill.
    Estimate,
}

impl From<IntentArg> for BudgetIntent {
    #[inline]
    fn from(arg: IntentArg) -> Self {
        match arg {
            IntentArg::Limit => Self::Limit,
            IntentArg::Goal => Self::Goal,
            IntentArg::Estimate => Self::Estimate,
        }
    }
}

/// CLI representation of rollover policies.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub enum RolloverArg {
    /// Unspent balance carries into next period.
    #[value(name = "carry-forward")]
    CarryForward,
    /// Balance resets each period.
    #[value(name = "reset-to-zero")]
    ResetToZero,
    /// Carry forward, capped at the allocation target.
    #[value(name = "cap-at-target")]
    CapAtTarget,
}

impl From<RolloverArg> for RolloverPolicy {
    #[inline]
    fn from(arg: RolloverArg) -> Self {
        match arg {
            RolloverArg::CarryForward => Self::CarryForward,
            RolloverArg::ResetToZero => Self::ResetToZero,
            RolloverArg::CapAtTarget => Self::CapAtTarget,
        }
    }
}

/// Executes the `budget` subcommand.
///
/// # Errors
///
/// Propagates any [`CliError`] from the core engine or output layer.
#[inline]
pub async fn execute(args: Args, ctx: &AppContext) -> CliResult<()> {
    match args.command {
        Command::List => list(ctx).await,
        Command::Create {
            account,
            tag_filter,
            name,
            target,
            commodity,
            intent,
            period,
            duration_days,
            duration_weeks,
            duration_months,
            fy_start_month,
            fy_start_day,
            rollover,
            effective,
        } => {
            create(
                ctx,
                account,
                tag_filter,
                name,
                target,
                commodity,
                intent,
                period,
                duration_days,
                duration_weeks,
                duration_months,
                fy_start_month,
                fy_start_day,
                rollover,
                effective,
            )
            .await
        }
        Command::Revise(revise_args) => revise(ctx, revise_args).await,
        Command::Revisions { id } => revisions(ctx, id).await,
        Command::Archive { id } => archive(ctx, id).await,
        Command::Update {
            id,
            name,
            clear_name,
            target,
            commodity,
            clear_target,
            rollover,
            intent,
        } => {
            update_budget(
                ctx,
                id,
                name,
                clear_name,
                target,
                commodity,
                clear_target,
                rollover,
                intent,
            )
            .await
        }
        Command::Status { as_of } => status(ctx, as_of).await,
    }
}

/// The text of a table cell with nothing to show.
const EMPTY: &str = "\u{2014}";

/// Returns today's local date.
fn today() -> Date {
    jiff::ZonedDateTime::now().date()
}

/// Names `policy` as `--rollover` takes it.
fn rollover_flag(policy: RolloverPolicy) -> &'static str {
    match policy {
        RolloverPolicy::CarryForward => "carry-forward",
        RolloverPolicy::ResetToZero => "reset-to-zero",
        RolloverPolicy::CapAtTarget => "cap-at-target",
        _ => "unknown",
    }
}

/// Pairs `--target` with `--commodity`.
///
/// # Arguments
///
/// * `target` - The `--target` text.
/// * `commodity` - The `--commodity` code.
///
/// # Returns
///
/// The target, or `None` when neither flag is given.
///
/// # Errors
///
/// Returns [`CliError::Arg`] when only one flag is given.
fn target_text(
    target: Option<String>,
    commodity: Option<String>,
) -> CliResult<Option<BudgetTargetText>> {
    match (target, commodity) {
        (Some(text), Some(code)) => Ok(Some(BudgetTargetText::new(text, code))),
        (None, None) => Ok(None),
        (Some(_), None) => Err(CliError::Arg(
            "--commodity is required when --target is set".to_owned(),
        )),
        (None, Some(_)) => Err(CliError::Arg(
            "--target is required when --commodity is set".to_owned(),
        )),
    }
}

/// List all active budgets.
async fn list(ctx: &AppContext) -> CliResult<()> {
    let args = commands::ListBudgetsArgs { as_of: today() };
    let reply = ctx.backend.call::<commands::ListBudgets>(args).await?;
    emit(ctx, &reply, |budgets| {
        if budgets.is_empty() {
            #[expect(clippy::print_stdout, reason = "CLI output")]
            {
                println!("No budgets.");
            }
            return;
        }
        let rows: Vec<Vec<String>> = budgets
            .iter()
            .map(|b| {
                let rev = b.governing.as_ref();
                let cell = |text: Option<String>| text.unwrap_or_else(|| EMPTY.to_owned());
                vec![
                    b.id.clone(),
                    b.account.id.clone(),
                    cell(rev.and_then(|r| r.name.clone())),
                    cell(rev.map(|r| period_display(&r.period))),
                    cell(
                        rev.and_then(|r| r.target.as_ref())
                            .map(|t| format!("{} {}", t.value, t.currency_code)),
                    ),
                    cell(rev.map(|r| rollover_flag(r.rollover).to_owned())),
                ]
            })
            .collect();
        crate::output::print_table(
            &["ID", "ACCOUNT", "NAME", "PERIOD", "TARGET", "ROLLOVER"],
            &rows,
        );
    })
}

/// Create a new budget anchored to an account.
#[expect(
    clippy::too_many_arguments,
    reason = "each argument maps to a CLI flag"
)]
async fn create(
    ctx: &AppContext,
    account: String,
    tag_filter: Option<String>,
    name: Option<String>,
    target: Option<String>,
    commodity: Option<String>,
    intent_arg: Option<IntentArg>,
    period_arg: PeriodArg,
    duration_days: Option<u32>,
    duration_weeks: Option<u32>,
    duration_months: Option<u32>,
    fy_start_month: Option<u8>,
    fy_start_day: Option<u8>,
    rollover_arg: RolloverArg,
    effective: Option<String>,
) -> CliResult<()> {
    // The ledger's own settings, since the period is stored with the budget.
    let configured = crate::period::ledger_inputs(&ctx.backend).await?;
    let period = crate::period::resolve(
        period_arg,
        &PeriodInputs {
            duration_days,
            duration_weeks,
            duration_months,
            fy_start_month: fy_start_month.unwrap_or(configured.fy_start_month),
            fy_start_day: fy_start_day.unwrap_or(configured.fy_start_day),
            ..configured
        },
    )?;

    let (target_value, target_currency) = target_text(target, commodity)?
        .map(|t| (t.text, t.currency_code))
        .unzip();
    let args = commands::CreateBudgetArgs {
        account_id: account,
        effective_from: parse_date_or_today(effective.as_deref())?,
        name,
        target: target_value,
        target_currency,
        intent: intent_arg.map(BudgetIntent::from),
        period,
        rollover: rollover_arg.into(),
        tag_filter: tag_filter.map(|id| bc_api::TagInfo::new(id.clone(), id)),
    };
    let reply = ctx.backend.call::<commands::CreateBudget>(args).await?;
    emit(ctx, &reply, |budget| {
        let label = budget.governing.as_ref().and_then(|r| r.name.as_deref());
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!(
                "Created budget: {} on account {} ({})",
                label.unwrap_or("(unnamed)"),
                budget.account.id,
                budget.id
            );
        }
    })
}

/// Adds a revision that changes a budget from a date on.
async fn revise(ctx: &AppContext, args: ReviseArgs) -> CliResult<()> {
    let ReviseArgs {
        id,
        effective,
        name,
        target,
        commodity,
        clear_target,
        intent,
        period,
        duration_days,
        duration_weeks,
        duration_months,
        fy_start_month,
        fy_start_day,
        rollover,
    } = args;
    let given_target = target_text(target, commodity)?;
    let given_period = match period {
        Some(selected) => {
            let configured = crate::period::ledger_inputs(&ctx.backend).await?;
            Some(crate::period::resolve(
                selected,
                &PeriodInputs {
                    duration_days,
                    duration_weeks,
                    duration_months,
                    fy_start_month: fy_start_month.unwrap_or(configured.fy_start_month),
                    fy_start_day: fy_start_day.unwrap_or(configured.fy_start_day),
                    ..configured
                },
            )?)
        }
        None => None,
    };

    let revisions = ctx
        .backend
        .call::<commands::ListBudgetRevisions>(commands::ListBudgetRevisionsArgs {
            budget_id: id.clone(),
            display_start: effective,
            display_end: effective,
        })
        .await?
        .value;
    let base =
        in_force(revisions, effective).ok_or_else(|| bc_api::BcError::NotFound(id.clone()))?;
    let kept_target = base.target.map(|amount| {
        BudgetTargetText::new(
            base.target_expr.unwrap_or_else(|| amount.value.to_string()),
            amount.currency_code,
        )
    });
    let (target_value, target_currency) = if clear_target {
        None
    } else {
        given_target.or(kept_target)
    }
    .map(|t| (t.text, t.currency_code))
    .unzip();

    let reply = ctx
        .backend
        .call::<commands::ReviseBudget>(commands::ReviseBudgetArgs {
            budget_id: id.clone(),
            revision_id: None,
            effective_from: effective,
            name: name.or(base.name),
            target: target_value,
            target_currency,
            intent: Some(intent.map_or(base.intent, BudgetIntent::from)),
            rollover: rollover.map_or(base.rollover, RolloverPolicy::from),
            period: given_period.unwrap_or(base.period),
            tag_filter: base.tag_filter,
        })
        .await?;
    emit(ctx, &reply, |budget| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Revised budget {id} from {effective}");
        }
        if let Some(revision) = &budget.governing {
            print_revision(revision);
        }
    })
}

/// Lists every revision of a budget, marking the one in force today.
async fn revisions(ctx: &AppContext, id: String) -> CliResult<()> {
    let today = today();
    // An empty window: the reply carries no overlap with one.
    let reply = ctx
        .backend
        .call::<commands::ListBudgetRevisions>(commands::ListBudgetRevisionsArgs {
            budget_id: id.clone(),
            display_start: today,
            display_end: today,
        })
        .await?;
    if reply.value.is_empty() {
        return Err(bc_api::BcError::NotFound(id).into());
    }
    emit(ctx, &reply, |revisions| {
        for revision in revisions {
            let in_force = revision.effective_from <= today
                && revision.reign_end.is_none_or(|end| today < end);
            let mark = if in_force { "  (in force)" } else { "" };
            #[expect(clippy::print_stdout, reason = "CLI output")]
            {
                println!("{}  {}{mark}", revision.effective_from, revision.id);
            }
            print_revision(revision);
        }
    })
}

/// The revision in force on `date`, or the first one when `date` precedes
/// them all.
///
/// # Arguments
///
/// * `revisions` - A budget's revisions, oldest first.
/// * `date` - The date asked about.
///
/// # Returns
///
/// The revision, or `None` when there are none.
fn in_force(revisions: Vec<BudgetRevisionView>, date: Date) -> Option<BudgetRevisionView> {
    let later = revisions.partition_point(|revision| revision.effective_from <= date);
    revisions.into_iter().nth(later.saturating_sub(1))
}

/// Archive a budget by ID, hiding it from active lists while preserving history.
async fn archive(ctx: &AppContext, id: String) -> CliResult<()> {
    let args = commands::ArchiveBudgetArgs {
        budget_id: id.clone(),
    };
    let reply = ctx.backend.call::<commands::ArchiveBudget>(args).await?;
    emit(ctx, &reply, |&()| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Archived budget: {id}");
        }
    })
}

/// Show budget status for all active budgets as of a given date.
async fn status(ctx: &AppContext, as_of_str: Option<String>) -> CliResult<()> {
    let as_of = as_of_str.map_or_else(
        || Ok(today()),
        |s| {
            s.parse::<Date>()
                .map_err(|e| CliError::Arg(format!("invalid as-of date '{s}': {e}")))
        },
    )?;
    let args = commands::BudgetStatusArgs { as_of };
    let reply = ctx.backend.call::<commands::BudgetStatus>(args).await?;
    emit(ctx, &reply, |statuses| {
        if statuses.is_empty() {
            #[expect(clippy::print_stdout, reason = "CLI output")]
            {
                println!("No budgets.");
            }
            return;
        }
        let rows: Vec<Vec<String>> = statuses.iter().map(status_cells).collect();
        crate::output::print_table(
            &[
                "BUDGET",
                "PERIOD",
                "ALLOCATED",
                "ACTUALS",
                "USED",
                "AVAILABLE",
                "UNVALUED",
            ],
            &rows,
        );
    })
}

/// Formats `actuals` as a whole percentage of `allocated`.
///
/// Rounds half to even, as the web interface's percentages do. Income has
/// negative actuals and a negative target, so its share is positive.
///
/// # Arguments
///
/// * `actuals` - Total of the matched postings.
/// * `allocated` - Target for the same window, in the same commodity.
///
/// # Returns
///
/// The percentage, or `None` when `allocated` is zero or the percentage
/// exceeds [`Decimal`]'s range.
fn used_percent(actuals: Decimal, allocated: Decimal) -> Option<String> {
    let percent = actuals
        .checked_div(allocated)?
        .checked_mul(Decimal::ONE_HUNDRED)?
        .round()
        // Clears the sign of a small negative share that rounds to zero.
        .normalize();
    Some(format!("{percent}%"))
}

/// Formats one budget's status as its table cells.
fn status_cells(s: &bc_api::BudgetStatusRow) -> Vec<String> {
    let last_day = s
        .window_end
        .checked_sub(jiff::Span::new().days(1_i32))
        .unwrap_or(s.window_end);
    let figure = |v: Decimal| match &s.commodity {
        Some(code) => format!("{v} {code}"),
        None => v.to_string(),
    };
    let governing = s.budget.governing.as_ref();
    let is_tracking_only = governing.is_none_or(|r| r.target.is_none());
    // A mixed period has no figure in one commodity; its zeros are
    // placeholders.
    let [allocated, actuals, used, available] = if s.mixed {
        ["mixed"; 4].map(str::to_owned)
    } else {
        [
            if s.allocated.is_zero() && s.rollover.is_zero() {
                EMPTY.to_owned()
            } else {
                figure(s.allocated)
            },
            figure(s.actuals),
            used_percent(s.actuals, s.allocated).unwrap_or_else(|| EMPTY.to_owned()),
            if is_tracking_only && s.rollover.is_zero() {
                EMPTY.to_owned()
            } else {
                figure(s.available)
            },
        ]
    };
    let unvalued = if s.unvalued.is_empty() {
        EMPTY.to_owned()
    } else {
        s.unvalued
            .iter()
            .map(|a| format!("{} {}", a.value, a.currency_code))
            .collect::<Vec<_>>()
            .join(", ")
    };
    vec![
        governing
            .and_then(|r| r.name.clone())
            .unwrap_or_else(|| s.budget.account.id.clone()),
        format!("{} \u{2013} {last_day}", s.window_start),
        allocated,
        actuals,
        used,
        available,
        unvalued,
    ]
}

/// Update a budget's name, target, or rollover policy.
#[expect(
    clippy::too_many_arguments,
    reason = "each argument maps to a CLI flag"
)]
async fn update_budget(
    ctx: &AppContext,
    id: String,
    name: Option<String>,
    clear_name: bool,
    target: Option<String>,
    commodity: Option<String>,
    clear_target: bool,
    rollover: Option<RolloverArg>,
    intent_arg: Option<IntentArg>,
) -> CliResult<()> {
    let new_name = if clear_name {
        Some(None)
    } else {
        name.map(Some)
    };
    let new_target = if clear_target {
        Some(None)
    } else {
        target_text(target, commodity)?.map(Some)
    };
    let args = commands::AmendBudgetArgs {
        budget_id: id.clone(),
        as_of: today(),
        patch: BudgetPatch::builder()
            .maybe_name(new_name)
            .maybe_target(new_target)
            .maybe_rollover(rollover.map(RolloverPolicy::from))
            .maybe_intent(intent_arg.map(BudgetIntent::from))
            .build(),
    };
    let reply = ctx.backend.call::<commands::AmendBudget>(args).await?;
    emit(ctx, &reply, |budget| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Updated budget {id}");
        }
        if let Some(revision) = &budget.governing {
            print_revision(revision);
        }
    })
}

/// Prints the fields of `revision`, indented under a heading line.
fn print_revision(revision: &BudgetRevisionView) {
    #[expect(clippy::print_stdout, reason = "CLI output")]
    {
        if let Some(name) = &revision.name {
            println!("  name:     {name}");
        }
        if let Some(target) = &revision.target {
            println!("  target:   {} {}", target.value, target.currency_code);
        } else {
            println!("  target:   (tracking-only)");
        }
        println!("  intent:   {}", revision.intent);
        println!("  period:   {}", period_display(&revision.period));
        println!("  rollover: {}", rollover_flag(revision.rollover));
    }
}

/// Format a [`Period`] as a human-readable string for table output.
fn period_display(period: &Period) -> String {
    match period {
        Period::Daily => "Daily".to_owned(),
        Period::Weekly => "Weekly".to_owned(),
        Period::Fortnightly { anchor } => format!("Fortnightly ({anchor})"),
        Period::Monthly => "Monthly".to_owned(),
        Period::Quarterly => "Quarterly".to_owned(),
        Period::FinancialYear {
            start_month,
            start_day,
        } => {
            format!("FY ({start_month:02}/{start_day:02})")
        }
        Period::FinancialQuarter {
            start_month,
            start_day,
        } => {
            format!("FQ ({start_month:02}/{start_day:02})")
        }
        Period::CalendarYear => "Calendar Year".to_owned(),
        Period::Custom {
            days,
            weeks,
            months,
        } => {
            let mut parts = vec![];
            if let Some(d) = days {
                parts.push(format!("{d}d"));
            }
            if let Some(w) = weeks {
                parts.push(format!("{w}w"));
            }
            if let Some(m) = months {
                parts.push(format!("{m}mo"));
            }
            format!("Custom ({})", parts.join("+"))
        }
        _ => {
            tracing::warn!("unrecognised Period variant in period_display");
            "Unknown".to_owned()
        }
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_api::Period;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;

    use super::period_display;
    use super::used_percent;

    #[rstest]
    #[case::overspent(dec!(450), dec!(300), Some("150%"))]
    #[case::midpoint_rounds_to_even(dec!(1), dec!(200), Some("0%"))]
    #[case::refund(dec!(-30), dec!(300), Some("-10%"))]
    #[case::small_refund_has_no_sign(dec!(-1), dec!(300), Some("0%"))]
    #[case::income(dec!(-1000), dec!(-4000), Some("25%"))]
    #[case::no_allocation(dec!(5), dec!(0), None)]
    #[case::quotient_overflows(Decimal::MAX, dec!(0.01), None)]
    #[case::percentage_overflows(Decimal::MAX, dec!(1), None)]
    fn used_percent_is_the_share_of_the_allocation(
        #[case] actuals: Decimal,
        #[case] allocated: Decimal,
        #[case] expected: Option<&str>,
    ) {
        assert_eq!(used_percent(actuals, allocated).as_deref(), expected);
    }

    #[rstest]
    #[case::daily(Period::Daily, "Daily")]
    #[case::weekly(Period::Weekly, "Weekly")]
    #[case::one_day_custom(
        Period::Custom { days: Some(1), weeks: None, months: None },
        "Custom (1d)"
    )]
    fn period_display_names_each_variant(#[case] period: Period, #[case] expected: &str) {
        assert_eq!(period_display(&period), expected);
    }
}
