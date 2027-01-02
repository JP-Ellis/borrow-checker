//! Plugin reports as text, and their parameters as typed on the command line.
//!
//! Every text in a document or a description comes from a plugin, so each one
//! goes through [`printable_line`] or [`printable_text`].

use bc_api::Amount;
use bc_api::ReportAlign;
use bc_api::ReportBlock;
use bc_api::ReportCell;
use bc_api::ReportChart;
use bc_api::ReportDocument;
use bc_api::ReportGroup;
use bc_api::ReportInfo;
use bc_api::ReportNote;
use bc_api::ReportParamKind;
use bc_api::ReportParamSpec;
use bc_api::ReportParamValue;
use bc_api::ReportSection;
use bc_api::ReportTable;
use bc_api::ReportTone;
use bc_api::ReportTransactionGroups;
use jiff::civil::Date;
use rust_decimal::Decimal;
use rust_decimal::RoundingStrategy;
use unicode_width::UnicodeWidthStr as _;

use crate::commands::colon_path;
use crate::output::format_aligned_table;
use crate::output::format_at;
use crate::output::printable_line;
use crate::output::printable_text;

/// The decimal places of a commodity, by its code.
type Decimals<'a> = &'a dyn Fn(&str) -> u8;

// MARK: Document

/// Formats a report document. Its warnings are left out.
///
/// # Arguments
///
/// * `document` - The document a run returned.
/// * `decimals` - The display precision of a commodity, by its code.
///
/// # Returns
///
/// The text, ending in a newline.
#[must_use = "returns the text without printing it"]
pub fn render(document: &ReportDocument, decimals: &dyn Fn(&str) -> u8) -> String {
    let mut heading = printable_line(&document.title);
    if let Some(subtitle) = &document.subtitle {
        heading.push('\n');
        heading.push_str(&printable_line(subtitle));
    }
    let mut parts = vec![heading];
    parts.extend(
        document
            .sections
            .iter()
            .map(|section| render_section(section, decimals)),
    );
    parts.retain(|part| !part.is_empty());
    format!("{}\n", parts.join("\n\n"))
}

