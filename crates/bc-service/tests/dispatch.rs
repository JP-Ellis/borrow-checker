//! `dispatch` routes a command name and rejects bad input cleanly.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
#![expect(
    clippy::tests_outside_test_module,
    reason = "integration test file — tests/ directory is implicitly cfg(test)"
)]

use std::time::Duration;

use bc_api::BcError;
use bc_api::Command as _;
use bc_api::commands;
use bc_service::AppState;
use pretty_assertions::assert_eq;
use rstest::rstest;
use serde_json::Value;
use serde_json::json;
use tempfile::TempDir;

/// Settings that keep the database and backups inside `dir`.
fn settings_in(dir: &TempDir) -> bc_config::Settings {
    let mut settings = bc_config::Settings::default();
    settings.set_db_path(dir.path().join("ledger.db"));
    settings.set_backup_dir(dir.path().join("backups"));
    settings
}

/// Points config-file lookup into `dir`, so no command reads the developer's config.
fn isolate_config(dir: &TempDir) {
    // SAFETY: nextest runs each test in its own process, and this runs before
    // the test opens the database or spawns any thread that reads the
    // environment.
    unsafe { std::env::set_var("XDG_CONFIG_HOME", dir.path().join("config")) }
}

/// Opens a fresh state on a database inside `dir`.
#[expect(clippy::expect_used, reason = "test helper panics on setup failure")]
async fn open_state(dir: &TempDir) -> AppState {
    isolate_config(dir);
    AppState::open(&settings_in(dir)).await.expect("open")
}

#[rstest]
#[case::drop_everything("drop_everything")]
#[case::empty("")]
#[case::other_case("LIST_ACCOUNTS")]
#[case::trailing_space("list_accounts ")]
#[tokio::test]
async fn unknown_command_is_not_found(#[case] cmd: &str) {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = open_state(&dir).await;
    let result = bc_service::dispatch(&state, cmd, json!({})).await;
    assert_eq!(
        result,
        Err(BcError::NotFound(format!("unknown command: {cmd}")))
    );
}

#[rstest]
#[case::empty_object(json!({}))]
#[case::null(json!(null))]
#[case::array(json!([1_i32]))]
#[case::unknown_field(json!({ "id": "x" }))]
#[tokio::test]
async fn a_command_without_arguments_ignores_them(#[case] args: Value) {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = open_state(&dir).await;
    let result = bc_service::dispatch(&state, commands::ListTags::NAME, args).await;
    assert_eq!(result, Ok(json!({ "value": [], "warnings": [] })));
}

#[rstest]
#[case::null(commands::ReverseTransaction::NAME, json!(null))]
#[case::array(commands::ReverseTransaction::NAME, json!([]))]
#[case::wrong_field_type(commands::ReverseTransaction::NAME, json!({ "id": 7_i32 }))]
#[case::delete_wrong_type(commands::DeleteTransaction::NAME, json!({"id": "x", "forget_provenance": "yes"}))]
#[case::release_not_a_list(commands::ReleaseRejectedSources::NAME, json!({"targets": "x"}))]
#[case::missing_required_field(
    commands::GetAccountStats::NAME,
    json!({
        "account_id": "acct-1",
        "commodity": null,
        "date_from": "2026-01-01",
        "date_until": "2026-02-01",
        "filter": null,
    })
)]
#[tokio::test]
async fn malformed_arguments_are_a_validation_error(#[case] cmd: &str, #[case] args: Value) {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = open_state(&dir).await;
    let result = bc_service::dispatch(&state, cmd, args).await;
    assert!(
        matches!(result, Err(BcError::Validation(ref m)) if m.starts_with("invalid arguments")),
        "{result:?}"
    );
}

#[rstest]
#[case::zero_custom_sparkline(
    commands::GetAccountSparkline::NAME,
    json!({
        "account_id": "acct-1",
        "include_descendants": false,
        "period": { "type": "custom", "days": 0_u32, "weeks": null, "months": null },
    })
)]
#[case::month_13_overview(
    commands::GetBudgetOverview::NAME,
    json!({
        "period_type": { "type": "financial_year", "start_month": 13_u8, "start_day": 1_u8 },
        "period_start": "2026-01-01",
    })
)]
#[tokio::test]
async fn an_invalid_period_is_a_validation_error(#[case] cmd: &str, #[case] args: Value) {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = open_state(&dir).await;
    let result = tokio::time::timeout(
        Duration::from_secs(5),
        bc_service::dispatch(&state, cmd, args),
    )
    .await
    .expect("dispatch must return, not hang");
    assert!(
        matches!(result, Err(BcError::Validation(ref m)) if m.starts_with("invalid arguments")),
        "{result:?}"
    );
}

#[tokio::test]
async fn a_second_open_on_one_database_fails() {
    let dir = tempfile::tempdir().expect("tempdir");
    let _first = open_state(&dir).await;

    let second = AppState::open(&settings_in(&dir)).await;

    let err = second.err();
    assert!(
        matches!(err, Some(BcError::Internal(ref m)) if m.contains("database is in use")),
        "{err:?}"
    );
}

#[tokio::test]
async fn a_settings_update_does_not_move_the_restore_root() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = open_state(&dir).await;
    let moved = dir.path().join("elsewhere").display().to_string();
    let settings = bc_api::BackupSettings::new(Some(moved), Some(3), None, true);

    let result = bc_service::dispatch(
        &state,
        commands::UpdateBackupSettings::NAME,
        json!({ "settings": settings }),
    )
    .await;

    assert_eq!(result, Ok(json!({ "value": null, "warnings": [] })));
    assert_eq!(
        state.backup_dir().parent(),
        Some(dir.path().join("backups").as_path())
    );
}

#[tokio::test]
async fn startup_survives_an_uncreatable_backup_pool() {
    let dir = tempfile::tempdir().expect("tempdir");
    isolate_config(&dir);
    let blocker = dir.path().join("not-a-dir");
    std::fs::write(&blocker, b"").expect("blocker");
    let mut settings = settings_in(&dir);
    settings.set_backup_dir(blocker.join("backups"));

    let state = AppState::open(&settings).await;

    assert!(state.is_ok(), "{:?}", state.err());
}
