//! Account management sub-commands: list, create, tag, archive, balance.

use core::str::FromStr as _;

use bc_api::AccountDetail;
use bc_api::AccountPatchDto;
use bc_api::AccountType;
use bc_api::AcquisitionDto;
use bc_api::Amount;
use bc_api::BcError;
use bc_api::DepreciationPolicyDto;
use bc_api::Reply;
use bc_api::commands;
use clap::Subcommand;
use jiff::civil::Date;
use rust_decimal::Decimal;

use crate::commands::colon_path;
use crate::context::AppContext;
use crate::error::CliError;
use crate::error::CliResult;
use crate::output::emit;

/// Arguments for the `account` subcommand.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct Args {
    /// The account operation to perform.
    #[command(subcommand)]
    pub command: Command,
}

/// Available account operations.
#[derive(Debug, Subcommand)]
#[non_exhaustive]
pub enum Command {
    /// List all active accounts.
    List,
    /// Create an account from a colon-path, minting any missing ancestors.
    ///
    /// Missing ancestors are created with only a name and type. The account
    /// type is derived from the root segment (Assets, Liabilities, Equity,
    /// Income, Expenses) unless `--type` is given.
    Create {
        /// The colon-joined account path to create (e.g. `Assets:BankA:Checking`).
        path: String,
        /// Account type. Derived from the root segment when omitted.
        #[arg(long, value_enum)]
        r#type: Option<TypeArg>,
        /// Optional free-text description.
        #[arg(long)]
        description: Option<String>,
        /// Date the asset was acquired (YYYY-MM-DD).
        #[arg(long, value_name = "YYYY-MM-DD")]
        acquisition_date: Option<String>,
        /// Cost of acquiring the asset, and the currency it was paid in
        /// (e.g. `12000 AUD`).
        #[arg(long, num_args = 2, value_names = ["AMOUNT", "CURRENCY"])]
        acquisition_cost: Option<Vec<String>>,
        /// Depreciation method for the asset.
        #[arg(long, value_enum)]
        depreciation_policy: Option<DepreciationPolicyArg>,
        /// Annual depreciation rate as a fraction (e.g. 0.10 = 10%).
        ///
        /// Required when `--depreciation-policy` is `straight-line` or
        /// `declining-balance`.
        #[arg(long)]
        annual_rate: Option<String>,
        /// Business date the account opened (YYYY-MM-DD). Applies to the
        /// named account only; any ancestors minted by this call are left
        /// undated.
        #[arg(long = "opened-on", value_name = "YYYY-MM-DD")]
        opened_on: Option<Date>,
        /// Tag to attach to the account (colon-path of an existing tag).
        /// Repeatable. An existing account is reused when its stored tags
        /// match the given set, and rejected as a conflict when they differ.
        #[arg(long = "tag", value_name = "PATH")]
        tags: Vec<String>,
    },
    /// Add an existing tag to an existing account.
    ///
    /// The account keeps its other tags; adding a tag it already carries is a
    /// no-op.
    Tag {
        /// Colon-joined path (e.g. `Assets:BankA:Checking`) or ID of the
        /// account.
        path: String,
        /// Colon-path of an existing tag.
        tag: String,
    },
    /// Archive an account (hides it from active lists; data is preserved).
    ///
    /// Rejects by default when the account has an active descendant, naming
    /// it. Pass `--cascade` once you have seen that rejection and want to
    /// archive the whole subtree.
    Archive {
        /// Account ID to archive.
        id: String,
        /// Also archive every descendant that is still active.
        #[arg(long)]
        cascade: bool,
    },
    /// Close an account on a business date (does not hide it from lists).
    ///
    /// Rejects by default when the account has an open descendant, naming it.
    /// Pass `--cascade` once you have seen that rejection and want to close
    /// the whole subtree.
    Close {
        /// Account ID to close.
        id: String,
        /// Business date the account closed (YYYY-MM-DD).
        #[arg(long = "on", value_name = "YYYY-MM-DD")]
        on: Date,
        /// Also close every descendant that is still open.
        #[arg(long)]
        cascade: bool,
    },
    /// Reopen a closed account.
    Reopen {
        /// Account ID to reopen.
        id: String,
    },
    /// Set or clear an account's declared opening date.
    SetOpenedOn {
        /// ID or colon-joined path of the account to update.
        id: String,
        /// Business date the account opened (YYYY-MM-DD). Omit to clear it.
        #[arg(long = "on", value_name = "YYYY-MM-DD")]
        on: Option<Date>,
    },
    /// List account balances (default commodity) in a table.
    Balance {
        /// Optional account ID to filter to a single account.
        account_id: Option<String>,
        /// Filter balances to a single commodity code.
        #[arg(long, value_name = "CODE")]
        commodity: Option<String>,
    },
}

