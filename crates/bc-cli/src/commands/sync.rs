//! `sync` runs one import profile or every profile.
//!
//! `import run` is the detailed single-profile tool. This is the sweep: one
//! row per profile, blockers under each row in a dry run, a totals line, and
//! the snapshot path when one was taken.

use core::fmt::Write as _;

use bc_api::ProfileOutcome;
use bc_api::commands;

use crate::backend::SERVER_PATH;
use crate::commands::import::balance_lines;
use crate::commands::import::batch_left_open;
use crate::commands::import::failed_sources;
use crate::commands::import::files_failed_summary;
use crate::commands::import::plural;
use crate::context::AppContext;
use crate::error::CliError;
use crate::error::CliResult;
use crate::output::emit;

/// Arguments for `sync`.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
#[command(group = clap::ArgGroup::new("target").required(true))]
pub struct Args {
    /// Run one profile, by name.
    #[arg(long, value_name = "NAME", group = "target")]
    pub profile: Option<String>,

    /// Run every profile, in name order.
    #[arg(long, group = "target")]
    pub all: bool,

    /// Report what each profile would do, without writing anything.
    ///
    /// Takes no snapshot and opens no batch. Exits non-zero when any profile
    /// has a blocker — a source file the importer could not read or parse,
    /// an unresolved account, an unresolved commodity, or a posting skipped
    /// for any other cause — so a script can gate on it.
    #[arg(long)]
    pub dry_run: bool,
}

/// Executes `sync`.
///
/// # Arguments
///
/// * `args` - The parsed arguments.
/// * `ctx` - The shared application context.
///
/// # Errors
///
/// Returns [`CliError`] if `--profile` names no profile or the snapshot cannot
/// be written. After the report it returns what [`exit_error`] makes of the
/// sweep.
#[inline]
pub async fn execute(args: Args, ctx: &AppContext) -> CliResult<()> {
    let single = args.profile.is_some();
    let dry_run = args.dry_run;
    let reply = ctx
        .backend
        .call::<commands::SyncProfiles>(commands::SyncProfilesArgs {
            profile: args.profile,
            dry_run,
            fill_metadata: false,
        })
        .await?;
    emit(ctx, &reply, |report| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            print!("{}", render(report, dry_run));
        }
    })?;
    if reply.value.snapshot.is_some() {
        ctx.backend.note_if_remote(SERVER_PATH);
    }
    exit_error(&reply.value, single).map_or(Ok(()), Err)
}

// MARK: Exit

/// What a sweep's profiles came to, for the totals line and the exit code.
struct Tally {
    /// Profiles that produced nothing, or stopped part-way.
    failed: usize,
    /// Planned profiles with at least one blocker.
    blocked: usize,
    /// Source files that failed, in committed and planned profiles alike.
    failed_files: usize,
    /// Those of a committed profile, whose other files are now stored.
    committed_failed_files: usize,
}

impl Tally {
    /// Counts the outcomes in `report`.
    fn of(report: &bc_api::SyncReport) -> Self {
        let mut tally = Self {
            failed: 0,
            blocked: 0,
            failed_files: 0,
            committed_failed_files: 0,
        };
        for run in &report.profiles {
            match &run.outcome {
                ProfileOutcome::Committed { result, .. } => {
                    let files = failed_sources(&result.sources).count();
                    tally.failed_files = tally.failed_files.saturating_add(files);
                    tally.committed_failed_files =
                        tally.committed_failed_files.saturating_add(files);
                }
                ProfileOutcome::Planned { preview, blockers } => {
                    let files = failed_sources(&preview.sources).count();
                    tally.failed_files = tally.failed_files.saturating_add(files);
                    if !blockers.is_empty() {
                        tally.blocked = tally.blocked.saturating_add(1);
                    }
                }
                ProfileOutcome::Failed { .. } | _ => {
                    tally.failed = tally.failed.saturating_add(1);
                }
            }
        }
        tally
    }
}

