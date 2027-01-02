//! Conversions from the import engine's types into `bc_api` import DTOs.
//!
//! Ids cross as their string form, timestamps as RFC 3339, dates as
//! `YYYY-MM-DD`, skip causes as their [`SkipCause::label`], and counts as
//! `u64`.

use std::collections::BTreeMap;
use std::path::Path;

use super::balances_to_amounts;
use crate::AccountPath;
use crate::BalanceCheck;
use crate::BalanceCheckStatus;
use crate::Blocker;
use crate::DeclarationKind;
use crate::DeclaredAccount;
use crate::Diagnostic;
use crate::DiscardDependant;
use crate::DiscardOutcome;
use crate::DiscardRecord;
use crate::FailureStage;
use crate::ImportBatch;
use crate::ImportBatchCounts;
use crate::ImportOutcome;
use crate::ImportPlan;
use crate::KeyFill;
use crate::LegFate;
use crate::MetadataFill;
use crate::PlannedLeg;
use crate::PlannedRow;
use crate::ProfileFailure;
use crate::ProfileResult;
use crate::ProfileRun;
use crate::RowFate;
use crate::SkipCause;
use crate::SourceFingerprint;
use crate::SourceOutcome;
use crate::SourceStatus;
use crate::SyncReport;
use crate::UncheckedReason;

// MARK: Helpers

/// Widens a count to the wire's `u64`.
fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// Converts per-cause charges, keeping their order.
fn cause_counts(charged: &[(SkipCause, usize)]) -> Vec<bc_api::CauseCount> {
    charged
        .iter()
        .map(|&(cause, postings)| {
            bc_api::CauseCount::builder()
                .cause(cause.label().to_owned())
                .postings(count(postings))
                .build()
        })
        .collect()
}

/// Converts a run's source outcomes, keeping their order.
fn source_infos(sources: &[SourceOutcome]) -> Vec<bc_api::SourceOutcomeInfo> {
    sources
        .iter()
        .map(bc_api::SourceOutcomeInfo::from)
        .collect()
}

impl From<&SourceOutcome> for bc_api::SourceOutcomeInfo {
    fn from(outcome: &SourceOutcome) -> Self {
        let status = match &outcome.status {
            SourceStatus::Parsed { directives } => bc_api::SourceStatusInfo::Parsed {
                directives: count(*directives),
            },
            SourceStatus::Failed { reason } => bc_api::SourceStatusInfo::Failed {
                reason: reason.clone(),
            },
        };
        Self::builder()
            .source(outcome.source.display.clone())
            .status(status)
            .build()
    }
}

/// Adds one to `key`'s tally.
fn bump(tally: &mut BTreeMap<String, usize>, key: String) {
    tally
        .entry(key)
        .and_modify(|n| *n = n.saturating_add(1))
        .or_insert(1);
}

/// Counts the skipped legs behind each unresolved account path and
/// commodity code, keyed as the plan's lists spell them.
///
/// A leg keeps the document's spelling. The plan lists the parsed path's
/// rendering and the trimmed code, so each key is normalised the same way.
///
/// # Returns
///
/// The account tally, then the commodity tally.
fn unresolved_leg_counts(
    rows: &[PlannedRow],
) -> (BTreeMap<String, usize>, BTreeMap<String, usize>) {
    let mut accounts = BTreeMap::new();
    let mut commodities = BTreeMap::new();
    for leg in rows.iter().flat_map(|row| &row.legs) {
        match leg.fate {
            LegFate::Skipped(SkipCause::UnresolvedAccount) => {
                let key = AccountPath::parse(&leg.account)
                    .map_or_else(|_| leg.account.clone(), |path| path.to_string());
                bump(&mut accounts, key);
            }
            LegFate::Skipped(SkipCause::UnresolvedCommodity) => {
                if let Some(amount) = &leg.amount {
                    bump(
                        &mut commodities,
                        amount.commodity().as_str().trim().to_owned(),
                    );
                }
            }
            LegFate::New | LegFate::Stored | LegFate::Skipped(_) | LegFate::Rejected => {}
        }
    }
    (accounts, commodities)
}

/// Converts the opens and closes a run applied, keeping their order.
fn declared_infos(declared: &[DeclaredAccount]) -> Vec<bc_api::DeclaredAccountInfo> {
    declared
        .iter()
        .map(bc_api::DeclaredAccountInfo::from)
        .collect()
}

/// Pairs each name with its tally, zero when no leg was counted under it.
fn unresolved_items(
    names: &[String],
    tally: &BTreeMap<String, usize>,
) -> Vec<bc_api::UnresolvedItem> {
    names
        .iter()
        .map(|name| {
            bc_api::UnresolvedItem::builder()
                .name(name.clone())
                .postings(count(tally.get(name).copied().unwrap_or(0)))
                .build()
        })
        .collect()
}

// MARK: Preview

impl From<DeclarationKind> for bc_api::DeclarationKindInfo {
    fn from(kind: DeclarationKind) -> Self {
        match kind {
            DeclarationKind::Open => Self::Open,
            DeclarationKind::Close => Self::Close,
        }
    }
}

impl From<&DeclaredAccount> for bc_api::DeclaredAccountInfo {
    fn from(declared: &DeclaredAccount) -> Self {
        Self::builder()
            .account(declared.account.clone())
            .kind(declared.kind.into())
            .date(declared.date.to_string())
            .build()
    }
}

impl From<&RowFate> for bc_api::RowFateInfo {
    fn from(fate: &RowFate) -> Self {
        match fate {
            RowFate::Create => Self::Create,
            RowFate::Attach { owner } => Self::Attach {
                owner: owner.to_string(),
            },
            RowFate::AlreadyImported { owner } => Self::AlreadyImported {
                owner: owner.to_string(),
            },
            RowFate::Conflict { owners } => Self::Conflict {
                owners: owners.iter().map(ToString::to_string).collect(),
            },
            RowFate::Skipped(cause) => Self::Skipped {
                cause: cause.label().to_owned(),
            },
            RowFate::Rejected { deleted } => Self::Rejected {
                deleted: deleted.to_string(),
            },
        }
    }
}

