//! Command handlers for budget operations.

use core::fmt::Display;
use core::str::FromStr;
use std::collections::HashMap;

use bc_api::Reply;
use bc_core::api::AccountRefs;
use bc_core::api::NativePeriodRowExt as _;
use bc_core::api::TransactionExt as _;
use jiff::civil::Date;

use crate::AppState;
use crate::Handle;
use crate::currencies::Currencies;

// MARK: Overview

/// Returns the budget overview (summary, tree and pace) for a display window.
///
/// # Arguments
///
/// * `period_type` - The display period type (monthly, weekly, etc.).
/// * `period_start` - The display window start date.
/// * `filter` - The global filter; its top-level `date` and balance-`status`
///   conjuncts are ignored.
///
/// # Errors
///
/// Returns [`bc_api::BcError`] if the period is invalid or if a service call fails.
impl Handle<bc_api::commands::GetBudgetOverview> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::GetBudgetOverviewArgs,
    ) -> Result<Reply<bc_api::BudgetOverview>, bc_api::BcError> {
        let bc_api::commands::GetBudgetOverviewArgs {
            period_type: period,
            period_start,
            filter,
        } = args;
        let query = budget_query(self, filter).await?;

        let overview = self
            .budget_tree
            .get_overview(
                &period,
                period_start,
                query.as_ref(),
                jiff::ZonedDateTime::now().date(),
            )
            .await?;

        Ok(Reply::new(bc_api::BudgetOverview::from(&overview)))
    }
}

// MARK: Native periods

/// Returns native period sub-rows for one budget in a display window.
///
/// # Arguments
///
/// * `budget_id` - The budget to expand.
/// * `display_start` - The display window start date (inclusive).
/// * `display_end` - The display window end date (exclusive).
/// * `filter` - The global filter; its top-level `date` and balance-`status`
///   conjuncts are ignored.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] for a malformed ID,
/// [`bc_api::BcError::NotFound`] if no active budget has it,
/// [`bc_api::BcError::Query`] if the filter's query does not parse or resolve,
/// or [`bc_api::BcError::Internal`] if a service call fails.
impl Handle<bc_api::commands::GetNativePeriods> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::GetNativePeriodsArgs,
    ) -> Result<Reply<Vec<bc_api::NativePeriodRow>>, bc_api::BcError> {
        let bc_api::commands::GetNativePeriodsArgs {
            budget_id,
            display_start,
            display_end,
            filter,
        } = args;
        let bid = parse_id::<bc_models::BudgetId>(&budget_id, "budget")?;
        let query = budget_query(self, filter).await?;

        let budget = self.budgets.get(&bid).await?;

        let native = self
            .budget_tree
            .native_periods(
                &budget,
                display_start,
                display_end,
                query.as_ref(),
                jiff::ZonedDateTime::now().date(),
            )
            .await?;

        Ok(Reply::new(
            native
                .iter()
                .map(|n| bc_api::NativePeriodRow::from_native(n, format_native_period_label(n)))
                .collect(),
        ))
    }
}

/// Builds a human-readable label for a native period overlap row.
fn format_native_period_label(n: &bc_core::NativePeriodStatus) -> String {
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "jiff::Span::get_days() on a date difference is always non-negative and bounded"
    )]
    let overlap_days = (n.overlap.overlap_end - n.overlap.overlap_start).get_days();
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "jiff::Span::get_days() on a date difference is always non-negative and bounded"
    )]
    let native_days = (n.overlap.native_end - n.overlap.native_start).get_days();
    if overlap_days == native_days {
        n.overlap.native_start.to_string()
    } else {
        format!(
            "{} ({overlap_days} of {native_days} days)",
            n.overlap.native_start
        )
    }
}

// MARK: Budget row transactions

/// What a budget row counted from one posting, accumulated over its keys.
///
/// An elided leg whose residual spans several commodities yields one key per
/// commodity, so the keys fold into one entry per posting.
#[derive(Default)]
struct Counted {
    /// Label of the budget the posting landed in beneath the row.
    bucket: Option<String>,
    /// Whether any key counts in two budgets neither of whose rows nests the other.
    overlaps: bool,
    /// Valued amounts, in the row's commodity.
    values: Vec<bc_models::Amount>,
    /// Native amounts that could not be valued.
    unvalued: Vec<bc_models::Amount>,
}

/// Sums `values` when they share one commodity; `None` when there are none,
/// they span commodities or the sum overflows.
fn contribution(values: &[&bc_models::Amount]) -> Option<bc_api::Amount> {
    let first = values.first()?;
    let mut total = rust_decimal::Decimal::ZERO;
    for amount in values {
        if amount.commodity() != first.commodity() {
            return None;
        }
        total = total.checked_add(amount.value())?;
    }
    Some(bc_api::Amount::new(total, first.commodity().as_str()))
}

/// Returns the transactions behind one budget tree row, newest first.
///
/// Each transaction carries the bucket label of its first posting that landed
/// in a budget beneath the row, the postings the row counted (`counted`), the
/// valued sum core contributed to the row's actual (`contribution`), the
/// native amounts that fed no total (`unvalued`), and whether any of its
/// postings counts in two budgets neither of whose rows nests the other.
///
/// # Arguments
///
/// * `row_id` - The tree row's id.
/// * `period_type` - The display period type.
/// * `period_start` - The display window start date.
/// * `filter` - The global filter; its top-level `date` and balance-`status`
///   conjuncts are ignored.
///
/// # Errors
///
/// Returns [`bc_api::BcError::NotFound`] when no row has `row_id`, or
/// [`bc_api::BcError`] if a service call fails.
impl Handle<bc_api::commands::GetBudgetRowTransactions> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::GetBudgetRowTransactionsArgs,
    ) -> Result<Reply<Vec<bc_api::BudgetRowTransaction>>, bc_api::BcError> {
        let bc_api::commands::GetBudgetRowTransactionsArgs {
            row_id,
            period_type: period,
            period_start,
            filter,
        } = args;
        let query = budget_query(self, filter).await?;

        let postings = self
            .budget_tree
            .row_postings(
                &row_id,
                &period,
                period_start,
                query.as_ref(),
                jiff::ZonedDateTime::now().date(),
            )
            .await?;

        let mut by_posting: HashMap<String, Counted> = HashMap::new();
        for (posting, double_counted) in postings {
            let entry = by_posting.entry(posting.key.posting_id).or_default();
            if entry.bucket.is_none() {
                entry.bucket = posting.bucket;
            }
            entry.overlaps |= double_counted;
            match posting.value {
                Some(value) => entry.values.push(value),
                None => entry.unvalued.push(posting.amount),
            }
        }
        let posting_ids: Vec<String> = by_posting.keys().cloned().collect();

        let tx_ids = self.transactions.ids_for_postings(&posting_ids).await?;
        let mut txns = Vec::with_capacity(tx_ids.len());
        for id in &tx_ids {
            txns.push(self.transactions.find_by_id(id).await?);
        }
        newest_first(&mut txns);

        let accounts = self.accounts.list_all().await?;
        let account_map: HashMap<String, &bc_models::Account> =
            accounts.iter().map(|a| (a.id().to_string(), a)).collect();

        let forest = self.tags.forest().await?;

        Ok(Reply::new(
            txns.iter()
                .map(|t| {
                    let (ids, matched): (Vec<String>, Vec<&Counted>) = t
                        .postings()
                        .iter()
                        .filter_map(|p| {
                            let id = p.id().to_string();
                            by_posting.get(&id).map(|counted| (id, counted))
                        })
                        .unzip();
                    let bucket = matched.iter().find_map(|c| c.bucket.clone());
                    let double_counted = matched.iter().any(|c| c.overlaps);
                    let values: Vec<&bc_models::Amount> =
                        matched.iter().flat_map(|c| c.values.iter()).collect();
                    let mut unvalued = bc_models::Balances::new();
                    for amount in matched.iter().flat_map(|c| c.unvalued.iter()) {
                        if unvalued.try_add(amount).is_err() {
                            tracing::warn!("unvalued total overflowed; amount left out of the row");
                        }
                    }
                    bc_api::BudgetRowTransaction::new(
                        bc_api::Transaction::from_model_with_accounts(t, &account_map, &forest),
                        bucket,
                        double_counted,
                        ids,
                        contribution(&values),
                        unvalued
                            .iter()
                            .map(|(code, value)| bc_api::Amount::new(value, code))
                            .collect(),
                    )
                })
                .collect(),
        ))
    }
}

