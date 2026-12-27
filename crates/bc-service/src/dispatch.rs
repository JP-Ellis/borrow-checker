//! Runs commands: by type in-process, or by name with JSON arguments.

use core::future::Future;

use bc_api::BcError;
use bc_api::Command;
use bc_api::Reply;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::AppState;

/// The body of command `C`.
///
/// [`AppState`] implements this once per registered command; [`dispatch`]
/// does not compile while one is missing.
pub trait Handle<C>
where
    C: Command,
{
    /// Runs the command.
    ///
    /// An implementation writes this as an `async fn`. The future is `Send`
    /// because `bc-server` runs it on a multi-threaded runtime.
    ///
    /// # Arguments
    ///
    /// * `args` - The command's typed arguments.
    ///
    /// # Returns
    ///
    /// The command's output, with any warnings the call raised.
    ///
    /// # Errors
    ///
    /// Returns the command's own [`BcError`].
    fn handle(
        &self,
        args: C::Args,
    ) -> impl Future<Output = Result<Reply<C::Output>, BcError>> + Send;
}

/// Defines [`dispatch`] with one match arm per command.
macro_rules! define_dispatch {
    ($($command:ty),+) => {
        /// Runs command `cmd` with JSON `args` and returns its [`Reply`] as JSON.
        ///
        /// `bc-server` calls this from `POST /rpc/{cmd}`. Commands without arguments
        /// ignore `args`.
        ///
        /// # Arguments
        ///
        /// * `state` - Shared services.
        /// * `cmd` - The [`Command::NAME`] of a command in [`bc_api::commands`].
        /// * `args` - The command's argument object.
        ///
        /// # Returns
        ///
        /// The command's [`Reply`], serialised.
        ///
        /// # Errors
        ///
        /// Returns [`BcError::NotFound`] for an unknown command,
        /// [`BcError::Validation`] for arguments that do not deserialise, or the
        /// command's own error.
        #[inline]
        pub async fn dispatch(state: &AppState, cmd: &str, args: Value) -> Result<Value, BcError> {
            match cmd {
                $(<$command as Command>::NAME => run::<$command>(state, args).await,)+
                other => Err(BcError::NotFound(format!("unknown command: {other}"))),
            }
        }
    };
}

bc_api::for_each_command!(define_dispatch);

/// Runs `C` with JSON arguments and serialises its reply.
async fn run<C>(state: &AppState, args: Value) -> Result<Value, BcError>
where
    C: Command,
    AppState: Handle<C>,
{
    let reply = state.call::<C>(parse_args(args)?).await?;
    serde_json::to_value(reply).map_err(|e| BcError::Internal(e.to_string()))
}