impl From<LegFate> for bc_api::LegFateInfo {
    fn from(fate: LegFate) -> Self {
        match fate {
            LegFate::New => Self::New,
            LegFate::Stored => Self::Stored,
            LegFate::Skipped(cause) => Self::Skipped {
                cause: cause.label().to_owned(),
            },
            LegFate::Rejected => Self::Rejected,
        }
    }
}

impl From<&PlannedLeg> for bc_api::PreviewLeg {
    fn from(leg: &PlannedLeg) -> Self {
        Self::builder()
            .account(leg.account.clone())
            .maybe_amount(leg.amount.as_ref().map(bc_api::Amount::from))
            .fate(leg.fate.into())
            .maybe_tombstone(leg.tombstone.as_ref().map(ToString::to_string))
            .build()
    }
}

impl From<&Diagnostic> for bc_api::DiagnosticInfo {
    fn from(diagnostic: &Diagnostic) -> Self {
        Self::builder()
            .location(diagnostic.location.clone())
            .cause(diagnostic.cause.label().to_owned())
            .detail(diagnostic.detail.clone())
            .build()
    }
}

impl From<UncheckedReason> for bc_api::UncheckedReasonInfo {
    fn from(reason: UncheckedReason) -> Self {
        match reason {
            UncheckedReason::MissingAccount => Self::MissingAccount,
            UncheckedReason::UnknownCommodity => Self::UnknownCommodity,
            UncheckedReason::Overflow => Self::Overflow,
            UncheckedReason::LedgerUnreadable => Self::LedgerUnreadable,
        }
    }
}

impl From<BalanceCheckStatus> for bc_api::BalanceCheckStatusInfo {
    fn from(status: BalanceCheckStatus) -> Self {
        match status {
            BalanceCheckStatus::Agreed => Self::Agreed,
            BalanceCheckStatus::Unchecked { reason } => Self::Unchecked {
                reason: reason.into(),
            },
            BalanceCheckStatus::Differs => Self::Differs,
        }
    }
}

impl From<&BalanceCheck> for bc_api::BalanceCheckInfo {
    fn from(check: &BalanceCheck) -> Self {
        Self::builder()
            .account(check.account_path.clone())
            .commodity(check.commodity_code.clone())
            .from(check.from.to_string())
            .to(check.to.to_string())
            .status(check.status.into())
            .build()
    }
}

/// Converts a run's balance checks, keeping their order.
fn balance_check_infos(checks: &[BalanceCheck]) -> Vec<bc_api::BalanceCheckInfo> {
    checks.iter().map(bc_api::BalanceCheckInfo::from).collect()
}

impl From<&KeyFill> for bc_api::KeyFillInfo {
    fn from(fill: &KeyFill) -> Self {
        Self::builder()
            .key(fill.key.to_string())
            .added(count(fill.added))
            .present(count(fill.present))
            .differing(count(fill.differing))
            .ambiguous(count(fill.ambiguous))
            .merged(count(fill.merged))
            .reserved(count(fill.reserved))
            .build()
    }
}

impl From<&MetadataFill> for bc_api::MetadataFillInfo {
    fn from(fill: &MetadataFill) -> Self {
        Self::builder()
            .transactions(count(fill.transactions))
            .reconciled(count(fill.reconciled))
            .keys(fill.keys.iter().map(bc_api::KeyFillInfo::from).collect())
            .build()
    }
}

impl From<&PlannedRow> for bc_api::PreviewRow {
    fn from(row: &PlannedRow) -> Self {
        Self::builder()
            .location(row.location.clone())
            .date(row.date.to_string())
            .description(row.description.clone())
            .fate((&row.fate).into())
            .legs(row.legs.iter().map(bc_api::PreviewLeg::from).collect())
            .diagnostics(
                row.diagnostics
                    .iter()
                    .map(bc_api::DiagnosticInfo::from)
                    .collect(),
            )
            .maybe_drift(row.drift.as_ref().map(ToString::to_string))
            .build()
    }
}

/// Builds an [`bc_api::ImportPreview`] from a dry run's plan.
pub trait ImportPreviewExt {
    /// Converts `plan`, the dry run of `profile` over a source that parsed
    /// to `fingerprint`.
    ///
    /// # Arguments
    ///
    /// * `profile` - The profile's name.
    /// * `fingerprint` - The parsed source's fingerprint.
    /// * `plan` - The dry run's plan.
    ///
    /// # Returns
    ///
    /// The preview DTO.
    fn from_plan(profile: &str, fingerprint: SourceFingerprint, plan: &ImportPlan) -> Self;
}

impl ImportPreviewExt for bc_api::ImportPreview {
    fn from_plan(profile: &str, fingerprint: SourceFingerprint, plan: &ImportPlan) -> Self {
        let (accounts, commodities) = unresolved_leg_counts(&plan.rows);
        let already_imported = plan
            .rows
            .iter()
            .filter(|row| matches!(row.fate, RowFate::AlreadyImported { .. }))
            .count();
        Self::builder()
            .profile(profile.to_owned())
            .fingerprint(fingerprint.to_string())
            .sources(source_infos(&plan.sources))
            .new_transactions(count(plan.new_transactions))
            .attached_postings(count(plan.attached_postings))
            .already_imported(count(already_imported))
            .skipped_postings(count(plan.skipped_postings))
            .unresolved_account_postings(count(plan.unresolved_account_postings))
            .unresolved_commodity_postings(count(plan.unresolved_commodity_postings))
            .other_skipped_postings(count(plan.other_skipped_postings))
            .skipped_rejected(count(plan.skipped_rejected))
            .unresolved_accounts(unresolved_items(&plan.unresolved_accounts, &accounts))
            .unresolved_commodities(unresolved_items(&plan.unresolved_commodities, &commodities))
            .skips_by_cause(cause_counts(&plan.charged_by_cause))
            .warnings(plan.warnings.iter().map(bc_api::Warning::from).collect())
            .would_create_accounts(plan.would_create_accounts.clone())
            .declared(declared_infos(&plan.declared))
            .would_create_tags(plan.would_create_tags.clone())
            .account_totals(
                plan.account_totals
                    .iter()
                    .map(|(account, balances)| {
                        bc_api::AccountTotal::builder()
                            .account(account.clone())
                            .amounts(balances_to_amounts(balances))
                            .build()
                    })
                    .collect(),
            )
            .rows(plan.rows.iter().map(bc_api::PreviewRow::from).collect())
            .balance_checks(balance_check_infos(&plan.balance_checks))
            .maybe_metadata_fill(
                plan.metadata_fill
                    .as_ref()
                    .map(bc_api::MetadataFillInfo::from),
            )
            .other_diagnostics(
                plan.unmatched_diagnostics()
                    .into_iter()
                    .map(bc_api::DiagnosticInfo::from)
                    .collect(),
            )
            .build()
    }
}