/// CLI representation of [`AccountType`].
#[non_exhaustive]
#[derive(Debug, Clone, clap::ValueEnum)]
pub enum TypeArg {
    /// Asset account.
    Asset,
    /// Liability account.
    Liability,
    /// Equity account.
    Equity,
    /// Income account.
    Income,
    /// Expense account.
    Expense,
}

impl From<TypeArg> for AccountType {
    #[inline]
    fn from(arg: TypeArg) -> Self {
        match arg {
            TypeArg::Asset => Self::Asset,
            TypeArg::Liability => Self::Liability,
            TypeArg::Equity => Self::Equity,
            TypeArg::Income => Self::Income,
            TypeArg::Expense => Self::Expense,
        }
    }
}

/// CLI representation of [`DepreciationPolicyDto`] (without the `annual_rate` field).
///
/// The annual rate is supplied via a separate `--annual-rate` flag.
#[non_exhaustive]
#[derive(Debug, Clone, clap::ValueEnum)]
pub enum DepreciationPolicyArg {
    /// Straight-line depreciation.
    #[value(name = "straight-line")]
    StraightLine,
    /// Declining-balance depreciation.
    #[value(name = "declining-balance")]
    DecliningBalance,
}

/// Executes the `account` subcommand.
///
/// # Errors
///
/// Propagates any [`crate::error::CliError`] from the core engine or output layer.
#[inline]
pub async fn execute(args: Args, ctx: &AppContext) -> CliResult<()> {
    match args.command {
        Command::List => list(ctx).await,
        Command::Create {
            path,
            r#type,
            description,
            acquisition_date,
            acquisition_cost,
            depreciation_policy,
            annual_rate,
            opened_on,
            tags,
        } => {
            create(
                ctx,
                path,
                r#type,
                description,
                acquisition_date,
                acquisition_cost,
                depreciation_policy,
                annual_rate,
                opened_on,
                tags,
            )
            .await
        }
        Command::Tag { path, tag } => tag_account(ctx, path, tag).await,
        Command::Archive { id, cascade } => archive(ctx, id, cascade).await,
        Command::Close { id, on, cascade } => close(ctx, id, on, cascade).await,
        Command::Reopen { id } => reopen(ctx, id).await,
        Command::SetOpenedOn { id, on } => set_opened_on(ctx, id, on).await,
        Command::Balance {
            account_id,
            commodity,
        } => balance(ctx, account_id, commodity).await,
    }
}

/// Lists all active accounts.
///
/// # Errors
///
/// Propagates [`CliError`] from the backend or JSON serialisation.
async fn list(ctx: &AppContext) -> CliResult<()> {
    let mut reply = ctx
        .backend
        .call::<commands::ListAccountDetails>(commands::NoArgs {})
        .await?;
    reply.value.retain(|account| !account.archived);
    // IDs sort by creation, so accounts sharing a name list oldest first.
    reply
        .value
        .sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));

    emit(ctx, &reply, |accounts| {
        if accounts.is_empty() {
            #[expect(clippy::print_stdout, reason = "CLI output")]
            {
                println!("No active accounts.");
            }
            return;
        }
        let date_cell = |date: Option<Date>| date.map_or_else(String::new, |d| d.to_string());
        let rows: Vec<Vec<String>> = accounts
            .iter()
            .map(|account| {
                vec![
                    account.id.clone(),
                    account.name.clone(),
                    type_label(account.account_type).to_owned(),
                    date_cell(account.opened_on),
                    date_cell(account.closed_on),
                ]
            })
            .collect();
        crate::output::print_table(&["ID", "NAME", "TYPE", "OPENED", "CLOSED"], &rows);
    })
}

/// Reads the two values of `--acquisition-cost`.
///
/// # Errors
///
/// Returns [`CliError::Arg`] if the first is not a decimal, or if there are not
/// two.
fn cost_of(values: &[String]) -> CliResult<Amount> {
    let [value, currency] = values else {
        return Err(CliError::Arg(
            "--acquisition-cost takes an amount and a currency".to_owned(),
        ));
    };
    let cost = Decimal::from_str(value)
        .map_err(|e| CliError::Arg(format!("invalid acquisition_cost: {e}")))?;
    Ok(Amount::new(cost, currency))
}

