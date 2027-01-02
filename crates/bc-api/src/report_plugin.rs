//! Report plugin types: saved definitions, what a report declares about its
//! parameters, and the document a run returns.

use jiff::civil::Date;
use rust_decimal::Decimal;
use rust_decimal::RoundingStrategy;
use serde::Deserialize;
use serde::Serialize;
use ts_rs::TS;

use crate::Amount;
use crate::Transaction;

// MARK: Definitions

/// A saved report definition, as a list shows it.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ReportDefinitionInfo {
    /// The definition's ID.
    #[builder(into)]
    pub id: String,
    /// The definition's unique name.
    #[builder(into)]
    pub name: String,
    /// The reporter the definition names, loaded or not.
    #[builder(into)]
    pub reporter: String,
    /// Whether the reporter is loaded.
    pub installed: bool,
    /// When the definition was created.
    #[ts(as = "crate::typescript::IsoTimestamp")]
    pub created_at: jiff::Timestamp,
}

/// One report definition with its configuration.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ReportDefinitionDetail {
    /// The definition's ID.
    #[builder(into)]
    pub id: String,
    /// The definition's unique name.
    #[builder(into)]
    pub name: String,
    /// The reporter the definition names, loaded or not.
    #[builder(into)]
    pub reporter: String,
    /// The reporter configuration.
    ///
    /// JavaScript rounds an integer past 2^53 when it parses this.
    #[ts(type = "Record<string, unknown>")]
    pub config: serde_json::Value,
    /// When the definition was created.
    #[ts(as = "crate::typescript::IsoTimestamp")]
    pub created_at: jiff::Timestamp,
}

// MARK: Parameters

/// What a report is and the parameters a run takes.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ReportInfo {
    /// The name shown for the report.
    #[builder(into)]
    pub title: String,
    /// One line saying what the report answers.
    #[builder(into)]
    pub description: String,
    /// The parameters, in the order to ask for them.
    #[builder(default)]
    pub params: Vec<ReportParamSpec>,
}

/// One parameter of a run.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ReportParamSpec {
    /// What the value is filed under.
    #[builder(into)]
    pub key: String,
    /// What a person sees.
    #[builder(into)]
    pub label: String,
    /// A run without a value is refused.
    #[builder(default)]
    pub required: bool,
    /// What the parameter accepts.
    pub kind: ReportParamKind,
    /// The value of a parameter the caller omits.
    pub default: Option<ReportParamValue>,
}

/// What a parameter accepts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ReportParamKind {
    /// A string.
    Text,
    /// A calendar date.
    Date,
    /// Two dates, inclusive start and exclusive end.
    Range,
    /// An account.
    Account,
    /// A tag.
    Tag,
    /// A flag.
    Boolean,
    /// One value out of a listed set.
    Choice(Vec<ReportChoice>),
}

/// One value a [`ReportParamKind::Choice`] offers.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ReportChoice {
    /// What the run receives.
    #[builder(into)]
    pub value: String,
    /// What a person sees.
    #[builder(into)]
    pub label: String,
}

/// The value of a parameter, in the variant of its [`ReportParamKind`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[expect(
    clippy::exhaustive_enums,
    reason = "a new kind of value must fail to compile where the engine reads one"
)]
pub enum ReportParamValue {
    /// A string.
    Text(String),
    /// A calendar date.
    Date(#[ts(as = "crate::typescript::IsoDate")] Date),
    /// A span of days.
    Range {
        /// The first day.
        #[ts(as = "crate::typescript::IsoDate")]
        from: Date,
        /// The day after the last.
        #[ts(as = "crate::typescript::IsoDate")]
        until: Date,
    },
    /// An account's colon path, such as `Expenses:Food`.
    Account(String),
    /// A tag's colon path, such as `trip:example`.
    Tag(String),
    /// A flag.
    Boolean(bool),
    /// The [`ReportChoice::value`] of one listed option.
    Choice(String),
}

// MARK: Document

/// The document a report returns. Every text in it is plain, without markup.
#[derive(bon::Builder, Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ReportDocument {
    /// The heading of the report.
    #[builder(into)]
    pub title: String,
    /// A line under the title.
    #[builder(into)]
    pub subtitle: Option<String>,
    /// The body, in order.
    #[builder(default)]
    pub sections: Vec<ReportSection>,
    /// Problems with the data that the reader should know about.
    #[builder(default)]
    pub warnings: Vec<String>,
}