// MARK: Budget info

/// Parses an ID from the wire.
///
/// # Arguments
///
/// * `raw` - The ID string.
/// * `kind` - What the ID names, for the error text.
///
/// # Returns
///
/// The typed ID.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] if `raw` is malformed.
fn parse_id<T>(raw: &str, kind: &str) -> Result<T, bc_api::BcError>
where
    T: FromStr<Err: Display>,
{
    raw.parse()
        .map_err(|e| bc_api::BcError::Validation(format!("invalid {kind} ID '{raw}': {e}")))
}

/// Builds the display form of one revision.
///
/// # Arguments
///
/// * `revision` - The revision to show.
/// * `revisions` - Every revision of its budget, ordered by `effective_from`.
/// * `forest` - Every tag, to name the tag filter by path.
/// * `window` - The display window `[start, end)`, or `None` without one.
///
/// # Returns
///
/// The revision, annotated with its reign and its overlap of `window`.
fn revision_view(
    revision: &bc_models::BudgetRevision,
    revisions: &[bc_models::BudgetRevision],
    forest: &bc_models::TagForest,
    window: Option<(Date, Date)>,
) -> bc_api::BudgetRevisionView {
    let reign_end = revisions
        .iter()
        .map(bc_models::BudgetRevision::effective_from)
        .find(|from| *from > revision.effective_from());
    let sign_flip = bc_core::sign_flips(revisions)
        .iter()
        .any(|(id, _)| id == revision.id());
    bc_api::BudgetRevisionView::builder()
        .id(revision.id().to_string())
        .effective_from(revision.effective_from())
        .maybe_reign_end(reign_end)
        .maybe_name(revision.name().map(str::to_owned))
        .maybe_target(revision.target().map(bc_api::Amount::from))
        .maybe_target_expr(revision.target_expr().map(str::to_owned))
        .intent(revision.intent().into())
        .sign_flip(sign_flip)
        .period(revision.period().clone())
        .period_label(revision.period().label())
        .rollover(bc_api::RolloverPolicy::from(revision.rollover()))
        .maybe_tag_filter(revision.tag_filter().map(|id| {
            let path = forest
                .path_of(id)
                .map_or_else(|| id.to_string(), |p| p.to_string());
            bc_api::TagInfo::new(id.to_string(), path)
        }))
        .maybe_window_overlap(window.and_then(|(start, end)| {
            crate::api::window_overlap(revision.effective_from(), reign_end, start, end)
        }))
        .build()
}

/// The accounts and tags that name a budget's account and tag filter.
struct BudgetNames {
    /// Every account, archived included.
    accounts: Vec<bc_models::Account>,
    /// Every tag.
    forest: bc_models::TagForest,
}

impl BudgetNames {
    /// Loads every account and tag.
    ///
    /// # Arguments
    ///
    /// * `state` - Shared application state.
    ///
    /// # Returns
    ///
    /// The loaded names.
    ///
    /// # Errors
    ///
    /// Returns [`bc_api::BcError::Internal`] if either lookup fails.
    async fn load(state: &AppState) -> Result<Self, bc_api::BcError> {
        Ok(Self {
            accounts: state.accounts.list_all().await?,
            forest: state.tags.forest().await?,
        })
    }

    /// Returns a converter from a budget to its display form.
    ///
    /// The account index is built once, here, and shared by every call.
    ///
    /// # Returns
    ///
    /// A function taking a budget, its revisions ordered by `effective_from`,
    /// and the one of them to report as `governing`.
    fn describe(
        &self,
    ) -> impl Fn(
        &bc_models::Budget,
        &[bc_models::BudgetRevision],
        Option<&bc_models::BudgetRevision>,
    ) -> bc_api::BudgetInfo
    + '_ {
        let refs = AccountRefs::new(&self.accounts);
        move |budget, revisions, governing| {
            bc_api::BudgetInfo::builder()
                .id(budget.id().to_string())
                .account(refs.get(budget.account_id()))
                .maybe_governing(governing.map(|r| revision_view(r, revisions, &self.forest, None)))
                .build()
        }
    }
}

/// Lists the active budgets, oldest first, each with the revision governing
/// `as_of`.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Internal`] if a service call fails.
impl Handle<bc_api::commands::ListBudgets> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::ListBudgetsArgs,
    ) -> Result<Reply<Vec<bc_api::BudgetInfo>>, bc_api::BcError> {
        let bc_api::commands::ListBudgetsArgs { as_of } = args;
        let names = BudgetNames::load(self).await?;
        let describe = names.describe();

        let mut out = Vec::new();
        for budget in self.budgets.list().await? {
            let revisions = self.budgets.revisions(budget.id()).await?;
            let governing = bc_core::governing_revision(&revisions, as_of);
            out.push(describe(&budget, &revisions, governing));
        }
        Ok(Reply::new(out))
    }
}

// MARK: Status

/// Reports every active budget, oldest first, over its own period holding
/// `as_of`.
///
/// The window differs from the overview's: see
/// [`bc_api::commands::BudgetStatus`].
///
/// # Errors
///
/// Returns [`bc_api::BcError`] if a service call fails or a total overflows.
impl Handle<bc_api::commands::BudgetStatus> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::BudgetStatusArgs,
    ) -> Result<Reply<Vec<bc_api::BudgetStatusRow>>, bc_api::BcError> {
        let bc_api::commands::BudgetStatusArgs { as_of } = args;
        let names = BudgetNames::load(self).await?;
        let describe = names.describe();

        let budgets = self.budgets.list().await?;
        let mut out = Vec::with_capacity(budgets.len());
        for status in self.budget_status.status_all(&budgets, as_of).await? {
            let revisions = self.budgets.revisions(status.budget.id()).await?;
            out.push(
                bc_api::BudgetStatusRow::builder()
                    .budget(describe(
                        &status.budget,
                        &revisions,
                        status.governing.as_ref(),
                    ))
                    .window_start(status.window.start)
                    .window_end(status.window.end)
                    .maybe_commodity(status.commodity.map(|c| c.to_string()))
                    .allocated(status.allocated)
                    .actuals(status.actuals)
                    .rollover(status.rollover)
                    .available(status.available)
                    .mixed(status.mixed)
                    .unvalued(
                        status
                            .unvalued
                            .iter()
                            .map(|(code, value)| bc_api::Amount::new(value, code))
                            .collect(),
                    )
                    .build(),
            );
        }
        Ok(Reply::new(out))
    }
}

// MARK: Budget mutations

