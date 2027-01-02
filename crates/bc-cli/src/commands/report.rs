//! Report generation sub-commands: the built-in reports, and those that report
//! plugins build.

mod definition;
mod render;

use core::fmt::Write as _;

use bc_api::HoldingValuation;
use bc_api::commands;
use clap::Subcommand;

use crate::commands::transaction::sort_newest_first;
use crate::context::AppContext;
use crate::error::CliError;
use crate::error::CliResult;
use crate::output::emit;
use crate::output::printable_line;
use crate::output::warn_all;
use crate::period::PeriodArg;

/// Arguments for the `report` subcommand.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct Args {
    /// The report to generate.
    #[command(subcommand)]
    pub command: Command,
}

/// Available reports.
#[derive(Debug, Subcommand)]
#[non_exhaustive]
pub enum Command {
    /// Net worth across all asset and liability accounts, archived included.
    NetWorth {
        /// Commodity to report in; defaults to the `display-commodity`
        /// setting. A holding in another commodity is converted when a rate
        /// exists and listed as unvalued when none does.
        #[arg(long)]
        commodity: Option<String>,
    },
    /// Transaction summary for a configurable time period.
    Summary {
        /// Period granularity. The period instance containing `--date` is used.
        #[arg(long, value_enum, default_value = "monthly")]
        period: PeriodArg,
        /// A date within the desired period (YYYY-MM-DD). Defaults to today.
        #[arg(long, value_name = "YYYY-MM-DD", conflicts_with = "fy")]
        date: Option<String>,
        /// Financial year to report, named by the year it ends in.
        #[arg(long, value_name = "YEAR", conflicts_with_all = ["period", "date"])]
        fy: Option<i16>,
    },
    /// Postings totalled by account over a period, rolled up the account tree.
    Categories {
        /// Period granularity. The period instance containing `--date` is used.
        #[arg(long, value_enum, default_value = "monthly")]
        period: PeriodArg,
        /// A date within the desired period (YYYY-MM-DD). Defaults to today.
        #[arg(long, value_name = "YYYY-MM-DD", conflicts_with = "fy")]
        date: Option<String>,
        /// Financial year to report, named by the year it ends in.
        #[arg(long, value_name = "YEAR", conflicts_with_all = ["period", "date"])]
        fy: Option<i16>,
        /// Account path or ID to scope to, including its subtree. Repeatable.
        #[arg(long, value_name = "PATH")]
        account: Vec<String>,
        /// Tag path to filter by. Repeatable; multiple tags union.
        #[arg(long, value_name = "PATH")]
        tag: Vec<String>,
        /// Commodity to report in; defaults to the `display-commodity`
        /// setting. Other commodities are excluded, not converted.
        #[arg(long)]
        commodity: Option<String>,
    },
    /// Manage the saved definitions of plugin reports.
    Definition(definition::Args),
    /// Show what a plugin report is and the parameters it takes.
    Describe {
        /// Name of the report definition.
        #[arg(value_name = "NAME")]
        name: String,
    },
    /// Run a plugin report and print it.
    Run {
        /// Name of the report definition.
        #[arg(value_name = "NAME")]
        name: String,
        /// Value for a parameter that `report describe` lists. Repeatable. A
        /// range is FROM..UNTIL, and a parameter left out takes its default.
        #[arg(long = "param", value_name = "KEY=VALUE")]
        params: Vec<String>,
    },
}

/// Executes the `report` subcommand.
///
/// # Errors
///
/// Propagates any [`crate::error::CliError`] from the backend or output layer.
#[inline]
pub async fn execute(args: Args, ctx: &AppContext) -> CliResult<()> {
    match args.command {
        Command::NetWorth { commodity } => net_worth(ctx, commodity).await,
        Command::Summary { period, date, fy } => summary(ctx, period, date, fy).await,
        Command::Categories {
            period,
            date,
            fy,
            account,
            tag,
            commodity,
        } => categories(ctx, period, date, fy, account, tag, commodity).await,
        Command::Definition(definition) => definition::execute(definition, ctx).await,
        Command::Describe { name } => describe(ctx, name).await,
        Command::Run { name, params } => run(ctx, name, &params).await,
    }
}

