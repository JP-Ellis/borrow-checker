//! Conversions between the report plugin types and their `bc_api` DTOs.
//!
//! An account cell crosses as a display path, and a tag cell as its colon path.
//! A parameter's account or tag keeps the colon path that a run takes back.

use bc_api::ReportParamValue;

use super::Align;
use super::Block;
use super::Cell;
use super::Chart;
use super::ChartKind;
use super::ChoiceOption;
use super::Column;
use super::Document;
use super::Group;
use super::Info;
use super::Item;
use super::Note;
use super::ParamKind;
use super::ParamSpec;
use super::ParamValue;
use super::Point;
use super::ReportDefinition;
use super::Row;
use super::Section;
use super::Series;
use super::Stat;
use super::Table;
use super::Tone;
use super::TransactionGroups;
use crate::api::display_path;

/// Converts each element, keeping the order.
fn all<T, U>(from: Vec<T>) -> Vec<U>
where
    U: From<T>,
{
    from.into_iter().map(U::from).collect()
}

/// Rewrites a colon path as a display path.
fn display(path: &str) -> String {
    display_path(&path.split(':').collect::<Vec<_>>())
}

// MARK: Definitions

impl From<ReportDefinition> for bc_api::ReportDefinitionDetail {
    #[inline]
    fn from(definition: ReportDefinition) -> Self {
        Self::builder()
            .id(definition.id.to_string())
            .name(definition.name)
            .reporter(definition.reporter)
            .config(definition.config.as_value().clone())
            .created_at(definition.created_at)
            .build()
    }
}

// MARK: Parameters

impl From<Info> for bc_api::ReportInfo {
    #[inline]
    fn from(info: Info) -> Self {
        Self::builder()
            .title(info.title)
            .description(info.description)
            .params(all(info.params))
            .build()
    }
}

impl From<ParamSpec> for bc_api::ReportParamSpec {
    #[inline]
    fn from(spec: ParamSpec) -> Self {
        Self::builder()
            .key(spec.key)
            .label(spec.label)
            .required(spec.required)
            .kind(spec.kind.into())
            .maybe_default(spec.default.map(Into::into))
            .build()
    }
}

impl From<ParamKind> for bc_api::ReportParamKind {
    #[inline]
    fn from(kind: ParamKind) -> Self {
        match kind {
            ParamKind::Text => Self::Text,
            ParamKind::Date => Self::Date,
            ParamKind::Range => Self::Range,
            ParamKind::Account => Self::Account,
            ParamKind::Tag => Self::Tag,
            ParamKind::Boolean => Self::Boolean,
            ParamKind::Choice(options) => Self::Choice(all(options)),
        }
    }
}

impl From<ChoiceOption> for bc_api::ReportChoice {
    #[inline]
    fn from(option: ChoiceOption) -> Self {
        Self::builder()
            .value(option.value)
            .label(option.label)
            .build()
    }
}

impl From<ParamValue> for ReportParamValue {
    #[inline]
    fn from(value: ParamValue) -> Self {
        match value {
            ParamValue::Text(text) => Self::Text(text),
            ParamValue::Date(date) => Self::Date(date),
            ParamValue::Range { from, until } => Self::Range { from, until },
            ParamValue::Account(path) => Self::Account(path),
            ParamValue::Tag(path) => Self::Tag(path),
            ParamValue::Boolean(flag) => Self::Boolean(flag),
            ParamValue::Choice(choice) => Self::Choice(choice),
        }
    }
}

impl From<ReportParamValue> for ParamValue {
    #[inline]
    fn from(value: ReportParamValue) -> Self {
        match value {
            ReportParamValue::Text(text) => Self::Text(text),
            ReportParamValue::Date(date) => Self::Date(date),
            ReportParamValue::Range { from, until } => Self::Range { from, until },
            ReportParamValue::Account(path) => Self::Account(path),
            ReportParamValue::Tag(path) => Self::Tag(path),
            ReportParamValue::Boolean(flag) => Self::Boolean(flag),
            ReportParamValue::Choice(choice) => Self::Choice(choice),
        }
    }
}

// MARK: Blocks

