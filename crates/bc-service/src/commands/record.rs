//! Command handler for a transaction entered by name.

use bc_api::BcError;
use bc_api::PostingDraft;
use bc_api::Reply;
use bc_api::TypedMeta;
use bc_api::Warning;
use bc_api::WarningKind;
use bc_api::commands;
use bc_models::MetaEntry;
use bc_models::MetaKey;
use jiff::civil::Date;

use crate::AppState;
use crate::Handle;
use crate::currencies::Currencies;
use crate::typed::Tags;

/// Records a transaction whose accounts, tags and metadata are named as typed.
///
/// The transaction is stored reconciled. Missing tags are created last, once
/// every other check has passed.
///
/// # Errors
///
/// Returns [`BcError::NotFound`] for an unknown account or tag ID, and
/// [`BcError::Validation`] for a malformed account, tag path or metadata key,
/// a figure whose currency is blank or not registered, a negative price or
/// cost, a spread that starts after it ends, or a set of postings the ledger
/// refuses. A posting is named by its position and
/// account. Returns [`BcError::Internal`] if a lookup or the write fails, where
/// the text names any tag already created, or if the stored transaction cannot
/// be read back, where the text names the transaction.
impl Handle<commands::RecordTransaction> for AppState {
    async fn handle(
        &self,
        args: commands::RecordTransactionArgs,
    ) -> Result<Reply<bc_api::RecordedTransaction>, BcError> {
        let commands::RecordTransactionArgs {
            date,
            description,
            metadata,
            tags: tag_texts,
            postings,
        } = args;

        let mut flagged = Vec::new();
        let entries = typed_entries(self, &metadata, "the transaction", &mut flagged).await?;
        let currencies = Currencies::load(&self.commodities).await?;
        let mut legs = Vec::with_capacity(postings.len());
        for (position, draft) in (1_usize..).zip(postings) {
            let label = format!("posting {position} ({})", draft.account);
            legs.push(NewLeg::check(self, &currencies, draft, &label, &mut flagged).await?);
        }
        let untagged: Vec<bc_models::Posting> =
            legs.iter().map(|leg| leg.build(&Tags::default())).collect();
        writable(&untagged)?;

        let wanted: Vec<&str> = tag_texts
            .iter()
            .chain(legs.iter().flat_map(NewLeg::tag_texts))
            .map(String::as_str)
            .collect();
        let tags = self.resolve_tags(&wanted, &[]).await?;

        let transaction = bc_models::Transaction::builder()
            .id(bc_models::TransactionId::new())
            .date(date)
            .description(description)
            .metadata(bc_models::Metadata::new(entries))
            .tag_ids(tags.ids(&tag_texts))
            .postings(legs.iter().map(|leg| leg.build(&tags)).collect())
            .reconciliation(bc_models::Reconciliation::Reconciled)
            .created_at(jiff::Timestamp::now())
            .build();
        let warned = self
            .transactions
            .create(transaction)
            .await
            .map_err(|e| naming_created(e.into(), &tags))?;

        let stored = read_back(self, &warned.value, "recorded").await?;
        let warnings: Vec<Warning> = tag_warnings(&tags)
            .chain(flagged)
            .chain(warned.warnings.iter().map(Warning::from))
            .collect();
        Ok(Reply::with_warnings(
            bc_api::RecordedTransaction::new(stored, tags.created().to_vec()),
            warnings,
        ))
    }
}

/// Reads the transaction a command wrote.
///
/// # Arguments
///
/// * `state` - Shared application state.
/// * `id` - The transaction.
/// * `done` - What the command did to it, for the error.
///
/// # Errors
///
/// Returns [`BcError::Internal`] saying the write stands if the transaction
/// cannot be read.
pub(super) async fn read_back(
    state: &AppState,
    id: &bc_models::TransactionId,
    done: &str,
) -> Result<bc_api::Transaction, BcError> {
    let args = commands::GetTransactionArgs { id: id.to_string() };
    let reply = state
        .call::<commands::GetTransaction>(args)
        .await
        .map_err(|e| {
            BcError::Internal(format!(
                "transaction {id} was {done}, but reading it back failed: {e}"
            ))
        })?;
    Ok(reply.value)
}

