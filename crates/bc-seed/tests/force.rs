//! `bc-seed --force` over a database that another process has open.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
// Windows refuses to delete a file that another process has open.
#![cfg(unix)]
#![expect(
    clippy::tests_outside_test_module,
    reason = "integration test file — tests/ directory is implicitly cfg(test)"
)]

use std::process::Command;

use pretty_assertions::assert_eq;

#[tokio::test]
async fn force_replaces_a_database_that_is_open_elsewhere() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("ledger.db");
    let old = bc_core::open_db_at(&path).await?;

    let seeded = Command::new(env!("CARGO_BIN_EXE_bc-seed"))
        .arg("--db-path")
        .arg(&path)
        .arg("--force")
        .output()?;
    assert_eq!(String::from_utf8_lossy(&seeded.stderr), "");
    assert!(seeded.status.success());

    let new = bc_core::open_db_at(&path).await?;
    let transactions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM transactions")
        .fetch_one(&new)
        .await?;
    assert!(transactions > 0);
    old.close().await;
    Ok(())
}
