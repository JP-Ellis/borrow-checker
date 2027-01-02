//! A report plugin for the host's tests. Its config picks what a run does.

use std::thread;
use std::time::Duration;

use bc_sdk::Amount;
use bc_sdk::Date;
use bc_sdk::Decimal;
use bc_sdk::report::Align;
use bc_sdk::report::Block;
use bc_sdk::report::Cell;
use bc_sdk::report::Chart;
use bc_sdk::report::ChartKind;
use bc_sdk::report::Column;
use bc_sdk::report::Group;
use bc_sdk::report::Item;
use bc_sdk::report::Ledger;
use bc_sdk::report::Note;
use bc_sdk::report::ParamKind;
use bc_sdk::report::ParamSpec;
use bc_sdk::report::ParamValue;
use bc_sdk::report::Params;
use bc_sdk::report::Point;
use bc_sdk::report::Report;
use bc_sdk::report::ReportError;
use bc_sdk::report::ReportInfo;
use bc_sdk::report::Reporter;
use bc_sdk::report::Row;
use bc_sdk::report::Section;
use bc_sdk::report::Series;
use bc_sdk::report::Stat;
use bc_sdk::report::Table;
use bc_sdk::report::Tone;
use bc_sdk::report::Transaction;
use bc_sdk::report::TransactionGroups;
use serde::Deserialize;

/// The saved config.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    /// What a run does.
    mode: Mode,
}

/// What a run does.
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Mode {
    /// Reads everything the ledger offers and returns one block of each kind.
    All,
    /// Loops until the host stops it.
    Spin,
    /// Sleeps until the host stops it.
    Sleep,
    /// Takes memory until the host stops it.
    Bloat,
    /// Panics.
    Panic,
    /// Names a transaction the ledger cannot hold.
    BadId,
}

/// The reporter.
#[derive(Default)]
struct Fixture;

#[bc_sdk::reporter]
impl Reporter for Fixture {
    fn name(&self) -> &'static str {
        "fixture"
    }

    fn validate(&self, config: &str) -> Result<(), ReportError> {
        serde_json::from_str::<Config>(config)?;
        Ok(())
    }

    fn describe(&self, _ledger: &dyn Ledger, config: &str) -> Result<ReportInfo, ReportError> {
        self.validate(config)?;
        Ok(ReportInfo::builder()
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
                        from: Date::new(2026, 7, 1),
                        until: Date::new(2026, 8, 1),
                    })
                    .build(),
            ])
            .build())
    }

    fn run(
        &self,
        ledger: &dyn Ledger,
        config: &str,
        params: &Params,
    ) -> Result<Report, ReportError> {
        match serde_json::from_str::<Config>(config)?.mode {
            Mode::All => everything(ledger, params),
            Mode::Spin => loop {
                std::hint::spin_loop();
            },
            Mode::Sleep => loop {
                thread::sleep(Duration::from_secs(3600));
            },
            Mode::Bloat => {
                let mut held = Vec::new();
                loop {
                    held.push(std::hint::black_box(vec![1_u8; 1 << 20]));
                }
            }
            Mode::Panic => panic!("the fixture was told to panic"),
            Mode::BadId => Ok(Report::builder()
                .title("Bad id")
                .sections(vec![
                    Section::builder()
                        .blocks(vec![groups(
                            vec![Item::builder().transaction("transaction_missing").build()],
                            None,
                        )])
                        .build(),
                ])
                .build()),
        }
    }
}

/// Calls every ledger function and shows each answer.
fn everything(ledger: &dyn Ledger, params: &Params) -> Result<Report, ReportError> {
    let (from, until) = params.range("period")?;
    let settings = ledger.settings();
    let tags = ledger.tags()?;
    let accounts = ledger.accounts()?;
    let account = accounts
        .first()
        .ok_or_else(|| ReportError::Other("the ledger has no accounts".to_owned()))?;
    let balances = ledger.balances(&account.path, &[from.clone(), until.clone()], true)?;
    let transactions = ledger.transactions(&format!("account:=\"{}\"", account.path))?;

    let closing = balances.last().and_then(|balance| balance.amounts.first());
    let points = balances
        .iter()
        .filter_map(|balance| {
            let amount = balance.amounts.first()?;
            Some(
                Point::builder()
                    .x(Cell::Date(balance.date.clone()))
                    .y(amount.value)
                    .build(),
            )
        })
        .collect();

    Ok(Report::builder()
        .title(params.text("title")?)
        .subtitle("One block of each kind")
        .sections(vec![
            Section::builder()
                .title("Blocks")
                .collapsed(true)
                .blocks(vec![
                    Block::Stats(vec![
                        stat(
                            "Accounts",
                            Cell::Number(accounts.len().into()),
                            Tone::Neutral,
                        ),
                        stat("Share", Cell::Percent(Decimal::new(25, 2)), Tone::Good),
                        stat("Today", Cell::Date(settings.today), Tone::Warn),
                    ]),
                    Block::Table(
                        Table::builder()
                            .title("Cells")
                            .columns(vec![
                                Column::builder().label("Kind").build(),
                                Column::builder().label("Value").align(Align::End).build(),
                            ])
                            .rows(vec![
                                row("From", Cell::Date(from.clone())),
                                row("Until", Cell::Date(until.clone())),
                                row("Account", Cell::Account(account.path.clone())),
                                row("Tag", tags.first().cloned().map_or(Cell::Empty, Cell::Tag)),
                                row("Nothing", Cell::Empty),
                                Row::builder()
                                    .cells(vec![
                                        Cell::Text("Transactions".to_owned()),
                                        Cell::Number(transactions.len().into()),
                                    ])
                                    .tone(Tone::Bad)
                                    .target("matched")
                                    .build(),
                            ])
                            .footer(row(
                                "Closing",
                                closing.cloned().map_or(Cell::Empty, Cell::Amount),
                            ))
                            .build(),
                    ),
                    Block::Chart(
                        Chart::builder()
                            .title("Balances")
                            .kind(ChartKind::Line)
                            .series(vec![
                                Series::builder()
                                    .label(account.path.clone())
                                    .points(points)
                                    .build(),
                            ])
                            .unit(settings.display_commodity)
                            .build(),
                    ),
                    groups(
                        transactions.into_iter().map(item).collect(),
                        closing.cloned(),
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
        .build())
}

/// A headline figure.
fn stat(label: &str, value: Cell, tone: Tone) -> Stat {
    Stat::builder().label(label).value(value).tone(tone).build()
}

/// A plain row of a label and a value.
fn row(label: &str, value: Cell) -> Row {
    Row::builder()
        .cells(vec![Cell::Text(label.to_owned()), value])
        .build()
}

/// The matched legs of a transaction, counted at the first leg's amount.
fn item(transaction: Transaction) -> Item {
    Item::builder()
        .transaction(transaction.id)
        .postings(transaction.matched_postings)
        .maybe_amount(
            transaction
                .postings
                .into_iter()
                .next()
                .and_then(|posting| posting.amount),
        )
        .note(transaction.description)
        .build()
}

/// A block of one group, which a table row targets as `matched`.
fn groups(items: Vec<Item>, total: Option<Amount>) -> Block {
    Block::Transactions(
        TransactionGroups::builder()
            .title("Transactions")
            .groups(vec![
                Group::builder()
                    .key("matched")
                    .label("Matched transactions")
                    .maybe_total(total)
                    .items(items)
                    .build(),
            ])
            .build(),
    )
}