/// Returns one warning per tag a command created.
pub(super) fn tag_warnings(tags: &Tags) -> impl Iterator<Item = Warning> {
    tags.created().iter().map(|path| {
        Warning::new(
            WarningKind::TagCreated,
            None,
            format!("created tag '{path}'"),
        )
    })
}

/// Refuses a set of postings the ledger would refuse, before anything is
/// written.
///
/// # Errors
///
/// Returns [`BcError::Validation`] naming the rule the set breaks.
pub(super) fn writable(postings: &[bc_models::Posting]) -> Result<(), BcError> {
    bc_core::validate_postings(postings).map_err(|e| {
        if let bc_core::BcError::BadData(detail) = e {
            BcError::Validation(detail)
        } else {
            e.into()
        }
    })
}

/// Rewrites the currency of each figure to its registered spelling.
///
/// # Arguments
///
/// * `currencies` - The registered currencies.
/// * `label` - How errors name the posting.
/// * `amount`, `price`, `cost` - The figures the client states.
///
/// # Errors
///
/// Returns [`BcError::Validation`] naming the posting, for a currency that is
/// blank or not registered, and for a negative price or cost.
pub(super) fn settle_figures(
    currencies: &Currencies,
    label: &str,
    amount: Option<&mut bc_api::Amount>,
    price: Option<&mut bc_api::Quote>,
    cost: Option<&mut bc_api::Quote>,
) -> Result<(), BcError> {
    for (what, stated) in [
        ("amount", amount),
        ("price", price.map(bc_api::Quote::amount_mut)),
        ("cost", cost.map(bc_api::Quote::amount_mut)),
    ] {
        let Some(figure) = stated else { continue };
        if figure.currency_code.trim().is_empty() {
            return Err(BcError::Validation(format!(
                "{label}: {what} '{}' has no commodity",
                figure.value
            )));
        }
        if what != "amount" && figure.value.is_sign_negative() {
            return Err(BcError::Validation(format!(
                "{label}: negative {what} not allowed"
            )));
        }
        currencies
            .settle(figure)
            .map_err(|e| map_detail(e, |detail| format!("{label}: {detail}")))?;
    }
    Ok(())
}

/// Refuses a spread that starts after it ends.
///
/// # Arguments
///
/// * `label` - How the error names the posting.
/// * `from`, `until` - The first and last day. An absent one is not checked.
///
/// # Errors
///
/// Returns [`BcError::Validation`] naming the posting and both days.
pub(super) fn check_spread(
    label: &str,
    from: Option<Date>,
    until: Option<Date>,
) -> Result<(), BcError> {
    if let (Some(first), Some(last)) = (from, until)
        && first > last
    {
        return Err(BcError::Validation(format!(
            "{label}: the spread starts on {first}, after it ends on {last}"
        )));
    }
    Ok(())
}

/// A posting to add, checked and looked up except for its tags.
pub(super) struct NewLeg {
    /// The posting as the client sent it, with each currency as registered.
    draft: PostingDraft,
    /// The account it names.
    account: bc_models::AccountId,
    /// Its metadata, typed.
    entries: Vec<MetaEntry>,
}

