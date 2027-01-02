//! The split of a statement as a report document.

use std::cmp::Reverse;
use std::collections::HashMap;

use bc_sdk::Amount;
use bc_sdk::Date;
use bc_sdk::Decimal;
use bc_sdk::report::Align;
use bc_sdk::report::Block;
use bc_sdk::report::Cell;
use bc_sdk::report::Chart;
use bc_sdk::report::ChartKind;
use bc_sdk::report::ChoiceOption;
use bc_sdk::report::Column;
use bc_sdk::report::Group;
use bc_sdk::report::Item;
use bc_sdk::report::Note;
use bc_sdk::report::ParamKind;
use bc_sdk::report::ParamSpec;
use bc_sdk::report::ParamValue;
use bc_sdk::report::Point;
use bc_sdk::report::Report;
use bc_sdk::report::ReportInfo;
use bc_sdk::report::Row;
use bc_sdk::report::Section;
use bc_sdk::report::Series;
use bc_sdk::report::Stat;
use bc_sdk::report::Table;
use bc_sdk::report::Tone;
use bc_sdk::report::TransactionGroups;

use crate::calendar::Statement;
use crate::config::Config;
use crate::config::Owner;
use crate::config::PAYMENT;
use crate::config::RESERVED_PREFIX;
use crate::config::TOTAL;
use crate::placement::PlacedBy;
use crate::split::Attention;
use crate::split::History;
use crate::split::OwnerShare;
use crate::split::PaymentLine;
use crate::split::PurchaseLine;
use crate::split::StatementSplit;

/// The key of the parameter that picks a statement.
pub const STATEMENT: &str = "statement";

/// The choice that shows every statement.
pub const OVERVIEW: &str = "overview";

/// The cause given for [`StatementSplit::out_of_reach`].
const OUT_OF_REACH: &str = "on a statement outside the years 0000 to 9999, which no report shows";

/// What an unpaid statement with a debt to settle reads.
const NOT_YET_PAID: &str = "Not yet paid";

/// What an unpaid statement with no debt and no transaction to look at reads.
const NOTHING_TO_PAY: &str = "Nothing to pay";

/// The remark on a transaction that its own date placed.
const NO_PROCESSED_DATE: &str = "no usable processed date";

/// The short names of the months.
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

// MARK: Description

/// Describes the report and the statements it offers.
///
/// # Arguments
///
/// * `history` - The card's transactions.
/// * `config` - The config the history was built with.
/// * `today` - The host's date.
///
/// # Returns
///
/// The description, whose default is the latest statement that has closed.
pub fn info(history: &History, config: &Config, today: Date) -> ReportInfo {
    let statements = history.statements(today, config);
    let latest_first = || statements.iter().rev();
    let default = latest_first()
        .find(|statement| statement.close < today)
        .map_or_else(|| OVERVIEW.to_owned(), Statement::label);

    let option =
        |value: String, label: String| ChoiceOption::builder().value(value).label(label).build();
    let mut options = vec![option(OVERVIEW.to_owned(), "Overview".to_owned())];
    options.extend(latest_first().map(|statement| option(statement.label(), statement.label())));

    ReportInfo::builder()
        .title("Card split")
        .description("How each statement's payment divides between owners.")
        .params(vec![
            ParamSpec::builder()
                .key(STATEMENT)
                .label("Statement")
                .required(true)
                .kind(ParamKind::Choice(options))
                .default(ParamValue::Choice(default))
                .build(),
        ])
        .build()
}

// MARK: Owner tags

/// Says which owners' tags the ledger does not use, so that they can claim
/// nothing.
///
/// # Arguments
///
/// * `config` - The config that names the owners.
/// * `tags` - Every tag in the ledger.
///
/// # Returns
///
/// A warning per owner whose tag neither equals nor contains a tag of the
/// ledger.
pub fn unmatched_tags(config: &Config, tags: &[String]) -> Vec<String> {
    let matched: Vec<&Owner> = tags
        .iter()
        .filter_map(|tag| config.owner_of_tag(tag))
        .collect();
    config
        .owners
        .iter()
        .filter(|owner| !matched.contains(owner))
        .filter_map(|owner| {
            let tag = owner.tag.as_deref()?;
            Some(format!(
                "no tag in the ledger matches {tag}, the tag of {}",
                owner.label
            ))
        })
        .collect()
}

// MARK: One statement

/// Lays out the split of one statement.
///
/// # Arguments
///
/// * `split` - The split.
/// * `config` - The config the split was computed with.
/// * `commodity` - The commodity of every figure in the split.
///
/// # Returns
///
/// The document, whose group keys are distinct.
pub fn statement_report(split: &StatementSplit, config: &Config, commodity: &str) -> Report {
    let figures = Figures { split, commodity };
    let open = split.statement.open(config.close_day);
    let close = split.statement.close;
    let with_years = open.year != close.year;

    let mut blocks = vec![figures.stats()];
    blocks.extend(figures.chart());
    blocks.push(figures.table());
    let mut sections = vec![
        Section::builder().blocks(blocks).build(),
        figures.purchases(),
    ];
    if split.paid() {
        sections.push(figures.payment(config));
    }
    let causes = causes(split);
    if !causes.is_empty() {
        sections.push(figures.needs_attention(&causes));
    }

    Report::builder()
        .title(format!(
            "Card split: statement {} to {}",
            day_month(open, with_years),
            day_month(close, with_years)
        ))
        .subtitle(paid_on(split, with_years))
        .sections(sections)
        .warnings(warnings(split, &causes, commodity))
        .build()
}

/// A split with the commodity of its figures.
#[derive(Clone, Copy)]
struct Figures<'a> {
    split: &'a StatementSplit,
    commodity: &'a str,
}

