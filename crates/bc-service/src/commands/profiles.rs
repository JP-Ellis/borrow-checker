//! Command handlers for import profiles.

use bc_api::BcError;
use bc_api::Reply;
use bc_api::Warning;
use bc_api::WarningKind;

use crate::AppState;
use crate::Handle;

/// Lists every import profile by name, with whether its importer is loaded
/// and its config as pretty-printed JSON.
///
/// # Errors
///
/// Returns [`BcError::Validation`] if a stored profile will not parse, or
/// [`BcError::Internal`] if the profiles cannot be read or a config cannot
/// be rendered.
impl Handle<bc_api::commands::ListImportProfiles> for AppState {
    async fn handle(
        &self,
        _args: bc_api::commands::NoArgs,
    ) -> Result<Reply<bc_api::ImportProfiles>, BcError> {
        let mut stored = self.profiles.list_all().await?;
        stored.sort_by(|left, right| left.name.cmp(&right.name));
        let profiles = stored
            .iter()
            .map(|profile| {
                let config_text = serde_json::to_string_pretty(profile.config.as_value())
                    .map_err(|e| BcError::Internal(e.to_string()))?;
                Ok(bc_api::ImportProfileInfo::builder()
                    .id(profile.id.to_string())
                    .name(profile.name.clone())
                    .importer(profile.importer.clone())
                    .installed(self.importers.names().any(|name| name == profile.importer))
                    .config_text(config_text)
                    .created_at(profile.created_at)
                    .build())
            })
            .collect::<Result<Vec<_>, BcError>>()?;
        Ok(Reply::new(
            bc_api::ImportProfiles::builder()
                .documents_root_set(self.documents_root.is_some())
                .profiles(profiles)
                .build(),
        ))
    }
}

/// Creates a profile, warning when it cannot run as written.
///
/// # Errors
///
/// Returns [`BcError::Validation`] if the config is not an object with a key
/// or the name is taken, or [`BcError::Internal`] on a database failure.
impl Handle<bc_api::commands::CreateImportProfile> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::CreateImportProfileArgs,
    ) -> Result<Reply<bc_api::ProfileDetail>, BcError> {
        let bc_api::commands::CreateImportProfileArgs {
            name,
            importer,
            config,
        } = args;
        let id = self
            .profiles
            .create(&name, &importer, checked_config(&name, config)?)
            .await?;
        let created = self.profiles.find_by_id(&id).await?;
        let warning = self.profile_warning(&created, true).await;
        Ok(Reply::with_warnings(detail(created), warning))
    }
}

/// Gets one profile with its config.
///
/// # Errors
///
/// Returns [`BcError::NotFound`] if no profile has the name, or
/// [`BcError::Internal`] on a database failure.
impl Handle<bc_api::commands::GetImportProfile> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::GetImportProfileArgs,
    ) -> Result<Reply<bc_api::ProfileDetail>, BcError> {
        let bc_api::commands::GetImportProfileArgs { name } = args;
        Ok(Reply::new(detail(self.profiles.find_by_name(&name).await?)))
    }
}

/// Changes the given fields of a profile, warning when it cannot run as
/// written.
///
/// A plugin upgrade can invalidate a config nobody touched, so a rename checks
/// it too. A missing importer is only reported when the call names one.
///
/// # Errors
///
/// Returns [`BcError::NotFound`] if no profile has the name,
/// [`BcError::Validation`] if the config is not an object with a key or the
/// new name is taken, or [`BcError::Internal`] on a database failure.
impl Handle<bc_api::commands::UpdateImportProfile> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::UpdateImportProfileArgs,
    ) -> Result<Reply<bc_api::ProfileDetail>, BcError> {
        let bc_api::commands::UpdateImportProfileArgs {
            name,
            new_name,
            importer,
            config,
        } = args;
        let stored = self.profiles.find_by_name(&name).await?;
        let replacement = config
            .map(|value| checked_config(&name, value))
            .transpose()?;
        let updated = self
            .profiles
            .update(
                &stored.id,
                new_name.as_deref(),
                importer.as_deref(),
                replacement.as_ref(),
            )
            .await?;
        let warning = self.profile_warning(&updated, importer.is_some()).await;
        Ok(Reply::with_warnings(detail(updated), warning))
    }
}