impl From<Tone> for bc_api::ReportTone {
    #[inline]
    fn from(tone: Tone) -> Self {
        match tone {
            Tone::Neutral => Self::Neutral,
            Tone::Good => Self::Good,
            Tone::Warn => Self::Warn,
            Tone::Bad => Self::Bad,
        }
    }
}

impl From<Cell> for bc_api::ReportCell {
    #[inline]
    fn from(cell: Cell) -> Self {
        match cell {
            Cell::Empty => Self::Empty,
            Cell::Text(text) => Self::Text(text),
            Cell::Amount(amount) => Self::Amount((&amount).into()),
            Cell::Number(number) => Self::Number(number),
            Cell::Percent(fraction) => Self::Percent(fraction),
            Cell::Date(date) => Self::Date(date),
            Cell::Account(path) => Self::Account(display(&path)),
            Cell::Tag(path) => Self::Tag(path),
        }
    }
}

impl From<Stat> for bc_api::ReportStat {
    #[inline]
    fn from(stat: Stat) -> Self {
        Self::builder()
            .label(stat.label)
            .value(stat.value.into())
            .tone(stat.tone.into())
            .build()
    }
}

impl From<Align> for bc_api::ReportAlign {
    #[inline]
    fn from(align: Align) -> Self {
        match align {
            Align::Start => Self::Start,
            Align::End => Self::End,
        }
    }
}

impl From<Column> for bc_api::ReportColumn {
    #[inline]
    fn from(column: Column) -> Self {
        Self::builder()
            .label(column.label)
            .align(column.align.into())
            .build()
    }
}

impl From<Row> for bc_api::ReportRow {
    #[inline]
    fn from(row: Row) -> Self {
        Self::builder()
            .cells(all(row.cells))
            .tone(row.tone.into())
            .maybe_target(row.target)
            .build()
    }
}

impl From<Table> for bc_api::ReportTable {
    #[inline]
    fn from(table: Table) -> Self {
        Self::builder()
            .maybe_title(table.title)
            .columns(all(table.columns))
            .rows(all(table.rows))
            .maybe_footer(table.footer.map(Into::into))
            .build()
    }
}

impl From<ChartKind> for bc_api::ReportChartKind {
    #[inline]
    fn from(kind: ChartKind) -> Self {
        match kind {
            ChartKind::Bar => Self::Bar,
            ChartKind::StackedBar => Self::StackedBar,
            ChartKind::Line => Self::Line,
            ChartKind::Area => Self::Area,
            ChartKind::Pie => Self::Pie,
            ChartKind::SplitBar => Self::SplitBar,
        }
    }
}

impl From<Point> for bc_api::ReportPoint {
    #[inline]
    fn from(point: Point) -> Self {
        Self::builder().x(point.x.into()).y(point.y).build()
    }
}

impl From<Series> for bc_api::ReportSeries {
    #[inline]
    fn from(series: Series) -> Self {
        Self::builder()
            .label(series.label)
            .points(all(series.points))
            .build()
    }
}

impl From<Chart> for bc_api::ReportChart {
    #[inline]
    fn from(chart: Chart) -> Self {
        Self::builder()
            .maybe_title(chart.title)
            .kind(chart.kind.into())
            .series(all(chart.series))
            .maybe_unit(chart.unit.map(|unit| unit.to_string()))
            .build()
    }
}

impl From<Note> for bc_api::ReportNote {
    #[inline]
    fn from(note: Note) -> Self {
        Self::builder()
            .text(note.text)
            .tone(note.tone.into())
            .build()
    }
}

// MARK: Document

/// Extension trait building a [`bc_api::ReportDocument`] from a [`Document`].
///
/// An [`Item`] names its transaction by ID and the DTO carries the whole
/// transaction, so the caller supplies that conversion.
pub trait ReportDocumentExt: Sized {
    /// Converts `document`.
    ///
    /// # Arguments
    ///
    /// * `document` - The document a report returned.
    /// * `item` - Converts one item, called on each in document order.
    ///
    /// # Errors
    ///
    /// Returns the first error of `item`.
    fn from_document<F, E>(document: Document, item: F) -> Result<Self, E>
    where
        F: FnMut(Item) -> Result<bc_api::ReportItem, E>;
}

