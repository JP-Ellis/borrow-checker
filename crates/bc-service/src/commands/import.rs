//! Command handlers for running import profiles and managing their batches.

use std::collections::HashMap;
use std::path::PathBuf;

use bc_api::BcError;
use bc_api::Reply;
use bc_core::api::ImportBatchInfoExt as _;
use bc_core::api::ImportPreviewExt as _;
use bc_core::api::ImportResultExt as _;

use crate::AppState;
use crate::Handle;

// MARK: Run

/// Dry-runs a profile and reports each row's fate.
///
/// A missing importer or an unparsable source is an `Ok`
/// [`bc_api::PreviewResult::Failed`], following the engine.
///
/// # Errors
///
/// Returns [`BcError::NotFound`] if no profile has that name, or
/// [`BcError::Internal`] if the run cannot start.
impl Handle<bc_api::commands::PreviewImport> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::PreviewImportArgs,
    ) -> Result<Reply<bc_api::PreviewResult>, BcError> {
        let bc_api::commands::PreviewImportArgs { profile } = args;
        Ok(Reply::new(match plan(self, profile).await? {
            Ok(preview) => bc_api::PreviewResult::Ready(preview),
            Err(failure) => bc_api::PreviewResult::Failed(failure),
        }))
    }
}

/// Runs a profile if its source still parses to the previewed fingerprint.
///
/// A changed source writes nothing, takes no snapshot, and returns
/// [`bc_api::CommitResult::Changed`] with a fresh preview.
///
/// # Errors
///
/// Returns [`BcError::Validation`] for a malformed fingerprint,
/// [`BcError::NotFound`] if no profile has that name, or
/// [`BcError::Internal`] if the run cannot start or the snapshot fails.
impl Handle<bc_api::commands::CommitImport> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::CommitImportArgs,
    ) -> Result<Reply<bc_api::CommitResult>, BcError> {
        let bc_api::commands::CommitImportArgs {
            profile,
            fingerprint,
        } = args;
        let expected = fingerprint
            .parse::<bc_core::SourceFingerprint>()
            .map_err(|e| {
                BcError::Validation(format!("malformed fingerprint '{fingerprint}': {e}"))
            })?;
        let report = self
            .engine
            .sync(
                bc_core::ImportSelection::One(profile.clone()),
                bc_core::ImportMode::Commit {
                    expect: Some(expected),
                },
            )
            .await?;
        let snapshot = report.snapshot.clone();
        let result = only_result(report)?;
        match result.result {
            Ok(bc_core::ProfileRun::Imported(outcome)) => Ok(Reply::with_warnings(
                bc_api::CommitResult::Imported(bc_api::ImportResult::from_outcome(
                    &outcome,
                    snapshot.as_deref(),
                )),
                &outcome.warnings,
            )),
            Ok(other) => Err(BcError::Internal(format!(
                "a commit returned a plan: {other:?}"
            ))),
            Err(failure) if failure.stage == bc_core::FailureStage::SourceChanged => {
                Ok(Reply::new(match plan(self, profile).await? {
                    Ok(preview) => bc_api::CommitResult::Changed(preview),
                    Err(fresh) => bc_api::CommitResult::Failed(fresh),
                }))
            }
            Err(failure) => Ok(Reply::new(bc_api::CommitResult::Failed(
                bc_api::ImportFailure::from(&failure),
            ))),
        }
    }
}

/// Runs one profile, or every one in name order.
///
/// A profile's own failure is part of the report, beside the batch of each
/// profile that did write. The engine raises an error only before its first
/// write, so an `Err` means the ledger is unchanged. Each run's warnings sit
/// in its [`bc_api::ProfileOutcome::Committed`], which names the profile they
/// concern.
///
/// # Errors
///
/// Returns [`BcError::NotFound`] if no profile has the given name, or
/// [`BcError::Internal`] if the profiles cannot be read or the snapshot
/// fails.
impl Handle<bc_api::commands::SyncProfiles> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::SyncProfilesArgs,
    ) -> Result<Reply<bc_api::SyncReport>, BcError> {
        let bc_api::commands::SyncProfilesArgs {
            profile,
            dry_run,
            fill_metadata,
        } = args;
        let selection =
            profile.map_or(bc_core::ImportSelection::All, bc_core::ImportSelection::One);
        let mode = if dry_run {
            bc_core::ImportMode::DryRun
        } else {
            bc_core::ImportMode::Commit { expect: None }
        };
        let report = if fill_metadata {
            self.engine.sync_filling_metadata(selection, mode).await?
        } else {
            self.engine.sync(selection, mode).await?
        };
        Ok(Reply::new(bc_api::SyncReport::from(&report)))
    }
}

/// Dry-runs `profile`.
///
/// # Arguments
///
/// * `state` - Shared services.
/// * `profile` - The profile's name.
///
/// # Returns
///
/// The preview, or the failure the engine carried.
///
/// # Errors
///
/// Returns [`BcError::NotFound`] if no profile has that name, or
/// [`BcError::Internal`] if a plan arrives without a fingerprint.
async fn plan(
    state: &AppState,
    profile: String,
) -> Result<Result<bc_api::ImportPreview, bc_api::ImportFailure>, BcError> {
    let report = state
        .engine
        .sync(
            bc_core::ImportSelection::One(profile),
            bc_core::ImportMode::DryRun,
        )
        .await?;
    let result = only_result(report)?;
    match result.result {
        Ok(bc_core::ProfileRun::Planned(planned)) => {
            let fingerprint = result.fingerprint.ok_or_else(|| {
                BcError::Internal("a planned run carried no source fingerprint".to_owned())
            })?;
            Ok(Ok(bc_api::ImportPreview::from_plan(
                &result.profile.name,
                fingerprint,
                &planned,
            )))
        }
        Ok(other) => Err(BcError::Internal(format!(
            "a dry run returned an outcome: {other:?}"
        ))),
        Err(failure) => Ok(Err(bc_api::ImportFailure::from(&failure))),
    }
}

