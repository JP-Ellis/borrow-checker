//! The report document and the checks the host runs on it.

use core::hash::BuildHasher;
use std::borrow::Cow;
use std::collections::HashSet;

use bc_models::Amount;
use bc_models::CommodityCode;
use bc_models::PostingId;
use bc_models::TransactionId;
use jiff::civil::Date;
use rust_decimal::Decimal;

use super::Error;

/// How many items the groups of a document may list together. Each item shows
/// its whole transaction, so the reply can be far larger than the document.
const MAX_ITEMS: usize = 100_000;

/// How many characters of a plugin's text a message quotes.
const MAX_QUOTED_CHARS: usize = 64;

/// The document a report returns.
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
pub struct Document {
    /// The heading of the report.
    #[builder(into)]
    pub title: String,
    /// A line under the title.
    #[builder(into)]
    pub subtitle: Option<String>,
    /// The body, in order.
    #[builder(default)]
    pub sections: Vec<Section>,
    /// Problems with the data that the reader should know about.
    #[builder(default)]
    pub warnings: Vec<String>,
}

/// A titled run of blocks.
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// The heading of the section.
    #[builder(into)]
    pub title: Option<String>,
    /// A surface that can fold sections starts this one folded.
    #[builder(default)]
    pub collapsed: bool,
    /// The contents, in order.
    #[builder(default)]
    pub blocks: Vec<Block>,
}

/// One piece of a section. No block holds a block.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// A row of headline figures.
    Stats(Vec<Stat>),
    /// A table.
    Table(Table),
    /// A chart.
    Chart(Chart),
    /// Sets of transactions.
    Transactions(TransactionGroups),
    /// A line of text.
    Note(Note),
}

/// How a value reads. A surface shows it as colour and as a mark that does
/// not depend on colour.
#[non_exhaustive]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// Nothing to remark on.
    #[default]
    Neutral,
    /// A welcome figure.
    Good,
    /// Worth a look.
    Warn,
    /// A problem.
    Bad,
}

/// One value the host formats.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cell {
    /// Nothing.
    Empty,
    /// Plain text.
    Text(String),
    /// A monetary amount.
    Amount(Amount),
    /// A bare number.
    Number(Decimal),
    /// A fraction: `0.25` shows as 25%.
    Percent(Decimal),
    /// A calendar date.
    Date(Date),
    /// An account path.
    Account(String),
    /// A tag path.
    Tag(String),
}

/// A headline figure.
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
pub struct Stat {
    /// What the figure is.
    #[builder(into)]
    pub label: String,
    /// The figure.
    pub value: Cell,
    /// How the figure reads.
    #[builder(default)]
    pub tone: Tone,
}

/// Which edge a column's cells line up on.
#[non_exhaustive]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    /// The leading edge.
    #[default]
    Start,
    /// The trailing edge, as figures do.
    End,
}

/// A table column.
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
pub struct Column {
    /// The heading of the column.
    #[builder(into)]
    pub label: String,
    /// Which edge the column's cells line up on.
    #[builder(default)]
    pub align: Align,
}

/// A table row.
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// One cell per column.
    #[builder(default)]
    pub cells: Vec<Cell>,
    /// How the row reads.
    #[builder(default)]
    pub tone: Tone,
    /// The [`Group::key`] of a transaction group in the same document, which a
    /// surface can jump to.
    #[builder(into)]
    pub target: Option<String>,
}

/// Rows under headed columns.
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// The heading of the table.
    #[builder(into)]
    pub title: Option<String>,
    /// The columns, in order.
    #[builder(default)]
    pub columns: Vec<Column>,
    /// The rows, in order.
    #[builder(default)]
    pub rows: Vec<Row>,
    /// A closing row, such as totals.
    pub footer: Option<Row>,
}