impl Figures<'_> {
    /// A figure of the split.
    ///
    /// # Arguments
    ///
    /// * `value` - The figure.
    ///
    /// # Returns
    ///
    /// The figure in the split's commodity.
    fn amount(self, value: Decimal) -> Amount {
        Amount::new(value, self.commodity)
    }

    /// A figure of the split as a cell.
    ///
    /// # Arguments
    ///
    /// * `value` - The figure.
    ///
    /// # Returns
    ///
    /// The cell, which the host formats.
    fn money(self, value: Decimal) -> Cell {
        Cell::Amount(self.amount(value))
    }

    /// A figure that a statement only has once it is paid.
    ///
    /// # Arguments
    ///
    /// * `value` - The figure.
    ///
    /// # Returns
    ///
    /// The figure as a cell, or an empty cell when the statement is not yet paid.
    fn when_paid(self, value: Decimal) -> Cell {
        if self.split.paid() {
            self.money(value)
        } else {
            Cell::Empty
        }
    }

    /// The tone of a difference.
    ///
    /// # Arguments
    ///
    /// * `difference` - What was recorded less what was expected.
    ///
    /// # Returns
    ///
    /// [`Tone::Bad`] when a paid statement has a difference.
    fn tone_of(self, difference: Decimal) -> Tone {
        if self.split.paid() && !difference.is_zero() {
            Tone::Bad
        } else {
            Tone::Neutral
        }
    }

    /// The difference of greatest magnitude among the rows of the statement's
    /// table, the first of them on a tie.
    fn largest_difference(self) -> Decimal {
        let shares = self.split.owners.iter().chain(&self.split.conflict);
        shares
            .map(|share| share.recorded - share.expected)
            .chain(self.split.other.iter().map(|row| row.recorded))
            .min_by_key(|difference| Reverse(difference.abs()))
            .unwrap_or_default()
    }

    /// The headline figures.
    fn stats(self) -> Block {
        let expected = self.split.expected_total();
        let recorded = self.split.recorded_total();
        let difference = recorded - expected;
        let stat =
            |label: &str, value, tone| Stat::builder().label(label).value(value).tone(tone).build();
        let mut stats = vec![
            stat("Expected", self.money(expected), Tone::Neutral),
            stat("Recorded", self.when_paid(recorded), Tone::Neutral),
            stat(
                "Difference",
                self.when_paid(difference),
                self.tone_of(difference),
            ),
        ];
        if !self.split.carried.is_zero() {
            stats.push(stat("Carried", self.money(self.split.carried), Tone::Warn));
        }
        Block::Stats(stats)
    }

    /// Charts the parts of the owners and of the conflict.
    ///
    /// # Returns
    ///
    /// The chart, or `None` when no part is positive. A split bar has no place for
    /// a negative part.
    fn chart(self) -> Option<Block> {
        let points: Vec<Point> = self
            .split
            .owners
            .iter()
            .chain(&self.split.conflict)
            .filter(|share| share.expected > Decimal::ZERO)
            .map(|share| {
                Point::builder()
                    .x(Cell::Text(share.label.clone()))
                    .y(share.expected)
                    .build()
            })
            .collect();
        if points.is_empty() {
            return None;
        }
        let series = Series::builder().label("Expected").points(points).build();
        Some(Block::Chart(
            Chart::builder()
                .kind(ChartKind::SplitBar)
                .series(vec![series])
                .unit(self.commodity)
                .build(),
        ))
    }

    /// What each owner and each other account was expected to pay and paid.
    fn table(self) -> Block {
        let column = |label: &str, align| Column::builder().label(label).align(align).build();
        let owners = self.split.owners.iter().map(|share| {
            Row::builder()
                .cells(self.share_cells(share))
                .tone(self.tone_of(share.recorded - share.expected))
                .target(share.label.as_str())
                .build()
        });
        let conflict = self.split.conflict.iter().map(|share| {
            Row::builder()
                .cells(self.share_cells(share))
                .tone(Tone::Warn)
                .target(reserved_key(&share.label))
                .build()
        });
        let other = self.split.other.iter().map(|row| {
            Row::builder()
                .cells(self.cells(&row.label, 0, Decimal::ZERO, row.recorded))
                .tone(Tone::Warn)
                .build()
        });

        let shares = self.split.owners.iter().chain(&self.split.conflict);
        let expected = self.split.expected_total();
        let recorded = self.split.recorded_total();
        let footer = Row::builder()
            .cells(self.cells(
                TOTAL,
                shares.map(|share| share.purchases.len()).sum(),
                expected,
                recorded,
            ))
            .tone(self.tone_of(recorded - expected))
            .build();
        Block::Table(
            Table::builder()
                .columns(vec![
                    column("Owner", Align::Start),
                    column("Purchases", Align::End),
                    column("Expected", Align::End),
                    column("Recorded", Align::End),
                    column("Difference", Align::End),
                ])
                .rows(owners.chain(conflict).chain(other).collect())
                .footer(footer)
                .build(),
        )
    }

    /// The cells of a share's table row.
    ///
    /// # Arguments
    ///
    /// * `share` - The share of an owner or of the conflict.
    ///
    /// # Returns
    ///
    /// One cell per column.
    fn share_cells(self, share: &OwnerShare) -> Vec<Cell> {
        self.cells(
            &share.label,
            share.purchases.len(),
            share.expected,
            share.recorded,
        )
    }

    /// The cells of a table row.
    ///
    /// # Arguments
    ///
    /// * `label` - The name of the row.
    /// * `purchases` - The number of purchases behind `expected`.
    /// * `expected` - What the purchases come to.
    /// * `recorded` - What the payments drew.
    ///
    /// # Returns
    ///
    /// One cell per column.
    fn cells(
        self,
        label: &str,
        purchases: usize,
        expected: Decimal,
        recorded: Decimal,
    ) -> Vec<Cell> {
        vec![
            Cell::Text(label.to_owned()),
            Cell::Number(Decimal::from(purchases)),
            self.money(expected),
            self.when_paid(recorded),
            self.when_paid(recorded - expected),
        ]
    }

    /// The purchases behind each expected share.
    fn purchases(self) -> Section {
        let group = |share: &OwnerShare, key: String| {
            Group::builder()
                .key(key)
                .label(share.label.as_str())
                .total(self.amount(share.expected))
                .items(
                    share
                        .purchases
                        .iter()
                        .map(|line| {
                            Item::builder()
                                .transaction(line.transaction.as_str())
                                .postings(line.card_postings.clone())
                                .amount(self.amount(line.amount))
                                .maybe_note(remark(line))
                                .build()
                        })
                        .collect(),
                )
                .build()
        };
        let owners = self.split.owners.iter();
        let conflict = self.split.conflict.iter();
        let groups = owners
            .map(|share| group(share, share.label.clone()))
            .chain(conflict.map(|share| group(share, reserved_key(&share.label))))
            .collect();
        Section::builder()
            .title("Purchases")
            .blocks(vec![transactions(groups)])
            .build()
    }

    /// The transactions that paid the statement.
    ///
    /// # Arguments
    ///
    /// * `config` - The config the split was computed with.
    ///
    /// # Returns
    ///
    /// A collapsed section with one group.
    fn payment(self, config: &Config) -> Section {
        let placed_in = self.split.statement.next(config.close_day);
        let items = self
            .split
            .payments
            .iter()
            .map(|payment| {
                Item::builder()
                    .transaction(payment.transaction.as_str())
                    .maybe_note(payment_remark(payment, placed_in))
                    .build()
            })
            .collect();
        let group = Group::builder()
            .key(reserved_key(PAYMENT))
            .label(PAYMENT)
            .total(self.amount(self.split.recorded_total()))
            .items(items)
            .build();
        Section::builder()
            .title(PAYMENT)
            .collapsed(true)
            .blocks(vec![transactions(vec![group])])
            .build()
    }

    /// Lists the transactions a person should look at.
    ///
    /// # Arguments
    ///
    /// * `causes` - The transactions by cause.
    ///
    /// # Returns
    ///
    /// A section with a note and a group per cause.
    fn needs_attention(self, causes: &[Cause<'_>]) -> Section {
        let mut amounts: HashMap<&str, Decimal> = HashMap::new();
        let shares = self.split.owners.iter().chain(&self.split.conflict);
        for line in shares.flat_map(|share| &share.purchases) {
            *amounts.entry(line.transaction.as_str()).or_default() += line.amount;
        }

        let notes = causes.iter().map(|cause| {
            Block::Note(
                Note::builder()
                    .text(cause.counted())
                    .tone(Tone::Warn)
                    .build(),
            )
        });
        let groups = causes
            .iter()
            .map(|cause| {
                let items = cause.listed.iter().map(|(id, remark)| {
                    Item::builder()
                        .transaction(*id)
                        .maybe_amount(amounts.get(id).map(|amount| self.amount(*amount)))
                        .maybe_note(*remark)
                        .build()
                });
                Group::builder()
                    .key(reserved_key(cause.wording))
                    .label(cause.wording)
                    .items(items.collect())
                    .build()
            })
            .collect();
        Section::builder()
            .title("Needs attention")
            .blocks(notes.chain([transactions(groups)]).collect())
            .build()
    }
}

/// A block of transaction groups without a heading.
///
/// # Arguments
///
/// * `groups` - The groups, in order.
///
/// # Returns
///
/// The block.
fn transactions(groups: Vec<Group>) -> Block {
    Block::Transactions(TransactionGroups::builder().groups(groups).build())
}

/// The key of a group that is not an owner's.
///
/// # Arguments
///
/// * `name` - What tells the group from the others.
///
/// # Returns
///
/// A key that no owner's label equals.
fn reserved_key(name: &str) -> String {
    format!("{RESERVED_PREFIX}{name}")
}

/// Says how a purchase came to be listed under its owner.
///
/// # Arguments
///
/// * `line` - The purchase.
///
/// # Returns
///
/// The remarks joined by `; `, or `None` when there are none.
fn remark(line: &PurchaseLine) -> Option<String> {
    let placed = match line.placed_by {
        PlacedBy::Override => Some("placed by override"),
        PlacedBy::Processed => None,
        PlacedBy::TransactionDate => Some(NO_PROCESSED_DATE),
    };
    let remarks: Vec<&str> = placed
        .into_iter()
        .chain(line.shared.then_some("shared"))
        .collect();
    (!remarks.is_empty()).then(|| remarks.join("; "))
}

