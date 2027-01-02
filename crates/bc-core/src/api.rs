//! Conversions from bc-core types into bc-api DTOs.
//!
//! This module is gated behind the `api` feature and hosts the
//! `impl From<bc_core::…> for bc_api::…` conversions plus named constructors
//! that translate core domain and projection types into their serialisable API
//! counterparts. Because the source types are local to this crate, these impls
//! are permitted by the orphan rule even though the destination DTOs live in
//! `bc-api`.
//!
//! Single-argument, infallible conversions use plain `impl From<&Source> for
//! bc_api::Dto` blocks, which the orphan rule permits because the source type
//! is local to this crate. Conversions that genuinely need more than one
//! argument (`bc_api::AuditEntry::from_event`,
//! `bc_api::NativePeriodRow::from_native`, `bc_api::AccountNode::from_model`,
//! `bc_api::AccountDetail::from_model`,
//! `bc_api::Transaction::from_model_with_accounts`,
//! `bc_api::ImportPreview::from_plan`, `bc_api::ImportResult::from_outcome`,
//! `bc_api::ImportBatchInfo::from_batch`,
//! `bc_api::ReportDocument::from_document`) cannot be expressed as `From`, so
//! they are exposed as extension traits instead; callers bring the trait into
//! scope to use the named constructor.
//!
//! Domain-walking presentation helpers (account-path building, tag resolution)
//! live here rather than in `bc-api`, so that crate stays a thin serde contract
//! carrying only basic scalar/enum/`Commodity` conversions behind its `models`
//! feature.

mod import;

use bc_query::Catalog as _;
use bc_query::catalog::MetaType as QueryType;
use bc_query::catalog::PathEntry;
pub use import::ImportBatchInfoExt;
pub use import::ImportPreviewExt;
pub use import::ImportResultExt;

use crate::BudgetTreeItem;
use crate::Event;
use crate::NativePeriodStatus;
use crate::Warning;
use crate::budget_tree::BudgetTreeSummary;
use crate::metadata::registry::entry_noun;
pub use crate::report_plugin::api::ReportDocumentExt;
use crate::search::DbCatalog;
use crate::search::TransactionQuery;

// MARK: Error mapping

/// Maps a [`crate::BcError`] to its API [`bc_api::BcError`] counterpart.
///
/// User-facing validation failures (`InvalidInput`, `BadData`, the account/tag
/// rule violations, marker conflicts, tag- and commodity-in-use errors, blank
/// commodity codes, and merge precondition failures) surface as
/// [`bc_api::BcError::Validation`] so the UI can render a friendly message;
/// `NotFound` maps to [`bc_api::BcError::NotFound`]; the account-state errors
/// each map to the variant of the same name; `Query` maps to
/// [`bc_api::BcError::Query`] with each error diagnostic's span; everything
/// genuinely internal (database, IO, serialisation) becomes
/// [`bc_api::BcError::Internal`].
///
/// `Conflict`, `AccountConflict` and `DiscardBlocked` map to
/// [`bc_api::BcError::Conflict`]. A blocked discard carries only its message;
/// the structured dependants come from a discard preview.
///
/// `NotFound` and the account-state errors carry only their ID — not the full
/// `Display` string — because the API variant prepends its own text.
impl From<&crate::BcError> for bc_api::BcError {
    fn from(e: &crate::BcError) -> Self {
        use crate::BcError as Core;

        match e {
            Core::NotFound(id) => bc_api::BcError::NotFound(id.clone()),
            Core::AlreadyArchived(id) => bc_api::BcError::AlreadyArchived(id.to_string()),
            Core::AlreadyClosed(id) => bc_api::BcError::AlreadyClosed(id.to_string()),
            Core::NotArchived(id) => bc_api::BcError::NotArchived(id.to_string()),
            Core::NotClosed(id) => bc_api::BcError::NotClosed(id.to_string()),
            Core::InvalidInput(_)
            | Core::BadData(_)
            | Core::InvalidAccountType { .. }
            | Core::TagInUse(_)
            | Core::MarkerConflict { .. }
            | Core::CommodityInUse(_)
            | Core::EmptyCommodityCode
            | Core::NotMergeable { .. }
            | Core::NotMerged(_)
            | Core::NotUnmergeable { .. } => bc_api::BcError::Validation(e.to_string()),
            Core::Query(diagnostics) => bc_api::BcError::Query(
                diagnostics
                    .iter()
                    .map(|d| bc_api::QueryProblem::new(d.message.clone(), d.span.start, d.span.end))
                    .collect(),
            ),
            Core::Conflict(_) | Core::AccountConflict(_) | Core::DiscardBlocked { .. } => {
                bc_api::BcError::Conflict(e.to_string())
            }
            Core::DatabaseInUse(_)
            | Core::Io(_)
            | Core::Database(_)
            | Core::Serialisation(_)
            | Core::Migration(_) => bc_api::BcError::Internal(e.to_string()),
        }
    }
}

impl From<crate::BcError> for bc_api::BcError {
    fn from(e: crate::BcError) -> Self {
        Self::from(&e)
    }
}

// MARK: Export

impl From<bc_api::ExportLevel> for crate::ExportLevel {
    fn from(level: bc_api::ExportLevel) -> Self {
        match level {
            bc_api::ExportLevel::Working => Self::Working,
            bc_api::ExportLevel::Archive => Self::Archive,
        }
    }
}

// MARK: Metadata keys

impl From<&crate::MetaKeyUsage> for bc_api::MetadataUsage {
    fn from(usage: &crate::MetaKeyUsage) -> Self {
        Self::new(usage.transactions(), usage.postings())
    }
}

impl From<&crate::MetaKeyUsage> for bc_api::MetadataKeyUsage {
    fn from(usage: &crate::MetaKeyUsage) -> Self {
        Self::builder()
            .key(usage.key().to_string())
            .ty(usage.def().ty().into())
            .created_at(*usage.def().created_at())
            .usage(usage.into())
            .mismatched(usage.mismatched())
            .build()
    }
}

impl From<crate::Retyped> for bc_api::RetypeCounts {
    fn from(report: crate::Retyped) -> Self {
        Self::new(report.from.into(), report.refitted, report.mismatched)
    }
}

// MARK: Audit entries

/// Extension trait building a [`bc_api::AuditEntry`] from a core [`Event`].
pub trait AuditEntryExt {
    /// Maps a core [`Event`] recorded at `ts` to a UI audit entry.
    ///
    /// # Arguments
    ///
    /// * `ts` - When the event was recorded.
    /// * `event` - The core event to describe.
    /// * `account_names` - Resolved account names keyed by account ID, used to
    ///   render human-readable account references (e.g. for
    ///   [`Event::TransactionSourceAttached`]) instead of raw internal IDs.
    ///   Account IDs absent from this map render as `"unknown account"`.
    ///
    /// # Returns
    ///
    /// A [`bc_api::AuditEntry`] with a short kind tag and a human-readable
    /// message.
    #[must_use = "returns the UI audit entry for `event`; nothing is logged"]
    fn from_event(
        ts: jiff::Timestamp,
        event: &Event,
        account_names: &std::collections::HashMap<bc_models::AccountId, String>,
    ) -> Self;
}

impl AuditEntryExt for bc_api::AuditEntry {
    #[inline]
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "Event is #[non_exhaustive]; catch-all arm required for exhaustiveness against future variants"
    )]
    #[expect(
        clippy::too_many_lines,
        reason = "one match arm per event variant; splitting it would scatter the audit vocabulary"
    )]
    fn from_event(
        ts: jiff::Timestamp,
        event: &Event,
        account_names: &std::collections::HashMap<bc_models::AccountId, String>,
    ) -> Self {
        let (kind, message): (&str, String) = match event {
            Event::TransactionCreated { .. } => ("create", "transaction created".to_owned()),
            Event::TransactionDeleted {
                kept_provenance, ..
            } => (
                "delete",
                if *kept_provenance {
                    "transaction deleted; a re-import skips its statement rows".to_owned()
                } else {
                    "transaction deleted".to_owned()
                },
            ),
            Event::TransactionReversed { reversal_id, .. } => {
                ("reverse", format!("reversed by {reversal_id}"))
            }
            Event::TransactionDateChanged { to, .. } => ("date", format!("date → {to}")),
            Event::TransactionDescriptionChanged { .. } => {
                ("desc", "description changed".to_owned())
            }
            Event::TransactionTagsChanged { added, removed, .. } => {
                ("tags", format!("tags +{} -{}", added.len(), removed.len()))
            }
            Event::TransactionMetadataChanged { before, after, .. } => (
                "meta",
                format!("metadata {} → {} entries", before.len(), after.len()),
            ),
            Event::TransactionReconciled { from, to, .. } => {
                ("reconcile", format!("reconciliation {from:?} → {to:?}"))
            }
            Event::PostingRecategorised { to_account, .. } => {
                ("recat", format!("recategorised → {to_account}"))
            }
            Event::PostingAmountChanged { .. } => ("amount", "amount changed".to_owned()),
            Event::PostingMetadataChanged { before, after, .. } => (
                "meta",
                format!(
                    "posting metadata {} → {} entries",
                    before.len(),
                    after.len()
                ),
            ),
            Event::PostingTagsChanged { added, removed, .. } => (
                "tags",
                format!("posting tags +{} -{}", added.len(), removed.len()),
            ),
            // The four registry events aggregate on the metadata key, and
            // `TransactionService::audit_trail` selects on a transaction id, so
            // no query returns one today. The copy exists so the first reader
            // of a key's history finds a sentence rather than a variant name.
            Event::MetadataKeyRegistered { key, ty } => (
                "key",
                format!(
                    "metadata key '{key}' registered as {}",
                    bc_api::MetaTypeDto::from(*ty).label()
                ),
            ),
            Event::MetadataKeyRetyped { key, from, to } => (
                "key",
                format!(
                    "metadata key '{key}' retyped {} → {}",
                    bc_api::MetaTypeDto::from(*from).label(),
                    bc_api::MetaTypeDto::from(*to).label()
                ),
            ),
            Event::MetadataKeyRenamed { from, to } => {
                ("key", format!("metadata key '{from}' renamed to '{to}'"))
            }
            Event::MetadataKeyDeleted { key, ty, entries } => (
                "key",
                format!(
                    "metadata key '{key}' ({}) deleted with {entries} {}",
                    bc_api::MetaTypeDto::from(*ty).label(),
                    entry_noun(*entries)
                ),
            ),
            Event::PostingSpreadChanged { to, .. } => (
                "spread",
                match to {
                    Some((from, until)) => format!("spread {from}..{until}"),
                    None => "spread cleared".to_owned(),
                },
            ),
            Event::PostingAnnotationChanged {
                price_from,
                price_to,
                cost_from,
                cost_to,
                ..
            } => (
                "annotation",
                annotation_message(
                    price_from.as_ref(),
                    price_to.as_ref(),
                    cost_from.as_ref(),
                    cost_to.as_ref(),
                ),
            ),
            Event::PostingAdded { account, .. } => ("split", format!("+leg {account}")),
            Event::PostingRemoved { .. } => ("split", "removed leg".to_owned()),
            Event::TransactionSourceAttached {
                account_id,
                narration,
                ..
            } => {
                let name = account_names
                    .get(account_id)
                    .map_or("unknown account", String::as_str);
                ("import", format!("imported from {name}: {narration}"))
            }
            Event::TransactionSourceDetached { .. } => ("import", "source removed".to_owned()),
            Event::ImportBatchDiscarded {
                removed_postings,
                removed_transactions,
                removed_accounts,
                reverted_fields,
                reverted_edits,
                kept_edits,
                kept_added_postings,
                restored_transactions,
                ..
            } => {
                let mut parts = vec![format!(
                    "{removed_postings} postings, {removed_transactions} transactions removed"
                )];
                if *removed_accounts > 0 {
                    parts.push(format!("{removed_accounts} accounts removed"));
                }
                if *reverted_fields > 0 {
                    parts.push(format!("{reverted_fields} account fields cleared"));
                }
                if *reverted_edits > 0 {
                    parts.push(format!("{reverted_edits} edits reverted"));
                }
                if *kept_edits > 0 {
                    parts.push(format!("{kept_edits} edits kept"));
                }
                if *kept_added_postings > 0 {
                    parts.push(format!("{kept_added_postings} added postings kept"));
                }
                if *restored_transactions > 0 {
                    parts.push(format!("{restored_transactions} transactions restored"));
                }
                ("import", format!("import discarded: {}", parts.join("; ")))
            }
            other => {
                let k = other.kind();
                (k, k.to_owned())
            }
        };
        bc_api::AuditEntry::new(ts, kind.to_owned(), message)
    }
}

