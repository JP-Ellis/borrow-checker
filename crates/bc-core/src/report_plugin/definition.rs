//! Saved report definitions.
//!
//! A [`ReportDefinition`] is a named run of a reporter plugin with its config.
//! The [`Service`] stores them in the `report_definitions` table.

use bc_models::ReportDefinitionId;
use jiff::Timestamp;
use sqlx::SqlitePool;

use super::Config;
use crate::BcError;
use crate::BcResult;

/// The longest definition name.
const MAX_NAME_LEN: usize = 64;

/// A saved report: a reporter plugin and the config it runs with.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct ReportDefinition {
    /// Unique identifier.
    pub id: ReportDefinitionId,
    /// Unique name.
    pub name: String,
    /// Stable identifier of the reporter plugin.
    pub reporter: String,
    /// Opaque JSON configuration passed to the reporter.
    pub config: Config,
    /// When the definition was created.
    pub created_at: Timestamp,
}

/// Creates and manages saved report definitions.
#[non_exhaustive]
#[derive(Debug, Clone)]
pub struct Service {
    /// The SQLite connection pool.
    pool: SqlitePool,
}

impl Service {
    /// Creates a new [`Service`] with the given connection pool.
    ///
    /// # Arguments
    ///
    /// * `pool` - A SQLite connection pool connected to the BorrowChecker database.
    #[must_use = "constructs a definition `Service` without touching the database"]
    #[inline]
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// Saves a new report definition and returns its ID.
    ///
    /// # Arguments
    ///
    /// * `name` - Unique name, matching `[A-Za-z0-9][A-Za-z0-9_-]{0,63}`.
    /// * `reporter` - Stable identifier of the reporter plugin.
    /// * `config` - Opaque JSON configuration for the reporter.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::InvalidInput`] if the name is outside the rule or a
    /// definition with that name exists.
    /// Returns [`BcError::Serialisation`] if the config cannot be serialised.
    /// Returns [`BcError::Database`] on database insert failure.
    #[inline]
    pub async fn create(
        &self,
        name: &str,
        reporter: &str,
        config: Config,
    ) -> BcResult<ReportDefinitionId> {
        check_name(name)?;
        match self.find_by_name(name).await {
            Ok(_) => return Err(already_exists(name)),
            Err(BcError::NotFound(_)) => {}
            Err(e) => return Err(e),
        }

        let id = ReportDefinitionId::new();
        let created_at = Timestamp::now();
        let config_json =
            serde_json::to_string(config.as_value()).map_err(BcError::Serialisation)?;

        sqlx::query(
            "INSERT INTO report_definitions \
             (id, name, reporter, config, created_at) \
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(id.to_string())
        .bind(name)
        .bind(reporter)
        .bind(&config_json)
        .bind(created_at.to_string())
        .execute(&self.pool)
        .await?;

        tracing::info!(report_id = %id, %name, %reporter, "report definition created");
        Ok(id)
    }

    /// Changes the given fields of a report definition and leaves the rest.
    ///
    /// Only the fields given are written, so two edits of different fields
    /// both stand.
    ///
    /// # Arguments
    ///
    /// * `id` - The definition to update.
    /// * `name` - New name, or `None` to keep it.
    /// * `reporter` - New reporter identifier, or `None` to keep it.
    /// * `config` - Replacement for the whole configuration, or `None` to keep
    ///   it.
    ///
    /// # Returns
    ///
    /// The definition as stored after the change.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::InvalidInput`] if the name is outside the rule or
    /// another definition has it.
    /// Returns [`BcError::NotFound`] if no definition has that ID.
    /// Returns [`BcError::Serialisation`] if the config cannot be serialised.
    /// Returns [`BcError::Database`] on database update failure.
    #[inline]
    pub async fn update(
        &self,
        id: &ReportDefinitionId,
        name: Option<&str>,
        reporter: Option<&str>,
        config: Option<&Config>,
    ) -> BcResult<ReportDefinition> {
        if let Some(wanted) = name {
            check_name(wanted)?;
            match self.find_by_name(wanted).await {
                Ok(existing) if existing.id != *id => return Err(already_exists(wanted)),
                Ok(_) | Err(BcError::NotFound(_)) => {}
                Err(e) => return Err(e),
            }
        }

        let config_json = config
            .map(|new| serde_json::to_string(new.as_value()))
            .transpose()
            .map_err(BcError::Serialisation)?;

        let row: (String, String, String, String, String) = sqlx::query_as(
            "UPDATE report_definitions \
             SET name = COALESCE(?, name), \
                 reporter = COALESCE(?, reporter), \
                 config = COALESCE(?, config) \
             WHERE id = ? \
             RETURNING id, name, reporter, config, created_at",
        )
        .bind(name)
        .bind(reporter)
        .bind(config_json)
        .bind(id.to_string())
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| BcError::NotFound(format!("report definition {id}")))?;

        let updated = parse_row(&row.0, row.1, row.2, &row.3, &row.4)?;
        tracing::info!(
            report_id = %id,
            name = %updated.name,
            reporter = %updated.reporter,
            "report definition updated"
        );
        Ok(updated)
    }