impl NewLeg {
    /// Checks `draft` and looks up its account and metadata keys, writing
    /// nothing.
    ///
    /// # Arguments
    ///
    /// * `state` - Shared application state.
    /// * `currencies` - The registered currencies.
    /// * `draft` - The posting to check.
    /// * `label` - How errors name the posting.
    /// * `flagged` - Receives a warning per metadata value that does not fit.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::NotFound`] for an unknown account,
    /// [`BcError::Validation`] for a figure the ledger refuses or malformed
    /// text, or [`BcError::Internal`] if a lookup fails.
    pub(super) async fn check(
        state: &AppState,
        currencies: &Currencies,
        mut draft: PostingDraft,
        label: &str,
        flagged: &mut Vec<Warning>,
    ) -> Result<Self, BcError> {
        let account = state.resolve_account(&draft.account).await.map_err(|e| {
            if matches!(e, BcError::NotFound(_)) {
                BcError::NotFound(format!("the account of {label}"))
            } else {
                map_detail(e, |detail| format!("{label}: {detail}"))
            }
        })?;
        settle_figures(
            currencies,
            label,
            draft.amount.as_mut(),
            draft.price.as_mut(),
            draft.cost.as_mut().map(|cost| &mut cost.basis),
        )?;
        check_spread(
            label,
            draft.spread.map(|spread| spread.from),
            draft.spread.map(|spread| spread.until),
        )?;
        let entries = typed_entries(state, &draft.metadata, label, flagged).await?;
        Ok(Self {
            draft,
            account,
            entries,
        })
    }

    /// Returns the posting's tags, as typed.
    pub(super) fn tag_texts(&self) -> &[String] {
        &self.draft.tags
    }

    /// Builds the posting under a fresh ID, tagged with what `tags` holds.
    pub(super) fn build(&self, tags: &Tags) -> bc_models::Posting {
        let draft = &self.draft;
        bc_models::Posting::builder()
            .id(bc_models::PostingId::new())
            .account_id(self.account.clone())
            .maybe_amount(draft.amount.as_ref().map(bc_models::Amount::from))
            .maybe_cost(draft.cost.as_ref().map(bc_models::Cost::from))
            .maybe_price(draft.price.as_ref().map(bc_models::Quote::from))
            .metadata(bc_models::Metadata::new(self.entries.clone()))
            .tag_ids(tags.ids(&draft.tags))
            .maybe_spread_from(draft.spread.map(|spread| spread.from))
            .maybe_spread_until(draft.spread.map(|spread| spread.until))
            .build()
    }
}

/// Types each entry of `metadata`, in order.
///
/// # Arguments
///
/// * `state` - Shared application state.
/// * `metadata` - The entries as typed.
/// * `label` - How errors name the entries' owner.
/// * `flagged` - Receives a warning per value that does not fit its key.
///
/// # Errors
///
/// Returns [`BcError::Validation`] for a malformed key, or
/// [`BcError::Internal`] if a lookup fails.
pub(super) async fn typed_entries(
    state: &AppState,
    metadata: &[TypedMeta],
    label: &str,
    flagged: &mut Vec<Warning>,
) -> Result<Vec<MetaEntry>, BcError> {
    let mut entries = Vec::with_capacity(metadata.len());
    for typed in metadata {
        let key = MetaKey::new(&typed.key).map_err(|e| {
            BcError::Validation(format!(
                "{label}: invalid metadata key '{}': {e}",
                typed.key
            ))
        })?;
        let (entry, warning) = state.typed_entry(key, &typed.value).await?;
        entries.push(entry);
        flagged.extend(warning);
    }
    Ok(entries)
}

/// Adds the tags a failed write leaves behind to its error.
///
/// An error carries no warnings, so its text is the only place to say so.
pub(super) fn naming_created(error: BcError, tags: &Tags) -> BcError {
    if tags.created().is_empty() {
        return error;
    }
    let created = tags.created().join(", ");
    map_detail(error, |detail| {
        format!("{detail}; these tags were created and remain: {created}")
    })
}