impl ReportDocumentExt for bc_api::ReportDocument {
    #[inline]
    fn from_document<F, E>(document: Document, mut item: F) -> Result<Self, E>
    where
        F: FnMut(Item) -> Result<bc_api::ReportItem, E>,
    {
        let sections = document
            .sections
            .into_iter()
            .map(|one| section(one, &mut item))
            .collect::<Result<_, _>>()?;
        Ok(Self::builder()
            .title(document.title)
            .maybe_subtitle(document.subtitle)
            .sections(sections)
            .warnings(document.warnings)
            .build())
    }
}

/// Converts a section, and its items with `item`.
fn section<F, E>(from: Section, item: &mut F) -> Result<bc_api::ReportSection, E>
where
    F: FnMut(Item) -> Result<bc_api::ReportItem, E>,
{
    let blocks = from
        .blocks
        .into_iter()
        .map(|one| block(one, item))
        .collect::<Result<_, _>>()?;
    Ok(bc_api::ReportSection::builder()
        .maybe_title(from.title)
        .collapsed(from.collapsed)
        .blocks(blocks)
        .build())
}

/// Converts a block, and its items with `item`.
fn block<F, E>(from: Block, item: &mut F) -> Result<bc_api::ReportBlock, E>
where
    F: FnMut(Item) -> Result<bc_api::ReportItem, E>,
{
    Ok(match from {
        Block::Stats(stats) => bc_api::ReportBlock::Stats(all(stats)),
        Block::Table(table) => bc_api::ReportBlock::Table(table.into()),
        Block::Chart(chart) => bc_api::ReportBlock::Chart(chart.into()),
        Block::Transactions(transactions) => {
            bc_api::ReportBlock::Transactions(transaction_groups(transactions, item)?)
        }
        Block::Note(note) => bc_api::ReportBlock::Note(note.into()),
    })
}

/// Converts a block of transactions, and its items with `item`.
fn transaction_groups<F, E>(
    from: TransactionGroups,
    item: &mut F,
) -> Result<bc_api::ReportTransactionGroups, E>
where
    F: FnMut(Item) -> Result<bc_api::ReportItem, E>,
{
    let groups = from
        .groups
        .into_iter()
        .map(|one| group(one, item))
        .collect::<Result<_, _>>()?;
    Ok(bc_api::ReportTransactionGroups::builder()
        .maybe_title(from.title)
        .groups(groups)
        .build())
}