/// Resolves the report window from a period/date/fy triple.
///
/// `--fy` takes a whole financial year; otherwise the period instance
/// containing `date` (or today, if `date` is unset) is used. The financial
/// year start and the fortnightly anchor are the ledger's settings.
///
/// # Arguments
///
/// * `ctx` - Shared application context.
/// * `period` - The period granularity to use.
/// * `date` - A date within the desired period. Defaults to today.
/// * `fy` - Financial year to report, named by the year it ends in.
///
/// # Returns
///
/// The inclusive start and exclusive end of the window.
///
/// # Errors
///
/// Propagates [`crate::error::CliError`] from the settings, period resolution
/// or date parsing. Returns [`crate::error::CliError::Arg`] if `period` is
/// [`PeriodArg::Custom`] — `report` commands expose no `--duration-*` flags,
/// so a custom period can never be satisfied.
async fn resolve_window(
    ctx: &AppContext,
    period: PeriodArg,
    date: Option<&str>,
    fy: Option<i16>,
) -> CliResult<(jiff::civil::Date, jiff::civil::Date)> {
    if matches!(period, PeriodArg::Custom) {
        return Err(crate::error::CliError::Arg(
            "--period custom is not supported by report commands; they expose no \
             --duration-* flags to configure it"
                .to_owned(),
        ));
    }

    let inputs = crate::period::ledger_inputs(&ctx.backend).await?;
    if let Some(year) = fy {
        return crate::period::fy_window(year, &inputs);
    }

    let anchor = crate::commands::parse_date_or_today(date)?;
    Ok(crate::period::resolve(period, &inputs)?.range_containing(anchor))
}

/// Net-worth report: every holding of every asset and liability account,
/// archived included, valued in `commodity` where a rate allows.
///
/// # Errors
///
/// Propagates [`crate::error::CliError`] from the backend or output layer.
async fn net_worth(ctx: &AppContext, commodity: Option<String>) -> CliResult<()> {
    let args = commands::NetWorthArgs { commodity };
    let reply = ctx.backend.call::<commands::NetWorth>(args).await?;
    emit(ctx, &reply, |report| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            print!("{}", render_net_worth(report));
        }
    })
}

/// Period summary report: lists the transactions within the period instance
/// containing `date`, newest first.
///
/// # Arguments
///
/// * `ctx` - Shared application context.
/// * `period` - The period granularity to use.
/// * `date` - A date within the desired period. Defaults to today.
/// * `fy` - Financial year to report, named by the year it ends in.
///
/// # Errors
///
/// Propagates [`crate::error::CliError`] from the backend or date parsing.
async fn summary(
    ctx: &AppContext,
    period: PeriodArg,
    date: Option<String>,
    fy: Option<i16>,
) -> CliResult<()> {
    let (start, end) = resolve_window(ctx, period, date.as_deref(), fy).await?;
    let args = commands::SearchTransactionsArgs {
        filter: bc_api::Filter::new("", Some(start), Some(end)),
    };
    let mut reply = ctx
        .backend
        .call::<commands::SearchTransactions>(args)
        .await?;
    sort_newest_first(&mut reply.value);

    emit(ctx, &reply, |found| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Report: {start} – {end} ({} transactions)", found.len());
        }
        if found.is_empty() {
            return;
        }
        let rows: Vec<Vec<String>> = found
            .iter()
            .map(|matched| {
                let tx = &matched.transaction;
                vec![tx.id.clone(), tx.date.to_string(), tx.description.clone()]
            })
            .collect();
        crate::output::print_table(&["ID", "DATE", "DESCRIPTION"], &rows);
    })
}

/// Category report: postings totalled by account over a period, rolled up
/// the account tree.
///
/// # Arguments
///
/// * `ctx` - Shared application context.
/// * `period` - The period granularity to use.
/// * `date` - A date within the desired period. Defaults to today.
/// * `fy` - Financial year to report, named by the year it ends in.
/// * `accounts` - Accounts to scope to, including their subtrees.
/// * `tags` - Tag paths to filter by.
/// * `commodity` - Commodity to report in, or `None` for the ledger's own.
///
/// # Errors
///
/// Propagates [`crate::error::CliError`] from the backend, date parsing or the
/// output layer.
async fn categories(
    ctx: &AppContext,
    period: PeriodArg,
    date: Option<String>,
    fy: Option<i16>,
    accounts: Vec<String>,
    tags: Vec<String>,
    commodity: Option<String>,
) -> CliResult<()> {
    let (start, end) = resolve_window(ctx, period, date.as_deref(), fy).await?;
    let args = commands::CategoryReportArgs {
        start,
        end,
        accounts,
        tags,
        commodity,
    };
    let reply = ctx.backend.call::<commands::CategoryReport>(args).await?;
    // The table rounds to the commodity's precision. JSON does not round.
    let decimals = if ctx.json {
        0
    } else {
        let code = &reply.value.total.currency_code;
        ctx.backend
            .call::<commands::ListCurrencies>(commands::NoArgs {})
            .await?
            .value
            .iter()
            .find(|c| c.code == *code)
            .map_or(2, |c| c.decimals)
    };
    emit(ctx, &reply, |report| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            print!("{}", render_categories(report, decimals));
        }
    })
}

