//! Command handlers for report definitions and the reports they run.

use std::collections::HashMap;
use std::collections::HashSet;
use std::sync::Arc;

use bc_api::BcError;
use bc_api::Reply;
use bc_api::Warning;
use bc_api::WarningKind;
use bc_core::ReportConfig;
use bc_core::Reporter;
use bc_core::ReporterError;
use bc_core::api::ReportDocumentExt as _;
use bc_core::report_plugin::Item;
use bc_core::report_plugin::LedgerReader;
use bc_core::report_plugin::LedgerSettings;
use bc_core::report_plugin::ParamValue;
use bc_core::report_plugin::check_params;
use bc_core::report_plugin::transaction_ids;
use bc_core::report_plugin::validate_document;
use bc_models::CommodityCode;
use bc_models::Transaction;
use bc_models::TransactionId;
use jiff::civil::Date;
use tokio::runtime::Handle as Runtime;

use super::accounts::DisplayContext;
use crate::AppState;
use crate::Handle;

// MARK: Definitions

/// Lists every report definition by name, with whether its reporter is loaded.
///
/// # Errors
///
/// Returns [`BcError`] if the definitions cannot be read.
impl Handle<bc_api::commands::ListReportDefinitions> for AppState {
    async fn handle(
        &self,
        _args: bc_api::commands::NoArgs,
    ) -> Result<Reply<Vec<bc_api::ReportDefinitionInfo>>, BcError> {
        let stored = self.report_definitions.list_all().await?;
        Ok(Reply::new(
            stored
                .into_iter()
                .map(|definition| {
                    bc_api::ReportDefinitionInfo::builder()
                        .id(definition.id.to_string())
                        .installed(
                            self.reporters
                                .names()
                                .any(|name| name == definition.reporter),
                        )
                        .name(definition.name)
                        .reporter(definition.reporter)
                        .created_at(definition.created_at)
                        .build()
                })
                .collect(),
        ))
    }
}

/// Saves a definition, warning when its reporter is not loaded.
///
/// # Errors
///
/// Returns [`BcError::Validation`] if the name is malformed or taken, the
/// config is not an object or the reporter refuses it, or
/// [`BcError::Internal`] if the reporter or the database fails.
impl Handle<bc_api::commands::CreateReportDefinition> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::CreateReportDefinitionArgs,
    ) -> Result<Reply<bc_api::ReportDefinitionDetail>, BcError> {
        let bc_api::commands::CreateReportDefinitionArgs {
            name,
            reporter,
            config,
        } = args;
        let checked = object_config(&name, config)?;
        let warning = self.check_definition(&name, &reporter, &checked).await?;
        self.report_definitions
            .create(&name, &reporter, checked)
            .await?;
        let created = self.report_definitions.find_by_name(&name).await?;
        Ok(Reply::with_warnings(created.into(), warning))
    }
}

/// Gets one definition with its config.
///
/// # Errors
///
/// Returns [`BcError::NotFound`] if no definition has the name, or
/// [`BcError::Internal`] on a database failure.
impl Handle<bc_api::commands::GetReportDefinition> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::ReportNameArgs,
    ) -> Result<Reply<bc_api::ReportDefinitionDetail>, BcError> {
        let stored = self.report_definitions.find_by_name(&args.name).await?;
        Ok(Reply::new(stored.into()))
    }
}

/// Changes the given fields of a definition.
///
/// The reporter and config that result are checked as on creation when either
/// differs from the stored one.
///
/// # Errors
///
/// Returns [`BcError::NotFound`] if no definition has the name,
/// [`BcError::Validation`] if the new name is malformed or taken, the config is
/// not an object or the reporter refuses it, or [`BcError::Internal`] if the
/// reporter or the database fails.
impl Handle<bc_api::commands::UpdateReportDefinition> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::UpdateReportDefinitionArgs,
    ) -> Result<Reply<bc_api::ReportDefinitionDetail>, BcError> {
        let bc_api::commands::UpdateReportDefinitionArgs {
            name,
            new_name,
            reporter,
            config,
        } = args;
        let stored = self.report_definitions.find_by_name(&name).await?;
        let replacement = config
            .map(|value| object_config(&name, value))
            .transpose()?;
        let next_reporter = reporter.as_deref().unwrap_or(&stored.reporter);
        let next_config = replacement.as_ref().unwrap_or(&stored.config);
        let warning = if next_reporter == stored.reporter && *next_config == stored.config {
            None
        } else {
            self.check_definition(&name, next_reporter, next_config)
                .await?
        };
        let updated = self
            .report_definitions
            .update(
                &stored.id,
                new_name.as_deref(),
                reporter.as_deref(),
                replacement.as_ref(),
            )
            .await?;
        Ok(Reply::with_warnings(updated.into(), warning))
    }
}

