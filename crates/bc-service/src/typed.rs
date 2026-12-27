//! Looking up the tags a client names and typing the metadata it wrote.

use core::str::FromStr as _;
use std::collections::HashMap;
use std::collections::HashSet;

use bc_api::BcError;
use bc_api::Warning;
use bc_api::WarningKind;
use bc_models::MetaEntry;
use bc_models::MetaKey;
use bc_models::MetaType;
use bc_models::MetaValue;

use crate::AppState;

/// Tag IDs for every tag a command names.
#[derive(Debug, Default)]
pub(crate) struct Tags {
    /// ID per text as typed; an untagged path naming nothing is absent.
    ids: HashMap<String, bc_models::TagId>,
    /// Paths this command created, sorted.
    created: Vec<String>,
}

impl Tags {
    /// Returns the IDs `texts` name, each once, in order.
    ///
    /// # Arguments
    ///
    /// * `texts` - Tags as typed. One that was not looked up, or that names
    ///   nothing, is left out.
    ///
    /// # Returns
    ///
    /// The tag IDs.
    #[must_use = "returns the tag IDs and changes nothing"]
    pub(crate) fn ids(&self, texts: &[String]) -> Vec<bc_models::TagId> {
        let mut out = Vec::with_capacity(texts.len());
        for id in texts.iter().filter_map(|text| self.ids.get(text)) {
            if !out.contains(id) {
                out.push(id.clone());
            }
        }
        out
    }

    /// Adds the ID of each path in `texts`, and the paths `made` lists as new.
    fn include(&mut self, texts: Vec<(String, bc_models::TagPath)>, made: bc_core::CreatedTags) {
        for (text, path) in texts {
            if let Some(id) = made.ids.get(&path.to_string()) {
                self.ids.insert(text, id.clone());
            }
        }
        self.created = made.created;
    }

    /// Returns the paths this command created, sorted.
    #[must_use = "returns the created paths and changes nothing"]
    pub(crate) fn created(&self) -> &[String] {
        &self.created
    }
}

impl AppState {
    /// Looks up every tag a command adds or removes, creating the added paths
    /// that do not exist yet.
    ///
    /// A tag is an ID when it parses as one, and a path otherwise. Every text
    /// is checked before the first tag is created, and the tags are created
    /// together or not at all.
    ///
    /// # Arguments
    ///
    /// * `tagged` - The tags to add, as typed.
    /// * `untagged` - The tags to remove, as typed.
    ///
    /// # Returns
    ///
    /// The ID each text names.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::NotFound`] for an ID naming no tag,
    /// [`BcError::Validation`] for a malformed path, or [`BcError::Internal`]
    /// if a lookup or the write fails.
    pub(crate) async fn resolve_tags(
        &self,
        tagged: &[&str],
        untagged: &[&str],
    ) -> Result<Tags, BcError> {
        let (mut out, to_create) = self.known_tags(tagged, untagged).await?;
        let paths: Vec<bc_models::TagPath> = to_create.iter().map(|(_, p)| p.clone()).collect();
        let created = self.tags.create_paths(&paths).await?;
        out.include(to_create, created);
        Ok(out)
    }

    /// Looks up the same tags as [`Self::resolve_tags`] and creates none.
    ///
    /// A path that does not exist yet gets an ID no tag has, so a command can
    /// check what it would write before it creates a tag.
    ///
    /// # Arguments
    ///
    /// * `tagged` - The tags to add, as typed.
    /// * `untagged` - The tags to remove, as typed.
    ///
    /// # Returns
    ///
    /// The ID each text names, for checking only.
    ///
    /// # Errors
    ///
    /// As for [`Self::resolve_tags`].
    pub(crate) async fn preview_tags(
        &self,
        tagged: &[&str],
        untagged: &[&str],
    ) -> Result<Tags, BcError> {
        let (mut out, to_create) = self.known_tags(tagged, untagged).await?;
        let paths: Vec<bc_models::TagPath> = to_create.iter().map(|(_, p)| p.clone()).collect();
        let minted = self.tags.resolve_paths(&paths).await?;
        out.include(to_create, minted);
        Ok(out)
    }

    /// Looks up the IDs and the removed paths among `tagged` and `untagged`.
    ///
    /// # Returns
    ///
    /// The tags found, and each added path with its text.
    ///
    /// # Errors
    ///
    /// As for [`Self::resolve_tags`].
    async fn known_tags(
        &self,
        tagged: &[&str],
        untagged: &[&str],
    ) -> Result<(Tags, Vec<(String, bc_models::TagPath)>), BcError> {
        let known: HashSet<String> = self
            .tags
            .list()
            .await?
            .iter()
            .map(|t| t.id().to_string())
            .collect();
        let mut out = Tags::default();
        let mut to_create: Vec<(String, bc_models::TagPath)> = Vec::new();
        for (text, create) in tagged
            .iter()
            .map(|t| (*t, true))
            .chain(untagged.iter().map(|t| (*t, false)))
        {
            if out.ids.contains_key(text) {
                continue;
            }
            if let Ok(id) = bc_models::TagId::from_str(text) {
                if !known.contains(&id.to_string()) {
                    return Err(BcError::NotFound(format!("tag '{text}'")));
                }
                out.ids.insert(text.to_owned(), id);
                continue;
            }
            let path = bc_models::TagPath::from_str(text)
                .map_err(|e| BcError::Validation(format!("invalid tag path '{text}': {e}")))?;
            if create {
                to_create.push((text.to_owned(), path));
            } else if let Some(id) = self.tags.find_by_path(&path).await? {
                out.ids.insert(text.to_owned(), id);
            }
        }
        Ok((out, to_create))
    }