// MARK: Plugin reports

/// Prints what a plugin report is and the parameters it takes.
///
/// # Errors
///
/// Returns [`CliError::Service`] if no definition has the name, its plugin is
/// not loaded or the plugin fails.
async fn describe(ctx: &AppContext, name: String) -> CliResult<()> {
    let args = commands::ReportNameArgs { name };
    let reply = ctx.backend.call::<commands::DescribeReport>(args).await?;
    emit(ctx, &reply, |info| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            print!("{}", render::render_info(info));
        }
    })
}

/// Runs a plugin report and prints its document.
///
/// # Arguments
///
/// * `ctx` - Shared application context.
/// * `name` - Name of the report definition.
/// * `params` - The `--param` arguments, each `KEY=VALUE`.
///
/// # Errors
///
/// Returns [`CliError::Arg`] if a parameter is not one the report declares or
/// its value does not parse, or [`CliError::Service`] if no definition has the
/// name, its plugin is not loaded or the plugin fails.
async fn run(ctx: &AppContext, name: String, params: &[String]) -> CliResult<()> {
    let about = commands::ReportNameArgs { name: name.clone() };
    let info = ctx
        .backend
        .call::<commands::DescribeReport>(about)
        .await?
        .value;
    let given = params
        .iter()
        .map(|param| read_param(&info, param))
        .collect::<CliResult<_>>()?;
    let args = commands::RunReportArgs {
        name,
        params: given,
    };
    let reply = ctx.backend.call::<commands::RunReport>(args).await?;
    // JSON does not round.
    let currencies = if ctx.json {
        Vec::new()
    } else {
        ctx.backend
            .call::<commands::ListCurrencies>(commands::NoArgs {})
            .await?
            .value
    };
    let decimals = |code: &str| {
        currencies
            .iter()
            .find(|currency| currency.code == code)
            .map_or(2, |currency| currency.decimals)
    };

    let warnings: Vec<String> = reply
        .value
        .warnings
        .iter()
        .map(|warning| printable_line(warning))
        .collect();
    warn_all(&warnings);
    emit(ctx, &reply, |document| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            print!("{}", render::render(document, &decimals));
        }
    })
}

/// Reads one `--param` argument by the kind of the parameter it names.
///
/// # Errors
///
/// Returns [`CliError::Arg`] if `param` has no `=`, its key is not declared in
/// `info` or its value does not parse.
fn read_param(info: &bc_api::ReportInfo, param: &str) -> CliResult<commands::ReportParam> {
    let (key, raw) = param
        .split_once('=')
        .ok_or_else(|| CliError::Arg(format!("--param takes KEY=VALUE, not '{param}'")))?;
    let Some(spec) = info.params.iter().find(|spec| spec.key == key) else {
        let keys: Vec<&str> = info.params.iter().map(|spec| spec.key.as_str()).collect();
        let takes = if keys.is_empty() {
            "none".to_owned()
        } else {
            keys.join(", ")
        };
        return Err(CliError::Arg(format!(
            "the report has no parameter '{key}' (parameters: {takes})"
        )));
    };
    let value = render::parse_param(spec, raw)
        .map_err(|problem| CliError::Arg(format!("--param {key}: {problem}, not '{raw}'")))?;
    Ok(commands::ReportParam {
        key: key.to_owned(),
        value,
    })
}

// MARK: Rendering

