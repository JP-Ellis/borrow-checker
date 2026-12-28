//! Command handlers for commodity/currency queries.

use bc_api::Reply;

use crate::AppState;
use crate::Handle;
use crate::currencies::Currencies;

/// Lists all active commodities/currencies for the UI.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Internal`] if the database query fails.
impl Handle<bc_api::commands::ListCurrencies> for AppState {
    async fn handle(
        &self,
        _args: bc_api::commands::NoArgs,
    ) -> Result<Reply<Vec<bc_api::CommodityInfo>>, bc_api::BcError> {
        let list = self.commodities.list_all().await?;
        Ok(Reply::new(
            list.iter().map(bc_api::CommodityInfo::from).collect(),
        ))
    }
}

/// Finds the commodity a marker names, by the rule an import resolves one.
///
/// # Errors
///
/// Returns [`bc_api::BcError::NotFound`] if nothing matches, or
/// [`bc_api::BcError::Internal`] if the registry cannot be read.
impl Handle<bc_api::commands::FindCommodity> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::FindCommodityArgs,
    ) -> Result<Reply<bc_api::CommodityInfo>, bc_api::BcError> {
        let bc_api::commands::FindCommodityArgs { marker } = args;
        let all = self.commodities.list_all().await?;
        let currencies = Currencies::from(bc_core::CommodityResolver::from_commodities(&all));
        let code = currencies.marked(&marker);
        all.iter()
            .find(|c| Some(c.code()) == code)
            .map(|c| Reply::new(bc_api::CommodityInfo::from(c)))
            .ok_or_else(|| bc_api::BcError::NotFound(format!("commodity '{marker}'")))
    }
}

/// Creates a new commodity/currency.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] if the id or a marker is invalid,
/// or [`bc_api::BcError::Internal`] if the database write fails.
impl Handle<bc_api::commands::CreateCurrency> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::CreateCurrencyArgs,
    ) -> Result<Reply<bc_api::CommodityInfo>, bc_api::BcError> {
        let bc_api::commands::CreateCurrencyArgs { info } = args;
        let c = bc_models::Commodity::try_from(info)?;
        let stored = self.commodities.create(&c).await?;
        Ok(Reply::new(bc_api::CommodityInfo::from(&stored)))
    }
}

/// Takes from `stored` the five fields the web form does not show.
///
/// # Arguments
///
/// * `incoming` - The commodity as the form sent it.
/// * `stored` - The persisted commodity with the same ID.
///
/// # Returns
///
/// `incoming` with the stored `name`, `exchange`, `description`, `active_from`
/// and `active_until`.
fn keep_unshown_fields(
    incoming: &bc_models::Commodity,
    stored: &bc_models::Commodity,
) -> bc_models::Commodity {
    bc_models::Commodity::builder()
        .id(incoming.id().clone())
        .code(incoming.code().to_owned())
        .maybe_name(stored.name())
        .maybe_exchange(stored.exchange())
        .maybe_description(stored.description())
        .aliases(incoming.aliases().to_vec())
        .decimals(incoming.decimals())
        .is_iso(incoming.is_iso())
        .symbol_after(incoming.symbol_after())
        .maybe_symbol(incoming.symbol())
        .maybe_active_from(stored.active_from())
        .maybe_active_until(stored.active_until())
        .build()
}

/// Updates an existing commodity/currency (its code is immutable).
///
/// The web form does not show `name`, `exchange`, `description`, `active_from`
/// or `active_until`. This ignores whatever arrives in them and keeps the
/// stored values.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] if the id or a marker is invalid,
/// or if the id does not match any stored commodity, or
/// [`bc_api::BcError::Internal`] if the database write fails.
impl Handle<bc_api::commands::UpdateCurrency> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::UpdateCurrencyArgs,
    ) -> Result<Reply<()>, bc_api::BcError> {
        let bc_api::commands::UpdateCurrencyArgs { info } = args;
        let incoming = bc_models::Commodity::try_from(info)?;
        let all = self.commodities.list_all().await?;
        let stored = all
            .iter()
            .find(|c| c.id() == incoming.id())
            .ok_or_else(|| {
                bc_api::BcError::Validation(format!(
                    "no commodity with id '{}' to update",
                    incoming.id()
                ))
            })?;
        let merged = keep_unshown_fields(&incoming, stored);
        self.commodities.update(&merged).await?;
        Ok(Reply::new(()))
    }
}

