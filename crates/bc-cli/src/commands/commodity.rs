//! Commodity registry sub-commands: list, create, update, delete.

use bc_api::BcError;
use bc_api::CommodityInfo;
use bc_api::CommodityPatch;
use bc_api::commands;
use clap::Subcommand;

use crate::context::AppContext;
use crate::error::CliError;
use crate::error::CliResult;
use crate::output::emit;

/// Arguments for the `commodity` subcommand.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct Args {
    /// The commodity operation to perform.
    #[command(subcommand)]
    pub command: Command,
}

/// Available commodity operations.
#[derive(Debug, Subcommand)]
#[non_exhaustive]
pub enum Command {
    /// List every registered commodity.
    List,
    /// Register a new commodity.
    Create(CreateArgs),
    /// Change a registered commodity's metadata or aliases.
    Update(UpdateArgs),
    /// Remove a commodity, provided nothing references it.
    Delete {
        /// The commodity's code, symbol, or alias.
        #[arg(value_name = "MARKER")]
        marker: String,
    },
}

/// Arguments for `commodity create`.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct CreateArgs {
    /// Canonical code for the commodity (e.g. `BNB`).
    #[arg(value_name = "CODE")]
    pub code: String,
    /// Human-readable full name (e.g. `Bitcoin`).
    #[arg(long)]
    pub name: Option<String>,
    /// Display symbol used when formatting amounts (e.g. `$`).
    #[arg(long)]
    pub symbol: Option<String>,
    /// Exchange or market where the commodity trades (e.g. `NASDAQ`).
    #[arg(long)]
    pub exchange: Option<String>,
    /// Free-text description (e.g. an ISIN).
    #[arg(long)]
    pub description: Option<String>,
    /// Additional input marker for this commodity. Repeatable.
    #[arg(long = "alias", value_name = "ALIAS")]
    pub aliases: Vec<String>,
    /// Number of minor-unit digits shown when formatting amounts.
    #[arg(long, default_value_t = 2)]
    pub decimals: u8,
    /// Treat the commodity as a non-ISO-4217 asset (e.g. crypto, equities).
    #[arg(long = "no-iso")]
    pub no_iso: bool,
    /// Place the display symbol after the amount (e.g. `100 ETH`).
    #[arg(long)]
    pub symbol_after: bool,
    /// First date from which the commodity is valid (YYYY-MM-DD).
    #[arg(long, value_name = "YYYY-MM-DD")]
    pub active_from: Option<String>,
    /// Last date on which the commodity is valid (YYYY-MM-DD).
    #[arg(long, value_name = "YYYY-MM-DD")]
    pub active_until: Option<String>,
}

/// Arguments for `commodity update`.
///
/// Every field is optional: an omitted flag leaves the stored value untouched.
/// The two booleans take explicit on/off pairs, since a bare flag can only ever
/// set a boolean true and an update must be able to set it back to false.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "iso/no-iso and symbol-after/no-symbol-after are clap on/off pairs, not independent flags"
)]
pub struct UpdateArgs {
    /// The commodity's code, symbol, or alias.
    #[arg(value_name = "MARKER")]
    pub marker: String,
    /// Replace the human-readable name. Pass an empty string to clear it.
    #[arg(long)]
    pub name: Option<String>,
    /// Replace the display symbol. Pass an empty string to clear it.
    #[arg(long)]
    pub symbol: Option<String>,
    /// Replace the exchange. Pass an empty string to clear it.
    #[arg(long)]
    pub exchange: Option<String>,
    /// Replace the description. Pass an empty string to clear it.
    #[arg(long)]
    pub description: Option<String>,
    /// Add an input marker. Repeatable.
    #[arg(long = "add-alias", value_name = "ALIAS")]
    pub add_alias: Vec<String>,
    /// Remove an existing input marker. Repeatable.
    #[arg(long = "remove-alias", value_name = "ALIAS")]
    pub remove_alias: Vec<String>,
    /// Replace the minor-unit digit count.
    #[arg(long)]
    pub decimals: Option<u8>,
    /// Treat the commodity as an ISO 4217 currency.
    #[arg(long, overrides_with = "no_iso")]
    pub iso: bool,
    /// Treat the commodity as a non-ISO-4217 asset.
    #[arg(long = "no-iso", overrides_with = "iso")]
    pub no_iso: bool,
    /// Place the display symbol after the amount.
    #[arg(long, overrides_with = "no_symbol_after")]
    pub symbol_after: bool,
    /// Place the display symbol before the amount.
    #[arg(long = "no-symbol-after", overrides_with = "symbol_after")]
    pub no_symbol_after: bool,
    /// Replace the first valid date (YYYY-MM-DD). Pass an empty string to clear it.
    #[arg(long, value_name = "YYYY-MM-DD")]
    pub active_from: Option<String>,
    /// Replace the last valid date (YYYY-MM-DD). Pass an empty string to clear it.
    #[arg(long, value_name = "YYYY-MM-DD")]
    pub active_until: Option<String>,
}