/// Renders a [`Event::PostingAnnotationChanged`] for the audit log: each
/// half that changed, in Beancount form (`price @ 1.50 AUD`, `cost {105
/// AUD}`), or `cleared` for a half that was removed.
fn annotation_message(
    price_from: Option<&bc_models::Quote>,
    price_to: Option<&bc_models::Quote>,
    cost_from: Option<&bc_models::Cost>,
    cost_to: Option<&bc_models::Cost>,
) -> String {
    let mut parts = Vec::with_capacity(2);
    if price_from != price_to {
        parts.push(match price_to {
            Some(q) => format!("price {}", render_quote(q, "@", "@@")),
            None => "price cleared".to_owned(),
        });
    }
    if cost_from != cost_to {
        parts.push(match cost_to {
            Some(c) => format!("cost {}", render_cost(c)),
            None => "cost cleared".to_owned(),
        });
    }
    if parts.is_empty() {
        return "price or cost changed".to_owned();
    }
    parts.join(", ")
}

/// Renders a quote as `<marker> <value> <commodity>`, choosing `per_unit` or
/// `total` as the marker by the quote's form.
fn render_quote(quote: &bc_models::Quote, per_unit: &str, total: &str) -> String {
    let marker = if quote.is_total() { total } else { per_unit };
    let amount = quote.amount();
    format!("{marker} {} {}", amount.value(), amount.commodity())
}

/// Renders a cost basis as a Beancount cost block: `{105 AUD, 2024-03-01,
/// "lot-a"}`, doubled braces for a total.
fn render_cost(cost: &bc_models::Cost) -> String {
    let basis = cost.basis();
    let amount = basis.amount();
    let mut parts = vec![format!("{} {}", amount.value(), amount.commodity())];
    if let Some(date) = cost.date() {
        parts.push(date.to_string());
    }
    if let Some(label) = cost.label() {
        parts.push(format!("\"{label}\""));
    }
    let inner = parts.join(", ");
    if basis.is_total() {
        format!("{{{{{inner}}}}}")
    } else {
        format!("{{{inner}}}")
    }
}

// MARK: Budget tree

impl From<crate::RowKind> for bc_api::RowKind {
    #[inline]
    fn from(kind: crate::RowKind) -> Self {
        match kind {
            crate::RowKind::Budget => Self::Budget,
            crate::RowKind::Account => Self::Account,
            crate::RowKind::Unallocated => Self::Unallocated,
            crate::RowKind::Unbudgeted => Self::Unbudgeted,
        }
    }
}

/// Converts a [`BudgetTreeItem`] (and its children, recursively) into a
/// [`bc_api::BudgetTreeNode`].
impl From<&BudgetTreeItem> for bc_api::BudgetTreeNode {
    fn from(item: &BudgetTreeItem) -> Self {
        budget_tree_node_recursive(item)
    }
}

/// Recursive implementation of the `From<&BudgetTreeItem>` conversion above.
fn budget_tree_node_recursive(item: &BudgetTreeItem) -> bc_api::BudgetTreeNode {
    let gov = item.governing.as_ref();
    let native_period_label = gov.map_or_else(|| "period".to_owned(), |r| r.period().label());
    let default_intent = bc_models::BudgetIntent::default_for(item.account.account_type());

    bc_api::BudgetTreeNode::builder()
        .id(item.id.clone())
        .kind(item.kind.into())
        .account_id(item.account.id().to_string())
        .label(item.label.clone())
        .maybe_tag_filter(
            item.tag_filter
                .as_ref()
                .map(|(id, path)| bc_api::TagInfo::new(id.to_string(), path.clone())),
        )
        .maybe_actual(item.actual.as_ref().map(figure_to_api))
        .maybe_target(item.target.as_ref().map(bc_api::Amount::from))
        .maybe_target_expr(gov.and_then(|r| r.target_expr()).map(ToOwned::to_owned))
        .maybe_intent(item.intent.map(Into::into))
        .default_intent(default_intent.into())
        .claimed(item.claimed)
        .unallocated(item.unallocated)
        .unbudgeted(item.unbudgeted)
        .maybe_verdict(item.verdict.map(Into::into))
        .maybe_worst_descendant(item.worst_descendant.map(Into::into))
        .mixed(item.mixed)
        .double_counted(item.double_counted)
        .over_allocated(item.over_allocated)
        .sign_flip(item.sign_flip)
        .native_period_label(native_period_label)
        .has_mixed_period(item.has_mixed_period)
        .children(
            item.children
                .iter()
                .map(budget_tree_node_recursive)
                .collect(),
        )
        .unvalued(balances_to_amounts(&item.unvalued))
        .build()
}

/// Carries a core [`crate::Figure`] across amount for amount.
///
/// Both figure types hold the same invariant, so the checked constructor
/// rejecting a core figure means the two have drifted apart: a bug, not
/// data to repair.
#[expect(
    clippy::expect_used,
    reason = "a core figure always satisfies the API invariant; a failure is a bug that must surface"
)]
fn figure_to_api(figure: &crate::Figure) -> bc_api::Figure {
    let amounts: Vec<bc_api::Amount> = figure.amounts().iter().map(bc_api::Amount::from).collect();
    bc_api::Figure::try_from(amounts).expect("a core figure upholds the API figure invariant")
}

/// Lists a [`bc_models::Balances`] as API amounts, one per commodity in
/// first-seen order.
///
/// # Arguments
///
/// * `balances` - The balances to list.
///
/// # Returns
///
/// The amounts, empty for empty balances.
#[must_use = "returns the amounts and leaves `balances` as it was"]
#[inline]
pub fn balances_to_amounts(balances: &bc_models::Balances) -> Vec<bc_api::Amount> {
    balances
        .iter()
        .map(|(code, value)| bc_api::Amount::new(value, code))
        .collect()
}

// MARK: Reports

impl From<&crate::Valuation> for bc_api::HoldingValuation {
    fn from(valuation: &crate::Valuation) -> Self {
        match valuation {
            crate::Valuation::Native => Self::Native,
            crate::Valuation::Converted(amount) => Self::Converted {
                amount: amount.into(),
            },
            crate::Valuation::Unvalued => Self::Unvalued,
        }
    }
}

// MARK: Budget summary

/// Builds the API budget summary header from a core tree summary, naming each
/// unbudgeted type root by its account name.
impl From<&BudgetTreeSummary> for bc_api::BudgetSummary {
    fn from(summary: &BudgetTreeSummary) -> Self {
        bc_api::BudgetSummary::builder()
            .red(summary.red)
            .warn(summary.warn)
            .green(summary.green)
            .unbudgeted(
                summary
                    .unbudgeted
                    .iter()
                    .map(|(_, name, total)| (name.clone(), bc_api::Amount::from(total)))
                    .collect(),
            )
            .has_unvalued(summary.has_unvalued)
            .build()
    }
}

/// Builds the API budget overview from a core overview.
impl From<&crate::BudgetOverview> for bc_api::BudgetOverview {
    fn from(overview: &crate::BudgetOverview) -> Self {
        bc_api::BudgetOverview::builder()
            .summary(bc_api::BudgetSummary::from(&overview.summary))
            .nodes(
                overview
                    .nodes
                    .iter()
                    .map(bc_api::BudgetTreeNode::from)
                    .collect(),
            )
            .maybe_elapsed_fraction(overview.elapsed_fraction)
            .build()
    }
}

// MARK: Native periods

/// Extension trait building a [`bc_api::NativePeriodRow`] from a core
/// [`NativePeriodStatus`].
pub trait NativePeriodRowExt {
    /// Builds a native period sub-row from a core status and an
    /// already-resolved display `label`.
    ///
    /// # Arguments
    ///
    /// * `status` - The core native period overlap status.
    /// * `label` - The human-readable label for the row.
    ///
    /// # Returns
    ///
    /// The equivalent API native period row, its amounts in the status's
    /// commodity. Without a commodity the row has no target and no spend.
    #[must_use = "returns the DTO period row built from `status`"]
    fn from_native(status: &NativePeriodStatus, label: impl Into<String>) -> Self;
}

impl NativePeriodRowExt for bc_api::NativePeriodRow {
    #[inline]
    fn from_native(status: &NativePeriodStatus, label: impl Into<String>) -> Self {
        let in_commodity = |value| {
            status
                .commodity
                .as_ref()
                .map(|c| bc_api::Amount::new(value, c.as_str()))
        };
        bc_api::NativePeriodRow::new(
            label,
            status.overlap.native_start,
            status.effective_target.and_then(in_commodity),
            in_commodity(status.actuals),
            balances_to_amounts(&status.unvalued),
            status.verdict.map(bc_api::Verdict::from),
        )
    }
}

// MARK: Account path helpers

/// Builds a display path for an account by walking up the parent chain.
///
/// Returns a `" :: "`-separated path from the root ancestor down to the account
/// (e.g. `"Assets :: Smart Access"`). Falls back to `account_id` if the account
/// is not present in the map.
///
/// # Arguments
///
/// * `account_id` - ID string of the account to resolve.
/// * `account_map` - Map from ID string to account reference.
fn build_account_path(
    account_id: &str,
    account_map: &std::collections::HashMap<String, &bc_models::Account>,
) -> String {
    let parts = account_path_segments(account_id, account_map);
    if parts.is_empty() {
        account_id.to_owned()
    } else {
        display_path(&parts)
    }
}

/// Joins the segments of a path, root first, into a `" :: "` display path.
///
/// # Arguments
///
/// * `segments` - The names from the root down.
pub(crate) fn display_path(segments: &[&str]) -> String {
    segments.join(" :: ")
}

/// Returns the account names from the root ancestor down to `account_id`.
///
/// Stops at the first ancestor absent from `account_map`, and on a cycle.
/// Empty when `account_id` itself is absent.
///
/// # Arguments
///
/// * `account_id` - ID string of the account to resolve.
/// * `account_map` - Map from ID string to account reference.
fn account_path_segments<'a>(
    account_id: &str,
    account_map: &std::collections::HashMap<String, &'a bc_models::Account>,
) -> Vec<&'a str> {
    let mut parts = Vec::new();
    let mut current = account_id.to_owned();
    let mut visited = std::collections::HashSet::new();

    loop {
        if !visited.insert(current.clone()) {
            break;
        }
        let Some(account) = account_map.get(&current) else {
            break;
        };
        parts.push(account.name());
        match account.parent_id() {
            Some(parent) => current = parent.to_string(),
            None => break,
        }
    }

    parts.reverse();
    parts
}

/// Builds [`bc_api::AccountRef`]s named by `" :: "` display path, indexing the
/// accounts once.
#[derive(Debug)]
pub struct AccountRefs<'a> {
    /// Every account, by ID string.
    map: std::collections::HashMap<String, &'a bc_models::Account>,
}

impl<'a> AccountRefs<'a> {
    /// Indexes `accounts`, so each parent chain resolves.
    ///
    /// # Arguments
    ///
    /// * `accounts` - Every account a reference may name or pass through.
    ///
    /// # Returns
    ///
    /// An index over `accounts`.
    #[must_use = "constructs an account index over `accounts`"]
    #[inline]
    pub fn new(accounts: &'a [bc_models::Account]) -> Self {
        Self {
            map: accounts.iter().map(|a| (a.id().to_string(), a)).collect(),
        }
    }

    /// Returns a reference to the account `id`.
    ///
    /// The name falls back to the ID when the index does not hold `id`.
    ///
    /// # Arguments
    ///
    /// * `id` - The account to refer to.
    ///
    /// # Returns
    ///
    /// The reference, named by its `" :: "` display path.
    #[must_use = "returns a reference naming the account by path, or by ID"]
    #[inline]
    pub fn get(&self, id: &bc_models::AccountId) -> bc_api::AccountRef {
        let key = id.to_string();
        let path = build_account_path(&key, &self.map);
        bc_api::AccountRef::new(key, path)
    }
}