    /// Finds a report definition by its unique name.
    ///
    /// # Arguments
    ///
    /// * `name` - The definition name.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::NotFound`] if no definition has that name.
    /// Returns [`BcError::BadData`] if any stored value cannot be parsed.
    /// Returns [`BcError::Database`] on database query failure.
    #[inline]
    pub async fn find_by_name(&self, name: &str) -> BcResult<ReportDefinition> {
        let row: (String, String, String, String, String) = sqlx::query_as(
            "SELECT id, name, reporter, config, created_at \
             FROM report_definitions WHERE name = ?",
        )
        .bind(name)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| BcError::NotFound(format!("report definition '{name}'")))?;

        parse_row(&row.0, row.1, row.2, &row.3, &row.4)
    }

    /// Lists every report definition, ordered by name.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::BadData`] if any stored value cannot be parsed.
    /// Returns [`BcError::Database`] on database query failure.
    #[inline]
    pub async fn list_all(&self) -> BcResult<Vec<ReportDefinition>> {
        let rows: Vec<(String, String, String, String, String)> = sqlx::query_as(
            "SELECT id, name, reporter, config, created_at \
             FROM report_definitions ORDER BY name",
        )
        .fetch_all(&self.pool)
        .await?;

        rows.into_iter()
            .map(|(raw_id, name, reporter, raw_config, raw_created_at)| {
                parse_row(&raw_id, name, reporter, &raw_config, &raw_created_at)
            })
            .collect()
    }

    /// Deletes a report definition by its ID.
    ///
    /// # Arguments
    ///
    /// * `id` - The definition to delete.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::NotFound`] if no definition has that ID.
    /// Returns [`BcError::Database`] on database delete failure.
    #[inline]
    pub async fn delete(&self, id: &ReportDefinitionId) -> BcResult<()> {
        let result = sqlx::query("DELETE FROM report_definitions WHERE id = ?")
            .bind(id.to_string())
            .execute(&self.pool)
            .await?;

        if result.rows_affected() == 0 {
            return Err(BcError::NotFound(format!("report definition {id}")));
        }

        tracing::info!(report_id = %id, "report definition deleted");
        Ok(())
    }
}

/// Refuses a name that does not match `[A-Za-z0-9][A-Za-z0-9_-]{0,63}`.
fn check_name(name: &str) -> BcResult<()> {
    let valid = name.len() <= MAX_NAME_LEN
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if valid {
        return Ok(());
    }
    Err(BcError::InvalidInput(format!(
        "report definition name '{name}' must match [A-Za-z0-9][A-Za-z0-9_-]{{0,63}}"
    )))
}

/// The refusal of a name another definition has.
fn already_exists(name: &str) -> BcError {
    BcError::InvalidInput(format!("report definition '{name}' already exists"))
}