/// Applies alias additions and removals to a stored alias list.
///
/// Removing an absent alias, or adding one that is present or named twice, is
/// an error, so a typo surfaces. The registry would also refuse a duplicate,
/// but its message names the commodity's own code as the conflicting holder.
///
/// # Arguments
///
/// * `stored` - The commodity's current aliases.
/// * `add` - Aliases to add.
/// * `remove` - Aliases to remove.
///
/// # Returns
///
/// The surviving aliases in stored order, then the additions.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] naming the first alias refused.
fn merge_aliases(
    stored: &[String],
    add: Vec<String>,
    remove: &[String],
) -> Result<Vec<String>, bc_api::BcError> {
    if let Some(alias) = remove.iter().find(|a| !stored.contains(a)) {
        return Err(bc_api::BcError::Validation(format!(
            "no alias '{alias}' to remove"
        )));
    }
    let mut merged: Vec<String> = stored
        .iter()
        .filter(|a| !remove.contains(a))
        .cloned()
        .collect();
    let mut added = Vec::with_capacity(add.len());
    for alias in add {
        if stored.contains(&alias) || added.contains(&alias) {
            return Err(bc_api::BcError::Validation(format!(
                "alias '{alias}' already set"
            )));
        }
        added.push(alias);
    }
    merged.append(&mut added);
    Ok(merged)
}

/// Changes the fields a patch names and leaves the rest as stored.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] if the ID is malformed, an alias
/// change is refused or a marker is taken, [`bc_api::BcError::NotFound`] if no
/// commodity has the ID, or [`bc_api::BcError::Internal`] if the database
/// fails.
impl Handle<bc_api::commands::PatchCommodity> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::PatchCommodityArgs,
    ) -> Result<Reply<bc_api::CommodityInfo>, bc_api::BcError> {
        let bc_api::commands::PatchCommodityArgs { id, patch } = args;
        let commodity_id = parse_id(&id)?;
        let all = self.commodities.list_all().await?;
        let stored = all
            .iter()
            .find(|c| *c.id() == commodity_id)
            .ok_or_else(|| bc_api::BcError::NotFound(format!("commodity '{id}'")))?;
        let aliases = merge_aliases(stored.aliases(), patch.add_aliases, &patch.remove_aliases)?;
        let text = |change: Option<Option<String>>, current: Option<&str>| {
            change.unwrap_or_else(|| current.map(str::to_owned))
        };
        let edited = bc_models::Commodity::builder()
            .id(commodity_id)
            .code(stored.code())
            .maybe_name(text(patch.name, stored.name()))
            .maybe_symbol(text(patch.symbol, stored.symbol()))
            .maybe_exchange(text(patch.exchange, stored.exchange()))
            .maybe_description(text(patch.description, stored.description()))
            .aliases(aliases)
            .decimals(patch.decimals.unwrap_or(stored.decimals()))
            .is_iso(patch.is_iso.unwrap_or(stored.is_iso()))
            .symbol_after(patch.symbol_after.unwrap_or(stored.symbol_after()))
            .maybe_active_from(patch.active_from.unwrap_or(stored.active_from()))
            .maybe_active_until(patch.active_until.unwrap_or(stored.active_until()))
            .build();
        let stored_as = self.commodities.update(&edited).await?;
        Ok(Reply::new(bc_api::CommodityInfo::from(&stored_as)))
    }
}

/// Parses a commodity ID.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] naming the malformed text.
fn parse_id(id: &str) -> Result<bc_models::CommodityId, bc_api::BcError> {
    id.parse()
        .map_err(|e| bc_api::BcError::Validation(format!("invalid commodity id '{id}': {e}")))
}