/// Creates an account from a colon-path, minting any missing ancestors.
///
/// # Errors
///
/// Returns [`CliError::Arg`] if the acquisition date, cost or rate cannot be
/// parsed. Propagates [`CliError`] from the backend or JSON serialisation.
#[expect(
    clippy::too_many_arguments,
    reason = "all parameters come from CLI flags"
)]
async fn create(
    ctx: &AppContext,
    path: String,
    account_type: Option<TypeArg>,
    description: Option<String>,
    acquisition_date: Option<String>,
    acquisition_cost: Option<Vec<String>>,
    depreciation_policy: Option<DepreciationPolicyArg>,
    annual_rate: Option<String>,
    opened_on: Option<Date>,
    tags: Vec<String>,
) -> CliResult<()> {
    let acq_date = acquisition_date
        .as_deref()
        .map(Date::from_str)
        .transpose()
        .map_err(|e| CliError::Arg(format!("invalid acquisition_date: {e}")))?;
    let acq_cost = acquisition_cost.as_deref().map(cost_of).transpose()?;
    let policy = depreciation_policy
        .map(|arg| depreciation(&arg, annual_rate.as_deref()))
        .transpose()?;
    let acquisition = AcquisitionDto::builder()
        .maybe_date(acq_date)
        .maybe_cost(acq_cost)
        .maybe_depreciation_policy(policy)
        .build();

    let args = commands::CreateAccountPathArgs {
        path,
        account_type: account_type.map(Into::into),
        description,
        tags,
        opened_on,
        acquisition: (acquisition != AcquisitionDto::default()).then_some(acquisition),
    };
    let reply = ctx
        .backend
        .call::<commands::CreateAccountPath>(args)
        .await
        .map_err(name_the_type_flag)?;

    emit(ctx, &reply, |outcome| {
        let account = &outcome.account;
        let stored_path = colon_path(&account.path);
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            if outcome.created {
                println!("Created account: {stored_path} ({})", account.id);
            } else {
                println!("Account already exists: {stored_path} ({})", account.id);
            }
            if !outcome.also_created.is_empty() {
                let ancestors: Vec<String> = outcome
                    .also_created
                    .iter()
                    .map(|ancestor| colon_path(&ancestor.name))
                    .collect();
                println!("  also created: {}", ancestors.join(", "));
            }
        }
    })
}

/// Pairs `--depreciation-policy` with `--annual-rate`.
///
/// # Errors
///
/// Returns [`CliError::Arg`] if the rate is missing or does not parse.
fn depreciation(
    policy: &DepreciationPolicyArg,
    raw_rate: Option<&str>,
) -> CliResult<DepreciationPolicyDto> {
    let annual_rate = raw_rate
        .ok_or_else(|| {
            CliError::Arg("--annual-rate is required when --depreciation-policy is set".into())
        })?
        .parse::<Decimal>()
        .map_err(|e| CliError::Arg(format!("invalid annual_rate: {e}")))?;
    Ok(match policy {
        DepreciationPolicyArg::StraightLine => DepreciationPolicyDto::StraightLine { annual_rate },
        DepreciationPolicyArg::DecliningBalance => {
            DepreciationPolicyDto::DecliningBalance { annual_rate }
        }
    })
}

/// Names the `--type` flag in the error for a root whose type is unknown.
///
/// The command cannot mention CLI flag spellings, so it tells the caller to
/// "pass an explicit type". Any other error passes through unchanged.
fn name_the_type_flag(error: BcError) -> CliError {
    if let BcError::Validation(detail) = &error
        && let Some(stem) = detail.strip_suffix("pass an explicit type to set it")
    {
        let problem = stem.strip_prefix("invalid input: ").unwrap_or(stem);
        return CliError::Arg(format!("{problem}pass --type to set it explicitly"));
    }
    CliError::Service(error)
}

/// Fetches the account that `name` names, with its event count.
///
/// # Arguments
///
/// * `ctx` - Shared application context.
/// * `name` - The account's ID or colon-path.
///
/// # Errors
///
/// Propagates [`CliError`] from the backend, for a name that no account has.
async fn load(ctx: &AppContext, name: String) -> CliResult<AccountDetail> {
    let args = commands::GetAccountDetailArgs { id: name };
    Ok(ctx
        .backend
        .call::<commands::GetAccountDetail>(args)
        .await?
        .value)
}