/// Parses the columns of a `report_definitions` row.
///
/// # Errors
///
/// Returns [`BcError::BadData`] if the ID or timestamp is malformed.
/// Returns [`BcError::Serialisation`] if the config JSON is malformed.
fn parse_row(
    raw_id: &str,
    name: String,
    reporter: String,
    raw_config: &str,
    raw_created_at: &str,
) -> BcResult<ReportDefinition> {
    let id = raw_id
        .parse::<ReportDefinitionId>()
        .map_err(|e: bc_models::IdParseError| BcError::BadData(e.to_string()))?;

    let created_at = raw_created_at
        .parse::<Timestamp>()
        .map_err(|e| BcError::BadData(e.to_string()))?;

    let config_value =
        serde_json::from_str::<serde_json::Value>(raw_config).map_err(BcError::Serialisation)?;

    Ok(ReportDefinition {
        id,
        name,
        reporter,
        config: Config::from_value(config_value),
        created_at,
    })
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use sqlx::SqlitePool;
    use sqlx::migrate::Migrator;
    use sqlx::sqlite::SqliteConnectOptions;

    use super::*;

    const RULE: &str = "[A-Za-z0-9][A-Za-z0-9_-]{0,63}";

    fn config(group: &str) -> Config {
        Config::from_value(serde_json::json!({ "group": group }))
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn create_then_find_round_trips(pool: SqlitePool) {
        let svc = Service::new(pool);

        let id = svc
            .create("split", "statement-split", config("Liabilities:Card"))
            .await
            .expect("create");
        let found = svc.find_by_name("split").await.expect("find");

        assert_eq!(
            found,
            ReportDefinition {
                id,
                name: "split".to_owned(),
                reporter: "statement-split".to_owned(),
                config: config("Liabilities:Card"),
                created_at: found.created_at,
            }
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_duplicate_name_is_invalid_input(pool: SqlitePool) {
        let svc = Service::new(pool);
        svc.create("split", "statement-split", Config::default())
            .await
            .expect("create split");
        let other = svc
            .create("tax", "statement-split", Config::default())
            .await
            .expect("create tax");

        let created = svc.create("split", "other", Config::default()).await;
        let renamed = svc.update(&other, Some("split"), None, None).await;

        for error in [created.map(drop), renamed.map(drop)] {
            assert!(
                matches!(
                    &error,
                    Err(BcError::InvalidInput(m)) if m == "report definition 'split' already exists"
                ),
                "{error:?}"
            );
        }
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_missing_name_is_not_found(pool: SqlitePool) {
        let error = Service::new(pool).find_by_name("split").await;

        assert!(
            matches!(&error, Err(BcError::NotFound(m)) if m == "report definition 'split'"),
            "{error:?}"
        );
    }

    #[rstest]
    #[case::dot("a.b")]
    #[case::empty("")]
    #[case::leading_hyphen("-x")]
    #[case::space("has space")]
    #[case::too_long(&"a".repeat(65))]
    #[tokio::test]
    async fn a_name_outside_the_rule_is_refused(#[case] name: &str) {
        let pool = crate::db::open_db("sqlite::memory:").await.expect("open");
        let svc = Service::new(pool);
        let id = svc
            .create("split", "statement-split", Config::default())
            .await
            .expect("create");

        let created = svc.create(name, "statement-split", Config::default()).await;
        let renamed = svc.update(&id, Some(name), None, None).await;

        for error in [created.map(drop), renamed.map(drop)] {
            assert!(
                matches!(&error, Err(BcError::InvalidInput(m)) if m.contains(RULE)),
                "{error:?}"
            );
        }
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn update_changes_only_what_it_names(pool: SqlitePool) {
        let svc = Service::new(pool);
        let id = svc
            .create("split", "statement-split", config("Liabilities:Card"))
            .await
            .expect("create");
        let mut expected = svc.find_by_name("split").await.expect("find");

        let renamed = svc.update(&id, Some("shared"), None, None).await;
        expected.name = "shared".to_owned();
        assert_eq!(renamed.expect("rename"), expected);

        let moved = svc.update(&id, None, Some("other"), None).await;
        expected.reporter = "other".to_owned();
        assert_eq!(moved.expect("change the reporter"), expected);

        let reconfigured = svc
            .update(&id, None, None, Some(&config("Assets:Bank")))
            .await;
        expected.config = config("Assets:Bank");
        assert_eq!(reconfigured.expect("replace the config"), expected);
        assert_eq!(svc.find_by_name("shared").await.expect("find"), expected);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn definitions_list_by_name_until_deleted(pool: SqlitePool) {
        let svc = Service::new(pool);
        let longest = "z".repeat(64);
        let last = svc
            .create(&longest, "statement-split", Config::default())
            .await
            .expect("create the longest name");
        svc.create("A_1-b", "statement-split", Config::default())
            .await
            .expect("create");
        let names = async || -> Vec<String> {
            let all = svc.list_all().await.expect("list");
            all.into_iter().map(|definition| definition.name).collect()
        };
        assert_eq!(names().await, vec!["A_1-b".to_owned(), longest.clone()]);

        svc.delete(&last).await.expect("delete");

        assert_eq!(names().await, vec!["A_1-b".to_owned()]);
        assert!(matches!(svc.delete(&last).await, Err(BcError::NotFound(_))));
    }

    /// The migration that adds `report_definitions`.
    const VERSION: i64 = 202_701_021_200;

    #[tokio::test]
    async fn the_migration_keeps_existing_import_profiles() {
        let dir = tempfile::tempdir().expect("tempdir");
        let opts = SqliteConnectOptions::new()
            .filename(dir.path().join("db.sqlite"))
            .create_if_missing(true);
        let pool = SqlitePool::connect_with(opts).await.expect("create");
        let earlier = crate::db::MIGRATOR
            .iter()
            .filter(|migration| migration.version < VERSION)
            .cloned()
            .collect();
        Migrator::with_migrations(earlier)
            .run(&pool)
            .await
            .expect("the earlier migrations");
        let profiles = crate::ImportProfileService::new(pool.clone());
        profiles
            .create(
                "bank",
                "csv",
                crate::ImportConfig::from_value(serde_json::json!({})),
            )
            .await
            .expect("seed a profile");
        let before = profiles.list_all().await.expect("list profiles");

        crate::db::MIGRATOR
            .run(&pool)
            .await
            .expect("the new migration");

        assert_eq!(profiles.list_all().await.expect("list profiles"), before);
        let reports = Service::new(pool).list_all().await.expect("list reports");
        assert_eq!(reports, vec![]);
    }
}