// MARK: Run results

impl From<FailureStage> for bc_api::FailureStageInfo {
    fn from(stage: FailureStage) -> Self {
        match stage {
            FailureStage::UnknownImporter => Self::UnknownImporter,
            FailureStage::Importer => Self::Importer,
            FailureStage::Engine => Self::Engine,
            FailureStage::SourceChanged => Self::SourceChanged,
        }
    }
}

impl From<&ProfileFailure> for bc_api::ImportFailure {
    fn from(failure: &ProfileFailure) -> Self {
        Self::builder()
            .stage(failure.stage.into())
            .message(failure.message.clone())
            .maybe_error(failure.source.as_deref().map(bc_api::BcError::from))
            .maybe_batch_id(failure.batch_id.as_ref().map(ToString::to_string))
            .build()
    }
}

/// Builds an [`bc_api::ImportResult`] from a committed run's outcome.
pub trait ImportResultExt {
    /// Converts `outcome`, with the snapshot the sweep took before it.
    ///
    /// The outcome's warnings are about the call, so they belong on the
    /// [`bc_api::Reply`] that carries the result.
    ///
    /// # Arguments
    ///
    /// * `outcome` - The committed run's outcome.
    /// * `snapshot` - The pre-import snapshot, if one was taken.
    ///
    /// # Returns
    ///
    /// The result DTO.
    fn from_outcome(outcome: &ImportOutcome, snapshot: Option<&Path>) -> Self;
}

impl ImportResultExt for bc_api::ImportResult {
    fn from_outcome(outcome: &ImportOutcome, snapshot: Option<&Path>) -> Self {
        Self::builder()
            .batch_id(outcome.batch_id.to_string())
            .sources(source_infos(&outcome.sources))
            .new_transactions(count(outcome.new_transactions))
            .attached_postings(count(outcome.attached_postings))
            .skipped_postings(count(outcome.skipped_postings))
            .unresolved_account_postings(count(outcome.unresolved_account_postings))
            .unresolved_commodity_postings(count(outcome.unresolved_commodity_postings))
            .other_skipped_postings(count(outcome.other_skipped_postings))
            .skipped_rejected(count(outcome.skipped_rejected))
            .skips_by_cause(cause_counts(&outcome.charged_by_cause))
            .unresolved_accounts(outcome.unresolved_accounts.clone())
            .unresolved_commodities(outcome.unresolved_commodities.clone())
            .created_tags(outcome.created_tags.clone())
            .created_accounts(outcome.created_accounts.clone())
            .declared(declared_infos(&outcome.declared))
            .balance_checks(balance_check_infos(&outcome.balance_checks))
            .maybe_metadata_fill(
                outcome
                    .metadata_fill
                    .as_ref()
                    .map(bc_api::MetadataFillInfo::from),
            )
            .maybe_snapshot(snapshot.map(|path| path.display().to_string()))
            .build()
    }
}

// MARK: Sweeps

impl From<&Blocker> for bc_api::ImportBlocker {
    fn from(blocker: &Blocker) -> Self {
        let kind = match blocker {
            Blocker::UnreadableFiles(_) => bc_api::ImportBlockerKind::UnreadableFiles,
            Blocker::UnresolvedAccounts(_) => bc_api::ImportBlockerKind::UnresolvedAccount,
            Blocker::UnresolvedCommodities(_) => bc_api::ImportBlockerKind::UnresolvedCommodity,
            Blocker::OtherSkips(_) => bc_api::ImportBlockerKind::OtherSkips,
        };
        Self::builder().kind(kind).items(blocker.items()).build()
    }
}

/// Converts one profile's result, with the snapshot the sweep took.
///
/// A plan with no fingerprint converts to a failure, so that it cannot cost
/// the report of the profiles beside it.
fn profile_outcome(result: &ProfileResult, snapshot: Option<&Path>) -> bc_api::ProfileOutcome {
    match (&result.result, result.fingerprint) {
        (Ok(ProfileRun::Planned(plan)), Some(fingerprint)) => bc_api::ProfileOutcome::Planned {
            preview: bc_api::ImportPreview::from_plan(&result.profile.name, fingerprint, plan),
            blockers: plan
                .blockers()
                .iter()
                .map(bc_api::ImportBlocker::from)
                .collect(),
        },
        (Ok(ProfileRun::Planned(_)), None) => {
            let message = "the plan carries no source fingerprint".to_owned();
            bc_api::ProfileOutcome::Failed {
                failure: bc_api::ImportFailure::builder()
                    .stage(bc_api::FailureStageInfo::Engine)
                    .message(message.clone())
                    .error(bc_api::BcError::Internal(message))
                    .build(),
            }
        }
        (Ok(ProfileRun::Imported(outcome)), _) => bc_api::ProfileOutcome::Committed {
            result: bc_api::ImportResult::from_outcome(outcome, snapshot),
            warnings: outcome.warnings.iter().map(bc_api::Warning::from).collect(),
        },
        (Err(failure), _) => bc_api::ProfileOutcome::Failed {
            failure: failure.into(),
        },
    }
}

impl From<&SyncReport> for bc_api::SyncReport {
    fn from(report: &SyncReport) -> Self {
        let snapshot = report.snapshot.as_deref();
        Self::builder()
            .maybe_snapshot(snapshot.map(|path| path.display().to_string()))
            .profiles(
                report
                    .profiles
                    .iter()
                    .map(|result| {
                        bc_api::ProfileRun::builder()
                            .profile(result.profile.name.clone())
                            .importer(result.profile.importer.clone())
                            .outcome(profile_outcome(result, snapshot))
                            .build()
                    })
                    .collect(),
            )
            .build()
    }
}

// MARK: Batches