/// Formats a section: its underlined title, then its blocks.
fn render_section(section: &ReportSection, decimals: Decimals<'_>) -> String {
    let blocks = section
        .blocks
        .iter()
        .map(|block| render_block(block, decimals))
        .filter(|block| !block.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    let heading = section.title.as_deref().map(|title| {
        let shown = printable_line(title);
        let rule = "-".repeat(shown.width());
        format!("{shown}\n{rule}")
    });
    under(heading, blocks)
}

/// Formats one block.
fn render_block(block: &ReportBlock, decimals: Decimals<'_>) -> String {
    match block {
        ReportBlock::Stats(stats) => stats
            .iter()
            .map(|stat| {
                let value = render_cell(&stat.value, decimals);
                let mark = if needs_mark(stat.tone) { " !" } else { "" };
                format!("{} {value}{mark}", printable_line(&stat.label))
            })
            .collect::<Vec<_>>()
            .join("   "),
        ReportBlock::Table(table) => render_table(table, decimals),
        ReportBlock::Chart(chart) => render_chart(chart, decimals),
        ReportBlock::Transactions(groups) => render_transactions(groups, decimals),
        ReportBlock::Note(note) => render_note(note),
        _ => "(this version cannot show this block)".to_owned(),
    }
}

/// Formats a table. A rule like the one under the header sets off the footer.
fn render_table(table: &ReportTable, decimals: Decimals<'_>) -> String {
    let headers: Vec<String> = table
        .columns
        .iter()
        .map(|column| printable_line(&column.label))
        .collect();
    let rows: Vec<Row> = table
        .rows
        .iter()
        .chain(&table.footer)
        .map(|row| Row {
            cells: row
                .cells
                .iter()
                .map(|cell| render_cell(cell, decimals))
                .collect(),
            marked: needs_mark(row.tone),
        })
        .collect();
    let right: Vec<usize> = table
        .columns
        .iter()
        .enumerate()
        .filter_map(|(index, column)| (column.align == ReportAlign::End).then_some(index))
        .collect();
    let mut lines = grid(&headers, rows, &right);
    if table.footer.is_some()
        && let Some(rule) = lines.iter_mut().rev().nth(1)
    {
        *rule = rule.replace(['-', '+'], "=");
    }
    under(table.title.as_deref().map(printable_line), lines.join("\n"))
}

/// Formats a chart as a table with one row per x value. Every series of a
/// chart lists the same x values.
fn render_chart(chart: &ReportChart, decimals: Decimals<'_>) -> String {
    let headers: Vec<String> = core::iter::once(String::new())
        .chain(chart.series.iter().map(|s| printable_line(&s.label)))
        .collect();
    let value = |y: Decimal| match &chart.unit {
        Some(code) => render_amount(y, code, decimals),
        None => y.to_string(),
    };
    let rows = chart
        .series
        .first()
        .into_iter()
        .flat_map(|series| series.points.iter().enumerate())
        .map(|(index, point)| {
            let values = chart.series.iter().map(|series| {
                series
                    .points
                    .get(index)
                    .map_or_else(String::new, |p| value(p.y))
            });
            Row {
                cells: core::iter::once(render_cell(&point.x, decimals))
                    .chain(values)
                    .collect(),
                marked: false,
            }
        })
        .collect();
    let right: Vec<usize> = (1..headers.len()).collect();
    under(
        chart.title.as_deref().map(printable_line),
        grid(&headers, rows, &right).join("\n"),
    )
}

/// Formats each group as its label, count and total above its transactions.
fn render_transactions(block: &ReportTransactionGroups, decimals: Decimals<'_>) -> String {
    let groups: Vec<String> = block
        .groups
        .iter()
        .map(|group| render_group(group, decimals))
        .collect();
    under(
        block.title.as_deref().map(printable_line),
        groups.join("\n"),
    )
}

/// Formats one group of transactions.
fn render_group(group: &ReportGroup, decimals: Decimals<'_>) -> String {
    let amount = |shown: &Amount| render_amount(shown.value, &shown.currency_code, decimals);
    let label = printable_line(&group.label);
    let mut heading = format!("{label} ({})", group.items.len());
    if let Some(total) = &group.total {
        heading.push_str("  ");
        heading.push_str(&amount(total));
    }
    let items = group.items.iter().map(|item| {
        let mut fields = vec![
            item.transaction.date.to_string(),
            printable_line(&item.transaction.description),
        ];
        fields.extend(item.amount.as_ref().map(amount));
        fields.extend(item.note.as_deref().map(printable_line));
        format!("  {}", fields.join("  "))
    });
    core::iter::once(heading)
        .chain(items)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Formats a note, which may span lines.
fn render_note(note: &ReportNote) -> String {
    let mark = if needs_mark(note.tone) { "! " } else { "" };
    format!("{mark}{}", printable_text(&note.text))
}

/// Formats one value.
fn render_cell(cell: &ReportCell, decimals: Decimals<'_>) -> String {
    match cell {
        ReportCell::Empty => String::new(),
        ReportCell::Text(text) | ReportCell::Tag(text) => printable_line(text),
        ReportCell::Amount(amount) => render_amount(amount.value, &amount.currency_code, decimals),
        ReportCell::Number(number) => number.to_string(),
        ReportCell::Percent(fraction) => render_percent(*fraction),
        ReportCell::Date(date) => date.to_string(),
        ReportCell::Account(path) => colon_path(&printable_line(path)),
        _ => "?".to_owned(),
    }
}

/// Formats `value` with the decimal places of the commodity `code`.
fn render_amount(value: Decimal, code: &str, decimals: Decimals<'_>) -> String {
    format!(
        "{} {}",
        format_at(value, decimals(code)),
        printable_line(code)
    )
}

/// Formats a fraction as a percentage with at most two decimals: `0.125` as
/// `12.5%`.
fn render_percent(fraction: Decimal) -> String {
    fraction.checked_mul(Decimal::ONE_HUNDRED).map_or_else(
        || format!("{fraction} × 100%"),
        |percent| {
            let rounded = percent.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
            format!("{}%", rounded.normalize())
        },
    )
}

/// Whether a tone gets a mark, since the text has no colour.
fn needs_mark(tone: ReportTone) -> bool {
    matches!(tone, ReportTone::Warn | ReportTone::Bad)
}

/// A table row as text.
struct Row {
    /// One text per column, each on one line.
    cells: Vec<String>,
    /// Whether the row ends in a mark.
    marked: bool,
}

/// Formats `rows` through [`format_aligned_table`], with the columns in `right`
/// lined up on the right, and marks the rows that need it.
///
/// # Returns
///
/// The lines: the header and its rule, then the rows with a rule between each
/// two.
fn grid(headers: &[String], rows: Vec<Row>, right: &[usize]) -> Vec<String> {
    let (cells, marks): (Vec<Vec<String>>, Vec<bool>) =
        rows.into_iter().map(|row| (row.cells, row.marked)).unzip();
    let titles: Vec<&str> = headers.iter().map(String::as_str).collect();
    let mut lines: Vec<String> = format_aligned_table(&titles, &cells, right)
        .lines()
        .map(str::to_owned)
        .collect();
    for (line, marked) in lines.iter_mut().skip(2).step_by(2).zip(marks) {
        if marked {
            line.push_str("  !");
        }
    }
    lines
}

/// Puts `body` under `heading`, if there is one.
fn under(heading: Option<String>, body: String) -> String {
    match heading {
        Some(text) if body.is_empty() => text,
        Some(text) => format!("{text}\n{body}"),
        None => body,
    }
}

// MARK: Parameters

/// Formats what a report is and the parameters it takes.
///
/// # Returns
///
/// The text, ending in a newline.
#[must_use = "returns the text without printing it"]
pub fn render_info(info: &ReportInfo) -> String {
    let mut lines = vec![
        printable_line(&info.title),
        printable_line(&info.description),
    ];
    if !info.params.is_empty() {
        lines.push(String::new());
    }
    for spec in &info.params {
        let default = match &spec.default {
            Some(value) => format!("  [default: {}]", printable_line(&spell_param(value))),
            None if spec.required => "  [required]".to_owned(),
            None => String::new(),
        };
        lines.push(format!(
            "--param {}=<{}>  {}{default}",
            printable_line(&spec.key),
            kind_name(&spec.kind),
            printable_line(&spec.label),
        ));
        if let ReportParamKind::Choice(options) = &spec.kind {
            lines.extend(options.iter().map(|option| {
                format!(
                    "  {}  {}",
                    printable_line(&option.value),
                    printable_line(&option.label)
                )
            }));
        }
    }
    format!("{}\n", lines.join("\n"))
}

/// The name of a parameter kind.
fn kind_name(kind: &ReportParamKind) -> &'static str {
    match kind {
        ReportParamKind::Text => "text",
        ReportParamKind::Date => "date",
        ReportParamKind::Range => "range",
        ReportParamKind::Account => "account",
        ReportParamKind::Tag => "tag",
        ReportParamKind::Boolean => "boolean",
        ReportParamKind::Choice(_) => "choice",
        _ => "unknown",
    }
}

/// Spells a value as [`parse_param`] reads it.
fn spell_param(value: &ReportParamValue) -> String {
    match value {
        ReportParamValue::Text(text)
        | ReportParamValue::Account(text)
        | ReportParamValue::Tag(text)
        | ReportParamValue::Choice(text) => text.clone(),
        ReportParamValue::Date(date) => date.to_string(),
        ReportParamValue::Range { from, until } => format!("{from}..{until}"),
        ReportParamValue::Boolean(flag) => flag.to_string(),
    }
}

/// Reads a parameter's value by the kind its report declares.
///
/// # Arguments
///
/// * `spec` - The parameter, as the report declares it.
/// * `raw` - The value as typed.
///
/// # Returns
///
/// The value. The ledger's side checks it against the report's rules.
///
/// # Errors
///
/// Returns what was expected if `raw` is not a value of that kind.
pub fn parse_param(spec: &ReportParamSpec, raw: &str) -> Result<ReportParamValue, String> {
    match &spec.kind {
        ReportParamKind::Text => Ok(ReportParamValue::Text(raw.to_owned())),
        ReportParamKind::Date => parse_date(raw)
            .map(ReportParamValue::Date)
            .ok_or_else(|| "expected YYYY-MM-DD".to_owned()),
        ReportParamKind::Range => raw
            .split_once("..")
            .and_then(|(from, until)| {
                Some(ReportParamValue::Range {
                    from: parse_date(from)?,
                    until: parse_date(until)?,
                })
            })
            .ok_or_else(|| "expected FROM..UNTIL, each YYYY-MM-DD".to_owned()),
        ReportParamKind::Account => Ok(ReportParamValue::Account(raw.to_owned())),
        ReportParamKind::Tag => Ok(ReportParamValue::Tag(raw.to_owned())),
        ReportParamKind::Boolean => raw
            .parse()
            .ok()
            .map(ReportParamValue::Boolean)
            .ok_or_else(|| "expected true or false".to_owned()),
        ReportParamKind::Choice(_) => Ok(ReportParamValue::Choice(raw.to_owned())),
        _ => Err("expected a kind of value that this version does not know".to_owned()),
    }
}

/// Reads a date spelled `YYYY-MM-DD`, and none of the other ISO 8601 forms that
/// [`Date`] parses.
fn parse_date(raw: &str) -> Option<Date> {
    raw.parse()
        .ok()
        .filter(|date: &Date| date.to_string() == raw)
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_api::Reconciliation;
    use bc_api::ReportChartKind;
    use bc_api::ReportChoice;
    use bc_api::ReportColumn;
    use bc_api::ReportItem;
    use bc_api::ReportPoint;
    use bc_api::ReportRow;
    use bc_api::ReportSeries;
    use bc_api::ReportStat;
    use bc_api::Transaction;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal_macros::dec;

    use super::*;

    fn text(value: &str) -> ReportCell {
        ReportCell::Text(value.to_owned())
    }

    fn amount(value: Decimal, code: &str) -> Amount {
        Amount::new(value, code)
    }

    fn row(cells: Vec<ReportCell>, tone: ReportTone) -> ReportRow {
        ReportRow::builder().cells(cells).tone(tone).build()
    }

    fn column(label: &str, align: ReportAlign) -> ReportColumn {
        ReportColumn::builder().label(label).align(align).build()
    }

    fn item(description: &str) -> ReportItem {
        ReportItem::builder()
            .transaction(Transaction::new(
                "transaction_1",
                date(2026, 7, 15),
                description,
                vec![],
                Reconciliation::Reconciled,
                vec![],
                vec![],
                vec![],
                true,
            ))
            .build()
    }

    fn series(label: &str, values: [Decimal; 2]) -> ReportSeries {
        let months = [date(2026, 7, 1), date(2026, 8, 1)];
        ReportSeries::builder()
            .label(label)
            .points(
                months
                    .into_iter()
                    .zip(values)
                    .map(|(month, y)| {
                        ReportPoint::builder()
                            .x(ReportCell::Date(month))
                            .y(y)
                            .build()
                    })
                    .collect(),
            )
            .build()
    }

    fn table() -> ReportTable {
        ReportTable::builder()
            .title("Owed")
            .columns(vec![
                column("Person", ReportAlign::End),
                column("Account", ReportAlign::Start),
                column("Owes", ReportAlign::End),
            ])
            .rows(vec![
                row(
                    vec![
                        text("山田"),
                        ReportCell::Account("Expenses :: Food".to_owned()),
                        ReportCell::Amount(amount(dec!(1234.5), "JPY")),
                    ],
                    ReportTone::Good,
                ),
                row(
                    vec![
                        text("Alex"),
                        ReportCell::Empty,
                        ReportCell::Amount(amount(dec!(-55), "AUD")),
                    ],
                    ReportTone::Warn,
                ),
            ])
            .footer(row(
                vec![
                    text("Total"),
                    ReportCell::Tag("trip:example".to_owned()),
                    ReportCell::Number(dec!(2.50)),
                ],
                ReportTone::Neutral,
            ))
            .build()
    }

    /// Yen have no decimals, and every other commodity has two.
    fn decimals(code: &str) -> u8 {
        if code == "JPY" { 0 } else { 2 }
    }

    #[test]
    fn every_block_kind_renders() {
        let mut haircut = item("Haircut");
        haircut.amount = Some(amount(dec!(27.5), "AUD"));
        haircut.note = Some("Half each".to_owned());
        let group = |label: &str, total, items| {
            ReportGroup::builder()
                .key(label)
                .label(label)
                .maybe_total(total)
                .items(items)
                .build()
        };
        let note = |body: &str, tone| {
            ReportBlock::Note(ReportNote::builder().text(body).tone(tone).build())
        };
        let document = ReportDocument::builder()
            .title("Card split")
            .subtitle("July 2026")
            .sections(vec![
                ReportSection::builder()
                    .title("Summary")
                    .blocks(vec![
                        ReportBlock::Stats(vec![
                            ReportStat::builder()
                                .label("Share")
                                .value(ReportCell::Percent(dec!(0.125)))
                                .build(),
                            ReportStat::builder()
                                .label("Since")
                                .value(ReportCell::Date(date(2026, 7, 1)))
                                .tone(ReportTone::Warn)
                                .build(),
                        ]),
                        ReportBlock::Table(table()),
                    ])
                    .build(),
                ReportSection::builder()
                    .title("Detail: 山田")
                    .collapsed(true)
                    .blocks(vec![
                        ReportBlock::Chart(
                            ReportChart::builder()
                                .title("Spending")
                                .kind(ReportChartKind::StackedBar)
                                .series(vec![
                                    series("Food", [dec!(12.5), dec!(0)]),
                                    series("Travel", [dec!(3), dec!(4.005)]),
                                ])
                                .unit("AUD")
                                .build(),
                        ),
                        ReportBlock::Transactions(
                            ReportTransactionGroups::builder()
                                .title("Transactions")
                                .groups(vec![
                                    group(
                                        "Alex",
                                        Some(amount(dec!(27.5), "AUD")),
                                        vec![haircut, item("Cinema")],
                                    ),
                                    group("Nobody", None, vec![]),
                                ])
                                .build(),
                        ),
                        note("Settled monthly.\nAsk Alex.", ReportTone::Neutral),
                        note("One has no tag.", ReportTone::Bad),
                    ])
                    .build(),
            ])
            .build();

        insta::assert_snapshot!(render(&document, &decimals));
    }

    #[test]
    fn no_control_character_of_a_plugin_reaches_the_terminal() {
        let hostile = "a\u{1b}[31m\u{9b}2J\r\u{7}\nb\tc";
        let mut noted = item(hostile);
        noted.note = Some(hostile.to_owned());
        noted.amount = Some(amount(dec!(1), hostile));
        let document = ReportDocument::builder()
            .title(hostile)
            .subtitle(hostile)
            .sections(vec![
                ReportSection::builder()
                    .title(hostile)
                    .blocks(vec![
                        ReportBlock::Stats(vec![
                            ReportStat::builder()
                                .label(hostile)
                                .value(ReportCell::Tag(hostile.to_owned()))
                                .build(),
                        ]),
                        ReportBlock::Table(
                            ReportTable::builder()
                                .title(hostile)
                                .columns(vec![
                                    column(hostile, ReportAlign::Start),
                                    column(hostile, ReportAlign::Start),
                                ])
                                .rows(vec![row(
                                    vec![text(hostile), ReportCell::Account(hostile.to_owned())],
                                    ReportTone::Bad,
                                )])
                                .build(),
                        ),
                        ReportBlock::Chart(
                            ReportChart::builder()
                                .title(hostile)
                                .kind(ReportChartKind::Line)
                                .series(vec![series(hostile, [dec!(1), dec!(2)])])
                                .unit(hostile)
                                .build(),
                        ),
                        ReportBlock::Transactions(
                            ReportTransactionGroups::builder()
                                .title(hostile)
                                .groups(vec![
                                    ReportGroup::builder()
                                        .key("a")
                                        .label(hostile)
                                        .items(vec![noted])
                                        .build(),
                                ])
                                .build(),
                        ),
                        ReportBlock::Note(ReportNote::builder().text(hostile).build()),
                    ])
                    .build(),
            ])
            .build();

        let shown = render(&document, &decimals);
        assert!(!shown.contains(|c: char| c.is_control() && c != '\n'));
        insta::assert_snapshot!(shown);
    }

    #[rstest]
    #[case::whole(dec!(0.25), "25%")]
    #[case::one_decimal(dec!(0.125), "12.5%")]
    #[case::repeating(dec!(0.3333333333333333333333333333), "33.33%")]
    #[case::midpoint(dec!(-0.00125), "-0.13%")]
    #[case::rounds_to_zero(dec!(-0.00001), "0%")]
    #[case::hundred(dec!(1), "100%")]
    fn a_percent_has_at_most_two_decimals(#[case] fraction: Decimal, #[case] shown: &str) {
        assert_eq!(
            render_cell(&ReportCell::Percent(fraction), &decimals),
            shown
        );
    }

    #[test]
    fn a_description_lists_each_parameter_and_its_choices() {
        let param = |key: &str, kind, default| {
            ReportParamSpec::builder()
                .key(key)
                .label(format!("The {key}"))
                .kind(kind)
                .maybe_default(default)
                .build()
        };
        let option =
            |value: &str, label: &str| ReportChoice::builder().value(value).label(label).build();
        let info = ReportInfo::builder()
            .title("Card split")
            .description("Who owes what on the card.")
            .params(vec![
                param(
                    "owner",
                    ReportParamKind::Choice(vec![option("alex", "Alex"), option("sam", "Sam")]),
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
                ReportParamSpec::builder()
                    .key("until")
                    .label("The end")
                    .kind(ReportParamKind::Date)
                    .required(true)
                    .build(),
            ])
            .build();

        insta::assert_snapshot!(render_info(&info));
    }

    #[rstest]
    #[case::date(
        ReportParamKind::Date,
        "2026-12-15",
        Ok(ReportParamValue::Date(date(2026, 12, 15)))
    )]
    #[case::date_word(ReportParamKind::Date, "today", Err("expected YYYY-MM-DD"))]
    #[case::date_and_time(ReportParamKind::Date, "2026-07-01T10:00", Err("expected YYYY-MM-DD"))]
    #[case::date_without_dashes(ReportParamKind::Date, "20260801", Err("expected YYYY-MM-DD"))]
    #[case::range(
        ReportParamKind::Range,
        "2026-11-16..2026-12-16",
        Ok(ReportParamValue::Range { from: date(2026, 11, 16), until: date(2026, 12, 16) })
    )]
    #[case::range_without_dots(
        ReportParamKind::Range,
        "2026-11-16",
        Err("expected FROM..UNTIL, each YYYY-MM-DD")
    )]
    #[case::range_of_times(
        ReportParamKind::Range,
        "2026-07-01T10:00..2026-08-01",
        Err("expected FROM..UNTIL, each YYYY-MM-DD")
    )]
    #[case::boolean(ReportParamKind::Boolean, "true", Ok(ReportParamValue::Boolean(true)))]
    #[case::boolean_word(ReportParamKind::Boolean, "yes", Err("expected true or false"))]
    #[case::account(
        ReportParamKind::Account,
        "Expenses:Food",
        Ok(ReportParamValue::Account("Expenses:Food".to_owned()))
    )]
    fn parse_param_by_kind(
        #[case] kind: ReportParamKind,
        #[case] raw: &str,
        #[case] expected: Result<ReportParamValue, &str>,
    ) {
        let spec = ReportParamSpec::builder()
            .key("key")
            .label("Label")
            .kind(kind)
            .build();

        assert_eq!(parse_param(&spec, raw), expected.map_err(str::to_owned));
    }
}