/// Takes the one result a single-profile sweep yields.
///
/// # Errors
///
/// Returns [`BcError::Internal`] if the sweep yielded none.
fn only_result(report: bc_core::SyncReport) -> Result<bc_core::ProfileResult, BcError> {
    report
        .profiles
        .into_iter()
        .next()
        .ok_or_else(|| BcError::Internal("the engine returned no profile".to_owned()))
}

// MARK: Batches

/// Lists every import batch, newest first, naming each one's profile and
/// attaching each discard's record.
///
/// # Errors
///
/// Returns [`BcError::Validation`] if a stored row will not parse, or
/// [`BcError::Internal`] if the batches cannot be read.
impl Handle<bc_api::commands::ListImportBatches> for AppState {
    async fn handle(
        &self,
        _args: bc_api::commands::NoArgs,
    ) -> Result<Reply<Vec<bc_api::ImportBatchInfo>>, BcError> {
        let names: HashMap<bc_models::ProfileId, String> = self
            .profiles
            .list_all()
            .await?
            .into_iter()
            .map(|profile| (profile.id, profile.name))
            .collect();
        let discards: HashMap<bc_models::ImportBatchId, bc_core::DiscardRecord> = self
            .batches
            .discards()
            .await?
            .into_iter()
            .map(|record| (record.outcome.batch_id.clone(), record))
            .collect();
        Ok(Reply::new(
            self.batches
                .list()
                .await?
                .iter()
                .map(|batch| {
                    let profile = batch
                        .profile_id
                        .as_ref()
                        .and_then(|id| names.get(id))
                        .map(String::as_str);
                    bc_api::ImportBatchInfo::from_batch(batch, profile, discards.get(&batch.id))
                })
                .collect(),
        ))
    }
}

/// Computes what discarding a batch would do, in a rolled-back transaction.
///
/// A batch later runs built on is an `Ok`
/// [`bc_api::DiscardPreview::Blocked`] naming them.
///
/// # Errors
///
/// Returns [`BcError::Validation`] for a malformed id or a batch already
/// discarded, [`BcError::NotFound`] for an unknown batch, or
/// [`BcError::Internal`] on a database failure.
impl Handle<bc_api::commands::PreviewDiscard> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::BatchArgs,
    ) -> Result<Reply<bc_api::DiscardPreview>, BcError> {
        let bc_api::commands::BatchArgs { batch } = args;
        let id = parse_batch(&batch)?;
        match self.batches.preview_discard(&id).await {
            Ok(outcome) => Ok(Reply::new(bc_api::DiscardPreview::Ready {
                counts: bc_api::DiscardCounts::from(&outcome),
                snapshot_planned: self.auto_pre_discard,
            })),
            Err(bc_core::BcError::DiscardBlocked { dependants, .. }) => {
                Ok(Reply::new(bc_api::DiscardPreview::Blocked {
                    dependants: dependants
                        .iter()
                        .map(bc_api::DiscardDependant::from)
                        .collect(),
                }))
            }
            Err(other) => Err(other.into()),
        }
    }
}

/// Discards a batch, snapshotting first when `backup.auto-pre-discard` is on.
///
/// The refusals run before the snapshot, so an unknown, repeated or blocked
/// discard writes no database copy. A batch that becomes blocked between that
/// check and the discard's own transaction is refused after the snapshot is
/// taken.
///
/// # Errors
///
/// Returns [`BcError::Conflict`] when a later batch blocks the discard,
/// [`BcError::Validation`] for a malformed id or a batch already discarded,
/// [`BcError::NotFound`] for an unknown batch, or [`BcError::Internal`] if
/// the snapshot or the discard fails.
impl Handle<bc_api::commands::DiscardBatch> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::BatchArgs,
    ) -> Result<Reply<bc_api::DiscardInfo>, BcError> {
        let bc_api::commands::BatchArgs { batch } = args;
        let id = parse_batch(&batch)?;
        self.batches.ensure_discardable(&id).await?;
        let snapshot = pre_discard_snapshot(self).await?;
        let record = self.batches.discard(&id, snapshot.as_deref()).await?;
        Ok(Reply::new(bc_api::DiscardInfo::from(&record)))
    }
}

/// Takes the pre-discard snapshot when `backup.auto-pre-discard` asks for one.
///
/// # Returns
///
/// The snapshot's path, or `None` when the policy is off.
///
/// # Errors
///
/// Returns [`BcError::Internal`] if the snapshot cannot be written.
async fn pre_discard_snapshot(state: &AppState) -> Result<Option<PathBuf>, BcError> {
    if !state.auto_pre_discard {
        return Ok(None);
    }
    let record = state
        .backup
        .backup(bc_core::BackupKind::PreDiscard, None)
        .await?;
    tracing::info!(path = %record.path.display(), "pre-discard snapshot taken");
    Ok(Some(record.path))
}