/// Executes the `commodity` subcommand.
///
/// # Arguments
///
/// * `args` - The parsed subcommand arguments.
/// * `ctx` - The shared application context.
///
/// # Errors
///
/// Returns a [`crate::error::CliError`] if a service call fails or an argument
/// is invalid.
#[inline]
pub async fn execute(args: Args, ctx: &AppContext) -> CliResult<()> {
    match args.command {
        Command::List => list(ctx).await,
        Command::Create(create_args) => create(ctx, create_args).await,
        Command::Update(update_args) => update(ctx, update_args).await,
        Command::Delete { marker } => delete(ctx, &marker).await,
    }
}

/// Lists every registered commodity.
async fn list(ctx: &AppContext) -> CliResult<()> {
    let reply = ctx
        .backend
        .call::<commands::ListCurrencies>(commands::NoArgs {})
        .await?;
    emit(ctx, &reply, |all| {
        if all.is_empty() {
            #[expect(clippy::print_stdout, reason = "CLI output")]
            {
                println!("No commodities.");
            }
            return;
        }
        let rows: Vec<Vec<String>> = all
            .iter()
            .map(|c| {
                vec![
                    c.code.clone(),
                    c.name.clone().unwrap_or_default(),
                    c.symbol.clone().unwrap_or_default(),
                    c.decimals.to_string(),
                    if c.is_iso { "yes" } else { "no" }.to_owned(),
                    c.aliases.join(", "),
                ]
            })
            .collect();
        crate::output::print_table(
            &["CODE", "NAME", "SYMBOL", "DECIMALS", "ISO", "ALIASES"],
            &rows,
        );
    })
}

/// Parses an optional `YYYY-MM-DD` argument, preserving `None`.
///
/// [`crate::commands::parse_date_or_today`] substitutes today's date for
/// `None`; an unset commodity validity bound must stay unset instead.
///
/// # Arguments
///
/// * `flag` - The flag name, used in the error message.
/// * `value` - The optional date string.
///
/// # Returns
///
/// The parsed date, or `None` when `value` is `None`.
///
/// # Errors
///
/// Returns [`CliError::Arg`] if the string is not a valid `YYYY-MM-DD` date.
fn parse_optional_date(flag: &str, value: Option<&str>) -> CliResult<Option<jiff::civil::Date>> {
    value
        .map(|d| {
            d.parse::<jiff::civil::Date>()
                .map_err(|e| CliError::Arg(format!("invalid --{flag} '{d}': {e}")))
        })
        .transpose()
}

/// Registers a new commodity.
async fn create(ctx: &AppContext, args: CreateArgs) -> CliResult<()> {
    let active_from = parse_optional_date("active-from", args.active_from.as_deref())?;
    let active_until = parse_optional_date("active-until", args.active_until.as_deref())?;

    let mut info = CommodityInfo::new(
        "",
        args.code,
        args.symbol,
        args.aliases,
        args.decimals,
        !args.no_iso,
        args.symbol_after,
    );
    info.name = args.name;
    info.exchange = args.exchange;
    info.description = args.description;
    info.active_from = active_from;
    info.active_until = active_until;

    let reply = ctx
        .backend
        .call::<commands::CreateCurrency>(commands::CreateCurrencyArgs { info })
        .await?;
    emit(ctx, &reply, |stored| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Created commodity {} ({})", stored.code, stored.id);
        }
    })
}