/// Formats a net-worth report as a table, the total, and any notes.
///
/// # Arguments
///
/// * `report` - The report to render.
///
/// # Returns
///
/// The text, ending in a newline.
#[expect(
    clippy::let_underscore_must_use,
    reason = "writing into a String via core::fmt::Write is infallible"
)]
fn render_net_worth(report: &bc_api::NetWorth) -> String {
    let commodity = &report.total.currency_code;
    let mut out = String::new();

    if report.holdings.is_empty() {
        out.push_str("No asset or liability accounts.\n");
        return out;
    }

    let in_total = format!("IN {commodity}");
    let rows: Vec<Vec<String>> = report
        .holdings
        .iter()
        .map(|holding| {
            #[expect(
                clippy::wildcard_enum_match_arm,
                reason = "HoldingValuation is non_exhaustive; a future variant is shown as unvalued"
            )]
            let counted = match &holding.valuation {
                HoldingValuation::Native => holding.balance.value.to_string(),
                HoldingValuation::Converted { amount } => amount.value.to_string(),
                _ => "-".to_owned(),
            };
            let name = leaf_name(&holding.account.name);
            vec![
                if holding.archived {
                    format!("{name} (archived)")
                } else {
                    name.to_owned()
                },
                holding.balance.value.to_string(),
                holding.balance.currency_code.clone(),
                counted,
            ]
        })
        .collect();
    out.push_str(&crate::output::format_table(
        &["ACCOUNT", "BALANCE", "CCY", &in_total],
        &rows,
    ));
    let _ = writeln!(out, "\n\nNet Worth: {} {commodity}", report.total.value);

    if !report.converted.is_empty() {
        let _ = writeln!(
            out,
            "\nnote: the total includes holdings converted at a rate: {}",
            crate::output::format_amounts(&report.converted)
        );
    }
    if !report.unvalued.is_empty() {
        let _ = writeln!(
            out,
            "{}note: not valued in {commodity} and left out of the total: {}",
            if report.converted.is_empty() {
                "\n"
            } else {
                ""
            },
            crate::output::format_amounts(&report.unvalued)
        );
    }
    out
}

/// Formats a category report as an indented table with any notes appended.
///
/// # Arguments
///
/// * `report` - The report to render.
/// * `decimals` - Display precision of the report commodity.
///
/// # Returns
///
/// The text, ending in a newline.
#[expect(
    clippy::let_underscore_must_use,
    reason = "writing into a String via core::fmt::Write is infallible"
)]
fn render_categories(report: &bc_api::CategoryReport, decimals: u8) -> String {
    let commodity = &report.total.currency_code;
    let mut out = String::new();
    let _ = writeln!(
        out,
        "Report: {} – {} ({commodity})",
        report.start, report.end
    );
    out.push('\n');

    if report.rows.is_empty() {
        out.push_str("No activity in this period.\n");
    } else {
        let labels: Vec<String> = report
            .rows
            .iter()
            .map(|row| {
                let indent = "  ".repeat(usize::try_from(row.depth).unwrap_or_default());
                format!("{indent}{}", leaf_name(&row.account.name))
            })
            .collect();
        let width = labels
            .iter()
            .map(String::len)
            .max()
            .unwrap_or(0)
            .max("ACCOUNT".len());

        let _ = writeln!(out, "{:<width$}  {:>14}", "ACCOUNT", "AMOUNT");
        for (label, row) in labels.iter().zip(&report.rows) {
            let _ = writeln!(
                out,
                "{label:<width$}  {:>14}",
                crate::output::format_at(row.rolled_up.value, decimals)
            );
        }
    }

    if report.excluded_postings > 0 {
        let _ = writeln!(
            out,
            "\nnote: {} posting(s) could not be counted in {commodity} and were excluded, not converted",
            report.excluded_postings
        );
    }
    if report.ambiguous_transactions > 0 {
        let _ = writeln!(
            out,
            "note: {} transaction(s) carry more than one elided leg and were partly uncounted",
            report.ambiguous_transactions
        );
    }
    out
}