/// Deletes a definition.
///
/// # Errors
///
/// Returns [`BcError::NotFound`] if no definition has the name, or
/// [`BcError::Internal`] on a database failure.
impl Handle<bc_api::commands::DeleteReportDefinition> for AppState {
    async fn handle(&self, args: bc_api::commands::ReportNameArgs) -> Result<Reply<()>, BcError> {
        let stored = self.report_definitions.find_by_name(&args.name).await?;
        self.report_definitions.delete(&stored.id).await?;
        Ok(Reply::new(()))
    }
}

// MARK: Runs

/// Asks a definition's reporter what the report is and takes.
///
/// # Errors
///
/// Returns [`BcError::NotFound`] if no definition has the name or its reporter
/// is not loaded, [`BcError::Validation`] if the reporter refuses the config,
/// or [`BcError::Internal`] if it fails.
impl Handle<bc_api::commands::DescribeReport> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::ReportNameArgs,
    ) -> Result<Reply<bc_api::ReportInfo>, BcError> {
        let definition = self.report_definitions.find_by_name(&args.name).await?;
        let reporter = self.reporter(&definition.reporter)?;
        let ledger = Arc::new(self.ledger_reader()?);
        let info = call_plugin(reporter, move |plugin| {
            plugin.describe(ledger, &definition.config)
        })
        .await?;
        Ok(Reply::new(info.into()))
    }
}

/// Runs a definition's report and fills in the transactions it names.
///
/// # Errors
///
/// Returns [`BcError::NotFound`] if no definition has the name or its reporter
/// is not loaded, [`BcError::Validation`] if a parameter is not one the
/// reporter takes or it refuses the config, or [`BcError::Internal`] if it
/// fails or returns an unusable document.
impl Handle<bc_api::commands::RunReport> for AppState {
    async fn handle(
        &self,
        args: bc_api::commands::RunReportArgs,
    ) -> Result<Reply<bc_api::ReportDocument>, BcError> {
        let bc_api::commands::RunReportArgs { name, params } = args;
        let definition = self.report_definitions.find_by_name(&name).await?;
        let reporter = self.reporter(&definition.reporter)?;
        let ledger = Arc::new(self.ledger_reader()?);
        let given: Vec<(String, ParamValue)> = params
            .into_iter()
            .map(|param| (param.key, param.value.into()))
            .collect();

        let config = definition.config;
        let document = call_plugin(reporter, move |plugin| {
            let info = plugin.describe(Arc::<LedgerReader>::clone(&ledger), &config)?;
            let checked = check_params(&info.params, given)?;
            plugin.run(ledger, &config, &checked)
        })
        .await?;

        let plugin = definition.reporter;
        let found: HashMap<TransactionId, Transaction> = self
            .transactions
            .find_many(&transaction_ids(&document))
            .await?
            .into_iter()
            .map(|transaction| (transaction.id().clone(), transaction))
            .collect();
        let known: HashSet<TransactionId> = found.keys().cloned().collect();
        validate_document(&plugin, &document, &known).map_err(|e| reporter_error(&plugin, &e))?;

        let display = DisplayContext::load(self).await?;
        let to_api = display.transaction_converter();
        let hydrated = bc_api::ReportDocument::from_document(document, |item| {
            hydrate(item, &found, &to_api)
                .map_err(|problem| BcError::Internal(format!("plugin `{plugin}`: {problem}")))
        })?;
        Ok(Reply::new(hydrated))
    }
}