/// Lists a budget's revisions, annotated for a display window.
///
/// # Arguments
///
/// * `budget_id` - The budget whose revisions to list.
/// * `display_start` - Display window start (inclusive).
/// * `display_end` - Display window end (exclusive).
///
/// # Errors
///
/// Returns [`bc_api::BcError`] if the budget ID is invalid or a service call fails.
impl Handle<bc_api::commands::ListBudgetRevisions> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::ListBudgetRevisionsArgs,
    ) -> Result<Reply<Vec<bc_api::BudgetRevisionView>>, bc_api::BcError> {
        let bc_api::commands::ListBudgetRevisionsArgs {
            budget_id,
            display_start,
            display_end,
        } = args;
        let bid = parse_id::<bc_models::BudgetId>(&budget_id, "budget")?;

        let revs = self.budgets.revisions(&bid).await?;
        let forest = self.tags.forest().await?;

        Ok(Reply::new(
            revs.iter()
                .map(|r| revision_view(r, &revs, &forest, Some((display_start, display_end))))
                .collect(),
        ))
    }
}

/// Resolves a snap effective date to the next period-grid boundary.
///
/// # Arguments
///
/// * `budget_id` - The budget providing the revision grid.
/// * `date` - The candidate effective date.
/// * `exclude_revision_id` - Revision id to ignore (the one being amended), or `None`.
///
/// # Errors
///
/// Returns [`bc_api::BcError`] if an ID is invalid or a service call fails.
impl Handle<bc_api::commands::ResolveEffectiveDate> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::ResolveEffectiveDateArgs,
    ) -> Result<Reply<bc_api::commands::EffectiveDate>, bc_api::BcError> {
        let bc_api::commands::ResolveEffectiveDateArgs {
            budget_id,
            date,
            exclude_revision_id,
        } = args;
        let bid = parse_id::<bc_models::BudgetId>(&budget_id, "budget")?;
        let exclude = exclude_revision_id
            .as_deref()
            .map(|id| parse_id::<bc_models::BudgetRevisionId>(id, "revision"))
            .transpose()?;

        let revs = self.budgets.revisions(&bid).await?;

        Ok(Reply::new(bc_api::commands::EffectiveDate(
            bc_models::snap_to_grid_boundary(&revs, date, exclude.as_ref()),
        )))
    }
}

/// Adds a new revision or amends an existing one.
///
/// `revision_id = None` adds a revision (a fresh id is generated); `Some` amends
/// the revision with that id. `effective_from` must already be exact (the UI
/// resolves snap beforehand). `target` is the text as typed and
/// `target_currency` must be set exactly when it is. `intent = None` keeps the
/// amended revision's intent, else uses the account type's default.
///
/// # Errors
///
/// Returns [`bc_api::BcError`] if an ID is invalid, the target fields are
/// inconsistent or name a currency that is not registered, or the service call
/// fails (including effective-date conflicts).
impl Handle<bc_api::commands::ReviseBudget> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::ReviseBudgetArgs,
    ) -> Result<Reply<()>, bc_api::BcError> {
        let bc_api::commands::ReviseBudgetArgs {
            budget_id,
            revision_id,
            effective_from,
            name,
            target,
            target_currency,
            intent,
            rollover,
            period,
            tag_filter,
        } = args;
        let bid = parse_id::<bc_models::BudgetId>(&budget_id, "budget")?;

        let amended = revision_id
            .as_deref()
            .map(|id| parse_id::<bc_models::BudgetRevisionId>(id, "revision"))
            .transpose()?;

        let (target_amount, target_expr) = target_of(self, target, target_currency).await?;

        let tag = tag_filter
            .as_ref()
            .map(|t| parse_id::<bc_models::TagId>(&t.id, "tag"))
            .transpose()?;

        let resolved_intent = match intent {
            Some(i) => i.into(),
            None => stored_or_default_intent(self, &bid, amended.as_ref()).await?,
        };

        let revision = bc_models::BudgetRevision::builder()
            .id(amended.unwrap_or_else(bc_models::BudgetRevisionId::new))
            .budget_id(bid.clone())
            .effective_from(effective_from)
            .maybe_name(name)
            .maybe_target(target_amount)
            .maybe_target_expr(target_expr)
            .period(period)
            .rollover(bc_models::RolloverPolicy::from(rollover))
            .intent(resolved_intent)
            .maybe_tag_filter(tag)
            .created_at(jiff::Timestamp::now())
            .build();

        self.budgets
            .revise(&bid, revision)
            .await
            .map(|warned| Reply::with_warnings((), &warned.warnings))
            .map_err(write_error)
    }
}

/// Resolves an omitted intent for a revision write.
///
/// # Arguments
///
/// * `state` - Shared application state.
/// * `budget_id` - The budget being revised.
/// * `amended` - The revision being amended, or `None` for a new revision.
///
/// # Returns
///
/// The amended revision's stored intent when it exists, else the default for
/// the budget account's type.
///
/// # Errors
///
/// Returns [`bc_api::BcError::NotFound`] if the budget or its account is
/// missing, or another [`bc_api::BcError`] if a service call fails.
async fn stored_or_default_intent(
    state: &AppState,
    budget_id: &bc_models::BudgetId,
    amended: Option<&bc_models::BudgetRevisionId>,
) -> Result<bc_models::BudgetIntent, bc_api::BcError> {
    if let Some(rid) = amended
        && let Some(stored) = state
            .budgets
            .revisions(budget_id)
            .await?
            .iter()
            .find(|r| r.id() == rid)
    {
        return Ok(stored.intent());
    }
    let account_id = state.budgets.get(budget_id).await?.account_id().clone();
    Ok(bc_models::BudgetIntent::default_for(
        state.accounts.find_by_id(&account_id).await?.account_type(),
    ))
}

/// Reads a target as typed, with its currency as registered.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] for a currency that is not
/// registered, or as for [`split_target`]; or [`bc_api::BcError::Internal`] if
/// the registry cannot be read.
async fn target_of(
    state: &AppState,
    raw: Option<String>,
    currency: Option<String>,
) -> Result<(Option<bc_models::Amount>, Option<String>), bc_api::BcError> {
    let registered = match currency {
        Some(typed) => {
            let currencies = Currencies::load(&state.commodities).await?;
            Some(currencies.registered(&typed)?.to_owned())
        }
        None => None,
    };
    split_target(raw, registered)
}

/// Splits target text into an amount and, for an expression, its source.
///
/// # Arguments
///
/// * `raw` - The target as typed: a decimal literal or an expression.
/// * `currency` - The target's commodity code.
///
/// # Returns
///
/// The evaluated target and the expression text (`None` for a literal), or
/// `(None, None)` when both inputs are absent.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] if exactly one of `raw` and
/// `currency` is set, if a comma in `raw` is not digit grouping, or if `raw`
/// does not evaluate.
fn split_target(
    raw: Option<String>,
    currency: Option<String>,
) -> Result<(Option<bc_models::Amount>, Option<String>), bc_api::BcError> {
    match (raw, currency) {
        (None, None) => Ok((None, None)),
        (Some(text), Some(cur)) => {
            let (value, expr) = bc_expr::split_typed(&text).map_err(|e| {
                bc_api::BcError::Validation(format!("invalid target '{text}': {e}"))
            })?;
            Ok((
                Some(bc_models::Amount::new(
                    value,
                    bc_models::CommodityCode::new(cur),
                )),
                expr,
            ))
        }
        _ => Err(bc_api::BcError::Validation(
            "target and target_currency must both be set or both null".to_owned(),
        )),
    }
}

/// Maps a budget write's core error to its API form.
///
/// `InvalidInput` keeps its bare message; every other variant goes through
/// the shared [`From`] mapping, so a missing budget stays `NotFound`.
fn write_error(e: bc_core::BcError) -> bc_api::BcError {
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "bc_core::BcError is #[non_exhaustive]; only InvalidInput is special-cased"
    )]
    match e {
        bc_core::BcError::InvalidInput(m) => bc_api::BcError::Validation(m),
        other => other.into(),
    }
}