/// A titled run of blocks.
#[derive(bon::Builder, Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ReportSection {
    /// The heading of the section.
    #[builder(into)]
    pub title: Option<String>,
    /// A surface that can fold sections starts this one folded.
    #[builder(default)]
    pub collapsed: bool,
    /// The contents, in order.
    #[builder(default)]
    pub blocks: Vec<ReportBlock>,
}

/// One piece of a section. No block holds a block.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ReportBlock {
    /// A row of headline figures.
    Stats(Vec<ReportStat>),
    /// A table.
    Table(ReportTable),
    /// A chart.
    Chart(ReportChart),
    /// Sets of transactions.
    Transactions(ReportTransactionGroups),
    /// A line of text.
    Note(ReportNote),
}

/// How a value reads. A surface shows it as colour and as a mark that does not
/// depend on colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ReportTone {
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

/// One value the surface formats.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ReportCell {
    /// Nothing.
    Empty,
    /// Plain text.
    Text(String),
    /// A monetary amount.
    Amount(Amount),
    /// A bare number.
    Number(#[ts(as = "crate::typescript::DecimalString")] Decimal),
    /// A fraction: `0.25` shows as 25%.
    Percent(#[ts(as = "crate::typescript::DecimalString")] Decimal),
    /// A calendar date.
    Date(#[ts(as = "crate::typescript::IsoDate")] Date),
    /// An account's display path, joined by `" :: "`.
    Account(String),
    /// A tag's colon path, such as `trip:example`.
    Tag(String),
}

/// The text of a [`ReportCell::Percent`]: the fraction as a percentage with at
/// most two decimals, `0.125` as `12.5%`.
///
/// A fraction too large to multiply reads as `<fraction> × 100%`.
#[must_use = "returns the text without displaying it"]
pub fn percent_text(fraction: Decimal) -> String {
    fraction.checked_mul(Decimal::ONE_HUNDRED).map_or_else(
        || format!("{fraction} × 100%"),
        |percent| {
            let rounded = percent.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
            format!("{}%", rounded.normalize())
        },
    )
}

/// A headline figure.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ReportStat {
    /// What the figure is.
    #[builder(into)]
    pub label: String,
    /// The figure.
    pub value: ReportCell,
    /// How the figure reads.
    #[builder(default)]
    pub tone: ReportTone,
}

/// Which edge a column's cells line up on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ReportAlign {
    /// The leading edge.
    #[default]
    Start,
    /// The trailing edge, as figures do.
    End,
}

/// A table column.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ReportColumn {
    /// The heading of the column.
    #[builder(into)]
    pub label: String,
    /// Which edge the column's cells line up on.
    #[builder(default)]
    pub align: ReportAlign,
}

/// A table row.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ReportRow {
    /// One cell per column.
    #[builder(default)]
    pub cells: Vec<ReportCell>,
    /// How the row reads.
    #[builder(default)]
    pub tone: ReportTone,
    /// The [`ReportGroup::key`] of a transaction group in the same document, which
    /// a surface can jump to.
    #[builder(into)]
    pub target: Option<String>,
}

/// Rows under headed columns.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ReportTable {
    /// The heading of the table.
    #[builder(into)]
    pub title: Option<String>,
    /// The columns, in order.
    #[builder(default)]
    pub columns: Vec<ReportColumn>,
    /// The rows, in order.
    #[builder(default)]
    pub rows: Vec<ReportRow>,
    /// A closing row, such as totals.
    pub footer: Option<ReportRow>,
}

/// How a chart plots its series.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ReportChartKind {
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
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ReportPoint {
    /// Where the value sits: text or a date, except in a share chart.
    pub x: ReportCell,
    /// The value.
    #[ts(as = "crate::typescript::DecimalString")]
    pub y: Decimal,
}

/// A named run of points.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ReportSeries {
    /// The name of the series.
    #[builder(into)]
    pub label: String,
    /// The points, in order.
    #[builder(default)]
    pub points: Vec<ReportPoint>,
}

