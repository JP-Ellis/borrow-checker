//! Loads the report plugin `mise run build-plugins` stages in
//! `target/plugin-fixtures/` and runs it against a canned ledger.

#![expect(
    clippy::tests_outside_test_module,
    reason = "integration test file — tests/ directory is implicitly cfg(test)"
)]
#![expect(
    clippy::expect_used,
    reason = "a failed setup step of a test fails the test"
)]

use core::str::FromStr as _;
use core::time::Duration;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::thread;
use std::time::Instant;

use bc_core::ReportConfig;
use bc_core::ReportLedger;
use bc_core::ReportLedgerError;
use bc_core::Reporter as _;
use bc_core::ReporterError;
use bc_core::report_plugin::Align;
use bc_core::report_plugin::Block;
use bc_core::report_plugin::Cell;
use bc_core::report_plugin::Chart;
use bc_core::report_plugin::ChartKind;
use bc_core::report_plugin::Column;
use bc_core::report_plugin::DatedBalance;
use bc_core::report_plugin::Document;
use bc_core::report_plugin::Group;
use bc_core::report_plugin::Info;
use bc_core::report_plugin::Item;
use bc_core::report_plugin::LedgerAccount;
use bc_core::report_plugin::LedgerPosting;
use bc_core::report_plugin::LedgerSettings;
use bc_core::report_plugin::LedgerTransaction;
use bc_core::report_plugin::Note;
use bc_core::report_plugin::ParamKind;
use bc_core::report_plugin::ParamSpec;
use bc_core::report_plugin::ParamValue;
use bc_core::report_plugin::Point;
use bc_core::report_plugin::Row;
use bc_core::report_plugin::Section;
use bc_core::report_plugin::Series;
use bc_core::report_plugin::Stat;
use bc_core::report_plugin::Table;
use bc_core::report_plugin::Tone;
use bc_core::report_plugin::TransactionGroups;
use bc_models::AccountId;
use bc_models::AccountType;
use bc_models::Amount;
use bc_models::CommodityCode;
use bc_models::PostingId;
use bc_models::Reconciliation;
use bc_models::TransactionId;
use bc_plugins::PluginKind;
use bc_plugins::PluginRegistry;
use bc_plugins::PluginReporter;
use bc_plugins::query_metadata;
use jiff::civil::Date;
use jiff::civil::date;
use pretty_assertions::assert_eq;
use rust_decimal_macros::dec;
use serde_json::json;

// MARK: Plugins

/// A directory below `target/` that `mise run build-plugins` fills.
fn staged(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target")
        .join(name);
    assert!(
        dir.exists(),
        "{} does not exist. Please run `mise run build-plugins` first.",
        dir.display()
    );
    dir
}

fn fixture_dir() -> PathBuf {
    staged("plugin-fixtures")
}

fn fixture() -> Arc<PluginReporter> {
    let registry = PluginRegistry::load(&[fixture_dir()], None).expect("the registry loads");
    let reporter = registry.reporters().next().expect("the fixture loads");
    Arc::clone(reporter)
}

fn config(mode: &str) -> ReportConfig {
    ReportConfig::from_value(json!({ "mode": mode }))
}

/// Runs the fixture in `mode` against the canned ledger.
fn run(mode: &str) -> Result<Document, ReporterError> {
    fixture().run(Arc::new(CannedLedger::default()), &config(mode), &params())
}

// MARK: Ledger

/// A ledger with one answer per function, which logs what it is asked.
#[derive(Default)]
struct CannedLedger {
    /// Answers every query, in place of the canned transaction.
    query_error: Option<ReportLedgerError>,
    /// The calls, in order.
    log: Mutex<Vec<String>>,
}

impl CannedLedger {
    fn record(&self, call: String) {
        self.log.lock().expect("no call panicked").push(call);
    }
}

