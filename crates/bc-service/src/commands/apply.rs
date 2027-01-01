//! Command handler for applying an edited working export.
//!
//! The client sends the file and its sidecar as text. The beancount plugin
//! reads the file from a private directory that holds nothing else, so no
//! directive in it reaches another file.

#[cfg(unix)]
use std::fs::Permissions;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use bc_api::ApplyAction;
use bc_api::ApplyLine;
use bc_api::ApplyTotals;
use bc_api::BcError;
use bc_api::Reply;
use bc_api::Warning;
use bc_api::WarningKind;
use bc_api::commands;
use bc_core::Directive;
use bc_core::ImportConfig;
use bc_core::ImportOutput;
use bc_core::Importer as _;
use bc_core::RawTransaction;
use bc_core::roundtrip::Action;
use bc_core::roundtrip::ApplyOutcome;
use bc_core::roundtrip::ApplyPlan;
use bc_core::roundtrip::Review;
use bc_core::roundtrip::Sidecar;
use bc_core::roundtrip::SkipReason;
use bc_core::roundtrip::Stopped;
use bc_models::Amount;
use bc_models::Quote;
use bc_plugins::PluginImporter;
use jiff::civil::Date;
use tempfile::TempDir;

use crate::AppState;
use crate::Handle;
use crate::commands::export::plugin;
use crate::commands::record::check_spread;
use crate::commands::record::settle_figures;
use crate::currencies::Currencies;

/// The plugin that reads a working export back.
const FORMAT: &str = "beancount";

/// The name the uploaded text is stored under while the plugin reads it.
const UPLOAD: &str = "bc-apply-upload.bean";

/// Applies an edited working export as one import batch.
///
/// A dry run writes nothing and takes no backup. A real run takes one
/// pre-import backup before its first write, when `backup.auto-pre-import` is
/// on and the plan writes anything.
///
/// # Errors
///
/// Returns [`BcError::Preflight`] listing every problem, one per line, when
/// the file is refused whole and nothing was written. Returns
/// [`BcError::Validation`] for a sidecar that cannot be read or when the
/// beancount plugin is not loaded. Returns [`BcError::Internal`] if the
/// backup or the ledger fails; when some transactions were already written,
/// the text names the batch holding them.
impl Handle<commands::ApplyTransactions> for AppState {
    async fn handle(
        &self,
        args: commands::ApplyTransactionsArgs,
    ) -> Result<Reply<bc_api::ApplyReport>, BcError> {
        let commands::ApplyTransactionsArgs {
            file_name,
            contents,
            sidecar: sidecar_text,
            dry_run,
            flag,
        } = args;
        let sidecar = Sidecar::parse(&sidecar_text)?;
        let mut output = parse(self, contents, &file_name).await?;
        if let Err(refused) = self.round_trip.check_sidecar(&sidecar).await? {
            return Err(refuse(&refused.problems));
        }
        let currencies = Currencies::load(&self.commodities).await?;
        let figures = settle(&currencies, &mut output, &sidecar);
        let plan = match self.round_trip.plan_file(&output, &sidecar).await? {
            Ok(plan) if figures.is_empty() => plan,
            Ok(_) => return Err(refuse(&figures)),
            Err(mut refused) => {
                refused.problems.extend(figures);
                return Err(refuse(&refused.problems));
            }
        };
        let mut lines = lines(&output, &plan);

        if dry_run {
            let mut totals = ApplyTotals::default();
            for line in &lines {
                totals.count(line.action);
            }
            return Ok(report(None, lines, totals, plan.warnings));
        }

        if self.auto_pre_import && writes(&plan) {
            let taken = self
                .backup
                .backup(bc_core::BackupKind::PreImport, None)
                .await?;
            tracing::info!(path = %taken.path.display(), "pre-import snapshot taken");
        }
        let review = if flag { Review::Flag } else { Review::Keep };
        let outcome = self.round_trip.apply(plan, review).await.map_err(stopped)?;
        for refusal in &outcome.refused {
            if let Some(line) = lines.get_mut(refusal.index) {
                line.action = ApplyAction::Refused;
                line.reason = Some(refusal.reason.clone());
            }
        }
        let totals = applied(&outcome)?;
        Ok(report(
            outcome.batch_id.map(|id| id.to_string()),
            lines,
            totals,
            outcome.warnings,
        ))
    }
}