/// How a chart plots its series.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartKind {
    /// Bars side by side.
    Bar,
    /// Bars stacked by series.
    StackedBar,
    /// A line per series.
    Line,
    /// A filled area per series.
    Area,
    /// One series' points as shares of their sum.
    Pie,
    /// One horizontal bar divided by share.
    SplitBar,
}

/// One value of a series.
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
pub struct Point {
    /// Where the value sits: text or a date, except in a share chart.
    pub x: Cell,
    /// The value.
    pub y: Decimal,
}

/// A named run of points.
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
pub struct Series {
    /// The name of the series.
    #[builder(into)]
    pub label: String,
    /// The points, in order.
    #[builder(default)]
    pub points: Vec<Point>,
}

/// A chart.
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
pub struct Chart {
    /// The heading of the chart.
    #[builder(into)]
    pub title: Option<String>,
    /// How the series are plotted.
    pub kind: ChartKind,
    /// The data.
    #[builder(default)]
    pub series: Vec<Series>,
    /// The commodity of [`Point::y`].
    pub unit: Option<CommodityCode>,
}

/// One transaction of a group.
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// The transaction.
    pub transaction: TransactionId,
    /// The postings the report is about. Empty means the whole transaction.
    #[builder(default)]
    pub postings: Vec<PostingId>,
    /// The figure this report counts for the item.
    pub amount: Option<Amount>,
    /// A remark shown with the item.
    #[builder(into)]
    pub note: Option<String>,
}

/// A set of transactions under one heading.
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// What a [`Row::target`] names.
    #[builder(into)]
    pub key: String,
    /// The heading of the group.
    #[builder(into)]
    pub label: String,
    /// The total shown for the group.
    pub total: Option<Amount>,
    /// The transactions, in order.
    #[builder(default)]
    pub items: Vec<Item>,
}

/// Sets of transactions, which the host renders with their details.
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
pub struct TransactionGroups {
    /// The heading of the block.
    #[builder(into)]
    pub title: Option<String>,
    /// The groups, in order.
    #[builder(default)]
    pub groups: Vec<Group>,
}

/// Plain text, no markup.
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
pub struct Note {
    /// The text.
    #[builder(into)]
    pub text: String,
    /// How the note reads.
    #[builder(default)]
    pub tone: Tone,
}

/// Checks the rules a document must satisfy before a surface renders it.
///
/// # Arguments
///
/// * `plugin` - The name of the plugin that returned the document.
/// * `document` - The document to check.
/// * `known` - The ids among [`transaction_ids`] that the ledger holds.
///
/// # Errors
///
/// Returns [`Error::Plugin`], naming `plugin`, when the groups list more than
/// 100,000 items together, a transaction id is not in `known`, two transaction
/// groups share a key, a row targets no group, a row or footer does not have
/// one cell per column, or a chart's series break the rules of its kind.
#[inline]
pub fn validate_document<S>(
    plugin: &str,
    document: &Document,
    known: &HashSet<TransactionId, S>,
) -> Result<(), Error>
where
    S: BuildHasher,
{
    check_document(document, known)
        .map_err(|problem| Error::Plugin(format!("plugin `{plugin}`: {problem}")))
}

/// The transactions the document's groups list, each once, in order of first
/// appearance.
#[inline]
#[must_use = "lists the ids and changes nothing"]
pub fn transaction_ids(document: &Document) -> Vec<TransactionId> {
    let mut seen = HashSet::new();
    groups(document)
        .flat_map(|group| &group.items)
        .map(|item| &item.transaction)
        .filter(|&id| seen.insert(id))
        .cloned()
        .collect()
}

/// Shortens a plugin's text to what a message can quote.
///
/// # Arguments
///
/// * `text` - The text, of any length.
///
/// # Returns
///
/// The first 64 characters and a `…`, or all of a text that is no longer.
#[inline]
#[must_use = "returns the shortened text and changes nothing"]
pub fn excerpt(text: &str) -> Cow<'_, str> {
    text.char_indices()
        .nth(MAX_QUOTED_CHARS)
        .and_then(|(end, _)| text.get(..end))
        .map_or(Cow::Borrowed(text), |kept| Cow::Owned(format!("{kept}…")))
}