/// Parses a batch id from the wire.
///
/// # Errors
///
/// Returns [`BcError::Validation`] if `raw` is not a batch id.
fn parse_batch(raw: &str) -> Result<bc_models::ImportBatchId, BcError> {
    raw.parse().map_err(|e: bc_models::IdParseError| {
        BcError::Validation(format!("invalid batch id '{raw}': {e}"))
    })
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_api::BcError;
    use bc_api::Command as _;
    use bc_api::Reply;
    use bc_api::commands;
    use bc_core::Directive;
    use bc_core::ImportConfig;
    use bc_core::ImportError;
    use bc_core::ImportOutput;
    use bc_core::Importer;
    use bc_core::ImporterFactory;
    use bc_core::RawPosting;
    use bc_core::RawTransaction;
    use bc_core::SourceLocation;
    use bc_core::SourceOutcome;
    use bc_models::AccountType;
    use bc_models::CommodityCode;
    use pretty_assertions::assert_eq;
    use pretty_assertions::assert_ne;
    use rstest::rstest;
    use rust_decimal_macros::dec;
    use serde::de::DeserializeOwned;
    use serde_json::Value;
    use serde_json::json;
    use tempfile::TempDir;

    use crate::AppState;

    /// Yields one purchase from the profile's config: `Checking` pays 42.00
    /// AUD into the account `expense` names, described by `description`.
    /// Reports `statement.csv` as parsed and, when the config names a
    /// `bad_file`, that file as failed.
    struct ShopImporter;

    impl Importer for ShopImporter {
        fn name(&self) -> &'static str {
            "shop"
        }

        fn import(&self, config: &ImportConfig) -> Result<ImportOutput, ImportError> {
            let field = |key: &str| {
                config
                    .as_value()
                    .get(key)
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .ok_or_else(|| ImportError::MissingField(key.to_owned()))
            };
            let directives = vec![Directive::Transaction(
                RawTransaction::builder()
                    .date(jiff::civil::date(2026, 1, 3))
                    .description(field("description")?)
                    .source_location(
                        SourceLocation::builder()
                            .display("statement.csv row 2")
                            .build(),
                    )
                    .postings(vec![
                        RawPosting::builder()
                            .account("Checking")
                            .amount(bc_models::Amount::new(
                                dec!(-42.00),
                                CommodityCode::new("AUD"),
                            ))
                            .build(),
                        RawPosting::builder()
                            .account(field("expense")?)
                            .amount(bc_models::Amount::new(
                                dec!(42.00),
                                CommodityCode::new("AUD"),
                            ))
                            .build(),
                    ])
                    .build(),
            )];
            let mut sources = vec![SourceOutcome::parsed("statement.csv", 1)];
            if let Ok(bad) = field("bad_file") {
                sources.push(SourceOutcome::failed(bad, "bad value for field 'Date'"));
            }
            Ok(ImportOutput::new(directives, sources))
        }

        fn validate(&self, _config: &ImportConfig) -> Result<(), ImportError> {
            Ok(())
        }

        fn source_location(
            &self,
            _config: &ImportConfig,
        ) -> Result<bc_core::StatementLocation, ImportError> {
            Err(ImportError::MissingField("source_file".to_owned()))
        }
    }

    /// Fails every parse, standing in for an unreadable statement.
    struct BrokenImporter;

    impl Importer for BrokenImporter {
        fn name(&self) -> &'static str {
            "broken"
        }

        fn import(&self, _config: &ImportConfig) -> Result<ImportOutput, ImportError> {
            Err(ImportError::Parse("unreadable statement".to_owned()))
        }

        fn validate(&self, _config: &ImportConfig) -> Result<(), ImportError> {
            Ok(())
        }

        fn source_location(
            &self,
            _config: &ImportConfig,
        ) -> Result<bc_core::StatementLocation, ImportError> {
            Err(ImportError::MissingField("source_file".to_owned()))
        }
    }

    /// Builds a [`ShopImporter`].
    fn make_shop() -> Box<dyn Importer> {
        Box::new(ShopImporter)
    }

    /// Builds a [`BrokenImporter`].
    fn make_broken() -> Box<dyn Importer> {
        Box::new(BrokenImporter)
    }

    /// Opens a fresh state in `dir` with the `shop` and `broken` importers.
    async fn open_state(dir: &TempDir) -> AppState {
        let mut settings = bc_config::Settings::default();
        settings.set_db_path(dir.path().join("ledger.db"));
        settings.set_backup_dir(dir.path().join("backups"));
        AppState::open_with_importers(&settings, |registry| {
            registry.register(ImporterFactory::new("shop", make_shop));
            registry.register(ImporterFactory::new("broken", make_broken));
        })
        .await
        .expect("open")
    }

    /// Creates a root account named `name`.
    async fn account(state: &AppState, name: &str, account_type: AccountType) {
        state
            .accounts
            .create()
            .name(name)
            .account_type(account_type)
            .call()
            .await
            .expect("create account");
    }

    /// The config of one purchase into `expense`.
    fn shop_config(description: &str, expense: &str) -> Value {
        json!({ "description": description, "expense": expense })
    }

    /// Stores a profile named `name` over `importer`.
    async fn profile(state: &AppState, name: &str, importer: &str, config: Value) {
        state
            .profiles
            .create(name, importer, ImportConfig::from_value(config))
            .await
            .expect("create profile");
    }

    /// Dispatches `cmd` and decodes its reply, warnings included.
    async fn reply<T>(state: &AppState, cmd: &str, args: Value) -> Reply<T>
    where
        T: DeserializeOwned,
    {
        let out = crate::dispatch(state, cmd, args).await.expect(cmd);
        serde_json::from_value(out).expect("decode")
    }

    /// Dispatches `cmd` and decodes the value of its reply as `T`.
    async fn call<T>(state: &AppState, cmd: &str, args: Value) -> T
    where
        T: DeserializeOwned,
    {
        reply(state, cmd, args).await.value
    }

    /// Previews `name`, expecting a plan.
    async fn preview(state: &AppState, name: &str) -> bc_api::ImportPreview {
        let result: bc_api::PreviewResult = call(
            state,
            commands::PreviewImport::NAME,
            json!({ "profile": name }),
        )
        .await;
        let bc_api::PreviewResult::Ready(preview) = result else {
            panic!("expected a preview, got {result:?}");
        };
        preview
    }

    /// Commits `name` against `fingerprint`.
    async fn commit(state: &AppState, name: &str, fingerprint: &str) -> bc_api::CommitResult {
        call(
            state,
            commands::CommitImport::NAME,
            json!({ "profile": name, "fingerprint": fingerprint }),
        )
        .await
    }

    /// Counts the managed backups of `kind` (`"pre-import"`, `"pre-discard"`).
    fn backups(state: &AppState, kind: &str) -> usize {
        state
            .backup
            .list()
            .expect("list backups")
            .iter()
            .filter(|record| record.kind.suffix() == kind)
            .count()
    }

    /// Lists every batch.
    async fn batches(state: &AppState) -> Vec<bc_api::ImportBatchInfo> {
        call(state, commands::ListImportBatches::NAME, json!({})).await
    }

    #[tokio::test]
    async fn a_preview_shows_each_row_and_its_blockers_and_writes_nothing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        account(&state, "Checking", AccountType::Asset).await;
        profile(
            &state,
            "groceries",
            "shop",
            shop_config("Supermarket", "Dining"),
        )
        .await;

        let preview = preview(&state, "groceries").await;

        assert_eq!(preview.profile, "groceries");
        assert_eq!(preview.fingerprint.len(), 16);
        assert_eq!(preview.new_transactions, 1);
        assert_eq!(preview.skipped_postings, 1);
        assert_eq!(
            preview.unresolved_accounts,
            vec![
                bc_api::UnresolvedItem::builder()
                    .name("Dining".to_owned())
                    .postings(1)
                    .build()
            ]
        );
        let row = preview.rows.first().expect("one row");
        assert_eq!(row.fate, bc_api::RowFateInfo::Create);
        let fates: Vec<bc_api::LegFateInfo> = row.legs.iter().map(|leg| leg.fate.clone()).collect();
        assert_eq!(
            fates,
            vec![
                bc_api::LegFateInfo::New,
                bc_api::LegFateInfo::Skipped {
                    cause: "unresolved account".to_owned()
                },
            ]
        );
        assert_eq!(batches(&state).await, Vec::new());
        assert_eq!(backups(&state, "pre-import"), 0);
    }

    #[rstest]
    #[case::parse_fails("broken", "broken", bc_api::FailureStageInfo::Importer)]
    #[case::importer_missing("legacy", "missing", bc_api::FailureStageInfo::UnknownImporter)]
    #[tokio::test]
    async fn a_failed_run_is_a_result_not_an_error(
        #[case] name: &str,
        #[case] importer: &str,
        #[case] stage: bc_api::FailureStageInfo,
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        profile(&state, name, importer, json!({})).await;

        let result: bc_api::PreviewResult = call(
            &state,
            commands::PreviewImport::NAME,
            json!({ "profile": name }),
        )
        .await;

        let bc_api::PreviewResult::Failed(failure) = result else {
            panic!("expected a failure, got {result:?}");
        };
        assert_eq!(failure.stage, stage);
        assert_eq!(failure.batch_id, None);
    }

    #[rstest]
    #[case::preview(commands::PreviewImport::NAME, json!({ "profile": "nope" }))]
    #[case::commit(
        commands::CommitImport::NAME,
        json!({ "profile": "nope", "fingerprint": "00000000000000ff" })
    )]
    #[case::sync(commands::SyncProfiles::NAME, json!({ "profile": "nope", "dry_run": false }))]
    #[tokio::test]
    async fn an_unknown_profile_is_not_found(#[case] cmd: &str, #[case] args: Value) {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;

        let result = crate::dispatch(&state, cmd, args).await;

        assert!(matches!(result, Err(BcError::NotFound(_))), "{result:?}");
    }

    #[tokio::test]
    async fn a_commit_writes_the_previewed_rows_after_a_snapshot() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        account(&state, "Checking", AccountType::Asset).await;
        account(&state, "Groceries", AccountType::Expense).await;
        profile(
            &state,
            "groceries",
            "shop",
            shop_config("Supermarket", "Groceries"),
        )
        .await;
        let fingerprint = preview(&state, "groceries").await.fingerprint;

        let result = commit(&state, "groceries", &fingerprint).await;

        let bc_api::CommitResult::Imported(imported) = result else {
            panic!("expected an import, got {result:?}");
        };
        assert_eq!(imported.new_transactions, 1);
        assert_eq!(imported.skipped_postings, 0);
        let snapshot = imported.snapshot.expect("auto-pre-import is on by default");
        assert!(std::path::Path::new(&snapshot).is_file(), "{snapshot}");
        let listed: Vec<String> = batches(&state).await.into_iter().map(|b| b.id).collect();
        assert_eq!(listed, vec![imported.batch_id]);
    }

    #[tokio::test]
    async fn a_commit_into_an_archived_account_warns() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        account(&state, "Checking", AccountType::Asset).await;
        account(&state, "Groceries", AccountType::Expense).await;
        profile(
            &state,
            "groceries",
            "shop",
            shop_config("Supermarket", "Groceries"),
        )
        .await;
        let groceries = state
            .accounts
            .list_all()
            .await
            .expect("accounts")
            .into_iter()
            .find(|a| a.name() == "Groceries")
            .expect("Groceries")
            .id()
            .clone();
        state
            .accounts
            .archive(&groceries, bc_core::Cascade::Reject)
            .await
            .expect("archive");
        let fingerprint = preview(&state, "groceries").await.fingerprint;

        let committed: Reply<bc_api::CommitResult> = reply(
            &state,
            commands::CommitImport::NAME,
            json!({ "profile": "groceries", "fingerprint": fingerprint }),
        )
        .await;

        assert!(
            matches!(committed.value, bc_api::CommitResult::Imported(_)),
            "{committed:?}"
        );
        let raised: Vec<_> = committed
            .warnings
            .into_iter()
            .map(|w| (w.kind, w.account_id))
            .collect();
        assert_eq!(
            raised,
            vec![(
                bc_api::WarningKind::PostingIntoArchivedAccount,
                Some(groceries.to_string())
            )]
        );
    }

    #[tokio::test]
    async fn a_failed_file_reaches_the_preview_and_the_commit() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        account(&state, "Checking", AccountType::Asset).await;
        account(&state, "Groceries", AccountType::Expense).await;
        let config = json!({
            "description": "Supermarket",
            "expense": "Groceries",
            "bad_file": "statement-2.csv",
        });
        profile(&state, "groceries", "shop", config).await;
        let expected = vec![
            bc_api::SourceOutcomeInfo::builder()
                .source("statement.csv".to_owned())
                .status(bc_api::SourceStatusInfo::Parsed { directives: 1 })
                .build(),
            bc_api::SourceOutcomeInfo::builder()
                .source("statement-2.csv".to_owned())
                .status(bc_api::SourceStatusInfo::Failed {
                    reason: "bad value for field 'Date'".to_owned(),
                })
                .build(),
        ];

        let previewed = preview(&state, "groceries").await;
        assert_eq!(previewed.sources, expected);

        let result = commit(&state, "groceries", &previewed.fingerprint).await;
        let bc_api::CommitResult::Imported(imported) = result else {
            panic!("a failed file still commits what parsed, got {result:?}");
        };
        assert_eq!(imported.new_transactions, 1);
        assert_eq!(imported.sources, expected);
    }

    #[tokio::test]
    async fn a_changed_source_refuses_the_commit_with_a_fresh_preview() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        account(&state, "Checking", AccountType::Asset).await;
        account(&state, "Groceries", AccountType::Expense).await;
        profile(
            &state,
            "groceries",
            "shop",
            shop_config("Supermarket", "Groceries"),
        )
        .await;
        let previewed = preview(&state, "groceries").await.fingerprint;
        let stored = state
            .profiles
            .find_by_name("groceries")
            .await
            .expect("profile");
        state
            .profiles
            .update(
                &stored.id,
                None,
                None,
                Some(&ImportConfig::from_value(shop_config(
                    "Corner store",
                    "Groceries",
                ))),
            )
            .await
            .expect("update profile");

        let result = commit(&state, "groceries", &previewed).await;

        let bc_api::CommitResult::Changed(fresh) = result else {
            panic!("expected a changed source, got {result:?}");
        };
        assert_ne!(fresh.fingerprint, previewed);
        assert_eq!(
            fresh.rows.first().map(|row| row.description.as_str()),
            Some("Corner store")
        );
        assert_eq!(batches(&state).await, Vec::new(), "nothing was written");
        assert_eq!(backups(&state, "pre-import"), 0, "no snapshot was taken");
    }

    #[rstest]
    #[case::empty("")]
    #[case::not_hex("not-a-fingerprint")]
    #[case::too_long("00000000000000ff00")]
    #[tokio::test]
    async fn a_malformed_fingerprint_is_a_validation_error(#[case] fingerprint: &str) {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        profile(
            &state,
            "groceries",
            "shop",
            shop_config("Supermarket", "Groceries"),
        )
        .await;

        let result = crate::dispatch(
            &state,
            commands::CommitImport::NAME,
            json!({ "profile": "groceries", "fingerprint": fingerprint }),
        )
        .await;

        assert!(matches!(result, Err(BcError::Validation(_))), "{result:?}");
        assert_eq!(batches(&state).await, Vec::new());
    }

    /// Previews and commits `name`, returning the batch id.
    async fn run(state: &AppState, name: &str) -> String {
        let fingerprint = preview(state, name).await.fingerprint;
        let result = commit(state, name, &fingerprint).await;
        let bc_api::CommitResult::Imported(imported) = result else {
            panic!("expected an import, got {result:?}");
        };
        imported.batch_id
    }

    /// A state holding one committed purchase into Groceries.
    async fn committed(dir: &TempDir) -> (AppState, String) {
        let state = open_state(dir).await;
        account(&state, "Checking", AccountType::Asset).await;
        account(&state, "Groceries", AccountType::Expense).await;
        profile(
            &state,
            "groceries",
            "shop",
            shop_config("Supermarket", "Groceries"),
        )
        .await;
        let batch = run(&state, "groceries").await;
        (state, batch)
    }

    /// Runs every profile, in name order.
    async fn sweep(state: &AppState, dry_run: bool) -> bc_api::SyncReport {
        call(
            state,
            commands::SyncProfiles::NAME,
            json!({ "dry_run": dry_run }),
        )
        .await
    }

    /// A state whose profiles, in name order, write a purchase, fail to parse
    /// and write another purchase.
    async fn three_profiles(dir: &TempDir) -> AppState {
        let state = open_state(dir).await;
        account(&state, "Checking", AccountType::Asset).await;
        account(&state, "Groceries", AccountType::Expense).await;
        for (name, importer, description) in [
            ("a-shop", "shop", "Supermarket"),
            ("b-broken", "broken", ""),
            ("c-shop", "shop", "Corner store"),
        ] {
            profile(
                &state,
                name,
                importer,
                shop_config(description, "Groceries"),
            )
            .await;
        }
        state
    }

    #[tokio::test]
    async fn a_sweep_reports_the_batches_around_a_failed_profile() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = three_profiles(&dir).await;

        let report = sweep(&state, false).await;

        let snapshot = report.snapshot.expect("auto-pre-import is on by default");
        assert_eq!(backups(&state, "pre-import"), 1, "one snapshot per call");
        let mut written = Vec::new();
        let mut failed = Vec::new();
        for run in report.profiles {
            match run.outcome {
                bc_api::ProfileOutcome::Committed { result, .. } => {
                    assert_eq!(result.snapshot.as_ref(), Some(&snapshot));
                    written.push((run.profile, result.batch_id));
                }
                bc_api::ProfileOutcome::Failed { failure } => {
                    failed.push((run.profile, failure.stage, failure.batch_id));
                }
                other @ (bc_api::ProfileOutcome::Planned { .. } | _) => {
                    panic!("a sweep that writes returned {other:?}")
                }
            }
        }
        let mut stored: Vec<(String, String)> = batches(&state)
            .await
            .into_iter()
            .map(|batch| (batch.profile.expect("a profile ran it"), batch.id))
            .collect();
        stored.sort();
        assert_eq!(written, stored);
        assert_eq!(
            failed,
            vec![(
                "b-broken".to_owned(),
                bc_api::FailureStageInfo::Importer,
                None
            )]
        );
    }

    #[tokio::test]
    async fn a_run_that_stops_after_writing_names_its_batch_and_its_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = three_profiles(&dir).await;
        let pool = bc_core::open_db_at(&dir.path().join("ledger.db"))
            .await
            .expect("second connection");
        sqlx::query(
            "CREATE TRIGGER stop_close BEFORE UPDATE OF finished_at ON import_batches \
             BEGIN SELECT RAISE(ABORT, 'disk full'); END",
        )
        .execute(&pool)
        .await
        .expect("trigger");

        let report = sweep(&state, false).await;

        let first = report.profiles.into_iter().next().expect("three profiles");
        let bc_api::ProfileOutcome::Failed { failure } = first.outcome else {
            panic!("expected a failure, got {first:?}");
        };
        assert!(
            matches!(failure.error, Some(BcError::Internal(_))),
            "{failure:?}"
        );
        let open: Vec<Option<String>> = batches(&state)
            .await
            .into_iter()
            .filter(|batch| batch.profile.as_deref() == Some("a-shop"))
            .map(|batch| Some(batch.id))
            .collect();
        assert_eq!(open, vec![failure.batch_id]);
    }

    #[tokio::test]
    async fn a_dry_sweep_lists_what_blocks_each_profile_and_writes_nothing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = three_profiles(&dir).await;
        profile(&state, "d-dining", "shop", shop_config("Diner", "Dining")).await;

        let report = sweep(&state, true).await;

        assert_eq!(report.snapshot, None);
        let blockers: Vec<(String, Vec<bc_api::ImportBlocker>)> = report
            .profiles
            .into_iter()
            .filter_map(|run| {
                if let bc_api::ProfileOutcome::Planned { blockers, .. } = run.outcome {
                    Some((run.profile, blockers))
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(
            blockers,
            vec![
                ("a-shop".to_owned(), Vec::new()),
                ("c-shop".to_owned(), Vec::new()),
                (
                    "d-dining".to_owned(),
                    vec![
                        bc_api::ImportBlocker::builder()
                            .kind(bc_api::ImportBlockerKind::UnresolvedAccount)
                            .items(vec!["Dining".to_owned()])
                            .build()
                    ]
                ),
            ]
        );
        assert_eq!(batches(&state).await, Vec::new());
        assert_eq!(backups(&state, "pre-import"), 0);
    }

    /// Arms the discard of `batch`.
    async fn preview_discard(state: &AppState, batch: &str) -> bc_api::DiscardPreview {
        call(
            state,
            commands::PreviewDiscard::NAME,
            json!({ "batch": batch }),
        )
        .await
    }

    #[tokio::test]
    async fn the_history_names_the_profile_and_state() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (state, batch) = committed(&dir).await;

        let listed = batches(&state).await;

        let only = listed.first().expect("one batch");
        assert_eq!(listed.len(), 1);
        assert_eq!(only.id, batch);
        assert_eq!(only.profile.as_deref(), Some("groceries"));
        assert_eq!(only.importer, "shop");
        assert_eq!(only.state, bc_api::BatchState::Complete);
        assert!(only.finished_at.is_some());
        assert_eq!(
            only.counts,
            Some(
                bc_api::BatchCounts::builder()
                    .new_transactions(1)
                    .attached_postings(0)
                    .skipped_postings(0)
                    .unresolved_account_postings(0)
                    .unresolved_commodity_postings(0)
                    .other_skipped_postings(0)
                    .build()
            )
        );
        assert_eq!(only.discard, None);
    }

    /// A deleted profile's batch keeps its rows, so the same profile created
    /// again does not import them twice.
    #[tokio::test]
    async fn a_deleted_profile_leaves_its_batches() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (state, batch) = committed(&dir).await;

        let () = call(
            &state,
            commands::DeleteImportProfile::NAME,
            json!({ "name": "groceries" }),
        )
        .await;

        let kept: Vec<_> = batches(&state)
            .await
            .into_iter()
            .map(|b| (b.id, b.profile, b.importer, b.state))
            .collect();
        assert_eq!(
            kept,
            vec![(batch, None, "shop".to_owned(), bc_api::BatchState::Complete)]
        );
        profile(
            &state,
            "groceries",
            "shop",
            shop_config("Supermarket", "Groceries"),
        )
        .await;
        let again = preview(&state, "groceries").await;
        assert_eq!((again.new_transactions, again.already_imported), (0, 1));
    }

    #[tokio::test]
    async fn a_discard_shows_its_consequences_then_keeps_them() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (state, batch) = committed(&dir).await;

        let armed = preview_discard(&state, &batch).await;
        let bc_api::DiscardPreview::Ready {
            counts,
            snapshot_planned,
        } = armed
        else {
            panic!("expected a ready discard, got {armed:?}");
        };
        assert!(snapshot_planned);
        assert_eq!(counts.removed_transactions, 1);
        assert_eq!(counts.removed_postings, 2);
        assert_eq!(
            batches(&state).await.first().map(|b| b.state.clone()),
            Some(bc_api::BatchState::Complete),
            "arming wrote nothing"
        );

        let info: bc_api::DiscardInfo = call(
            &state,
            commands::DiscardBatch::NAME,
            json!({ "batch": batch }),
        )
        .await;

        assert_eq!(info.counts, counts);
        let snapshot = info
            .snapshot
            .clone()
            .expect("auto-pre-discard is on by default");
        assert!(std::path::Path::new(&snapshot).is_file(), "{snapshot}");
        assert_eq!(backups(&state, "pre-discard"), 1);
        let listed = batches(&state).await;
        let row = listed.first().expect("the batch stays in the history");
        assert_eq!(row.state, bc_api::BatchState::Discarded);
        assert_eq!(row.discard, Some(info));
    }

    /// Both snapshot flags read from the settings: with each off, the state
    /// plans no pre-discard snapshot and a commit takes no pre-import one.
    #[tokio::test]
    async fn the_snapshot_flags_follow_the_settings() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut settings = bc_config::Settings::default();
        settings.set_db_path(dir.path().join("ledger.db"));
        settings.set_backup_dir(dir.path().join("backups"));
        settings.set_auto_pre_import(false);
        settings.set_auto_pre_discard(false);
        let state = AppState::open_with_importers(&settings, |registry| {
            registry.register(ImporterFactory::new("shop", make_shop));
        })
        .await
        .expect("open");
        account(&state, "Checking", AccountType::Asset).await;
        account(&state, "Groceries", AccountType::Expense).await;
        profile(
            &state,
            "groceries",
            "shop",
            shop_config("Supermarket", "Groceries"),
        )
        .await;
        let fingerprint = preview(&state, "groceries").await.fingerprint;

        let result = commit(&state, "groceries", &fingerprint).await;

        assert!(!state.auto_pre_discard);
        let bc_api::CommitResult::Imported(imported) = result else {
            panic!("expected an import, got {result:?}");
        };
        assert_eq!(imported.new_transactions, 1, "the commit wrote");
        assert_eq!(imported.snapshot, None);
        assert_eq!(backups(&state, "pre-import"), 0);
    }

    #[tokio::test]
    async fn without_auto_pre_discard_no_snapshot_is_planned_or_taken() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (mut state, batch) = committed(&dir).await;
        state.auto_pre_discard = false;

        let armed = preview_discard(&state, &batch).await;
        let info: bc_api::DiscardInfo = call(
            &state,
            commands::DiscardBatch::NAME,
            json!({ "batch": batch }),
        )
        .await;

        assert!(
            matches!(
                armed,
                bc_api::DiscardPreview::Ready {
                    snapshot_planned: false,
                    ..
                }
            ),
            "{armed:?}"
        );
        assert_eq!(info.snapshot, None);
        assert_eq!(backups(&state, "pre-discard"), 0);
    }

    /// The discard has committed by the time its reply is built, so an older
    /// record that no longer decodes must not turn the reply into an error.
    #[tokio::test]
    async fn a_discard_answers_beside_an_unreadable_record() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (state, first) = committed(&dir).await;
        let _first: bc_api::DiscardInfo = call(
            &state,
            commands::DiscardBatch::NAME,
            json!({ "batch": first }),
        )
        .await;
        let pool = bc_core::open_db_at(&dir.path().join("ledger.db"))
            .await
            .expect("second connection");
        sqlx::query("UPDATE events SET payload = '{}' WHERE kind = 'ImportBatchDiscarded'")
            .execute(&pool)
            .await
            .expect("spoil the record");
        let second = run(&state, "groceries").await;

        let info: bc_api::DiscardInfo = call(
            &state,
            commands::DiscardBatch::NAME,
            json!({ "batch": second }),
        )
        .await;

        assert_eq!(info.counts.removed_transactions, 1);
    }

    #[rstest]
    #[case::preview(commands::PreviewDiscard::NAME)]
    #[case::discard(commands::DiscardBatch::NAME)]
    #[tokio::test]
    async fn a_discarded_batch_refuses_again(#[case] cmd: &str) {
        let dir = tempfile::tempdir().expect("tempdir");
        let (state, batch) = committed(&dir).await;
        let _first: bc_api::DiscardInfo = call(
            &state,
            commands::DiscardBatch::NAME,
            json!({ "batch": batch }),
        )
        .await;

        let result = crate::dispatch(&state, cmd, json!({ "batch": batch })).await;

        assert!(matches!(result, Err(BcError::Validation(_))), "{result:?}");
        assert_eq!(
            backups(&state, "pre-discard"),
            1,
            "the refusal took no snapshot"
        );
    }

    #[rstest]
    #[case::preview_malformed(commands::PreviewDiscard::NAME, "not-a-batch", "validation")]
    #[case::discard_malformed(commands::DiscardBatch::NAME, "not-a-batch", "validation")]
    #[case::preview_unknown(commands::PreviewDiscard::NAME, "", "not_found")]
    #[case::discard_unknown(commands::DiscardBatch::NAME, "", "not_found")]
    #[tokio::test]
    async fn a_bad_batch_id_is_rejected(
        #[case] cmd: &str,
        #[case] given: &str,
        #[case] expected: &str,
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        // An empty case stands for a well-formed id no batch has.
        let batch = if given.is_empty() {
            bc_models::ImportBatchId::new().to_string()
        } else {
            given.to_owned()
        };

        let result = crate::dispatch(&state, cmd, json!({ "batch": batch })).await;

        let kind = match &result {
            Err(BcError::Validation(_)) => "validation",
            Err(BcError::NotFound(_)) => "not_found",
            other => panic!("{cmd}: unexpected {other:?}"),
        };
        assert_eq!(kind, expected);
    }

    #[tokio::test]
    async fn a_later_attach_blocks_the_discard_without_a_snapshot() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        account(&state, "Checking", AccountType::Asset).await;
        profile(
            &state,
            "groceries",
            "shop",
            shop_config("Supermarket", "Groceries"),
        )
        .await;
        let first = run(&state, "groceries").await;
        account(&state, "Groceries", AccountType::Expense).await;
        let again = preview(&state, "groceries").await;
        assert!(
            matches!(
                again.rows.first().map(|row| &row.fate),
                Some(bc_api::RowFateInfo::Attach { .. })
            ),
            "the Groceries leg now attaches: {again:?}"
        );
        let second = run(&state, "groceries").await;

        let armed = preview_discard(&state, &first).await;
        let result = crate::dispatch(
            &state,
            commands::DiscardBatch::NAME,
            json!({ "batch": first }),
        )
        .await;

        let bc_api::DiscardPreview::Blocked { dependants } = armed else {
            panic!("expected a blocked discard, got {armed:?}");
        };
        let summary: Vec<(&str, &str, u64, u64)> = dependants
            .iter()
            .map(|d| {
                (
                    d.batch_id.as_str(),
                    d.importer.as_str(),
                    d.postings,
                    d.transactions,
                )
            })
            .collect();
        assert_eq!(summary, vec![(second.as_str(), "shop", 1, 1)]);
        assert!(matches!(result, Err(BcError::Conflict(_))), "{result:?}");
        assert_eq!(
            backups(&state, "pre-discard"),
            0,
            "a blocked discard takes no snapshot"
        );
        let states: Vec<bc_api::BatchState> =
            batches(&state).await.into_iter().map(|b| b.state).collect();
        assert_eq!(
            states,
            vec![bc_api::BatchState::Complete, bc_api::BatchState::Complete]
        );
    }

    #[tokio::test]
    async fn the_history_is_newest_first_and_pairs_each_discard_with_its_batch() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (state, first) = committed(&dir).await;
        let stored = state
            .profiles
            .find_by_name("groceries")
            .await
            .expect("profile");
        state
            .profiles
            .update(
                &stored.id,
                None,
                None,
                Some(&ImportConfig::from_value(shop_config(
                    "Corner store",
                    "Groceries",
                ))),
            )
            .await
            .expect("update profile");
        let second = run(&state, "groceries").await;
        let pairs = |listed: &[bc_api::ImportBatchInfo]| -> Vec<(String, bc_api::BatchState)> {
            listed
                .iter()
                .map(|b| (b.id.clone(), b.state.clone()))
                .collect()
        };

        let before = batches(&state).await;
        assert_eq!(
            pairs(&before),
            vec![
                (second.clone(), bc_api::BatchState::Complete),
                (first.clone(), bc_api::BatchState::Complete),
            ]
        );

        let info: bc_api::DiscardInfo = call(
            &state,
            commands::DiscardBatch::NAME,
            json!({ "batch": second }),
        )
        .await;

        let after = batches(&state).await;
        assert_eq!(
            pairs(&after),
            vec![
                (second, bc_api::BatchState::Discarded),
                (first, bc_api::BatchState::Complete),
            ]
        );
        assert_eq!(after.first().map(|b| b.discard.clone()), Some(Some(info)));
        assert_eq!(after.get(1).map(|b| b.discard.clone()), Some(None));
    }
}