// MARK: Reading the file

/// Parses `contents` with the beancount plugin.
///
/// # Arguments
///
/// * `state` - Shared application state.
/// * `contents` - The file's text.
/// * `file_name` - What locations and problems call the file.
///
/// # Returns
///
/// The parsed file.
///
/// # Errors
///
/// Returns [`BcError::Validation`] when the plugin is not loaded,
/// [`BcError::Preflight`] when it rejects the file, or [`BcError::Internal`]
/// when the text cannot be stored for it.
async fn parse(
    state: &AppState,
    contents: String,
    file_name: &str,
) -> Result<ImportOutput, BcError> {
    let plugin = plugin(state, FORMAT)
        .ok_or_else(|| BcError::Validation(format!("the {FORMAT} plugin is not loaded")))?;
    // The plugin is a synchronous Wasmtime call over the whole file; run
    // inline it would stall the caller's runtime.
    let parsed = tokio::task::spawn_blocking(move || parse_upload(&plugin, &contents))
        .await
        .map_err(|join| BcError::Internal(format!("reading the file failed: {join}")))?
        .map_err(|e| BcError::Internal(format!("cannot store the file to read it: {e}")))?;

    let renamed = |text: &str| text.replace(UPLOAD, file_name);
    let mut output = parsed.map_err(|error| refuse(&[renamed(&error.to_string())]))?;
    for source in &mut output.sources {
        source.source.display = renamed(&source.source.display);
    }
    for raw in transactions_mut(&mut output) {
        if let Some(location) = raw.source_location.as_mut() {
            location.display = renamed(&location.display);
        }
    }
    Ok(output)
}

/// Stores `contents` in a private directory of its own and has `plugin` read
/// it with that directory as its only file access.
///
/// The directory is gone when this returns, whatever the plugin did.
///
/// # Errors
///
/// Returns the I/O error if the directory or the file cannot be written.
fn parse_upload(
    plugin: &PluginImporter,
    contents: &str,
) -> std::io::Result<Result<ImportOutput, bc_core::ImportError>> {
    let dir = private_dir(&std::env::temp_dir(), "bc-apply-")?;
    std::fs::write(dir.path().join(UPLOAD), contents)?;
    let config = ImportConfig::from_value(serde_json::json!({ "source_file": UPLOAD }));
    let parsed = plugin
        .with_documents_root(dir.path().to_path_buf())
        .import(&config);
    if let Err(e) = dir.close() {
        tracing::warn!(error = %e, "could not remove the uploaded file's directory");
    }
    Ok(parsed)
}

/// Creates an empty directory under `parent` that only this user can open.
///
/// # Arguments
///
/// * `parent` - Where to create it.
/// * `prefix` - Start of its name.
///
/// # Returns
///
/// The directory, which is removed when the value is dropped.
///
/// # Errors
///
/// Returns the I/O error if it cannot be created.
pub(crate) fn private_dir(parent: &Path, prefix: &str) -> std::io::Result<TempDir> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(prefix);
    #[cfg(unix)]
    builder.permissions(Permissions::from_mode(0o700));
    builder.tempdir_in(parent)
}

/// The transactions of `output`, in file order.
fn transactions_mut(output: &mut ImportOutput) -> impl Iterator<Item = &mut RawTransaction> {
    output.directives.iter_mut().filter_map(|directive| {
        if let Directive::Transaction(ref mut raw) = *directive {
            Some(raw)
        } else {
            None
        }
    })
}

/// Builds the error refusing the whole file, with one problem per line.
fn refuse(problems: &[String]) -> BcError {
    let lines: Vec<String> = problems
        .iter()
        .map(|problem| problem.lines().collect::<Vec<_>>().join(" "))
        .collect();
    BcError::Preflight(lines.join("\n"))
}

// MARK: Currencies and spreads