    /// Builds one metadata entry, taking its type from the registry, or from
    /// the text when the registry does not hold the key.
    ///
    /// # Arguments
    ///
    /// * `key` - The key to file the value under.
    /// * `raw` - The value as typed.
    ///
    /// # Returns
    ///
    /// The entry. A value the registered type cannot read becomes text, which
    /// the write stores flagged, and comes with a warning.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Internal`] if the registry or the accounts cannot be
    /// read.
    pub(crate) async fn typed_entry(
        &self,
        key: MetaKey,
        raw: &str,
    ) -> Result<(MetaEntry, Option<Warning>), BcError> {
        let ty = match self.metadata.get(&key).await? {
            Some(def) => def.ty(),
            None => infer_type(raw),
        };
        let fitted = if ty == MetaType::Account {
            self.account_value(raw).await?
        } else {
            ty.parse_value(raw).ok()
        };
        let Some(value) = fitted else {
            let label = bc_api::MetaTypeDto::from(ty).label();
            let warning = Warning::new(
                WarningKind::MetadataMismatch,
                None,
                format!(
                    "metadata key '{key}' has type {label}, which '{raw}' does not fit; \
                     stored as flagged text"
                ),
            );
            let entry = MetaEntry::new(key, MetaValue::Text(raw.to_owned()));
            return Ok((entry, Some(warning)));
        };
        Ok((MetaEntry::new(key, value), None))
    }

    /// Reads `raw` as an account: an ID as it stands, or the path of an
    /// existing account. `None` when it is neither.
    async fn account_value(&self, raw: &str) -> Result<Option<MetaValue>, BcError> {
        if let Ok(id) = raw.parse::<bc_models::AccountId>() {
            return Ok(Some(MetaValue::Account(id)));
        }
        let Ok(path) = bc_core::AccountPath::parse(raw) else {
            return Ok(None);
        };
        let resolver = bc_core::AccountResolver::load(&self.accounts).await?;
        if let bc_core::Resolution::Resolved { id, .. } = resolver.resolve(&path) {
            return Ok(Some(MetaValue::Account(id)));
        }
        Ok(None)
    }
}

/// Reports whether `raw` is a decimal value followed by a commodity code.
///
/// [`bc_models::CommodityCode`] is unvalidated free text, so
/// [`MetaType::Amount`]'s parser accepts `3 kids`. Inference must not: a key
/// whose first value happens to read as a count of something would be
/// registered as an amount for good.
fn looks_like_amount(raw: &str) -> bool {
    let Some((value, commodity)) = raw.split_once(' ') else {
        return false;
    };
    if value.parse::<rust_decimal::Decimal>().is_err() {
        return false;
    }
    let mut chars = commodity.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_uppercase()
        && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '.' || c == '_')
}

/// Infers the type of a value written under a key the registry does not hold.
///
/// The first matching rule wins: `true`/`false` exactly, then a date, a
/// timestamp, a decimal, an amount, and text for everything else.
///
/// [`MetaType::Account`] is never inferred. An account path is
/// indistinguishable from text and an account ID is opaque, so guessing would
/// mint account-typed keys out of prose. Registering one takes a write
/// followed by a retype of the key.
fn infer_type(raw: &str) -> MetaType {
    if raw == "true" || raw == "false" {
        MetaType::Boolean
    } else if raw.parse::<jiff::civil::Date>().is_ok() {
        MetaType::Date
    } else if raw.parse::<jiff::Timestamp>().is_ok() {
        MetaType::Timestamp
    } else if raw.parse::<rust_decimal::Decimal>().is_ok() {
        MetaType::Number
    } else if looks_like_amount(raw) {
        MetaType::Amount
    } else {
        MetaType::Text
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use core::str::FromStr as _;

    use bc_models::MetaType;
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::infer_type;

    #[rstest]
    #[case::word("person")]
    #[case::path("person:a")]
    #[case::bare_prefix("tag")]
    #[case::prefixed_word("tag_person")]
    fn a_tag_path_never_reads_as_an_id(#[case] text: &str) {
        assert!(
            bc_models::TagId::from_str(text).is_err(),
            "'{text}' parsed as an ID"
        );
    }

    #[rstest]
    #[case("true", MetaType::Boolean)]
    #[case("false", MetaType::Boolean)]
    #[case("2026-01-15", MetaType::Date)]
    #[case("2023-11-14T22:13:20Z", MetaType::Timestamp)]
    #[case("1502", MetaType::Number)]
    #[case("-42.50", MetaType::Number)]
    #[case("42.00 AUD", MetaType::Amount)]
    #[case("Generic Grocer", MetaType::Text)]
    #[case("", MetaType::Text)]
    #[case("True", MetaType::Text)]
    #[case::a_count_of_something("3 kids", MetaType::Text)]
    #[case::a_longer_count("2 large boxes", MetaType::Text)]
    #[case::an_account_path("Assets:Bank:Savings", MetaType::Text)]
    fn a_new_key_takes_the_type_its_value_reads_as(#[case] raw: &str, #[case] expected: MetaType) {
        assert_eq!(infer_type(raw), expected);
        // Otherwise registration would record a type the first write cannot
        // satisfy.
        let parsed = expected.parse_value(raw).expect("the inferred type reads");
        assert_eq!(parsed.canonical(), raw);
    }
}