/// Deletes a profile. The batches it ran stay, without a profile.
///
/// # Errors
///
/// Returns [`BcError::NotFound`] if no profile has the name, or
/// [`BcError::Internal`] on a database failure.
impl Handle<bc_api::commands::DeleteImportProfile> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::DeleteImportProfileArgs,
    ) -> Result<Reply<()>, BcError> {
        let bc_api::commands::DeleteImportProfileArgs { name } = args;
        let stored = self.profiles.find_by_name(&name).await?;
        self.profiles.delete(&stored.id).await?;
        Ok(Reply::new(()))
    }
}

/// Wraps a config for storage once it is an object with at least one key.
///
/// # Arguments
///
/// * `profile` - The profile's name, for the error.
/// * `config` - The configuration as sent.
///
/// # Errors
///
/// Returns [`BcError::Validation`], which never quotes the config.
fn checked_config(
    profile: &str,
    config: serde_json::Value,
) -> Result<bc_core::ImportConfig, BcError> {
    let problem = match config.as_object() {
        None => "must be a table of key/value pairs",
        Some(fields) if fields.is_empty() => "is empty",
        Some(_) => return Ok(bc_core::ImportConfig::from_value(config)),
    };
    Err(BcError::Validation(format!(
        "the config for profile '{profile}' {problem}"
    )))
}

/// Converts a stored profile for the reply.
fn detail(profile: bc_core::ImportProfile) -> bc_api::ProfileDetail {
    bc_api::ProfileDetail::builder()
        .id(profile.id.to_string())
        .config(profile.config.as_value().clone())
        .name(profile.name)
        .importer(profile.importer)
        .created_at(profile.created_at)
        .build()
}

impl AppState {
    /// Says why a saved profile cannot run as written.
    ///
    /// A profile may be written before its plugin is installed or its config is
    /// finished, and removing a plugin must leave its profiles editable, so a
    /// problem is a warning here. The import itself refuses to run.
    ///
    /// # Arguments
    ///
    /// * `profile` - The profile as saved.
    /// * `report_missing` - Whether to warn when its importer is not loaded.
    ///
    /// # Returns
    ///
    /// The warning, or `None` if the profile can run as far as is known.
    async fn profile_warning(
        &self,
        profile: &bc_core::ImportProfile,
        report_missing: bool,
    ) -> Option<Warning> {
        let bc_core::ImportProfile {
            name,
            importer,
            config,
            ..
        } = profile;
        let Some(plugin) = self.importers.create_for_name(importer) else {
            return report_missing.then(|| {
                let installed: Vec<&str> = self.importers.names().collect();
                let list = if installed.is_empty() {
                    "none".to_owned()
                } else {
                    installed.join(", ")
                };
                Warning::new(
                    WarningKind::ImporterNotInstalled,
                    None,
                    format!("no installed importer named '{importer}' (installed: {list})"),
                )
            });
        };
        let checked = config.clone();
        // An importer is a WASM plugin that runs synchronously.
        let outcome = tokio::task::spawn_blocking(move || plugin.validate(&checked)).await;
        let message = match outcome {
            Ok(Ok(())) => return None,
            Ok(Err(refusal)) => format!("profile '{name}' config is invalid: {refusal}"),
            Err(failure) => format!("profile '{name}' config could not be checked: {failure}"),
        };
        Some(Warning::new(
            WarningKind::ProfileConfigInvalid,
            None,
            message,
        ))
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_api::Command as _;
    use bc_api::commands;
    use bc_core::ImportConfig;
    use bc_core::ImportError;
    use bc_core::ImportOutput;
    use bc_core::Importer;
    use bc_core::ImporterFactory;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use serde_json::Value;
    use serde_json::json;
    use tempfile::TempDir;

    use super::*;

    /// Accepts a config that names an `account`.
    struct AccountImporter;

    impl Importer for AccountImporter {
        fn name(&self) -> &'static str {
            "checking"
        }

        fn import(&self, _config: &ImportConfig) -> Result<ImportOutput, ImportError> {
            Ok(ImportOutput::default())
        }

        fn validate(&self, config: &ImportConfig) -> Result<(), ImportError> {
            if config.as_value().get("account").is_some() {
                return Ok(());
            }
            Err(ImportError::BadValue {
                field: "account".to_owned(),
                detail: "is not stated".to_owned(),
            })
        }

        fn source_location(
            &self,
            _config: &ImportConfig,
        ) -> Result<bc_core::StatementLocation, ImportError> {
            Err(ImportError::MissingField("source_file".to_owned()))
        }
    }