/// Resolves tag IDs to [`bc_api::TagInfo`]s, dropping any ID absent from
/// `forest`. Order is preserved; duplicate IDs are removed.
///
/// # Arguments
///
/// * `forest` - The loaded tag hierarchy.
/// * `ids` - The tag IDs to resolve.
fn resolve_tags(forest: &bc_models::TagForest, ids: &[bc_models::TagId]) -> Vec<bc_api::TagInfo> {
    let mut seen = std::collections::HashSet::new();
    ids.iter()
        .filter(|id| seen.insert(*id))
        .filter_map(|id| {
            forest
                .path_of(id)
                .map(|p| bc_api::TagInfo::new(id.to_string(), p.to_string()))
        })
        .collect()
}

// MARK: Account nodes

/// Extension trait building a [`bc_api::AccountNode`] from a domain account.
pub trait AccountNodeExt {
    /// Builds an [`bc_api::AccountNode`] from a domain account with a
    /// pre-computed balance, resolving tag IDs to display paths via `forest`.
    ///
    /// The balance is supplied by the caller (typically fetched in a separate
    /// batch query) rather than computed here.
    ///
    /// # Arguments
    ///
    /// * `account` - The account to convert.
    /// * `forest` - The loaded tag hierarchy used to resolve account tag IDs to paths.
    /// * `balance` - The pre-computed balance for this account.
    ///
    /// # Returns
    ///
    /// The equivalent API account node.
    #[must_use = "returns the DTO account node built from `account`"]
    fn from_model(
        account: &bc_models::Account,
        forest: &bc_models::TagForest,
        balance: Option<bc_api::Amount>,
    ) -> Self;
}

impl AccountNodeExt for bc_api::AccountNode {
    #[inline]
    fn from_model(
        account: &bc_models::Account,
        forest: &bc_models::TagForest,
        balance: Option<bc_api::Amount>,
    ) -> Self {
        Self::new(
            account.id().to_string(),
            account.name(),
            None::<&str>,
            balance,
            account.parent_id().map(ToString::to_string),
            account.account_type().into(),
            resolve_tags(forest, account.tag_ids()),
            account.opened_on(),
            account.closed_on(),
        )
    }
}

// MARK: Account details

/// Sort key for the fixed type order of the account tree's top level.
///
/// # Arguments
///
/// * `ty` - The account type.
const fn type_rank(ty: bc_models::AccountType) -> u8 {
    match ty {
        bc_models::AccountType::Asset => 0,
        bc_models::AccountType::Liability => 1,
        bc_models::AccountType::Equity => 2,
        bc_models::AccountType::Income => 3,
        bc_models::AccountType::Expense => 4,
        _ => 5,
    }
}

/// Orders accounts as the sidebar tree shows them.
///
/// Roots come by type (asset, liability, equity, income, expense), then by
/// name; each is followed depth-first by its children, by name. An account
/// unreachable from a root (a cycle, or a parent absent from `accounts`)
/// follows the tree, by name, so none is dropped.
///
/// # Arguments
///
/// * `accounts` - Every account to order.
///
/// # Returns
///
/// The same accounts, each once, in tree order.
#[must_use = "returns the accounts reordered as a tree; the input is unchanged"]
#[inline]
pub fn accounts_in_tree_order(accounts: &[bc_models::Account]) -> Vec<&bc_models::Account> {
    let mut children: std::collections::HashMap<&bc_models::AccountId, Vec<&bc_models::Account>> =
        std::collections::HashMap::new();
    let mut roots = Vec::new();
    for account in accounts {
        match account.parent_id() {
            Some(parent) => children.entry(parent).or_default().push(account),
            None => roots.push(account),
        }
    }
    roots.sort_by(|a, b| {
        type_rank(a.account_type())
            .cmp(&type_rank(b.account_type()))
            .then_with(|| a.name().cmp(b.name()))
    });

    let mut out = Vec::with_capacity(accounts.len());
    let mut seen = std::collections::HashSet::new();
    let mut stack: Vec<&bc_models::Account> = roots.into_iter().rev().collect();
    while let Some(account) = stack.pop() {
        if !seen.insert(account.id()) {
            continue;
        }
        if let Some(kids) = children.get_mut(account.id()) {
            // Reverse name order, so the stack pops them in name order.
            kids.sort_by(|a, b| b.name().cmp(a.name()));
            stack.extend(kids.iter());
        }
        out.push(account);
    }

    let mut stranded: Vec<&bc_models::Account> =
        accounts.iter().filter(|a| !seen.contains(a.id())).collect();
    stranded.sort_by(|a, b| a.name().cmp(b.name()));
    out.extend(stranded);
    out
}

/// Extension trait building a [`bc_api::AccountDetail`] from a domain account.
pub trait AccountDetailExt {
    /// Builds an [`bc_api::AccountDetail`] from a domain account.
    ///
    /// # Arguments
    ///
    /// * `account` - The account to convert.
    /// * `account_map` - Every account by ID string, for the display path.
    /// * `forest` - The tag hierarchy, for resolving tag IDs to paths.
    /// * `codes` - Commodity code by ID; an ID absent from it shows as itself.
    /// * `event_count` - Events recorded against the account.
    ///
    /// # Returns
    ///
    /// The equivalent API account detail.
    #[must_use = "returns the DTO account detail built from `account`"]
    fn from_model(
        account: &bc_models::Account,
        account_map: &std::collections::HashMap<String, &bc_models::Account>,
        forest: &bc_models::TagForest,
        codes: &std::collections::HashMap<bc_models::CommodityId, String>,
        event_count: u64,
    ) -> Self;
}

impl AccountDetailExt for bc_api::AccountDetail {
    #[inline]
    fn from_model(
        account: &bc_models::Account,
        account_map: &std::collections::HashMap<String, &bc_models::Account>,
        forest: &bc_models::TagForest,
        codes: &std::collections::HashMap<bc_models::CommodityId, String>,
        event_count: u64,
    ) -> Self {
        let id = account.id().to_string();
        let segments = account_path_segments(&id, account_map);
        let path = if segments.is_empty() {
            account.name().to_owned()
        } else {
            display_path(&segments)
        };
        let acquisition = (account.acquisition_date().is_some()
            || account.acquisition_cost().is_some()
            || account.depreciation_policy().is_some())
        .then(|| {
            bc_api::AcquisitionDto::builder()
                .maybe_date(account.acquisition_date())
                .maybe_cost(account.acquisition_cost().map(bc_api::Amount::from))
                .maybe_depreciation_policy(account.depreciation_policy().map(Into::into))
                .build()
        });
        Self::builder()
            .id(id)
            .name(account.name())
            .path(path)
            .maybe_parent_id(account.parent_id().map(ToString::to_string))
            .account_type(account.account_type().into())
            .maybe_description(account.description())
            .commodity_codes(
                account
                    .commodities()
                    .iter()
                    .map(|c| codes.get(c).cloned().unwrap_or_else(|| c.to_string()))
                    .collect(),
            )
            .tags(resolve_tags(forest, account.tag_ids()))
            .maybe_opened_on(account.opened_on())
            .maybe_closed_on(account.closed_on())
            .archived(account.archived_at().is_some())
            .maybe_acquisition(acquisition)
            .event_count(event_count)
            .build()
    }
}

impl From<&bc_api::AcquisitionDto> for crate::Acquisition {
    #[inline]
    fn from(dto: &bc_api::AcquisitionDto) -> Self {
        Self::builder()
            .maybe_date(dto.date)
            .maybe_cost(dto.cost.as_ref().map(Into::into))
            .maybe_depreciation_policy(dto.depreciation_policy.as_ref().map(Into::into))
            .build()
    }
}

// MARK: Transactions

/// Extension trait building a [`bc_api::Transaction`] from a domain transaction.
pub trait TransactionExt {
    /// Builds a [`bc_api::Transaction`] from a domain transaction, resolving
    /// posting account names from `account_map` and tag IDs to paths via
    /// `forest`.
    ///
    /// The effective tags for each posting are the union of the transaction's
    /// own tags and the posting's own tags, deduplicated by resolved path.
    ///
    /// # Arguments
    ///
    /// * `tx` - The transaction to convert.
    /// * `account_map` - Map from account ID string to account reference.
    /// * `forest` - The loaded tag hierarchy used to resolve tag IDs to paths.
    ///
    /// # Returns
    ///
    /// The equivalent API transaction.
    #[must_use = "returns the DTO transaction with account names and tags resolved"]
    fn from_model_with_accounts(
        tx: &bc_models::Transaction,
        account_map: &std::collections::HashMap<String, &bc_models::Account>,
        forest: &bc_models::TagForest,
    ) -> Self;
}

impl TransactionExt for bc_api::Transaction {
    #[inline]
    fn from_model_with_accounts(
        tx: &bc_models::Transaction,
        account_map: &std::collections::HashMap<String, &bc_models::Account>,
        forest: &bc_models::TagForest,
    ) -> Self {
        let tx_tag_ids = tx.tag_ids();
        let residual = crate::residual::residual_of_postings(tx.postings());
        let postings = tx
            .postings()
            .iter()
            .map(|p| {
                let account_id = p.account_id().to_string();
                let account_name = build_account_path(&account_id, account_map);
                let amount = match p.amount() {
                    Some(a) => bc_api::PostingAmount::Stored(bc_api::Amount::from(a)),
                    None => match residual {
                        Ok(crate::residual::Residual::Attributable(ref balances)) => {
                            bc_api::PostingAmount::Derived(
                                balances
                                    .iter()
                                    .map(|(code, value)| bc_api::Amount::new(value, code))
                                    .collect(),
                            )
                        }
                        // Two or more elided legs, or a residual that overflowed
                        // Decimal — neither is attributable to this leg.
                        Ok(_) | Err(_) => bc_api::PostingAmount::Ambiguous,
                    },
                };
                bc_api::Posting::new(
                    p.id().to_string(),
                    bc_api::AccountRef::new(account_id, account_name),
                    amount,
                    p.metadata()
                        .iter()
                        .map(bc_api::MetaEntryDto::from)
                        .collect(),
                    resolve_tags(forest, p.tag_ids()),
                    p.spread_from(),
                    p.spread_until(),
                )
                .with_price(p.price().map(bc_api::Quote::from))
                .with_cost(p.cost().map(bc_api::Cost::from))
            })
            .collect();

        Self::new(
            tx.id().to_string(),
            tx.date(),
            tx.description(),
            tx.metadata()
                .iter()
                .map(bc_api::MetaEntryDto::from)
                .collect(),
            tx.reconciliation().into(),
            resolve_tags(forest, tx_tag_ids),
            postings,
            vec![],
            tx.balanced(),
        )
        .with_reverses(tx.reverses().map(ToString::to_string))
    }
}

// MARK: Warnings

