//! Conversions between the report types and the generated bindings, and the
//! calls `#[bc_sdk::reporter]` generates.

// Only the host's ledger calls these conversions, and it exists on WASM alone.
#[cfg(any(target_family = "wasm", test))]
pub(super) mod ledger;

use crate::__report_bindings::borrow_checker::sdk::report_types as wit;
use crate::report::Align;
use crate::report::Block;
use crate::report::Cell;
use crate::report::Chart;
use crate::report::ChartKind;
use crate::report::ChoiceOption;
use crate::report::Column;
use crate::report::Group;
use crate::report::Item;
use crate::report::Note;
use crate::report::ParamKind;
use crate::report::ParamSpec;
use crate::report::ParamValue;
use crate::report::Params;
use crate::report::Point;
use crate::report::Report;
use crate::report::ReportError;
use crate::report::ReportInfo;
use crate::report::Reporter;
use crate::report::Row;
use crate::report::Section;
use crate::report::Series;
use crate::report::Stat;
use crate::report::Table;
use crate::report::Tone;
use crate::report::TransactionGroups;
#[cfg(target_family = "wasm")]
use crate::report::ledger::HostLedger;
#[cfg(not(target_family = "wasm"))]
use crate::report::ledger::NoLedger as HostLedger;

// MARK: Calls

/// Runs [`Reporter::validate`] on wire types.
#[doc(hidden)]
#[inline]
pub fn __validate<R>(reporter: &R, config: &str) -> Result<(), wit::ReportError>
where
    R: Reporter,
{
    reporter.validate(config).map_err(error)
}

/// Runs [`Reporter::describe`] on wire types, against the host's ledger.
#[doc(hidden)]
#[inline]
pub fn __describe<R>(reporter: &R, config: &str) -> Result<wit::ReportInfo, wit::ReportError>
where
    R: Reporter,
{
    reporter
        .describe(&HostLedger, config)
        .map(info)
        .map_err(error)
}

/// Runs [`Reporter::run`] on wire types, against the host's ledger.
#[doc(hidden)]
#[inline]
pub fn __run<R>(
    reporter: &R,
    config: &str,
    values: Vec<wit::ParamValue>,
) -> Result<wit::Report, wit::ReportError>
where
    R: Reporter,
{
    let params = values
        .into_iter()
        .map(|param| (param.key, param_from_wire(param.value)))
        .collect();
    reporter
        .run(&HostLedger, config, &Params::new(params))
        .map(report)
        .map_err(error)
}

// MARK: Parameters

/// Converts a parameter value the host sends.
fn param_from_wire(value: wit::ParamData) -> ParamValue {
    match value {
        wit::ParamData::Text(text) => ParamValue::Text(text),
        wit::ParamData::Date(date) => ParamValue::Date(date.into()),
        wit::ParamData::Range(range) => ParamValue::Range {
            from: range.from.into(),
            until: range.until.into(),
        },
        wit::ParamData::Account(path) => ParamValue::Account(path),
        wit::ParamData::Tag(path) => ParamValue::Tag(path),
        wit::ParamData::Boolean(flag) => ParamValue::Boolean(flag),
        wit::ParamData::Choice(choice) => ParamValue::Choice(choice),
    }
}

/// Converts a default parameter value.
fn param_to_wire(value: ParamValue) -> wit::ParamData {
    match value {
        ParamValue::Text(text) => wit::ParamData::Text(text),
        ParamValue::Date(date) => wit::ParamData::Date(date.into()),
        ParamValue::Range { from, until } => wit::ParamData::Range(wit::DateRange {
            from: from.into(),
            until: until.into(),
        }),
        ParamValue::Account(path) => wit::ParamData::Account(path),
        ParamValue::Tag(path) => wit::ParamData::Tag(path),
        ParamValue::Boolean(flag) => wit::ParamData::Boolean(flag),
        ParamValue::Choice(choice) => wit::ParamData::Choice(choice),
    }
}

/// Converts one offered choice.
fn choice_option(option: ChoiceOption) -> wit::ChoiceOption {
    wit::ChoiceOption {
        value: option.value,
        label: option.label,
    }
}

/// Converts what a parameter accepts.
fn param_kind(kind: ParamKind) -> wit::ParamKind {
    match kind {
        ParamKind::Text => wit::ParamKind::Text,
        ParamKind::Date => wit::ParamKind::Date,
        ParamKind::Range => wit::ParamKind::Range,
        ParamKind::Account => wit::ParamKind::Account,
        ParamKind::Tag => wit::ParamKind::Tag,
        ParamKind::Boolean => wit::ParamKind::Boolean,
        ParamKind::Choice(options) => {
            wit::ParamKind::Choice(options.into_iter().map(choice_option).collect())
        }
    }
}

/// Converts one declared parameter.
fn param_spec(spec: ParamSpec) -> wit::ParamSpec {
    wit::ParamSpec {
        key: spec.key,
        label: spec.label,
        required: spec.required,
        kind: param_kind(spec.kind),
        default: spec.default.map(param_to_wire),
    }
}

/// Converts what a report says about itself.
fn info(info: ReportInfo) -> wit::ReportInfo {
    wit::ReportInfo {
        title: info.title,
        description: info.description,
        params: info.params.into_iter().map(param_spec).collect(),
    }
}