    /// Opens a fresh state in `dir` with the `checking` importer loaded.
    async fn open_state(dir: &TempDir) -> AppState {
        let mut settings = bc_config::Settings::default();
        settings.set_db_path(dir.path().join("ledger.db"));
        settings.set_backup_dir(dir.path().join("backups"));
        AppState::open_with_importers(&settings, |registry| {
            registry.register(ImporterFactory::new("checking", || {
                Box::new(AccountImporter)
            }));
        })
        .await
        .expect("open")
    }

    /// Dispatches `cmd` and decodes its reply.
    async fn reply(
        state: &AppState,
        cmd: &str,
        args: Value,
    ) -> Result<Reply<bc_api::ProfileDetail>, BcError> {
        let out = crate::dispatch(state, cmd, args).await?;
        Ok(serde_json::from_value(out).expect("decode"))
    }

    /// Creates the profile `bank` over `importer`.
    async fn bank(state: &AppState, importer: &str, config: Value) -> Reply<bc_api::ProfileDetail> {
        reply(
            state,
            commands::CreateImportProfile::NAME,
            json!({ "name": "bank", "importer": importer, "config": config }),
        )
        .await
        .expect("create")
    }

    /// Gets the profile `name`.
    async fn stored(state: &AppState, name: &str) -> bc_api::ProfileDetail {
        reply(
            state,
            commands::GetImportProfile::NAME,
            json!({ "name": name }),
        )
        .await
        .expect("get")
        .value
    }

    /// The kind and text of each warning.
    fn warnings(reply: &Reply<bc_api::ProfileDetail>) -> Vec<(WarningKind, &str)> {
        reply
            .warnings
            .iter()
            .map(|w| (w.kind, w.message.as_str()))
            .collect()
    }

    const INVALID: (WarningKind, &str) = (
        WarningKind::ProfileConfigInvalid,
        "profile 'bank' config is invalid: bad value for field 'account': is not stated",
    );
    const MISSING: (WarningKind, &str) = (
        WarningKind::ImporterNotInstalled,
        "no installed importer named 'check' (installed: checking)",
    );

    #[rstest]
    #[case::accepted("checking", json!({ "account": "Assets:Cash" }), None)]
    #[case::rejected("checking", json!({ "other": 1_i32 }), Some(INVALID))]
    #[case::missing("check", json!({ "account": "Assets:Cash" }), Some(MISSING))]
    #[tokio::test]
    async fn a_created_profile_is_saved_with_its_warning(
        #[case] importer: &str,
        #[case] config: Value,
        #[case] warning: Option<(WarningKind, &str)>,
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;

        let created = bank(&state, importer, config.clone()).await;

        assert_eq!(warnings(&created), Vec::from_iter(warning));
        assert_eq!(
            (created.value.importer.as_str(), &created.value.config),
            (importer, &config)
        );
        assert_eq!(stored(&state, "bank").await, created.value);
    }

