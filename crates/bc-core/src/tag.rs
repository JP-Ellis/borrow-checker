//! Tag projection service: hierarchy lifecycle, path resolution, and membership.

use std::collections::HashMap;

use bc_models::Tag;
use bc_models::TagForest;
use bc_models::TagId;
use bc_models::TagPath;
use jiff::Timestamp;
use sqlx::SqlitePool;

use crate::BcError;
use crate::BcResult;

/// Raw row from the `tags` table.
#[derive(sqlx::FromRow)]
struct TagRow {
    /// Raw tag ID string.
    id: String,
    /// Leaf name segment.
    name: String,
    /// Raw parent tag ID string, if any.
    parent_id: Option<String>,
    /// Optional description.
    description: Option<String>,
    /// ISO 8601 creation timestamp.
    created_at: String,
}

impl TryFrom<TagRow> for Tag {
    type Error = BcError;

    fn try_from(row: TagRow) -> BcResult<Self> {
        let id = row
            .id
            .parse::<TagId>()
            .map_err(|e| BcError::BadData(format!("invalid tag id '{}': {e}", row.id)))?;
        let parent_id = row
            .parent_id
            .map(|p| {
                p.parse::<TagId>()
                    .map_err(|e| BcError::BadData(format!("invalid parent tag id '{p}': {e}")))
            })
            .transpose()?;
        let created_at = row.created_at.parse::<Timestamp>().map_err(|e| {
            BcError::BadData(format!("invalid created_at '{}': {e}", row.created_at))
        })?;
        Ok(Tag::builder()
            .id(id)
            .name(row.name)
            .maybe_parent_id(parent_id)
            .maybe_description(row.description)
            .created_at(created_at)
            .build())
    }
}

/// The outcome of materialising a batch of tag paths.
///
/// Re-exported from the crate root as [`crate::CreatedTags`].
#[non_exhaustive]
#[derive(Debug, Clone, Default)]
pub struct Created {
    /// Leaf tag ID for every requested path, keyed by the path as rendered by
    /// `TagPath::to_string`. Two spellings of one tag map to one ID.
    pub ids: HashMap<String, TagId>,
    /// The rendered paths whose leaf did not exist and was created, sorted and
    /// deduplicated. This is the report a caller shows the user.
    ///
    /// Only the *requested* paths are listed here, never their ancestors:
    /// creating `a:b` in an empty tree brings both `a` and `a:b` into
    /// existence, but only `a:b` — the path actually asked for — appears in
    /// this list.
    pub created: Vec<String>,
    /// Every tag ID this call minted, parents before children. Unlike
    /// [`Self::created`] this includes the ancestors minted on the way to a
    /// requested leaf. From [`Service::create_paths`] each ID is a persisted
    /// `tags` row, so the list is exactly what a discard has to reverse; from
    /// [`Service::resolve_paths`] the IDs were never written and must not be
    /// recorded against anything.
    pub minted: Vec<TagId>,
}

/// Tag service: owns the `tags` hierarchy and all tag membership join tables.
#[derive(Debug, Clone)]
pub struct Service {
    /// Shared SQLite connection pool.
    pool: SqlitePool,
}

impl Service {
    /// Creates a new [`Service`] with the given connection pool.
    #[must_use = "constructs a tag `Service` without touching the database"]
    #[inline]
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// Loads every tag into a [`TagForest`] for path resolution and navigation.
    ///
    /// # Returns
    ///
    /// A forest containing all tags in the database.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Database`] on query failure or [`BcError::BadData`] if a
    /// stored row cannot be parsed.
    #[inline]
    pub async fn forest(&self) -> BcResult<TagForest> {
        Ok(TagForest::new(self.list().await?))
    }