impl From<&ImportBatchCounts> for bc_api::BatchCounts {
    fn from(counts: &ImportBatchCounts) -> Self {
        Self::builder()
            .new_transactions(count(counts.new_transactions))
            .attached_postings(count(counts.attached_postings))
            .skipped_postings(count(counts.skipped()))
            .unresolved_account_postings(count(counts.unresolved_account_postings))
            .unresolved_commodity_postings(count(counts.unresolved_commodity_postings))
            .other_skipped_postings(count(counts.other_skipped_postings))
            .build()
    }
}

impl From<&DiscardOutcome> for bc_api::DiscardCounts {
    fn from(outcome: &DiscardOutcome) -> Self {
        Self::builder()
            .removed_postings(count(outcome.removed_postings))
            .removed_transactions(count(outcome.removed_transactions))
            .detached_adopted(count(outcome.detached_adopted))
            .freed_tombstones(count(outcome.freed_tombstones))
            .other_batch_references_removed(count(outcome.other_batch_references_removed))
            .other_batch_references_tombstoned(count(outcome.other_batch_references_tombstoned))
            .edited_postings(count(outcome.edited_postings))
            .reconciled_postings(count(outcome.reconciled_postings))
            .flagged_postings(count(outcome.flagged_postings))
            .removed_tags(count(outcome.removed_tags))
            .kept_tags(count(outcome.kept_tags))
            .removed_accounts(count(outcome.removed_accounts))
            .kept_accounts(count(outcome.kept_accounts))
            .reverted_fields(count(outcome.reverted_fields))
            .reverted_edits(count(outcome.reverted_edits))
            .kept_edits(count(outcome.kept_edits))
            .kept_added_postings(count(outcome.kept_added_postings))
            .restored_transactions(count(outcome.restored_transactions))
            .build()
    }
}

impl From<&DiscardRecord> for bc_api::DiscardInfo {
    fn from(record: &DiscardRecord) -> Self {
        Self::builder()
            .counts((&record.outcome).into())
            .discarded_at(record.discarded_at.to_string())
            .maybe_snapshot(
                record
                    .snapshot
                    .as_ref()
                    .map(|path| path.display().to_string()),
            )
            .build()
    }
}

impl From<&DiscardDependant> for bc_api::DiscardDependant {
    fn from(dependant: &DiscardDependant) -> Self {
        Self::builder()
            .batch_id(dependant.batch_id.to_string())
            .importer(dependant.importer.clone())
            .started_at(dependant.started_at.to_string())
            .postings(count(dependant.postings))
            .transactions(count(dependant.transactions))
            .edited(count(dependant.edited))
            .build()
    }
}

/// Builds an [`bc_api::ImportBatchInfo`] from a stored batch.
pub trait ImportBatchInfoExt {
    /// Converts `batch`, naming its profile and attaching its discard.
    ///
    /// # Arguments
    ///
    /// * `batch` - The stored batch.
    /// * `profile` - The name of the profile that drove it, if it still exists.
    /// * `discard` - The batch's discard record, if it was discarded.
    ///
    /// # Returns
    ///
    /// The history row DTO.
    fn from_batch(
        batch: &ImportBatch,
        profile: Option<&str>,
        discard: Option<&DiscardRecord>,
    ) -> Self;
}