impl ReportLedger for CannedLedger {
    fn transactions(&self, query: &str) -> Result<Vec<LedgerTransaction>, ReportLedgerError> {
        self.record(format!("transactions {query}"));
        if let Some(error) = &self.query_error {
            return Err(error.clone());
        }
        let leg = |id, account: &str, value| {
            LedgerPosting::builder()
                .id(id)
                .account(account)
                .amount(Amount::new(value, "AUD"))
                .build()
        };
        Ok(vec![
            LedgerTransaction::builder()
                .id(transaction_id())
                .date(date(2026, 7, 15))
                .description("Haircut")
                .reconciliation(Reconciliation::Reconciled)
                .postings(vec![
                    leg(posting_id(), "Assets:Bank", dec!(-55.00)),
                    leg(PostingId::new(), "Expenses:Personal", dec!(55.00)),
                ])
                .matched_postings(vec![posting_id()])
                .build(),
        ])
    }

    fn accounts(&self) -> Result<Vec<LedgerAccount>, ReportLedgerError> {
        self.record("accounts".to_owned());
        Ok(vec![
            LedgerAccount::builder()
                .id(AccountId::new())
                .path("Assets:Bank")
                .account_type(AccountType::Asset)
                .build(),
        ])
    }

    fn balances(
        &self,
        account: &str,
        dates: &[Date],
        subtree: bool,
    ) -> Result<Vec<DatedBalance>, ReportLedgerError> {
        self.record(format!("balances {account} {dates:?} {subtree}"));
        Ok(dates
            .iter()
            .zip([dec!(100.00), dec!(45.00)])
            .map(|(day, value)| {
                DatedBalance::builder()
                    .date(*day)
                    .amounts(vec![Amount::new(value, "AUD")])
                    .build()
            })
            .collect())
    }

    fn tags(&self) -> Result<Vec<String>, ReportLedgerError> {
        self.record("tags".to_owned());
        Ok(vec!["person:alex".to_owned()])
    }

    fn settings(&self) -> LedgerSettings {
        self.record("settings".to_owned());
        LedgerSettings::builder()
            .today(date(2026, 8, 15))
            .display_commodity(CommodityCode::new("XTS"))
            .financial_year_start_month(7)
            .financial_year_start_day(1)
            .build()
    }
}

fn transaction_id() -> TransactionId {
    TransactionId::from_str("transaction_01h455vb4pex5vsknk084sn02q").expect("a valid id")
}

fn posting_id() -> PostingId {
    PostingId::from_str("posting_01h455vb4pex5vsknk084sn02r").expect("a valid id")
}

fn params() -> Vec<(String, ParamValue)> {
    vec![
        ("title".to_owned(), ParamValue::Text("Hello".to_owned())),
        (
            "period".to_owned(),
            ParamValue::Range {
                from: date(2026, 7, 3),
                until: date(2026, 8, 4),
            },
        ),
    ]
}

// MARK: Loading

#[test]
fn the_registry_loads_a_reporter_beside_the_importers() {
    let registry = PluginRegistry::load(&[staged("plugins"), fixture_dir()], None)
        .expect("the registry loads");
    let reporters: Vec<&str> = registry.reporters().map(|plugin| plugin.name()).collect();
    assert_eq!(reporters, ["statement-split", "fixture"]);
    assert!(
        registry
            .plugins()
            .any(|plugin| bc_core::Importer::name(plugin.as_ref()) == "csv")
    );
    let built = registry.build_reporter_registry();
    assert_eq!(
        built.names().collect::<Vec<_>>(),
        ["statement-split", "fixture"]
    );
}

#[test]
fn query_metadata_reports_the_kind() {
    let kind = |path: PathBuf| query_metadata(&path).expect("the plugin answers").kind;
    assert_eq!(
        kind(fixture_dir().join("fixture.wasm")),
        PluginKind::Reporter
    );
    assert_eq!(
        kind(staged("plugins").join("csv.wasm")),
        PluginKind::Importer
    );
}

// MARK: Calls