/// A chart.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ReportChart {
    /// The heading of the chart.
    #[builder(into)]
    pub title: Option<String>,
    /// How the series are plotted.
    pub kind: ReportChartKind,
    /// The data.
    #[builder(default)]
    pub series: Vec<ReportSeries>,
    /// The currency code of every [`ReportPoint::y`], or `None` for bare numbers.
    #[builder(into)]
    pub unit: Option<String>,
}

/// One transaction of a group.
#[derive(bon::Builder, Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ReportItem {
    /// The transaction.
    pub transaction: Transaction,
    /// The IDs of the postings the report is about. Empty means the whole
    /// transaction.
    #[builder(default)]
    pub postings: Vec<String>,
    /// The figure this report counts for the item.
    pub amount: Option<Amount>,
    /// A remark shown with the item.
    #[builder(into)]
    pub note: Option<String>,
}

/// A set of transactions under one heading.
#[derive(bon::Builder, Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ReportGroup {
    /// What a [`ReportRow::target`] names.
    #[builder(into)]
    pub key: String,
    /// The heading of the group.
    #[builder(into)]
    pub label: String,
    /// The total shown for the group.
    pub total: Option<Amount>,
    /// The transactions, in order.
    #[builder(default)]
    pub items: Vec<ReportItem>,
}

/// Sets of transactions.
#[derive(bon::Builder, Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ReportTransactionGroups {
    /// The heading of the block.
    #[builder(into)]
    pub title: Option<String>,
    /// The groups, in order.
    #[builder(default)]
    pub groups: Vec<ReportGroup>,
}