    /// Lists all tags in creation order.
    ///
    /// # Returns
    ///
    /// Every tag in the database.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Database`] on query failure or [`BcError::BadData`] if a
    /// stored row cannot be parsed.
    #[inline]
    pub async fn list(&self) -> BcResult<Vec<Tag>> {
        let rows: Vec<TagRow> = sqlx::query_as(
            "SELECT id, name, parent_id, description, created_at FROM tags ORDER BY created_at",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(Tag::try_from).collect()
    }

    /// Finds a tag by ID.
    ///
    /// # Arguments
    ///
    /// * `id` - The tag ID to look up.
    ///
    /// # Returns
    ///
    /// `Some(tag)` if found, `None` otherwise.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Database`] on query failure or [`BcError::BadData`] if the
    /// stored row cannot be parsed.
    #[inline]
    pub async fn find_by_id(&self, id: &TagId) -> BcResult<Option<Tag>> {
        let row: Option<TagRow> = sqlx::query_as(
            "SELECT id, name, parent_id, description, created_at FROM tags WHERE id = ?",
        )
        .bind(id.to_string())
        .fetch_optional(&self.pool)
        .await?;
        row.map(Tag::try_from).transpose()
    }

    /// Materialises every path in `paths`, creating only what is missing. This
    /// is the only tag-creation path; [`Self::create_path`] delegates here.
    ///
    /// Every path is resolved and created in one pass over a single snapshot, so
    /// a batch of thousands costs one `SELECT` rather than one per path. Paths
    /// are processed in the order given, and each insert updates the snapshot, so
    /// two paths sharing an ancestor create it once.
    ///
    /// Segment names match case-insensitively, with the reuse and concurrency
    /// caveats documented on [`Self::create_path`].
    ///
    /// # Arguments
    ///
    /// * `paths` - The paths to materialise; duplicates are harmless.
    ///
    /// # Returns
    ///
    /// A [`Created`] mapping every requested path to its leaf ID, alongside the
    /// paths this call *directly* brought into existence. Only the requested
    /// paths themselves are listed here: materialising `a:b` may also create the
    /// intermediate ancestor `a`, which is not separately reported.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Database`] on query or insert failure, or
    /// [`BcError::BadData`] if a stored row cannot be parsed.
    #[inline]
    pub async fn create_paths(&self, paths: &[TagPath]) -> BcResult<Created> {
        if paths.is_empty() {
            return Ok(Created::default());
        }

        // Snapshot before opening the transaction, not inside it: `list` goes to
        // the pool for its own connection, and holding one here while asking for
        // a second stalls a pool that has only one to give.
        let known = self.list().await?;
        let mut db_tx = self.pool.begin().await?;
        let out = Self::materialise(paths, known, Some(&mut db_tx)).await?;
        db_tx.commit().await?;
        Ok(out)
    }

    /// Resolves every path in `paths` without creating anything.
    ///
    /// The read-only counterpart to [`Self::create_paths`], for callers that
    /// must report what an operation would do before doing it. Shares one
    /// implementation with it, so the two cannot disagree about which paths are
    /// missing.
    ///
    /// # Arguments
    ///
    /// * `paths` - The paths to resolve; duplicates are harmless.
    ///
    /// # Returns
    ///
    /// A [`Created`] whose `ids` covers every requested path and whose `created`
    /// names the paths that **would** be created. The IDs of those paths are
    /// freshly minted and never persisted: they exist so a caller's downstream
    /// tag handling behaves identically to a real run's, and they are not valid
    /// keys for any later query.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Database`] on query failure, or [`BcError::BadData`]
    /// if a stored row cannot be parsed.
    #[inline]
    pub async fn resolve_paths(&self, paths: &[TagPath]) -> BcResult<Created> {
        if paths.is_empty() {
            return Ok(Created::default());
        }
        let known = self.list().await?;
        Self::materialise(paths, known, None).await
    }

    /// Walks `paths` against one snapshot, minting an ID per missing segment.
    ///
    /// The single implementation behind [`Self::create_paths`] and
    /// [`Self::resolve_paths`]: with a writer it persists each minted ID, and
    /// without one it mints the same IDs and discards them. Both keep the
    /// snapshot current as they go, so two paths sharing an ancestor mint it
    /// once either way.
    ///
    /// # Arguments
    ///
    /// * `paths` - The paths to walk; duplicates are harmless.
    /// * `known` - Every tag that already exists, loaded by the caller before it
    ///   opened any transaction.
    /// * `writer` - The transaction to insert into, or `None` to write nothing.
    ///
    /// # Returns
    ///
    /// A [`Created`] mapping every requested path to its leaf ID, alongside the
    /// paths whose leaf did not already exist.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Database`] on insert failure.
    async fn materialise(
        paths: &[TagPath],
        mut known: Vec<Tag>,
        mut writer: Option<&mut sqlx::Transaction<'_, sqlx::Sqlite>>,
    ) -> BcResult<Created> {
        let mut out = Created::default();

        for path in paths {
            let rendered = path.to_string();
            let mut parent: Option<TagId> = None;
            let mut minted = false;
            for segment in path.segments() {
                let found = known
                    .iter()
                    .find(|t| eq_name(t.name(), segment) && t.parent_id() == parent.as_ref())
                    .map(|t| t.id().clone());

                let id = if let Some(id) = found {
                    id
                } else {
                    let new_id = TagId::new();
                    let created_at = Timestamp::now();
                    if let Some(db_tx) = writer.as_deref_mut() {
                        sqlx::query(
                            "INSERT INTO tags (id, name, parent_id, created_at) \
                             VALUES (?, ?, ?, ?)",
                        )
                        .bind(new_id.to_string())
                        .bind(segment)
                        .bind(parent.as_ref().map(TagId::to_string))
                        .bind(created_at.to_string())
                        .execute(&mut **db_tx)
                        .await?;
                    }
                    // Keep the snapshot current so a later segment — or a later
                    // path in this batch — resolves against what was just
                    // inserted.
                    known.push(
                        Tag::builder()
                            .id(new_id.clone())
                            .name(segment.clone())
                            .maybe_parent_id(parent.clone())
                            .created_at(created_at)
                            .build(),
                    );
                    minted = true;
                    out.minted.push(new_id.clone());
                    new_id
                };
                parent = Some(id);
            }

            if let Some(leaf) = parent {
                if minted {
                    out.created.push(rendered.clone());
                }
                out.ids.insert(rendered, leaf);
            }
        }

        out.created.sort_unstable();
        out.created.dedup();
        Ok(out)
    }

    /// Creates the tag hierarchy for `path`, reusing existing ancestors and
    /// creating only the missing segments. This is the single-path form of
    /// [`Self::create_paths`], which does the work.
    ///
    /// Segment names match case-insensitively (see `eq_name`), so requesting
    /// `person:Alpha` when `person:alpha` exists returns the existing tag rather
    /// than forking a second one. This is what keeps two siblings from ever
    /// differing only by case, which in turn is what makes case-folded
    /// resolution unambiguous. The reuse decision is made against a snapshot
    /// taken before the first insert, so two concurrent calls can still race;
    /// `idx_tags_sibling_unique` rejects the loser, except for names whose
    /// case-variance is non-ASCII, which `NOCASE` cannot see.
    ///
    /// # Arguments
    ///
    /// * `path` - The hierarchical path to materialise (e.g. `person:alpha`).
    ///
    /// # Returns
    ///
    /// The ID of the leaf (last-segment) tag.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Database`] on query/insert failure or [`BcError::BadData`]
    /// if a stored row cannot be parsed.
    #[inline]
    pub async fn create_path(&self, path: &TagPath) -> BcResult<TagId> {
        let outcome = self.create_paths(std::slice::from_ref(path)).await?;
        outcome
            .ids
            .get(&path.to_string())
            .cloned()
            .ok_or_else(|| BcError::BadData("tag path had no segments".to_owned()))
    }

    /// Resolves a full colon-path to an existing tag ID.
    ///
    /// Walks the hierarchy segment by segment from the root, matching each name
    /// against the children of the previously matched tag.
    ///
    /// # Arguments
    ///
    /// * `path` - The hierarchical path to resolve (e.g. `person:alpha`).
    ///
    /// # Returns
    ///
    /// `Some(id)` if a tag with exactly this path exists, `None` otherwise.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Database`] on query failure or [`BcError::BadData`] if a
    /// stored row cannot be parsed.
    #[inline]
    pub async fn find_by_path(&self, path: &TagPath) -> BcResult<Option<TagId>> {
        let tags = self.list().await?;
        Ok(resolve_path_in(&tags, path))
    }

    /// Renames a tag's leaf-name segment. Descendant paths update automatically.
    ///
    /// # Arguments
    ///
    /// * `id` - The tag to rename.
    /// * `new_name` - The new leaf name (must be unique among the tag's siblings).
    ///
    /// # Returns
    ///
    /// Nothing on success.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::NotFound`] if the tag does not exist; [`BcError::InvalidInput`]
    /// if a sibling already has `new_name`, matching case-insensitively (see `eq_name`)
    /// — renaming never merges into that sibling; [`BcError::Database`] on update
    /// failure.
    #[inline]
    pub async fn rename(&self, id: &TagId, new_name: &str) -> BcResult<()> {
        let current = self
            .find_by_id(id)
            .await?
            .ok_or_else(|| BcError::NotFound(format!("tag '{id}'")))?;
        let known = self.list().await?;
        let clash = known.iter().any(|t| {
            t.id() != id && t.parent_id() == current.parent_id() && eq_name(t.name(), new_name)
        });
        if clash {
            return Err(BcError::InvalidInput(format!(
                "a sibling tag named '{new_name}' already exists; tag names are \
                 case-insensitive, so it may differ only in case"
            )));
        }

        sqlx::query("UPDATE tags SET name = ? WHERE id = ?")
            .bind(new_name)
            .bind(id.to_string())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Deletes a tag, its entire subtree, and every membership row referencing any
    /// tag in that subtree.
    ///
    /// Hard-errors if any tag in the subtree is referenced as a budget revision's
    /// `tag_filter`, to avoid silently breaking a budget definition.
    ///
    /// # Arguments
    ///
    /// * `id` - The root of the subtree to delete.
    ///
    /// # Returns
    ///
    /// Nothing on success.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::NotFound`] if the tag does not exist;
    /// [`BcError::TagInUse`] if a subtree tag is a budget filter;
    /// [`BcError::Database`] on failure; [`BcError::BadData`] on row parse failure.
    #[inline]
    pub async fn delete(&self, id: &TagId) -> BcResult<()> {
        let forest = self.forest().await?;
        if forest.get(id).is_none() {
            return Err(BcError::NotFound(format!("tag '{id}'")));
        }
        // Root first, then descendants in pre-order: every parent precedes its children.
        let mut subtree: Vec<TagId> = vec![id.clone()];
        subtree.extend(forest.descendants_of(id).map(|t| t.id().clone()));
        let id_strings: Vec<String> = subtree.iter().map(TagId::to_string).collect();

        let mut tx = self.pool.begin().await?;
        for sid in &id_strings {
            let used: Option<(String,)> =
                sqlx::query_as("SELECT id FROM budget_revisions WHERE tag_filter = ?")
                    .bind(sid)
                    .fetch_optional(&mut *tx)
                    .await?;
            if used.is_some() {
                return Err(BcError::TagInUse(format!("tag {sid} is a budget filter")));
            }
        }
        for sid in &id_strings {
            sqlx::query("DELETE FROM account_tags WHERE tag_id = ?")
                .bind(sid)
                .execute(&mut *tx)
                .await?;
            sqlx::query("DELETE FROM transaction_tags WHERE tag_id = ?")
                .bind(sid)
                .execute(&mut *tx)
                .await?;
            sqlx::query("DELETE FROM posting_tags WHERE tag_id = ?")
                .bind(sid)
                .execute(&mut *tx)
                .await?;
        }
        // Delete tags children-first (reverse of root-first pre-order) to satisfy the
        // tags.parent_id self-referential FK under foreign_keys = ON.
        for sid in id_strings.iter().rev() {
            sqlx::query("DELETE FROM tags WHERE id = ?")
                .bind(sid)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Resolves a colon-path to an existing tag ID, erroring if it does not exist.
    ///
    /// Used when saving transactions/postings/accounts: tag references must point
    /// at tags that were created deliberately (no implicit creation from input).
    ///
    /// # Arguments
    ///
    /// * `path` - The hierarchical path to resolve.
    ///
    /// # Returns
    ///
    /// The ID of the existing leaf tag.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::NotFound`] if no tag matches the path; [`BcError::Database`]
    /// on query failure; [`BcError::BadData`] if a stored row cannot be parsed.
    #[inline]
    pub async fn resolve_existing(&self, path: &TagPath) -> BcResult<TagId> {
        self.find_by_path(path)
            .await?
            .ok_or_else(|| BcError::NotFound(format!("tag '{path}'")))
    }
}

/// Resolves a colon-path against an in-memory tag slice, returning the leaf ID.
///
/// # Arguments
///
/// * `tags` - Every tag to resolve against, in any order.
/// * `path` - The hierarchical path to resolve.
///
/// # Returns
///
/// The leaf tag's ID, or `None` when no tag has this path.
fn resolve_path_in(tags: &[Tag], path: &TagPath) -> Option<TagId> {
    let mut parent: Option<TagId> = None;
    for segment in path.segments() {
        let found = tags
            .iter()
            .find(|t| eq_name(t.name(), segment) && t.parent_id() == parent.as_ref())?;
        parent = Some(found.id().clone());
    }
    parent
}

/// Reports whether two tag name segments name the same tag.
///
/// This is the single definition of tag name equality: every lookup, creation
/// and rename in this module routes through it. Matching is case-insensitive
/// because a tag is an identifier the user types ad hoc — into a filter box or
/// a CLI flag — so `person:Alpha` and `person:alpha` naming two different tags
/// would be noise. Accounts deliberately differ: [`crate::AccountPath`] matches
/// exactly, because Beancount capitalises its roots and is itself
/// case-sensitive, so folding there would invent ambiguity rather than remove
/// it.
///
/// The fold is computed in Rust rather than delegated to SQLite's `NOCASE`, so
/// it reaches non-ASCII letters that `NOCASE` leaves alone — `ÉPÉRGNE` and
/// `épérgne` are the same tag. It is Rust's lowercase mapping, not full Unicode
/// case folding: `STRASSE` and `straße` stay distinct. The `COLLATE NOCASE` on
/// `idx_tags_sibling_unique` is a database backstop against direct SQL, not the
/// rule.
///
/// # Arguments
///
/// * `a` - One name segment.
/// * `b` - The other name segment.
///
/// # Returns
///
/// `true` when the segments differ only by case.
fn eq_name(a: &str, b: &str) -> bool {
    a.chars()
        .flat_map(char::to_lowercase)
        .eq(b.chars().flat_map(char::to_lowercase))
}

/// Inserts account↔tag membership rows on the given connection.
///
/// Accepts an executor (not the pool) so it composes into the caller's existing
/// transaction, keeping the aggregate write atomic.
///
/// # Arguments
///
/// * `conn` - An active SQLite connection (typically `&mut *tx`).
/// * `account_id` - The account to attach tags to.
/// * `tag_ids` - The tags to attach.
///
/// # Errors
///
/// Returns [`BcError::Database`] on insert failure.
pub(crate) async fn insert_account_tags(
    conn: &mut sqlx::SqliteConnection,
    account_id: &bc_models::AccountId,
    tag_ids: &[TagId],
) -> BcResult<()> {
    for tag_id in tag_ids {
        sqlx::query("INSERT INTO account_tags (account_id, tag_id) VALUES (?, ?)")
            .bind(account_id.to_string())
            .bind(tag_id.to_string())
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

/// Inserts transaction↔tag membership rows on the given connection.
///
/// # Arguments
///
/// * `conn` - An active SQLite connection (typically `&mut *tx`).
/// * `tx_id` - The transaction to attach tags to.
/// * `tag_ids` - The tags to attach.
///
/// # Errors
///
/// Returns [`BcError::Database`] on insert failure.
pub(crate) async fn insert_transaction_tags(
    conn: &mut sqlx::SqliteConnection,
    tx_id: &bc_models::TransactionId,
    tag_ids: &[TagId],
) -> BcResult<()> {
    for tag_id in tag_ids {
        sqlx::query("INSERT INTO transaction_tags (transaction_id, tag_id) VALUES (?, ?)")
            .bind(tx_id.to_string())
            .bind(tag_id.to_string())
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

/// Inserts posting↔tag membership rows on the given connection.
///
/// # Arguments
///
/// * `conn` - An active SQLite connection (typically `&mut *tx`).
/// * `posting_id` - The posting to attach tags to.
/// * `tag_ids` - The tags to attach.
///
/// # Errors
///
/// Returns [`BcError::Database`] on insert failure.
pub(crate) async fn insert_posting_tags(
    conn: &mut sqlx::SqliteConnection,
    posting_id: &bc_models::PostingId,
    tag_ids: &[TagId],
) -> BcResult<()> {
    for tag_id in tag_ids {
        sqlx::query("INSERT INTO posting_tags (posting_id, tag_id) VALUES (?, ?)")
            .bind(posting_id.to_string())
            .bind(tag_id.to_string())
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    async fn insert_tag(pool: &SqlitePool, id: &TagId, name: &str, parent: Option<&TagId>) {
        sqlx::query("INSERT INTO tags (id, name, parent_id, created_at) VALUES (?, ?, ?, ?)")
            .bind(id.to_string())
            .bind(name)
            .bind(parent.map(ToString::to_string))
            .bind("2026-01-01T00:00:00Z")
            .execute(pool)
            .await
            .expect("tag insert should succeed");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn forest_resolves_nested_path(pool: SqlitePool) {
        let person_id = TagId::new();
        let alpha_id = TagId::new();
        insert_tag(&pool, &person_id, "person", None).await;
        insert_tag(&pool, &alpha_id, "alpha", Some(&person_id)).await;
        let svc = Service::new(pool);

        let forest = svc.forest().await.expect("forest loads");
        let path = forest.path_of(&alpha_id).expect("path resolves");
        assert_eq!(path.to_string(), "person:alpha");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn find_by_path_matches_existing(pool: SqlitePool) {
        let person_id = TagId::new();
        let alpha_id = TagId::new();
        insert_tag(&pool, &person_id, "person", None).await;
        insert_tag(&pool, &alpha_id, "alpha", Some(&person_id)).await;
        let svc = Service::new(pool);

        let path: TagPath = "person:alpha".parse().expect("valid path");
        let id = svc.find_by_path(&path).await.expect("query ok");
        assert_eq!(id, Some(alpha_id));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn find_by_path_matches_case_insensitively(pool: SqlitePool) {
        let person_id = TagId::new();
        let alpha_id = TagId::new();
        insert_tag(&pool, &person_id, "person", None).await;
        insert_tag(&pool, &alpha_id, "alpha", Some(&person_id)).await;
        let svc = Service::new(pool);

        let path: TagPath = "Person:ALPHA".parse().expect("valid path");
        assert_eq!(
            svc.find_by_path(&path).await.expect("query ok"),
            Some(alpha_id)
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn find_by_path_folds_non_ascii_case(pool: SqlitePool) {
        // Proves the fold is the Rust rule, not SQLite's NOCASE, which is ASCII-only.
        let id = TagId::new();
        insert_tag(&pool, &id, "\u{e9}p\u{e9}rgne", None).await;
        let svc = Service::new(pool);

        let path: TagPath = "\u{c9}P\u{c9}RGNE".parse().expect("valid path");
        assert_eq!(svc.find_by_path(&path).await.expect("query ok"), Some(id));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn find_by_path_returns_none_when_missing(pool: SqlitePool) {
        let person_id = TagId::new();
        insert_tag(&pool, &person_id, "person", None).await;
        let svc = Service::new(pool);

        let path: TagPath = "person:beta".parse().expect("valid path");
        assert_eq!(svc.find_by_path(&path).await.expect("query ok"), None);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn create_path_creates_full_hierarchy(pool: SqlitePool) {
        let svc = Service::new(pool);
        let path: TagPath = "person:alpha".parse().expect("valid path");

        let leaf = svc.create_path(&path).await.expect("create ok");

        let forest = svc.forest().await.expect("forest loads");
        assert_eq!(
            forest.path_of(&leaf).map(|p| p.to_string()),
            Some("person:alpha".to_owned())
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn create_path_reuses_existing_ancestors(pool: SqlitePool) {
        let svc = Service::new(pool);
        let alpha = svc
            .create_path(&"person:alpha".parse().expect("path"))
            .await
            .expect("ok");
        let beta = svc
            .create_path(&"person:beta".parse().expect("path"))
            .await
            .expect("ok");

        let alpha_tag = svc.find_by_id(&alpha).await.expect("ok").expect("exists");
        let beta_tag = svc.find_by_id(&beta).await.expect("ok").expect("exists");
        assert_eq!(
            alpha_tag.parent_id(),
            beta_tag.parent_id(),
            "shared 'person' parent"
        );
        assert_eq!(
            svc.list().await.expect("ok").len(),
            3,
            "person + alpha + beta"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn create_path_reuses_a_case_variant_sibling(pool: SqlitePool) {
        let svc = Service::new(pool.clone());
        let first = svc
            .create_path(&"person:alpha".parse().expect("path"))
            .await
            .expect("create ok");

        let second = svc
            .create_path(&"Person:ALPHA".parse().expect("path"))
            .await
            .expect("create ok");

        assert_eq!(first, second);
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tags")
            .fetch_one(&pool)
            .await
            .expect("count tags");
        assert_eq!(count, 2);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn create_path_is_idempotent(pool: SqlitePool) {
        let svc = Service::new(pool);
        let path: TagPath = "a:b:c".parse().expect("path");
        let first = svc.create_path(&path).await.expect("ok");
        let second = svc.create_path(&path).await.expect("ok");
        assert_eq!(first, second);
        assert_eq!(svc.list().await.expect("ok").len(), 3);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn create_paths_reports_only_the_newly_created(pool: SqlitePool) {
        let svc = Service::new(pool);
        svc.create_path(&"person:alpha".parse().expect("path"))
            .await
            .expect("seed");

        let paths: Vec<TagPath> = vec![
            "person:alpha".parse().expect("path"),
            "person:beta".parse().expect("path"),
        ];
        let outcome = svc.create_paths(&paths).await.expect("create ok");

        assert_eq!(outcome.created, vec!["person:beta".to_owned()]);
        assert_eq!(outcome.ids.len(), 2);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn create_paths_reports_every_minted_row_parents_first(pool: SqlitePool) {
        let svc = Service::new(pool);
        let paths: Vec<TagPath> = vec![
            "food:groceries".parse().expect("path"),
            "food:dining".parse().expect("path"),
        ];
        let outcome = svc.create_paths(&paths).await.expect("create ok");

        assert_eq!(
            outcome.minted.len(),
            3,
            "food, food:groceries and food:dining; the shared ancestor once"
        );
        let leaf = svc
            .find_by_id(outcome.ids.get("food:groceries").expect("leaf id"))
            .await
            .expect("find")
            .expect("exists");
        assert_eq!(
            outcome.minted.first(),
            leaf.parent_id(),
            "the ancestor is minted before either leaf"
        );
        assert_eq!(
            outcome.created,
            vec!["food:dining".to_owned(), "food:groceries".to_owned()],
            "`created` still lists only the requested leaves"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn create_paths_maps_case_variants_to_one_tag(pool: SqlitePool) {
        let svc = Service::new(pool);
        let paths: Vec<TagPath> = vec![
            "alpha".parse().expect("path"),
            "ALPHA".parse().expect("path"),
        ];

        let outcome = svc.create_paths(&paths).await.expect("create ok");

        assert_eq!(outcome.created, vec!["alpha".to_owned()]);
        assert_eq!(
            outcome.ids.get("alpha"),
            outcome.ids.get("ALPHA"),
            "both spellings must name one tag"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn resolve_existing_returns_id(pool: SqlitePool) {
        let svc = Service::new(pool);
        let made = svc
            .create_path(&"person:alpha".parse().expect("path"))
            .await
            .expect("ok");
        let got = svc
            .resolve_existing(&"person:alpha".parse().expect("path"))
            .await
            .expect("ok");
        assert_eq!(got, made);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn resolve_existing_errors_when_missing(pool: SqlitePool) {
        let svc = Service::new(pool);
        let err = svc
            .resolve_existing(&"person:nope".parse().expect("path"))
            .await
            .expect_err("missing tag must error");
        assert!(matches!(err, BcError::NotFound(_)));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn rename_updates_descendant_paths(pool: SqlitePool) {
        let svc = Service::new(pool);
        svc.create_path(&"person:alpha".parse().expect("path"))
            .await
            .expect("ok");
        let person = svc
            .find_by_path(&"person".parse().expect("path"))
            .await
            .expect("ok")
            .expect("exists");
        let alpha = svc
            .find_by_path(&"person:alpha".parse().expect("path"))
            .await
            .expect("ok")
            .expect("exists");

        svc.rename(&person, "people").await.expect("rename ok");

        let forest = svc.forest().await.expect("ok");
        assert_eq!(
            forest.path_of(&alpha).map(|p| p.to_string()),
            Some("people:alpha".to_owned())
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn rename_rejects_sibling_collision(pool: SqlitePool) {
        let svc = Service::new(pool);
        let alpha = svc
            .create_path(&"person:alpha".parse().expect("path"))
            .await
            .expect("ok");
        svc.create_path(&"person:beta".parse().expect("path"))
            .await
            .expect("ok");

        let err = svc
            .rename(&alpha, "beta")
            .await
            .expect_err("collision must error");
        assert!(matches!(err, BcError::InvalidInput(_)));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn rename_rejects_a_case_variant_sibling(pool: SqlitePool) {
        let parent_id = TagId::new();
        let alpha_id = TagId::new();
        let beta_id = TagId::new();
        insert_tag(&pool, &parent_id, "person", None).await;
        insert_tag(&pool, &alpha_id, "alpha", Some(&parent_id)).await;
        insert_tag(&pool, &beta_id, "beta", Some(&parent_id)).await;
        let svc = Service::new(pool);

        let err = svc
            .rename(&beta_id, "ALPHA")
            .await
            .expect_err("renaming onto a case-variant sibling should fail");

        assert!(matches!(err, BcError::InvalidInput(_)), "got {err:?}");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn rename_allows_own_case_variant(pool: SqlitePool) {
        let parent_id = TagId::new();
        let alpha_id = TagId::new();
        insert_tag(&pool, &parent_id, "person", None).await;
        insert_tag(&pool, &alpha_id, "alpha", Some(&parent_id)).await;
        let svc = Service::new(pool);

        svc.rename(&alpha_id, "Alpha")
            .await
            .expect("renaming a tag to a case-variant of its own name should succeed");

        let renamed = svc
            .find_by_id(&alpha_id)
            .await
            .expect("query ok")
            .expect("tag still exists");
        assert_eq!(renamed.name(), "Alpha");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn rename_missing_tag_errors(pool: SqlitePool) {
        let svc = Service::new(pool);
        let err = svc
            .rename(&TagId::new(), "x")
            .await
            .expect_err("missing must error");
        assert!(matches!(err, BcError::NotFound(_)));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn direct_sql_cannot_fork_a_case_variant_sibling(pool: SqlitePool) {
        let parent_id = TagId::new();
        let alpha_id = TagId::new();
        insert_tag(&pool, &parent_id, "person", None).await;
        insert_tag(&pool, &alpha_id, "alpha", Some(&parent_id)).await;

        let result =
            sqlx::query("INSERT INTO tags (id, name, parent_id, created_at) VALUES (?, ?, ?, ?)")
                .bind(TagId::new().to_string())
                .bind("ALPHA")
                .bind(parent_id.to_string())
                .bind("2026-01-01T00:00:00Z")
                .execute(&pool)
                .await;

        assert!(result.is_err(), "the unique index should reject the insert");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn delete_cascades_subtree_and_memberships(pool: SqlitePool) {
        let svc = Service::new(pool.clone());
        let person = svc
            .create_path(&"person".parse().expect("path"))
            .await
            .expect("ok");
        let alpha = svc
            .create_path(&"person:alpha".parse().expect("path"))
            .await
            .expect("ok");

        // account_tags.account_id has an FK, so insert a real account first.
        let account_id = bc_models::AccountId::new();
        sqlx::query(
            "INSERT INTO accounts (id, name, account_type, created_at) VALUES (?, ?, ?, ?)",
        )
        .bind(account_id.to_string())
        .bind("Test")
        .bind("asset")
        .bind("2026-01-01T00:00:00Z")
        .execute(&pool)
        .await
        .expect("account insert ok");
        sqlx::query("INSERT INTO account_tags (account_id, tag_id) VALUES (?, ?)")
            .bind(account_id.to_string())
            .bind(alpha.to_string())
            .execute(&pool)
            .await
            .expect("membership insert ok");

        svc.delete(&person).await.expect("delete ok");

        assert!(svc.list().await.expect("ok").is_empty(), "subtree removed");
        let remaining: (i64,) = sqlx::query_as("SELECT count(*) FROM account_tags")
            .fetch_one(&pool)
            .await
            .expect("count ok");
        assert_eq!(remaining.0, 0, "memberships removed");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn resolve_paths_reports_what_it_would_create(pool: SqlitePool) {
        let tags = Service::new(pool.clone());
        let existing: TagPath = "holiday".parse().expect("a valid path");
        tags.create_paths(core::slice::from_ref(&existing))
            .await
            .expect("the tag is created");
        let asked: Vec<TagPath> = vec![
            "holiday".parse().expect("a valid path"),
            "travel:flights".parse().expect("a valid path"),
        ];

        let resolved = tags.resolve_paths(&asked).await.expect("resolution");

        assert_eq!(resolved.created, vec!["travel:flights".to_owned()]);
        assert_eq!(resolved.ids.len(), 2);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn resolve_paths_writes_nothing(pool: SqlitePool) {
        let tags = Service::new(pool.clone());
        let asked: Vec<TagPath> = vec!["travel:flights".parse().expect("a valid path")];

        tags.resolve_paths(&asked).await.expect("resolution");

        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tags")
            .fetch_one(&pool)
            .await
            .expect("the count");
        assert_eq!(count, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn resolve_paths_reuses_an_existing_leaf_id(pool: SqlitePool) {
        let tags = Service::new(pool.clone());
        let path: TagPath = "holiday".parse().expect("a valid path");
        let created = tags
            .create_paths(core::slice::from_ref(&path))
            .await
            .expect("the tag is created");

        let resolved = tags
            .resolve_paths(core::slice::from_ref(&path))
            .await
            .expect("resolution");

        assert_eq!(resolved.ids.get("holiday"), created.ids.get("holiday"));
        assert_eq!(resolved.created, Vec::<String>::new());
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn delete_blocks_when_used_by_budget_filter(pool: SqlitePool) {
        let svc = Service::new(pool.clone());
        let person = svc
            .create_path(&"person".parse().expect("path"))
            .await
            .expect("ok");

        let account_id = bc_models::AccountId::new();
        sqlx::query(
            "INSERT INTO accounts (id, name, account_type, created_at) VALUES (?, ?, ?, ?)",
        )
        .bind(account_id.to_string())
        .bind("Test")
        .bind("asset")
        .bind("2026-01-01T00:00:00Z")
        .execute(&pool)
        .await
        .expect("account insert ok");

        let budget_id = bc_models::BudgetId::new();
        sqlx::query("INSERT INTO budgets (id, account_id, created_at) VALUES (?, ?, ?)")
            .bind(budget_id.to_string())
            .bind(account_id.to_string())
            .bind("2026-01-01T00:00:00Z")
            .execute(&pool)
            .await
            .expect("budget insert ok");

        let revision_id = bc_models::BudgetRevisionId::new();
        sqlx::query(
            "INSERT INTO budget_revisions \
             (id, budget_id, effective_from, name, target_amount, target_currency, \
              period, rollover, intent, tag_filter, created_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'limit', ?, ?)",
        )
        .bind(revision_id.to_string())
        .bind(budget_id.to_string())
        .bind("2026-01-01")
        .bind(None::<String>)
        .bind(None::<String>)
        .bind(None::<String>)
        .bind("monthly")
        .bind("reset_to_zero")
        .bind(person.to_string())
        .bind("2026-01-01T00:00:00Z")
        .execute(&pool)
        .await
        .expect("revision insert ok");

        let err = svc.delete(&person).await.expect_err("must block");
        assert!(matches!(err, BcError::TagInUse(_)));
    }
}