    #[rstest]
    #[case::new_config("checking", "account", json!({ "config": { "other": 1_i32 } }), Some(INVALID))]
    #[case::rename_of_a_bad_config("checking", "other", json!({ "new_name": "bank" }), Some(INVALID))]
    #[case::rename_without_the_importer("check", "account", json!({ "new_name": "bank" }), None)]
    #[case::new_importer("checking", "account", json!({ "importer": "check" }), Some(MISSING))]
    #[tokio::test]
    async fn an_updated_profile_is_saved_with_its_warning(
        #[case] importer: &str,
        #[case] key: &str,
        #[case] change: Value,
        #[case] warning: Option<(WarningKind, &str)>,
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let mut expected = bank(&state, importer, json!({ key: "Assets:Cash" }))
            .await
            .value;
        let mut args = json!({ "name": "bank" });
        let fields = args.as_object_mut().expect("an object");
        fields.extend(change.as_object().expect("an object").clone());
        if let Some(config) = change.get("config") {
            expected.config = config.clone();
        }
        if let Some(next) = change.get("importer").and_then(Value::as_str) {
            expected.importer = next.to_owned();
        }

        let updated = reply(&state, commands::UpdateImportProfile::NAME, args)
            .await
            .expect("update");

        assert_eq!(warnings(&updated), Vec::from_iter(warning));
        assert_eq!(updated.value, expected);
        assert_eq!(stored(&state, "bank").await, expected);
    }

    /// The wire is JSON, so each number is stored as the text sent.
    #[tokio::test]
    async fn a_number_keeps_its_digits() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let text = r#"{"account":1.0,"decimal":123456.789012345,"integer":18446744073709551615}"#;
        let config: Value = serde_json::from_str(text).expect("parse");

        bank(&state, "checking", config).await;

        assert_eq!(stored(&state, "bank").await.config.to_string(), text);
    }

    #[rstest]
    #[case::create_empty(
        commands::CreateImportProfile::NAME,
        json!({ "name": "card", "importer": "checking", "config": {} }),
        "validation error: the config for profile 'card' is empty"
    )]
    #[case::create_text(
        commands::CreateImportProfile::NAME,
        json!({ "name": "card", "importer": "checking", "config": "hunter2" }),
        "validation error: the config for profile 'card' must be a table of key/value pairs"
    )]
    #[case::create_duplicate(
        commands::CreateImportProfile::NAME,
        json!({ "name": "bank", "importer": "checking", "config": { "password": "hunter2" } }),
        "validation error: invalid input: import profile 'bank' already exists"
    )]
    #[case::update_list(
        commands::UpdateImportProfile::NAME,
        json!({ "name": "bank", "new_name": "card", "config": ["hunter2"] }),
        "validation error: the config for profile 'bank' must be a table of key/value pairs"
    )]
    #[case::update_unknown(
        commands::UpdateImportProfile::NAME,
        json!({ "name": "card", "config": {} }),
        "not found: import profile 'card'"
    )]
    #[case::delete_unknown(
        commands::DeleteImportProfile::NAME,
        json!({ "name": "card" }),
        "not found: import profile 'card'"
    )]
    #[tokio::test]
    async fn a_refused_call_changes_nothing_and_quotes_no_config(
        #[case] cmd: &str,
        #[case] args: Value,
        #[case] message: &str,
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let before = bank(&state, "checking", json!({ "account": "Assets:Cash" }))
            .await
            .value;

        let refused = reply(&state, cmd, args).await.expect_err("refused");

        assert_eq!(refused.to_string(), message);
        assert_eq!(stored(&state, "bank").await, before);
        assert_eq!(state.profiles.list_all().await.expect("list").len(), 1);
    }

    #[tokio::test]
    async fn profiles_list_by_name_with_installation_and_config() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let card = reply(
            &state,
            commands::CreateImportProfile::NAME,
            json!({ "name": "card", "importer": "check", "config": { "account": "Card" } }),
        )
        .await
        .expect("create")
        .value;
        let cash = bank(&state, "checking", json!({ "account": "Assets:Cash" }))
            .await
            .value;
        let row = |profile: bc_api::ProfileDetail, installed| {
            bc_api::ImportProfileInfo::builder()
                .id(profile.id)
                .name(profile.name)
                .importer(profile.importer)
                .installed(installed)
                .config_text(serde_json::to_string_pretty(&profile.config).expect("render"))
                .created_at(profile.created_at)
                .build()
        };

        let listed = state
            .call::<commands::ListImportProfiles>(commands::NoArgs {})
            .await
            .expect("list")
            .value;

        assert!(!listed.documents_root_set);
        assert_eq!(listed.profiles, vec![row(cash, true), row(card, false)]);
    }
}