/// Returns the last segment of an API display path such as `Assets :: Bank`.
fn leaf_name(path: &str) -> &str {
    path.rsplit(" :: ").next().unwrap_or(path)
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_api::AccountRef;
    use bc_api::Amount;
    use bc_api::CategoryReport;
    use bc_api::CategoryRow;
    use bc_api::HoldingValuation;
    use bc_api::NetWorth;
    use bc_api::NetWorthHolding;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;

    use super::render_categories;
    use super::render_net_worth;
    use super::resolve_window;
    use crate::context::AppContext;
    use crate::period::PeriodArg;

    #[tokio::test]
    async fn a_financial_year_starts_when_the_ledger_says() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut settings = bc_config::Settings::default();
        settings.set_db_path(dir.path().join("ledger.db"));
        settings.set_backup_dir(dir.path().join("backups"));
        let ctx = AppContext::open(&settings, false).await.expect("open");

        let window = resolve_window(&ctx, PeriodArg::Monthly, None, Some(2026)).await;

        assert_eq!(
            window.expect("a window"),
            (date(2025, 7, 1), date(2026, 7, 1))
        );
    }

    /// Builds a row with equal own and rolled-up totals.
    fn leaf(path: &str, depth: u32, value: Decimal) -> CategoryRow {
        row(path, depth, value, value)
    }

    /// Builds a parent row with no own activity.
    fn parent(path: &str, depth: u32, rolled: Decimal) -> CategoryRow {
        row(path, depth, Decimal::ZERO, rolled)
    }

    /// Builds a row in AUD.
    fn row(path: &str, depth: u32, own: Decimal, rolled: Decimal) -> CategoryRow {
        CategoryRow::builder()
            .account(AccountRef::new("account_1", path))
            .depth(depth)
            .own(Amount::new(own, "AUD"))
            .rolled_up(Amount::new(rolled, "AUD"))
            .build()
    }

    /// Builds a report over financial year 2026.
    fn categories(rows: Vec<CategoryRow>, excluded: u32, ambiguous: u32) -> CategoryReport {
        CategoryReport::builder()
            .start(date(2025, 7, 1))
            .end(date(2026, 7, 1))
            .rows(rows)
            .total(Amount::new(Decimal::ZERO, "AUD"))
            .excluded_postings(excluded)
            .ambiguous_transactions(ambiguous)
            .build()
    }

    #[test]
    fn renders_an_indented_tree() {
        let rows = vec![
            parent("Income", 0, dec!(-48000)),
            parent("Income :: Interest", 1, dec!(-3000)),
            leaf("Income :: Interest :: Bank-A", 2, dec!(-12345.6700)),
            leaf("Income :: Interest :: Bank-B", 2, dec!(-0.05)),
            leaf("Income :: Rent", 1, dec!(-45000)),
        ];
        insta::assert_snapshot!(render_categories(&categories(rows, 0, 0), 2));
    }

    #[test]
    fn renders_the_excluded_commodity_warning() {
        let rows = vec![leaf("Assets :: Crypto", 0, dec!(0.5))];
        insta::assert_snapshot!(render_categories(&categories(rows, 12, 3), 2));
    }

    #[test]
    fn renders_an_empty_report() {
        insta::assert_snapshot!(render_categories(&categories(vec![], 0, 0), 2));
    }

    /// Builds a holding of `balance` on the account at `path`.
    fn holding(path: &str, balance: Amount, valuation: HoldingValuation) -> NetWorthHolding {
        NetWorthHolding::builder()
            .account(AccountRef::new("account_1", path))
            .archived(false)
            .balance(balance)
            .valuation(valuation)
            .build()
    }

    /// A native AUD account, a BTC holding no rate could value, and a
    /// USD-valued house that a rate converted.
    #[test]
    fn renders_net_worth_with_converted_and_unvalued_holdings() {
        let house = Amount::new(dec!(300000), "USD");
        let coin = Amount::new(dec!(0.5), "BTC");
        let report = NetWorth::builder()
            .total(Amount::new(dec!(450100.00), "AUD"))
            .holdings(vec![
                holding(
                    "Assets :: House",
                    house.clone(),
                    HoldingValuation::Converted {
                        amount: Amount::new(dec!(450000), "AUD"),
                    },
                ),
                holding(
                    "Assets :: Savings",
                    Amount::new(dec!(100.00), "AUD"),
                    HoldingValuation::Native,
                ),
                holding("Assets :: Wallet", coin.clone(), HoldingValuation::Unvalued),
            ])
            .converted(vec![house])
            .unvalued(vec![coin])
            .build();
        insta::assert_snapshot!(render_net_worth(&report));
    }

    #[test]
    fn renders_net_worth_without_notes_when_everything_is_native() {
        let savings = Amount::new(dec!(100.00), "AUD");
        let report = NetWorth::builder()
            .total(savings.clone())
            .holdings(vec![holding(
                "Assets :: Savings",
                savings,
                HoldingValuation::Native,
            )])
            .converted(vec![])
            .unvalued(vec![])
            .build();
        insta::assert_snapshot!(render_net_worth(&report));
    }
}