impl From<&Warning> for bc_api::Warning {
    /// Anchors the warning to its account when it names one; the message is
    /// the warning's display text.
    fn from(warning: &Warning) -> Self {
        use bc_api::WarningKind as Kind;

        let (kind, account_id) = match *warning {
            Warning::CommodityOutsideAccountList { ref account_id, .. } => {
                (Kind::CommodityOutsideAccountList, Some(account_id))
            }
            Warning::PostingBeforeAccountOpened { ref account_id, .. }
            | Warning::PostingsBeforeNewOpeningDate { ref account_id, .. } => {
                (Kind::PostingBeforeAccountOpened, Some(account_id))
            }
            Warning::PostingAfterAccountClosed { ref account_id, .. } => {
                (Kind::PostingAfterAccountClosed, Some(account_id))
            }
            Warning::PostingIntoArchivedAccount { ref account_id, .. } => {
                (Kind::PostingIntoArchivedAccount, Some(account_id))
            }
            Warning::QuoteInOwnCommodity { ref account_id, .. } => {
                (Kind::QuoteInOwnCommodity, Some(account_id))
            }
            Warning::InvertedSpread { ref account_id, .. } => {
                (Kind::InvertedSpread, Some(account_id))
            }
            Warning::LaterValuationExists { ref account_id, .. } => {
                (Kind::LaterValuationExists, Some(account_id))
            }
            Warning::OtherCommodityHeld { ref account_id, .. } => {
                (Kind::OtherCommodityHeld, Some(account_id))
            }
            Warning::DepreciationInOtherCommodity { ref account_id, .. } => {
                (Kind::DepreciationInOtherCommodity, Some(account_id))
            }
            Warning::DeclarationConflict { ref account_id, .. } => {
                (Kind::DeclarationConflict, Some(account_id))
            }
            Warning::DeclarationNotApplied { ref account_id, .. } => {
                (Kind::DeclarationNotApplied, Some(account_id))
            }
            Warning::BalanceDrift(ref drift) => (Kind::BalanceDrift, Some(&drift.account_id)),
            Warning::Unbalanced { .. } => (Kind::Unbalanced, None),
            Warning::UnbalancedMerge { .. } => (Kind::UnbalancedMerge, None),
            Warning::MergeMovedDate { .. } => (Kind::MergeMovedDate, None),
            Warning::BudgetSignFlip { .. } => (Kind::BudgetSignFlip, None),
        };
        let amounts = if let Warning::Unbalanced { ref surplus } = *warning {
            surplus.iter().map(bc_api::Amount::from).collect()
        } else {
            Vec::new()
        };
        Self::new(
            kind,
            account_id.map(ToString::to_string),
            warning.to_string(),
        )
        .with_amounts(amounts)
    }
}

// MARK: Rejected rows

/// Renders an account id as its path, or as the id itself when `resolver`
/// does not hold it.
fn account_path_or_id(resolver: &crate::AccountResolver, id: &bc_models::AccountId) -> String {
    resolver
        .path_of(id)
        .map_or_else(|| id.to_string(), ToOwned::to_owned)
}

/// Extension trait building a [`bc_api::RejectedRow`] from a core rejected row.
pub trait RejectedRowExt {
    /// Builds a [`bc_api::RejectedRow`] from a core row, rendering each leg's
    /// account as its path.
    ///
    /// # Arguments
    ///
    /// * `row` - The core rejected row.
    /// * `resolver` - The account snapshot used to render paths. An account
    ///   absent from it renders as its id.
    ///
    /// # Returns
    ///
    /// The equivalent API row.
    #[must_use = "returns the DTO rejected row with accounts rendered as paths"]
    fn from_core(row: &crate::RejectedRow, resolver: &crate::AccountResolver) -> Self;
}

impl RejectedRowExt for bc_api::RejectedRow {
    #[inline]
    fn from_core(row: &crate::RejectedRow, resolver: &crate::AccountResolver) -> Self {
        let leg_dto = |leg: &crate::RejectedLeg| {
            bc_api::RejectedLeg::new(
                leg.reference.to_string(),
                account_path_or_id(resolver, &leg.account_id),
                leg.date,
                leg.narration.clone(),
                leg.amount.as_ref().map(bc_api::Amount::from),
            )
        };
        match row {
            crate::RejectedRow::Leg {
                transaction_id,
                leg,
            } => Self::Leg {
                transaction_id: transaction_id.to_string(),
                leg: leg_dto(leg),
            },
            crate::RejectedRow::Transaction {
                deleted_transaction_id,
                legs,
            } => Self::Transaction {
                deleted_transaction_id: deleted_transaction_id.to_string(),
                legs: legs.iter().map(leg_dto).collect(),
            },
        }
    }
}

/// Extension trait building a [`bc_api::TransactionProvenance`] from a core
/// summary.
pub trait TransactionProvenanceExt {
    /// Builds a [`bc_api::TransactionProvenance`], rendering each account as
    /// its path.
    ///
    /// # Arguments
    ///
    /// * `summary` - The core provenance summary.
    /// * `resolver` - The account snapshot used to render paths. An account
    ///   absent from it renders as its id.
    ///
    /// # Returns
    ///
    /// The equivalent API summary.
    #[must_use = "returns the DTO provenance with accounts rendered as paths"]
    fn from_summary(summary: &crate::ProvenanceSummary, resolver: &crate::AccountResolver) -> Self;
}

impl TransactionProvenanceExt for bc_api::TransactionProvenance {
    #[inline]
    fn from_summary(summary: &crate::ProvenanceSummary, resolver: &crate::AccountResolver) -> Self {
        Self::new(
            u64::try_from(summary.rows).unwrap_or(u64::MAX),
            summary
                .account_ids
                .iter()
                .map(|id| account_path_or_id(resolver, id))
                .collect(),
        )
    }
}

// MARK: Transfer suggestions

impl From<&crate::TransferSuggestion> for bc_api::TransferSuggestion {
    /// Converts a core transfer suggestion into its API DTO.
    #[inline]
    fn from(s: &crate::TransferSuggestion) -> Self {
        Self::new(
            s.debit().to_string(),
            s.credit().to_string(),
            bc_api::Amount::from(&s.amount),
            s.date_debit.to_string(),
            s.date_credit.to_string(),
            s.debit_account.clone(),
            s.credit_account.clone(),
            s.debit_narration.clone(),
            s.credit_narration.clone(),
        )
    }
}

// MARK: Query catalog

impl From<&DbCatalog> for bc_api::QueryCatalog {
    /// Converts the database catalog into the palette's copy.
    #[inline]
    fn from(catalog: &DbCatalog) -> Self {
        let path =
            |entry: &PathEntry| bc_api::CatalogPath::new(entry.id.clone(), entry.path.clone());
        Self::new(
            catalog.accounts().iter().map(path).collect(),
            catalog.tags().iter().map(path).collect(),
            catalog
                .commodities()
                .iter()
                .map(|c| {
                    bc_api::CatalogCommodity::new(
                        c.code.clone(),
                        c.symbol.clone(),
                        c.aliases.clone(),
                    )
                })
                .collect(),
            catalog
                .meta_keys()
                .iter()
                .map(|k| {
                    bc_api::CatalogKey::new(
                        k.key.clone(),
                        meta_type_dto(k.ty),
                        u64::try_from(k.mismatched).unwrap_or(u64::MAX),
                    )
                })
                .collect(),
            catalog.archived().to_vec(),
        )
    }
}

/// The API form of a query catalog key's type.
const fn meta_type_dto(ty: QueryType) -> bc_api::MetaTypeDto {
    match ty {
        QueryType::Text => bc_api::MetaTypeDto::Text,
        QueryType::Number => bc_api::MetaTypeDto::Number,
        QueryType::Boolean => bc_api::MetaTypeDto::Boolean,
        QueryType::Date => bc_api::MetaTypeDto::Date,
        QueryType::Timestamp => bc_api::MetaTypeDto::Timestamp,
        QueryType::Amount => bc_api::MetaTypeDto::Amount,
        QueryType::Account => bc_api::MetaTypeDto::Account,
    }
}

// MARK: Transaction query

impl crate::transaction::Service {
    /// Parses and resolves an API filter's query against the current database,
    /// keeping its date window.
    ///
    /// # Errors
    ///
    /// Returns [`crate::BcError::Query`] for text that does not parse or
    /// resolve, and [`crate::BcError`] if the catalog cannot be loaded.
    pub async fn query_from_filter(
        &self,
        filter: bc_api::Filter,
    ) -> crate::BcResult<TransactionQuery> {
        self.parse_query(&filter.query, filter.date_from, filter.date_until)
            .await
    }