/// Converts an item, with the whole transaction it names.
///
/// # Arguments
///
/// * `item` - The item, as the plugin returned it.
/// * `found` - The document's transactions, by ID.
/// * `to_api` - Converts a transaction for display.
///
/// # Returns
///
/// The item for the reply.
///
/// # Errors
///
/// Returns the problem when the ledger does not hold the transaction, or the
/// transaction does not hold one of the item's postings.
fn hydrate(
    item: Item,
    found: &HashMap<TransactionId, Transaction>,
    to_api: impl Fn(&Transaction) -> bc_api::Transaction,
) -> Result<bc_api::ReportItem, String> {
    let id = &item.transaction;
    let transaction = found
        .get(id)
        .ok_or_else(|| format!("transaction `{id}` is not in the ledger"))?;
    if let Some(stray) = item
        .postings
        .iter()
        .find(|&named| transaction.postings().iter().all(|held| held.id() != named))
    {
        return Err(format!("posting `{stray}` is not in transaction `{id}`"));
    }
    Ok(bc_api::ReportItem::builder()
        .transaction(to_api(transaction))
        .postings(item.postings.iter().map(ToString::to_string).collect())
        .maybe_amount(item.amount.as_ref().map(Into::into))
        .maybe_note(item.note)
        .build())
}

// MARK: Plugin calls

impl AppState {
    /// Finds a loaded reporter.
    ///
    /// # Arguments
    ///
    /// * `name` - The reporter's name.
    ///
    /// # Returns
    ///
    /// The reporter.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::NotFound`] if it is not loaded.
    fn reporter(&self, name: &str) -> Result<Arc<dyn Reporter>, BcError> {
        self.reporters
            .get(name)
            .ok_or_else(|| BcError::NotFound(format!("a loaded reporter named '{name}'")))
    }

    /// Builds the ledger access a report plugin reads through.
    ///
    /// # Returns
    ///
    /// A reader to call from a blocking thread only.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Internal`] if the fortnightly anchor is not a date.
    fn ledger_reader(&self) -> Result<LedgerReader, BcError> {
        let anchor = self
            .settings
            .fortnightly_anchor
            .as_deref()
            .map(str::parse::<Date>)
            .transpose()
            .map_err(|e| BcError::Internal(format!("fortnightly anchor: {e}")))?;
        let settings = LedgerSettings::builder()
            .today((self.today)())
            .display_commodity(CommodityCode::new(&self.settings.display_commodity))
            .financial_year_start_month(self.settings.financial_year_start_month)
            .financial_year_start_day(self.settings.financial_year_start_day)
            .maybe_fortnightly_anchor(anchor)
            .build();
        Ok(LedgerReader::new(
            Runtime::current(),
            self.transactions.clone(),
            self.accounts.clone(),
            self.tags.clone(),
            self.balance_engine.clone(),
            settings,
        ))
    }

    /// Checks a definition's config with its reporter, if that is loaded.
    ///
    /// # Arguments
    ///
    /// * `name` - The definition's name, for the error.
    /// * `reporter` - The name of its reporter.
    /// * `config` - Its config.
    ///
    /// # Returns
    ///
    /// A warning if the reporter is not loaded.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Validation`] if the reporter refuses the config, or
    /// [`BcError::Internal`] if it fails.
    async fn check_definition(
        &self,
        name: &str,
        reporter: &str,
        config: &ReportConfig,
    ) -> Result<Option<Warning>, BcError> {
        let Some(plugin) = self.reporters.get(reporter) else {
            let installed: Vec<&str> = self.reporters.names().collect();
            let list = if installed.is_empty() {
                "none".to_owned()
            } else {
                installed.join(", ")
            };
            return Ok(Some(Warning::new(
                WarningKind::ReporterNotInstalled,
                None,
                format!("no installed report plugin named '{reporter}' (installed: {list})"),
            )));
        };
        let checked = config.clone();
        call_plugin(plugin, move |loaded| loaded.validate(&checked))
            .await
            .map_err(|error| {
                if let BcError::Validation(message) = error {
                    BcError::Validation(format!("report definition '{name}': {message}"))
                } else {
                    error
                }
            })?;
        Ok(None)
    }
}