/// Applies `patch` to the account as `loaded` describes it.
///
/// # Errors
///
/// Propagates [`CliError`] from the backend, a conflict included if the
/// account changed since it was loaded.
async fn update(
    ctx: &AppContext,
    loaded: &AccountDetail,
    patch: AccountPatchDto,
) -> CliResult<Reply<AccountDetail>> {
    let args = commands::UpdateAccountArgs {
        id: loaded.id.clone(),
        expected_events: loaded.event_count,
        patch,
    };
    Ok(ctx.backend.call::<commands::UpdateAccount>(args).await?)
}

/// Adds an existing tag to an existing account, keeping its other tags.
///
/// # Errors
///
/// Returns [`CliError::Arg`] if the tag path is malformed. Propagates
/// [`CliError`] from the backend, including `NotFound` for an unknown tag or
/// account, and a conflict if the account changed between the read and the write.
async fn tag_account(ctx: &AppContext, account: String, tag: String) -> CliResult<()> {
    let tag_id = find_tag(ctx, &tag).await?;
    let loaded = load(ctx, account.clone()).await?;

    let mut tag_ids: Vec<String> = loaded.tags.iter().map(|t| t.id.clone()).collect();
    if !tag_ids.contains(&tag_id) {
        tag_ids.push(tag_id);
    }
    let patch = AccountPatchDto::builder().tag_ids(tag_ids).build();
    let reply = update(ctx, &loaded, patch).await?;

    emit(ctx, &reply, |updated| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Tagged account: {account} ({}) with {tag}", updated.id);
        }
    })
}

/// Finds the ID of the tag at the colon-path `raw`.
///
/// # Errors
///
/// Returns [`CliError::Arg`] if `raw` is malformed, or `NotFound` if no tag
/// has that path.
async fn find_tag(ctx: &AppContext, raw: &str) -> CliResult<String> {
    raw.parse::<bc_models::TagPath>()
        .map_err(|e| CliError::Arg(format!("invalid tag path '{raw}': {e}")))?;
    let tags = ctx
        .backend
        .call::<commands::ListTags>(commands::NoArgs {})
        .await?
        .value;
    tags.into_iter()
        .find(|tag| bc_models::tag_names_match(&tag.path, raw))
        .map(|tag| tag.id)
        .ok_or_else(|| CliError::Service(BcError::NotFound(format!("tag '{raw}'"))))
}

/// Archives an account by ID.
///
/// # Errors
///
/// Propagates [`CliError`] from the backend, naming the blockers if `cascade`
/// is false and an active descendant exists.
async fn archive(ctx: &AppContext, id: String, cascade: bool) -> CliResult<()> {
    let args = commands::ArchiveAccountArgs {
        id: id.clone(),
        cascade,
    };
    let reply = ctx.backend.call::<commands::ArchiveAccount>(args).await?;
    emit(ctx, &reply, |&()| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Archived account: {id}");
        }
    })
}

/// Closes an account on a business date.
///
/// # Errors
///
/// Propagates [`CliError`] from the backend, naming the blockers if `cascade`
/// is false and an open descendant exists.
async fn close(ctx: &AppContext, id: String, on: Date, cascade: bool) -> CliResult<()> {
    let args = commands::CloseAccountArgs {
        id: id.clone(),
        on,
        cascade,
    };
    let reply = ctx.backend.call::<commands::CloseAccount>(args).await?;
    emit(ctx, &reply, |&()| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Closed account: {id} (on {on})");
        }
    })
}

/// Reopens a closed account.
///
/// # Errors
///
/// Propagates [`CliError`] from the backend or JSON serialisation.
async fn reopen(ctx: &AppContext, id: String) -> CliResult<()> {
    let args = commands::ReopenAccountArgs { id: id.clone() };
    let reply = ctx.backend.call::<commands::ReopenAccount>(args).await?;
    emit(ctx, &reply, |&()| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Reopened account: {id}");
        }
    })
}

/// Sets or clears an account's declared opening date.
///
/// # Errors
///
/// Propagates [`CliError`] from the backend, a conflict included if the
/// account changed between the read and the write.
async fn set_opened_on(ctx: &AppContext, id: String, on: Option<Date>) -> CliResult<()> {
    let loaded = load(ctx, id.clone()).await?;
    let patch = AccountPatchDto::builder().opened_on(on).build();
    let reply = update(ctx, &loaded, patch).await?;
    emit(ctx, &reply, |_| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            match on {
                Some(date) => println!("Set opening date for account {id}: {date}"),
                None => println!("Cleared opening date for account {id}"),
            }
        }
    })
}