/// Converts a group, and its items with `item`.
fn group<F, E>(from: Group, item: &mut F) -> Result<bc_api::ReportGroup, E>
where
    F: FnMut(Item) -> Result<bc_api::ReportItem, E>,
{
    Ok(bc_api::ReportGroup::builder()
        .key(from.key)
        .label(from.label)
        .maybe_total(from.total.as_ref().map(Into::into))
        .items(from.items.into_iter().map(item).collect::<Result<_, _>>()?)
        .build())
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_models::Amount;
    use bc_models::CommodityCode;
    use bc_models::PostingId;
    use bc_models::TransactionId;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;

    use super::*;

    #[rstest]
    #[case::account(
        Cell::Account("Expenses:Food".to_owned()),
        bc_api::ReportCell::Account("Expenses :: Food".to_owned())
    )]
    #[case::tag(
        Cell::Tag("trip:example".to_owned()),
        bc_api::ReportCell::Tag("trip:example".to_owned())
    )]
    #[case::text_keeps_its_colon(
        Cell::Text("Lent: Alex".to_owned()),
        bc_api::ReportCell::Text("Lent: Alex".to_owned())
    )]
    #[case::amount_keeps_its_scale(
        Cell::Amount(Amount::new(dec!(55.00), "AUD")),
        bc_api::ReportCell::Amount(bc_api::Amount::new(dec!(55.00), "AUD"))
    )]
    fn a_cell_crosses(#[case] cell: Cell, #[case] expected: bc_api::ReportCell) {
        assert_eq!(bc_api::ReportCell::from(cell), expected);
    }

    #[rstest]
    #[case::account(ParamValue::Account("Expenses:Food".to_owned()))]
    #[case::range(ParamValue::Range { from: date(2026, 7, 1), until: date(2026, 8, 1) })]
    fn a_parameter_default_can_be_given_back_to_a_run(#[case] value: ParamValue) {
        let sent = ReportParamValue::from(value.clone());
        assert_eq!(ParamValue::from(sent), value);
    }

    fn aud(value: Decimal) -> Amount {
        Amount::new(value, "AUD")
    }

    fn api_aud(value: Decimal) -> bc_api::Amount {
        bc_api::Amount::new(value, "AUD")
    }

    #[test]
    fn what_a_report_declares_crosses_whole() {
        let info = Info::builder()
            .title("Card split")
            .description("Who owes what on the card.")
            .params(vec![
                ParamSpec::builder()
                    .key("owner")
                    .label("Owner")
                    .required(true)
                    .kind(ParamKind::Choice(vec![
                        ChoiceOption::builder().value("alex").label("Alex").build(),
                    ]))
                    .default(ParamValue::Choice("alex".to_owned()))
                    .build(),
            ])
            .build();

        let expected = bc_api::ReportInfo::builder()
            .title("Card split")
            .description("Who owes what on the card.")
            .params(vec![
                bc_api::ReportParamSpec::builder()
                    .key("owner")
                    .label("Owner")
                    .required(true)
                    .kind(bc_api::ReportParamKind::Choice(vec![
                        bc_api::ReportChoice::builder()
                            .value("alex")
                            .label("Alex")
                            .build(),
                    ]))
                    .default(ReportParamValue::Choice("alex".to_owned()))
                    .build(),
            ])
            .build();
        assert_eq!(bc_api::ReportInfo::from(info), expected);
    }

    /// A document of one block of each kind, with every field set.
    fn document(items: Vec<Item>) -> Document {
        let table = Table::builder()
            .title("Owed")
            .columns(vec![
                Column::builder().label("Owes").align(Align::End).build(),
            ])
            .rows(vec![
                Row::builder()
                    .cells(vec![Cell::Number(dec!(1.50))])
                    .tone(Tone::Warn)
                    .target("alex")
                    .build(),
            ])
            .footer(
                Row::builder()
                    .cells(vec![Cell::Text("Total".to_owned())])
                    .tone(Tone::Bad)
                    .target("alex")
                    .build(),
            )
            .build();
        let chart = Chart::builder()
            .title("By month")
            .kind(ChartKind::StackedBar)
            .series(vec![
                Series::builder()
                    .label("Food")
                    .points(vec![
                        Point::builder()
                            .x(Cell::Date(date(2026, 7, 1)))
                            .y(dec!(12.50))
                            .build(),
                    ])
                    .build(),
            ])
            .unit(CommodityCode::new("AUD"))
            .build();
        let group = Group::builder()
            .key("alex")
            .label("Alex")
            .total(aud(dec!(55.00)))
            .items(items)
            .build();
        let transactions = TransactionGroups::builder()
            .title("Behind it")
            .groups(vec![group])
            .build();
        Document::builder()
            .title("Card split")
            .subtitle("July 2026")
            .sections(vec![
                Section::builder()
                    .title("Summary")
                    .collapsed(true)
                    .blocks(vec![
                        Block::Stats(vec![
                            Stat::builder()
                                .label("Share")
                                .value(Cell::Percent(dec!(0.25)))
                                .tone(Tone::Good)
                                .build(),
                        ]),
                        Block::Table(table),
                        Block::Chart(chart),
                        Block::Transactions(transactions),
                        Block::Note(Note::builder().text("Done").tone(Tone::Warn).build()),
                    ])
                    .build(),
            ])
            .warnings(vec!["One transaction has no tag.".to_owned()])
            .build()
    }

    /// What [`document`] crosses as, holding `items`.
    fn api_document(items: Vec<bc_api::ReportItem>) -> bc_api::ReportDocument {
        let table = bc_api::ReportTable::builder()
            .title("Owed")
            .columns(vec![
                bc_api::ReportColumn::builder()
                    .label("Owes")
                    .align(bc_api::ReportAlign::End)
                    .build(),
            ])
            .rows(vec![
                bc_api::ReportRow::builder()
                    .cells(vec![bc_api::ReportCell::Number(dec!(1.50))])
                    .tone(bc_api::ReportTone::Warn)
                    .target("alex")
                    .build(),
            ])
            .footer(
                bc_api::ReportRow::builder()
                    .cells(vec![bc_api::ReportCell::Text("Total".to_owned())])
                    .tone(bc_api::ReportTone::Bad)
                    .target("alex")
                    .build(),
            )
            .build();
        let chart = bc_api::ReportChart::builder()
            .title("By month")
            .kind(bc_api::ReportChartKind::StackedBar)
            .series(vec![
                bc_api::ReportSeries::builder()
                    .label("Food")
                    .points(vec![
                        bc_api::ReportPoint::builder()
                            .x(bc_api::ReportCell::Date(date(2026, 7, 1)))
                            .y(dec!(12.50))
                            .build(),
                    ])
                    .build(),
            ])
            .unit("AUD")
            .build();
        let group = bc_api::ReportGroup::builder()
            .key("alex")
            .label("Alex")
            .total(api_aud(dec!(55.00)))
            .items(items)
            .build();
        let transactions = bc_api::ReportTransactionGroups::builder()
            .title("Behind it")
            .groups(vec![group])
            .build();
        let note = bc_api::ReportNote::builder()
            .text("Done")
            .tone(bc_api::ReportTone::Warn)
            .build();
        bc_api::ReportDocument::builder()
            .title("Card split")
            .subtitle("July 2026")
            .sections(vec![
                bc_api::ReportSection::builder()
                    .title("Summary")
                    .collapsed(true)
                    .blocks(vec![
                        bc_api::ReportBlock::Stats(vec![
                            bc_api::ReportStat::builder()
                                .label("Share")
                                .value(bc_api::ReportCell::Percent(dec!(0.25)))
                                .tone(bc_api::ReportTone::Good)
                                .build(),
                        ]),
                        bc_api::ReportBlock::Table(table),
                        bc_api::ReportBlock::Chart(chart),
                        bc_api::ReportBlock::Transactions(transactions),
                        bc_api::ReportBlock::Note(note),
                    ])
                    .build(),
            ])
            .warnings(vec!["One transaction has no tag.".to_owned()])
            .build()
    }

    fn item(from: &Item) -> bc_api::ReportItem {
        bc_api::ReportItem::builder()
            .transaction(bc_api::Transaction::new(
                from.transaction.to_string(),
                date(2026, 7, 15),
                "Haircut",
                vec![],
                bc_api::Reconciliation::Reconciled,
                vec![],
                vec![],
                vec![],
                true,
            ))
            .postings(from.postings.iter().map(ToString::to_string).collect())
            .maybe_amount(from.amount.as_ref().map(Into::into))
            .maybe_note(from.note.clone())
            .build()
    }

    #[test]
    fn a_document_crosses_whole_with_what_the_caller_makes_of_its_items() {
        let from = Item::builder()
            .transaction(TransactionId::new())
            .postings(vec![PostingId::new()])
            .amount(aud(dec!(27.50)))
            .note("Half each")
            .build();
        let expected = api_document(vec![item(&from)]);

        let made = bc_api::ReportDocument::from_document(document(vec![from]), |one| {
            Ok::<_, String>(item(&one))
        });

        assert_eq!(made, Ok(expected));
    }

    #[test]
    fn an_item_the_caller_refuses_fails_the_document() {
        let ids = [TransactionId::new(), TransactionId::new()];
        let items = ids
            .iter()
            .map(|id| Item::builder().transaction(id.clone()).build())
            .collect();
        let made = bc_api::ReportDocument::from_document(document(items), |from| {
            if from.transaction == ids[1] {
                Err(from.transaction)
            } else {
                Ok(item(&from))
            }
        });
        assert_eq!(made, Err(ids[1].clone()));
    }
}