/// Converts a failure.
fn error(error: ReportError) -> wit::ReportError {
    match error {
        ReportError::InvalidConfig(message) => wit::ReportError::InvalidConfig(message),
        ReportError::InvalidParam(message) => wit::ReportError::InvalidParam(message),
        ReportError::Ledger(message) => wit::ReportError::Ledger(message),
        ReportError::Other(message) => wit::ReportError::Other(message),
    }
}

// MARK: Document

/// Converts a whole document.
fn report(report: Report) -> wit::Report {
    wit::Report {
        title: report.title,
        subtitle: report.subtitle,
        sections: report.sections.into_iter().map(section).collect(),
        warnings: report.warnings,
    }
}

/// Converts a section.
fn section(section: Section) -> wit::Section {
    wit::Section {
        title: section.title,
        collapsed: section.collapsed,
        blocks: section.blocks.into_iter().map(block).collect(),
    }
}

/// Converts a block.
fn block(block: Block) -> wit::Block {
    match block {
        Block::Stats(stats) => wit::Block::Stats(stats.into_iter().map(stat).collect()),
        Block::Table(inner) => wit::Block::Table(table(inner)),
        Block::Chart(inner) => wit::Block::Chart(chart(inner)),
        Block::Transactions(groups) => wit::Block::Transactions(transaction_groups(groups)),
        Block::Note(inner) => wit::Block::Note(note(inner)),
    }
}

/// Converts a tone.
fn tone(tone: Tone) -> wit::Tone {
    match tone {
        Tone::Neutral => wit::Tone::Neutral,
        Tone::Good => wit::Tone::Good,
        Tone::Warn => wit::Tone::Warn,
        Tone::Bad => wit::Tone::Bad,
    }
}

/// Converts a cell. A decimal keeps its stated scale.
fn cell(cell: Cell) -> wit::Cell {
    match cell {
        Cell::Empty => wit::Cell::Empty,
        Cell::Text(text) => wit::Cell::Text(text),
        Cell::Amount(amount) => wit::Cell::Amount(amount.into()),
        Cell::Number(number) => wit::Cell::Number(number.to_string()),
        Cell::Percent(fraction) => wit::Cell::Percent(fraction.to_string()),
        Cell::Date(date) => wit::Cell::Date(date.into()),
        Cell::Account(path) => wit::Cell::Account(path),
        Cell::Tag(path) => wit::Cell::Tag(path),
    }
}

/// Converts a headline figure.
fn stat(stat: Stat) -> wit::Stat {
    wit::Stat {
        label: stat.label,
        value: cell(stat.value),
        tone: tone(stat.tone),
    }
}

/// Converts a column.
fn column(column: Column) -> wit::Column {
    wit::Column {
        label: column.label,
        align: match column.align {
            Align::Start => wit::Align::Start,
            Align::End => wit::Align::End,
        },
    }
}

/// Converts a row.
fn row(row: Row) -> wit::Row {
    wit::Row {
        cells: row.cells.into_iter().map(cell).collect(),
        tone: tone(row.tone),
        target: row.target,
    }
}

/// Converts a table.
fn table(table: Table) -> wit::Table {
    wit::Table {
        title: table.title,
        columns: table.columns.into_iter().map(column).collect(),
        rows: table.rows.into_iter().map(row).collect(),
        footer: table.footer.map(row),
    }
}

/// Converts a point.
fn point(point: Point) -> wit::Point {
    wit::Point {
        x: cell(point.x),
        y: point.y.to_string(),
    }
}

/// Converts a series.
fn series(series: Series) -> wit::Series {
    wit::Series {
        label: series.label,
        points: series.points.into_iter().map(point).collect(),
    }
}

/// Converts a chart.
fn chart(chart: Chart) -> wit::Chart {
    wit::Chart {
        title: chart.title,
        kind: match chart.kind {
            ChartKind::Bar => wit::ChartKind::Bar,
            ChartKind::StackedBar => wit::ChartKind::StackedBar,
            ChartKind::Line => wit::ChartKind::Line,
            ChartKind::Area => wit::ChartKind::Area,
            ChartKind::Pie => wit::ChartKind::Pie,
            ChartKind::SplitBar => wit::ChartKind::SplitBar,
        },
        series: chart.series.into_iter().map(series).collect(),
        unit: chart.unit,
    }
}

/// Converts one transaction of a group.
fn item(item: Item) -> wit::Item {
    wit::Item {
        transaction: item.transaction,
        postings: item.postings,
        amount: item.amount.map(Into::into),
        note: item.note,
    }
}

/// Converts a group.
fn group(group: Group) -> wit::Group {
    wit::Group {
        key: group.key,
        label: group.label,
        total: group.total.map(Into::into),
        items: group.items.into_iter().map(item).collect(),
    }
}

/// Converts a block of transaction groups.
fn transaction_groups(block: TransactionGroups) -> wit::TransactionGroups {
    wit::TransactionGroups {
        title: block.title,
        groups: block.groups.into_iter().map(group).collect(),
    }
}

/// Converts a note.
fn note(note: Note) -> wit::Note {
    wit::Note {
        text: note.text,
        tone: tone(note.tone),
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn a_choice_keeps_its_value_apart_from_its_label() {
        let option = ChoiceOption::builder()
            .value("alex")
            .label("Alex's share")
            .build();
        assert!(matches!(
            param_kind(ParamKind::Choice(vec![option])),
            wit::ParamKind::Choice(options)
                if matches!(&*options, [only] if only.value == "alex" && only.label == "Alex's share")
        ));
    }
}
