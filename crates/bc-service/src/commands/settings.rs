//! Command handler for settings.

use bc_api::Reply;

use crate::AppState;
use crate::Handle;

// MARK: Command handlers

/// Returns the settings the state was opened with.
///
/// Reports and budgets run on the same settings, so a client that works out a
/// period from this reply agrees with them.
impl Handle<bc_api::commands::GetSettings> for AppState {
    async fn handle(
        &self,
        _args: bc_api::commands::NoArgs,
    ) -> Result<Reply<bc_api::SettingsInfo>, bc_api::BcError> {
        Ok(Reply::new(self.settings.clone()))
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_api::commands;
    use pretty_assertions::assert_eq;

    use crate::AppState;

    #[tokio::test]
    async fn the_reply_describes_the_ledger_that_is_open() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("ledger.db");
        let mut settings = bc_config::Settings::default();
        settings.set_db_path(db_path.clone());
        settings.set_backup_dir(dir.path().join("backups"));
        let state = AppState::open(&settings).await.expect("open");

        let reply = state
            .call::<commands::GetSettings>(commands::NoArgs {})
            .await
            .expect("settings");

        assert_eq!(reply.value.db_path, db_path.to_string_lossy());
    }
}
