//! Command handler for partial changes to a transaction, named as typed.

use core::str::FromStr as _;
use std::collections::HashSet;

use bc_api::BcError;
use bc_api::PostingChanges;
use bc_api::PostingSelector;
use bc_api::PostingStep;
use bc_api::Reply;
use bc_api::TransactionChanges;
use bc_api::TransactionTarget;
use bc_api::TypedMeta;
use bc_api::Warning;
use bc_api::WarningKind;
use bc_api::commands;
use bc_core::AccountResolver;
use bc_models::MetaKey;
use bc_models::PostingId;
use edit::Edit;
use edit::Labels;
use edit::PostingEdit;

use super::record::NewLeg;
use super::record::check_spread;
use super::record::map_detail;
use super::record::naming_created;
use super::record::read_back;
use super::record::settle_figures;
use super::record::tag_warnings;
use super::record::typed_entries;
use super::record::writable;
use crate::AppState;
use crate::Handle;
use crate::currencies::Currencies;

mod edit;

/// Changes the parts of a transaction the arguments name, and keeps the rest.
///
/// The write is conditional on the transaction still being as this command
/// loaded it. Missing tags are created last, once every other check has
/// passed.
///
/// # Errors
///
/// Returns [`BcError::NotFound`] for an unknown transaction, account or tag ID.
///
/// Returns [`BcError::Validation`] when the search finds no transaction or
/// several, a selector matches no posting or several, two steps name one
/// posting, a lot date or label has no cost, a figure or spread is refused, the
/// edit leaves postings the ledger refuses, or it changes more than the
/// description of a reversal.
///
/// Returns [`BcError::Conflict`] if another writer changed the transaction
/// since it was loaded, and [`BcError::Internal`] if a lookup or the write
/// fails. Either names any tag already created. Returns [`BcError::Internal`]
/// naming the transaction if it was written and cannot be read back.
impl Handle<commands::AmendTransaction> for AppState {
    async fn handle(
        &self,
        args: commands::AmendTransactionArgs,
    ) -> Result<Reply<bc_api::AmendedTransaction>, BcError> {
        let commands::AmendTransactionArgs {
            target,
            changes,
            postings,
        } = args;
        let resolver = AccountResolver::load(&self.accounts).await?;
        let current = find_target(self, &target, &resolver).await?;
        let mut flagged = Vec::new();
        let edit = check(self, &current, changes, postings, &resolver, &mut flagged).await?;

        let (added, removed) = edit.tag_texts();
        let planned = edit.apply(&current, &self.preview_tags(&added, &removed).await?);
        writable(planned.postings())?;
        bc_core::refuse_reversal_edit(&current, &planned)?;
        let imported = self.sources.provenance_by_posting(current.id()).await?;
        let orphaned: Vec<Warning> = current
            .postings()
            .iter()
            .filter(|p| edit.remove.contains(p.id()) && imported.contains_key(&p.id().to_string()))
            .map(|p| {
                Warning::new(
                    WarningKind::ImportedPostingRemoved,
                    Some(p.account_id().to_string()),
                    format!(
                        "removed posting {} came from an import and no longer matches its \
                         statement row",
                        describe(p, &resolver)
                    ),
                )
            })
            .collect();

        let tags = self.resolve_tags(&added, &removed).await?;
        let warned = self
            .transactions
            .edit_if_unchanged(&current, edit.apply(&current, &tags))
            .await
            .map_err(|e| naming_created(e.into(), &tags))?;

        let stored = read_back(self, current.id(), "changed").await?;
        let warnings: Vec<Warning> = tag_warnings(&tags)
            .chain(flagged)
            .chain(orphaned)
            .chain(warned.warnings.iter().map(Warning::from))
            .collect();
        Ok(Reply::with_warnings(
            bc_api::AmendedTransaction::new(stored, tags.created().to_vec()),
            warnings,
        ))
    }
}