/// Says how a payment came to be listed under the statement it pays.
///
/// # Arguments
///
/// * `payment` - The payment.
/// * `placed_in` - The statement the payment was placed in, which is the one after
///   the statement it pays.
///
/// # Returns
///
/// The remark, or `None` when the processed date placed the payment.
fn payment_remark(payment: &PaymentLine, placed_in: Statement) -> Option<String> {
    match payment.placed_by {
        PlacedBy::Override => Some(format!(
            "placed by override in {}, pays the statement before",
            placed_in.label()
        )),
        PlacedBy::Processed => None,
        PlacedBy::TransactionDate => Some(NO_PROCESSED_DATE.to_owned()),
    }
}

// MARK: Overview

/// Lays out every statement the description offers.
///
/// # Arguments
///
/// * `history` - The card's transactions.
/// * `config` - The config the history was built with.
/// * `commodity` - The commodity of every figure in the history.
/// * `today` - The host's date.
///
/// # Returns
///
/// The document, which holds a note alone when there is no statement.
pub fn overview_report(history: &History, config: &Config, commodity: &str, today: Date) -> Report {
    let splits: Vec<StatementSplit> = history
        .statements(today, config)
        .into_iter()
        .map(|statement| history.split(statement, config))
        .collect();
    // Every split lists the same rows out of reach.
    let warnings = splits.first().map(causes).unwrap_or_default();
    let warnings = warnings
        .iter()
        .filter(|cause| cause.wording == OUT_OF_REACH)
        .map(Cause::counted)
        .collect();

    let blocks = if splits.is_empty() {
        let text = format!("No transactions on {}.", config.account);
        vec![Block::Note(Note::builder().text(text).build())]
    } else {
        vec![
            overview_chart(&splits, config, commodity),
            overview_table(&splits, config, commodity, today),
        ]
    };

    Report::builder()
        .title("Card split: every statement")
        .sections(vec![Section::builder().blocks(blocks).build()])
        .warnings(warnings)
        .build()
}

/// Charts what each owner was expected to pay of each statement.
///
/// # Arguments
///
/// * `splits` - The statements, oldest first.
/// * `config` - The config the splits were computed with.
/// * `commodity` - The commodity of every figure in the splits.
///
/// # Returns
///
/// A series per owner, then one for the conflicts when any statement has one.
/// Every series has a point per statement.
fn overview_chart(splits: &[StatementSplit], config: &Config, commodity: &str) -> Block {
    let series = |label: &str, expected: &dyn Fn(&StatementSplit) -> Decimal| {
        let points = splits.iter().map(|split| {
            Point::builder()
                .x(Cell::Text(split.statement.label()))
                .y(expected(split))
                .build()
        });
        Series::builder()
            .label(label)
            .points(points.collect())
            .build()
    };
    let owners = config
        .owners
        .iter()
        .enumerate()
        .map(|(index, owner)| series(&owner.label, &|split| split.owners[index].expected));
    let conflict = splits
        .iter()
        .find_map(|split| split.conflict.as_ref())
        .map(|found| {
            series(&found.label, &|split| {
                split
                    .conflict
                    .as_ref()
                    .map_or(Decimal::ZERO, |share| share.expected)
            })
        });
    Block::Chart(
        Chart::builder()
            .kind(ChartKind::StackedBar)
            .series(owners.chain(conflict).collect())
            .unit(commodity)
            .build(),
    )
}

/// Tables how each statement was paid.
///
/// # Arguments
///
/// * `splits` - The statements, oldest first.
/// * `config` - The config the splits were computed with.
/// * `commodity` - The commodity of every figure in the splits.
/// * `today` - The host's date.
///
/// # Returns
///
/// The table, latest statement first. An unpaid statement with something to pay
/// is toned [`Tone::Warn`] once the next one has closed. One with nothing to pay
/// reads as settled only when it lists no transaction to look at.
fn overview_table(
    splits: &[StatementSplit],
    config: &Config,
    commodity: &str,
    today: Date,
) -> Block {
    let column = |label: &str, align| Column::builder().label(label).align(align).build();
    let rows = splits.iter().rev().map(|split| {
        let figures = Figures { split, commodity };
        let largest = figures.largest_difference();
        let (status, tone) = if !split.paid() && !split.owes_nothing() {
            let overdue = split.statement.next(config.close_day).close < today;
            let tone = if overdue { Tone::Warn } else { Tone::Neutral };
            (NOT_YET_PAID, tone)
        } else if !split.paid() && split.attention.is_empty() {
            (NOTHING_TO_PAY, Tone::Neutral)
        } else if split.paid() && !largest.is_zero() {
            ("Differs", Tone::Bad)
        } else if !split.attention.is_empty() {
            ("Needs attention", Tone::Warn)
        } else {
            ("Matches", Tone::Good)
        };
        let paid = split.payments.first();
        Row::builder()
            .cells(vec![
                Cell::Text(split.statement.label()),
                paid.map_or(Cell::Empty, |payment| Cell::Date(payment.date)),
                figures.money(split.expected_total()),
                figures.when_paid(split.recorded_total()),
                figures.when_paid(largest),
                Cell::Text(status.to_owned()),
            ])
            .tone(tone)
            .build()
    });
    Block::Table(
        Table::builder()
            .columns(vec![
                column("Statement", Align::Start),
                column("Paid", Align::Start),
                column("Expected", Align::End),
                column("Recorded", Align::End),
                column("Largest difference", Align::End),
                column("Status", Align::Start),
            ])
            .rows(rows.collect())
            .build(),
    )
}

// MARK: Causes

/// One reason to look at some transactions.
struct Cause<'a> {
    wording: &'static str,
    /// The id of each transaction, with a remark of its own.
    listed: Vec<(&'a str, Option<&'a str>)>,
}

impl Cause<'_> {
    /// The cause with the number of transactions it covers.
    fn counted(&self) -> String {
        format!("{}: {}", self.wording, self.listed.len())
    }
}

/// Gathers the transactions to look at.
///
/// # Arguments
///
/// * `split` - The split that lists them.
///
/// # Returns
///
/// The transactions by cause, in order of first appearance.
fn causes(split: &StatementSplit) -> Vec<Cause<'_>> {
    let attention = split.attention.iter().map(|(id, cause)| {
        let remark = match cause {
            Attention::OverrideNotAMonth(quoted) => Some(quoted.as_str()),
            _ => None,
        };
        (wording(cause), id.as_str(), remark)
    });
    let out_of_reach = split.out_of_reach.iter();
    let out_of_reach = out_of_reach.map(|id| (OUT_OF_REACH, id.as_str(), None));

    let mut causes: Vec<Cause<'_>> = Vec::new();
    for (wording, id, remark) in attention.chain(out_of_reach) {
        match causes.iter_mut().find(|cause| cause.wording == wording) {
            Some(cause) => cause.listed.push((id, remark)),
            None => causes.push(Cause {
                wording,
                listed: vec![(id, remark)],
            }),
        }
    }
    causes
}

/// Puts a cause in words.
///
/// # Arguments
///
/// * `cause` - The cause.
///
/// # Returns
///
/// The wording, different for each variant.
fn wording(cause: &Attention) -> &'static str {
    match cause {
        Attention::NoProcessedDate => "no usable processed date, placed by transaction date",
        Attention::OverrideNotAMonth(_) => "statement override does not name one month",
        Attention::ProcessedNotADate => "processed date is not a date",
        Attention::ProcessedDisagrees => "processed dates disagree",
        Attention::Conflict => "names more than one owner",
        Attention::NotDivisible => "tags do not account for the card amount",
        Attention::TouchesFunding => "has a leg in the funding account",
        Attention::NoExpenseLeg => "no expense leg: a transfer or an opening balance",
        Attention::BareCredit => "uncategorised credit",
        Attention::ForeignCardLeg => {
            "has figures left out: in another commodity, without an amount or too large to add"
        }
        Attention::PaymentOutsideFunding => {
            "payment has a leg outside the card and the funding account"
        }
        Attention::PaymentDoesNotAddUp => {
            "payment legs do not add up to the card amount, or one has no amount"
        }
        Attention::PaymentForeignLeg => "payment leg in another commodity, left out",
    }
}