/// Every block of the document, in order.
fn blocks(document: &Document) -> impl Iterator<Item = &Block> {
    document.sections.iter().flat_map(|section| &section.blocks)
}

/// Every transaction group of the document, in order.
fn groups(document: &Document) -> impl Iterator<Item = &Group> {
    blocks(document)
        .filter_map(|block| match block {
            Block::Transactions(transactions) => Some(&transactions.groups),
            Block::Stats(_) | Block::Table(_) | Block::Chart(_) | Block::Note(_) => None,
        })
        .flatten()
}

/// The checks of [`validate_document`], with the problem not yet attributed.
fn check_document<S>(document: &Document, known: &HashSet<TransactionId, S>) -> Result<(), String>
where
    S: BuildHasher,
{
    let items: usize = groups(document).map(|group| group.items.len()).sum();
    if items > MAX_ITEMS {
        return Err(format!(
            "the document lists {items} items, and the limit is {MAX_ITEMS}"
        ));
    }
    let mut keys = HashSet::new();
    for group in groups(document) {
        if !keys.insert(group.key.as_str()) {
            return Err(format!(
                "two transaction groups share the key `{}`",
                excerpt(&group.key)
            ));
        }
    }
    if let Some(id) = transaction_ids(document)
        .iter()
        .find(|id| !known.contains(id))
    {
        return Err(format!("transaction `{id}` is not in the ledger"));
    }
    for block in blocks(document) {
        match block {
            Block::Table(table) => check_table(table, &keys)?,
            Block::Chart(chart) => check_chart(chart)?,
            Block::Stats(_) | Block::Transactions(_) | Block::Note(_) => {}
        }
    }
    Ok(())
}

/// Checks the cell counts and row targets of a table.
fn check_table(table: &Table, keys: &HashSet<&str>) -> Result<(), String> {
    let columns = table.columns.len();
    let rows = table.rows.iter().map(|row| ("row", row));
    for (kind, row) in rows.chain(table.footer.iter().map(|row| ("footer", row))) {
        let cells = row.cells.len();
        if cells != columns {
            return Err(format!(
                "a table {kind} has {cells} cells for {columns} columns"
            ));
        }
        if let Some(target) = &row.target
            && !keys.contains(target.as_str())
        {
            return Err(format!(
                "table {kind} targets `{}`, which names no transaction group",
                excerpt(target)
            ));
        }
    }
    Ok(())
}

/// Checks a chart's series against the rules of its kind.
fn check_chart(chart: &Chart) -> Result<(), String> {
    match chart.kind {
        ChartKind::Pie => check_shares("pie", &chart.series),
        ChartKind::SplitBar => check_shares("split-bar", &chart.series),
        ChartKind::Bar | ChartKind::StackedBar | ChartKind::Line | ChartKind::Area => {
            check_axis(&chart.series)
        }
    }
}

/// Checks the one series of a chart that shows shares of a sum.
fn check_shares(kind: &str, series: &[Series]) -> Result<(), String> {
    let [only] = series else {
        return Err(format!("a {kind} chart takes exactly one series"));
    };
    if only.points.iter().any(|point| point.y < Decimal::ZERO) {
        return Err(format!("a {kind} chart has a negative point"));
    }
    // No point is negative, so the sum is zero only when every point is.
    if only.points.iter().all(|point| point.y.is_zero()) {
        return Err(format!("a {kind} chart's points sum to zero"));
    }
    Ok(())
}