/// The figures and spreads a transaction was exported with. Each excuses one
/// identical figure or spread of the file from the checks.
#[derive(Default)]
struct Exported {
    /// The postings' amounts.
    amounts: Vec<Amount>,
    /// The postings' prices.
    prices: Vec<Quote>,
    /// The postings' cost bases.
    costs: Vec<Quote>,
    /// The postings' spreads.
    spreads: Vec<(Option<Date>, Option<Date>)>,
}

impl Exported {
    /// Collects what `transaction` states.
    fn from_transaction(transaction: &bc_models::Transaction) -> Self {
        let postings = transaction.postings();
        Self {
            amounts: postings
                .iter()
                .filter_map(|leg| leg.amount().cloned())
                .collect(),
            prices: postings
                .iter()
                .filter_map(|leg| leg.price().cloned())
                .collect(),
            costs: postings
                .iter()
                .filter_map(|leg| leg.cost().map(|cost| cost.basis().clone()))
                .collect(),
            spreads: postings
                .iter()
                .map(|leg| (leg.spread_from(), leg.spread_until()))
                .collect(),
        }
    }
}

/// Takes one entry equal to `stated` out of `exported`.
///
/// # Returns
///
/// Whether there was one.
fn take<T>(exported: &mut Vec<T>, stated: &T) -> bool
where
    T: PartialEq,
{
    exported
        .iter()
        .position(|stored| stored == stated)
        .map(|index| exported.swap_remove(index))
        .is_some()
}

/// Rewrites each currency of the file to its registered spelling and checks
/// each spread.
///
/// A figure or spread the transaction already had at export is left as it is,
/// so an old currency that is not registered does not stop an edit elsewhere
/// in the transaction. A forged sidecar gains nothing by it: apply writes only
/// while the stored transaction equals the sidecar's.
///
/// # Arguments
///
/// * `currencies` - The registered currencies.
/// * `output` - The parsed file, rewritten in place.
/// * `sidecar` - The export's sidecar.
///
/// # Returns
///
/// Every problem found, naming the transaction's place in the file and the
/// posting.
fn settle(currencies: &Currencies, output: &mut ImportOutput, sidecar: &Sidecar) -> Vec<String> {
    let mut problems = Vec::new();
    for raw in transactions_mut(output) {
        let mut exported = raw
            .native
            .as_ref()
            .and_then(|native| native.handle.as_deref())
            .and_then(|handle| sidecar.entry(handle))
            .map_or_else(Exported::default, |entry| {
                Exported::from_transaction(&entry.transaction)
            });
        let place = raw.source_location.as_ref().map_or_else(
            || format!("{} {}", raw.date, raw.description),
            |location| location.display.clone(),
        );
        for (position, leg) in (1_usize..).zip(&mut raw.postings) {
            let label = format!("{place}: posting {position} ({})", leg.account);
            let mut note = |checked: Result<(), BcError>| match checked {
                Ok(()) => {}
                Err(BcError::Validation(detail)) => problems.push(detail),
                Err(other) => problems.push(other.to_string()),
            };
            if let Some(ref mut amount) = leg.amount
                && !take(&mut exported.amounts, amount)
            {
                let mut stated = bc_api::Amount::from(&*amount);
                note(settle_figures(
                    currencies,
                    &label,
                    Some(&mut stated),
                    None,
                    None,
                ));
                *amount = Amount::from(&stated);
            }
            if let Some(ref mut price) = leg.price
                && !take(&mut exported.prices, price)
            {
                let mut stated = bc_api::Quote::from(&*price);
                note(settle_figures(
                    currencies,
                    &label,
                    None,
                    Some(&mut stated),
                    None,
                ));
                *price = Quote::from(&stated);
            }
            if let Some(ref mut cost) = leg.cost
                && !take(&mut exported.costs, cost.basis())
            {
                let mut stated = bc_api::Cost::from(&*cost);
                note(settle_figures(
                    currencies,
                    &label,
                    None,
                    None,
                    Some(&mut stated.basis),
                ));
                *cost = bc_models::Cost::from(&stated);
            }
            if let Some(ref native) = leg.native {
                let spread = (native.spread_from, native.spread_until);
                if !take(&mut exported.spreads, &spread) {
                    note(check_spread(&label, spread.0, spread.1));
                }
            }
        }
    }
    problems
}