/// The error `import run` and `sync` return after printing `report`, or
/// `None` for exit 0.
///
/// One failed profile under `import run` or `sync --profile` is the command's
/// own error, so it keeps the exit code of the ledger error behind it. A
/// sweep's failures share exit code 1, since several profiles have no single
/// error to forward. A blocked dry run exits 1 too: a script gates the real
/// run on it.
///
/// A committed profile that skipped legs is reported, not fatal. The re-run
/// after `account create` attaches them. One that could not read a file is
/// not fatal either, but its rows are missing, so it earns
/// [`CliError::FilesFailed`].
///
/// # Arguments
///
/// * `report` - What the command printed.
/// * `single` - Whether the user named one profile.
///
/// # Returns
///
/// The error to exit with. Committed batches stay committed either way.
pub(crate) fn exit_error(report: &bc_api::SyncReport, single: bool) -> Option<CliError> {
    if single
        && let [
            bc_api::ProfileRun {
                outcome: ProfileOutcome::Failed { failure },
                ..
            },
        ] = report.profiles.as_slice()
    {
        return Some(failure_error(failure));
    }
    let tally = Tally::of(report);
    let files = tally.committed_failed_files;
    let files_failed = || format!("{} failed to import", plural(files, "file"));
    let mut parts = Vec::new();
    if tally.failed > 0 {
        parts.push(format!("{} failed", plural(tally.failed, "profile")));
    }
    if tally.blocked > 0 {
        parts.push(format!("{} blocked", plural(tally.blocked, "profile")));
    }
    if parts.is_empty() {
        return (files > 0).then(|| CliError::FilesFailed(files_failed()));
    }
    if files > 0 {
        parts.push(files_failed());
    }
    Some(CliError::Arg(parts.join(", ")))
}

/// Maps one profile's failure to the error the command exits with.
///
/// A ledger error keeps its exit code. A failure without one names the
/// importer's own complaint.
fn failure_error(failure: &bc_api::ImportFailure) -> CliError {
    match (&failure.error, &failure.stage) {
        (Some(error), _) => CliError::Service(error.clone()),
        (None, bc_api::FailureStageInfo::Importer) => {
            CliError::Arg(format!("import error: {}", failure.message))
        }
        (None, _) => CliError::Arg(failure.message.clone()),
    }
}

// MARK: Report

/// Width of the numeric columns.
const NUM_WIDTH: usize = 8;

/// The heading a file that did not parse prints under.
const UNREADABLE_LABEL: &str = "unreadable file";

/// The heading a blocker's items print under.
fn blocker_label(kind: bc_api::ImportBlockerKind) -> &'static str {
    match kind {
        bc_api::ImportBlockerKind::UnreadableFiles => UNREADABLE_LABEL,
        bc_api::ImportBlockerKind::UnresolvedAccount => "unresolved account",
        bc_api::ImportBlockerKind::UnresolvedCommodity => "unresolved commodity",
        bc_api::ImportBlockerKind::OtherSkips | _ => "other skips",
    }
}

/// The name a failed row gives the stage that failed.
fn stage_label(stage: &bc_api::FailureStageInfo) -> &'static str {
    match stage {
        bc_api::FailureStageInfo::UnknownImporter => "unknown_importer",
        bc_api::FailureStageInfo::Importer => "importer",
        bc_api::FailureStageInfo::SourceChanged => "source_changed",
        bc_api::FailureStageInfo::Engine | _ => "engine",
    }
}

/// The four numbers a profile's row starts with.
struct Counts {
    /// Transactions created.
    transactions: u64,
    /// Legs attached to earlier runs' transactions.
    attached: u64,
    /// Postings skipped, whatever the cause.
    skipped: u64,
    /// Advisory warnings raised.
    warnings: usize,
}

impl Counts {
    /// Renders the four columns.
    fn columns(&self) -> String {
        format!(
            "{:>NUM_WIDTH$}  {:>NUM_WIDTH$}  {:>NUM_WIDTH$}  {:>NUM_WIDTH$}",
            self.transactions, self.attached, self.skipped, self.warnings
        )
    }
}