/// Rewrites the detail of an error that carries free text.
pub(super) fn map_detail(error: BcError, rewrite: impl FnOnce(String) -> String) -> BcError {
    if let BcError::NotFound(detail) = error {
        BcError::NotFound(rewrite(detail))
    } else if let BcError::Validation(detail) = error {
        BcError::Validation(rewrite(detail))
    } else if let BcError::Conflict(detail) = error {
        BcError::Conflict(rewrite(detail))
    } else if let BcError::Internal(detail) = error {
        BcError::Internal(rewrite(detail))
    } else {
        error
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use core::ops::Neg as _;

    use bc_api::Amount;
    use bc_api::BcError;
    use bc_api::Cost;
    use bc_api::PostingDraft;
    use bc_api::Quote;
    use bc_api::Reconciliation;
    use bc_api::TypedMeta;
    use bc_api::WarningKind;
    use bc_api::commands;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;
    use tempfile::TempDir;

    use crate::AppState;

    /// A well-formed ID no tag has.
    const UNKNOWN_TAG: &str = "tag_01h455vb4pex5vsknk084sn02q";

    /// Opens a ledger in `dir` holding the root account `Checking`.
    async fn ledger(dir: &TempDir) -> AppState {
        // SAFETY: nextest runs each test in its own process, before any thread
        // reads the environment.
        unsafe { std::env::set_var("XDG_CONFIG_HOME", dir.path().join("config")) }
        let mut settings = bc_config::Settings::default();
        settings.set_db_path(dir.path().join("ledger.db"));
        settings.set_backup_dir(dir.path().join("backups"));
        let state = AppState::open(&settings).await.expect("open");
        state
            .call::<commands::CreateAccount>(commands::CreateAccountArgs {
                name: "Checking".to_owned(),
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
        state
    }

    /// A posting of `value` AUD to `account`, tagged `new:leg`.
    fn leg(account: &str, value: Decimal) -> PostingDraft {
        PostingDraft::builder()
            .account(account.to_owned())
            .amount(Amount::new(value, "AUD"))
            .tags(vec!["new:leg".to_owned()])
            .build()
    }

    /// A transaction tagged `new:whole` holding a good posting, then `second`.
    fn args(second: PostingDraft) -> commands::RecordTransactionArgs {
        commands::RecordTransactionArgs {
            date: jiff::civil::date(2026, 3, 1),
            description: "Example".to_owned(),
            metadata: Vec::new(),
            tags: vec!["new:whole".to_owned()],
            postings: vec![leg("Checking", dec!(-5)), second],
        }
    }

    /// How many transactions, tags and metadata keys `state` holds.
    async fn stored(state: &AppState) -> [usize; 3] {
        let transactions = state
            .call::<commands::SearchTransactions>(commands::SearchTransactionsArgs {
                filter: bc_api::Filter::default(),
            })
            .await
            .expect("transactions")
            .value
            .len();
        let tags = state
            .call::<commands::ListTags>(commands::NoArgs {})
            .await
            .expect("tags")
            .value
            .len();
        let keys = state
            .call::<commands::ListMetadataKeys>(commands::NoArgs {})
            .await
            .expect("keys")
            .value
            .len();
        [transactions, tags, keys]
    }

    #[rstest]
    #[case::unknown_account(
        |posting: &mut PostingDraft| posting.account = "Nowhere".to_owned(),
        BcError::NotFound("the account of posting 2 (Nowhere)".to_owned())
    )]
    #[case::no_commodity(
        |posting: &mut PostingDraft| posting.amount = Some(Amount::new(dec!(5), " ")),
        BcError::Validation("posting 2 (Checking): amount '5' has no commodity".to_owned())
    )]
    #[case::unregistered_currency(
        |posting: &mut PostingDraft| {
            posting.price = Some(Quote::Total(Amount::new(dec!(5), "XYZ")));
        },
        BcError::Validation(
            "posting 2 (Checking): currency 'XYZ' does not exist; create it first, in the \
             currency settings or with `borrow-checker commodity create`".to_owned()
        )
    )]
    #[case::negative_zero_price(
        |posting: &mut PostingDraft| {
            posting.price = Some(Quote::PerUnit(Amount::new(dec!(0).neg(), "AUD")));
        },
        BcError::Validation("posting 2 (Checking): negative price not allowed".to_owned())
    )]
    #[case::inverted_spread(
        |posting: &mut PostingDraft| {
            let (first, last) = (jiff::civil::date(2026, 3, 1), jiff::civil::date(2026, 3, 31));
            posting.spread = Some(bc_api::Spread::new(last, first));
        },
        BcError::Validation(
            "posting 2 (Checking): the spread starts on 2026-03-31, after it ends on \
             2026-03-01".to_owned()
        )
    )]
    #[case::unknown_tag_id(
        |posting: &mut PostingDraft| posting.tags.push(UNKNOWN_TAG.to_owned()),
        BcError::NotFound(format!("tag '{UNKNOWN_TAG}'"))
    )]
    #[tokio::test]
    async fn a_refused_posting_writes_nothing(
        #[case] spoil: fn(&mut PostingDraft),
        #[case] expected: BcError,
    ) {
        let dir = TempDir::new().expect("tempdir");
        let state = ledger(&dir).await;
        let before = stored(&state).await;
        let mut second = leg("Checking", dec!(5));
        spoil(&mut second);

        let refused = state
            .call::<commands::RecordTransaction>(args(second))
            .await
            .expect_err("the posting is refused");

        assert_eq!(refused, expected);
        assert_eq!(stored(&state).await, before);
    }

    #[tokio::test]
    async fn each_figure_is_stored_in_the_registered_spelling() {
        let dir = TempDir::new().expect("tempdir");
        let state = ledger(&dir).await;
        let mut second = leg("Checking", dec!(5));
        second.amount = Some(Amount::new(dec!(5), " aud "));
        second.price = Some(Quote::PerUnit(Amount::new(dec!(2), "usd")));
        second.cost = Some(Cost::new(
            Quote::Total(Amount::new(dec!(9), "Eur")),
            None,
            None,
        ));

        let reply = state
            .call::<commands::RecordTransaction>(args(second))
            .await
            .expect("record");

        let id = reply.value.transaction.id.parse().expect("an ID");
        let stored = state.transactions.find_by_id(&id).await.expect("load");
        let posting = stored.postings().get(1).expect("the second posting");
        assert_eq!(
            [
                posting.amount(),
                posting.price().map(bc_models::Quote::amount),
                posting.cost().map(|cost| cost.basis().amount()),
            ]
            .map(|figure| figure.map(|f| f.commodity().as_str())),
            [Some("AUD"), Some("USD"), Some("EUR")]
        );
    }

    #[tokio::test]
    async fn a_recorded_transaction_is_reconciled_and_reports_what_it_created() {
        let dir = TempDir::new().expect("tempdir");
        let state = ledger(&dir).await;
        let record = |note: &str| commands::RecordTransactionArgs {
            metadata: vec![TypedMeta::new("invoice", note)],
            ..args(leg("Checking", dec!(5)))
        };

        let first = state
            .call::<commands::RecordTransaction>(record("1502"))
            .await
            .expect("record");
        let second = state
            .call::<commands::RecordTransaction>(record("pending"))
            .await
            .expect("record");

        let kinds = |reply: &bc_api::Reply<bc_api::RecordedTransaction>| {
            reply.warnings.iter().map(|w| w.kind).collect::<Vec<_>>()
        };
        assert_eq!(
            first.value.transaction.reconciliation,
            Reconciliation::Reconciled
        );
        assert_eq!(first.value.created_tags, ["new:leg", "new:whole"]);
        assert_eq!(
            kinds(&first),
            [WarningKind::TagCreated, WarningKind::TagCreated]
        );
        assert_eq!(second.value.created_tags, Vec::<String>::new());
        assert_eq!(kinds(&second), [WarningKind::MetadataMismatch]);
    }
}