/// The name of an [`AccountType`] in a table.
fn type_label(account_type: AccountType) -> &'static str {
    match account_type {
        AccountType::Asset => "Asset",
        AccountType::Liability => "Liability",
        AccountType::Equity => "Equity",
        AccountType::Income => "Income",
        AccountType::Expense => "Expense",
        _ => "Unknown",
    }
}

/// Sort rank for an [`AccountType`]: Asset → Liability → Equity → Income → Expense.
///
/// Unknown future variants sort last.
fn type_rank(account_type: AccountType) -> u8 {
    match account_type {
        AccountType::Asset => 0,
        AccountType::Liability => 1,
        AccountType::Equity => 2,
        AccountType::Income => 3,
        AccountType::Expense => 4,
        _ => u8::MAX,
    }
}

/// Lists active accounts' balances in their default commodities.
///
/// Rows are sorted by account type (Asset → Liability → Equity → Income →
/// Expense), then by name.
///
/// # Arguments
///
/// * `ctx` - Shared application context.
/// * `account_id` - Optional account ID to filter to a single account.
/// * `commodity` - Optional commodity code to filter balances.
///
/// # Errors
///
/// Returns [`CliError::Arg`] if `account_id` is not a valid account ID.
/// Propagates [`CliError`] from the backend or JSON serialisation.
async fn balance(
    ctx: &AppContext,
    account_id: Option<String>,
    commodity: Option<String>,
) -> CliResult<()> {
    let filter_id = account_id
        .as_deref()
        .map(bc_models::AccountId::from_str)
        .transpose()
        .map_err(|e| CliError::Arg(format!("invalid account ID: {e}")))?
        .map(|id| id.to_string());

    let mut reply = ctx
        .backend
        .call::<commands::ListAccounts>(commands::NoArgs {})
        .await?;
    reply.value.retain(|account| {
        filter_id.as_ref().is_none_or(|id| account.id == *id)
            && account.balance.as_ref().is_some_and(|balance| {
                commodity
                    .as_ref()
                    .is_none_or(|code| balance.currency_code == *code)
            })
    });
    // The sort is stable, so accounts sharing a type and name keep the
    // command's order.
    reply.value.sort_by(|a, b| {
        type_rank(a.account_type)
            .cmp(&type_rank(b.account_type))
            .then_with(|| a.name.cmp(&b.name))
    });

    emit(ctx, &reply, |accounts| {
        let rows: Vec<Vec<String>> = accounts
            .iter()
            .filter_map(|account| {
                let balance = account.balance.as_ref()?;
                Some(vec![
                    account.id.clone(),
                    account.name.clone(),
                    type_label(account.account_type).to_owned(),
                    balance.value.to_string(),
                    balance.currency_code.clone(),
                ])
            })
            .collect();
        if rows.is_empty() {
            #[expect(clippy::print_stdout, reason = "CLI output")]
            {
                println!("No account balances.");
            }
            return;
        }
        crate::output::print_table(&["ID", "NAME", "TYPE", "BALANCE", "COMMODITY"], &rows);
    })
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_api::AccountPatchDto;
    use bc_api::BcError;
    use bc_api::commands;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;

    use super::load;
    use super::update;
    use crate::context::AppContext;
    use crate::error::CliError;

    #[tokio::test]
    async fn an_update_refuses_an_account_changed_since_it_was_loaded() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut settings = bc_config::Settings::default();
        settings.set_db_path(dir.path().join("ledger.db"));
        settings.set_backup_dir(dir.path().join("backups"));
        let ctx = AppContext::open(&settings, false).await.expect("open");
        ctx.backend
            .call::<commands::CreateAccountPath>(commands::CreateAccountPathArgs {
                path: "Assets".to_owned(),
                account_type: None,
                description: None,
                tags: Vec::new(),
                opened_on: None,
                acquisition: None,
            })
            .await
            .expect("create account");
        let opened_on = |day| {
            AccountPatchDto::builder()
                .opened_on(Some(date(2026, 1, day)))
                .build()
        };
        let loaded = load(&ctx, "Assets".to_owned()).await.expect("load");
        // A web edit lands between the command's read and its write.
        update(&ctx, &loaded, opened_on(1)).await.expect("web edit");

        let refused = update(&ctx, &loaded, opened_on(2)).await;

        assert!(
            matches!(refused, Err(CliError::Service(BcError::Conflict(_)))),
            "{refused:?}"
        );
        let stored = load(&ctx, "Assets".to_owned()).await.expect("reload");
        assert_eq!(stored.opened_on, Some(date(2026, 1, 1)));
    }
}