/// Loads the transaction `target` names.
///
/// # Arguments
///
/// * `state` - Shared application state.
/// * `target` - The transaction, by ID or by what it holds.
/// * `resolver` - Names accounts in messages.
///
/// # Errors
///
/// Returns [`BcError::NotFound`] for an unknown ID or account, or
/// [`BcError::Validation`] when the search matches no transaction or several,
/// listing the candidates with their IDs in the second case.
async fn find_target(
    state: &AppState,
    target: &TransactionTarget,
    resolver: &AccountResolver,
) -> Result<bc_models::Transaction, BcError> {
    let (account, date, amount) = match target {
        TransactionTarget::Id { id } => {
            let tx_id = bc_models::TransactionId::from_str(id)
                .map_err(|e| BcError::Validation(format!("invalid transaction ID '{id}': {e}")))?;
            return Ok(state.transactions.find_by_id(&tx_id).await?);
        }
        TransactionTarget::Find {
            account,
            date,
            amount,
        } => (account, *date, *amount),
    };
    let account_id = state.resolve_account(account).await?;
    let next = date
        .tomorrow()
        .map_err(|e| BcError::Validation(format!("cannot search on {date}: {e}")))?;
    let mut found: Vec<bc_models::Transaction> = state
        .transactions
        .list_for_account_in_range(&account_id, date, next)
        .await?
        .filter(|tx| touches(tx, &account_id, amount))
        .collect();
    let wanted = amount.map_or_default(|a| format!(" for {a}"));
    if found.len() > 1 {
        let candidates: Vec<String> = found
            .iter()
            .map(|tx| {
                let legs: Vec<String> = tx
                    .postings()
                    .iter()
                    .map(|p| describe(p, resolver))
                    .collect();
                format!(
                    "  {}  {}  {}: {}",
                    tx.id(),
                    tx.date(),
                    tx.description(),
                    legs.join(", ")
                )
            })
            .collect();
        return Err(BcError::Validation(format!(
            "{} transactions on {account} dated {date}{wanted}; add the amount to the search, or \
             pass one of these transaction IDs:\n{}",
            found.len(),
            candidates.join("\n")
        )));
    }
    found.pop().ok_or_else(|| {
        BcError::Validation(format!("no transaction on {account} dated {date}{wanted}"))
    })
}

/// Whether `tx` holds a posting on exactly `account`, with `amount` when given.
fn touches(
    tx: &bc_models::Transaction,
    account: &bc_models::AccountId,
    amount: Option<rust_decimal::Decimal>,
) -> bool {
    tx.postings().iter().any(|p| {
        p.account_id() == account
            && amount.is_none_or(|want| p.amount().is_some_and(|have| have.value() == want))
    })
}

/// Renders a posting as `Account:Path 50.00 AUD` for messages.
fn describe(posting: &bc_models::Posting, resolver: &AccountResolver) -> String {
    let account = resolver
        .path_of(posting.account_id())
        .map_or_else(|| posting.account_id().to_string(), ToOwned::to_owned);
    let Some(amount) = posting.amount() else {
        return account;
    };
    let cost = posting.cost().map(bc_api::Cost::from);
    let price = posting.price().map(bc_api::Quote::from);
    let rendered = crate::render_leg(&amount.into(), cost.as_ref(), price.as_ref());
    format!("{account} {rendered}")
}

/// Checks every change against `current` and looks up what it names, writing
/// nothing.
///
/// Errors name a step by its position, such as `change 2 (set Expenses:Food)`.
///
/// # Arguments
///
/// * `state` - Shared application state.
/// * `current` - The transaction as stored.
/// * `changes` - Changes to the transaction itself.
/// * `steps` - Changes to its postings, in order.
/// * `resolver` - Names accounts in messages.
/// * `flagged` - Receives a warning per metadata value that does not fit.
///
/// # Errors
///
/// As for the command, before any tag is looked up.
async fn check(
    state: &AppState,
    current: &bc_models::Transaction,
    changes: TransactionChanges,
    steps: Vec<PostingStep>,
    resolver: &AccountResolver,
    flagged: &mut Vec<Warning>,
) -> Result<Edit, BcError> {
    let mut edit = Edit {
        date: changes.date,
        labels: check_labels(
            state,
            &changes.set_metadata,
            &changes.clear_metadata,
            changes.add_tags,
            changes.remove_tags,
            "the transaction",
            flagged,
        )
        .await?,
        description: changes.description,
        ..Edit::default()
    };
    let currencies = Currencies::load(&state.commodities).await?;
    let mut named: HashSet<PostingId> = HashSet::new();
    for (position, step) in (1_usize..).zip(steps) {
        let label = format!("change {position} ({})", summary(&step));
        let selector = match &step {
            PostingStep::Add { .. } => None,
            PostingStep::Set { posting, .. } | PostingStep::Remove { posting } => Some(posting),
        };
        let stored = match selector {
            Some(posting) => {
                Some(select(state, &currencies, current, posting, &label, resolver).await?)
            }
            None => None,
        };
        if let Some(posting) = stored
            && !named.insert(posting.id().clone())
        {
            return Err(BcError::Validation(format!(
                "posting '{}' is named by more than one change",
                describe(posting, resolver)
            )));
        }
        match (step, stored) {
            (PostingStep::Add { posting }, _) => {
                let leg = NewLeg::check(state, &currencies, posting, &label, flagged).await?;
                edit.add.push(leg);
            }
            (PostingStep::Set { changes: set, .. }, Some(posting)) => {
                let change =
                    check_posting(state, &currencies, posting, set, &label, flagged).await?;
                edit.set.push((posting.id().clone(), change));
            }
            (PostingStep::Remove { .. }, Some(posting)) => edit.remove.push(posting.id().clone()),
            (PostingStep::Set { .. } | PostingStep::Remove { .. }, None) => {}
        }
    }
    Ok(edit)
}