/// Renders `  1 of 6 files failed` to end a row, or nothing when none did.
fn files_suffix(sources: &[bc_api::SourceOutcomeInfo]) -> String {
    files_failed_summary(sources).map_or_else(String::new, |summary| format!("  {summary}"))
}

/// The drift warnings among `warnings`, then the lines of `checks`.
fn balance_findings(
    warnings: &[bc_api::Warning],
    checks: &[bc_api::BalanceCheckInfo],
) -> impl Iterator<Item = String> {
    warnings
        .iter()
        .filter(|warning| warning.kind == bc_api::WarningKind::BalanceDrift)
        .map(|warning| warning.message.clone())
        .chain(balance_lines(checks))
        .map(|line| format!("    {line}"))
}

/// Renders the totals line: profiles, failures, blocks, then rows.
///
/// # Arguments
///
/// * `report` - What the sweep did.
/// * `dry_run` - Whether it only planned.
/// * `transactions` - Transactions across every row.
/// * `skipped` - Postings skipped across every row.
#[expect(
    clippy::let_underscore_must_use,
    reason = "write! to a String is infallible"
)]
fn total_line(
    report: &bc_api::SyncReport,
    dry_run: bool,
    transactions: u64,
    skipped: u64,
) -> String {
    let tally = Tally::of(report);
    let mut total = plural(report.profiles.len(), "profile");
    if tally.failed > 0 {
        let _ = write!(total, ", {} failed", tally.failed);
    }
    if tally.blocked > 0 {
        let _ = write!(total, ", {} blocked", tally.blocked);
    }
    if tally.failed_files > 0 {
        let _ = write!(total, ", {} failed", plural(tally.failed_files, "file"));
    }
    let verb = if dry_run {
        "would be imported"
    } else {
        "imported"
    };
    let _ = write!(
        total,
        ". {} {verb}, {} skipped.",
        plural(transactions, "transaction"),
        plural(skipped, "posting")
    );
    total
}