/// Deletes a commodity/currency, refusing if it is still referenced.
///
/// # Errors
///
/// Returns [`bc_api::BcError::Validation`] if the id is invalid or the
/// commodity is still referenced, or [`bc_api::BcError::Internal`] if the
/// database write fails.
impl Handle<bc_api::commands::DeleteCurrency> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::DeleteCurrencyArgs,
    ) -> Result<Reply<()>, bc_api::BcError> {
        let bc_api::commands::DeleteCurrencyArgs { id } = args;
        Ok(Reply::new(self.commodities.delete(&parse_id(&id)?).await?))
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_api::BcError;
    use bc_api::CommodityInfo;
    use bc_api::CommodityPatch;
    use bc_api::commands;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::merge_aliases;
    use crate::AppState;

    /// Opens a fresh state whose database and backups live in `dir`.
    async fn open_state(dir: &tempfile::TempDir) -> AppState {
        let mut settings = bc_config::Settings::default();
        settings.set_db_path(dir.path().join("ledger.db"));
        settings.set_backup_dir(dir.path().join("backups"));
        AppState::open(&settings).await.expect("open")
    }

    /// Creates a commodity with every field set and returns it as stored.
    async fn full_commodity(state: &AppState) -> CommodityInfo {
        let mut info = CommodityInfo::new(
            "",
            "ACME",
            Some("AC".to_owned()),
            vec!["acme-shares".to_owned()],
            4,
            false,
            true,
        );
        info.name = Some("Acme Ltd".to_owned());
        info.exchange = Some("ASX".to_owned());
        info.description = Some("Ordinary shares".to_owned());
        info.active_from = Some(date(2020, 1, 1));
        info.active_until = Some(date(2030, 12, 31));
        state
            .call::<commands::CreateCurrency>(commands::CreateCurrencyArgs { info })
            .await
            .expect("create")
            .value
    }

    /// Reads the commodity with `id` back from the registry.
    async fn stored(state: &AppState, id: &str) -> CommodityInfo {
        state
            .call::<commands::ListCurrencies>(commands::NoArgs {})
            .await
            .expect("list")
            .value
            .into_iter()
            .find(|c| c.id == id)
            .expect("stored")
    }

    #[tokio::test]
    async fn a_patch_and_a_form_save_keep_the_fields_they_do_not_name() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let created = full_commodity(&state).await;
        let mut expected = created.clone();

        let patched = state
            .call::<commands::PatchCommodity>(commands::PatchCommodityArgs {
                id: created.id.clone(),
                patch: CommodityPatch::builder()
                    .exchange(Some("NYSE".to_owned()))
                    .add_aliases(vec![" acme-au ".to_owned()])
                    .build(),
            })
            .await
            .expect("patch")
            .value;

        expected.exchange = Some("NYSE".to_owned());
        expected.aliases.push("acme-au".to_owned());
        assert_eq!(patched, expected);
        assert_eq!(stored(&state, &created.id).await, expected);

        let form = CommodityInfo::new(&created.id, "ACME", None, vec![], 2, true, false);
        state
            .call::<commands::UpdateCurrency>(commands::UpdateCurrencyArgs { info: form })
            .await
            .expect("form save");

        expected.symbol = None;
        expected.aliases = vec![];
        expected.decimals = 2;
        expected.is_iso = true;
        expected.symbol_after = false;
        assert_eq!(stored(&state, &created.id).await, expected);
    }

    #[tokio::test]
    async fn a_patch_clears_each_field_it_names_as_none() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let created = full_commodity(&state).await;

        state
            .call::<commands::PatchCommodity>(commands::PatchCommodityArgs {
                id: created.id.clone(),
                patch: CommodityPatch::builder()
                    .name(None)
                    .symbol(None)
                    .exchange(None)
                    .description(None)
                    .active_from(None)
                    .active_until(None)
                    .build(),
            })
            .await
            .expect("patch");

        assert_eq!(
            stored(&state, &created.id).await,
            CommodityInfo::new(
                &created.id,
                "ACME",
                None,
                created.aliases.clone(),
                4,
                false,
                true
            )
        );
    }

    #[rstest]
    #[case::code("ACME", true)]
    #[case::code_in_another_case("acme", true)]
    #[case::symbol("AC", true)]
    #[case::alias("acme-shares", true)]
    #[case::symbol_in_another_case("ac", false)]
    #[case::alias_in_another_case("Acme-Shares", false)]
    #[case::spaces_around(" ACME ", false)]
    #[case::unknown("NOPE", false)]
    #[case::empty("", false)]
    #[tokio::test]
    async fn a_marker_finds_the_commodity_it_names(#[case] marker: &str, #[case] found: bool) {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let created = full_commodity(&state).await;

        let outcome = state
            .call::<commands::FindCommodity>(commands::FindCommodityArgs {
                marker: marker.to_owned(),
            })
            .await
            .map(|reply| reply.value);

        let expected = found
            .then_some(created)
            .ok_or_else(|| BcError::NotFound(format!("commodity '{marker}'")));
        assert_eq!(outcome, expected);
    }

    #[rstest]
    #[case::spaces_around([" NZD ", " NZ$ ", " Kiwi "], Ok(["NZD", "NZ$", "Kiwi"]))]
    #[case::code_taken([" aud ", "a", "b"], Err("'aud'"))]
    #[case::symbol_taken(["NZD", " A$ ", "b"], Err("'A$'"))]
    #[case::alias_taken(["NZD", "a", " AU$ "], Err("'AU$'"))]
    #[case::blank_code([" ", "a", "b"], Err("code"))]
    #[case::blank_alias(["NZD", "a", " "], Err("an alias is blank"))]
    #[tokio::test]
    async fn a_currency_is_created_without_the_spaces_around_its_markers(
        #[case] typed: [&str; 3],
        #[case] expected: Result<[&str; 3], &str>,
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let [code, symbol, alias] = typed;
        let info = CommodityInfo::new(
            "",
            code,
            Some(symbol.to_owned()),
            vec![alias.to_owned()],
            2,
            true,
            false,
        );

        let outcome = state
            .call::<commands::CreateCurrency>(commands::CreateCurrencyArgs { info })
            .await;

        match expected {
            Ok(markers) => {
                let created = outcome.expect("create").value;
                let held = [
                    Some(created.code.as_str()),
                    created.symbol.as_deref(),
                    created.aliases.first().map(String::as_str),
                ];
                assert_eq!(held, markers.map(Some));
                assert_eq!(stored(&state, &created.id).await, created);
            }
            Err(problem) => {
                let refused = outcome.expect_err("refused");
                assert!(matches!(refused, BcError::Validation(_)), "{refused:?}");
                assert!(refused.to_string().contains(problem), "got: {refused}");
            }
        }
    }

    #[rstest]
    #[case::additions_follow_survivors(&["dollar"], &["usd"], Ok(&["US$", "dollar"][..]))]
    #[case::remove_absent(&[], &["nope"], Err("no alias 'nope' to remove"))]
    #[case::remove_is_case_sensitive(&[], &["us$"], Err("no alias 'us$' to remove"))]
    #[case::add_present(&["US$"], &[], Err("alias 'US$' already set"))]
    #[case::add_twice(&["buck", "buck"], &[], Err("alias 'buck' already set"))]
    fn aliases_merge_or_name_the_one_refused(
        #[case] add: &[&str],
        #[case] remove: &[&str],
        #[case] expected: Result<&[&str], &str>,
    ) {
        let owned = |items: &[&str]| items.iter().map(|&s| s.to_owned()).collect::<Vec<String>>();

        let merged = merge_aliases(&owned(&["US$", "usd"]), owned(add), &owned(remove));

        assert_eq!(
            merged,
            expected
                .map(owned)
                .map_err(|e| BcError::Validation(e.to_owned()))
        );
    }
}