/// Deserialises a command's arguments, as [`dispatch`] does.
///
/// A host that inspects a command's arguments before dispatching uses this,
/// so its rejection matches the one `dispatch` would give.
///
/// # Arguments
///
/// * `args` - The command's argument object.
///
/// # Returns
///
/// The typed arguments.
///
/// # Errors
///
/// Returns [`BcError::Validation`] if `args` does not deserialise into `A`.
#[inline]
pub fn parse_args<A>(args: Value) -> Result<A, BcError>
where
    A: DeserializeOwned,
{
    serde_json::from_value(args).map_err(|e| BcError::Validation(format!("invalid arguments: {e}")))
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_api::TagInfo;
    use bc_api::Warning;
    use bc_api::WarningKind;
    use bc_api::commands;
    use bc_core::AccountPath;
    use bc_core::Cascade;
    use bc_core::PathSpec;
    use bc_models::AccountType;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal_macros::dec;
    use serde_json::json;
    use tempfile::TempDir;

    use super::*;

    /// Opens a fresh state whose database and backups live in `dir`.
    async fn open_state(dir: &TempDir) -> AppState {
        let mut settings = bc_config::Settings::default();
        settings.set_db_path(dir.path().join("ledger.db"));
        settings.set_backup_dir(dir.path().join("backups"));
        AppState::open(&settings).await.expect("open")
    }

    /// Creates an account and returns its id as a string.
    async fn account(state: &AppState, name: &str, account_type: AccountType) -> String {
        state
            .accounts
            .create()
            .name(name)
            .account_type(account_type)
            .call()
            .await
            .expect("create account")
            .to_string()
    }

    /// Dispatches `cmd` and decodes its reply, warnings included.
    async fn reply<T>(state: &AppState, cmd: &str, args: Value) -> Reply<T>
    where
        T: DeserializeOwned,
    {
        let out = dispatch(state, cmd, args).await.expect(cmd);
        serde_json::from_value(out).expect("decode")
    }

    /// Dispatches `cmd` and decodes the value of its reply as `T`.
    async fn call<T>(state: &AppState, cmd: &str, args: Value) -> T
    where
        T: DeserializeOwned,
    {
        reply(state, cmd, args).await.value
    }

    /// A seeded "Supermarket" transaction in Checking/Groceries.
    ///
    /// `shop` is a transaction tag and also the Groceries leg's own tag;
    /// `person:alice` is the Groceries leg's other own tag. `market` and
    /// `person` exist but are attached to nothing.
    struct Seeded {
        tx_id: String,
        shop: TagInfo,
        /// Exists and is attached to nothing.
        market: TagInfo,
        /// The parent of `person:alice`.
        person: TagInfo,
        alice: TagInfo,
    }

    /// Creates the tag at `path` (and any missing ancestors) and returns it.
    async fn tag(state: &AppState, path: &str) -> TagInfo {
        let id: String = call(state, commands::CreateTag::NAME, json!({ "path": path })).await;
        TagInfo::new(id, path)
    }

    /// Creates the accounts, tags and "Supermarket" transaction described on [`Seeded`].
    async fn seed(state: &AppState) -> Seeded {
        let checking = account(state, "Checking", AccountType::Asset).await;
        let groceries = account(state, "Groceries", AccountType::Expense).await;
        let shop = tag(state, "shop").await;
        let alice = tag(state, "person:alice").await;
        let market = tag(state, "market").await;
        let tags: Vec<TagInfo> = call(state, commands::ListTags::NAME, json!({})).await;
        let person = tags
            .into_iter()
            .find(|t| t.path == "person")
            .expect("create_tag made the parent");
        let new_tx = bc_api::NewTransaction::new(
            jiff::civil::date(2026, 1, 3),
            "Supermarket",
            Vec::new(),
            bc_api::Reconciliation::Unreconciled,
            vec![shop.clone()],
            vec![
                bc_api::NewPosting::new(
                    checking,
                    Some(bc_api::Amount::new(dec!(-42.00), "AUD")),
                    Vec::new(),
                    Vec::new(),
                    None,
                    None,
                ),
                bc_api::NewPosting::new(
                    groceries,
                    Some(bc_api::Amount::new(dec!(42.00), "AUD")),
                    Vec::new(),
                    vec![shop.clone(), alice.clone()],
                    None,
                    None,
                ),
            ],
        );
        let created: bc_api::CreatedTransaction = call(
            state,
            commands::CreateTransaction::NAME,
            json!({ "tx": new_tx }),
        )
        .await;
        Seeded {
            tx_id: created.id,
            shop,
            market,
            person,
            alice,
        }
    }

    /// Loads a transaction through [`commands::GetTransaction`].
    async fn load(state: &AppState, tx_id: &str) -> bc_api::Transaction {
        call(
            state,
            commands::GetTransaction::NAME,
            json!({ "id": tx_id }),
        )
        .await
    }

    /// Builds an edit from a loaded transaction the way the editor does: every
    /// field, posting tags included, copied from the read DTO.
    fn edit_from(loaded: &bc_api::Transaction) -> bc_api::EditTransaction {
        bc_api::EditTransaction::new(
            loaded.id.clone(),
            loaded.date,
            loaded.description.clone(),
            Vec::new(),
            loaded.reconciliation,
            loaded.tags.clone(),
            loaded
                .postings
                .iter()
                .map(|p| {
                    let amount = p.amount.stored().cloned();
                    bc_api::EditPosting::new(
                        Some(p.id.clone()),
                        p.account.id.clone(),
                        amount,
                        Vec::new(),
                        p.tags.clone(),
                        p.spread_from,
                        p.spread_until,
                    )
                })
                .collect(),
        )
    }

    /// The transaction's tags, then each posting's own tags in display order.
    async fn stored_tags(
        state: &AppState,
        tx_id: &str,
    ) -> (Vec<bc_models::TagId>, Vec<Vec<bc_models::TagId>>) {
        let tx = state
            .transactions
            .find_by_id(&tx_id.parse().expect("transaction id"))
            .await
            .expect("stored transaction");
        let postings = tx.postings().iter().map(|p| p.tag_ids().to_vec()).collect();
        (tx.tag_ids().to_vec(), postings)
    }

    fn ids(tags: &[&TagInfo]) -> Vec<bc_models::TagId> {
        tags.iter().map(|t| t.id.parse().expect("tag id")).collect()
    }

    /// Creates the account at `path`, optionally opened on a date, and returns its id.
    async fn account_at(
        state: &AppState,
        path: &str,
        opened_on: Option<jiff::civil::Date>,
        commodity_ids: Vec<bc_models::CommodityId>,
    ) -> bc_models::AccountId {
        let spec = PathSpec::builder()
            .path(AccountPath::parse(path).expect("path"))
            .commodity_ids(commodity_ids)
            .maybe_opened_on(opened_on)
            .build();
        state.accounts.create_path(&spec).await.expect("account")
    }

    /// A two-leg `12.50 AUD` expense paid from `cash`, dated `date`.
    fn food_purchase(
        date: jiff::civil::Date,
        cash: &bc_models::AccountId,
        food: &bc_models::AccountId,
    ) -> bc_api::NewTransaction {
        bc_api::NewTransaction::new(
            date,
            "Lunch",
            Vec::new(),
            bc_api::Reconciliation::Unreconciled,
            Vec::new(),
            vec![
                bc_api::NewPosting::new(
                    cash.to_string(),
                    Some(bc_api::Amount::new(dec!(-12.50), "AUD")),
                    Vec::new(),
                    Vec::new(),
                    None,
                    None,
                ),
                bc_api::NewPosting::new(
                    food.to_string(),
                    Some(bc_api::Amount::new(dec!(12.50), "AUD")),
                    Vec::new(),
                    Vec::new(),
                    None,
                    None,
                ),
            ],
        )
    }

    /// Creates `tx` through [`commands::CreateTransaction`].
    async fn create(
        state: &AppState,
        tx: &bc_api::NewTransaction,
    ) -> Reply<bc_api::CreatedTransaction> {
        reply(
            state,
            commands::CreateTransaction::NAME,
            json!({ "tx": tx }),
        )
        .await
    }

    #[tokio::test]
    async fn create_into_a_closed_account_warns() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let cash = account_at(&state, "Assets:Cash", None, Vec::new()).await;
        let food = account_at(&state, "Expenses:Food", None, Vec::new()).await;
        state
            .accounts
            .close(&cash, jiff::civil::date(2026, 1, 31), Cascade::Reject)
            .await
            .expect("close");

        let created = create(
            &state,
            &food_purchase(jiff::civil::date(2026, 2, 1), &cash, &food),
        )
        .await;

        assert_one_warning_on(
            &created.warnings,
            WarningKind::PostingAfterAccountClosed,
            &cash,
            "Assets:Cash",
        );
    }

    #[tokio::test]
    async fn create_before_an_account_opened_warns() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let cash = account_at(
            &state,
            "Assets:Cash",
            Some(jiff::civil::date(2026, 3, 1)),
            Vec::new(),
        )
        .await;
        let food = account_at(&state, "Expenses:Food", None, Vec::new()).await;

        let created = create(
            &state,
            &food_purchase(jiff::civil::date(2026, 2, 1), &cash, &food),
        )
        .await;

        assert_one_warning_on(
            &created.warnings,
            WarningKind::PostingBeforeAccountOpened,
            &cash,
            "Assets:Cash",
        );
    }

    #[tokio::test]
    async fn edit_into_an_undeclared_commodity_warns() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let aud_id = state
            .commodities
            .list_all()
            .await
            .expect("commodities")
            .into_iter()
            .find(|c| c.code() == "AUD")
            .expect("AUD is seeded")
            .id()
            .clone();
        let cash = account_at(&state, "Assets:Cash", None, vec![aud_id]).await;
        let food = account_at(&state, "Expenses:Food", None, Vec::new()).await;
        let created = create(
            &state,
            &food_purchase(jiff::civil::date(2026, 2, 1), &cash, &food),
        )
        .await;
        assert_eq!(
            created.warnings,
            Vec::new(),
            "AUD is declared on Assets:Cash"
        );
        let base = edit_from(&load(&state, &created.value.id).await);
        let mut tx = base.clone();
        for p in &mut tx.postings {
            if p.account_id == cash.to_string() {
                p.amount = Some(bc_api::Amount::new(dec!(5), "USD"));
            }
        }

        let edited: Reply<()> = reply(
            &state,
            commands::EditTransaction::NAME,
            json!({ "tx": tx, "base": base }),
        )
        .await;

        let anchored: Vec<WarningKind> = edited
            .warnings
            .iter()
            .filter(|w| w.account_id.as_deref() == Some(cash.to_string().as_str()))
            .map(|w| w.kind)
            .collect();
        assert_eq!(anchored, vec![WarningKind::CommodityOutsideAccountList]);
    }

    #[tokio::test]
    async fn an_unbalanced_create_and_edit_each_warn_once() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let cash = account_at(&state, "Assets:Cash", None, Vec::new()).await;
        let food = account_at(&state, "Expenses:Food", None, Vec::new()).await;
        let mut tx = food_purchase(jiff::civil::date(2026, 1, 15), &cash, &food);
        tx.postings.pop();
        let expected = vec![
            Warning::new(WarningKind::Unbalanced, None, "unbalanced by -12.50 AUD")
                .with_amounts(vec![bc_api::Amount::new(dec!(-12.50), "AUD")]),
        ];

        let created = create(&state, &tx).await;
        assert_eq!(created.warnings, expected);

        let edited = redate(&state, &created.value.id, jiff::civil::date(2026, 2, 1)).await;
        assert_eq!(edited, expected);
    }

    #[tokio::test]
    async fn an_unequal_merge_warns() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let mut ids = Vec::new();
        for (path, amount) in [("Assets:Savings", dec!(-100)), ("Assets:Cash", dec!(90))] {
            let account = account_at(&state, path, None, Vec::new()).await;
            let one_sided = bc_api::NewTransaction::new(
                jiff::civil::date(2026, 2, 1),
                "Transfer",
                Vec::new(),
                bc_api::Reconciliation::Unreconciled,
                Vec::new(),
                vec![bc_api::NewPosting::new(
                    account.to_string(),
                    Some(bc_api::Amount::new(amount, "AUD")),
                    Vec::new(),
                    Vec::new(),
                    None,
                    None,
                )],
            );
            ids.push(create(&state, &one_sided).await.value.id);
        }

        let merged: Reply<()> = reply(
            &state,
            commands::MergeTransactions::NAME,
            json!({ "survivor": ids.first(), "absorbed": ids.last() }),
        )
        .await;

        let kinds: Vec<WarningKind> = merged.warnings.iter().map(|w| w.kind).collect();
        assert_eq!(kinds, vec![WarningKind::UnbalancedMerge]);
    }

    /// Moves the stored transaction `tx_id` to `date` and returns the edit's warnings.
    async fn redate(state: &AppState, tx_id: &str, date: jiff::civil::Date) -> Vec<Warning> {
        let base = edit_from(&load(state, tx_id).await);
        let mut tx = base.clone();
        tx.date = date;
        let edited: Reply<()> = reply(
            state,
            commands::EditTransaction::NAME,
            json!({ "tx": tx, "base": base }),
        )
        .await;
        edited.warnings
    }

    /// Asserts exactly one warning of `kind`, anchored to `account` and naming `path`.
    fn assert_one_warning_on(
        warnings: &[Warning],
        kind: WarningKind,
        account: &bc_models::AccountId,
        path: &str,
    ) {
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        let warning = warnings.first().expect("one warning");
        assert_eq!(warning.kind, kind);
        assert_eq!(warning.account_id, Some(account.to_string()));
        assert!(warning.message.contains(path), "{}", warning.message);
    }

    #[tokio::test]
    async fn create_into_an_undeclared_commodity_warns() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let usd_id = state
            .commodities
            .list_all()
            .await
            .expect("commodities")
            .into_iter()
            .find(|c| c.code() == "USD")
            .expect("USD is seeded")
            .id()
            .clone();
        let cash = account_at(&state, "Assets:Cash", None, vec![usd_id]).await;
        let food = account_at(&state, "Expenses:Food", None, Vec::new()).await;

        let created = create(
            &state,
            &food_purchase(jiff::civil::date(2026, 2, 1), &cash, &food),
        )
        .await;

        assert_one_warning_on(
            &created.warnings,
            WarningKind::CommodityOutsideAccountList,
            &cash,
            "Assets:Cash",
        );
    }

    #[tokio::test]
    async fn edit_into_a_closed_account_warns() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let cash = account_at(&state, "Assets:Cash", None, Vec::new()).await;
        let food = account_at(&state, "Expenses:Food", None, Vec::new()).await;
        let created = create(
            &state,
            &food_purchase(jiff::civil::date(2026, 1, 15), &cash, &food),
        )
        .await;
        assert_eq!(created.warnings, Vec::new(), "Assets:Cash is still open");
        state
            .accounts
            .close(&cash, jiff::civil::date(2026, 1, 31), Cascade::Reject)
            .await
            .expect("close");

        let warnings = redate(&state, &created.value.id, jiff::civil::date(2026, 2, 1)).await;

        assert_one_warning_on(
            &warnings,
            WarningKind::PostingAfterAccountClosed,
            &cash,
            "Assets:Cash",
        );
    }

    #[tokio::test]
    async fn edit_before_an_account_opened_warns() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let cash = account_at(
            &state,
            "Assets:Cash",
            Some(jiff::civil::date(2026, 3, 1)),
            Vec::new(),
        )
        .await;
        let food = account_at(&state, "Expenses:Food", None, Vec::new()).await;
        let created = create(
            &state,
            &food_purchase(jiff::civil::date(2026, 3, 15), &cash, &food),
        )
        .await;
        assert_eq!(
            created.warnings,
            Vec::new(),
            "dated after Assets:Cash opened"
        );

        let warnings = redate(&state, &created.value.id, jiff::civil::date(2026, 2, 1)).await;

        assert_one_warning_on(
            &warnings,
            WarningKind::PostingBeforeAccountOpened,
            &cash,
            "Assets:Cash",
        );
    }

    #[tokio::test]
    async fn an_edit_keeps_posting_tags_own() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let seeded = seed(&state).await;
        let base = edit_from(&load(&state, &seeded.tx_id).await);
        let mut tx = base.clone();
        tx.description = "Weekly shop".to_owned();

        let result = dispatch(
            &state,
            commands::EditTransaction::NAME,
            json!({ "tx": tx, "base": base }),
        )
        .await;

        assert!(result.is_ok(), "{result:?}");
        let (tx_tags, posting_tags) = stored_tags(&state, &seeded.tx_id).await;
        assert_eq!(tx_tags, ids(&[&seeded.shop]));
        assert_eq!(
            posting_tags,
            vec![Vec::new(), ids(&[&seeded.shop, &seeded.alice])],
            "Checking has no own tags; Groceries keeps exactly its own two"
        );
    }

    /// Saves `tx` against `base` and returns the dispatch result.
    async fn save(
        state: &AppState,
        tx: &bc_api::EditTransaction,
        base: &bc_api::EditTransaction,
    ) -> Result<Value, BcError> {
        dispatch(
            state,
            commands::EditTransaction::NAME,
            json!({ "tx": tx, "base": base }),
        )
        .await
    }

    /// Renames `tag` to `new_name` through [`commands::RenameTag`].
    async fn rename(state: &AppState, tag: &TagInfo, new_name: &str) {
        let _: () = call(
            state,
            commands::RenameTag::NAME,
            json!({ "id": tag.id, "new_name": new_name }),
        )
        .await;
    }

    #[rstest]
    #[case::the_tag("shop")]
    #[case::a_parent("person")]
    #[tokio::test]
    async fn a_rename_during_an_open_edit_saves(#[case] renamed: &str) {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let seeded = seed(&state).await;
        let base = edit_from(&load(&state, &seeded.tx_id).await);
        let mut tx = base.clone();
        tx.description = "Weekly shop".to_owned();
        let target = if renamed == "shop" {
            &seeded.shop
        } else {
            &seeded.person
        };

        rename(&state, target, "renamed").await;
        let result = save(&state, &tx, &base).await;

        assert!(result.is_ok(), "{result:?}");
        let (tx_tags, posting_tags) = stored_tags(&state, &seeded.tx_id).await;
        assert_eq!(tx_tags, ids(&[&seeded.shop]));
        assert_eq!(
            posting_tags,
            vec![Vec::new(), ids(&[&seeded.shop, &seeded.alice])]
        );
    }

    #[tokio::test]
    async fn a_path_swap_during_an_open_edit_keeps_the_ids() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let seeded = seed(&state).await;
        let base = edit_from(&load(&state, &seeded.tx_id).await);

        rename(&state, &seeded.shop, "swap-tmp").await;
        rename(&state, &seeded.market, "shop").await;
        rename(&state, &seeded.shop, "market").await;
        let result = save(&state, &base, &base).await;

        assert!(result.is_ok(), "{result:?}");
        let (tx_tags, _) = stored_tags(&state, &seeded.tx_id).await;
        assert_eq!(
            tx_tags,
            ids(&[&seeded.shop]),
            "the draft's path now names market; the ID wins"
        );
    }

    #[tokio::test]
    async fn a_write_ignores_the_path() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let seeded = seed(&state).await;
        let base = edit_from(&load(&state, &seeded.tx_id).await);
        let mut tx = base.clone();
        tx.tags = vec![TagInfo::new(seeded.market.id.clone(), "shop")];

        let result = save(&state, &tx, &base).await;

        assert!(result.is_ok(), "{result:?}");
        let (tx_tags, _) = stored_tags(&state, &seeded.tx_id).await;
        assert_eq!(tx_tags, ids(&[&seeded.market]));
    }

    #[rstest]
    #[case::on_the_transaction("transaction")]
    #[case::on_a_posting("posting")]
    #[tokio::test]
    async fn an_unknown_draft_tag_is_a_validation_error(#[case] holder: &str) {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let seeded = seed(&state).await;
        let base = edit_from(&load(&state, &seeded.tx_id).await);
        let mut tx = base.clone();
        let ghost = bc_models::TagId::new().to_string();
        let tags = if holder == "transaction" {
            &mut tx.tags
        } else {
            &mut tx.postings.get_mut(1).expect("Groceries posting").tags
        };
        tags.push(TagInfo::new(ghost.clone(), "ghost"));

        let result = save(&state, &tx, &base).await;

        assert!(
            matches!(result, Err(BcError::Validation(ref m)) if m.contains(&ghost)),
            "{result:?}"
        );
    }

    #[tokio::test]
    async fn a_base_naming_a_deleted_tag_is_a_conflict() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let seeded = seed(&state).await;
        // The base claims `market` was on the transaction when it was loaded;
        // the stored transaction lacks it, and the tag no longer exists.
        let mut base = edit_from(&load(&state, &seeded.tx_id).await);
        base.tags.push(seeded.market.clone());
        let _: () = call(
            &state,
            commands::DeleteTag::NAME,
            json!({ "id": seeded.market.id }),
        )
        .await;

        let result = save(&state, &base, &base).await;

        assert!(matches!(result, Err(BcError::Conflict(_))), "{result:?}");
    }

    #[rstest]
    #[case::stale_path(true)]
    #[case::cleared(false)]
    #[tokio::test]
    async fn budget_tag_filter_reads_the_id(#[case] filtered: bool) {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let groceries = account(&state, "Groceries", AccountType::Expense).await;
        let shop = tag(&state, "shop").await;
        let filter = filtered.then(|| TagInfo::new(shop.id.clone(), "not-the-path"));

        let budget: bc_api::BudgetInfo = call(
            &state,
            commands::CreateBudget::NAME,
            json!({
                "account_id": groceries,
                "effective_from": "2026-01-01",
                "name": null,
                "target": "100",
                "target_currency": "AUD",
                "intent": null,
                "period": { "type": "monthly" },
                "rollover": "reset_to_zero",
                "tag_filter": filter,
            }),
        )
        .await;

        let revisions = state
            .budgets
            .revisions(&budget.id.parse().expect("budget id"))
            .await
            .expect("revisions");
        let stored = revisions
            .first()
            .expect("one revision")
            .tag_filter()
            .map(ToString::to_string);
        assert_eq!(stored, filtered.then(|| shop.id.clone()));
    }

    #[tokio::test]
    async fn budget_revisions_read_the_current_path_and_write_the_id() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let groceries = account(&state, "Groceries", AccountType::Expense).await;
        let shop = tag(&state, "shop").await;
        let period = json!({ "type": "monthly" });
        let budget: bc_api::BudgetInfo = call(
            &state,
            commands::CreateBudget::NAME,
            json!({
                "account_id": groceries,
                "effective_from": "2026-01-01",
                "name": null,
                "target": "100",
                "target_currency": "AUD",
                "intent": null,
                "period": period,
                "rollover": "reset_to_zero",
                "tag_filter": shop,
            }),
        )
        .await;
        let budget_id = budget.id;
        rename(&state, &shop, "market").await;

        let list_args = json!({
            "budget_id": budget_id,
            "display_start": "2026-01-01",
            "display_end": "2026-12-31",
        });
        let views: Vec<bc_api::BudgetRevisionView> = call(
            &state,
            commands::ListBudgetRevisions::NAME,
            list_args.clone(),
        )
        .await;
        let view = views.first().expect("one revision");
        assert_eq!(
            view.tag_filter,
            Some(TagInfo::new(shop.id.clone(), "market"))
        );

        let () = call(
            &state,
            commands::ReviseBudget::NAME,
            json!({
                "budget_id": budget_id,
                "revision_id": view.id,
                "effective_from": "2026-01-01",
                "name": null,
                "target": "120",
                "target_currency": "AUD",
                "intent": null,
                "rollover": "reset_to_zero",
                "period": period,
                "tag_filter": TagInfo::new(shop.id.clone(), "not-the-path"),
            }),
        )
        .await;

        let after: Vec<bc_api::BudgetRevisionView> =
            call(&state, commands::ListBudgetRevisions::NAME, list_args).await;
        assert_eq!(after.len(), 1);
        assert_eq!(
            after.first().and_then(|v| v.tag_filter.clone()),
            Some(TagInfo::new(shop.id.clone(), "market"))
        );
    }

    #[tokio::test]
    async fn the_query_catalog_lists_paths() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let _seeded = seed(&state).await;

        let catalog: bc_api::QueryCatalog =
            call(&state, commands::QueryCatalog::NAME, json!({})).await;

        let mut accounts: Vec<String> = catalog.accounts.iter().map(|a| a.path.join(":")).collect();
        accounts.sort();
        assert_eq!(
            accounts,
            vec!["Checking".to_owned(), "Groceries".to_owned()]
        );
        let mut tags: Vec<String> = catalog.tags.iter().map(|t| t.path.join(":")).collect();
        tags.sort();
        assert_eq!(tags, vec!["market", "person", "person:alice", "shop"]);
    }

    #[tokio::test]
    async fn metadata_values_count_a_text_key() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let checking = account(&state, "Checking", AccountType::Asset).await;
        let groceries = account(&state, "Groceries", AccountType::Expense).await;
        for payee in ["Example Cafe", "Example Cafe", "Corner Cafe"] {
            let new_tx = bc_api::NewTransaction::new(
                jiff::civil::date(2026, 1, 3),
                "Coffee",
                vec![bc_api::MetaEntryDto::new(
                    "payee",
                    bc_api::MetaValueDto::Text(payee.to_owned()),
                )],
                bc_api::Reconciliation::Unreconciled,
                Vec::new(),
                vec![
                    bc_api::NewPosting::new(
                        checking.clone(),
                        Some(bc_api::Amount::new(dec!(-4.00), "AUD")),
                        Vec::new(),
                        Vec::new(),
                        None,
                        None,
                    ),
                    bc_api::NewPosting::new(
                        groceries.clone(),
                        Some(bc_api::Amount::new(dec!(4.00), "AUD")),
                        Vec::new(),
                        Vec::new(),
                        None,
                        None,
                    ),
                ],
            );
            let _id: bc_api::CreatedTransaction = call(
                &state,
                commands::CreateTransaction::NAME,
                json!({ "tx": new_tx }),
            )
            .await;
        }

        let values: Vec<bc_api::MetaValueCount> = call(
            &state,
            commands::MetadataValues::NAME,
            json!({ "key": "payee", "needle": "CAFE", "limit": 10_u32 }),
        )
        .await;

        assert_eq!(
            values,
            vec![
                bc_api::MetaValueCount::new("Example Cafe", 2),
                bc_api::MetaValueCount::new("Corner Cafe", 1),
            ]
        );
    }

    #[rstest]
    #[case::all_time(None, None, 2, dec!(0), dec!(-25.00))]
    #[case::from_a_date(Some("2026-02-01"), None, 1, dec!(-12.50), dec!(-25.00))]
    #[case::until_a_date(None, Some("2026-02-01"), 1, dec!(0), dec!(-12.50))]
    #[tokio::test]
    async fn a_missing_window_bound_leaves_the_stats_open(
        #[case] date_from: Option<&str>,
        #[case] date_until: Option<&str>,
        #[case] tx_count: u32,
        #[case] opening: rust_decimal::Decimal,
        #[case] closing: rust_decimal::Decimal,
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let cash = account_at(&state, "Assets:Cash", None, Vec::new()).await;
        let food = account_at(&state, "Expenses:Food", None, Vec::new()).await;
        for date in [
            jiff::civil::date(2026, 1, 15),
            jiff::civil::date(2026, 2, 15),
        ] {
            create(&state, &food_purchase(date, &cash, &food)).await;
        }

        let stats: bc_api::AccountStats = call(
            &state,
            commands::GetAccountStats::NAME,
            json!({
                "account_id": cash.to_string(),
                "commodity": "AUD",
                "include_descendants": false,
                "date_from": date_from,
                "date_until": date_until,
                "filter": null,
            }),
        )
        .await;

        assert_eq!(
            (
                stats.tx_count,
                stats.opening_balance.value,
                stats.closing_balance.value
            ),
            (tx_count, opening, closing)
        );
    }

    #[rstest]
    #[case::stats(commands::GetAccountStats::NAME)]
    #[case::sparkline(commands::GetAccountSparkline::NAME)]
    #[tokio::test]
    async fn a_bad_filter_query_fails_with_its_span(#[case] cmd: &str) {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = open_state(&dir).await;
        let checking = account(&state, "Checking", AccountType::Asset).await;
        let filter = json!({ "query": "@pyee:x", "date_from": null, "date_until": null });
        let args = if cmd == commands::GetAccountStats::NAME {
            json!({
                "account_id": checking,
                "commodity": "AUD",
                "include_descendants": false,
                "date_from": "2026-01-01",
                "date_until": "2026-02-01",
                "filter": filter,
            })
        } else {
            json!({
                "account_id": checking,
                "commodity": "AUD",
                "include_descendants": false,
                "count": 3_u32,
                "period": null,
                "as_of": "2026-01-31",
                "filter": filter,
            })
        };

        let result = dispatch(&state, cmd, args).await;

        let Err(BcError::Query(problems)) = result else {
            panic!("{cmd}: expected a query error, got {result:?}");
        };
        assert_eq!(
            problems.first().map(|p| (p.start, p.end)),
            Some((0, 5)),
            "{cmd}"
        );
    }

    #[tokio::test]
    async fn delete_then_get_is_not_found() {
        let dir = tempfile::tempdir().expect("dir");
        let state = open_state(&dir).await;
        let tx_id = seed(&state).await.tx_id;
        let outcome: bc_api::DeleteOutcome = call(
            &state,
            commands::DeleteTransaction::NAME,
            json!({ "id": tx_id, "forget_provenance": false }),
        )
        .await;
        assert_eq!(
            (outcome.references_kept, outcome.references_forgotten),
            (0, 0)
        );
        let err = dispatch(
            &state,
            commands::GetTransaction::NAME,
            json!({ "id": tx_id }),
        )
        .await
        .expect_err("gone");
        assert!(matches!(err, BcError::NotFound(_)), "{err:?}");
    }

    #[tokio::test]
    async fn provenance_of_a_hand_entry_is_empty() {
        let dir = tempfile::tempdir().expect("dir");
        let state = open_state(&dir).await;
        let tx_id = seed(&state).await.tx_id;
        let p: bc_api::TransactionProvenance = call(
            &state,
            commands::TransactionProvenance::NAME,
            json!({ "id": tx_id }),
        )
        .await;
        assert_eq!((p.rows, p.accounts), (0, Vec::<String>::new()));
    }

    #[tokio::test]
    async fn no_rejected_sources_lists_empty() {
        let dir = tempfile::tempdir().expect("dir");
        let state = open_state(&dir).await;
        let rows: Vec<bc_api::RejectedRow> =
            call(&state, commands::ListRejectedSources::NAME, json!({})).await;
        assert_eq!(rows, Vec::<bc_api::RejectedRow>::new());
    }

    #[tokio::test]
    async fn releasing_an_unknown_target_is_not_found_and_a_bad_prefix_is_validation() {
        let dir = tempfile::tempdir().expect("dir");
        let state = open_state(&dir).await;
        let missing = bc_models::TransactionId::new().to_string();
        let not_found = dispatch(
            &state,
            commands::ReleaseRejectedSources::NAME,
            json!({ "targets": [missing] }),
        )
        .await
        .expect_err("missing");
        assert!(matches!(not_found, BcError::NotFound(_)), "{not_found:?}");
        let invalid = dispatch(
            &state,
            commands::ReleaseRejectedSources::NAME,
            json!({ "targets": ["nope"] }),
        )
        .await
        .expect_err("prefix");
        assert!(matches!(invalid, BcError::Validation(_)), "{invalid:?}");
    }

    #[rstest]
    #[case::create_without_postings(
        commands::CreateTransaction::NAME,
        json!({ "tx": bc_api::NewTransaction::new(
            jiff::civil::date(2026, 1, 3),
            "Supermarket",
            Vec::new(),
            bc_api::Reconciliation::Unreconciled,
            Vec::new(),
            Vec::new(),
        ) }),
        "validation"
    )]
    #[case::reverse(commands::ReverseTransaction::NAME, json!({ "id": unknown("transaction") }), "not_found")]
    #[case::rename_tag(
        commands::RenameTag::NAME,
        json!({ "id": unknown("tag"), "new_name": "food" }),
        "not_found"
    )]
    #[case::delete_tag(commands::DeleteTag::NAME, json!({ "id": unknown("tag") }), "not_found")]
    #[case::native_periods(
        commands::GetNativePeriods::NAME,
        json!({
            "budget_id": unknown("budget"),
            "display_start": "2026-01-01",
            "display_end": "2026-02-01",
        }),
        "not_found"
    )]
    #[case::archive_budget(commands::ArchiveBudget::NAME, json!({ "budget_id": unknown("budget") }), "not_found")]
    #[case::remove_revision(
        commands::RemoveBudgetRevision::NAME,
        json!({ "budget_id": unknown("budget"), "revision_id": unknown("budget_rev") }),
        "not_found"
    )]
    #[case::set_spread(
        commands::SetPostingSpread::NAME,
        json!({
            "posting_id": unknown("posting"),
            "spread_from": "2026-01-01",
            "spread_until": "2026-01-31",
        }),
        "not_found"
    )]
    #[case::clear_spread(
        commands::ClearPostingSpread::NAME,
        json!({ "posting_id": unknown("posting") }),
        "not_found"
    )]
    #[case::patch_commodity(
        commands::PatchCommodity::NAME,
        json!({ "id": unknown("commodity"), "patch": {} }),
        "not_found"
    )]
    #[case::delete_metadata_key(
        commands::DeleteMetadataKey::NAME,
        json!({ "key": "invoice", "force": false }),
        "not_found"
    )]
    #[case::delete_backup(
        commands::DeleteBackup::NAME,
        json!({ "file_name": "20000101-000000000.manual.sqlite" }),
        "not_found"
    )]
    #[tokio::test]
    async fn a_refused_command_answers_with_its_own_kind(
        #[case] cmd: &str,
        #[case] args: Value,
        #[case] kind: &str,
    ) {
        let dir = tempfile::tempdir().expect("dir");
        let state = open_state(&dir).await;

        let error = dispatch(&state, cmd, args).await.expect_err("refused");

        let wire = serde_json::to_value(&error).expect("serialises");
        assert_eq!(wire.get("kind"), Some(&json!(kind)), "{error:?}");
    }

    /// A well-formed ID with `prefix` that nothing carries.
    fn unknown(prefix: &str) -> String {
        format!("{prefix}_01h2xcejqtf2nbrexx3vqjhp41")
    }
}