// MARK: Report

/// Whether `plan` writes anything.
fn writes(plan: &ApplyPlan) -> bool {
    plan.actions.iter().any(|action| {
        matches!(
            *action,
            Action::Edit { .. } | Action::Create { .. } | Action::Delete { .. }
        )
    })
}

/// One line per action in `plan`, headed by the file transaction it is for.
///
/// The plan holds one action per file transaction, in file order.
fn lines(output: &ImportOutput, plan: &ApplyPlan) -> Vec<ApplyLine> {
    let raws = output.directives.iter().filter_map(|directive| {
        if let Directive::Transaction(ref raw) = *directive {
            Some(raw)
        } else {
            None
        }
    });
    plan.actions
        .iter()
        .zip(raws)
        .map(|(action, raw)| {
            let (fate, handle, reason) = match *action {
                Action::Skip { ref handle, reason } => {
                    (ApplyAction::Skip, handle.clone(), Some(skip_reason(reason)))
                }
                Action::Edit { ref handle, .. } => (ApplyAction::Edit, Some(handle.clone()), None),
                Action::Delete { ref handle, .. } => {
                    (ApplyAction::Delete, Some(handle.clone()), None)
                }
                Action::Refuse {
                    ref handle,
                    ref reason,
                } => (ApplyAction::Refused, handle.clone(), Some(reason.clone())),
                Action::Create { .. } | _ => (ApplyAction::Create, None, None),
            };
            ApplyLine::builder()
                .action(fate)
                .maybe_handle(handle)
                .date(raw.date)
                .description(raw.description.clone())
                .maybe_reason(reason)
                .build()
        })
        .collect()
}

/// Why a skip writes nothing.
fn skip_reason(reason: SkipReason) -> String {
    match reason {
        SkipReason::AlreadyApplied => "already applied",
        SkipReason::Unchanged | _ => "unchanged",
    }
    .to_owned()
}

/// Counts what a run did.
///
/// # Errors
///
/// Returns [`BcError::Internal`] for a count past the range of `u64`.
fn applied(outcome: &ApplyOutcome) -> Result<ApplyTotals, BcError> {
    let count = |n: usize| u64::try_from(n).map_err(|e| BcError::Internal(e.to_string()));
    let mut totals = ApplyTotals::default();
    totals.edited = count(outcome.edited)?;
    totals.created = count(outcome.created)?;
    totals.deleted = count(outcome.deleted)?;
    totals.skipped = count(outcome.skipped)?;
    totals.refused = count(outcome.refused.len())?;
    Ok(totals)
}

/// Assembles the reply.
fn report(
    batch: Option<String>,
    lines: Vec<ApplyLine>,
    totals: ApplyTotals,
    warnings: Vec<String>,
) -> Reply<bc_api::ApplyReport> {
    Reply::with_warnings(
        bc_api::ApplyReport::builder()
            .maybe_batch_id(batch)
            .lines(lines)
            .totals(totals)
            .build(),
        warnings
            .into_iter()
            .map(|text| Warning::new(WarningKind::AppliedTransaction, None, text)),
    )
}