/// The problems a reader of the report should know about.
///
/// # Arguments
///
/// * `split` - The split.
/// * `causes` - The transactions to look at, by cause.
/// * `commodity` - The commodity of every figure in the split.
///
/// # Returns
///
/// One line per problem.
fn warnings(split: &StatementSplit, causes: &[Cause<'_>], commodity: &str) -> Vec<String> {
    let mut warnings: Vec<String> = causes.iter().map(Cause::counted).collect();
    if !split.carried.is_zero() {
        let kind = if split.carried < Decimal::ZERO {
            "credit"
        } else {
            "balance"
        };
        warnings.push(format!(
            "a {kind} of {} {commodity} was carried from earlier statements",
            split.carried.abs()
        ));
    }
    let payments = split.payments.len();
    if payments > 1 {
        warnings.push(format!("{payments} payments were made for this statement"));
    }
    warnings
}

// MARK: Dates

/// Says when the statement was paid.
///
/// # Arguments
///
/// * `split` - The split, whose payments are in date order.
/// * `with_years` - Every date has its year. Without it a date has one only when
///   the statement closed in another year.
///
/// # Returns
///
/// `Paid` with each day once. An unpaid statement gives [`NOTHING_TO_PAY`] when it
/// owes nothing and lists no transaction to look at, or else [`NOT_YET_PAID`].
fn paid_on(split: &StatementSplit, with_years: bool) -> String {
    let mut days: Vec<Date> = split.payments.iter().map(|payment| payment.date).collect();
    days.dedup();
    if days.is_empty() {
        let settled = split.owes_nothing() && split.attention.is_empty();
        return if settled {
            NOTHING_TO_PAY
        } else {
            NOT_YET_PAID
        }
        .to_owned();
    }
    let close = split.statement.close;
    let days: Vec<String> = days
        .into_iter()
        .map(|day| day_month(day, with_years || day.year != close.year))
        .collect();
    format!("Paid {}", days.join(", "))
}

/// Writes a date for a title.
///
/// # Arguments
///
/// * `date` - The date.
/// * `with_year` - Whether the year follows.
///
/// # Returns
///
/// The date as `16 Nov`, or as `16 Nov 2026`.
fn day_month(date: Date, with_year: bool) -> String {
    let month = MONTHS[usize::from(date.month) - 1];
    if with_year {
        format!("{} {month} {:04}", date.day, date.year)
    } else {
        format!("{} {month}", date.day)
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use std::collections::HashSet;

    use bc_sdk::Amount;
    use bc_sdk::Date;
    use bc_sdk::Decimal;
    use bc_sdk::MetaValue;
    use bc_sdk::report::Account;
    use bc_sdk::report::AccountType;
    use bc_sdk::report::Block;
    use bc_sdk::report::Cell;
    use bc_sdk::report::ChartKind;
    use bc_sdk::report::Group;
    use bc_sdk::report::Note;
    use bc_sdk::report::ParamKind;
    use bc_sdk::report::ParamValue;
    use bc_sdk::report::Params;
    use bc_sdk::report::Report;
    use bc_sdk::report::ReportError;
    use bc_sdk::report::Reporter as _;
    use bc_sdk::report::Row;
    use bc_sdk::report::Section;
    use bc_sdk::report::Settings;
    use bc_sdk::report::Stat;
    use bc_sdk::report::Table;
    use bc_sdk::report::Tone;
    use bc_sdk::report::testing::MemoryLedger;
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use crate::StatementSplitReport;
    use crate::testing::ALEX;
    use crate::testing::CARD;
    use crate::testing::CONFIG;
    use crate::testing::JOINT;
    use crate::testing::SAM;
    use crate::testing::Tx;
    use crate::testing::buying;
    use crate::testing::december;
    use crate::testing::decimal;
    use crate::testing::processed;
    use crate::testing::tx;

    // MARK: Fixtures

    fn account(path: &str, account_type: AccountType, commodities: &[&str]) -> Account {
        Account::builder()
            .id(path)
            .path(path)
            .account_type(account_type)
            .commodities(commodities.iter().map(|code| (*code).to_owned()).collect())
            .build()
    }

    fn accounts() -> Vec<Account> {
        let asset = |path| account(path, AccountType::Asset, &["AUD"]);
        let expense = |path| account(path, AccountType::Expense, &["AUD"]);
        vec![
            account(CARD, AccountType::Liability, &["AUD", "USD"]),
            asset("Assets:Bank:Offset"),
            asset(ALEX),
            asset(SAM),
            asset(JOINT),
            asset("Assets:Total"),
            expense("Expenses:Food"),
            expense("Expenses:Hair"),
            expense("Expenses:Shopping"),
            account("Equity:Opening", AccountType::Equity, &["AUD"]),
        ]
    }

    fn tags(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|path| (*path).to_owned()).collect()
    }

    /// The ledger on 2 January 2027.
    fn ledger(transactions: impl IntoIterator<Item = Tx>) -> MemoryLedger {
        ledger_on((2027, 1, 2), transactions)
    }

    fn ledger_on(
        (year, month, day): (i32, u8, u8),
        transactions: impl IntoIterator<Item = Tx>,
    ) -> MemoryLedger {
        let settings = Settings::builder()
            .today(Date::new(year, month, day))
            .display_commodity("AUD")
            .financial_year_start_month(7)
            .financial_year_start_day(1)
            .build();
        MemoryLedger::new(settings)
            .with_accounts(accounts())
            .with_tags(tags(&["alex", "sam"]))
            .with_query(
                r#"account:="Liabilities:Card""#,
                transactions.into_iter().map(Tx::build).collect(),
            )
    }

    fn run(ledger: &MemoryLedger, statement: &str) -> Result<Report, ReportError> {
        let chosen = ParamValue::Choice(statement.to_owned());
        let params = Params::new(vec![("statement".to_owned(), chosen)]);
        StatementSplitReport.run(ledger, CONFIG, &params)
    }

    /// The report of a statement, once its group keys are distinct, each row
    /// target names a group and each row has one cell per column.
    #[track_caller]
    fn report(transactions: impl IntoIterator<Item = Tx>, statement: &str) -> Report {
        let report = run(&ledger(transactions), statement).expect("the statement renders");
        let groups = groups(&report);
        let keys: HashSet<&str> = groups.iter().map(|group| group.key.as_str()).collect();
        assert_eq!(keys.len(), groups.len(), "the group keys are distinct");
        let table = table(&report);
        for row in table.rows.iter().chain(&table.footer) {
            assert_eq!(row.cells.len(), table.columns.len(), "{row:?}");
            if let Some(target) = row.target.as_deref() {
                assert!(keys.contains(target), "{target} names a group");
            }
        }
        report
    }

    /// A payment of the December statement that takes 10 too little from Sam.
    fn mismatched_payment() -> Tx {
        processed((2026, 12, 29), "payment")
            .leg(CARD, "475.00")
            .leg(ALEX, "-55.00")
            .leg(SAM, "-50.00")
            .leg(JOINT, "-370.00")
    }

    // MARK: Reading a document

    fn blocks(report: &Report) -> impl Iterator<Item = &Block> {
        report.sections.iter().flat_map(|section| &section.blocks)
    }

    fn stat<'a>(report: &'a Report, label: &str) -> Option<&'a Stat> {
        blocks(report)
            .filter_map(|block| match block {
                Block::Stats(stats) => Some(stats),
                _ => None,
            })
            .flatten()
            .find(|stat| stat.label == label)
    }

    fn table(report: &Report) -> &Table {
        blocks(report)
            .find_map(|block| match block {
                Block::Table(table) => Some(table),
                _ => None,
            })
            .expect("the report has a table")
    }

    #[track_caller]
    fn row<'a>(report: &'a Report, label: &str) -> &'a Row {
        let text = Cell::Text(label.to_owned());
        let rows = &table(report).rows;
        rows.iter()
            .find(|row| row.cells[0] == text)
            .expect("the table has the row")
    }

    /// The names of the parts the chart divides the statement into, or `None`
    /// when there is no chart.
    fn charted(report: &Report) -> Option<Vec<Cell>> {
        blocks(report).find_map(|block| match block {
            Block::Chart(chart) => {
                assert_eq!(chart.kind, ChartKind::SplitBar);
                let points = chart.series.iter().flat_map(|series| &series.points);
                Some(points.map(|point| point.x.clone()).collect())
            }
            _ => None,
        })
    }

    fn groups(report: &Report) -> Vec<&Group> {
        blocks(report)
            .filter_map(|block| match block {
                Block::Transactions(transactions) => Some(&transactions.groups),
                _ => None,
            })
            .flatten()
            .collect()
    }

    #[track_caller]
    fn group<'a>(report: &'a Report, label: &str) -> &'a Group {
        groups(report)
            .into_iter()
            .find(|group| group.label == label)
            .expect("the report has the group")
    }

    fn section<'a>(report: &'a Report, title: &str) -> Option<&'a Section> {
        report
            .sections
            .iter()
            .find(|section| section.title.as_deref() == Some(title))
    }

    fn money(text: &str) -> Cell {
        Cell::Amount(Amount::new(decimal(text), "AUD"))
    }

    // MARK: One statement

    #[test]
    fn a_statement_with_a_mismatch_renders() {
        let mut transactions = december();
        transactions.pop();
        let unprocessed = buying(tx((2026, 12, 14), "cinema"), "60.00");
        transactions.extend([unprocessed, mismatched_payment()]);

        insta::assert_debug_snapshot!(report(transactions, "2026-12"));
    }

    #[test]
    fn a_mismatch_tones_the_rows_and_the_difference() {
        let report = report(
            december().into_iter().chain([mismatched_payment()]),
            "2026-12",
        );

        for (label, difference, tone) in [
            ("Alex", "0", Tone::Neutral),
            ("Sam", "-10.00", Tone::Bad),
            ("Joint", "10.00", Tone::Bad),
        ] {
            let row = row(&report, label);
            assert_eq!((&row.cells[4], row.tone), (&money(difference), tone));
        }
        let difference = stat(&report, "Difference").expect("the stat is shown");
        assert_eq!(
            (&difference.value, difference.tone),
            (&money("0"), Tone::Neutral)
        );
    }

    #[test]
    fn a_payment_that_falls_short_tones_the_totals() {
        let short = processed((2026, 12, 29), "payment")
            .leg(CARD, "400.00")
            .leg(JOINT, "-400.00");

        let report = report(december().into_iter().chain([short]), "2026-12");

        let difference = stat(&report, "Difference").expect("the stat is shown");
        assert_eq!(
            (&difference.value, difference.tone),
            (&money("-75.00"), Tone::Bad)
        );
        let footer = table(&report).footer.as_ref().expect("there is a footer");
        assert_eq!(
            (&footer.cells[4], footer.tone),
            (&money("-75.00"), Tone::Bad)
        );
    }

    #[test]
    fn an_unpaid_statement_leaves_recorded_empty() {
        let disputed = buying(processed((2026, 12, 3), "shop"), "50.00")
            .tag("alex")
            .tag("sam");

        let report = report(december().into_iter().chain([disputed]), "2026-12");

        assert_eq!(report.subtitle.as_deref(), Some("Not yet paid"));
        for label in ["Recorded", "Difference"] {
            let shown = stat(&report, label).expect("the stat is shown");
            assert_eq!((&shown.value, shown.tone), (&Cell::Empty, Tone::Neutral));
        }
        let table = table(&report);
        for row in table.rows.iter().chain(&table.footer) {
            assert_eq!(row.cells[3..], [Cell::Empty, Cell::Empty]);
            assert!(row.tone != Tone::Bad, "{row:?}");
        }
        assert_eq!(section(&report, "Payment"), None);
    }

    #[test]
    fn an_owner_with_nothing_keeps_a_row_and_a_group_but_no_chart_point() {
        let without_sam = december().into_iter().enumerate();
        let report = report(
            without_sam
                .filter(|(index, _)| *index != 2)
                .map(|(_, bought)| bought)
                .chain([processed((2026, 12, 29), "payment")
                    .leg(CARD, "415.00")
                    .leg(ALEX, "-55.00")
                    .leg(JOINT, "-360.00")]),
            "2026-12",
        );

        let sam = row(&report, "Sam");
        assert_eq!(sam.cells[1], Cell::Number(Decimal::ZERO));
        assert_eq!(sam.cells[2..], [money("0"), money("0"), money("0")]);
        assert_eq!(sam.target.as_deref(), Some("Sam"));
        assert_eq!(group(&report, "Sam").items, []);
        assert_eq!(
            charted(&report),
            Some(
                ["Alex", "Joint"]
                    .map(|owner| Cell::Text(owner.to_owned()))
                    .to_vec()
            )
        );
    }

    #[test]
    fn a_statement_of_refunds_has_no_chart() {
        let refund = processed((2026, 12, 3), "refund")
            .leg(CARD, "12.00")
            .leg("Expenses:Shopping", "-12.00");

        assert_eq!(charted(&report([refund], "2026-12")), None);
    }

    #[rstest]
    #[case::within_a_year(
        "2026-12",
        "Card split: statement 16 Nov to 15 Dec",
        "Paid 29 Dec, 4 Jan 2027"
    )]
    #[case::across_two_years(
        "2027-01",
        "Card split: statement 16 Dec 2026 to 15 Jan 2027",
        "Paid 29 Jan 2027"
    )]
    fn dates_carry_the_year_where_it_changes(
        #[case] statement: &str,
        #[case] title: &str,
        #[case] subtitle: &str,
    ) {
        let paid = |on, name| processed(on, name).leg(CARD, "9.00").leg(JOINT, "-9.00");
        let payments = [
            paid((2026, 12, 29), "first"),
            paid((2026, 12, 29), "second"),
            paid((2027, 1, 4), "third"),
            paid((2027, 1, 29), "fourth"),
        ];

        let report = report(payments, statement);

        assert_eq!(
            (report.title.as_str(), report.subtitle.as_deref()),
            (title, Some(subtitle))
        );
    }

    #[test]
    fn a_note_says_how_a_purchase_came_to_be_listed() {
        let shared = |bought: Tx| {
            bought
                .leg(CARD, "-50.00")
                .leg("Expenses:Hair", "20.00")
                .leg_tag("alex")
                .leg("Expenses:Food", "30.00")
        };
        let moved = shared(processed((2026, 11, 3), "moved"))
            .meta("statement", MetaValue::Text("2026-12".to_owned()));
        let guessed = shared(tx((2026, 12, 3), "guessed"));
        let plain = buying(processed((2026, 12, 4), "plain"), "8.00").tag("alex");

        let report = report([moved, guessed, plain], "2026-12");

        let notes: Vec<Option<&str>> = group(&report, "Alex")
            .items
            .iter()
            .map(|item| item.note.as_deref())
            .collect();
        assert_eq!(
            notes,
            [
                Some("placed by override; shared"),
                Some("no usable processed date; shared"),
                None
            ]
        );
    }

    #[test]
    fn a_note_says_how_a_payment_came_to_be_listed() {
        let paid = |row: Tx| row.leg(CARD, "9.00").leg(JOINT, "-9.00");
        let moved = paid(processed((2026, 11, 29), "moved"))
            .meta("statement", MetaValue::Text("2027-01".to_owned()));
        let guessed = paid(tx((2026, 12, 29), "guessed"));
        let plain = paid(processed((2026, 12, 30), "plain"));

        let report = report([moved, guessed, plain], "2026-12");

        let notes: Vec<Option<&str>> = group(&report, "Payment")
            .items
            .iter()
            .map(|item| item.note.as_deref())
            .collect();
        assert_eq!(
            notes,
            [
                Some("placed by override in 2027-01, pays the statement before"),
                Some("no usable processed date"),
                None
            ]
        );
    }

    #[test]
    fn only_an_owner_s_row_or_the_conflict_row_leads_to_a_group() {
        let disputed = buying(processed((2026, 12, 3), "shop"), "50.00")
            .tag("alex")
            .tag("sam");
        let payment = ["Conflict", "Payment", "Total", "Report"].iter().fold(
            processed((2026, 12, 29), "payment").leg(CARD, "40.00"),
            |built, name| built.leg(&format!("Assets:Bank:Offset:{name}"), "-10.00"),
        );

        let report = report([disputed, payment], "2026-12");

        let found: Vec<(&Cell, Option<&str>, Tone)> = table(&report)
            .rows
            .iter()
            .map(|row| (&row.cells[0], row.target.as_deref(), row.tone))
            .collect();
        let text = |label: &str| Cell::Text(label.to_owned());
        assert_eq!(
            found,
            [
                (&text("Alex"), Some("Alex"), Tone::Neutral),
                (&text("Sam"), Some("Sam"), Tone::Neutral),
                (&text("Joint"), Some("Joint"), Tone::Neutral),
                (&text("Conflict"), Some("report:Conflict"), Tone::Warn),
                (&text("Assets:Bank:Offset:Conflict"), None, Tone::Warn),
                (&text("Assets:Bank:Offset:Payment"), None, Tone::Warn),
                (&text("Assets:Bank:Offset:Total"), None, Tone::Warn),
                (&text("Report"), None, Tone::Warn),
            ]
        );
        assert_eq!(group(&report, "Conflict").items.len(), 1);
    }

    #[test]
    fn a_carried_balance_and_a_second_payment_are_warned_about() {
        let earlier = buying(processed((2026, 11, 3), "earlier"), "20.00");
        let paid = |day, name| {
            processed((2026, 12, day), name)
                .leg(CARD, "5.00")
                .leg(JOINT, "-5.00")
        };

        let report = report([earlier, paid(28, "first"), paid(29, "second")], "2026-12");

        let carried = stat(&report, "Carried").expect("the stat is shown");
        assert_eq!(
            (&carried.value, carried.tone),
            (&money("20.00"), Tone::Warn)
        );
        assert_eq!(
            report.warnings,
            [
                "a balance of 20.00 AUD was carried from earlier statements",
                "2 payments were made for this statement"
            ]
        );
    }

    #[test]
    fn an_overpaid_earlier_statement_is_carried_as_a_credit() {
        let overpaid = processed((2026, 12, 5), "payment")
            .leg(CARD, "20.00")
            .leg(JOINT, "-20.00");

        let report = report([overpaid], "2026-12");

        let carried = stat(&report, "Carried").expect("the stat is shown");
        assert_eq!(
            (&carried.value, carried.tone),
            (&money("-20.00"), Tone::Warn)
        );
        assert_eq!(
            report.warnings,
            ["a credit of 20.00 AUD was carried from earlier statements"]
        );
    }

    #[rstest]
    #[case::a_disputed_purchase("50.00", &["Alex", "Sam", "Joint", "Conflict"])]
    #[case::a_disputed_refund("-50.00", &["Alex", "Sam", "Joint"])]
    fn the_chart_has_a_part_for_a_positive_conflict(
        #[case] amount: &str,
        #[case] expected: &[&str],
    ) {
        let disputed = buying(processed((2026, 12, 3), "shop"), amount)
            .tag("alex")
            .tag("sam");

        let report = report(december().into_iter().chain([disputed]), "2026-12");

        let expected: Vec<Cell> = expected.iter().map(|label| text(label)).collect();
        assert_eq!(charted(&report), Some(expected));
    }

    // MARK: Needs attention

    #[test]
    fn needs_attention_appears_only_when_it_has_rows() {
        let report = report(december(), "2026-12");

        assert_eq!(section(&report, "Needs attention"), None);
        assert_eq!(report.warnings, Vec::<String>::new());
        assert_eq!(stat(&report, "Carried"), None);
    }

    fn odd() -> Tx {
        processed((2026, 12, 5), "odd")
    }

    fn odd_payment() -> Tx {
        processed((2026, 12, 29), "odd").leg(CARD, "30.00")
    }

    #[rstest]
    #[case::no_processed_date(
        buying(tx((2026, 12, 5), "odd"), "30.00"), Some("30.00"), None,
        &["no usable processed date, placed by transaction date"]
    )]
    #[case::processed_not_a_date(
        buying(tx((2026, 12, 5), "odd"), "30.00").meta("processed", MetaValue::Text("soon".to_owned())),
        Some("30.00"), None,
        &["processed date is not a date", "no usable processed date, placed by transaction date"]
    )]
    #[case::processed_disagrees(
        buying(odd(), "30.00").meta("processed", MetaValue::Date(Date::new(2026, 12, 6))),
        Some("30.00"), None,
        &["processed dates disagree", "no usable processed date, placed by transaction date"]
    )]
    #[case::override_not_a_month(
        buying(odd(), "30.00").meta("statement", MetaValue::Text("soon".to_owned())), Some("30.00"), Some("soon"),
        &["statement override does not name one month"]
    )]
    #[case::conflict(
        buying(odd(), "30.00").tag("alex").tag("sam"), Some("30.00"), None, &["names more than one owner"]
    )]
    #[case::not_divisible(
        odd().leg(CARD, "-30.00").leg("Expenses:Hair", "20.00").leg_tag("alex"), Some("30.00"), None,
        &["tags do not account for the card amount"]
    )]
    #[case::touches_funding(
        odd().leg(CARD, "-30.00").leg(SAM, "30.00"), Some("30.00"), None, &["has a leg in the funding account"]
    )]
    #[case::no_expense_leg(
        odd().leg(CARD, "-30.00").leg("Assets:Total", "30.00"), Some("30.00"), None,
        &["no expense leg: a transfer or an opening balance"]
    )]
    #[case::credit_with_no_expense_leg(
        odd().leg(CARD, "30.00").leg("Equity:Opening", "-30.00"), Some("-30.00"), None,
        &["no expense leg: a transfer or an opening balance"]
    )]
    #[case::bare_credit(odd().leg(CARD, "30.00"), Some("-30.00"), None, &["uncategorised credit"])]
    #[case::foreign_card_leg(
        odd().leg_in(CARD, "-7.00", "USD"), None, None,
        &["has figures left out: in another commodity, without an amount or too large to add"]
    )]
    #[case::payment_outside_funding(
        odd_payment().leg(JOINT, "-20.00").leg("Assets:Total", "-10.00"), None, None,
        &["payment has a leg outside the card and the funding account"]
    )]
    #[case::payment_does_not_add_up(
        odd_payment().leg(JOINT, "-20.00"), None, None,
        &["payment legs do not add up to the card amount, or one has no amount"]
    )]
    #[case::payment_foreign_leg(
        odd_payment().leg(JOINT, "-30.00").leg_in(SAM, "-9.00", "USD"), None, None,
        &["payment leg in another commodity, left out"]
    )]
    fn each_cause_lists_its_transaction(
        #[case] odd: Tx,
        #[case] amount: Option<&str>,
        #[case] note: Option<&str>,
        #[case] causes: &[&str],
    ) {
        let report = report([odd], "2026-12");

        for cause in causes {
            let listed = group(&report, cause);
            let [item] = listed.items.as_slice() else {
                panic!("one transaction is listed: {listed:?}");
            };
            assert_eq!(
                (item.transaction.as_str(), item.note.as_deref()),
                ("transaction_odd", note)
            );
            assert_eq!(item.amount.clone().map(Cell::Amount), amount.map(money));
        }
        let warnings: Vec<String> = causes.iter().map(|cause| format!("{cause}: 1")).collect();
        assert_eq!(report.warnings, warnings);
    }

    #[test]
    fn a_cause_counts_every_transaction_it_covers() {
        let named = |name, label: &str| {
            buying(processed((2026, 12, 3), name), "8.00")
                .meta("statement", MetaValue::Text(label.to_owned()))
        };
        let unprocessed = named("third", "later");

        let report = report(
            [
                named("first", "soon"),
                named("second", "sooner"),
                unprocessed,
            ],
            "2026-12",
        );

        assert_eq!(
            report.warnings,
            ["statement override does not name one month: 3"]
        );
        let listed: Vec<(&str, Option<&str>)> =
            group(&report, "statement override does not name one month")
                .items
                .iter()
                .map(|item| (item.transaction.as_str(), item.note.as_deref()))
                .collect();
        assert_eq!(
            listed,
            [
                ("transaction_first", Some("soon")),
                ("transaction_second", Some("sooner")),
                ("transaction_third", Some("later"))
            ]
        );
    }

    #[rstest]
    #[case::after_year_9999((9999, 12, 20))]
    #[case::before_year_0((-1, 6, 3))]
    fn a_row_no_label_can_reach_is_listed_on_every_statement(#[case] on: (i32, u8, u8)) {
        let far = || buying(processed(on, "far"), "8.00");
        let info = StatementSplitReport
            .describe(&ledger([far()]), CONFIG)
            .expect("the ledger is described");

        let ParamKind::Choice(options) = &info.params[0].kind else {
            panic!("the parameter is a choice");
        };
        assert_eq!(options[1].value, "2027-01");
        assert!(options[1..].iter().all(|option| option.value.len() == 7));
        for statement in ["2027-01", "2026-12"] {
            let report = report(december().into_iter().chain([far()]), statement);

            let cause = "on a statement outside the years 0000 to 9999, which no report shows";
            let listed = &group(&report, cause).items;
            assert_eq!(listed.len(), 1);
            assert_eq!(listed[0].transaction, "transaction_far");
            assert!(report.warnings.contains(&format!("{cause}: 1")));
        }
    }

    // MARK: Overview

    /// A November statement of 20, paid in full.
    fn november() -> [Tx; 2] {
        [
            buying(processed((2026, 11, 3), "earlier"), "20.00"),
            processed((2026, 11, 28), "earlier_payment")
                .leg(CARD, "20.00")
                .leg(JOINT, "-20.00"),
        ]
    }

    /// A payment of the December statement that draws what each owner bought.
    fn matching_payment() -> Tx {
        processed((2026, 12, 29), "payment")
            .leg(CARD, "475.00")
            .leg(ALEX, "-55.00")
            .leg(SAM, "-60.00")
            .leg(JOINT, "-360.00")
    }

    fn text(label: &str) -> Cell {
        Cell::Text(label.to_owned())
    }

    #[test]
    fn the_overview_lists_statements_latest_first_with_a_status() {
        let open = buying(processed((2026, 12, 20), "later"), "15.00");

        let report = report(
            november()
                .into_iter()
                .chain(december())
                .chain([mismatched_payment(), open]),
            "overview",
        );

        assert_eq!(report.title, "Card split: every statement");
        let table = table(&report);
        let columns: Vec<&str> = table.columns.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(
            columns,
            [
                "Statement",
                "Paid",
                "Expected",
                "Recorded",
                "Largest difference",
                "Status"
            ]
        );
        let rows: Vec<(&[Cell], Tone)> = table
            .rows
            .iter()
            .map(|row| (row.cells.as_slice(), row.tone))
            .collect();
        let paid = |month, day| Cell::Date(Date::new(2026, month, day));
        let expected: [(&[Cell], Tone); 3] = [
            (
                &[
                    text("2027-01"),
                    Cell::Empty,
                    money("15.00"),
                    Cell::Empty,
                    Cell::Empty,
                    text("Not yet paid"),
                ],
                Tone::Neutral,
            ),
            (
                // Sam is short by what Joint is over, and Sam comes first.
                &[
                    text("2026-12"),
                    paid(12, 29),
                    money("475.00"),
                    money("475.00"),
                    money("-10.00"),
                    text("Differs"),
                ],
                Tone::Bad,
            ),
            (
                &[
                    text("2026-11"),
                    paid(11, 28),
                    money("20.00"),
                    money("20.00"),
                    money("0"),
                    text("Matches"),
                ],
                Tone::Good,
            ),
        ];
        assert_eq!(rows, expected);
        assert!(table.rows.iter().all(|row| row.target.is_none()));
    }

    #[rstest]
    #[case::owners_only(december(), &[
        ("Alex", ["0", "55.00", "0"]),
        ("Sam", ["0", "60.00", "0"]),
        ("Joint", ["20.00", "360.00", "0"]),
    ])]
    #[case::with_a_conflict(
        december()
            .into_iter()
            .chain([buying(processed((2026, 12, 3), "disputed"), "50.00").tag("alex").tag("sam")]),
        &[
            ("Alex", ["0", "55.00", "0"]),
            ("Sam", ["0", "60.00", "0"]),
            ("Joint", ["20.00", "360.00", "0"]),
            ("Conflict", ["0", "50.00", "0"]),
        ]
    )]
    #[case::an_owner_with_only_a_refund(
        [
            buying(processed((2026, 12, 3), "haircut"), "30.00").tag("alex"),
            processed((2026, 12, 5), "refund")
                .tag("sam")
                .leg(CARD, "15.00")
                .leg("Expenses:Shopping", "-15.00"),
        ],
        &[
            ("Alex", ["0", "30.00", "0"]),
            ("Sam", ["0", "-15.00", "0"]),
            ("Joint", ["20.00", "0", "0"]),
        ]
    )]
    fn the_overview_chart_has_one_series_per_owner_and_one_point_per_statement(
        #[case] december: impl IntoIterator<Item = Tx>,
        #[case] expected: &[(&str, [&str; 3])],
    ) {
        let transactions = november().into_iter().chain(december);

        let report = report(transactions, "overview");

        let chart = blocks(&report)
            .find_map(|block| match block {
                Block::Chart(chart) => Some(chart),
                _ => None,
            })
            .expect("the overview has a chart");
        assert_eq!(
            (chart.kind, chart.unit.as_deref()),
            (ChartKind::StackedBar, Some("AUD"))
        );
        let series: Vec<(&str, Vec<(Cell, Decimal)>)> = chart
            .series
            .iter()
            .map(|series| {
                let points = series.points.iter();
                let points = points.map(|point| (point.x.clone(), point.y));
                (series.label.as_str(), points.collect())
            })
            .collect();
        let expected: Vec<(&str, Vec<(Cell, Decimal)>)> = expected
            .iter()
            .map(|(owner, shares)| {
                let points = ["2026-11", "2026-12", "2027-01"].into_iter().zip(shares);
                let points = points
                    .map(|(statement, share)| (text(statement), share.parse().expect("a decimal")));
                (*owner, points.collect())
            })
            .collect();
        assert_eq!(series, expected);
    }

    #[test]
    fn a_statement_that_matches_but_has_a_fallback_row_needs_attention() {
        let mut transactions = december();
        transactions.pop();
        transactions.extend([
            buying(tx((2026, 12, 14), "cinema"), "60.00"),
            matching_payment(),
        ]);

        let report = report(transactions, "overview");

        let row = row(&report, "2026-12");
        assert_eq!(
            (&row.cells[4], &row.cells[5], row.tone),
            (&money("0"), &text("Needs attention"), Tone::Warn)
        );
    }

    #[rstest]
    #[case::closed_last((2027, 1, 2), december(), "2026-12", "Not yet paid", Tone::Neutral)]
    #[case::on_the_next_close_day(
        (2027, 1, 15), december(), "2026-12", "Not yet paid", Tone::Neutral
    )]
    #[case::after_the_next_close((2027, 1, 16), december(), "2026-12", "Not yet paid", Tone::Warn)]
    #[case::empty((2027, 1, 16), november().into(), "2026-12", "Nothing to pay", Tone::Neutral)]
    #[case::empty_after_an_unpaid_one(
        (2027, 1, 16), december(), "2027-01", "Not yet paid", Tone::Neutral
    )]
    #[case::in_credit(
        (2027, 1, 16),
        vec![buying(processed((2026, 12, 3), "refund"), "-12.00")],
        "2026-12", "Nothing to pay", Tone::Neutral
    )]
    #[case::covered_by_a_carried_credit(
        (2027, 1, 16),
        vec![
            buying(processed((2026, 11, 3), "refund"), "-20.00"),
            buying(processed((2026, 12, 3), "groceries"), "20.00"),
        ],
        "2026-12", "Nothing to pay", Tone::Neutral
    )]
    fn an_unpaid_statement_says_whether_a_payment_is_due(
        #[case] today: (i32, u8, u8),
        #[case] transactions: Vec<Tx>,
        #[case] statement: &str,
        #[case] status: &str,
        #[case] tone: Tone,
    ) {
        let ledger = ledger_on(today, transactions);

        let overview = run(&ledger, "overview").expect("the overview renders");
        let report = run(&ledger, statement).expect("the statement renders");

        let row = row(&overview, statement);
        assert_eq!((&row.cells[5], row.tone), (&text(status), tone));
        assert_eq!(report.subtitle.as_deref(), Some(status));
    }

    #[rstest]
    #[case::the_conflict_row(
        Some(buying(processed((2026, 12, 3), "disputed"), "500.00").tag("alex").tag("sam")),
        matching_payment(),
        "-500.00"
    )]
    #[case::another_account(
        None,
        matching_payment().leg(CARD, "80.00").leg("Assets:Total", "-80.00"),
        "80.00"
    )]
    fn the_largest_difference_considers_every_row(
        #[case] purchase: Option<Tx>,
        #[case] payment: Tx,
        #[case] largest: &str,
    ) {
        let transactions = december().into_iter().chain(purchase).chain([payment]);

        let report = report(transactions, "overview");

        let row = row(&report, "2026-12");
        assert_eq!(
            (&row.cells[4], &row.cells[5]),
            (&money(largest), &text("Differs"))
        );
    }

    #[test]
    fn the_overview_warns_once_about_rows_no_statement_can_show() {
        let far = buying(processed((9999, 12, 20), "far"), "8.00");

        let report = report(november().into_iter().chain([far]), "overview");

        assert_eq!(
            report.warnings,
            ["on a statement outside the years 0000 to 9999, which no report shows: 1"]
        );
        let november = table(&report).rows.last().expect("November has a row");
        assert_eq!(november.cells[5], text("Matches"));
    }

    #[rstest]
    #[case::listed_on_it(
        processed((2026, 12, 3), "odd").leg_in(CARD, "-7.00", "USD"),
        ("Needs attention", Tone::Warn),
        "Not yet paid"
    )]
    #[case::listed_on_every_statement(
        buying(processed((9999, 12, 20), "odd"), "8.00"),
        ("Nothing to pay", Tone::Neutral),
        "Nothing to pay"
    )]
    fn a_statement_owing_nothing_is_settled_unless_it_lists_a_row_of_its_own(
        #[case] odd: Tx,
        #[case] (status, tone): (&str, Tone),
        #[case] subtitle: &str,
    ) {
        let ledger = ledger(november().into_iter().chain([odd]));

        let overview = run(&ledger, "overview").expect("the overview renders");
        let report = run(&ledger, "2026-12").expect("the statement renders");

        let row = row(&overview, "2026-12");
        assert_eq!((&row.cells[5], row.tone), (&text(status), tone));
        assert_eq!(report.subtitle.as_deref(), Some(subtitle));
    }

    #[test]
    fn the_overview_with_no_transactions_is_a_note() {
        let report = run(&ledger([]), "overview").expect("the overview renders");

        let note = Note::builder()
            .text("No transactions on Liabilities:Card.")
            .build();
        assert_eq!(blocks(&report).collect::<Vec<_>>(), [&Block::Note(note)]);
    }

    // MARK: Parameters and config

    #[rstest]
    #[case::beneath_it_in_another_case(&["alex", "Sam:Gift"], &[])]
    #[case::a_longer_name(
        &["alex", "samuel"], &["no tag in the ledger matches sam, the tag of Sam"]
    )]
    #[case::none(
        &[],
        &[
            "no tag in the ledger matches alex, the tag of Alex",
            "no tag in the ledger matches sam, the tag of Sam",
        ]
    )]
    fn an_owner_tag_the_ledger_lacks_is_warned_about(
        #[case] held: &[&str],
        #[case] warnings: &[&str],
    ) {
        let ledger = ledger(december()).with_tags(tags(held));

        for statement in ["overview", "2026-12"] {
            let report = run(&ledger, statement).expect("the report renders");

            assert_eq!(report.warnings, warnings, "{statement}");
        }
    }

    /// The choices offered and the default one.
    fn offered(ledger: &MemoryLedger) -> (Vec<String>, String) {
        let info = StatementSplitReport
            .describe(ledger, CONFIG)
            .expect("the ledger is described");
        assert_eq!(info.title, "Card split");
        let [spec] = info.params.as_slice() else {
            panic!("there is one parameter: {info:?}");
        };
        assert_eq!((spec.key.as_str(), spec.required), ("statement", true));
        let (ParamKind::Choice(options), Some(ParamValue::Choice(default))) =
            (&spec.kind, &spec.default)
        else {
            panic!("the parameter is a choice with a default: {spec:?}");
        };
        let values = options.iter().map(|option| option.value.clone()).collect();
        (values, default.clone())
    }

    #[test]
    fn describe_lists_statements_latest_first_after_overview() {
        let november = buying(processed((2026, 11, 3), "earlier"), "20.00");

        let (values, default) = offered(&ledger(december().into_iter().chain([november])));

        assert_eq!(values, ["overview", "2027-01", "2026-12", "2026-11"]);
        assert_eq!(default, "2026-12");
    }

    #[rstest]
    #[case::on_the_close_day((2026, 12, 15), (2026, 11, 3), "2026-11")]
    #[case::on_the_day_after((2026, 12, 16), (2026, 11, 3), "2026-12")]
    #[case::with_only_an_open_statement((2026, 12, 10), (2026, 12, 3), "overview")]
    fn the_default_is_the_latest_statement_that_has_closed(
        #[case] today: (i32, u8, u8),
        #[case] bought_on: (i32, u8, u8),
        #[case] expected: &str,
    ) {
        let purchase = buying(processed(bought_on, "groceries"), "20.00");

        let (_, default) = offered(&ledger_on(today, [purchase]));

        assert_eq!(default, expected);
    }

    #[test]
    fn describe_with_no_card_transactions_offers_only_the_overview() {
        assert_eq!(
            offered(&ledger([])),
            (vec!["overview".to_owned()], "overview".to_owned())
        );
    }

    #[rstest]
    #[case::no_account(CARD)]
    #[case::no_funding("Assets:Bank:Offset")]
    #[case::no_envelope(SAM)]
    fn a_config_naming_a_missing_account_is_refused(#[case] missing: &str) {
        let held = accounts().into_iter().filter(|held| held.path != missing);
        let ledger = ledger(december()).with_accounts(held.collect());
        let refusal =
            ReportError::InvalidConfig(format!("account `{missing}` is not in the ledger"));

        assert_eq!(run(&ledger, "2026-12"), Err(refusal.clone()));
        assert_eq!(StatementSplitReport.describe(&ledger, CONFIG), Err(refusal));
    }

    #[test]
    fn a_card_path_is_escaped_in_the_query() {
        let mut held = accounts();
        held[0].path = r#"Liabilities:The "Gold\Blue" Card"#.to_owned();
        let config = CONFIG.replace("Liabilities:Card", r#"Liabilities:The \"Gold\\Blue\" Card"#);
        let ledger = ledger([])
            .with_accounts(held)
            .with_query(r#"account:="Liabilities:The \"Gold\\Blue\" Card""#, vec![]);

        let info = StatementSplitReport.describe(&ledger, &config);

        assert!(info.is_ok(), "{info:?}");
    }

    #[test]
    fn a_card_without_a_commodity_is_refused() {
        let mut held = accounts();
        held[0].commodities.clear();

        assert_eq!(
            run(&ledger(december()).with_accounts(held), "2026-12"),
            Err(ReportError::InvalidConfig(
                "account `Liabilities:Card` lists no commodity; add one in the account's settings"
                    .to_owned()
            ))
        );
    }

    #[test]
    fn a_statement_outside_the_choices_is_an_invalid_param() {
        let refusal = run(&ledger(december()), "1999-01");

        assert!(
            matches!(&refusal, Err(ReportError::InvalidParam(message)) if message.contains("1999-01")),
            "{refusal:?}"
        );
    }
}