/// Describes `step` for messages: `set Expenses:Food 50.00 AUD`.
fn summary(step: &PostingStep) -> String {
    let selected = |posting: &PostingSelector| match posting {
        PostingSelector::Named { name } => name.clone(),
        PostingSelector::AccountAmount { account, amount } => {
            format!("{account} {} {}", amount.value, amount.currency_code)
        }
    };
    match step {
        PostingStep::Add { posting } => format!("add {}", posting.account),
        PostingStep::Set { posting, .. } => format!("set {}", selected(posting)),
        PostingStep::Remove { posting } => format!("remove {}", selected(posting)),
    }
}

/// Finds the one posting of `current` that `selector` names.
///
/// An amount matches in the registered currency its code names, and in the code
/// as typed, which finds a posting stored in an unregistered one.
///
/// # Arguments
///
/// * `state` - Shared application state.
/// * `currencies` - The registered currencies.
/// * `current` - The transaction as stored.
/// * `selector` - The posting, as typed.
/// * `label` - How errors name the step.
/// * `resolver` - Names accounts in messages.
///
/// # Errors
///
/// Returns [`BcError::NotFound`] for an unknown account, or
/// [`BcError::Validation`] listing the transaction's postings when none or
/// several match.
async fn select<'t>(
    state: &AppState,
    currencies: &Currencies,
    current: &'t bc_models::Transaction,
    selector: &PostingSelector,
    label: &str,
    resolver: &AccountResolver,
) -> Result<&'t bc_models::Posting, BcError> {
    let (account, amount) = match selector {
        PostingSelector::Named { name } => {
            if let Ok(id) = PostingId::from_str(name.trim()) {
                let found = current.postings().iter().find(|p| *p.id() == id);
                return found.ok_or_else(|| no_match(current, label, resolver));
            }
            (name, None)
        }
        PostingSelector::AccountAmount { account, amount } => (account, Some(amount)),
    };
    let account_id = resolve_named(state, account, label).await?;
    let mut matched = current.postings().iter().filter(|p| {
        *p.account_id() == account_id
            && amount.is_none_or(|want| {
                p.amount().is_some_and(|held| {
                    let code = held.commodity().as_str();
                    held.value() == want.value
                        && (code == want.currency_code
                            || Some(code) == currencies.find(&want.currency_code))
                })
            })
    });
    match (matched.next(), matched.next()) {
        (Some(posting), None) => Ok(posting),
        (None, _) => Err(no_match(current, label, resolver)),
        (Some(_), Some(_)) => Err(BcError::Validation(format!(
            "{label}: several postings match; pass one of these posting IDs to pick one: {}",
            listing(current, resolver)
        ))),
    }
}

/// The error for a selector that matches no posting of `current`.
fn no_match(current: &bc_models::Transaction, label: &str, resolver: &AccountResolver) -> BcError {
    BcError::Validation(format!(
        "{label}: no posting matches; the transaction holds: {}",
        listing(current, resolver)
    ))
}