#[test]
fn validate_refuses_an_incoherent_config() {
    let fixture = fixture();
    assert_eq!(fixture.validate(&config("all")), Ok(()));
    assert!(matches!(
        fixture.validate(&config("nope")),
        Err(ReporterError::InvalidConfig(message)) if message.contains("`nope`")
    ));
}

/// The fixture's message quotes the unknown mode after 17 bytes of its own, so
/// the limit falls inside a character.
#[test]
fn a_long_message_from_the_plugin_is_cut() {
    let Err(ReporterError::InvalidConfig(message)) = fixture().validate(&config(&"é".repeat(5000)))
    else {
        panic!("the mode is unknown");
    };
    assert!(message.starts_with("unknown variant `é"), "{message}");
    assert!(message.ends_with("é…"), "{message}");
    assert_eq!(message.len(), 4095 + "…".len());
}

#[test]
fn describe_returns_the_declared_parameters() {
    let info = fixture().describe(Arc::new(CannedLedger::default()), &config("all"));
    assert_eq!(
        info,
        Ok(Info::builder()
            .title("Fixture report")
            .description("Shows one block of each kind.")
            .params(vec![
                ParamSpec::builder()
                    .key("title")
                    .label("Report title")
                    .required(true)
                    .kind(ParamKind::Text)
                    .default(ParamValue::Text("Untitled".to_owned()))
                    .build(),
                ParamSpec::builder()
                    .key("period")
                    .label("Balance dates")
                    .kind(ParamKind::Range)
                    .default(ParamValue::Range {
                        from: date(2026, 7, 1),
                        until: date(2026, 8, 1),
                    })
                    .build(),
            ])
            .build())
    );
}

/// What the fixture returns in mode `all` from a [`CannedLedger`].
fn expected_document() -> Document {
    let stat =
        |label: &str, value, tone| Stat::builder().label(label).value(value).tone(tone).build();
    let row = |label: &str, value| {
        Row::builder()
            .cells(vec![Cell::Text(label.to_owned()), value])
            .build()
    };
    let point = |day, y| Point::builder().x(Cell::Date(day)).y(y).build();
    Document::builder()
        .title("Hello")
        .subtitle("One block of each kind")
        .sections(vec![
            Section::builder()
                .title("Blocks")
                .collapsed(true)
                .blocks(vec![
                    Block::Stats(vec![
                        stat("Accounts", Cell::Number(dec!(1)), Tone::Neutral),
                        stat("Share", Cell::Percent(dec!(0.25)), Tone::Good),
                        stat("Today", Cell::Date(date(2026, 8, 15)), Tone::Warn),
                    ]),
                    Block::Table(
                        Table::builder()
                            .title("Cells")
                            .columns(vec![
                                Column::builder().label("Kind").build(),
                                Column::builder().label("Value").align(Align::End).build(),
                            ])
                            .rows(vec![
                                row("From", Cell::Date(date(2026, 7, 3))),
                                row("Until", Cell::Date(date(2026, 8, 4))),
                                row("Account", Cell::Account("Assets:Bank".to_owned())),
                                row("Tag", Cell::Tag("person:alex".to_owned())),
                                row("Nothing", Cell::Empty),
                                Row::builder()
                                    .cells(vec![
                                        Cell::Text("Transactions".to_owned()),
                                        Cell::Number(dec!(1)),
                                    ])
                                    .tone(Tone::Bad)
                                    .target("matched")
                                    .build(),
                            ])
                            .footer(row(
                                "Closing",
                                Cell::Amount(Amount::new(dec!(45.00), "AUD")),
                            ))
                            .build(),
                    ),
                    Block::Chart(
                        Chart::builder()
                            .title("Balances")
                            .kind(ChartKind::Line)
                            .series(vec![
                                Series::builder()
                                    .label("Assets:Bank")
                                    .points(vec![
                                        point(date(2026, 7, 3), dec!(100.00)),
                                        point(date(2026, 8, 4), dec!(45.00)),
                                    ])
                                    .build(),
                            ])
                            .unit(CommodityCode::new("XTS"))
                            .build(),
                    ),
                    Block::Transactions(
                        TransactionGroups::builder()
                            .title("Transactions")
                            .groups(vec![
                                Group::builder()
                                    .key("matched")
                                    .label("Matched transactions")
                                    .total(Amount::new(dec!(45.00), "AUD"))
                                    .items(vec![
                                        Item::builder()
                                            .transaction(transaction_id())
                                            .postings(vec![posting_id()])
                                            .amount(Amount::new(dec!(-55.00), "AUD"))
                                            .note("Haircut")
                                            .build(),
                                    ])
                                    .build(),
                            ])
                            .build(),
                    ),
                    Block::Note(
                        Note::builder()
                            .text("A note from the fixture.")
                            .tone(Tone::Warn)
                            .build(),
                    ),
                ])
                .build(),
        ])
        .warnings(vec!["A warning from the fixture.".to_owned()])
        .build()
}