/// Calls a reporter on a blocking thread. A call can block for its whole time
/// limit, and it reads the ledger by blocking on the runtime.
///
/// # Arguments
///
/// * `reporter` - The reporter.
/// * `call` - What to ask of it.
///
/// # Returns
///
/// What `call` returns.
///
/// # Errors
///
/// Returns the error of `call` as [`reporter_error`] converts it, or
/// [`BcError::Internal`] if `call` panics.
async fn call_plugin<T, F>(reporter: Arc<dyn Reporter>, call: F) -> Result<T, BcError>
where
    T: Send + 'static,
    F: FnOnce(&dyn Reporter) -> Result<T, ReporterError> + Send + 'static,
{
    let name = reporter.name().to_owned();
    match tokio::task::spawn_blocking(move || call(reporter.as_ref())).await {
        Ok(outcome) => outcome.map_err(|e| reporter_error(&name, &e)),
        Err(failure) => Err(BcError::Internal(format!("plugin `{name}`: {failure}"))),
    }
}

/// Converts a reporter's error, naming the plugin once.
///
/// # Arguments
///
/// * `plugin` - The plugin's name.
/// * `error` - The error.
///
/// # Returns
///
/// [`BcError::Validation`] for what the caller can correct, and
/// [`BcError::Internal`] otherwise.
fn reporter_error(plugin: &str, error: &ReporterError) -> BcError {
    match error {
        ReporterError::InvalidConfig(_) | ReporterError::InvalidParam(_) => {
            BcError::Validation(format!("plugin `{plugin}`: {error}"))
        }
        ReporterError::Ledger(_) => BcError::Internal(format!("plugin `{plugin}`: {error}")),
        // These messages already name the plugin.
        ReporterError::Plugin(_) | ReporterError::Limit(_) | _ => {
            BcError::Internal(error.to_string())
        }
    }
}