/// Maps a run that stopped part-way, naming the batch when one is open.
fn stopped(stop: Stopped) -> BcError {
    if stop.batch.is_some() {
        BcError::Internal(stop.to_string())
    } else {
        (*stop.error).into()
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_api::BcError;
    use bc_core::Directive;
    use bc_core::ImportOutput;
    use bc_core::NativePosting;
    use bc_core::NativeTransaction;
    use bc_core::RawPosting;
    use bc_core::RawTransaction;
    use bc_core::SourceLocation;
    use bc_core::roundtrip::Sidecar;
    use bc_core::roundtrip::SidecarEntry;
    use bc_core::roundtrip::Stopped;
    use bc_models::AccountId;
    use bc_models::Amount;
    use bc_models::Commodity;
    use bc_models::Cost;
    use bc_models::ImportBatchId;
    use bc_models::Posting;
    use bc_models::PostingId;
    use bc_models::Quote;
    use bc_models::Reconciliation;
    use bc_models::Transaction;
    use bc_models::TransactionId;
    use jiff::Timestamp;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;

    use super::settle;
    use super::stopped;
    use super::transactions_mut;
    use crate::currencies::Currencies;

    /// A currency no registry in these tests holds.
    const OLD: &str = "XYZ";

    /// The day of every transaction.
    const DAY: jiff::civil::Date = date(2026, 3, 1);

    /// A leg of the file, to `account`.
    fn leg(account: &str, value: Decimal, code: &str) -> RawPosting {
        RawPosting::builder()
            .account(account)
            .amount(Amount::new(value, code))
            .build()
    }

    /// A leg accruing from `from` until `until`.
    fn spread(from: jiff::civil::Date, until: jiff::civil::Date) -> RawPosting {
        let mut spread = leg("Expenses:Rent", dec!(10), "AUD");
        spread.native = Some(
            NativePosting::builder()
                .spread_from(from)
                .spread_until(until)
                .build(),
        );
        spread
    }

    /// A leg of 1 AUD priced at 5 and held at 7 of `code`.
    fn quoted(code: &str) -> RawPosting {
        let mut quoted = leg("Assets:Shares", dec!(1), "AUD");
        quoted.price = Some(Quote::PerUnit(Amount::new(dec!(5), code)));
        quoted.cost = Some(
            Cost::builder()
                .basis(Quote::Total(Amount::new(dec!(7), code)))
                .build(),
        );
        quoted
    }

    /// Settles `legs`, the file's transaction `a1b` on line 12, exported with
    /// one posting per leg of `exported`. An empty `exported` makes the
    /// transaction a new one.
    fn settled(
        exported: &[RawPosting],
        legs: Vec<RawPosting>,
    ) -> (Vec<String>, Vec<Option<Amount>>) {
        let registry = [Commodity::builder().code("AUD").decimals(2).build()];
        let currencies = Currencies::from(bc_core::CommodityResolver::from_commodities(&registry));
        let stored = Transaction::builder()
            .id(TransactionId::new())
            .date(DAY)
            .description("Supermarket")
            .reconciliation(Reconciliation::Reconciled)
            .created_at(Timestamp::UNIX_EPOCH)
            .postings(
                exported
                    .iter()
                    .map(|raw| {
                        Posting::builder()
                            .id(PostingId::new())
                            .account_id(AccountId::new())
                            .maybe_amount(raw.amount.clone())
                            .maybe_price(raw.price.clone())
                            .maybe_cost(raw.cost.clone())
                            .maybe_spread_from(raw.native.as_ref().and_then(|n| n.spread_from))
                            .maybe_spread_until(raw.native.as_ref().and_then(|n| n.spread_until))
                            .build()
                    })
                    .collect(),
            )
            .build();
        let sidecar = Sidecar::new(
            "ledger".to_owned(),
            Timestamp::UNIX_EPOCH,
            0,
            vec![SidecarEntry::new("a1b".to_owned(), stored)],
        );
        let handle = (!exported.is_empty()).then(|| "a1b".to_owned());
        let raw = RawTransaction::builder()
            .date(DAY)
            .description("Supermarket")
            .source_location(SourceLocation::builder().display("slice.bean:12").build())
            .native(NativeTransaction::builder().maybe_handle(handle).build())
            .postings(legs)
            .build();
        let mut output = ImportOutput::new(vec![Directive::Transaction(raw)], Vec::new());

        let problems = settle(&currencies, &mut output, &sidecar);

        let amounts = transactions_mut(&mut output)
            .flat_map(|settled| settled.postings.iter().map(|leg| leg.amount.clone()))
            .collect();
        (problems, amounts)
    }

    #[rstest]
    #[case::as_exported(vec![leg("Assets:Bank", dec!(5.00), OLD)], &[])]
    #[case::moved_to_another_account(vec![leg("Expenses:Food", dec!(5), OLD)], &[])]
    #[case::beside_a_new_posting(
        vec![leg("Expenses:Food", dec!(1), "AUD"), leg("Assets:Bank", dec!(5), OLD)],
        &[]
    )]
    #[case::changed(vec![leg("Assets:Bank", dec!(6), OLD)], &["posting 1 (Assets:Bank)"])]
    #[case::repeated(
        vec![leg("Assets:Bank", dec!(5), OLD), leg("Expenses:Food", dec!(5), OLD)],
        &["posting 2 (Expenses:Food)"]
    )]
    #[case::split(
        vec![leg("Assets:Bank", dec!(3), OLD), leg("Expenses:Food", dec!(2), OLD)],
        &["posting 1 (Assets:Bank)", "posting 2 (Expenses:Food)"]
    )]
    fn an_unregistered_currency_stays_only_on_the_figure_that_had_it(
        #[case] legs: Vec<RawPosting>,
        #[case] refused: &[&str],
    ) {
        let stated: Vec<Option<Amount>> = legs.iter().map(|leg| leg.amount.clone()).collect();

        let (problems, amounts) = settled(&[leg("Assets:Bank", dec!(5.00), OLD)], legs);

        let expected: Vec<String> = refused
            .iter()
            .map(|posting| {
                format!(
                    "slice.bean:12: {posting}: currency 'XYZ' does not exist; create it first, in \
                     the currency settings or with `borrow-checker commodity create`"
                )
            })
            .collect();
        assert_eq!(problems, expected);
        assert_eq!(amounts, stated);
    }

    #[rstest]
    #[case::as_exported(&[quoted(OLD)], quoted(OLD), 0)]
    #[case::newly_stated(&[quoted("AUD")], quoted(OLD), 2)]
    #[case::in_a_new_transaction(&[], quoted(OLD), 2)]
    fn a_price_and_a_cost_are_checked_like_an_amount(
        #[case] exported: &[RawPosting],
        #[case] stated: RawPosting,
        #[case] problems: usize,
    ) {
        assert_eq!(settled(exported, vec![stated]).0.len(), problems);
    }

    #[test]
    fn a_new_figure_takes_the_registered_spelling() {
        let (problems, amounts) = settled(&[], vec![leg("Assets:Bank", dec!(5), "aud")]);

        assert_eq!(problems, Vec::<String>::new());
        assert_eq!(amounts, vec![Some(Amount::new(dec!(5), "AUD"))]);
    }

    #[rstest]
    #[case::as_exported(&[spread(date(2026, 4, 1), date(2026, 3, 1))], &[])]
    #[case::newly_stated(
        &[spread(date(2026, 3, 1), date(2026, 4, 1))],
        &["slice.bean:12: posting 1 (Expenses:Rent): the spread starts on 2026-04-01, after it \
           ends on 2026-03-01"]
    )]
    fn an_inverted_spread_stays_only_where_it_was(
        #[case] exported: &[RawPosting],
        #[case] refused: &[&str],
    ) {
        let (problems, _) = settled(exported, vec![spread(date(2026, 4, 1), date(2026, 3, 1))]);

        assert_eq!(problems, refused);
    }

    #[test]
    fn a_run_stopped_part_way_names_its_batch() {
        let batch = ImportBatchId::new();
        let error = bc_core::BcError::BadData("a damaged row".to_owned());

        let BcError::Internal(text) = stopped(Stopped::new(Some(batch.clone()), error)) else {
            panic!("an internal error");
        };

        assert!(text.contains("a damaged row"), "{text}");
        assert!(text.contains(&format!("import discard {batch}")), "{text}");
    }

    #[cfg(unix)]
    #[test]
    fn the_upload_directory_is_readable_only_by_its_user() {
        use std::os::unix::fs::PermissionsExt as _;

        let parent = tempfile::tempdir().expect("tempdir");
        let dir = super::private_dir(parent.path(), "bc-apply-").expect("directory");
        let mode = std::fs::metadata(dir.path())
            .expect("metadata")
            .permissions()
            .mode();

        assert_eq!(mode & 0o777, 0o700);
    }
}