    /// Loads every fact query text resolves against, for the palette.
    ///
    /// # Errors
    ///
    /// Returns [`crate::BcError`] if the catalog cannot be loaded.
    pub async fn query_catalog(&self) -> crate::BcResult<bc_api::QueryCatalog> {
        let catalog = DbCatalog::load(self.pool()).await?;
        Ok(bc_api::QueryCatalog::from(&catalog))
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use std::collections::HashMap;

    use bc_api::WarningKind;
    use bc_models::AccountId;
    use bc_models::AccountType;
    use bc_models::Amount;
    use bc_models::Balances;
    use bc_models::CommodityCode;
    use bc_models::SourceRefId;
    use bc_models::TransactionId;
    use bc_query::catalog::Catalog as _;
    use bc_query::catalog::MetaKey;
    use bc_query::catalog::MetaType as QueryType;
    use bc_query::catalog::PathEntry;
    use bc_query::catalog::Snapshot;
    use bc_query::currency::Commodity;
    use jiff::Timestamp;
    use pretty_assertions::assert_eq;
    use pretty_assertions::assert_ne;
    use rstest::rstest;
    use rust_decimal_macros::dec;
    use serde_json::json;

    use crate::NativePeriodStatus;
    use crate::api::AuditEntryExt as _;
    use crate::api::NativePeriodRowExt as _;
    use crate::api::RejectedRowExt as _;
    use crate::api::TransactionExt;
    use crate::api::TransactionProvenanceExt as _;
    use crate::budget_tree::BudgetTreeItem;
    use crate::budget_tree::BudgetTreeSummary;
    use crate::period_overlap::PeriodOverlap;

    /// An account ID with a known text form.
    fn some_account() -> AccountId {
        "account_01h455vb4pex5vsknk084sn02q"
            .parse()
            .expect("a well-formed account id")
    }

    /// [`some_account`]'s text form.
    fn some_account_id() -> String {
        some_account().to_string()
    }

    #[rstest]
    #[case::commodity(crate::Warning::CommodityOutsideAccountList {
        account_id: some_account(),
        account_path: "Assets:Cash".to_owned(),
        commodity_code: "USD".to_owned(),
    }, WarningKind::CommodityOutsideAccountList, true)]
    #[case::before_opened(crate::Warning::PostingBeforeAccountOpened {
        account_id: some_account(),
        account_path: "Assets:Cash".to_owned(),
        date: jiff::civil::date(2026, 1, 1),
        opened_on: jiff::civil::date(2026, 2, 1),
    }, WarningKind::PostingBeforeAccountOpened, true)]
    #[case::before_new_opening_date(crate::Warning::PostingsBeforeNewOpeningDate {
        account_id: some_account(),
        account_path: "Assets:Cash".to_owned(),
        count: 2,
        earliest: jiff::civil::date(2026, 1, 1),
        opened_on: jiff::civil::date(2026, 2, 1),
    }, WarningKind::PostingBeforeAccountOpened, true)]
    #[case::after_closed(crate::Warning::PostingAfterAccountClosed {
        account_id: some_account(),
        account_path: "Assets:Cash".to_owned(),
        date: jiff::civil::date(2026, 2, 1),
        closed_on: jiff::civil::date(2026, 1, 31),
    }, WarningKind::PostingAfterAccountClosed, true)]
    #[case::archived(crate::Warning::PostingIntoArchivedAccount {
        account_id: some_account(),
        account_path: "Assets:Cash".to_owned(),
    }, WarningKind::PostingIntoArchivedAccount, true)]
    #[case::quote(crate::Warning::QuoteInOwnCommodity {
        account_id: some_account(),
        account_path: "Assets:Cash".to_owned(),
        commodity_code: "AUD".to_owned(),
    }, WarningKind::QuoteInOwnCommodity, true)]
    #[case::spread(crate::Warning::InvertedSpread {
        account_id: some_account(),
        account_path: "Expenses:Food".to_owned(),
        spread_from: jiff::civil::date(2026, 3, 1),
        spread_until: jiff::civil::date(2026, 2, 1),
    }, WarningKind::InvertedSpread, true)]
    #[case::conflict(crate::Warning::DeclarationConflict {
        account_id: some_account(),
        account_path: "Assets:Cash".to_owned(),
        field: crate::warning::DeclaredField::OpenedOn,
        stored: "2026-01-01".to_owned(),
        declared: "2026-02-01".to_owned(),
    }, WarningKind::DeclarationConflict, true)]
    #[case::not_applied(crate::Warning::DeclarationNotApplied {
        account_id: some_account(),
        account_path: "Assets:Cash".to_owned(),
        reason: "closed".to_owned(),
    }, WarningKind::DeclarationNotApplied, true)]
    #[case::balance_drift(crate::Warning::BalanceDrift(crate::BalanceDrift {
        account_id: some_account(),
        account_path: "Assets:Bank".to_owned(),
        commodity_code: "AUD".to_owned(),
        date: jiff::civil::date(2026, 3, 31),
        reported: dec!(100),
        derived: dec!(90),
        kind: crate::warning::DriftKind::Closing,
    }), WarningKind::BalanceDrift, true)]
    #[case::other_commodity_held(crate::Warning::OtherCommodityHeld {
        account_id: some_account(),
        account_path: "Assets:House".to_owned(),
        commodity: "AUD".to_owned(),
    }, WarningKind::OtherCommodityHeld, true)]
    #[case::depreciation_in_other_commodity(crate::Warning::DepreciationInOtherCommodity {
        account_id: some_account(),
        account_path: "Assets:Car".to_owned(),
        depreciated: Amount::new(dec!(3000), "USD"),
        cost_commodity: "AUD".to_owned(),
    }, WarningKind::DepreciationInOtherCommodity, true)]
    #[case::unbalanced_merge(crate::Warning::UnbalancedMerge {
        residual: Amount::new(dec!(1.50), CommodityCode::new("AUD")),
    }, WarningKind::UnbalancedMerge, false)]
    #[case::merge_moved_date(crate::Warning::MergeMovedDate {
        from: jiff::civil::date(2026, 2, 1),
        to: jiff::civil::date(2026, 1, 31),
    }, WarningKind::MergeMovedDate, false)]
    #[case::budget_sign_flip(crate::Warning::BudgetSignFlip {
        budget_id: bc_models::BudgetId::new(),
        effective_from: jiff::civil::date(2026, 1, 1),
        neighbour_effective_from: jiff::civil::date(2026, 2, 1),
    }, WarningKind::BudgetSignFlip, false)]
    #[case::later_valuation(crate::Warning::LaterValuationExists {
        account_id: some_account(),
        account_path: "Assets:House".to_owned(),
        later: jiff::civil::date(2026, 3, 1),
    }, WarningKind::LaterValuationExists, true)]
    fn a_warning_reaches_the_client_with_its_kind_account_and_text(
        #[case] warning: crate::Warning,
        #[case] kind: WarningKind,
        #[case] anchored: bool,
    ) {
        let expected =
            bc_api::Warning::new(kind, anchored.then(some_account_id), warning.to_string());
        assert_eq!(bc_api::Warning::from(&warning), expected);
    }

    #[test]
    fn an_unbalanced_warning_carries_an_amount_per_commodity() {
        let warning = crate::Warning::Unbalanced {
            surplus: vec![Amount::new(dec!(1), "AUD"), Amount::new(dec!(-4), "USD")],
        };
        let expected =
            bc_api::Warning::new(WarningKind::Unbalanced, None, "unbalanced by 1 AUD, -4 USD")
                .with_amounts(vec![
                    bc_api::Amount::new(dec!(1), "AUD"),
                    bc_api::Amount::new(dec!(-4), "USD"),
                ]);
        assert_eq!(bc_api::Warning::from(&warning), expected);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_query_error_crosses_api_with_its_span(pool: sqlx::SqlitePool) {
        let svc = crate::transaction::Service::new(pool);
        let ok = svc
            .query_from_filter(bc_api::Filter::new(
                "",
                Some(jiff::civil::date(2026, 1, 1)),
                None,
            ))
            .await
            .expect("blank query");
        assert!(ok.expr.is_none());
        assert_eq!(ok.date_from, Some(jiff::civil::date(2026, 1, 1)));

        let err = svc
            .query_from_filter(bc_api::Filter::new("@pyee:x", None, None))
            .await
            .expect_err("unknown key");
        let bc_api::BcError::Query(problems) = bc_api::BcError::from(err) else {
            panic!("a query error maps to BcError::Query");
        };
        assert_eq!(problems.first().map(|p| (p.start, p.end)), Some((0, 5)));
    }

    #[test]
    fn transfer_suggestion_converts_to_api_dto() {
        let debit = bc_models::TransactionId::new();
        let credit = bc_models::TransactionId::new();
        let suggestion = crate::TransferSuggestion {
            debit: debit.clone(),
            credit: credit.clone(),
            amount: bc_models::Amount::new(rust_decimal::Decimal::new(10000, 2), "AUD"),
            date_debit: jiff::civil::date(2025, 6, 26),
            date_credit: jiff::civil::date(2025, 6, 27),
            debit_account: "Savings".to_owned(),
            credit_account: "Mortgage".to_owned(),
            debit_narration: "TFR OUT".to_owned(),
            credit_narration: "TFR IN".to_owned(),
        };
        let dto = bc_api::TransferSuggestion::from(&suggestion);
        assert_eq!(dto.debit, debit.to_string());
        assert_eq!(dto.credit, credit.to_string());
        assert_eq!(dto.amount.value(), rust_decimal::Decimal::new(10000, 2));
        assert_eq!(dto.amount.currency_code, "AUD");
        assert_eq!(dto.date_debit, "2025-06-26");
        assert_eq!(dto.date_credit, "2025-06-27");
        assert_eq!(dto.debit_account, "Savings");
        assert_eq!(dto.credit_account, "Mortgage");
        assert_eq!(dto.debit_narration, "TFR OUT");
        assert_eq!(dto.credit_narration, "TFR IN");
    }

    #[test]
    fn audit_entry_from_recategorise_uses_recat_kind() {
        let event = crate::Event::PostingRecategorised {
            id: bc_models::TransactionId::new(),
            posting_id: bc_models::PostingId::new(),
            from_account: bc_models::AccountId::new(),
            to_account: bc_models::AccountId::new(),
        };
        let entry = bc_api::AuditEntry::from_event(jiff::Timestamp::now(), &event, &HashMap::new());
        assert_eq!(entry.kind, "recat");
        assert_ne!(entry.message, "");
    }

    #[rstest]
    #[case::kept(true, "transaction deleted; a re-import skips its statement rows")]
    #[case::forgotten(false, "transaction deleted")]
    fn audit_entry_from_transaction_deleted_says_whether_provenance_was_kept(
        #[case] kept_provenance: bool,
        #[case] message: &str,
    ) {
        let event = crate::Event::TransactionDeleted {
            id: bc_models::TransactionId::new(),
            snapshot: crate::events::DeletedTransaction {
                date: jiff::civil::date(2025, 6, 27),
                description: "Coffee".to_owned(),
                reconciliation: bc_models::Reconciliation::Unreconciled,
                tag_ids: Vec::new(),
                postings: Vec::new(),
            },
            kept_provenance,
        };
        let entry = bc_api::AuditEntry::from_event(Timestamp::now(), &event, &HashMap::new());
        assert_eq!(entry.kind, "delete");
        assert_eq!(entry.message, message);
    }

    #[test]
    fn audit_entry_from_transaction_reversed_names_the_reversal() {
        let reversal_id = bc_models::TransactionId::new();
        let event = crate::Event::TransactionReversed {
            original_id: bc_models::TransactionId::new(),
            reversal_id: reversal_id.clone(),
        };
        let entry = bc_api::AuditEntry::from_event(Timestamp::now(), &event, &HashMap::new());
        assert_eq!(entry.kind, "reverse");
        assert_eq!(entry.message, format!("reversed by {reversal_id}"));
    }

    #[test]
    fn audit_entry_from_posting_tags_changed_counts_each_side() {
        let event = crate::Event::PostingTagsChanged {
            id: bc_models::TransactionId::new(),
            posting_id: bc_models::PostingId::new(),
            added: vec![bc_models::TagId::new(), bc_models::TagId::new()],
            removed: vec![bc_models::TagId::new()],
        };
        let entry = bc_api::AuditEntry::from_event(Timestamp::now(), &event, &HashMap::new());
        assert_eq!(entry.kind, "tags");
        assert_eq!(entry.message, "posting tags +2 -1");
    }

    #[test]
    fn annotation_audit_entry_renders_each_changed_half() {
        let cost = bc_models::Cost::builder()
            .basis(bc_models::Quote::Total(Amount::new(dec!(210), "AUD")))
            .date(jiff::civil::date(2024, 3, 1))
            .label("lot-a")
            .build();
        let event = crate::Event::PostingAnnotationChanged {
            id: bc_models::TransactionId::new(),
            posting_id: bc_models::PostingId::new(),
            price_from: Some(bc_models::Quote::PerUnit(Amount::new(dec!(1.50), "AUD"))),
            price_to: None,
            cost_from: None,
            cost_to: Some(cost),
        };
        let entry = bc_api::AuditEntry::from_event(Timestamp::now(), &event, &HashMap::new());
        assert_eq!(entry.kind, "annotation");
        assert_eq!(
            entry.message,
            "price cleared, cost {{210 AUD, 2024-03-01, \"lot-a\"}}"
        );
    }

    #[test]
    fn annotation_audit_entry_skips_the_unchanged_half() {
        let price = Some(bc_models::Quote::Total(Amount::new(dec!(6.37), "AUD")));
        let event = crate::Event::PostingAnnotationChanged {
            id: bc_models::TransactionId::new(),
            posting_id: bc_models::PostingId::new(),
            price_from: price.clone(),
            price_to: price,
            cost_from: None,
            cost_to: Some(
                bc_models::Cost::builder()
                    .basis(bc_models::Quote::PerUnit(Amount::new(dec!(105), "AUD")))
                    .build(),
            ),
        };
        let entry = bc_api::AuditEntry::from_event(Timestamp::now(), &event, &HashMap::new());
        assert_eq!(entry.message, "cost {105 AUD}");
    }

    #[test]
    fn source_attached_renders_import_audit_entry() {
        let account = bc_models::AccountId::new();
        let event = crate::Event::TransactionSourceAttached {
            id: bc_models::SourceRefId::new(),
            transaction_id: bc_models::TransactionId::new(),
            posting_id: bc_models::PostingId::new(),
            account_id: account.clone(),
            date: jiff::civil::date(2025, 6, 27),
            narration: "ACME".to_owned(),
            amount: Some(bc_models::Amount::new(
                rust_decimal::Decimal::from(100_i32),
                "AUD",
            )),
            reference: None,
            occurrence: 0,
        };
        let mut account_names = HashMap::new();
        account_names.insert(account.clone(), "Everyday Transaction".to_owned());
        let entry = bc_api::AuditEntry::from_event(jiff::Timestamp::now(), &event, &account_names);
        assert_eq!(entry.kind, "import");
        assert!(
            entry.message.contains("Everyday Transaction"),
            "message names the account, got: {}",
            entry.message
        );
        assert!(
            entry.message.contains("ACME"),
            "message names the narration"
        );
        assert!(
            !entry.message.contains(&account.to_string()),
            "message must not leak the raw account id"
        );
    }

    #[test]
    fn registry_events_render_readable_audit_entries() {
        let key = bc_models::MetaKey::new("invoice").expect("valid key");
        let cases = [
            (
                crate::Event::MetadataKeyRegistered {
                    key: key.clone(),
                    ty: bc_models::MetaType::Number,
                },
                "metadata key 'invoice' registered as number",
            ),
            (
                crate::Event::MetadataKeyRetyped {
                    key: key.clone(),
                    from: bc_models::MetaType::Number,
                    to: bc_models::MetaType::Text,
                },
                "metadata key 'invoice' retyped number → text",
            ),
            (
                crate::Event::MetadataKeyRenamed {
                    from: key.clone(),
                    to: bc_models::MetaKey::new("reference").expect("valid key"),
                },
                "metadata key 'invoice' renamed to 'reference'",
            ),
            (
                crate::Event::MetadataKeyDeleted {
                    key: key.clone(),
                    ty: bc_models::MetaType::Number,
                    entries: 1,
                },
                "metadata key 'invoice' (number) deleted with 1 entry",
            ),
            (
                crate::Event::MetadataKeyDeleted {
                    key: key.clone(),
                    ty: bc_models::MetaType::Text,
                    entries: 0,
                },
                "metadata key 'invoice' (text) deleted with 0 entries",
            ),
        ];
        for (event, expected) in cases {
            let entry =
                bc_api::AuditEntry::from_event(jiff::Timestamp::now(), &event, &HashMap::new());
            assert_eq!(entry.kind, "key");
            assert_eq!(entry.message, expected);
        }
    }

    #[rstest]
    #[case::postings_only(
        0,
        0,
        0,
        0,
        0,
        0,
        "import discarded: 6 postings, 4 transactions removed"
    )]
    #[case::accounts(
        2,
        4,
        0,
        0,
        0,
        0,
        "import discarded: 6 postings, 4 transactions removed; 2 accounts removed; \
         4 account fields cleared"
    )]
    #[case::edits(
        0,
        0,
        3,
        5,
        7,
        2,
        "import discarded: 6 postings, 4 transactions removed; 3 edits reverted; \
         5 edits kept; 7 added postings kept; 2 transactions restored"
    )]
    fn import_batch_discarded_renders_readable_audit_entry(
        #[case] removed_accounts: u64,
        #[case] reverted_fields: u64,
        #[case] reverted_edits: u64,
        #[case] kept_edits: u64,
        #[case] kept_added_postings: u64,
        #[case] restored_transactions: u64,
        #[case] expected: &str,
    ) {
        let event = crate::Event::ImportBatchDiscarded {
            batch_id: bc_models::ImportBatchId::new(),
            removed_postings: 6,
            removed_transactions: 4,
            detached_adopted: 3,
            freed_tombstones: 5,
            other_batch_references_removed: 7,
            other_batch_references_tombstoned: 8,
            edited_postings: 1,
            reconciled_postings: 2,
            flagged_postings: 9,
            removed_tags: 3,
            kept_tags: 1,
            removed_accounts,
            kept_accounts: 1,
            reverted_fields,
            reverted_edits,
            kept_edits,
            kept_added_postings,
            restored_transactions,
            snapshot: Some("/backups/ledger.pre-discard.sqlite".to_owned()),
        };
        let entry = bc_api::AuditEntry::from_event(jiff::Timestamp::now(), &event, &HashMap::new());
        assert_eq!(entry.kind, "import");
        assert_eq!(entry.message, expected);
    }

    #[test]
    fn budget_summary_names_unbudgeted_roots() {
        let root = bc_models::AccountId::new();
        let summary = BudgetTreeSummary {
            red: 1,
            warn: 2,
            green: 3,
            unbudgeted: vec![(root, "Expenses".to_owned(), Amount::new(dec!(20), "AUD"))],
            has_unvalued: true,
        };

        let api_summary = bc_api::BudgetSummary::from(&summary);

        assert_eq!(
            api_summary,
            bc_api::BudgetSummary::builder()
                .red(1)
                .warn(2)
                .green(3)
                .unbudgeted(vec![(
                    "Expenses".to_owned(),
                    bc_api::Amount::new(dec!(20), "AUD")
                )])
                .has_unvalued(true)
                .build()
        );
    }

    /// A deposit account for tree-order tests.
    fn tree_account(
        name: &str,
        ty: bc_models::AccountType,
        parent: Option<&bc_models::AccountId>,
    ) -> bc_models::Account {
        bc_models::Account::builder()
            .name(name)
            .account_type(ty)
            .maybe_parent_id(parent.cloned())
            .build()
    }

    #[test]
    fn tree_order_walks_roots_by_type_then_children_by_name() {
        let expenses = tree_account("Expenses", bc_models::AccountType::Expense, None);
        let assets = tree_account("Assets", bc_models::AccountType::Asset, None);
        let savings = tree_account("Savings", bc_models::AccountType::Asset, Some(assets.id()));
        let bank = tree_account("Bank", bc_models::AccountType::Asset, Some(assets.id()));
        let offset = tree_account("Offset", bc_models::AccountType::Asset, Some(bank.id()));
        let stranded = tree_account(
            "Stranded",
            bc_models::AccountType::Asset,
            Some(&bc_models::AccountId::new()),
        );
        let accounts = vec![
            savings.clone(),
            stranded.clone(),
            expenses.clone(),
            offset.clone(),
            bank.clone(),
            assets.clone(),
        ];

        let names: Vec<&str> = crate::api::accounts_in_tree_order(&accounts)
            .iter()
            .map(|a| a.name())
            .collect();

        assert_eq!(
            names,
            vec![
                "Assets", "Bank", "Offset", "Savings", "Expenses", "Stranded"
            ],
            "an account whose parent is missing follows the tree"
        );
    }

    #[rstest]
    #[case::not_found(
        crate::BcError::NotFound("txn-001".to_owned()),
        bc_api::BcError::NotFound("txn-001".to_owned())
    )]
    #[case::already_archived(
        crate::BcError::AlreadyArchived(some_account()),
        bc_api::BcError::AlreadyArchived(some_account_id())
    )]
    #[case::already_closed(
        crate::BcError::AlreadyClosed(some_account()),
        bc_api::BcError::AlreadyClosed(some_account_id())
    )]
    #[case::not_archived(
        crate::BcError::NotArchived(some_account()),
        bc_api::BcError::NotArchived(some_account_id())
    )]
    #[case::not_closed(
        crate::BcError::NotClosed(some_account()),
        bc_api::BcError::NotClosed(some_account_id())
    )]
    #[case::invalid_input(
        crate::BcError::InvalidInput("two or more elided postings".to_owned()),
        bc_api::BcError::Validation("invalid input: two or more elided postings".to_owned())
    )]
    #[case::bad_data(
        crate::BcError::BadData("cannot reconcile".to_owned()),
        bc_api::BcError::Validation("data error: cannot reconcile".to_owned())
    )]
    #[case::marker_conflict(
        crate::BcError::MarkerConflict { marker: "$".to_owned(), existing: "USD".to_owned() },
        bc_api::BcError::Validation("marker conflict: '$' already maps to USD".to_owned())
    )]
    #[case::commodity_in_use(
        crate::BcError::CommodityInUse("used by 3 transactions".to_owned()),
        bc_api::BcError::Validation("commodity in use: used by 3 transactions".to_owned())
    )]
    #[case::not_mergeable(
        crate::BcError::NotMergeable { reason: "commodities differ".to_owned() },
        bc_api::BcError::Validation("not mergeable: commodities differ".to_owned())
    )]
    #[case::not_unmergeable(
        crate::BcError::NotUnmergeable { reason: "absorbed leg was removed".to_owned() },
        bc_api::BcError::Validation("not unmergeable: absorbed leg was removed".to_owned())
    )]
    #[case::stale_transaction(
        crate::BcError::Conflict("tx-1".to_owned()),
        bc_api::BcError::Conflict("transaction tx-1 changed since it was opened".to_owned())
    )]
    #[case::stale_account(
        crate::BcError::AccountConflict(some_account()),
        bc_api::BcError::Conflict(
            format!("account {} changed since it was opened", some_account_id())
        )
    )]
    #[case::query(
        crate::BcError::Query(vec![bc_query::Diagnostic::new(
            bc_query::Severity::Error,
            "unclosed group",
            bc_query::Span::new(8, 9),
        )]),
        bc_api::BcError::Query(vec![bc_api::QueryProblem::new("unclosed group", 8, 9)])
    )]
    #[case::empty_commodity_code(
        crate::BcError::EmptyCommodityCode,
        bc_api::BcError::Validation("commodity code must not be empty or blank".to_owned())
    )]
    #[case::tag_in_use(
        crate::BcError::TagInUse("tag food is a budget filter".to_owned()),
        bc_api::BcError::Validation("tag in use: tag food is a budget filter".to_owned())
    )]
    #[case::io(
        crate::BcError::Io(std::io::Error::other("disk full")),
        bc_api::BcError::Internal("io error: disk full".to_owned())
    )]
    #[case::internal(
        crate::BcError::DatabaseInUse("/data/ledger.db.lock".into()),
        bc_api::BcError::Internal(
            "database is in use by another BorrowChecker process (lock: /data/ledger.db.lock)"
                .to_owned()
        )
    )]
    fn a_core_error_reaches_the_client_with_its_kind(
        #[case] core: crate::BcError,
        #[case] expected: bc_api::BcError,
    ) {
        let wire = serde_json::to_string(&bc_api::BcError::from(core)).expect("serialises");
        let read: bc_api::BcError = serde_json::from_str(&wire).expect("deserialises");
        assert_eq!(read, expected);
    }

    #[test]
    fn a_blocked_discard_maps_to_conflict_with_its_message() {
        let err = crate::BcError::DiscardBlocked {
            batch: bc_models::ImportBatchId::new(),
            dependants: vec![crate::DiscardDependant {
                batch_id: bc_models::ImportBatchId::new(),
                importer: "csv".to_owned(),
                started_at: Timestamp::now(),
                postings: 1,
                transactions: 1,
                edited: 0,
            }],
        };
        let message = err.to_string();

        let mapped = bc_api::BcError::from(err);

        assert!(
            matches!(&mapped, bc_api::BcError::Conflict(msg) if *msg == message),
            "DiscardBlocked must surface as Conflict with its message, got {mapped:?}"
        );
    }

    /// A `person` root with a `person:alice` child, and both IDs.
    fn person_forest() -> (bc_models::TagForest, bc_models::TagId, bc_models::TagId) {
        let person = bc_models::TagId::new();
        let alice = bc_models::TagId::new();
        let forest = bc_models::TagForest::new(vec![
            bc_models::Tag::builder()
                .id(person.clone())
                .name("person")
                .created_at(Timestamp::now())
                .build(),
            bc_models::Tag::builder()
                .id(alice.clone())
                .name("alice")
                .parent_id(person.clone())
                .created_at(Timestamp::now())
                .build(),
        ]);
        (forest, person, alice)
    }

    #[test]
    fn resolve_tags_pairs_ids_with_paths_and_dedupes_by_id() {
        let (forest, person, alice) = person_forest();
        let out = super::resolve_tags(&forest, &[alice.clone(), alice.clone(), person.clone()]);
        assert_eq!(
            out,
            vec![
                bc_api::TagInfo::new(alice.to_string(), "person:alice"),
                bc_api::TagInfo::new(person.to_string(), "person"),
            ]
        );
    }

    #[test]
    fn resolve_tags_drops_an_id_missing_from_the_forest() {
        let (forest, person, _) = person_forest();
        let out = super::resolve_tags(&forest, &[bc_models::TagId::new(), person.clone()]);
        assert_eq!(
            out,
            vec![bc_api::TagInfo::new(person.to_string(), "person")]
        );
    }

    #[test]
    fn transaction_tags_snapshot() {
        let (forest, person, alice) = person_forest();
        let tx = bc_models::Transaction::builder()
            .id(bc_models::TransactionId::new())
            .date(jiff::civil::date(2026, 1, 3))
            .description("Supermarket")
            .reconciliation(bc_models::Reconciliation::Unreconciled)
            .created_at(Timestamp::UNIX_EPOCH)
            .tag_ids(vec![person.clone()])
            .postings(vec![
                bc_models::Posting::builder()
                    .id(bc_models::PostingId::new())
                    .account_id(bc_models::AccountId::new())
                    .tag_ids(vec![alice.clone()])
                    .build(),
            ])
            .build();

        let dto = <bc_api::Transaction as TransactionExt>::from_model_with_accounts(
            &tx,
            &HashMap::new(),
            &forest,
        );

        insta::assert_json_snapshot!(
            json!({
                "tags": dto.tags,
                "posting_tags": dto.postings.first().map(|p| &p.tags),
            }),
            { ".**.id" => "[id]" }
        );
    }

    /// Builds the detail DTO for `account`, which has no parent, tags or events.
    fn detail_of(account: &bc_models::Account) -> bc_api::AccountDetail {
        let map = HashMap::from([(account.id().to_string(), account)]);
        <bc_api::AccountDetail as super::AccountDetailExt>::from_model(
            account,
            &map,
            &bc_models::TagForest::default(),
            &HashMap::new(),
            0,
        )
    }

    #[test]
    fn account_detail_has_no_acquisition_when_no_acquisition_field_is_set() {
        let account = bc_models::Account::builder()
            .name("Savings")
            .account_type(bc_models::AccountType::Asset)
            .build();

        assert_eq!(detail_of(&account).acquisition, None);
    }

    #[test]
    fn account_detail_has_an_acquisition_when_only_the_depreciation_policy_is_set() {
        let policy = bc_models::DepreciationPolicy::StraightLine {
            annual_rate: dec!(0.2),
        };
        let account = bc_models::Account::builder()
            .name("Widget")
            .account_type(bc_models::AccountType::Asset)
            .depreciation_policy(policy)
            .build();

        let acquisition = detail_of(&account)
            .acquisition
            .expect("a depreciation policy alone yields an acquisition");
        assert_eq!(acquisition.date, None);
        assert_eq!(acquisition.cost, None);
        assert!(acquisition.depreciation_policy.is_some());
    }

    #[test]
    fn build_account_path_returns_name_for_root_account() {
        let account = bc_models::Account::builder()
            .name("Checking")
            .account_type(bc_models::AccountType::Asset)
            .build();

        let account_id = account.id().to_string();
        let map = HashMap::from([(account_id.clone(), &account)]);

        assert_eq!(super::build_account_path(&account_id, &map), "Checking");
    }

    #[test]
    fn build_account_path_returns_hierarchical_path() {
        let parent = bc_models::Account::builder()
            .name("Assets")
            .account_type(bc_models::AccountType::Asset)
            .build();

        let child = bc_models::Account::builder()
            .name("Checking")
            .account_type(bc_models::AccountType::Asset)
            .parent_id(parent.id().clone())
            .build();

        let map = HashMap::from([
            (parent.id().to_string(), &parent),
            (child.id().to_string(), &child),
        ]);

        assert_eq!(
            super::build_account_path(&child.id().to_string(), &map),
            "Assets :: Checking"
        );
    }

    #[test]
    fn account_refs_name_by_display_path_and_fall_back_to_the_id() {
        let parent = bc_models::Account::builder()
            .name("Assets")
            .account_type(bc_models::AccountType::Asset)
            .build();
        let child = bc_models::Account::builder()
            .name("Checking")
            .account_type(bc_models::AccountType::Asset)
            .parent_id(parent.id().clone())
            .build();
        let accounts = [parent, child];
        let refs = super::AccountRefs::new(&accounts);

        let child_id = accounts[1].id().clone();
        assert_eq!(
            refs.get(&child_id),
            bc_api::AccountRef::new(child_id.to_string(), "Assets :: Checking")
        );
        let unknown = bc_models::AccountId::new();
        assert_eq!(
            refs.get(&unknown),
            bc_api::AccountRef::new(unknown.to_string(), unknown.to_string())
        );
    }

    #[test]
    fn build_account_path_falls_back_to_id_when_not_found() {
        let map: HashMap<String, &bc_models::Account> = HashMap::new();
        let fake_id = "account_00000000000000000000000000";
        assert_eq!(super::build_account_path(fake_id, &map), fake_id);
    }

    #[rstest]
    #[case::reversal(true)]
    #[case::plain(false)]
    fn the_reversal_link_crosses_to_the_dto(#[case] is_reversal: bool) {
        let original = bc_models::TransactionId::new();
        let tx = bc_models::Transaction::builder()
            .id(bc_models::TransactionId::new())
            .date(jiff::civil::date(2026, 1, 1))
            .description("Groceries")
            .reconciliation(bc_models::Reconciliation::Unreconciled)
            .created_at(Timestamp::now())
            .maybe_reverses(is_reversal.then(|| original.clone()))
            .postings(vec![
                bc_models::Posting::builder()
                    .id(bc_models::PostingId::new())
                    .account_id(bc_models::AccountId::new())
                    .amount(Amount::new(dec!(50), "AUD"))
                    .build(),
            ])
            .build();

        let dto = <bc_api::Transaction as TransactionExt>::from_model_with_accounts(
            &tx,
            &HashMap::new(),
            &bc_models::TagForest::default(),
        );

        assert_eq!(dto.reverses, is_reversal.then(|| original.to_string()));
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test with known length")]
    fn elided_leg_converts_to_a_derived_amount() {
        let bank = bc_models::AccountId::new();
        let food = bc_models::AccountId::new();
        let tx = bc_models::Transaction::builder()
            .id(bc_models::TransactionId::new())
            .date(jiff::civil::date(2026, 1, 1))
            .description("Groceries")
            .reconciliation(bc_models::Reconciliation::Unreconciled)
            .created_at(Timestamp::now())
            .postings(vec![
                bc_models::Posting::builder()
                    .id(bc_models::PostingId::new())
                    .account_id(food)
                    .amount(Amount::new(dec!(50), "AUD"))
                    .metadata(bc_models::Metadata::new(vec![bc_models::MetaEntry::new(
                        bc_models::MetaKey::new("note").expect("valid key"),
                        bc_models::MetaValue::Text("doctor's appointment".to_owned()),
                    )]))
                    .build(),
                bc_models::Posting::builder()
                    .id(bc_models::PostingId::new())
                    .account_id(bank)
                    .maybe_amount(None)
                    .build(),
            ])
            .build();

        let accounts = HashMap::new();
        let forest = bc_models::TagForest::default();
        let dto = <bc_api::Transaction as TransactionExt>::from_model_with_accounts(
            &tx, &accounts, &forest,
        );

        let bc_api::PostingAmount::Derived(residual) = &dto.postings[1].amount else {
            panic!("the elided leg must carry a derived amount");
        };
        assert_eq!(residual.len(), 1);
        assert_eq!(residual[0].value, dec!(-50));
        assert_eq!(residual[0].currency_code, "AUD");

        assert!(matches!(
            dto.postings[0].amount,
            bc_api::PostingAmount::Stored(_)
        ));
        assert_eq!(
            dto.postings[0].metadata,
            vec![bc_api::MetaEntryDto::new(
                "note",
                bc_api::MetaValueDto::Text("doctor's appointment".to_owned())
            )],
            "a posting's metadata crosses the boundary in display order"
        );
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test with known length")]
    fn two_elided_legs_convert_to_ambiguous() {
        let tx = bc_models::Transaction::builder()
            .id(bc_models::TransactionId::new())
            .date(jiff::civil::date(2026, 1, 1))
            .description("Ambiguous")
            .reconciliation(bc_models::Reconciliation::Unreconciled)
            .created_at(Timestamp::now())
            .postings(vec![
                bc_models::Posting::builder()
                    .id(bc_models::PostingId::new())
                    .account_id(bc_models::AccountId::new())
                    .amount(Amount::new(dec!(50), "AUD"))
                    .build(),
                bc_models::Posting::builder()
                    .id(bc_models::PostingId::new())
                    .account_id(bc_models::AccountId::new())
                    .maybe_amount(None)
                    .build(),
                bc_models::Posting::builder()
                    .id(bc_models::PostingId::new())
                    .account_id(bc_models::AccountId::new())
                    .maybe_amount(None)
                    .build(),
            ])
            .build();

        let accounts = HashMap::new();
        let forest = bc_models::TagForest::default();
        let dto = <bc_api::Transaction as TransactionExt>::from_model_with_accounts(
            &tx, &accounts, &forest,
        );

        assert!(matches!(
            dto.postings[1].amount,
            bc_api::PostingAmount::Ambiguous
        ));
        assert!(matches!(
            dto.postings[2].amount,
            bc_api::PostingAmount::Ambiguous
        ));
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test with known length")]
    fn transaction_ext_carries_price_and_cost() {
        let acct = bc_models::AccountId::new();
        let account = bc_models::Account::builder()
            .id(acct.clone())
            .name("Brokerage")
            .account_type(bc_models::AccountType::Asset)
            .build();
        let map = HashMap::from([(acct.to_string(), &account)]);
        let forest = bc_models::TagForest::default();
        let cost = bc_models::Cost::builder()
            .basis(bc_models::Quote::PerUnit(bc_models::Amount::new(
                dec!(105),
                "AUD",
            )))
            .label("lot-a")
            .build();
        let tx = bc_models::Transaction::builder()
            .id(bc_models::TransactionId::new())
            .date(jiff::civil::Date::constant(2024, 3, 1))
            .description("buy")
            .postings(vec![
                bc_models::Posting::builder()
                    .id(bc_models::PostingId::new())
                    .account_id(acct.clone())
                    .amount(Amount::new(dec!(2), "AAPL"))
                    .cost(cost)
                    .price(bc_models::Quote::PerUnit(bc_models::Amount::new(
                        dec!(150),
                        "AUD",
                    )))
                    .build(),
                bc_models::Posting::builder()
                    .id(bc_models::PostingId::new())
                    .account_id(acct.clone())
                    .amount(Amount::new(dec!(-210), "AUD"))
                    .build(),
            ])
            .reconciliation(bc_models::Reconciliation::Unreconciled)
            .created_at(Timestamp::now())
            .build();

        let api =
            <bc_api::Transaction as TransactionExt>::from_model_with_accounts(&tx, &map, &forest);
        let leg = &api.postings[0];
        assert_eq!(
            leg.price,
            Some(bc_api::Quote::PerUnit(bc_api::Amount::new(
                dec!(150),
                "AUD"
            )))
        );
        assert_eq!(
            leg.cost,
            Some(bc_api::Cost::new(
                bc_api::Quote::PerUnit(bc_api::Amount::new(dec!(105), "AUD")),
                None,
                Some("lot-a".to_owned()),
            ))
        );
        assert_eq!(leg.weight(), Some(bc_api::Amount::new(dec!(210), "AUD")));
        assert_eq!(api.postings[1].price, None);
    }

    /// A tree item on an expense account, for node-conversion tests.
    fn item(
        id: &str,
        kind: crate::RowKind,
        unvalued: Balances,
        children: Vec<BudgetTreeItem>,
    ) -> BudgetTreeItem {
        let account = bc_models::Account::builder()
            .name("Widgets")
            .account_type(bc_models::AccountType::Expense)
            .build();
        BudgetTreeItem {
            id: id.to_owned(),
            kind,
            account,
            budget: None,
            governing: None,
            label: "Widgets".to_owned(),
            tag_filter: None,
            actual: Some(Amount::new(dec!(75), "AUD").into()),
            target: None,
            intent: None,
            claimed: dec!(75),
            unallocated: dec!(0),
            unbudgeted: dec!(0),
            verdict: None,
            ratio: None,
            worst_descendant: None,
            mixed: false,
            double_counted: false,
            over_allocated: false,
            sign_flip: false,
            has_mixed_period: false,
            unvalued,
            postings: Vec::new(),
            children,
        }
    }

    #[test]
    fn budget_tree_node_keeps_a_multi_currency_actual() {
        let mut row = item(
            "unbud:widgets",
            crate::RowKind::Unbudgeted,
            Balances::new(),
            vec![],
        );
        row.actual =
            crate::Figure::totals(&[Amount::new(dec!(30), "USD"), Amount::new(dec!(40), "AUD")]);

        let node = bc_api::BudgetTreeNode::from(&row);

        assert_eq!(
            node.actual.as_ref().map(bc_api::Figure::amounts),
            Some(
                [
                    bc_api::Amount::new(dec!(40), "AUD"),
                    bc_api::Amount::new(dec!(30), "USD"),
                ]
                .as_slice()
            )
        );
    }

    #[test]
    fn budget_tree_node_maps_every_field() {
        let mut budget_row = item("budget_1", crate::RowKind::Budget, Balances::new(), vec![]);
        let alice = bc_models::TagId::new();
        budget_row.tag_filter = Some((alice.clone(), "person:alice".to_owned()));
        budget_row.target = Some(Amount::new(dec!(100), "AUD"));
        budget_row.intent = Some(bc_models::BudgetIntent::Estimate);
        budget_row.verdict = Some(bc_models::Verdict::Warn);
        budget_row.double_counted = true;
        budget_row.over_allocated = true;
        budget_row.sign_flip = true;
        budget_row.has_mixed_period = true;
        let mut root = item(
            "acct:root",
            crate::RowKind::Account,
            Balances::new(),
            vec![budget_row],
        );
        root.worst_descendant = Some(bc_models::Verdict::Warn);
        root.unallocated = dec!(5);
        root.unbudgeted = dec!(20);
        root.mixed = true;
        root.actual = None;

        let node = bc_api::BudgetTreeNode::from(&root);

        assert_eq!(node.id, "acct:root");
        assert_eq!(node.kind, bc_api::RowKind::Account);
        assert_eq!(node.actual, None);
        assert_eq!(node.intent, None);
        assert_eq!(node.default_intent, bc_api::BudgetIntent::Limit);
        assert_eq!(node.worst_descendant, Some(bc_api::Verdict::Warn));
        assert_eq!(node.claimed, dec!(75));
        assert_eq!(node.unallocated, dec!(5));
        assert_eq!(node.unbudgeted, dec!(20));
        assert!(node.mixed);
        assert_eq!(node.native_period_label, "period");

        let child = node.children.first().expect("budget child");
        assert_eq!(child.id, "budget_1");
        assert_eq!(child.kind, bc_api::RowKind::Budget);
        assert_eq!(child.label, "Widgets");
        assert_eq!(
            child.tag_filter,
            Some(bc_api::TagInfo::new(alice.to_string(), "person:alice"))
        );
        assert_eq!(
            child.actual,
            Some(bc_api::Amount::new(dec!(75), "AUD").into())
        );
        assert_eq!(child.target, Some(bc_api::Amount::new(dec!(100), "AUD")));
        assert_eq!(child.intent, Some(bc_api::BudgetIntent::Estimate));
        assert_eq!(child.verdict, Some(bc_api::Verdict::Warn));
        assert!(child.double_counted);
        assert!(child.over_allocated);
        assert!(child.sign_flip);
        assert!(child.has_mixed_period);
    }

    #[test]
    fn budget_tree_node_takes_governing_revision_details() {
        let mut row = item("budget_1", crate::RowKind::Budget, Balances::new(), vec![]);
        row.governing = Some(
            bc_models::BudgetRevision::builder()
                .budget_id(bc_models::BudgetId::new())
                .effective_from(jiff::civil::date(2026, 1, 1))
                .period(bc_models::Period::Weekly)
                .rollover(bc_models::RolloverPolicy::CarryForward)
                .intent(bc_models::BudgetIntent::Limit)
                .target(Amount::new(dec!(100), "AUD"))
                .target_expr("(400.00 / 4)")
                .created_at(Timestamp::now())
                .build(),
        );

        let node = bc_api::BudgetTreeNode::from(&row);

        assert_eq!(node.native_period_label, "weekly");
        assert_eq!(node.target_expr.as_deref(), Some("(400.00 / 4)"));
    }

    #[rstest::rstest]
    #[case(bc_models::AccountType::Expense, bc_api::BudgetIntent::Limit)]
    #[case(bc_models::AccountType::Income, bc_api::BudgetIntent::Goal)]
    #[case(bc_models::AccountType::Asset, bc_api::BudgetIntent::Goal)]
    fn budget_tree_node_default_intent_follows_account_type(
        #[case] account_type: bc_models::AccountType,
        #[case] expected: bc_api::BudgetIntent,
    ) {
        let mut row = item("acct:x", crate::RowKind::Account, Balances::new(), vec![]);
        row.account = bc_models::Account::builder()
            .name("Widgets")
            .account_type(account_type)
            .build();

        assert_eq!(bc_api::BudgetTreeNode::from(&row).default_intent, expected);
    }

    #[test]
    fn budget_tree_node_carries_unvalued_amounts() {
        let mut unvalued = Balances::new();
        unvalued += &Amount::new(dec!(5), "USD");
        let node =
            bc_api::BudgetTreeNode::from(&item("b", crate::RowKind::Budget, unvalued, vec![]));

        assert_eq!(node.unvalued, vec![bc_api::Amount::new(dec!(5), "USD")]);
    }

    #[rstest::rstest]
    #[case(crate::RowKind::Budget, bc_api::RowKind::Budget)]
    #[case(crate::RowKind::Account, bc_api::RowKind::Account)]
    #[case(crate::RowKind::Unallocated, bc_api::RowKind::Unallocated)]
    #[case(crate::RowKind::Unbudgeted, bc_api::RowKind::Unbudgeted)]
    fn row_kind_converts(#[case] core: crate::RowKind, #[case] expected: bc_api::RowKind) {
        assert_eq!(bc_api::RowKind::from(core), expected);
    }

    #[rstest]
    #[case(vec![Some(dec!(50)), Some(dec!(-50))], true)]
    #[case(vec![Some(dec!(50))], false)]
    #[case(vec![Some(dec!(50)), None], true)]
    fn transaction_ext_carries_the_models_balance_verdict(
        #[case] amounts: Vec<Option<rust_decimal::Decimal>>,
        #[case] want: bool,
    ) {
        let leg = |value: Option<rust_decimal::Decimal>| {
            bc_models::Posting::builder()
                .id(bc_models::PostingId::new())
                .account_id(bc_models::AccountId::new())
                .maybe_amount(value.map(|v| Amount::new(v, "AUD")))
                .build()
        };
        let postings = amounts.into_iter().map(leg).collect();
        let tx = bc_models::Transaction::builder()
            .id(bc_models::TransactionId::new())
            .date(jiff::civil::date(2026, 1, 1))
            .description("Test")
            .reconciliation(bc_models::Reconciliation::Unreconciled)
            .created_at(Timestamp::now())
            .postings(postings)
            .build();
        let dto = <bc_api::Transaction as TransactionExt>::from_model_with_accounts(
            &tx,
            &HashMap::new(),
            &bc_models::TagForest::default(),
        );
        assert_eq!(dto.balanced, want);
        assert_eq!(dto.balanced, tx.balanced());
    }

    /// A native period status with `actuals` of 12.50, in `commodity`.
    fn native_status(
        commodity: Option<&str>,
        effective_target: Option<rust_decimal::Decimal>,
    ) -> NativePeriodStatus {
        let start = jiff::civil::date(2026, 3, 2);
        let end = jiff::civil::date(2026, 3, 9);
        NativePeriodStatus {
            overlap: PeriodOverlap {
                native_start: start,
                native_end: end,
                overlap_start: start,
                overlap_end: end,
            },
            effective_target,
            actuals: dec!(12.50),
            commodity: commodity.map(bc_models::CommodityCode::new),
            unvalued: Balances::new(),
            verdict: None,
            ratio: None,
        }
    }

    #[test]
    fn native_row_states_amounts_in_the_status_commodity() {
        let row = bc_api::NativePeriodRow::from_native(
            &native_status(Some("AUD"), Some(dec!(46.67))),
            "w10",
        );
        assert_eq!(
            row.effective_target,
            Some(bc_api::Amount::new(dec!(46.67), "AUD"))
        );
        assert_eq!(row.spent, Some(bc_api::Amount::new(dec!(12.50), "AUD")));
    }

    #[test]
    fn native_row_without_a_commodity_has_no_spend() {
        let row = bc_api::NativePeriodRow::from_native(&native_status(None, None), "w10");
        assert_eq!(row.effective_target, None);
        assert_eq!(row.spent, None);
    }

    #[test]
    fn a_db_catalog_converts_with_its_mismatch_counts() {
        let catalog = crate::search::DbCatalog::from_parts(
            vec![PathEntry::new("a1", ["Assets", "Bank"])],
            vec![PathEntry::new("t1", ["trip", "flights"])],
            vec![Commodity::new("AUD", Some("A$"), &["AU$"])],
            vec![MetaKey::new("km", QueryType::Number, 2)],
        )
        .with_archived(vec!["a1".to_owned()]);
        assert_eq!(
            bc_api::QueryCatalog::from(&catalog),
            bc_api::QueryCatalog::new(
                vec![bc_api::CatalogPath::new(
                    "a1",
                    vec!["Assets".to_owned(), "Bank".to_owned()]
                )],
                vec![bc_api::CatalogPath::new(
                    "t1",
                    vec!["trip".to_owned(), "flights".to_owned()]
                )],
                vec![bc_api::CatalogCommodity::new(
                    "AUD",
                    Some("A$".to_owned()),
                    vec!["AU$".to_owned()]
                )],
                vec![bc_api::CatalogKey::new(
                    "km",
                    bc_api::MetaTypeDto::Number,
                    2
                )],
                vec!["a1".to_owned()],
            )
        );
    }

    #[rstest]
    #[case(QueryType::Text)]
    #[case(QueryType::Number)]
    #[case(QueryType::Boolean)]
    #[case(QueryType::Date)]
    #[case(QueryType::Timestamp)]
    #[case(QueryType::Amount)]
    #[case(QueryType::Account)]
    fn a_key_type_survives_the_trip_to_the_palette(#[case] ty: QueryType) {
        let catalog = crate::search::DbCatalog::from_parts(
            Vec::new(),
            Vec::new(),
            Vec::new(),
            vec![MetaKey::new("k", ty, 0)],
        );
        let snapshot = Snapshot::from(bc_api::QueryCatalog::from(&catalog));
        assert_eq!(
            snapshot
                .meta_keys()
                .iter()
                .map(|k| k.ty)
                .collect::<Vec<_>>(),
            vec![ty]
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn the_query_catalog_keeps_archived_accounts(pool: sqlx::SqlitePool) {
        let accounts = crate::account::Service::new(pool.clone());
        let old = accounts
            .create()
            .name("Old Savings")
            .account_type(bc_models::AccountType::Asset)
            .call()
            .await
            .expect("account");
        let live = accounts
            .create()
            .name("Everyday")
            .account_type(bc_models::AccountType::Asset)
            .call()
            .await
            .expect("account");
        accounts
            .archive(&old, crate::Cascade::Reject)
            .await
            .expect("archive");

        let catalog = crate::transaction::Service::new(pool)
            .query_catalog()
            .await
            .expect("catalog");

        let mut paths: Vec<(String, Vec<String>)> = catalog
            .accounts
            .into_iter()
            .map(|a| (a.id, a.path))
            .collect();
        paths.sort();
        let mut expected = vec![
            (old.to_string(), vec!["Old Savings".to_owned()]),
            (live.to_string(), vec!["Everyday".to_owned()]),
        ];
        expected.sort();
        assert_eq!(paths, expected);
        assert_eq!(catalog.archived, vec![old.to_string()]);
    }

    /// Creates a deposit account under an optional parent, returning its ID.
    async fn account(pool: &sqlx::SqlitePool, name: &str, parent: Option<&AccountId>) -> AccountId {
        crate::AccountService::new(pool.clone())
            .create()
            .name(name)
            .account_type(AccountType::Asset)
            .maybe_parent_id(parent)
            .call()
            .await
            .expect("create account")
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_rejected_row_names_accounts_by_path_or_id(pool: sqlx::SqlitePool) {
        let assets = account(&pool, "Assets", None).await;
        let everyday = account(&pool, "Everyday", Some(&assets)).await;
        let gone = AccountId::new();
        let resolver = crate::AccountResolver::load(&crate::AccountService::new(pool))
            .await
            .expect("load resolver");
        let leg = |account_id: &AccountId, amount: Option<Amount>| crate::RejectedLeg {
            reference: SourceRefId::new(),
            account_id: account_id.clone(),
            date: jiff::civil::date(2026, 1, 3),
            narration: "COFFEE".to_owned(),
            amount,
        };
        let row = crate::RejectedRow::Transaction {
            deleted_transaction_id: TransactionId::new(),
            legs: vec![
                leg(
                    &everyday,
                    Some(Amount::new(dec!(-4.50), CommodityCode::new("AUD"))),
                ),
                leg(&gone, None),
            ],
        };

        let bc_api::RejectedRow::Transaction { legs, .. } =
            bc_api::RejectedRow::from_core(&row, &resolver)
        else {
            panic!("expected a transaction row");
        };
        let accounts: Vec<&str> = legs.iter().map(|l| l.account.as_str()).collect();
        assert_eq!(accounts, vec!["Assets:Everyday", gone.to_string().as_str()]);
        assert_eq!(
            legs.first().and_then(|l| l.amount.clone()),
            Some(bc_api::Amount::new(dec!(-4.50), "AUD"))
        );
        assert_eq!(legs.get(1).and_then(|l| l.amount.clone()), None);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn provenance_names_accounts_by_path(pool: sqlx::SqlitePool) {
        let assets = account(&pool, "Assets", None).await;
        let everyday = account(&pool, "Everyday", Some(&assets)).await;
        let resolver = crate::AccountResolver::load(&crate::AccountService::new(pool))
            .await
            .expect("load resolver");
        let summary = crate::ProvenanceSummary {
            rows: 2,
            account_ids: vec![everyday],
        };

        assert_eq!(
            bc_api::TransactionProvenance::from_summary(&summary, &resolver),
            bc_api::TransactionProvenance::new(2, vec!["Assets:Everyday".to_owned()])
        );
    }
}
