//! The report document: sections of typed blocks.

use crate::Amount;
use crate::Date;
use crate::Decimal;

/// The document a report returns.
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Report {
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
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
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
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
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
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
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

/// One value the host formats. A plugin never formats money or dates.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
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
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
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
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Align {
    /// The leading edge.
    #[default]
    Start,
    /// The trailing edge, as figures do.
    End,
}

/// A table column.
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Column {
    /// The heading of the column.
    #[builder(into)]
    pub label: String,
    /// Which edge the column's cells line up on.
    #[builder(default)]
    pub align: Align,
}

/// A table row.
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Row {
    /// One cell per column. The host fails a run with a ragged row.
    #[builder(default)]
    pub cells: Vec<Cell>,
    /// How the row reads.
    #[builder(default)]
    pub tone: Tone,
    /// The [`Group::key`] of a transaction group in the same report, which a
    /// surface can jump to.
    #[builder(into)]
    pub target: Option<String>,
}

/// Rows under headed columns.
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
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
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Point {
    /// Where the value sits: text or a date, except in a share chart.
    pub x: Cell,
    /// The value.
    pub y: Decimal,
}

/// A named run of points.
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Series {
    /// The name of the series.
    #[builder(into)]
    pub label: String,
    /// The points, in order.
    #[builder(default)]
    pub points: Vec<Point>,
}

/// A chart. [`ChartKind::Pie`] and [`ChartKind::SplitBar`] take one series of
/// non-negative points with a non-zero sum. Every series of another kind lists
/// the same `x` values in the same order. The host fails a run that breaks
/// either rule.
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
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
    #[builder(into)]
    pub unit: Option<String>,
}

/// One transaction of a group.
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Item {
    /// A transaction id.
    #[builder(into)]
    pub transaction: String,
    /// The posting ids the report is about. Empty means the whole transaction.
    #[builder(default)]
    pub postings: Vec<String>,
    /// The figure this report counts for the item.
    pub amount: Option<Amount>,
    /// A remark shown with the item.
    #[builder(into)]
    pub note: Option<String>,
}

/// A set of transactions under one heading.
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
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
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct TransactionGroups {
    /// The heading of the block.
    #[builder(into)]
    pub title: Option<String>,
    /// The groups, in order.
    #[builder(default)]
    pub groups: Vec<Group>,
}

/// Plain text, no markup.
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Note {
    /// The text.
    #[builder(into)]
    pub text: String,
    /// How the note reads.
    #[builder(default)]
    pub tone: Tone,
}