impl ImportBatchInfoExt for bc_api::ImportBatchInfo {
    fn from_batch(
        batch: &ImportBatch,
        profile: Option<&str>,
        discard: Option<&DiscardRecord>,
    ) -> Self {
        let state = if batch.discarded_at.is_some() {
            bc_api::BatchState::Discarded
        } else if batch.finished_at.is_some() {
            bc_api::BatchState::Complete
        } else {
            bc_api::BatchState::Incomplete
        };
        Self::builder()
            .id(batch.id.to_string())
            .maybe_profile(profile.map(str::to_owned))
            .importer(batch.importer.clone())
            .started_at(batch.started_at.to_string())
            .maybe_finished_at(batch.finished_at.map(|at| at.to_string()))
            .state(state)
            .maybe_counts(batch.counts.as_ref().map(bc_api::BatchCounts::from))
            .maybe_discard(discard.map(bc_api::DiscardInfo::from))
            .build()
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use std::path::Path;
    use std::path::PathBuf;

    use bc_models::AccountId;
    use bc_models::Amount;
    use bc_models::Balances;
    use bc_models::CommodityCode;
    use bc_models::ImportBatchId;
    use bc_models::SourceRefId;
    use bc_models::TransactionId;
    use jiff::Timestamp;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;

    use super::*;
    use crate::BalanceDrift;
    use crate::DriftKind;
    use crate::Warning;

    /// `value` in AUD.
    fn aud(value: Decimal) -> Amount {
        Amount::new(value, CommodityCode::new("AUD"))
    }

    /// A leg on `account`.
    fn leg(account: &str, amount: Option<Amount>, fate: LegFate) -> PlannedLeg {
        PlannedLeg {
            account: account.to_owned(),
            amount,
            fate,
            stored: None,
            tombstone: None,
        }
    }

    /// A Supermarket row dated 2026-01-03 at `location`.
    fn row(
        location: &str,
        fate: RowFate,
        legs: Vec<PlannedLeg>,
        diagnostics: Vec<Diagnostic>,
    ) -> PlannedRow {
        PlannedRow {
            location: location.to_owned(),
            date: date(2026, 1, 3),
            description: "Supermarket".to_owned(),
            fate,
            legs,
            diagnostics,
            drift: None,
        }
    }

    /// A diagnostic at `location`.
    fn diagnostic(location: &str, cause: SkipCause, detail: &str) -> Diagnostic {
        Diagnostic {
            location: location.to_owned(),
            cause,
            detail: detail.to_owned(),
        }
    }

    /// Parses an RFC 3339 instant.
    fn at(text: &str) -> Timestamp {
        text.parse().expect("timestamp")
    }

    /// An open that creates `Expenses:Snacks`, then a close of
    /// `Assets:Bank:Savings`.
    fn declared() -> Vec<DeclaredAccount> {
        vec![
            DeclaredAccount {
                account: "Expenses:Snacks".to_owned(),
                kind: DeclarationKind::Open,
                date: date(2026, 1, 1),
            },
            DeclaredAccount {
                account: "Assets:Bank:Savings".to_owned(),
                kind: DeclarationKind::Close,
                date: date(2026, 1, 31),
            },
        ]
    }

    /// The DTOs [`declared`] crosses as.
    fn crossed_declared() -> Vec<bc_api::DeclaredAccountInfo> {
        vec![
            bc_api::DeclaredAccountInfo::builder()
                .account("Expenses:Snacks".to_owned())
                .kind(bc_api::DeclarationKindInfo::Open)
                .date("2026-01-01".to_owned())
                .build(),
            bc_api::DeclaredAccountInfo::builder()
                .account("Assets:Bank:Savings".to_owned())
                .kind(bc_api::DeclarationKindInfo::Close)
                .date("2026-01-31".to_owned())
                .build(),
        ]
    }

    /// A plan over four rows: one created with an unresolved leg the
    /// document spells with a stray space, one already imported beside a
    /// deleted leg, one skipped for a commodity code with a stray space, and
    /// one rejected whose leg names the unresolved account; plus a
    /// diagnostic matching no row.
    fn plan() -> ImportPlan {
        let unresolved = diagnostic(
            "statement.csv row 2",
            SkipCause::UnresolvedAccount,
            "Expenses:Dining (resolved as far as 'Expenses', missing 'Dining')",
        );
        ImportPlan {
            new_transactions: 1,
            attached_postings: 0,
            skipped_postings: 2,
            unresolved_account_postings: 1,
            unresolved_commodity_postings: 1,
            other_skipped_postings: 0,
            skipped_rejected: 2,
            unresolved_accounts: vec!["Expenses:Dining".to_owned()],
            unresolved_commodities: vec!["XYZ".to_owned()],
            would_create_tags: vec!["shop".to_owned()],
            would_create_accounts: vec!["Expenses:Snacks".to_owned()],
            declared: declared(),
            account_totals: vec![(
                "Checking".to_owned(),
                [aud(dec!(-42.00))].into_iter().collect::<Balances>(),
            )],
            charged_by_cause: vec![
                (SkipCause::UnresolvedAccount, 1),
                (SkipCause::UnresolvedCommodity, 1),
            ],
            diagnostics: vec![
                unresolved.clone(),
                diagnostic(
                    "statement.csv",
                    SkipCause::IgnoredDeclaration,
                    "duplicate open for Checking",
                ),
            ],
            warnings: vec![Warning::PostingIntoArchivedAccount {
                account_id: AccountId::new(),
                account_path: "Checking".to_owned(),
            }],
            balance_checks: Vec::new(),
            metadata_fill: None,
            sources: vec![
                SourceOutcome::parsed("statement.csv", 4),
                SourceOutcome::failed("statement-2.csv", "no header row"),
            ],
            rows: vec![
                row(
                    "statement.csv row 2",
                    RowFate::Create,
                    vec![
                        leg("Checking", Some(aud(dec!(-42.00))), LegFate::New),
                        leg(
                            "Expenses: Dining",
                            Some(aud(dec!(42.00))),
                            LegFate::Skipped(SkipCause::UnresolvedAccount),
                        ),
                    ],
                    vec![unresolved],
                ),
                row(
                    "statement.csv row 3",
                    RowFate::AlreadyImported {
                        owner: TransactionId::new(),
                    },
                    vec![
                        leg("Checking", Some(aud(dec!(-5.00))), LegFate::Stored),
                        PlannedLeg {
                            stored: None,
                            tombstone: Some(tombstone()),
                            ..leg("Groceries", Some(aud(dec!(5.00))), LegFate::Rejected)
                        },
                    ],
                    Vec::new(),
                ),
                row(
                    "statement.csv row 4",
                    RowFate::Skipped(SkipCause::UnresolvedCommodity),
                    vec![leg(
                        "Checking",
                        Some(Amount::new(dec!(5), CommodityCode::new(" XYZ"))),
                        LegFate::Skipped(SkipCause::UnresolvedCommodity),
                    )],
                    Vec::new(),
                ),
                row(
                    "statement.csv row 5",
                    RowFate::Rejected {
                        deleted: TransactionId::new(),
                    },
                    vec![leg(
                        "Expenses:Dining",
                        Some(aud(dec!(3.00))),
                        LegFate::Rejected,
                    )],
                    Vec::new(),
                ),
            ],
        }
    }

    /// The tombstone [`plan`]'s deleted leg names.
    fn tombstone() -> SourceRefId {
        "source_ref_01k0000000000000000000000a"
            .parse()
            .expect("valid source ref id")
    }

    /// Every discard count distinct, so a swapped field shows.
    fn outcome(batch_id: &ImportBatchId) -> DiscardOutcome {
        DiscardOutcome {
            batch_id: batch_id.clone(),
            removed_postings: 120,
            removed_transactions: 42,
            detached_adopted: 1,
            freed_tombstones: 2,
            other_batch_references_removed: 3,
            other_batch_references_tombstoned: 4,
            edited_postings: 5,
            reconciled_postings: 6,
            flagged_postings: 7,
            removed_tags: 8,
            kept_tags: 9,
            removed_accounts: 10,
            kept_accounts: 11,
            reverted_fields: 12,
            reverted_edits: 13,
            kept_edits: 14,
            kept_added_postings: 16,
            restored_transactions: 15,
        }
    }

    /// The DTO [`outcome`] crosses as.
    fn crossed_counts() -> bc_api::DiscardCounts {
        bc_api::DiscardCounts::builder()
            .removed_postings(120)
            .removed_transactions(42)
            .detached_adopted(1)
            .freed_tombstones(2)
            .other_batch_references_removed(3)
            .other_batch_references_tombstoned(4)
            .edited_postings(5)
            .reconciled_postings(6)
            .flagged_postings(7)
            .removed_tags(8)
            .kept_tags(9)
            .removed_accounts(10)
            .kept_accounts(11)
            .reverted_fields(12)
            .reverted_edits(13)
            .kept_edits(14)
            .kept_added_postings(16)
            .restored_transactions(15)
            .build()
    }

    /// A csv batch started 2026-01-03 09:00, finished and discarded as asked.
    fn batch(finished: bool, discarded: bool) -> ImportBatch {
        ImportBatch {
            id: ImportBatchId::new(),
            profile_id: None,
            importer: "csv".to_owned(),
            started_at: at("2026-01-03T09:00:00Z"),
            finished_at: finished.then(|| at("2026-01-03T09:00:05Z")),
            discarded_at: discarded.then(|| at("2026-01-04T10:00:00Z")),
            counts: finished.then_some(ImportBatchCounts {
                new_transactions: 42,
                attached_postings: 3,
                unresolved_account_postings: 4,
                unresolved_commodity_postings: 2,
                other_skipped_postings: 1,
            }),
        }
    }

    /// An unresolved item.
    fn item(name: &str, postings: u64) -> bc_api::UnresolvedItem {
        bc_api::UnresolvedItem::builder()
            .name(name.to_owned())
            .postings(postings)
            .build()
    }

    /// A cause count.
    fn cause(label: &str, postings: u64) -> bc_api::CauseCount {
        bc_api::CauseCount::builder()
            .cause(label.to_owned())
            .postings(postings)
            .build()
    }

    /// The fingerprint every preview test uses.
    fn fingerprint() -> SourceFingerprint {
        "00000000000000ff".parse().expect("fingerprint")
    }

    #[test]
    fn a_preview_counts_unresolved_legs_under_the_plans_spelling() {
        let preview = bc_api::ImportPreview::from_plan("groceries", fingerprint(), &plan());

        assert_eq!(preview.profile, "groceries");
        assert_eq!(preview.fingerprint, "00000000000000ff");
        assert_eq!(
            preview.unresolved_accounts,
            vec![item("Expenses:Dining", 1)]
        );
        assert_eq!(preview.unresolved_commodities, vec![item("XYZ", 1)]);
        assert_eq!(preview.already_imported, 1);
        assert_eq!(preview.skipped_rejected, 2);
        assert_eq!(
            preview.skips_by_cause,
            vec![
                cause("unresolved account", 1),
                cause("unregistered commodity", 1)
            ]
        );
        assert_eq!(
            preview
                .warnings
                .iter()
                .map(|w| w.message.as_str())
                .collect::<Vec<_>>(),
            vec!["Checking is archived"]
        );
        assert_eq!(
            preview.account_totals,
            vec![
                bc_api::AccountTotal::builder()
                    .account("Checking".to_owned())
                    .amounts(vec![bc_api::Amount::new(dec!(-42.00), "AUD")])
                    .build()
            ]
        );
    }

    /// A check of `Assets:Bank` in AUD over January 2026.
    fn balance_check(status: BalanceCheckStatus) -> BalanceCheck {
        BalanceCheck {
            account_path: "Assets:Bank".to_owned(),
            commodity_code: "AUD".to_owned(),
            from: date(2026, 1, 3),
            to: date(2026, 1, 31),
            status,
        }
    }

    #[test]
    fn preview_carries_balance_checks_and_row_drift() {
        let drift = BalanceDrift {
            account_id: AccountId::new(),
            account_path: "Assets:Bank".to_owned(),
            commodity_code: "AUD".to_owned(),
            date: date(2026, 1, 3),
            reported: dec!(100),
            derived: dec!(90),
            kind: DriftKind::Changed {
                before: dec!(0),
                since: date(2026, 1, 2),
                location: None,
                cause: None,
            },
        };
        let mut plan = plan();
        plan.balance_checks = vec![balance_check(BalanceCheckStatus::Agreed)];
        if let Some(first) = plan.rows.first_mut() {
            first.drift = Some(drift.clone());
        }

        let preview = bc_api::ImportPreview::from_plan("groceries", fingerprint(), &plan);

        assert_eq!(
            preview.balance_checks,
            vec![
                bc_api::BalanceCheckInfo::builder()
                    .account("Assets:Bank".to_owned())
                    .commodity("AUD".to_owned())
                    .from("2026-01-03".to_owned())
                    .to("2026-01-31".to_owned())
                    .status(bc_api::BalanceCheckStatusInfo::Agreed)
                    .build()
            ]
        );
        assert_eq!(
            preview.rows.first().and_then(|row| row.drift.clone()),
            Some(drift.to_string())
        );
        assert_eq!(preview.rows.get(1).and_then(|row| row.drift.clone()), None);
    }

    #[rstest]
    #[case(BalanceCheckStatus::Agreed, bc_api::BalanceCheckStatusInfo::Agreed)]
    #[case(BalanceCheckStatus::Differs, bc_api::BalanceCheckStatusInfo::Differs)]
    #[case(
        BalanceCheckStatus::Unchecked { reason: UncheckedReason::MissingAccount },
        bc_api::BalanceCheckStatusInfo::Unchecked {
            reason: bc_api::UncheckedReasonInfo::MissingAccount
        }
    )]
    #[case(
        BalanceCheckStatus::Unchecked { reason: UncheckedReason::UnknownCommodity },
        bc_api::BalanceCheckStatusInfo::Unchecked {
            reason: bc_api::UncheckedReasonInfo::UnknownCommodity
        }
    )]
    #[case(
        BalanceCheckStatus::Unchecked { reason: UncheckedReason::Overflow },
        bc_api::BalanceCheckStatusInfo::Unchecked {
            reason: bc_api::UncheckedReasonInfo::Overflow
        }
    )]
    #[case(
        BalanceCheckStatus::Unchecked { reason: UncheckedReason::LedgerUnreadable },
        bc_api::BalanceCheckStatusInfo::Unchecked {
            reason: bc_api::UncheckedReasonInfo::LedgerUnreadable
        }
    )]
    fn a_result_carries_each_balance_check_status(
        #[case] status: BalanceCheckStatus,
        #[case] expected: bc_api::BalanceCheckStatusInfo,
    ) {
        let info = bc_api::BalanceCheckInfo::from(&balance_check(status));

        assert_eq!(info.status, expected);
        assert_eq!(info.account, "Assets:Bank");
    }

    #[test]
    fn a_preview_lists_each_source_and_how_it_fared() {
        let preview = bc_api::ImportPreview::from_plan("groceries", fingerprint(), &plan());
        assert_eq!(
            preview.sources,
            vec![
                bc_api::SourceOutcomeInfo::builder()
                    .source("statement.csv".to_owned())
                    .status(bc_api::SourceStatusInfo::Parsed { directives: 4 })
                    .build(),
                bc_api::SourceOutcomeInfo::builder()
                    .source("statement-2.csv".to_owned())
                    .status(bc_api::SourceStatusInfo::Failed {
                        reason: "no header row".to_owned(),
                    })
                    .build(),
            ]
        );
    }

    #[test]
    fn a_preview_lists_its_declared_opens_and_closes_in_order() {
        let preview = bc_api::ImportPreview::from_plan("groceries", fingerprint(), &plan());

        assert_eq!(preview.would_create_accounts, vec!["Expenses:Snacks"]);
        assert_eq!(preview.declared, crossed_declared());
    }

    #[test]
    fn diagnostics_split_between_their_rows_and_the_rest() {
        let preview = bc_api::ImportPreview::from_plan("groceries", fingerprint(), &plan());

        let per_row: Vec<usize> = preview.rows.iter().map(|r| r.diagnostics.len()).collect();
        assert_eq!(per_row, vec![1, 0, 0, 0]);
        assert_eq!(
            preview.other_diagnostics,
            vec![
                bc_api::DiagnosticInfo::builder()
                    .location("statement.csv".to_owned())
                    .cause("ignored declaration".to_owned())
                    .detail("duplicate open for Checking".to_owned())
                    .build()
            ]
        );
    }

    #[test]
    fn a_diagnostic_sharing_a_rows_location_still_reaches_other_diagnostics() {
        let unlocated = "<unknown source>";
        let row_diagnostic = diagnostic(unlocated, SkipCause::UnresolvedAccount, "Expenses:Dining");
        let declaration = diagnostic(
            unlocated,
            SkipCause::IgnoredDeclaration,
            "duplicate open for Checking",
        );
        let mut plan = plan();
        plan.rows = vec![row(
            unlocated,
            RowFate::Create,
            vec![leg("Checking", Some(aud(dec!(-42.00))), LegFate::New)],
            vec![row_diagnostic.clone()],
        )];
        plan.diagnostics = vec![row_diagnostic, declaration];

        let preview = bc_api::ImportPreview::from_plan("groceries", fingerprint(), &plan);

        assert_eq!(
            preview.other_diagnostics,
            vec![
                bc_api::DiagnosticInfo::builder()
                    .location(unlocated.to_owned())
                    .cause("ignored declaration".to_owned())
                    .detail("duplicate open for Checking".to_owned())
                    .build()
            ]
        );
    }

    #[test]
    fn a_row_crosses_with_its_date_legs_and_amounts() {
        let preview = bc_api::ImportPreview::from_plan("groceries", fingerprint(), &plan());

        let first = preview.rows.first().expect("a row");
        assert_eq!(first.date, "2026-01-03");
        assert_eq!(first.fate, bc_api::RowFateInfo::Create);
        assert_eq!(
            first.legs,
            vec![
                bc_api::PreviewLeg::builder()
                    .account("Checking".to_owned())
                    .amount(bc_api::Amount::new(dec!(-42.00), "AUD"))
                    .fate(bc_api::LegFateInfo::New)
                    .build(),
                bc_api::PreviewLeg::builder()
                    .account("Expenses: Dining".to_owned())
                    .amount(bc_api::Amount::new(dec!(42.00), "AUD"))
                    .fate(bc_api::LegFateInfo::Skipped {
                        cause: "unresolved account".to_owned(),
                    })
                    .build(),
            ]
        );
    }

    #[test]
    fn every_row_fate_crosses_with_string_ids() {
        let owner = TransactionId::new();
        let other = TransactionId::new();
        let fates = [
            RowFate::Create,
            RowFate::Attach {
                owner: owner.clone(),
            },
            RowFate::AlreadyImported {
                owner: owner.clone(),
            },
            RowFate::Conflict {
                owners: vec![owner.clone(), other.clone()],
            },
            RowFate::Skipped(SkipCause::MultiOwnerConflict),
            RowFate::Rejected {
                deleted: other.clone(),
            },
        ];

        let crossed: Vec<bc_api::RowFateInfo> =
            fates.iter().map(bc_api::RowFateInfo::from).collect();

        assert_eq!(
            crossed,
            vec![
                bc_api::RowFateInfo::Create,
                bc_api::RowFateInfo::Attach {
                    owner: owner.to_string()
                },
                bc_api::RowFateInfo::AlreadyImported {
                    owner: owner.to_string()
                },
                bc_api::RowFateInfo::Conflict {
                    owners: vec![owner.to_string(), other.to_string()]
                },
                bc_api::RowFateInfo::Skipped {
                    cause: "multi-owner conflict".to_owned()
                },
                bc_api::RowFateInfo::Rejected {
                    deleted: other.to_string()
                },
            ]
        );
    }

    #[test]
    fn a_deleted_leg_crosses_with_its_tombstone() {
        let preview = bc_api::ImportPreview::from_plan("groceries", fingerprint(), &plan());

        let legs: Vec<(&str, &bc_api::LegFateInfo, Option<&str>)> = preview
            .rows
            .iter()
            .flat_map(|row| &row.legs)
            .filter(|leg| leg.fate == bc_api::LegFateInfo::Rejected)
            .map(|leg| (leg.account.as_str(), &leg.fate, leg.tombstone.as_deref()))
            .collect();

        assert_eq!(
            legs,
            vec![
                (
                    "Groceries",
                    &bc_api::LegFateInfo::Rejected,
                    Some(tombstone().to_string().as_str())
                ),
                ("Expenses:Dining", &bc_api::LegFateInfo::Rejected, None),
            ]
        );
    }

    #[rstest]
    #[case::unknown_importer(
        FailureStage::UnknownImporter,
        bc_api::FailureStageInfo::UnknownImporter
    )]
    #[case::importer(FailureStage::Importer, bc_api::FailureStageInfo::Importer)]
    #[case::engine(FailureStage::Engine, bc_api::FailureStageInfo::Engine)]
    #[case::source_changed(FailureStage::SourceChanged, bc_api::FailureStageInfo::SourceChanged)]
    fn every_failure_stage_crosses(
        #[case] stage: FailureStage,
        #[case] expected: bc_api::FailureStageInfo,
    ) {
        assert_eq!(bc_api::FailureStageInfo::from(stage), expected);
    }

    #[test]
    fn a_failure_keeps_the_batch_it_left_open() {
        let batch_id = ImportBatchId::new();
        let mut failure = ProfileFailure::new(FailureStage::Engine, "disk full");
        failure.batch_id = Some(batch_id.clone());

        assert_eq!(
            bc_api::ImportFailure::from(&failure),
            bc_api::ImportFailure::builder()
                .stage(bc_api::FailureStageInfo::Engine)
                .message("disk full".to_owned())
                .batch_id(batch_id.to_string())
                .build()
        );
    }

    #[test]
    fn a_result_carries_its_snapshot_path() {
        let batch_id = ImportBatchId::new();
        let fill = MetadataFill {
            transactions: 6,
            reconciled: 7,
            keys: vec![KeyFill {
                key: bc_models::MetaKey::new("card").expect("valid key"),
                added: 8,
                present: 9,
                differing: 10,
                ambiguous: 11,
                merged: 12,
                reserved: 13,
            }],
        };
        let outcome = ImportOutcome {
            batch_id: batch_id.clone(),
            new_transactions: 42,
            attached_postings: 3,
            skipped_postings: 4,
            unresolved_account_postings: 4,
            unresolved_commodity_postings: 0,
            other_skipped_postings: 0,
            skipped_rejected: 1,
            unresolved_accounts: vec!["Expenses:Dining".to_owned()],
            unresolved_commodities: Vec::new(),
            created_tags: vec!["shop".to_owned()],
            created_accounts: vec!["Expenses:Snacks".to_owned()],
            declared: declared(),
            charged_by_cause: vec![(SkipCause::UnresolvedAccount, 4)],
            diagnostics: Vec::new(),
            warnings: Vec::new(),
            balance_checks: vec![balance_check(BalanceCheckStatus::Differs)],
            metadata_fill: Some(fill),
            sources: vec![SourceOutcome::failed("statement.csv", "no header row")],
        };
        let path = Path::new("/backups/ledger/20260103-090000.pre-import.sqlite");

        let result = bc_api::ImportResult::from_outcome(&outcome, Some(path));

        assert_eq!(result.batch_id, batch_id.to_string());
        assert_eq!(result.declared, crossed_declared());
        assert_eq!(result.skips_by_cause, vec![cause("unresolved account", 4)]);
        assert_eq!(result.skipped_rejected, 1);
        assert_eq!(
            result.metadata_fill,
            Some(
                bc_api::MetadataFillInfo::builder()
                    .transactions(6)
                    .reconciled(7)
                    .keys(vec![
                        bc_api::KeyFillInfo::builder()
                            .key("card".to_owned())
                            .added(8)
                            .present(9)
                            .differing(10)
                            .ambiguous(11)
                            .merged(12)
                            .reserved(13)
                            .build()
                    ])
                    .build()
            )
        );
        assert_eq!(
            result.balance_checks,
            vec![bc_api::BalanceCheckInfo::from(&balance_check(
                BalanceCheckStatus::Differs
            ))]
        );
        assert_eq!(
            result.sources,
            vec![
                bc_api::SourceOutcomeInfo::builder()
                    .source("statement.csv".to_owned())
                    .status(bc_api::SourceStatusInfo::Failed {
                        reason: "no header row".to_owned(),
                    })
                    .build()
            ]
        );
        assert_eq!(
            result.snapshot.as_deref(),
            Some("/backups/ledger/20260103-090000.pre-import.sqlite")
        );
    }

    #[rstest]
    #[case::complete(true, false, bc_api::BatchState::Complete)]
    #[case::incomplete(false, false, bc_api::BatchState::Incomplete)]
    #[case::discarded(true, true, bc_api::BatchState::Discarded)]
    fn a_batch_state_follows_its_timestamps(
        #[case] finished: bool,
        #[case] discarded: bool,
        #[case] expected: bc_api::BatchState,
    ) {
        let info = bc_api::ImportBatchInfo::from_batch(&batch(finished, discarded), None, None);
        assert_eq!(info.state, expected);
    }

    #[test]
    fn a_discarded_batch_carries_its_profile_counts_and_discard() {
        let discarded = batch(true, true);
        let record = DiscardRecord {
            outcome: outcome(&discarded.id),
            discarded_at: at("2026-01-04T10:00:00Z"),
            snapshot: Some(PathBuf::from(
                "/backups/ledger/20260104-100000.pre-discard.sqlite",
            )),
        };

        let info =
            bc_api::ImportBatchInfo::from_batch(&discarded, Some("groceries"), Some(&record));

        assert_eq!(
            info,
            bc_api::ImportBatchInfo::builder()
                .id(discarded.id.to_string())
                .profile("groceries".to_owned())
                .importer("csv".to_owned())
                .started_at("2026-01-03T09:00:00Z".to_owned())
                .finished_at("2026-01-03T09:00:05Z".to_owned())
                .state(bc_api::BatchState::Discarded)
                .counts(
                    bc_api::BatchCounts::builder()
                        .new_transactions(42)
                        .attached_postings(3)
                        .skipped_postings(7)
                        .unresolved_account_postings(4)
                        .unresolved_commodity_postings(2)
                        .other_skipped_postings(1)
                        .build()
                )
                .discard(
                    bc_api::DiscardInfo::builder()
                        .counts(crossed_counts())
                        .discarded_at("2026-01-04T10:00:00Z".to_owned())
                        .snapshot("/backups/ledger/20260104-100000.pre-discard.sqlite".to_owned())
                        .build()
                )
                .build()
        );
    }

    #[test]
    fn a_dependant_crosses_as_strings() {
        let batch_id = ImportBatchId::new();
        let dependant = DiscardDependant {
            batch_id: batch_id.clone(),
            importer: "csv".to_owned(),
            started_at: at("2026-01-04T09:00:00Z"),
            postings: 3,
            transactions: 2,
            edited: 1,
        };

        assert_eq!(
            bc_api::DiscardDependant::from(&dependant),
            bc_api::DiscardDependant::builder()
                .batch_id(batch_id.to_string())
                .importer("csv".to_owned())
                .started_at("2026-01-04T09:00:00Z".to_owned())
                .postings(3)
                .transactions(2)
                .edited(1)
                .build()
        );
    }
}