/// Renders the report, newline-terminated.
///
/// # Arguments
///
/// * `report` - What the sweep did.
/// * `dry_run` - Whether it only planned, which drops the batch column.
fn render(report: &bc_api::SyncReport, dry_run: bool) -> String {
    let name_width = report
        .profiles
        .iter()
        .map(|run| run.profile.chars().count())
        .chain(core::iter::once("profile".len()))
        .max()
        .unwrap_or_default();

    let mut lines = vec![format!(
        "{:<name_width$}  {:>NUM_WIDTH$}  {:>NUM_WIDTH$}  {:>NUM_WIDTH$}  {:>NUM_WIDTH$}{}",
        "profile",
        "txns",
        "attached",
        "skipped",
        "warnings",
        if dry_run { "" } else { "  batch" }
    )];

    let mut transactions = 0_u64;
    let mut skipped = 0_u64;
    for run in &report.profiles {
        let name = format!("{:<name_width$}", run.profile);
        match &run.outcome {
            ProfileOutcome::Committed { result, warnings } => {
                transactions = transactions.saturating_add(result.new_transactions);
                skipped = skipped.saturating_add(result.skipped_postings);
                let counts = Counts {
                    transactions: result.new_transactions,
                    attached: result.attached_postings,
                    skipped: result.skipped_postings,
                    warnings: warnings.len(),
                };
                lines.push(format!(
                    "{name}  {}  {}{}",
                    counts.columns(),
                    result.batch_id,
                    files_suffix(&result.sources)
                ));
                lines.extend(
                    failed_sources(&result.sources)
                        .map(|(source, why)| format!("    {UNREADABLE_LABEL:<22}{source}: {why}")),
                );
                lines.extend(balance_findings(warnings, &result.balance_checks));
            }
            ProfileOutcome::Planned { preview, blockers } => {
                transactions = transactions.saturating_add(preview.new_transactions);
                skipped = skipped.saturating_add(preview.skipped_postings);
                let counts = Counts {
                    transactions: preview.new_transactions,
                    attached: preview.attached_postings,
                    skipped: preview.skipped_postings,
                    warnings: preview.warnings.len(),
                };
                // Each failed file is listed below among the blockers.
                lines.push(format!(
                    "{name}  {}{}",
                    counts.columns(),
                    files_suffix(&preview.sources)
                ));
                for blocker in blockers {
                    let label = blocker_label(blocker.kind);
                    lines.extend(
                        blocker
                            .items
                            .iter()
                            .map(|item| format!("    {label:<22}{item}")),
                    );
                }
                lines.extend(balance_findings(&preview.warnings, &preview.balance_checks));
            }
            ProfileOutcome::Failed { failure } => {
                let dash = format!("{:>NUM_WIDTH$}", "—");
                lines.push(format!(
                    "{name}  {dash}  {dash}  {dash}  {dash}  failed ({}): {}",
                    stage_label(&failure.stage),
                    failure.message
                ));
                if let Some(batch) = &failure.batch_id {
                    lines.push(format!("    {}", batch_left_open(batch)));
                }
            }
            _ => lines.push(format!("{name}  an outcome this version cannot show")),
        }
    }

    lines.push(String::new());
    lines.push(total_line(report, dry_run, transactions, skipped));
    if let Some(snapshot) = &report.snapshot {
        lines.push(format!("snapshot: {snapshot}"));
    }
    lines.push(String::new());
    lines.join("\n")
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_api::BcError;
    use bc_api::ProfileOutcome;
    use bc_api::ProfileRun;
    use bc_api::SyncReport;
    use clap::Parser as _;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use serde_json::Value;
    use serde_json::json;

    use super::Args;
    use super::exit_error;
    use super::render;
    use crate::commands::import::fixtures::plan;
    use crate::commands::import::fixtures::result;
    use crate::error::exit_code;

    /// Wrapper so `Args` can be parsed on its own.
    #[derive(Debug, clap::Parser)]
    struct Wrapper {
        #[command(flatten)]
        args: Args,
    }

    #[test]
    #[expect(
        clippy::assertions_on_result_states,
        reason = "Wrapper derives Debug for the CLI, which makes unwrap_err's bound \
                   satisfiable here; is_err reads as a parse-rejection check, not a \
                   value inspection"
    )]
    fn profile_and_all_are_mutually_exclusive() {
        assert!(Wrapper::try_parse_from(["bc", "--profile", "a", "--all"]).is_err());
    }

    #[test]
    #[expect(
        clippy::assertions_on_result_states,
        reason = "Wrapper derives Debug for the CLI, which makes unwrap/unwrap_err's bound \
                   satisfiable here; is_ok/is_err read as parse-outcome checks, not value \
                   inspection"
    )]
    fn one_of_profile_or_all_is_required() {
        assert!(Wrapper::try_parse_from(["bc"]).is_err());
        assert!(Wrapper::try_parse_from(["bc", "--all"]).is_ok());
        assert!(Wrapper::try_parse_from(["bc", "--profile", "a", "--dry-run"]).is_ok());
    }

    /// One profile's run.
    fn run(profile: &str, outcome: ProfileOutcome) -> ProfileRun {
        ProfileRun::builder()
            .profile(profile.to_owned())
            .importer("csv".to_owned())
            .outcome(outcome)
            .build()
    }

    /// A committed run of `transactions`, with `patch`'s fields replaced.
    fn committed(profile: &str, transactions: u64, patch: Value) -> ProfileRun {
        let mut wrote = result(patch);
        wrote.new_transactions = transactions;
        run(
            profile,
            ProfileOutcome::Committed {
                result: wrote,
                warnings: Vec::new(),
            },
        )
    }

    /// A dry run of `transactions` with `blockers`, with `patch`'s fields
    /// replaced.
    fn planned(profile: &str, transactions: u64, blockers: Value, patch: Value) -> ProfileRun {
        let mut preview = plan(patch);
        preview.new_transactions = transactions;
        run(
            profile,
            ProfileOutcome::Planned {
                preview,
                blockers: serde_json::from_value(blockers).expect("fixture matches ImportBlocker"),
            },
        )
    }

    /// A run that failed at `stage`.
    fn failed(
        profile: &str,
        stage: bc_api::FailureStageInfo,
        message: &str,
        error: Option<BcError>,
        batch: Option<&str>,
    ) -> ProfileRun {
        run(
            profile,
            ProfileOutcome::Failed {
                failure: bc_api::ImportFailure::builder()
                    .stage(stage)
                    .message(message.to_owned())
                    .maybe_error(error)
                    .maybe_batch_id(batch.map(str::to_owned))
                    .build(),
            },
        )
    }

    /// A run whose importer found no file.
    fn unreadable(profile: &str) -> ProfileRun {
        failed(
            profile,
            bc_api::FailureStageInfo::Importer,
            "no such file: nab.csv",
            None,
            None,
        )
    }

    /// A run the ledger stopped with `error`, after it opened a batch.
    fn stopped(profile: &str, error: BcError) -> ProfileRun {
        failed(
            profile,
            bc_api::FailureStageInfo::Engine,
            "database error: disk full",
            Some(error),
            Some("01ARZ3NDEKTSV4RRFFQ69G5FAV"),
        )
    }

    /// Six monthly files, the third failed.
    fn monthly_files() -> Value {
        let sources: Vec<Value> = (1_u64..=6)
            .map(|month| {
                let status = if month == 3 {
                    json!({ "kind": "failed", "reason": "bad value for field 'Date'" })
                } else {
                    json!({ "kind": "parsed", "directives": 1_u64 })
                };
                json!({ "source": format!("statements/2026-0{month}.csv"), "status": status })
            })
            .collect();
        json!({ "sources": sources })
    }

    /// The blocker a failed file gives a dry run.
    fn unreadable_file() -> Value {
        json!([{
            "kind": "unreadable_files",
            "items": ["statements/2026-03.csv: bad value for field 'Date'"],
        }])
    }

    /// A sweep over `runs`.
    fn sweep(runs: Vec<ProfileRun>, snapshot: Option<&str>) -> SyncReport {
        SyncReport::builder()
            .maybe_snapshot(snapshot.map(str::to_owned))
            .profiles(runs)
            .build()
    }

    /// The exit rules both commands share. `single` is `import run` and
    /// `sync --profile`. The other cases are `sync --all`.
    #[rstest]
    #[case::clean(true, vec![committed("a", 1, json!({}))], None)]
    #[case::no_profiles(false, vec![], None)]
    #[case::skipped_legs_are_reported(
        true,
        vec![committed("a", 1, json!({ "skipped_postings": 4_u64 }))],
        None
    )]
    #[case::clean_dry_run(true, vec![planned("a", 1, json!([]), json!({}))], None)]
    #[case::blocked_dry_run(
        true,
        vec![planned("a", 1, unreadable_file(), monthly_files())],
        Some((1_i32, "1 profile blocked"))
    )]
    #[case::failed_file(
        true,
        vec![committed("a", 1, monthly_files())],
        Some((5_i32, "1 file failed to import"))
    )]
    #[case::failed_file_in_a_sweep(
        false,
        vec![committed("a", 1, monthly_files()), committed("b", 1, json!({}))],
        Some((5_i32, "1 file failed to import"))
    )]
    #[case::one_importer_failure(
        true,
        vec![unreadable("a")],
        Some((1_i32, "import error: no such file: nab.csv"))
    )]
    #[case::one_missing_importer(
        true,
        vec![failed(
            "a",
            bc_api::FailureStageInfo::UnknownImporter,
            "no importer named 'ofx'",
            None,
            None,
        )],
        Some((1_i32, "no importer named 'ofx'"))
    )]
    #[case::one_ledger_error_keeps_its_code(
        true,
        vec![stopped("a", BcError::NotFound("row".to_owned()))],
        Some((2_i32, "not found: row"))
    )]
    #[case::a_ledger_error_in_a_sweep_of_one(
        false,
        vec![stopped("a", BcError::NotFound("row".to_owned()))],
        Some((1_i32, "1 profile failed"))
    )]
    #[case::a_failed_profile_outranks_a_failed_file(
        false,
        vec![committed("a", 1, monthly_files()), unreadable("b")],
        Some((1_i32, "1 profile failed, 1 file failed to import"))
    )]
    #[case::failed_and_blocked(
        false,
        vec![
            planned("a", 1, unreadable_file(), monthly_files()),
            unreadable("b"),
            unreadable("c"),
        ],
        Some((1_i32, "2 profiles failed, 1 profile blocked"))
    )]
    fn a_run_exits_by_its_worst_profile(
        #[case] single: bool,
        #[case] runs: Vec<ProfileRun>,
        #[case] expected: Option<(i32, &str)>,
    ) {
        let error = exit_error(&sweep(runs, None), single);

        assert_eq!(
            error.map(|e| (exit_code(&e), e.to_string())),
            expected.map(|(code, text)| (code, text.to_owned()))
        );
    }

    #[test]
    fn a_stopped_run_renders_the_batch_it_left_open() {
        let report = sweep(
            vec![
                committed("nab-credit", 88, json!({})),
                stopped("ubank-everyday", BcError::Internal("disk full".to_owned())),
            ],
            None,
        );
        insta::assert_snapshot!(render(&report, false));
    }

    #[test]
    fn a_failed_profile_renders_beside_one_that_committed() {
        let report = sweep(
            vec![
                unreadable("nab-credit"),
                committed("ubank-everyday", 412, json!({})),
            ],
            Some("/backups/db.pre-import.sqlite"),
        );
        insta::assert_snapshot!(render(&report, false));
    }

    #[test]
    fn a_dry_run_lists_blockers_under_each_row() {
        let blockers = json!([
            {
                "kind": "unresolved_account",
                "items": ["Expenses:Food:Cafes", "Income:Interest"],
            },
            { "kind": "other_skips", "items": ["ambiguous residual ×3"] },
        ]);
        let report = sweep(
            vec![
                planned(
                    "amp-saver",
                    31,
                    blockers,
                    json!({ "skipped_postings": 5_u64 }),
                ),
                planned("ubank-everyday", 412, json!([]), json!({})),
            ],
            None,
        );
        insta::assert_snapshot!(render(&report, true));
    }

    #[test]
    fn a_commit_sweep_names_each_failed_file() {
        let report = sweep(
            vec![
                committed("checking", 112, monthly_files()),
                committed("savings", 9, json!({})),
            ],
            None,
        );
        insta::assert_snapshot!(render(&report, false));
    }

    #[test]
    fn a_dry_run_counts_a_failed_file_on_the_row() {
        let report = sweep(
            vec![planned("checking", 112, unreadable_file(), monthly_files())],
            None,
        );
        insta::assert_snapshot!(render(&report, true));
    }

    #[test]
    fn a_sweep_prints_balance_drift_and_checks_under_the_row() {
        let check = |account: &str, status: Value| {
            json!({
                "account": account,
                "commodity": "AUD",
                "from": "2026-10-01",
                "to": "2026-10-31",
                "status": status,
            })
        };
        let mut checking = committed(
            "bank-a-checking",
            30,
            json!({
                "balance_checks": [
                    check("Assets:Savings", json!({ "kind": "agreed" })),
                    check(
                        "Assets:Nowhere",
                        json!({ "kind": "unchecked", "reason": "missing_account" }),
                    ),
                ],
            }),
        );
        if let ProfileOutcome::Committed { warnings, .. } = &mut checking.outcome {
            *warnings = vec![
                bc_api::Warning::new(
                    bc_api::WarningKind::BalanceDrift,
                    None,
                    "Assets:Bank AUD closing balance differs: source 100, ledger 90 (+10) at end of 2026-10-31",
                ),
                bc_api::Warning::new(
                    bc_api::WarningKind::PostingIntoArchivedAccount,
                    None,
                    "Assets:Bank is archived",
                ),
            ];
        }
        let report = sweep(
            vec![checking, committed("bank-b-savings", 12, json!({}))],
            None,
        );
        insta::assert_snapshot!(render(&report, false));
    }
}