/// Removes a revision from a budget.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] if an ID is malformed or the revision
/// is the last one, or [`bc_api::BcError::NotFound`] if the budget has no such
/// revision.
impl Handle<bc_api::commands::RemoveBudgetRevision> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::RemoveBudgetRevisionArgs,
    ) -> Result<Reply<()>, bc_api::BcError> {
        let bc_api::commands::RemoveBudgetRevisionArgs {
            budget_id,
            revision_id,
        } = args;
        let bid = parse_id::<bc_models::BudgetId>(&budget_id, "budget")?;
        let rid = parse_id::<bc_models::BudgetRevisionId>(&revision_id, "revision")?;

        self.budgets
            .remove_revision(&bid, &rid)
            .await
            .map_err(write_error)?;
        Ok(Reply::new(()))
    }
}

/// Archives a budget (soft-deletes it).
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] for a malformed ID, or
/// [`bc_api::BcError::NotFound`] if no active budget has it.
impl Handle<bc_api::commands::ArchiveBudget> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::ArchiveBudgetArgs,
    ) -> Result<Reply<()>, bc_api::BcError> {
        let bc_api::commands::ArchiveBudgetArgs { budget_id } = args;
        let bid = parse_id::<bc_models::BudgetId>(&budget_id, "budget")?;

        self.budgets.archive(&bid).await?;
        Ok(Reply::new(()))
    }
}

/// Creates a new budget on an account.
///
/// `target` is the text as typed; both `target` and `target_currency` must be
/// provided together, or both omitted. `intent = None` uses the account type's
/// default.
///
/// # Errors
///
/// Returns [`bc_api::BcError::NotFound`] if no account has the ID, or another
/// [`bc_api::BcError`] if any ID is invalid, the target fields are inconsistent
/// or name a currency that is not registered, or the service call fails.
impl Handle<bc_api::commands::CreateBudget> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::CreateBudgetArgs,
    ) -> Result<Reply<bc_api::BudgetInfo>, bc_api::BcError> {
        let bc_api::commands::CreateBudgetArgs {
            account_id,
            effective_from,
            name,
            target,
            target_currency,
            intent,
            period,
            rollover,
            tag_filter,
        } = args;
        let aid = parse_id::<bc_models::AccountId>(&account_id, "account")?;

        let (target_amount, target_expr) = target_of(self, target, target_currency).await?;

        let tag: Option<bc_models::TagId> = tag_filter
            .as_ref()
            .map(|t| parse_id::<bc_models::TagId>(&t.id, "tag"))
            .transpose()?;

        let account = self.accounts.find_by_id(&aid).await?;
        let resolved_intent = intent.map_or_else(
            || bc_models::BudgetIntent::default_for(account.account_type()),
            Into::into,
        );
        // Loaded before the write, so a failed load cannot hide a stored budget.
        let names = BudgetNames::load(self).await?;

        let created = self
            .budgets
            .create()
            .account_id(aid)
            .effective_from(effective_from)
            .maybe_name(name)
            .maybe_target(target_amount)
            .maybe_target_expr(target_expr)
            .period(period)
            .rollover(bc_models::RolloverPolicy::from(rollover))
            .intent(resolved_intent)
            .maybe_tag_filter(tag)
            .call()
            .await
            .map_err(write_error)?;
        let (budget, revision) = created.value;
        let info = names.describe()(&budget, core::slice::from_ref(&revision), Some(&revision));
        Ok(Reply::with_warnings(info, &created.warnings))
    }
}

/// Changes some fields of the revision governing `as_of`, or of the first
/// revision when `as_of` precedes them all. It never adds a revision.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] for a malformed ID, a target that
/// does not evaluate or whose currency is not registered, or a
/// `cap_at_target` rollover without a target, or
/// [`bc_api::BcError::NotFound`] if no active budget has the ID.
impl Handle<bc_api::commands::AmendBudget> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::AmendBudgetArgs,
    ) -> Result<Reply<bc_api::BudgetInfo>, bc_api::BcError> {
        let bc_api::commands::AmendBudgetArgs {
            budget_id,
            as_of,
            patch,
        } = args;
        let bid = parse_id::<bc_models::BudgetId>(&budget_id, "budget")?;
        let budget = self.budgets.get(&bid).await?;
        let mut revisions = self.budgets.revisions(&bid).await?;
        let base = bc_core::governing_revision(&revisions, as_of)
            .or_else(|| revisions.first())
            .ok_or_else(|| {
                bc_api::BcError::Internal(format!("budget {budget_id} has no revision"))
            })?;

        let name = patch.name.unwrap_or_else(|| base.name().map(str::to_owned));
        let (target, target_expr) = match patch.target {
            Some(target) => {
                let (text, currency) = target.map(|t| (t.text, t.currency_code)).unzip();
                target_of(self, text, currency).await?
            }
            None => (
                base.target().cloned(),
                base.target_expr().map(str::to_owned),
            ),
        };
        let revision = bc_models::BudgetRevision::builder()
            .id(base.id().clone())
            .budget_id(bid.clone())
            .effective_from(base.effective_from())
            .maybe_name(name)
            .maybe_target(target)
            .maybe_target_expr(target_expr)
            .period(base.period().clone())
            .rollover(patch.rollover.map_or_else(|| base.rollover(), Into::into))
            .intent(patch.intent.map_or_else(|| base.intent(), Into::into))
            .maybe_tag_filter(base.tag_filter().cloned())
            .created_at(*base.created_at())
            .build();
        // Loaded before the write, so a failed load cannot hide a stored change.
        let names = BudgetNames::load(self).await?;

        let revised = self
            .budgets
            .revise(&bid, revision)
            .await
            .map_err(write_error)?;
        let amended = revised.value;
        if let Some(stored) = revisions.iter_mut().find(|r| r.id() == amended.id()) {
            stored.clone_from(&amended);
        }
        let info = names.describe()(&budget, &revisions, Some(&amended));
        Ok(Reply::with_warnings(info, &revised.warnings))
    }
}

// MARK: Posting spread

/// Sets the accrual spread date range on a posting.
///
/// # Arguments
///
/// * `posting_id` - The posting to update.
/// * `spread_from` - The first day of the accrual window (inclusive).
/// * `spread_until` - The last day of the accrual window (inclusive).
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] for a malformed ID, a window that ends
/// before it starts or a posting of a reversal, or
/// [`bc_api::BcError::NotFound`] if no posting has the ID.
impl Handle<bc_api::commands::SetPostingSpread> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::SetPostingSpreadArgs,
    ) -> Result<Reply<()>, bc_api::BcError> {
        let bc_api::commands::SetPostingSpreadArgs {
            posting_id,
            spread_from,
            spread_until,
        } = args;
        let pid = parse_id::<bc_models::PostingId>(&posting_id, "posting")?;

        self.transactions
            .set_posting_spread(&pid, spread_from, spread_until)
            .await?;
        Ok(Reply::new(()))
    }
}

/// Clears the accrual spread from a posting.
///
/// # Arguments
///
/// * `posting_id` - The posting to update.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] for a malformed ID or a posting of a
/// reversal, or [`bc_api::BcError::NotFound`] if no posting has the ID.
impl Handle<bc_api::commands::ClearPostingSpread> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::ClearPostingSpreadArgs,
    ) -> Result<Reply<()>, bc_api::BcError> {
        let bc_api::commands::ClearPostingSpreadArgs { posting_id } = args;
        let pid = parse_id::<bc_models::PostingId>(&posting_id, "posting")?;

        self.transactions.clear_posting_spread(&pid).await?;
        Ok(Reply::new(()))
    }
}