#[test]
fn run_round_trips_every_block_kind() {
    let ledger = Arc::new(CannedLedger::default());
    let shared = Arc::<CannedLedger>::clone(&ledger);
    let document = fixture().run(shared, &config("all"), &params());
    assert_eq!(document, Ok(expected_document()));
    assert_eq!(
        *ledger.log.lock().expect("no call panicked"),
        [
            "settings",
            "tags",
            "accounts",
            "balances Assets:Bank [2026-07-03, 2026-08-04] true",
            "transactions account:=\"Assets:Bank\"",
        ]
    );
}

// MARK: Failures

#[test]
fn a_ledger_error_reaches_the_plugin_and_comes_back() {
    let ledger = CannedLedger {
        query_error: Some(ReportLedgerError::InvalidQuery("boom".to_owned())),
        ..CannedLedger::default()
    };
    assert_eq!(
        fixture().run(Arc::new(ledger), &config("all"), &params()),
        Err(ReporterError::Ledger("invalid query: boom".to_owned()))
    );
}

#[test]
fn an_id_the_ledger_cannot_hold_fails_the_run() {
    assert_eq!(
        run("bad-id"),
        Err(ReporterError::Plugin(
            "plugin `fixture`: transaction `transaction_missing` is not in the ledger".to_owned()
        ))
    );
}

#[test]
fn a_panicking_plugin_is_named_once() {
    let Err(ReporterError::Plugin(message)) = run("panic") else {
        panic!("a panic is the plugin's failure");
    };
    assert!(message.starts_with("plugin `fixture`: "), "{message}");
    assert_eq!(message.matches("fixture").count(), 1, "{message}");
}

#[test]
fn a_bloating_plugin_hits_the_memory_cap() {
    assert_eq!(
        run("bloat"),
        Err(ReporterError::Limit(
            "plugin `fixture` exceeded its memory limit".to_owned()
        ))
    );
}

/// The runs share one engine, so the clock of each also wakes the others.
#[test]
fn each_of_several_endless_runs_gets_its_full_time() {
    let reporter = fixture();
    thread::scope(|scope| {
        let runs = ["spin", "spin", "spin", "sleep"].map(|mode| {
            let shared = Arc::clone(&reporter);
            scope.spawn(move || {
                let started = Instant::now();
                let outcome =
                    shared.run(Arc::new(CannedLedger::default()), &config(mode), &params());
                (mode, outcome, started.elapsed())
            })
        });
        for run in runs {
            let (mode, outcome, elapsed) = run.join().expect("the run returns");
            assert_eq!(
                outcome,
                Err(ReporterError::Limit(
                    "plugin `fixture` exceeded its time limit".to_owned()
                )),
                "{mode}"
            );
            assert!(
                (Duration::from_secs(10)..Duration::from_secs(15)).contains(&elapsed),
                "{mode} ran for {elapsed:?}"
            );
        }
    });
}