/// Resolves a user-supplied marker to the commodity it names.
///
/// Reuses [`bc_core::CommodityResolver`], the same matcher the importer uses,
/// so a marker an import accepts is a marker the CLI accepts: **codes match
/// case-insensitively; symbols and aliases match exactly**.
///
/// # Arguments
///
/// * `ctx` - The shared application context.
/// * `marker` - A commodity code, symbol, or alias.
///
/// # Returns
///
/// The stored commodity the marker names.
///
/// # Errors
///
/// Returns [`BcError::NotFound`] if nothing matches, or the service's own error
/// if the registry cannot be read.
async fn find(ctx: &AppContext, marker: &str) -> CliResult<CommodityInfo> {
    let all = ctx
        .backend
        .call::<commands::ListCurrencies>(commands::NoArgs {})
        .await?
        .value;
    let models = all
        .iter()
        .cloned()
        .map(bc_models::Commodity::try_from)
        .collect::<Result<Vec<_>, _>>()?;
    let resolver = bc_core::CommodityResolver::from_commodities(&models);
    let code = resolver.resolve(&bc_models::CommodityCode::from(marker));
    all.into_iter()
        .find(|c| Some(c.code.as_str()) == code)
        .ok_or_else(|| BcError::NotFound(format!("commodity '{marker}'")).into())
}

/// Deletes the commodity a marker names.
async fn delete(ctx: &AppContext, marker: &str) -> CliResult<()> {
    let CommodityInfo { id, code, .. } = find(ctx, marker).await?;
    let reply = ctx
        .backend
        .call::<commands::DeleteCurrency>(commands::DeleteCurrencyArgs { id })
        .await?;
    emit(ctx, &reply, |&()| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Deleted commodity {code}");
        }
    })
}

/// Reads a text or date flag that an empty string clears.
///
/// # Arguments
///
/// * `flag` - The supplied value, if any.
///
/// # Returns
///
/// `None` for an omitted flag, `Some(None)` for an empty one, and the text
/// otherwise.
#[expect(
    clippy::option_option,
    reason = "the outer option is presence, the inner one the value"
)]
fn clearable(flag: Option<String>) -> Option<Option<String>> {
    flag.map(|v| (!v.is_empty()).then_some(v))
}

/// Updates a registered commodity's metadata and aliases.
async fn update(ctx: &AppContext, args: UpdateArgs) -> CliResult<()> {
    let id = find(ctx, &args.marker).await?.id;
    let active_from = clearable(args.active_from)
        .map(|d| parse_optional_date("active-from", d.as_deref()))
        .transpose()?;
    let active_until = clearable(args.active_until)
        .map(|d| parse_optional_date("active-until", d.as_deref()))
        .transpose()?;

    let patch = CommodityPatch::builder()
        .maybe_name(clearable(args.name))
        .maybe_symbol(clearable(args.symbol))
        .maybe_exchange(clearable(args.exchange))
        .maybe_description(clearable(args.description))
        .add_aliases(args.add_alias)
        .remove_aliases(args.remove_alias)
        .maybe_decimals(args.decimals)
        // `overrides_with` leaves at most one flag of each pair set.
        .maybe_is_iso((args.iso || args.no_iso).then_some(args.iso))
        .maybe_symbol_after(
            (args.symbol_after || args.no_symbol_after).then_some(args.symbol_after),
        )
        .maybe_active_from(active_from)
        .maybe_active_until(active_until)
        .build();
    let reply = ctx
        .backend
        .call::<commands::PatchCommodity>(commands::PatchCommodityArgs { id, patch })
        .await?;
    emit(ctx, &reply, |edited| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Updated commodity {}", edited.code);
        }
    })
}