/// Sorts `txns` by date, newest first, breaking same-date ties by id
/// (newest first, as ids are time-ordered) so the order is stable across
/// calls.
fn newest_first(txns: &mut [bc_models::Transaction]) {
    txns.sort_by_cached_key(|t| core::cmp::Reverse((t.date(), t.id().to_string())));
}

// MARK: Filter conversion

/// Resolves an optional UI [`bc_api::Filter`] into the query a budget
/// evaluates: [`bc_core::search::TransactionQuery::for_budget`] drops the dates
/// and the top-level date and balance-status terms. Returns `None` for an
/// absent filter, or one with nothing left once they are dropped, so the
/// budget takes its unfiltered path.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Query`] for text that does not parse or resolve.
async fn budget_query(
    state: &AppState,
    filter: Option<bc_api::Filter>,
) -> Result<Option<bc_core::search::TransactionQuery>, bc_api::BcError> {
    let Some(given) = filter else {
        return Ok(None);
    };
    Ok(state
        .transactions
        .query_from_filter(given)
        .await?
        .for_budget())
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use std::fmt::Write as _;

    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;
    use tempfile::TempDir;

    use super::*;

    fn transaction(date: jiff::civil::Date) -> bc_models::Transaction {
        bc_models::Transaction::builder()
            .id(bc_models::TransactionId::new())
            .date(date)
            .description("fixture")
            .postings(Vec::new())
            .reconciliation(bc_models::Reconciliation::Unreconciled)
            .created_at(jiff::Timestamp::UNIX_EPOCH)
            .build()
    }

    #[test]
    fn newest_first_breaks_date_ties_by_id() {
        let older = transaction(jiff::civil::date(2026, 6, 1));
        let mut same_day = [
            transaction(jiff::civil::date(2026, 6, 10)),
            transaction(jiff::civil::date(2026, 6, 10)),
        ];
        same_day.sort_by_key(|t| t.id().to_string());
        let [low, high] = same_day;
        let expected = vec![high.id().clone(), low.id().clone(), older.id().clone()];
        let mut txns = vec![older, low, high];

        newest_first(&mut txns);

        let ids: Vec<bc_models::TransactionId> = txns.iter().map(|t| t.id().clone()).collect();
        assert_eq!(ids, expected);
    }

    #[rstest]
    #[case(Some("250"), Some("AUD"), Some(dec!(250)), None)]
    #[case(Some("1,500"), Some("AUD"), Some(dec!(1500)), None)]
    #[case(Some("(30.00 / 4)"), Some("AUD"), Some(dec!(7.5)), Some("(30.00 / 4)"))]
    #[case(None, None, None, None)]
    fn split_target_cases(
        #[case] raw: Option<&str>,
        #[case] cur: Option<&str>,
        #[case] value: Option<Decimal>,
        #[case] expr: Option<&str>,
    ) {
        let (amount, e) = split_target(raw.map(str::to_owned), cur.map(str::to_owned)).expect("ok");
        assert_eq!(amount.map(|a| a.value()), value);
        assert_eq!(e.as_deref(), expr);
    }

    #[rstest]
    #[case::division_by_zero("1 / 0", "division by zero")]
    #[case::decimal_comma("1,50", "amount needs a decimal point (e.g. 1.50)")]
    #[case::decimal_comma_in_an_expression(
        "(1,50 * 2)",
        "amount needs a decimal point (e.g. 1.50)"
    )]
    fn split_target_rejects(#[case] raw: &str, #[case] reason: &str) {
        let err = split_target(Some(raw.into()), Some("AUD".into())).expect_err("bad");
        assert_eq!(
            err,
            bc_api::BcError::Validation(format!("invalid target '{raw}': {reason}"))
        );
    }

    #[tokio::test]
    async fn a_target_is_stored_in_a_registered_currency_or_not_at_all() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let food = account(&state, "Food", bc_models::AccountType::Expense, None).await;
        let create = |currency: &str| {
            serde_json::json!({
                "account_id": food.to_string(),
                "effective_from": "2026-01-01",
                "name": null,
                "target": "100",
                "target_currency": currency,
                "intent": null,
                "period": { "type": "monthly" },
                "rollover": "reset_to_zero",
                "tag_filter": null,
            })
        };
        let refused = |outcome: Result<serde_json::Value, bc_api::BcError>| {
            assert!(
                matches!(&outcome, Err(bc_api::BcError::Validation(m)) if m.contains("'XYZ'")),
                "{outcome:?}"
            );
        };

        refused(crate::dispatch(&state, "create_budget", create("XYZ")).await);
        assert_eq!(state.budgets.list().await.expect("budgets").len(), 0);
        crate::dispatch(&state, "create_budget", create("aud"))
            .await
            .expect("create");
        let budgets = state.budgets.list().await.expect("budgets");
        let budget = budgets.first().expect("one budget").id();

        let revise = |currency: &str| {
            serde_json::json!({
                "budget_id": budget.to_string(),
                "revision_id": null,
                "effective_from": "2026-02-01",
                "name": null,
                "target": "100",
                "target_currency": currency,
                "intent": null,
                "period": { "type": "monthly" },
                "rollover": "reset_to_zero",
                "tag_filter": null,
            })
        };
        let amend = |currency: &str| {
            serde_json::json!({
                "budget_id": budget.to_string(),
                "as_of": "2026-02-01",
                "patch": { "target": { "text": "200", "currency_code": currency } },
            })
        };
        let targets = async || -> Vec<Option<bc_models::Amount>> {
            let revisions = state.budgets.revisions(budget).await.expect("revisions");
            revisions.iter().map(|r| r.target().cloned()).collect()
        };
        refused(crate::dispatch(&state, "revise_budget", revise("XYZ")).await);
        assert_eq!(targets().await, [Some(aud(dec!(100)))]);
        crate::dispatch(&state, "revise_budget", revise(" AUD "))
            .await
            .expect("revise");
        refused(crate::dispatch(&state, "amend_budget", amend("XYZ")).await);
        assert_eq!(
            targets().await,
            [Some(aud(dec!(100))), Some(aud(dec!(100)))]
        );
        crate::dispatch(&state, "amend_budget", amend("Aud"))
            .await
            .expect("amend");
        assert_eq!(
            targets().await,
            [Some(aud(dec!(100))), Some(aud(dec!(200)))]
        );
    }

    // MARK: Row transaction fixtures

    /// A fresh state on a database inside `dir`, with config lookup isolated.
    async fn open_state(dir: &TempDir) -> AppState {
        // SAFETY: nextest runs each test in its own process, before any thread
        // reads the environment.
        unsafe { std::env::set_var("XDG_CONFIG_HOME", dir.path().join("config")) }
        let mut settings = bc_config::Settings::default();
        settings.set_db_path(dir.path().join("ledger.db"));
        settings.set_backup_dir(dir.path().join("backups"));
        std::fs::create_dir_all(dir.path().join("backups")).expect("mkdir backups");
        AppState::open(&settings).await.expect("open")
    }

    async fn account(
        state: &AppState,
        name: &str,
        ty: bc_models::AccountType,
        parent: Option<&bc_models::AccountId>,
    ) -> bc_models::AccountId {
        state
            .accounts
            .create()
            .name(name)
            .account_type(ty)
            .maybe_parent_id(parent)
            .call()
            .await
            .expect(name)
    }

    fn aud(v: Decimal) -> bc_models::Amount {
        bc_models::Amount::new(v, bc_models::CommodityCode::new("AUD"))
    }

    async fn monthly_aud_budget(
        state: &AppState,
        on: &bc_models::AccountId,
        target: Decimal,
    ) -> bc_models::Budget {
        let (budget, _) = state
            .budgets
            .create()
            .account_id(on.clone())
            .effective_from(jiff::civil::date(2026, 1, 1))
            .target(aud(target))
            .period(bc_models::Period::Monthly)
            .rollover(bc_models::RolloverPolicy::ResetToZero)
            .intent(bc_models::BudgetIntent::Limit)
            .call()
            .await
            .expect("budget")
            .value;
        budget
    }

    /// A June transaction from `legs`: `(posting id, account, amount)`, `None` elided.
    async fn june_tx(
        state: &AppState,
        legs: Vec<(
            bc_models::PostingId,
            &bc_models::AccountId,
            Option<bc_models::Amount>,
        )>,
    ) {
        dated_tx(state, jiff::civil::date(2026, 6, 3), legs).await;
    }

    /// A transaction on `date` from `legs`, as [`june_tx`].
    async fn dated_tx(
        state: &AppState,
        date: jiff::civil::Date,
        legs: Vec<(
            bc_models::PostingId,
            &bc_models::AccountId,
            Option<bc_models::Amount>,
        )>,
    ) {
        let postings = legs
            .into_iter()
            .map(|(id, acct, amount)| {
                bc_models::Posting::builder()
                    .id(id)
                    .account_id(acct.clone())
                    .maybe_amount(amount)
                    .build()
            })
            .collect();
        state
            .transactions
            .create(
                bc_models::Transaction::builder()
                    .id(bc_models::TransactionId::new())
                    .date(date)
                    .description("Shop")
                    .postings(postings)
                    .reconciliation(bc_models::Reconciliation::Reconciled)
                    .created_at(jiff::Timestamp::now())
                    .build(),
            )
            .await
            .expect("tx");
    }

    async fn rows(state: &AppState, row_id: String) -> Vec<bc_api::BudgetRowTransaction> {
        let args = serde_json::from_value(serde_json::json!({
            "row_id": row_id,
            "period_type": { "type": "monthly" },
            "period_start": "2026-06-01",
            "filter": null,
        }))
        .expect("args");
        state
            .call::<bc_api::commands::GetBudgetRowTransactions>(args)
            .await
            .expect("rows")
            .value
    }

    #[tokio::test]
    async fn child_account_posting_is_counted() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let food = account(&state, "Food", bc_models::AccountType::Expense, None).await;
        let groceries = account(
            &state,
            "Groceries",
            bc_models::AccountType::Expense,
            Some(&food),
        )
        .await;
        let bank = account(&state, "Bank", bc_models::AccountType::Asset, None).await;
        let budget = monthly_aud_budget(&state, &food, dec!(200)).await;
        let grocery_leg = bc_models::PostingId::new();
        june_tx(
            &state,
            vec![
                (grocery_leg.clone(), &groceries, Some(aud(dec!(40)))),
                (bc_models::PostingId::new(), &bank, Some(aud(dec!(-40)))),
            ],
        )
        .await;

        let list = rows(&state, budget.id().to_string()).await;
        let row = list.first().expect("one transaction");
        assert_eq!(row.counted, vec![grocery_leg.to_string()]);
        assert_eq!(row.contribution, Some(bc_api::Amount::new(dec!(40), "AUD")));
        assert_eq!(row.unvalued, Vec::<bc_api::Amount>::new());
    }

    #[tokio::test]
    async fn multi_commodity_elided_leg_is_counted_once() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let food = account(&state, "Food", bc_models::AccountType::Expense, None).await;
        let bank = account(&state, "Bank", bc_models::AccountType::Asset, None).await;
        let budget = monthly_aud_budget(&state, &food, dec!(200)).await;
        let food_leg = bc_models::PostingId::new();
        june_tx(
            &state,
            vec![
                (bc_models::PostingId::new(), &bank, Some(aud(dec!(-40)))),
                (
                    bc_models::PostingId::new(),
                    &bank,
                    Some(bc_models::Amount::new(
                        dec!(-10),
                        bc_models::CommodityCode::new("USD"),
                    )),
                ),
                (food_leg.clone(), &food, None),
            ],
        )
        .await;

        let list = rows(&state, budget.id().to_string()).await;
        let row = list.first().expect("one transaction");
        assert_eq!(row.counted, vec![food_leg.to_string()]);
        assert_eq!(row.contribution, Some(bc_api::Amount::new(dec!(40), "AUD")));
        assert_eq!(row.unvalued, vec![bc_api::Amount::new(dec!(10), "USD")]);
    }

    /// Finds the node with `id` anywhere in `nodes`.
    fn find_node<'a>(
        nodes: &'a [bc_api::BudgetTreeNode],
        id: &str,
    ) -> Option<&'a bc_api::BudgetTreeNode> {
        nodes.iter().find_map(|n| {
            if n.id == id {
                Some(n)
            } else {
                find_node(&n.children, id)
            }
        })
    }

    #[tokio::test]
    async fn panel_contributions_sum_to_the_rows_actual() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let food = account(&state, "Food", bc_models::AccountType::Expense, None).await;
        let groceries = account(
            &state,
            "Groceries",
            bc_models::AccountType::Expense,
            Some(&food),
        )
        .await;
        let bank = account(&state, "Bank", bc_models::AccountType::Asset, None).await;
        let budget = monthly_aud_budget(&state, &food, dec!(200)).await;
        june_tx(
            &state,
            vec![
                (bc_models::PostingId::new(), &groceries, Some(aud(dec!(40)))),
                (bc_models::PostingId::new(), &bank, Some(aud(dec!(-40)))),
            ],
        )
        .await;
        june_tx(
            &state,
            vec![
                (bc_models::PostingId::new(), &bank, Some(aud(dec!(-35)))),
                (
                    bc_models::PostingId::new(),
                    &bank,
                    Some(bc_models::Amount::new(
                        dec!(-10),
                        bc_models::CommodityCode::new("USD"),
                    )),
                ),
                (bc_models::PostingId::new(), &food, None),
            ],
        )
        .await;

        let args = serde_json::from_value(serde_json::json!({
            "period_type": { "type": "monthly" },
            "period_start": "2026-06-01",
            "filter": null,
        }))
        .expect("args");
        let overview = state
            .call::<bc_api::commands::GetBudgetOverview>(args)
            .await
            .expect("overview")
            .value;
        let node = find_node(&overview.nodes, &budget.id().to_string()).expect("budget row");
        let figure = node.actual.clone().expect("actual");
        let actual = figure.single().expect("one currency");
        assert_eq!(actual, &bc_api::Amount::new(dec!(75), "AUD"));

        let list = rows(&state, budget.id().to_string()).await;
        let total: Decimal = list
            .iter()
            .filter_map(|r| r.contribution.as_ref())
            .map(|c| c.value)
            .sum();
        assert_eq!(total, actual.value);
        let panel_unvalued: Vec<bc_api::Amount> =
            list.iter().flat_map(|r| r.unvalued.clone()).collect();
        assert_eq!(panel_unvalued, vec![bc_api::Amount::new(dec!(10), "USD")]);
        assert_eq!(node.unvalued, panel_unvalued);
    }

    #[tokio::test]
    async fn unallocated_row_counts_only_its_own_postings() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let food = account(&state, "Food", bc_models::AccountType::Expense, None).await;
        let groceries = account(
            &state,
            "Groceries",
            bc_models::AccountType::Expense,
            Some(&food),
        )
        .await;
        let bank = account(&state, "Bank", bc_models::AccountType::Asset, None).await;
        let envelope = monthly_aud_budget(&state, &food, dec!(200)).await;
        monthly_aud_budget(&state, &groceries, dec!(100)).await;
        let food_leg = bc_models::PostingId::new();
        june_tx(
            &state,
            vec![
                (food_leg.clone(), &food, Some(aud(dec!(15)))),
                (bc_models::PostingId::new(), &groceries, Some(aud(dec!(25)))),
                (bc_models::PostingId::new(), &bank, Some(aud(dec!(-40)))),
            ],
        )
        .await;

        let list = rows(&state, format!("unalloc:{}", envelope.id())).await;
        let row = list.first().expect("one transaction");
        assert_eq!(row.counted, vec![food_leg.to_string()]);
        assert_eq!(row.contribution, Some(bc_api::Amount::new(dec!(15), "AUD")));
    }

    // MARK: Status windows

    /// A monthly budget from 15 January, with 10 AUD spent on the 5th of each
    /// month: `budget_status` counts from the 15th, the overview by calendar
    /// month.
    #[tokio::test]
    async fn status_uses_the_budgets_period_and_the_overview_the_calendar() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let food = account(&state, "Food", bc_models::AccountType::Expense, None).await;
        let bank = account(&state, "Bank", bc_models::AccountType::Asset, None).await;
        let create = serde_json::from_value(serde_json::json!({
            "account_id": food.to_string(),
            "effective_from": "2026-01-15",
            "name": null,
            "target": "310",
            "target_currency": "AUD",
            "intent": null,
            "period": { "type": "monthly" },
            "rollover": "reset_to_zero",
            "tag_filter": null,
        }))
        .expect("create args");
        state
            .call::<bc_api::commands::CreateBudget>(create)
            .await
            .expect("create");
        for (day, value) in [
            (jiff::civil::date(2026, 1, 5), dec!(10)),
            (jiff::civil::date(2026, 1, 20), dec!(20)),
            (jiff::civil::date(2026, 2, 5), dec!(40)),
        ] {
            dated_tx(
                &state,
                day,
                vec![
                    (bc_models::PostingId::new(), &food, Some(aud(value))),
                    (bc_models::PostingId::new(), &bank, None),
                ],
            )
            .await;
        }

        let statuses = state
            .call::<bc_api::commands::BudgetStatus>(bc_api::commands::BudgetStatusArgs {
                as_of: jiff::civil::date(2026, 1, 20),
            })
            .await
            .expect("status")
            .value;
        let row = statuses.first().expect("one row");
        let overview_args = serde_json::from_value(serde_json::json!({
            "period_type": { "type": "monthly" },
            "period_start": "2026-01-01",
            "filter": null,
        }))
        .expect("overview args");
        let overview = state
            .call::<bc_api::commands::GetBudgetOverview>(overview_args)
            .await
            .expect("overview")
            .value;
        let node = find_node(&overview.nodes, &row.budget.id).expect("budget row");

        assert_eq!(
            (row.window_start, row.window_end),
            (
                jiff::civil::date(2026, 1, 15),
                jiff::civil::date(2026, 2, 15)
            )
        );
        assert_eq!(
            (row.allocated, row.actuals, row.available),
            (dec!(310), dec!(60), dec!(250))
        );
        // 17 of the period's 31 days fall in January.
        assert_eq!(node.target, Some(bc_api::Amount::new(dec!(170), "AUD")));
        assert_eq!(
            node.actual,
            Some(bc_api::Amount::new(dec!(20), "AUD").into())
        );
    }

    // MARK: Amending

    /// A budget with revisions from 1 January and 1 March 2026.
    #[rstest]
    #[case::before_every_revision(jiff::civil::date(2025, 6, 1), 0)]
    #[case::under_the_first(jiff::civil::date(2026, 2, 1), 0)]
    #[case::under_the_second(jiff::civil::date(2026, 3, 1), 1)]
    #[tokio::test]
    async fn amend_changes_one_field_of_one_revision(#[case] as_of: Date, #[case] amended: usize) {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let food = account(&state, "Food", bc_models::AccountType::Expense, None).await;
        let tag = state
            .tags
            .create_path(&"trip".parse::<bc_models::TagPath>().expect("path"))
            .await
            .expect("tag");
        let (budget, _) = state
            .budgets
            .create()
            .account_id(food)
            .effective_from(jiff::civil::date(2026, 1, 1))
            .name("Food")
            .target(aud(dec!(7.50)))
            .target_expr("(30.00 / 4)")
            .period(bc_models::Period::Weekly)
            .rollover(bc_models::RolloverPolicy::CapAtTarget)
            .intent(bc_models::BudgetIntent::Goal)
            .tag_filter(tag)
            .call()
            .await
            .expect("budget")
            .value;
        state
            .budgets
            .revise(
                budget.id(),
                bc_models::BudgetRevision::builder()
                    .budget_id(budget.id().clone())
                    .effective_from(jiff::civil::date(2026, 3, 1))
                    .target(aud(dec!(9)))
                    .period(bc_models::Period::Monthly)
                    .rollover(bc_models::RolloverPolicy::ResetToZero)
                    .intent(bc_models::BudgetIntent::Limit)
                    .created_at(jiff::Timestamp::now())
                    .build(),
            )
            .await
            .expect("second revision");
        let all = bc_api::commands::ListBudgetRevisionsArgs {
            budget_id: budget.id().to_string(),
            display_start: jiff::civil::date(2026, 1, 1),
            display_end: jiff::civil::date(2027, 1, 1),
        };
        let mut expected = state
            .call::<bc_api::commands::ListBudgetRevisions>(all.clone())
            .await
            .expect("before")
            .value;

        let info = state
            .call::<bc_api::commands::AmendBudget>(bc_api::commands::AmendBudgetArgs {
                budget_id: budget.id().to_string(),
                as_of,
                patch: bc_api::BudgetPatch::builder()
                    .name(Some("Renamed".to_owned()))
                    .build(),
            })
            .await
            .expect("amend")
            .value;

        let revision = expected.get_mut(amended).expect("amended revision");
        revision.name = Some("Renamed".to_owned());
        assert_eq!(info.governing.map(|r| r.id), Some(revision.id.clone()));
        let after = state
            .call::<bc_api::commands::ListBudgetRevisions>(all)
            .await
            .expect("after")
            .value;
        assert_eq!(after, expected);
    }

    #[rstest]
    #[case::default_intent(serde_json::Value::Null)]
    #[case::given_intent(serde_json::json!("goal"))]
    #[tokio::test]
    async fn create_on_an_unknown_account_is_not_found(#[case] intent: serde_json::Value) {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let args = serde_json::from_value(serde_json::json!({
            "account_id": bc_models::AccountId::new().to_string(),
            "effective_from": "2026-01-01",
            "name": null,
            "target": null,
            "target_currency": null,
            "intent": intent,
            "period": { "type": "monthly" },
            "rollover": "reset_to_zero",
            "tag_filter": null,
        }))
        .expect("create args");

        let result = state.call::<bc_api::commands::CreateBudget>(args).await;

        assert!(
            matches!(result, Err(bc_api::BcError::NotFound(_))),
            "{result:?}"
        );
    }

    #[tokio::test]
    async fn row_transactions_name_an_archived_account_by_path() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let food = account(&state, "Food", bc_models::AccountType::Expense, None).await;
        let bank = account(&state, "Bank", bc_models::AccountType::Asset, None).await;
        let budget = monthly_aud_budget(&state, &food, dec!(200)).await;
        june_tx(
            &state,
            vec![
                (bc_models::PostingId::new(), &food, Some(aud(dec!(40)))),
                (bc_models::PostingId::new(), &bank, None),
            ],
        )
        .await;
        state
            .accounts
            .archive(&food, bc_core::Cascade::Reject)
            .await
            .expect("archive");

        let list = rows(&state, budget.id().to_string()).await;

        let names: Vec<&str> = list
            .iter()
            .flat_map(|r| &r.transaction.postings)
            .map(|p| p.account.name.as_str())
            .collect();
        assert_eq!(names, ["Food", "Bank"]);
    }

    // MARK: Period round trip

    /// A revision edit that changes only the name keeps the stored period.
    #[rstest]
    #[case::fortnightly(bc_models::Period::Fortnightly { anchor: jiff::civil::date(2026, 3, 2) })]
    #[case::fy_january(bc_models::Period::FinancialYear { start_month: 1, start_day: 1 })]
    #[case::fq(bc_models::Period::FinancialQuarter { start_month: 4, start_day: 6 })]
    #[case::custom(bc_models::Period::Custom { days: Some(10), weeks: None, months: None })]
    #[tokio::test]
    async fn revise_preserves_period(#[case] period: bc_models::Period) {
        let dir = TempDir::new().expect("tempdir");
        let state = open_state(&dir).await;
        let food = account(&state, "Food", bc_models::AccountType::Expense, None).await;

        let create = serde_json::from_value(serde_json::json!({
            "account_id": food.to_string(),
            "effective_from": "2026-01-01",
            "name": "original",
            "target": "100",
            "target_currency": "AUD",
            "intent": null,
            "period": period,
            "rollover": "reset_to_zero",
            "tag_filter": null,
        }))
        .expect("create args");
        state
            .call::<bc_api::commands::CreateBudget>(create)
            .await
            .expect("create");
        let budgets = state.budgets.list().await.expect("list");
        let budget_id = budgets.first().expect("one budget").id().to_string();

        let revise = serde_json::from_value(serde_json::json!({
            "budget_id": budget_id,
            "revision_id": null,
            "effective_from": "2026-02-01",
            "name": "renamed",
            "target": "100",
            "target_currency": "AUD",
            "intent": null,
            "rollover": "reset_to_zero",
            "period": period,
            "tag_filter": null,
        }))
        .expect("revise args");
        state
            .call::<bc_api::commands::ReviseBudget>(revise)
            .await
            .expect("revise");

        let list = serde_json::from_value(serde_json::json!({
            "budget_id": budget_id,
            "display_start": "2026-01-01",
            "display_end": "2026-12-31",
        }))
        .expect("list args");
        let views = state
            .call::<bc_api::commands::ListBudgetRevisions>(list)
            .await
            .expect("revisions")
            .value;
        assert_eq!(views.len(), 2);
        for view in &views {
            assert_eq!(view.period, period);
        }
    }

    #[tokio::test]
    async fn a_revision_that_flips_the_target_sign_warns() {
        let dir = TempDir::new().expect("tempdir");
        let state = open_state(&dir).await;
        let food = account(&state, "Food", bc_models::AccountType::Expense, None).await;
        let budget = monthly_aud_budget(&state, &food, dec!(100)).await;

        let revise = serde_json::from_value(serde_json::json!({
            "budget_id": budget.id().to_string(),
            "revision_id": null,
            "effective_from": "2027-01-01",
            "name": null,
            "target": "-100",
            "target_currency": "AUD",
            "intent": null,
            "rollover": "reset_to_zero",
            "period": { "type": "monthly" },
            "tag_filter": null,
        }))
        .expect("revise args");
        let revised = state
            .call::<bc_api::commands::ReviseBudget>(revise)
            .await
            .expect("revise");

        let kinds: Vec<_> = revised.warnings.iter().map(|w| w.kind).collect();
        assert_eq!(kinds, vec![bc_api::WarningKind::BudgetSignFlip]);
    }

    /// One line per tree row, then one per native sub-row: label, figures,
    /// verdict and the mixed flag. Ids are left out, as they are random.
    #[expect(
        clippy::use_debug,
        reason = "enum Debug names are the stable text the snapshot pins"
    )]
    fn render_overview(nodes: &[bc_api::BudgetTreeNode], depth: usize, out: &mut String) {
        for n in nodes {
            writeln!(
                out,
                "{}{} [{:?}] actual={} target={} verdict={:?} mixed={}",
                "  ".repeat(depth),
                n.label,
                n.kind,
                n.actual.as_ref().map_or_else(
                    || "-".to_owned(),
                    |f| {
                        f.amounts()
                            .iter()
                            .map(|a| show(Some(a)))
                            .collect::<Vec<_>>()
                            .join(" · ")
                    }
                ),
                show(n.target.as_ref()),
                n.verdict,
                n.mixed,
            )
            .expect("write to string");
            render_overview(&n.children, depth.saturating_add(1), out);
        }
    }

    /// An amount as `120 AUD`, or `-` when absent.
    fn show(amount: Option<&bc_api::Amount>) -> String {
        amount.map_or_else(
            || "-".to_owned(),
            |a| format!("{} {}", a.value.normalize(), a.currency_code),
        )
    }

    /// The first quarter of a budget that targets 200 AUD in January and
    /// 150 USD from February, through the overview and native-period
    /// commands.
    #[tokio::test]
    #[expect(
        clippy::use_debug,
        reason = "enum Debug names are the stable text the snapshot pins"
    )]
    async fn budget_tree_across_commodity_change() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let groceries = account(&state, "Groceries", bc_models::AccountType::Expense, None).await;
        let bank = account(&state, "Bank", bc_models::AccountType::Asset, None).await;
        let budget = monthly_aud_budget(&state, &groceries, dec!(200)).await;
        let usd = |v: Decimal| bc_models::Amount::new(v, bc_models::CommodityCode::new("USD"));
        state
            .budgets
            .revise(
                budget.id(),
                bc_models::BudgetRevision::builder()
                    .budget_id(budget.id().clone())
                    .effective_from(jiff::civil::date(2026, 2, 1))
                    .target(usd(dec!(150)))
                    .period(bc_models::Period::Monthly)
                    .rollover(bc_models::RolloverPolicy::ResetToZero)
                    .intent(bc_models::BudgetIntent::Limit)
                    .created_at(jiff::Timestamp::now())
                    .build(),
            )
            .await
            .expect("revise to USD");
        for (date, amount) in [
            (jiff::civil::date(2026, 1, 15), aud(dec!(120))),
            (jiff::civil::date(2026, 2, 10), usd(dec!(90))),
        ] {
            let offset = bc_models::Amount::new(
                Decimal::ZERO.saturating_sub(amount.value()),
                amount.commodity().clone(),
            );
            dated_tx(
                &state,
                date,
                vec![
                    (bc_models::PostingId::new(), &groceries, Some(amount)),
                    (bc_models::PostingId::new(), &bank, Some(offset)),
                ],
            )
            .await;
        }

        let overview_args = serde_json::from_value(serde_json::json!({
            "period_type": { "type": "quarterly" },
            "period_start": "2026-01-01",
            "filter": null,
        }))
        .expect("overview args");
        let overview = state
            .call::<bc_api::commands::GetBudgetOverview>(overview_args)
            .await
            .expect("overview")
            .value;
        let native_args = serde_json::from_value(serde_json::json!({
            "budget_id": budget.id().to_string(),
            "display_start": "2026-01-01",
            "display_end": "2026-04-01",
            "filter": null,
        }))
        .expect("native args");
        let native = state
            .call::<bc_api::commands::GetNativePeriods>(native_args)
            .await
            .expect("native")
            .value;

        let mut out = String::new();
        render_overview(&overview.nodes, 0, &mut out);
        writeln!(
            out,
            "summary red={} warn={} green={}",
            overview.summary.red, overview.summary.warn, overview.summary.green
        )
        .expect("write to string");
        for r in &native {
            writeln!(
                out,
                "native {} target={} spent={} verdict={:?}",
                r.label,
                show(r.effective_target.as_ref()),
                show(r.spent.as_ref()),
                r.verdict,
            )
            .expect("write to string");
        }
        insta::assert_snapshot!(out);
    }
}