/// Plain text, no markup.
#[derive(bon::Builder, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct ReportNote {
    /// The text.
    #[builder(into)]
    pub text: String,
    /// How the note reads.
    #[builder(default)]
    pub tone: ReportTone,
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use core::fmt::Debug;

    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal_macros::dec;
    use serde::de::DeserializeOwned;
    use serde_json::json;

    use super::*;
    use crate::Reconciliation;

    /// Serialises `dto`, checks it decodes back unchanged, and returns the JSON.
    fn round_trip<T>(dto: &T) -> serde_json::Value
    where
        T: Serialize + DeserializeOwned + PartialEq + Debug,
    {
        let json = serde_json::to_value(dto).expect("ser");
        let back: T = serde_json::from_value(json.clone()).expect("de");
        assert_eq!(&back, dto);
        json
    }

    fn text(value: &str) -> ReportCell {
        ReportCell::Text(value.to_owned())
    }

    fn column(label: &str, align: ReportAlign) -> ReportColumn {
        ReportColumn::builder().label(label).align(align).build()
    }

    fn haircut() -> Transaction {
        Transaction::new(
            "transaction_1",
            date(2026, 7, 15),
            "Haircut",
            vec![],
            Reconciliation::Reconciled,
            vec![],
            vec![],
            vec![],
            true,
        )
    }

    fn table() -> ReportTable {
        ReportTable::builder()
            .title("Owed")
            .columns(vec![
                column("Person", ReportAlign::Start),
                column("Owes", ReportAlign::End),
            ])
            .rows(vec![
                ReportRow::builder()
                    .cells(vec![
                        text("Alex"),
                        ReportCell::Amount(Amount::new(dec!(55.00), "AUD")),
                    ])
                    .tone(ReportTone::Warn)
                    .target("alex")
                    .build(),
            ])
            .footer(
                ReportRow::builder()
                    .cells(vec![text("Total"), ReportCell::Empty])
                    .build(),
            )
            .build()
    }

    fn chart() -> ReportChart {
        ReportChart::builder()
            .kind(ReportChartKind::StackedBar)
            .series(vec![
                ReportSeries::builder()
                    .label("Food")
                    .points(vec![
                        ReportPoint::builder()
                            .x(ReportCell::Date(date(2026, 7, 1)))
                            .y(dec!(12.50))
                            .build(),
                    ])
                    .build(),
            ])
            .unit("AUD")
            .build()
    }

    fn transactions() -> ReportTransactionGroups {
        ReportTransactionGroups::builder()
            .groups(vec![
                ReportGroup::builder()
                    .key("alex")
                    .label("Alex")
                    .total(Amount::new(dec!(55.00), "AUD"))
                    .items(vec![
                        ReportItem::builder()
                            .transaction(haircut())
                            .postings(vec!["posting_1".to_owned()])
                            .amount(Amount::new(dec!(55.00), "AUD"))
                            .note("Half each")
                            .build(),
                    ])
                    .build(),
            ])
            .build()
    }

    #[rstest]
    #[case::whole(dec!(0.25), "25%")]
    #[case::one_decimal(dec!(0.125), "12.5%")]
    #[case::hundred(dec!(1), "100%")]
    #[case::negative(dec!(-0.05), "-5%")]
    #[case::two_decimals(dec!(0.333333), "33.33%")]
    #[case::repeating(dec!(0.3333333333333333333333333333), "33.33%")]
    #[case::midpoint(dec!(-0.00125), "-0.13%")]
    #[case::rounds_to_zero(dec!(-0.00001), "0%")]
    #[case::too_large(Decimal::MAX, "79228162514264337593543950335 × 100%")]
    fn a_percent_has_at_most_two_decimals(#[case] fraction: Decimal, #[case] shown: &str) {
        assert_eq!(percent_text(fraction), shown);
    }

    #[test]
    fn document_wire_shape() {
        let dto = ReportDocument::builder()
            .title("Card split")
            .subtitle("July 2026")
            .sections(vec![
                ReportSection::builder()
                    .title("Summary")
                    .collapsed(true)
                    .blocks(vec![
                        ReportBlock::Stats(vec![
                            ReportStat::builder()
                                .label("Share")
                                .value(ReportCell::Percent(dec!(0.25)))
                                .tone(ReportTone::Good)
                                .build(),
                        ]),
                        ReportBlock::Table(table()),
                        ReportBlock::Chart(chart()),
                        ReportBlock::Transactions(transactions()),
                        ReportBlock::Note(ReportNote::builder().text("Settled monthly.").build()),
                    ])
                    .build(),
            ])
            .warnings(vec!["One transaction has no tag.".to_owned()])
            .build();
        insta::assert_json_snapshot!(round_trip(&dto));
    }

    #[rstest]
    #[case::amount(
        ReportCell::Amount(Amount::new(dec!(55.00), "AUD")),
        json!({ "amount": { "value": "55.00", "currency_code": "AUD" } })
    )]
    #[case::empty(ReportCell::Empty, json!("empty"))]
    #[case::number(ReportCell::Number(dec!(1.50)), json!({ "number": "1.50" }))]
    #[case::date(ReportCell::Date(date(2026, 7, 1)), json!({ "date": "2026-07-01" }))]
    #[case::account(
        ReportCell::Account("Expenses :: Food".to_owned()),
        json!({ "account": "Expenses :: Food" })
    )]
    #[case::tag(
        ReportCell::Tag("trip:example".to_owned()),
        json!({ "tag": "trip:example" })
    )]
    fn cell_wire_shape(#[case] cell: ReportCell, #[case] wire: serde_json::Value) {
        assert_eq!(round_trip(&cell), wire);
    }

    #[test]
    fn info_wire_shape() {
        let param = |key: &str, kind, default| {
            ReportParamSpec::builder()
                .key(key)
                .label(key)
                .required(true)
                .kind(kind)
                .maybe_default(default)
                .build()
        };
        let dto = ReportInfo::builder()
            .title("Card split")
            .description("Who owes what on the card.")
            .params(vec![
                param(
                    "owner",
                    ReportParamKind::Choice(vec![
                        ReportChoice::builder().value("alex").label("Alex").build(),
                    ]),
                    Some(ReportParamValue::Choice("alex".to_owned())),
                ),
                param(
                    "period",
                    ReportParamKind::Range,
                    Some(ReportParamValue::Range {
                        from: date(2026, 7, 1),
                        until: date(2026, 8, 1),
                    }),
                ),
                param("card", ReportParamKind::Account, None),
            ])
            .build();
        insta::assert_json_snapshot!(round_trip(&dto));
    }
}