/// Lists a transaction's postings, each next to its ID, for an error message.
fn listing(tx: &bc_models::Transaction, resolver: &AccountResolver) -> String {
    tx.postings()
        .iter()
        .map(|p| format!("{} {}", p.id(), describe(p, resolver)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Resolves the account `name` that the step `label` names.
///
/// # Errors
///
/// Returns [`BcError::NotFound`] for an unknown account, or
/// [`BcError::Validation`] for malformed text, each naming the step.
async fn resolve_named(
    state: &AppState,
    name: &str,
    label: &str,
) -> Result<bc_models::AccountId, BcError> {
    state.resolve_account(name).await.map_err(|e| {
        if matches!(e, BcError::NotFound(_)) {
            BcError::NotFound(format!("account '{name}' of {label}"))
        } else {
            map_detail(e, |detail| format!("{label}: {detail}"))
        }
    })
}

/// Checks the changes to one stored posting.
///
/// # Arguments
///
/// * `state` - Shared application state.
/// * `currencies` - The registered currencies.
/// * `stored` - The posting as stored.
/// * `changes` - What changes.
/// * `label` - How errors name the step.
/// * `flagged` - Receives a warning per metadata value that does not fit.
///
/// # Errors
///
/// Returns [`BcError::NotFound`] for an unknown account, or
/// [`BcError::Validation`] for a refused figure or spread, a lot date or label
/// without a cost, or malformed text.
async fn check_posting(
    state: &AppState,
    currencies: &Currencies,
    stored: &bc_models::Posting,
    mut changes: PostingChanges,
    label: &str,
    flagged: &mut Vec<Warning>,
) -> Result<PostingEdit, BcError> {
    let account = match &changes.account {
        Some(name) => Some(resolve_named(state, name, label).await?),
        None => None,
    };
    settle_figures(
        currencies,
        label,
        changes.amount.as_mut(),
        changes.price.as_mut().and_then(Option::as_mut),
        changes.cost.as_mut().and_then(Option::as_mut),
    )?;
    let spread = changes.spread.flatten();
    check_spread(label, spread.map(|s| s.from), spread.map(|s| s.until))?;
    let cost = edit::cost_after(stored.cost(), &changes).map_err(|edit::LotWithoutCost| {
        BcError::Validation(format!(
            "{label}: a lot date or label needs a cost; selecting a lot by date or label is not \
             supported yet (#518)"
        ))
    })?;
    let labels = check_labels(
        state,
        &changes.set_metadata,
        &changes.clear_metadata,
        changes.add_tags.clone(),
        changes.remove_tags.clone(),
        label,
        flagged,
    )
    .await?;
    Ok(PostingEdit {
        changes,
        account,
        cost,
        labels,
    })
}

/// Checks the metadata and tag changes to one transaction or posting.
///
/// # Arguments
///
/// * `state` - Shared application state.
/// * `set` - The entries to write, as typed.
/// * `clear` - The keys to remove, as typed.
/// * `add_tags` - The tags to add, as typed.
/// * `remove_tags` - The tags to remove, as typed.
/// * `label` - How errors name the owner.
/// * `flagged` - Receives a warning per metadata value that does not fit.
///
/// # Errors
///
/// Returns [`BcError::Validation`] for a malformed key, or a key or tag that is
/// both written and removed.
async fn check_labels(
    state: &AppState,
    set: &[TypedMeta],
    clear: &[String],
    add_tags: Vec<String>,
    remove_tags: Vec<String>,
    label: &str,
    flagged: &mut Vec<Warning>,
) -> Result<Labels, BcError> {
    let entries = typed_entries(state, set, label, flagged).await?;
    let cleared = clear
        .iter()
        .map(|raw| {
            MetaKey::new(raw).map_err(|e| {
                BcError::Validation(format!("{label}: invalid metadata key '{raw}': {e}"))
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    if let Some(entry) = entries.iter().find(|e| cleared.contains(e.key())) {
        return Err(BcError::Validation(format!(
            "{label}: metadata key '{}' is both written and cleared",
            entry.key()
        )));
    }
    if let Some(tag) = add_tags.iter().find(|tag| remove_tags.contains(tag)) {
        return Err(BcError::Validation(format!(
            "{label}: tag '{tag}' is both added and removed"
        )));
    }
    Ok(Labels {
        entries,
        cleared,
        add_tags,
        remove_tags,
    })
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_api::Amount;
    use bc_api::BcError;
    use bc_api::Cost;
    use bc_api::PostingChanges;
    use bc_api::PostingDraft;
    use bc_api::PostingSelector;
    use bc_api::PostingStep;
    use bc_api::Quote;
    use bc_api::Reply;
    use bc_api::Spread;
    use bc_api::TransactionChanges;
    use bc_api::TransactionTarget;
    use bc_api::TypedMeta;
    use bc_api::WarningKind;
    use bc_api::commands;
    use jiff::civil::Date;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;
    use tempfile::TempDir;

    use crate::AppState;

    /// The day [`Ledger::open`] dates its transaction.
    const DAY: Date = date(2026, 3, 1);

    /// A well-formed ID no tag has.
    const UNKNOWN_TAG: &str = "tag_01h455vb4pex5vsknk084sn02q";

    /// A ledger holding one transaction whose postings fill every field.
    struct Ledger {
        /// The open ledger.
        state: AppState,
        /// Holds the database.
        dir: TempDir,
        /// The transaction as recorded.
        recorded: bc_models::Transaction,
    }

    /// A posting of `value` AUD on `account`.
    fn leg(account: &str, value: Decimal) -> PostingDraft {
        PostingDraft::builder()
            .account(account)
            .amount(Amount::new(value, "AUD"))
            .build()
    }

    /// A posting that fills every field.
    fn full(account: &str, value: Decimal) -> PostingDraft {
        PostingDraft::builder()
            .account(account)
            .amount(Amount::new(value, "AUD"))
            .price(Quote::Total(Amount::new(dec!(6.370), "NZD")))
            .cost(Cost::new(
                Quote::PerUnit(Amount::new(dec!(105.10), "NZD")),
                Some(DAY),
                Some("lot-a".to_owned()),
            ))
            .spread(Spread::new(DAY, date(2026, 3, 31)))
            .metadata(vec![
                TypedMeta::new("note", "first"),
                TypedMeta::new("payee", "Example Market"),
                TypedMeta::new("note", "second"),
            ])
            .tags(vec!["person:a".to_owned()])
            .build()
    }

    /// Names the posting on `account`.
    fn on(account: &str) -> PostingSelector {
        PostingSelector::Named {
            name: account.to_owned(),
        }
    }

    /// Selects the posting of `value` AUD on `account`.
    fn on_amount(account: &str, value: Decimal) -> PostingSelector {
        PostingSelector::AccountAmount {
            account: account.to_owned(),
            amount: Amount::new(value, "AUD"),
        }
    }

    /// A step that changes the posting on `account`.
    fn set(account: &str, changes: PostingChanges) -> PostingStep {
        PostingStep::Set {
            posting: on(account),
            changes,
        }
    }

    impl Ledger {
        /// Opens a ledger whose transaction posts to `Cash`, `Food` twice, and
        /// `Shares`, with every posting but the first filled.
        async fn open() -> Self {
            let dir = TempDir::new().expect("tempdir");
            // SAFETY: nextest runs each test in its own process, before any
            // thread reads the environment.
            unsafe { std::env::set_var("XDG_CONFIG_HOME", dir.path().join("config")) }
            let mut settings = bc_config::Settings::default();
            settings.set_db_path(dir.path().join("ledger.db"));
            settings.set_backup_dir(dir.path().join("backups"));
            let state = AppState::open(&settings).await.expect("open");
            state
                .call::<commands::CreateCurrency>(commands::CreateCurrencyArgs {
                    info: bc_api::CommodityInfo::new("", "NZD", None, Vec::new(), 2, true, false),
                })
                .await
                .expect("create currency");
            for name in ["Cash", "Food", "Shares"] {
                state
                    .call::<commands::CreateAccount>(commands::CreateAccountArgs {
                        name: name.to_owned(),
                        parent_id: None,
                        account_type: bc_api::AccountType::Asset,
                        description: None,
                        commodity_codes: Vec::new(),
                        tag_ids: Vec::new(),
                        opened_on: None,
                        acquisition: None,
                    })
                    .await
                    .expect("create account");
            }
            let reply = state
                .call::<commands::RecordTransaction>(commands::RecordTransactionArgs {
                    date: DAY,
                    description: "Example".to_owned(),
                    metadata: vec![TypedMeta::new("note", "whole")],
                    tags: vec!["trip:example".to_owned()],
                    postings: vec![
                        leg("Cash", dec!(-50)),
                        full("Food", dec!(30)),
                        full("Food", dec!(20.00)),
                        full("Shares", dec!(7)),
                    ],
                })
                .await
                .expect("record");
            let id = reply.value.transaction.id.parse().expect("an ID");
            let recorded = state.transactions.find_by_id(&id).await.expect("load");
            Self {
                state,
                dir,
                recorded,
            }
        }

        /// Attaches an import reference to every posting, as an import would.
        async fn import_every_leg(&self) {
            for posting in self.recorded.postings() {
                let source = bc_models::SourceRef::builder()
                    .id(bc_models::SourceRefId::new())
                    .transaction_id(self.recorded.id().clone())
                    .posting_id(Some(posting.id().clone()))
                    .account_id(posting.account_id().clone())
                    .date(DAY)
                    .narration("EXAMPLE")
                    .amount(posting.amount().cloned())
                    .reference(None)
                    .occurrence(0)
                    .import_batch_id(None)
                    .owns_posting(true)
                    .created_at(jiff::Timestamp::now())
                    .build();
                self.state.sources.attach(&source).await.expect("attach");
            }
        }

        /// Returns each import reference with the posting it names.
        async fn references(&self) -> Vec<(String, Option<bc_models::PostingId>)> {
            let sources = &self.state.sources;
            let mut held: Vec<_> = sources
                .list_for_transaction(self.recorded.id())
                .await
                .expect("references")
                .iter()
                .map(|r| (r.id().to_string(), r.posting_id().cloned()))
                .collect();
            held.sort_by(|(a, _), (b, _)| a.cmp(b));
            held
        }

        /// Runs the command on the recorded transaction.
        async fn amend(
            &self,
            changes: TransactionChanges,
            postings: Vec<PostingStep>,
        ) -> Result<Reply<bc_api::AmendedTransaction>, BcError> {
            let target = TransactionTarget::Id {
                id: self.recorded.id().to_string(),
            };
            self.amend_at(target, changes, postings).await
        }

        /// Runs the command on the transaction `target` names.
        async fn amend_at(
            &self,
            target: TransactionTarget,
            changes: TransactionChanges,
            postings: Vec<PostingStep>,
        ) -> Result<Reply<bc_api::AmendedTransaction>, BcError> {
            let args = commands::AmendTransactionArgs {
                target,
                changes,
                postings,
            };
            self.state.call::<commands::AmendTransaction>(args).await
        }

        /// Loads the recorded transaction as it is now.
        async fn stored(&self) -> bc_models::Transaction {
            let transactions = &self.state.transactions;
            transactions
                .find_by_id(self.recorded.id())
                .await
                .expect("load")
        }

        /// The path of every tag.
        async fn tags(&self) -> Vec<String> {
            let tags = self
                .state
                .call::<commands::ListTags>(commands::NoArgs {})
                .await
                .expect("tags");
            tags.value.into_iter().map(|tag| tag.path).collect()
        }

        /// The ID of posting `at`, as a selector.
        fn posting(&self, at: usize) -> PostingSelector {
            let posting = self.recorded.postings().get(at).expect("a posting");
            on(&posting.id().to_string())
        }
    }

    #[tokio::test]
    async fn a_change_made_since_the_load_survives_and_the_command_conflicts() {
        let ledger = Ledger::open().await;
        let pool = bc_core::open_db_at(&ledger.dir.path().join("ledger.db"))
            .await
            .expect("second connection");
        // Tags are created between the command's load and its write, so another
        // writer's edit fired from there lands exactly in the gap.
        sqlx::query(
            "CREATE TRIGGER other_writer AFTER INSERT ON tags \
             BEGIN UPDATE transactions SET description = 'Other'; END",
        )
        .execute(&pool)
        .await
        .expect("trigger");

        let refused = ledger
            .amend(
                TransactionChanges::builder()
                    .date(date(2026, 3, 2))
                    .add_tags(vec!["late".to_owned()])
                    .build(),
                vec![PostingStep::Remove {
                    posting: on("Shares"),
                }],
            )
            .await
            .expect_err("the transaction changed");

        assert_eq!(
            refused,
            BcError::Conflict(format!(
                "transaction {} changed since it was opened; these tags were created and remain: \
                 late",
                ledger.recorded.id()
            ))
        );
        let stored = ledger.stored().await;
        assert_eq!((stored.date(), stored.description()), (DAY, "Other"));
        assert_eq!(stored.postings(), ledger.recorded.postings());
    }

    #[tokio::test]
    async fn figures_no_step_states_are_unchanged() {
        let ledger = Ledger::open().await;
        let pool = bc_core::open_db_at(&ledger.dir.path().join("ledger.db"))
            .await
            .expect("second connection");
        // The stored prices and costs are now in a currency nothing registers.
        sqlx::query("DELETE FROM commodities WHERE code = 'NZD'")
            .execute(&pool)
            .await
            .expect("unregister");
        ledger.import_every_leg().await;
        let references = ledger.references().await;

        ledger
            .amend(
                TransactionChanges::default(),
                vec![
                    PostingStep::Add {
                        posting: leg("Food", dec!(1)),
                    },
                    PostingStep::Set {
                        posting: ledger.posting(1),
                        changes: PostingChanges::builder()
                            .amount(Amount::new(dec!(35), " aud "))
                            .cost(None)
                            .build(),
                    },
                    PostingStep::Remove {
                        posting: on("Cash"),
                    },
                ],
            )
            .await
            .expect("amend");

        let stored = ledger.stored().await;
        let [changed, second, shares, _added] = stored.postings() else {
            panic!("four postings expected");
        };
        let [cash, food, kept @ ..] = ledger.recorded.postings() else {
            panic!("four postings recorded");
        };
        assert_eq!([second.clone(), shares.clone()], kept);
        assert_eq!(changed.id(), food.id());
        assert_eq!(
            changed.amount(),
            Some(&bc_models::Amount::new(dec!(35), "AUD"))
        );
        assert_eq!(changed.cost(), None);
        assert_eq!(changed.price(), food.price());
        assert_eq!(stored.metadata(), ledger.recorded.metadata());
        assert_eq!(stored.tag_ids(), ledger.recorded.tag_ids());
        // Only the removed posting's reference loses its link.
        let expected: Vec<_> = references
            .into_iter()
            .map(|(id, posting)| (id, posting.filter(|p| p != cash.id())))
            .collect();
        assert_eq!(ledger.references().await, expected);
    }

    #[rstest]
    #[case::unknown_account(
        PostingStep::Add { posting: leg("Nowhere", dec!(1)) },
        BcError::NotFound("the account of change 2 (add Nowhere)".to_owned())
    )]
    #[case::unknown_new_account(
        set("Cash", PostingChanges::builder().account("Nowhere").build()),
        BcError::NotFound("account 'Nowhere' of change 2 (set Cash)".to_owned())
    )]
    #[case::unknown_selector(
        PostingStep::Remove { posting: on("Nowhere") },
        BcError::NotFound("account 'Nowhere' of change 2 (remove Nowhere)".to_owned())
    )]
    #[case::no_commodity(
        set("Cash", PostingChanges::builder().amount(Amount::new(dec!(5), " ")).build()),
        BcError::Validation("change 2 (set Cash): amount '5' has no commodity".to_owned())
    )]
    #[case::unregistered_currency(
        set("Cash", PostingChanges::builder()
            .price(Some(Quote::PerUnit(Amount::new(dec!(5), "XYZ")))).build()),
        BcError::Validation(
            "change 2 (set Cash): currency 'XYZ' does not exist; create it first, in the currency \
             settings or with `borrow-checker commodity create`".to_owned()
        )
    )]
    #[case::negative_cost(
        set("Cash", PostingChanges::builder()
            .cost(Some(Quote::Total(Amount::new(dec!(-1), "AUD")))).build()),
        BcError::Validation("change 2 (set Cash): negative cost not allowed".to_owned())
    )]
    #[case::inverted_spread(
        set("Cash", PostingChanges::builder()
            .spread(Some(Spread::new(date(2026, 3, 31), DAY))).build()),
        BcError::Validation(
            "change 2 (set Cash): the spread starts on 2026-03-31, after it ends on \
             2026-03-01".to_owned()
        )
    )]
    #[case::lot_without_a_cost(
        set("Cash", PostingChanges::builder().lot_label("lot-a").build()),
        BcError::Validation(
            "change 2 (set Cash): a lot date or label needs a cost; selecting a lot by date or \
             label is not supported yet (#518)".to_owned()
        )
    )]
    #[case::named_twice(
        PostingStep::Remove { posting: on("Shares") },
        BcError::Validation(
            "posting 'Shares 7 AUD {105.10 NZD, 2026-03-01, \"lot-a\"} @@ 6.370 NZD' is named by \
             more than one change".to_owned()
        )
    )]
    #[case::key_written_and_cleared(
        set("Cash", PostingChanges::builder()
            .set_metadata(vec![TypedMeta::new("Note", "x")])
            .clear_metadata(vec!["note".to_owned()]).build()),
        BcError::Validation(
            "change 2 (set Cash): metadata key 'note' is both written and cleared".to_owned()
        )
    )]
    #[case::tag_added_and_removed(
        set("Cash", PostingChanges::builder()
            .add_tags(vec!["x".to_owned()]).remove_tags(vec!["x".to_owned()]).build()),
        BcError::Validation("change 2 (set Cash): tag 'x' is both added and removed".to_owned())
    )]
    #[case::unknown_tag_id(
        set("Cash", PostingChanges::builder().remove_tags(vec![UNKNOWN_TAG.to_owned()]).build()),
        BcError::NotFound(format!("tag '{UNKNOWN_TAG}'"))
    )]
    #[tokio::test]
    async fn a_refused_step_writes_nothing(#[case] second: PostingStep, #[case] expected: BcError) {
        let ledger = Ledger::open().await;
        let tags = ledger.tags().await;
        let first = PostingChanges::builder()
            .amount(Amount::new(dec!(1), "AUD"))
            .add_tags(vec!["new:leg".to_owned()])
            .build();

        let refused = ledger
            .amend(
                TransactionChanges::builder()
                    .add_tags(vec!["new:whole".to_owned()])
                    .build(),
                vec![set("Shares", first), second],
            )
            .await
            .expect_err("the step is refused");

        assert_eq!(refused, expected);
        assert_eq!(
            format!("{:?}", ledger.stored().await),
            format!("{:?}", ledger.recorded)
        );
        assert_eq!(ledger.tags().await, tags);
    }

    #[tokio::test]
    async fn a_new_tag_on_a_reversal_is_refused_and_not_created() {
        let ledger = Ledger::open().await;
        let reversal = ledger
            .state
            .call::<commands::ReverseTransaction>(commands::ReverseTransactionArgs {
                id: ledger.recorded.id().to_string(),
            })
            .await
            .expect("reverse")
            .value;
        let tags = ledger.tags().await;

        let refused = ledger
            .amend_at(
                TransactionTarget::Id { id: reversal },
                TransactionChanges::builder()
                    .add_tags(vec!["new:whole".to_owned()])
                    .build(),
                Vec::new(),
            )
            .await
            .expect_err("a reversal follows its original");

        assert!(matches!(refused, BcError::Validation(_)), "{refused:?}");
        assert_eq!(ledger.tags().await, tags);
    }

    #[rstest]
    #[case::two_match(on("Food"))]
    #[case::none_match(on_amount("Food", dec!(-20)))]
    #[tokio::test]
    async fn a_selector_without_one_match_lists_the_postings(#[case] posting: PostingSelector) {
        let ledger = Ledger::open().await;
        let refused = ledger
            .amend(
                TransactionChanges::default(),
                vec![PostingStep::Remove { posting }],
            )
            .await
            .expect_err("no single posting")
            .to_string();
        for held in ledger.recorded.postings() {
            assert!(refused.contains(&held.id().to_string()), "{refused}");
        }
    }

    #[rstest]
    #[case::the_stored_code("AUD", "AUD")]
    #[case::another_spelling(" aud ", "AUD")]
    #[case::an_unregistered_code("aud", "aud")]
    #[tokio::test]
    async fn an_amount_picks_one_of_two_postings_on_an_account(
        #[case] typed: &str,
        #[case] held: &str,
    ) {
        let ledger = Ledger::open().await;
        let pool = bc_core::open_db_at(&ledger.dir.path().join("ledger.db"))
            .await
            .expect("second connection");
        sqlx::query("UPDATE postings SET commodity = ?")
            .bind(held)
            .execute(&pool)
            .await
            .expect("store the code");
        let reply = ledger
            .amend(
                TransactionChanges::default(),
                vec![PostingStep::Remove {
                    posting: PostingSelector::AccountAmount {
                        account: "Food".to_owned(),
                        amount: Amount::new(dec!(20), typed),
                    },
                }],
            )
            .await
            .expect("one posting of 20");
        assert!(
            reply
                .warnings
                .iter()
                .all(|w| w.kind != WarningKind::ImportedPostingRemoved),
            "no source holds the posting: {:?}",
            reply.warnings
        );
        let left: Vec<_> = ledger
            .stored()
            .await
            .postings()
            .iter()
            .map(|p| p.amount().expect("stated").value())
            .collect();
        assert_eq!(left, [dec!(-50), dec!(30), dec!(7)]);
    }

    #[rstest]
    #[case::by_date(DAY, None, true)]
    #[case::by_an_equal_amount(DAY, Some(dec!(-50.00)), true)]
    #[case::by_another_sign(DAY, Some(dec!(50)), false)]
    #[case::by_another_date(date(2026, 3, 2), None, false)]
    #[tokio::test]
    async fn a_search_matches_the_date_and_the_signed_amount(
        #[case] date: Date,
        #[case] amount: Option<Decimal>,
        #[case] matches: bool,
    ) {
        let ledger = Ledger::open().await;
        let target = TransactionTarget::Find {
            account: "Cash".to_owned(),
            date,
            amount,
        };
        let changes = TransactionChanges::builder().description("Found").build();
        let outcome = ledger.amend_at(target, changes, Vec::new()).await;
        match outcome {
            Ok(reply) => {
                assert!(matches, "matched {date} {amount:?}");
                assert_eq!(reply.value.transaction.description, "Found");
            }
            Err(refused) => {
                assert!(!matches, "{refused}");
                assert!(matches!(refused, BcError::Validation(_)), "{refused:?}");
            }
        }
    }

    #[tokio::test]
    async fn a_reply_names_what_the_edit_did_beyond_the_request() {
        let ledger = Ledger::open().await;
        ledger.import_every_leg().await;
        // Registers `invoice` as a number, which the edit's text does not fit.
        ledger
            .state
            .call::<commands::RegisterMetadataKey>(commands::RegisterMetadataKeyArgs {
                key: "invoice".to_owned(),
                ty: bc_api::MetaTypeDto::Number,
            })
            .await
            .expect("register");

        let reply = ledger
            .amend(
                TransactionChanges::builder()
                    .set_metadata(vec![TypedMeta::new("invoice", "unknown")])
                    .add_tags(vec!["new:whole".to_owned()])
                    .build(),
                vec![PostingStep::Remove {
                    posting: on("Cash"),
                }],
            )
            .await
            .expect("amend");

        assert_eq!(reply.value.created_tags, ["new:whole"]);
        let kinds: Vec<WarningKind> = reply.warnings.iter().map(|w| w.kind).collect();
        assert_eq!(
            kinds,
            [
                WarningKind::TagCreated,
                WarningKind::MetadataMismatch,
                WarningKind::ImportedPostingRemoved,
                WarningKind::Unbalanced,
            ]
        );
    }
}