/// Wraps a config for storage once it is an object.
///
/// # Arguments
///
/// * `definition` - The definition's name, for the error.
/// * `config` - The configuration as sent.
///
/// # Returns
///
/// The config.
///
/// # Errors
///
/// Returns [`BcError::Validation`], which never quotes the config.
fn object_config(definition: &str, config: serde_json::Value) -> Result<ReportConfig, BcError> {
    if config.is_object() {
        return Ok(ReportConfig::from_value(config));
    }
    Err(BcError::Validation(format!(
        "the config for report definition '{definition}' must be a JSON object"
    )))
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use core::sync::atomic::AtomicUsize;
    use core::sync::atomic::Ordering;

    use bc_api::commands;
    use bc_core::AccountPath;
    use bc_core::PathSpec;
    use bc_core::ReportLedger;
    use bc_core::report_plugin::Block;
    use bc_core::report_plugin::ChoiceOption;
    use bc_core::report_plugin::Document;
    use bc_core::report_plugin::Group;
    use bc_core::report_plugin::Info;
    use bc_core::report_plugin::LedgerTransaction;
    use bc_core::report_plugin::ParamKind;
    use bc_core::report_plugin::ParamSpec;
    use bc_core::report_plugin::Section;
    use bc_core::report_plugin::TransactionGroups;
    use bc_models::AccountId;
    use bc_models::Amount;
    use bc_models::PostingId;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal_macros::dec;
    use serde::de::DeserializeOwned;
    use serde_json::Value;
    use serde_json::json;
    use tempfile::TempDir;

    use super::*;

    /// What a [`Stub`]'s run makes of the card's transactions.
    type Answer = fn(&[LedgerTransaction]) -> Result<Document, ReporterError>;

    /// A reporter that takes a required `owner` and lists the card's
    /// transactions. It refuses a config holding `refuse`.
    struct Stub {
        /// How many times `run` was called.
        runs: Arc<AtomicUsize>,
        /// Builds the document.
        answer: Answer,
    }

    impl Reporter for Stub {
        fn name(&self) -> &'static str {
            "stub"
        }

        fn validate(&self, config: &ReportConfig) -> Result<(), ReporterError> {
            if config.as_value().get("refuse").is_some() {
                return Err(ReporterError::InvalidConfig("`refuse` is set".to_owned()));
            }
            Ok(())
        }

        fn describe(
            &self,
            ledger: Arc<dyn ReportLedger>,
            _config: &ReportConfig,
        ) -> Result<Info, ReporterError> {
            let choice = |value: &str| ChoiceOption::builder().value(value).label(value).build();
            let accounts = ledger
                .accounts()
                .map_err(|e| ReporterError::Ledger(e.to_string()))?;
            let today = ledger.settings().today;
            Ok(Info::builder()
                .title("Card split")
                .description(format!("{} accounts on {today}", accounts.len()))
                .params(vec![
                    ParamSpec::builder()
                        .key("owner")
                        .label("Owner")
                        .required(true)
                        .kind(ParamKind::Choice(vec![choice("alex"), choice("sam")]))
                        .build(),
                ])
                .build())
        }

        fn run(
            &self,
            ledger: Arc<dyn ReportLedger>,
            _config: &ReportConfig,
            _params: &[(String, ParamValue)],
        ) -> Result<Document, ReporterError> {
            self.runs.fetch_add(1, Ordering::SeqCst);
            let found = ledger
                .transactions("account:=Liabilities:Card")
                .map_err(|e| ReporterError::Ledger(e.to_string()))?;
            (self.answer)(&found)
        }
    }

    /// A document of one group holding `items`.
    fn group_of(items: Vec<Item>) -> Document {
        let group = Group::builder()
            .key("alex")
            .label("Alex")
            .items(items)
            .build();
        let block = Block::Transactions(TransactionGroups::builder().groups(vec![group]).build());
        Document::builder()
            .title("Card split")
            .sections(vec![Section::builder().blocks(vec![block]).build()])
            .build()
    }

    /// Lists each transaction with its card posting, half its amount and a note.
    #[expect(
        clippy::unnecessary_wraps,
        reason = "an `Answer`, which a report can also fail"
    )]
    fn card_postings(found: &[LedgerTransaction]) -> Result<Document, ReporterError> {
        Ok(group_of(
            found
                .iter()
                .map(|transaction| {
                    Item::builder()
                        .transaction(transaction.id.clone())
                        .postings(transaction.matched_postings.clone())
                        .amount(Amount::new(dec!(27.50), "AUD"))
                        .note("Half each")
                        .build()
                })
                .collect(),
        ))
    }

    /// Creates the account at `path`, whose root names its type.
    async fn account(state: &AppState, path: &str) -> AccountId {
        let spec = PathSpec::builder()
            .path(AccountPath::parse(path).expect("path"))
            .build();
        state.accounts.create_path(&spec).await.expect("account")
    }

    /// A state with the stub loaded, and the ids of the one purchase it holds.
    struct Fixture {
        /// Holds the database.
        _dir: TempDir,
        /// The open state, whose date is 20 July 2026.
        state: AppState,
        /// The stub's run counter.
        runs: Arc<AtomicUsize>,
        /// The purchase.
        haircut: TransactionId,
        /// Its card posting.
        card_leg: PostingId,
    }

    /// Opens a state over a ledger of one haircut paid by card.
    async fn open(answer: Answer) -> Fixture {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut settings = bc_config::Settings::default();
        settings.set_db_path(dir.path().join("ledger.db"));
        settings.set_backup_dir(dir.path().join("backups"));
        let runs = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&runs);
        let mut state = AppState::open_with_reporters(&settings, move |registry| {
            registry.register(Arc::new(Stub {
                runs: counter,
                answer,
            }));
        })
        .await
        .expect("open");
        state.today = || date(2026, 7, 20);

        let card = account(&state, "Liabilities:Card").await;
        let food = account(&state, "Expenses:Grooming").await;
        let (haircut, card_leg) = (TransactionId::new(), PostingId::new());
        let leg = |id: PostingId, account: AccountId, value| {
            bc_models::Posting::builder()
                .id(id)
                .account_id(account)
                .amount(Amount::new(value, "AUD"))
                .build()
        };
        let transaction = bc_models::Transaction::builder()
            .id(haircut.clone())
            .date(date(2026, 7, 15))
            .description("haircut")
            .postings(vec![
                leg(card_leg.clone(), card, dec!(-55.00)),
                leg(PostingId::new(), food, dec!(55.00)),
            ])
            .reconciliation(bc_models::Reconciliation::Reconciled)
            .created_at(jiff::Timestamp::UNIX_EPOCH)
            .build();
        state
            .transactions
            .create(transaction)
            .await
            .expect("create transaction");
        Fixture {
            _dir: dir,
            state,
            runs,
            haircut,
            card_leg,
        }
    }

    /// Dispatches `C` and decodes its reply.
    async fn reply<C>(state: &AppState, args: Value) -> Result<Reply<C::Output>, BcError>
    where
        C: bc_api::Command,
        C::Output: DeserializeOwned,
    {
        let out = crate::dispatch(state, C::NAME, args).await?;
        Ok(serde_json::from_value(out).expect("decode"))
    }

    /// Saves the definition `card` over `reporter`.
    async fn define(
        state: &AppState,
        reporter: &str,
        config: Value,
    ) -> Result<Reply<bc_api::ReportDefinitionDetail>, BcError> {
        reply::<commands::CreateReportDefinition>(
            state,
            json!({ "name": "card", "reporter": reporter, "config": config }),
        )
        .await
    }

    /// Runs the definition `card` for `owner`.
    async fn run(state: &AppState, owner: &str) -> Result<bc_api::ReportDocument, BcError> {
        reply::<commands::RunReport>(
            state,
            json!({
                "name": "card",
                "params": [{ "key": "owner", "value": { "choice": owner } }],
            }),
        )
        .await
        .map(|reply| reply.value)
    }

    /// The one item of the document [`group_of`] builds.
    fn sole_item(document: &bc_api::ReportDocument) -> &bc_api::ReportItem {
        let [section] = document.sections.as_slice() else {
            panic!("one section: {document:?}");
        };
        let [bc_api::ReportBlock::Transactions(transactions)] = section.blocks.as_slice() else {
            panic!("one block of transactions: {document:?}");
        };
        let [group] = transactions.groups.as_slice() else {
            panic!("one group: {document:?}");
        };
        let [item] = group.items.as_slice() else {
            panic!("one item: {document:?}");
        };
        item
    }

    #[tokio::test]
    async fn run_report_hydrates_the_transactions_it_names() {
        let fixture = open(card_postings).await;
        define(&fixture.state, "stub", json!({}))
            .await
            .expect("define");

        let document = run(&fixture.state, "alex").await.expect("run");

        let item = sole_item(&document);
        assert_eq!(item.transaction.id, fixture.haircut.to_string());
        assert_eq!(item.transaction.description, "haircut");
        assert_eq!(item.postings, [fixture.card_leg.to_string()]);
        assert_eq!(item.amount, Some(bc_api::Amount::new(dec!(27.50), "AUD")));
        assert_eq!(item.note.as_deref(), Some("Half each"));
    }

    #[tokio::test]
    async fn run_report_refuses_a_value_outside_the_choices() {
        let fixture = open(card_postings).await;
        define(&fixture.state, "stub", json!({}))
            .await
            .expect("define");

        let refused = run(&fixture.state, "robin").await;

        assert!(
            matches!(&refused, Err(BcError::Validation(why)) if why.contains("owner")),
            "{refused:?}"
        );
        assert_eq!(fixture.runs.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn run_report_with_an_unknown_id_is_an_internal_error() {
        let missing = "transaction_01h455vb4pex5vsknk084sn02q";
        let fixture = open(|_| {
            let id = "transaction_01h455vb4pex5vsknk084sn02q"
                .parse()
                .expect("a valid id");
            Ok(group_of(vec![Item::builder().transaction(id).build()]))
        })
        .await;
        define(&fixture.state, "stub", json!({}))
            .await
            .expect("define");

        assert_eq!(
            run(&fixture.state, "alex").await,
            Err(BcError::Internal(format!(
                "plugin `stub`: transaction `{missing}` is not in the ledger"
            )))
        );
    }

    #[tokio::test]
    async fn run_report_with_a_posting_of_another_transaction_is_an_internal_error() {
        let posting = "posting_01h455vb4pex5vsknk084sn02q";
        let fixture = open(|found| {
            let id = "posting_01h455vb4pex5vsknk084sn02q"
                .parse()
                .expect("a valid id");
            let haircut = found.first().expect("the haircut");
            let item = Item::builder()
                .transaction(haircut.id.clone())
                .postings(vec![id])
                .build();
            Ok(group_of(vec![item]))
        })
        .await;
        define(&fixture.state, "stub", json!({}))
            .await
            .expect("define");

        assert_eq!(
            run(&fixture.state, "alex").await,
            Err(BcError::Internal(format!(
                "plugin `stub`: posting `{posting}` is not in transaction `{}`",
                fixture.haircut
            )))
        );
    }

    #[rstest]
    #[case::config(
        |_: &[LedgerTransaction]| Err(ReporterError::InvalidConfig("no card".to_owned())),
        BcError::Validation("plugin `stub`: invalid report configuration: no card".to_owned())
    )]
    #[case::param(
        |_: &[LedgerTransaction]| Err(ReporterError::InvalidParam("owner: no card".to_owned())),
        BcError::Validation("plugin `stub`: invalid parameter: owner: no card".to_owned())
    )]
    #[case::ledger(
        |_: &[LedgerTransaction]| Err(ReporterError::Ledger("database is locked".to_owned())),
        BcError::Internal("plugin `stub`: ledger: database is locked".to_owned())
    )]
    #[case::plugin(
        |_: &[LedgerTransaction]| Err(ReporterError::Plugin("plugin `stub`: trapped".to_owned())),
        BcError::Internal("plugin `stub`: trapped".to_owned())
    )]
    #[case::limit(
        |_: &[LedgerTransaction]| Err(ReporterError::Limit("plugin `stub` ran for 10 s".to_owned())),
        BcError::Internal("plugin `stub` ran for 10 s".to_owned())
    )]
    #[tokio::test]
    async fn a_failed_run_names_the_plugin_once(#[case] answer: Answer, #[case] expected: BcError) {
        let fixture = open(answer).await;
        define(&fixture.state, "stub", json!({}))
            .await
            .expect("define");

        assert_eq!(run(&fixture.state, "alex").await, Err(expected));
    }

    #[tokio::test]
    async fn a_panic_in_a_report_is_an_internal_error() {
        let fixture = open(|_| panic!("out of cards")).await;
        define(&fixture.state, "stub", json!({}))
            .await
            .expect("define");

        let failed = run(&fixture.state, "alex").await;

        assert!(
            matches!(&failed, Err(BcError::Internal(why)) if why.starts_with("plugin `stub`: ")),
            "{failed:?}"
        );
    }

    #[tokio::test]
    async fn describe_report_reads_the_ledger_on_the_states_date() {
        let fixture = open(card_postings).await;
        define(&fixture.state, "stub", json!({}))
            .await
            .expect("define");

        let info = reply::<commands::DescribeReport>(&fixture.state, json!({ "name": "card" }))
            .await
            .expect("describe")
            .value;

        assert_eq!(info.description, "4 accounts on 2026-07-20");
        assert_eq!(info.params.len(), 1);
    }

    /// The warning about the reporter `absent`.
    fn absent_warning() -> Warning {
        Warning::new(
            WarningKind::ReporterNotInstalled,
            None,
            "no installed report plugin named 'absent' (installed: stub)",
        )
    }

    #[tokio::test]
    async fn a_definition_of_a_missing_reporter_saves_with_a_warning_and_refuses_to_run() {
        let fixture = open(card_postings).await;
        let state = &fixture.state;

        let created = define(state, "absent", json!({})).await.expect("create");
        reply::<commands::CreateReportDefinition>(
            state,
            json!({ "name": "allowance", "reporter": "stub", "config": {} }),
        )
        .await
        .expect("create beside it");
        let listed = reply::<commands::ListReportDefinitions>(state, json!({}))
            .await
            .expect("list")
            .value;
        let refused = run(state, "alex").await;
        let renamed = reply::<commands::UpdateReportDefinition>(
            state,
            json!({ "name": "card", "new_name": "split" }),
        )
        .await
        .expect("rename");

        assert_eq!(created.warnings, [absent_warning()]);
        let installed: Vec<_> = listed.iter().map(|d| (&*d.name, d.installed)).collect();
        assert_eq!(installed, [("allowance", true), ("card", false)]);
        assert_eq!(
            refused,
            Err(BcError::NotFound(
                "a loaded reporter named 'absent'".to_owned()
            ))
        );
        assert_eq!(renamed.value.name, "split");
        assert_eq!(renamed.warnings, []);
    }

    #[tokio::test]
    async fn an_update_to_a_missing_reporter_saves_with_a_warning() {
        let fixture = open(card_postings).await;
        let state = &fixture.state;
        define(state, "stub", json!({})).await.expect("define");

        let moved = reply::<commands::UpdateReportDefinition>(
            state,
            json!({ "name": "card", "reporter": "absent" }),
        )
        .await
        .expect("update");

        assert_eq!(moved.value.reporter, "absent");
        assert_eq!(moved.warnings, [absent_warning()]);
    }

    #[tokio::test]
    async fn a_refused_config_leaves_the_stored_one() {
        let fixture = open(card_postings).await;
        let state = &fixture.state;
        define(state, "stub", json!({})).await.expect("define");

        let refused = reply::<commands::UpdateReportDefinition>(
            state,
            json!({ "name": "card", "config": { "refuse": true } }),
        )
        .await;

        assert!(
            matches!(&refused, Err(BcError::Validation(why)) if why.contains("`refuse` is set")),
            "{refused:?}"
        );
        let stored = reply::<commands::GetReportDefinition>(state, json!({ "name": "card" }))
            .await
            .expect("get")
            .value;
        assert_eq!(stored.config, json!({}));
    }

    #[tokio::test]
    async fn a_config_the_reporter_refuses_is_a_validation_error() {
        let fixture = open(card_postings).await;
        let state = &fixture.state;
        let refusal = BcError::Validation(
            "report definition 'card': plugin `stub`: \
             invalid report configuration: `refuse` is set"
                .to_owned(),
        );

        let created = define(state, "stub", json!({ "refuse": true })).await;
        assert_eq!(created, Err(refusal.clone()));
        // The stored config is checked too, once the reporter that refuses it
        // is the definition's.
        define(state, "absent", json!({ "refuse": true }))
            .await
            .expect("no reporter checks it");
        let moved = reply::<commands::UpdateReportDefinition>(
            state,
            json!({ "name": "card", "reporter": "stub" }),
        )
        .await;

        assert_eq!(moved, Err(refusal));
        let stored = reply::<commands::GetReportDefinition>(state, json!({ "name": "card" }))
            .await
            .expect("get")
            .value;
        assert_eq!(stored.reporter, "absent");
    }

    #[rstest]
    #[case::null(json!(null))]
    #[case::list(json!(["card"]))]
    #[tokio::test]
    async fn a_config_that_is_not_an_object_is_refused(#[case] config: Value) {
        let fixture = open(card_postings).await;

        assert_eq!(
            define(&fixture.state, "absent", config).await,
            Err(BcError::Validation(
                "the config for report definition 'card' must be a JSON object".to_owned()
            ))
        );
    }

    #[tokio::test]
    async fn create_get_update_delete_round_trip() {
        let fixture = open(card_postings).await;
        let state = &fixture.state;
        let get =
            |name: &str| reply::<commands::GetReportDefinition>(state, json!({ "name": name }));

        let created = define(state, "stub", json!({ "card": "Liabilities:Card" }))
            .await
            .expect("create");
        assert_eq!(created.warnings, []);
        assert_eq!(get("card").await.expect("get").value, created.value);

        let updated = reply::<commands::UpdateReportDefinition>(
            state,
            json!({ "name": "card", "new_name": "split", "config": { "card": "Liabilities:Other" } }),
        )
        .await
        .expect("update")
        .value;
        assert_eq!(updated.id, created.value.id);
        assert_eq!(updated.reporter, "stub");
        assert_eq!(updated.config, json!({ "card": "Liabilities:Other" }));
        assert_eq!(get("split").await.expect("get").value, updated);

        let delete =
            || reply::<commands::DeleteReportDefinition>(state, json!({ "name": "split" }));
        delete().await.expect("delete");
        let missing = BcError::NotFound("report definition 'split'".to_owned());
        assert_eq!(delete().await, Err(missing.clone()));
        assert_eq!(get("split").await, Err(missing));
    }
}