/// Checks the `x` values of a chart that plots its series over them.
fn check_axis(series: &[Series]) -> Result<(), String> {
    let mut text = false;
    let mut dates = false;
    for point in series.iter().flat_map(|one| &one.points) {
        match point.x {
            Cell::Text(_) => text = true,
            Cell::Date(_) => dates = true,
            Cell::Empty
            | Cell::Amount(_)
            | Cell::Number(_)
            | Cell::Percent(_)
            | Cell::Account(_)
            | Cell::Tag(_) => {
                return Err("a chart's x values are neither text nor dates".to_owned());
            }
        }
    }
    if text && dates {
        return Err("a chart's x values mix text and dates".to_owned());
    }
    let mut rest = series.iter();
    if let Some(first) = rest.next()
        && rest.any(|other| {
            !other
                .points
                .iter()
                .map(|point| &point.x)
                .eq(first.points.iter().map(|point| &point.x))
        })
    {
        return Err("a chart's series do not share the same x values".to_owned());
    }
    Ok(())
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use core::str::FromStr as _;
    use std::collections::HashSet;

    use bc_models::TransactionId;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;

    use super::*;

    fn known_id() -> TransactionId {
        TransactionId::from_str("transaction_01h455vb4pex5vsknk084sn02q").expect("a valid id")
    }

    fn document(blocks: Vec<Block>) -> Document {
        Document::builder()
            .title("Demo")
            .sections(vec![Section::builder().blocks(blocks).build()])
            .build()
    }

    fn row(cells: usize) -> Row {
        Row::builder().cells(vec![Cell::Empty; cells]).build()
    }

    fn table(rows: Vec<Row>, footer: Option<Row>) -> Block {
        let column = |label: &str| Column::builder().label(label).build();
        Block::Table(
            Table::builder()
                .columns(vec![column("a"), column("b"), column("c")])
                .rows(rows)
                .maybe_footer(footer)
                .build(),
        )
    }

    fn series(points: Vec<(Cell, Decimal)>) -> Series {
        Series::builder()
            .label("s")
            .points(
                points
                    .into_iter()
                    .map(|(x, y)| Point::builder().x(x).y(y).build())
                    .collect(),
            )
            .build()
    }

    fn chart(kind: ChartKind, series: Vec<Series>) -> Block {
        Block::Chart(Chart::builder().kind(kind).series(series).build())
    }

    fn text(x: &str) -> Cell {
        Cell::Text(x.into())
    }

    fn groups(keys: &[&str], transaction: &TransactionId) -> Block {
        let group = |key: &&str| {
            Group::builder()
                .key(*key)
                .label(*key)
                .items(vec![
                    Item::builder().transaction(transaction.clone()).build(),
                ])
                .build()
        };
        Block::Transactions(
            TransactionGroups::builder()
                .groups(keys.iter().map(group).collect())
                .build(),
        )
    }

    #[rstest]
    #[case::unknown_id(
        groups(&["alex"], &TransactionId::from_str("transaction_01h455vb4pex5vsknk084sn02r").expect("a valid id")),
        "plugin `demo`: transaction `transaction_01h455vb4pex5vsknk084sn02r` is not in the ledger"
    )]
    #[case::dangling_target(
        table(vec![Row::builder().cells(vec![Cell::Empty; 3]).target("ghost").build()], None),
        "plugin `demo`: table row targets `ghost`, which names no transaction group"
    )]
    #[case::long_target(
        table(vec![Row::builder().cells(vec![Cell::Empty; 3]).target("é".repeat(65)).build()], None),
        &format!("plugin `demo`: table row targets `{}…`, which names no transaction group", "é".repeat(64))
    )]
    #[case::ragged_row(
        table(vec![row(2)], None),
        "plugin `demo`: a table row has 2 cells for 3 columns"
    )]
    #[case::ragged_footer(
        table(vec![row(3)], Some(row(4))),
        "plugin `demo`: a table footer has 4 cells for 3 columns"
    )]
    #[case::share_chart_two_series(
        chart(ChartKind::Pie, vec![series(vec![(text("a"), dec!(1))]), series(vec![(text("a"), dec!(1))])]),
        "plugin `demo`: a pie chart takes exactly one series"
    )]
    #[case::share_chart_negative(
        chart(ChartKind::SplitBar, vec![series(vec![(text("a"), dec!(2)), (text("b"), dec!(-1))])]),
        "plugin `demo`: a split-bar chart has a negative point"
    )]
    #[case::share_chart_zero_sum(
        chart(ChartKind::Pie, vec![series(vec![(text("a"), dec!(0))])]),
        "plugin `demo`: a pie chart's points sum to zero"
    )]
    #[case::mixed_x(
        chart(ChartKind::Bar, vec![series(vec![(text("a"), dec!(1)), (Cell::Date(date(2026, 7, 1)), dec!(1))])]),
        "plugin `demo`: a chart's x values mix text and dates"
    )]
    #[case::x_neither_text_nor_date(
        chart(ChartKind::Line, vec![series(vec![(Cell::Number(dec!(1)), dec!(1))])]),
        "plugin `demo`: a chart's x values are neither text nor dates"
    )]
    #[case::series_x_differ(
        chart(ChartKind::Area, vec![series(vec![(text("a"), dec!(1))]), series(vec![(text("b"), dec!(1))])]),
        "plugin `demo`: a chart's series do not share the same x values"
    )]
    #[case::duplicate_group_key(
        groups(&["alex", "alex"], &known_id()),
        "plugin `demo`: two transaction groups share the key `alex`"
    )]
    #[case::long_duplicate_group_key(
        groups(&["é".repeat(65).as_str(); 2], &known_id()),
        &format!("plugin `demo`: two transaction groups share the key `{}…`", "é".repeat(64))
    )]
    fn validate_document_refuses(#[case] block: Block, #[case] message: &str) {
        let known = HashSet::from([known_id()]);
        let error =
            validate_document("demo", &document(vec![block]), &known).expect_err("a faulty block");
        assert_eq!(error.to_string(), message);
    }

    #[rstest]
    #[case::at_the_limit(50_000, Ok(()))]
    #[case::over_the_limit(
        50_001,
        Err("plugin `demo`: the document lists 100001 items, and the limit is 100000".to_owned())
    )]
    fn the_items_of_all_groups_count_towards_the_limit(
        #[case] second: usize,
        #[case] expected: Result<(), String>,
    ) {
        let group = |key: &str, count: usize| {
            let item = Item::builder().transaction(known_id()).build();
            Group::builder()
                .key(key)
                .label(key)
                .items(vec![item; count])
                .build()
        };
        let block =
            |listed| Block::Transactions(TransactionGroups::builder().groups(vec![listed]).build());
        let crowded = document(vec![
            block(group("alex", 50_000)),
            block(group("sam", second)),
        ]);

        let checked = validate_document("demo", &crowded, &HashSet::from([known_id()]));

        assert_eq!(checked.map_err(|e| e.to_string()), expected);
    }

    #[test]
    fn a_well_formed_document_with_every_block_kind_passes() {
        let mut targeted = row(3);
        targeted.target = Some("alex".into());
        let points = || {
            vec![
                (Cell::Date(date(2026, 7, 1)), dec!(1)),
                (Cell::Date(date(2026, 8, 1)), dec!(-2)),
            ]
        };
        let well_formed = document(vec![
            Block::Stats(vec![
                Stat::builder().label("Total").value(Cell::Empty).build(),
            ]),
            table(vec![targeted], Some(row(3))),
            chart(
                ChartKind::StackedBar,
                vec![series(points()), series(points())],
            ),
            chart(
                ChartKind::SplitBar,
                vec![series(vec![(text("a"), dec!(0)), (text("b"), dec!(1))])],
            ),
            groups(&["alex", "sam"], &known_id()),
            Block::Note(Note::builder().text("done").build()),
        ]);

        validate_document("demo", &well_formed, &HashSet::from([known_id()]))
            .expect("the document is well formed");
        assert_eq!(transaction_ids(&well_formed), vec![known_id()]);
    }
}
