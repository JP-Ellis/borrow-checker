//! Translates between the `report` world's WIT types and `bc-core`'s.
//!
//! What a plugin returns is untrusted. A value that does not parse becomes a
//! message that names it, which the caller attributes to the plugin.

use core::str::FromStr as _;
use std::borrow::Cow;

use bc_core::ReportLedgerError;
use bc_core::ReporterError;
use bc_core::report_plugin as rp;
use bc_models::AccountType;
use bc_models::Amount;
use bc_models::CommodityCode;
use bc_models::PostingId;
use bc_models::TransactionId;
use jiff::civil::Date;
use rust_decimal::Decimal;

use crate::host::bindings::borrow_checker::sdk::types as wt;
use crate::report_host::bindings::borrow_checker::sdk::ledger as wl;
use crate::report_host::bindings::borrow_checker::sdk::report_types as wr;
use crate::translate::amount_to_wit;
use crate::translate::cost_to_wit;
use crate::translate::date_to_wit;
use crate::translate::metadata_to_wit;
use crate::translate::quote_to_wit;
use crate::translate::reconciliation_to_wit;

/// How many characters of a plugin's value a message quotes.
const MAX_QUOTED_CHARS: usize = 64;

/// How many bytes of a message or log text a plugin wrote are kept.
const MAX_TEXT_BYTES: usize = 4 << 10;

// MARK: Ledger, to the plugin

/// Converts a failed ledger read.
pub(crate) fn ledger_error_to_wit(error: ReportLedgerError) -> wl::LedgerError {
    match error {
        ReportLedgerError::InvalidQuery(message) => wl::LedgerError::InvalidQuery(message),
        ReportLedgerError::UnknownAccount(path) => wl::LedgerError::UnknownAccount(path),
        ReportLedgerError::Other(message) => wl::LedgerError::Other(message),
        other => wl::LedgerError::Other(other.to_string()),
    }
}

/// Converts a metadata list.
fn metadata(entries: &[bc_core::RawMetaEntry]) -> Result<Vec<wt::MetaEntry>, ReportLedgerError> {
    metadata_to_wit(entries).map_err(|error| ReportLedgerError::Other(error.to_string()))
}

/// Converts one leg.
fn posting_to_wit(posting: &rp::LedgerPosting) -> Result<wl::Posting, ReportLedgerError> {
    Ok(wl::Posting {
        id: posting.id.to_string(),
        account: posting.account.clone(),
        amount: posting.amount.as_ref().map(amount_to_wit),
        derived: posting.derived,
        tags: posting.tags.clone(),
        metadata: metadata(&posting.metadata)?,
        price: posting.price.as_ref().map(quote_to_wit),
        cost: posting.cost.as_ref().map(cost_to_wit),
        spread_from: posting.spread_from.map(date_to_wit),
        spread_until: posting.spread_until.map(date_to_wit),
    })
}

/// Converts a transaction.
///
/// # Errors
///
/// Returns [`ReportLedgerError::Other`] when a metadata value has no wire form.
pub(crate) fn transaction_to_wit(
    transaction: &rp::LedgerTransaction,
) -> Result<wl::Transaction, ReportLedgerError> {
    Ok(wl::Transaction {
        id: transaction.id.to_string(),
        date: date_to_wit(transaction.date),
        description: transaction.description.clone(),
        reconciliation: reconciliation_to_wit(transaction.reconciliation),
        tags: transaction.tags.clone(),
        metadata: metadata(&transaction.metadata)?,
        reverses: transaction.reverses.as_ref().map(ToString::to_string),
        postings: transaction
            .postings
            .iter()
            .map(posting_to_wit)
            .collect::<Result<_, _>>()?,
        matched_postings: transaction
            .matched_postings
            .iter()
            .map(ToString::to_string)
            .collect(),
    })
}

/// Converts an account.
///
/// # Errors
///
/// Returns [`ReportLedgerError::Other`] when its type has no wire form.
pub(crate) fn account_to_wit(account: rp::LedgerAccount) -> Result<wl::Account, ReportLedgerError> {
    Ok(wl::Account {
        id: account.id.to_string(),
        account_type: match account.account_type {
            AccountType::Asset => wl::AccountType::Asset,
            AccountType::Liability => wl::AccountType::Liability,
            AccountType::Equity => wl::AccountType::Equity,
            AccountType::Income => wl::AccountType::Income,
            AccountType::Expense => wl::AccountType::Expense,
            other => {
                return Err(ReportLedgerError::Other(format!(
                    "account `{}` is of type {other:?}, which a plugin cannot read",
                    account.path
                )));
            }
        },
        path: account.path,
        tags: account.tags,
        commodities: account
            .commodities
            .iter()
            .map(ToString::to_string)
            .collect(),
        opened_on: account.opened_on.map(date_to_wit),
        closed_on: account.closed_on.map(date_to_wit),
        archived: account.archived,
    })
}

/// Converts a dated balance.
pub(crate) fn dated_balance_to_wit(balance: &rp::DatedBalance) -> wl::DatedBalance {
    wl::DatedBalance {
        date: date_to_wit(balance.date),
        amounts: balance.amounts.iter().map(amount_to_wit).collect(),
    }
}

/// Converts the settings.
pub(crate) fn settings_to_wit(settings: &rp::LedgerSettings) -> wl::LedgerSettings {
    wl::LedgerSettings {
        today: date_to_wit(settings.today),
        display_commodity: settings.display_commodity.to_string(),
        financial_year_start_month: settings.financial_year_start_month,
        financial_year_start_day: settings.financial_year_start_day,
        fortnightly_anchor: settings.fortnightly_anchor.map(date_to_wit),
    }
}

// MARK: Parameters

/// Converts a parameter value of a run.
///
/// # Errors
///
/// Returns [`ReporterError::InvalidParam`] when its kind has no wire form.
pub(crate) fn param_to_wit(
    key: &str,
    value: &rp::ParamValue,
) -> Result<wr::ParamValue, ReporterError> {
    let data = match value {
        rp::ParamValue::Text(text) => wr::ParamData::Text(text.clone()),
        rp::ParamValue::Date(date) => wr::ParamData::Date(date_to_wit(*date)),
        rp::ParamValue::Range { from, until } => wr::ParamData::Range(wr::DateRange {
            from: date_to_wit(*from),
            until: date_to_wit(*until),
        }),
        rp::ParamValue::Account(path) => wr::ParamData::Account(path.clone()),
        rp::ParamValue::Tag(path) => wr::ParamData::Tag(path.clone()),
        rp::ParamValue::Boolean(flag) => wr::ParamData::Boolean(*flag),
        rp::ParamValue::Choice(choice) => wr::ParamData::Choice(choice.clone()),
        other => {
            return Err(ReporterError::InvalidParam(format!(
                "{key}: a plugin cannot take {other:?}"
            )));
        }
    };
    Ok(wr::ParamValue {
        key: key.to_owned(),
        value: data,
    })
}

/// Converts a declared default.
fn param_from_wit(value: wr::ParamData) -> Result<rp::ParamValue, String> {
    Ok(match value {
        wr::ParamData::Text(text) => rp::ParamValue::Text(text),
        wr::ParamData::Date(date) => rp::ParamValue::Date(date_from_wit(date)?),
        wr::ParamData::Range(range) => rp::ParamValue::Range {
            from: date_from_wit(range.from)?,
            until: date_from_wit(range.until)?,
        },
        wr::ParamData::Account(path) => rp::ParamValue::Account(path),
        wr::ParamData::Tag(path) => rp::ParamValue::Tag(path),
        wr::ParamData::Boolean(flag) => rp::ParamValue::Boolean(flag),
        wr::ParamData::Choice(choice) => rp::ParamValue::Choice(choice),
    })
}

/// Converts what a parameter accepts.
fn param_kind_from_wit(kind: wr::ParamKind) -> rp::ParamKind {
    match kind {
        wr::ParamKind::Text => rp::ParamKind::Text,
        wr::ParamKind::Date => rp::ParamKind::Date,
        wr::ParamKind::Range => rp::ParamKind::Range,
        wr::ParamKind::Account => rp::ParamKind::Account,
        wr::ParamKind::Tag => rp::ParamKind::Tag,
        wr::ParamKind::Boolean => rp::ParamKind::Boolean,
        wr::ParamKind::Choice(options) => rp::ParamKind::Choice(
            options
                .into_iter()
                .map(|option| {
                    rp::ChoiceOption::builder()
                        .value(option.value)
                        .label(option.label)
                        .build()
                })
                .collect(),
        ),
    }
}

/// Converts what a report declares about itself.
///
/// # Errors
///
/// Returns a message naming a default date that does not exist.
pub(crate) fn info_from_wit(info: wr::ReportInfo) -> Result<rp::Info, String> {
    let params = info
        .params
        .into_iter()
        .map(|spec| {
            Ok(rp::ParamSpec::builder()
                .key(spec.key)
                .label(spec.label)
                .required(spec.required)
                .kind(param_kind_from_wit(spec.kind))
                .maybe_default(spec.default.map(param_from_wit).transpose()?)
                .build())
        })
        .collect::<Result<_, String>>()?;
    Ok(rp::Info::builder()
        .title(info.title)
        .description(info.description)
        .params(params)
        .build())
}

// MARK: Values, from the plugin

/// Parses a date.
///
/// # Errors
///
/// Returns a message naming a date that does not exist.
pub(crate) fn date_from_wit(date: wt::Date) -> Result<Date, String> {
    let wt::Date { year, month, day } = date;
    let parse = || {
        Date::new(
            i16::try_from(year).ok()?,
            i8::try_from(month).ok()?,
            i8::try_from(day).ok()?,
        )
        .ok()
    };
    parse().ok_or_else(|| format!("`{year:04}-{month:02}-{day:02}` is not a date"))
}

/// Shortens a plugin's value to what a message can quote.
fn excerpt(value: &str) -> Cow<'_, str> {
    match value.char_indices().nth(MAX_QUOTED_CHARS) {
        Some((end, _)) => cut_at(value, end),
        None => Cow::Borrowed(value),
    }
}

/// Shortens a text a plugin wrote to [`MAX_TEXT_BYTES`].
pub(crate) fn cut_text(text: &str) -> Cow<'_, str> {
    cut_at(text, text.floor_char_boundary(MAX_TEXT_BYTES))
}

/// Ends `text` at the character boundary `end`, and marks what it leaves out.
fn cut_at(text: &str, end: usize) -> Cow<'_, str> {
    match text.split_at(end) {
        (_, "") => Cow::Borrowed(text),
        (kept, _) => Cow::Owned(format!("{kept}…")),
    }
}

/// Parses a decimal, keeping its stated scale.
fn decimal(text: &str) -> Result<Decimal, String> {
    Decimal::from_str_exact(text)
        .map_err(|error| format!("`{}` is not a decimal: {error}", excerpt(text)))
}

/// Parses a commodity code, which the ledger requires to be non-blank.
fn commodity(code: String) -> Result<CommodityCode, String> {
    if code.trim().is_empty() {
        return Err(format!("`{}` is not a commodity code", excerpt(&code)));
    }
    Ok(CommodityCode::new(code))
}

/// Parses an amount.
fn amount(amount: wt::Amount) -> Result<Amount, String> {
    Ok(Amount::new(
        decimal(&amount.value)?,
        commodity(amount.commodity)?,
    ))
}

/// Parses a transaction id. One that does not parse is in no ledger.
fn transaction_id(id: &str) -> Result<TransactionId, String> {
    TransactionId::from_str(id)
        .map_err(|_error| format!("transaction `{}` is not in the ledger", excerpt(id)))
}

/// Parses a posting id. One that does not parse is in no ledger.
fn posting_id(id: &str) -> Result<PostingId, String> {
    PostingId::from_str(id)
        .map_err(|_error| format!("posting `{}` is not in the ledger", excerpt(id)))
}

// MARK: Document, from the plugin

/// Converts every item of a list.
fn all<W, C>(items: Vec<W>, convert: impl Fn(W) -> Result<C, String>) -> Result<Vec<C>, String> {
    items.into_iter().map(convert).collect()
}

/// Converts a whole document.
///
/// # Errors
///
/// Returns a message naming the first value that does not parse.
pub(crate) fn document_from_wit(report: wr::Report) -> Result<rp::Document, String> {
    Ok(rp::Document::builder()
        .title(report.title)
        .maybe_subtitle(report.subtitle)
        .sections(all(report.sections, section)?)
        .warnings(report.warnings)
        .build())
}

/// Converts a section.
fn section(section: wr::Section) -> Result<rp::Section, String> {
    Ok(rp::Section::builder()
        .maybe_title(section.title)
        .collapsed(section.collapsed)
        .blocks(all(section.blocks, block)?)
        .build())
}

/// Converts a block.
fn block(block: wr::Block) -> Result<rp::Block, String> {
    Ok(match block {
        wr::Block::Stats(stats) => rp::Block::Stats(all(stats, stat)?),
        wr::Block::Table(inner) => rp::Block::Table(table(inner)?),
        wr::Block::Chart(inner) => rp::Block::Chart(chart(inner)?),
        wr::Block::Transactions(inner) => rp::Block::Transactions(
            rp::TransactionGroups::builder()
                .maybe_title(inner.title)
                .groups(all(inner.groups, group)?)
                .build(),
        ),
        wr::Block::Note(note) => rp::Block::Note(
            rp::Note::builder()
                .text(note.text)
                .tone(tone(note.tone))
                .build(),
        ),
    })
}

/// Converts a tone.
fn tone(tone: wr::Tone) -> rp::Tone {
    match tone {
        wr::Tone::Neutral => rp::Tone::Neutral,
        wr::Tone::Good => rp::Tone::Good,
        wr::Tone::Warn => rp::Tone::Warn,
        wr::Tone::Bad => rp::Tone::Bad,
    }
}

/// Converts a cell.
fn cell(cell: wr::Cell) -> Result<rp::Cell, String> {
    Ok(match cell {
        wr::Cell::Empty => rp::Cell::Empty,
        wr::Cell::Text(text) => rp::Cell::Text(text),
        wr::Cell::Amount(inner) => rp::Cell::Amount(amount(inner)?),
        wr::Cell::Number(text) => rp::Cell::Number(decimal(&text)?),
        wr::Cell::Percent(text) => rp::Cell::Percent(decimal(&text)?),
        wr::Cell::Date(date) => rp::Cell::Date(date_from_wit(date)?),
        wr::Cell::Account(path) => rp::Cell::Account(path),
        wr::Cell::Tag(path) => rp::Cell::Tag(path),
    })
}

/// Converts a headline figure.
fn stat(stat: wr::Stat) -> Result<rp::Stat, String> {
    Ok(rp::Stat::builder()
        .label(stat.label)
        .value(cell(stat.value)?)
        .tone(tone(stat.tone))
        .build())
}

/// Converts a row.
fn row(row: wr::Row) -> Result<rp::Row, String> {
    Ok(rp::Row::builder()
        .cells(all(row.cells, cell)?)
        .tone(tone(row.tone))
        .maybe_target(row.target)
        .build())
}

/// Converts a table.
fn table(table: wr::Table) -> Result<rp::Table, String> {
    let columns = table
        .columns
        .into_iter()
        .map(|column| {
            rp::Column::builder()
                .label(column.label)
                .align(match column.align {
                    wr::Align::Start => rp::Align::Start,
                    wr::Align::End => rp::Align::End,
                })
                .build()
        })
        .collect();
    Ok(rp::Table::builder()
        .maybe_title(table.title)
        .columns(columns)
        .rows(all(table.rows, row)?)
        .maybe_footer(table.footer.map(row).transpose()?)
        .build())
}

/// Converts a point.
fn point(point: wr::Point) -> Result<rp::Point, String> {
    Ok(rp::Point::builder()
        .x(cell(point.x)?)
        .y(decimal(&point.y)?)
        .build())
}

/// Converts a series.
fn series(series: wr::Series) -> Result<rp::Series, String> {
    Ok(rp::Series::builder()
        .label(series.label)
        .points(all(series.points, point)?)
        .build())
}

/// Converts a chart.
fn chart(chart: wr::Chart) -> Result<rp::Chart, String> {
    Ok(rp::Chart::builder()
        .maybe_title(chart.title)
        .kind(match chart.kind {
            wr::ChartKind::Bar => rp::ChartKind::Bar,
            wr::ChartKind::StackedBar => rp::ChartKind::StackedBar,
            wr::ChartKind::Line => rp::ChartKind::Line,
            wr::ChartKind::Area => rp::ChartKind::Area,
            wr::ChartKind::Pie => rp::ChartKind::Pie,
            wr::ChartKind::SplitBar => rp::ChartKind::SplitBar,
        })
        .series(all(chart.series, series)?)
        .maybe_unit(chart.unit.map(commodity).transpose()?)
        .build())
}

/// Converts one transaction of a group.
fn item(item: wr::Item) -> Result<rp::Item, String> {
    Ok(rp::Item::builder()
        .transaction(transaction_id(&item.transaction)?)
        .postings(all(item.postings, |id| posting_id(&id))?)
        .maybe_amount(item.amount.map(amount).transpose()?)
        .maybe_note(item.note)
        .build())
}

/// Converts a group.
fn group(group: wr::Group) -> Result<rp::Group, String> {
    Ok(rp::Group::builder()
        .key(group.key)
        .label(group.label)
        .maybe_total(group.total.map(amount).transpose()?)
        .items(all(group.items, item)?)
        .build())
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_core::RawMetaEntry;
    use bc_models::AccountId;
    use bc_models::Cost;
    use bc_models::MetaKey;
    use bc_models::Quote;
    use bc_models::Reconciliation;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal_macros::dec;

    use super::*;

    fn wit_date(year: i32, month: u8, day: u8) -> wt::Date {
        wt::Date { year, month, day }
    }

    fn wit_amount(value: &str, commodity: &str) -> wt::Amount {
        wt::Amount {
            value: value.to_owned(),
            commodity: commodity.to_owned(),
        }
    }

    fn wit_item(transaction: &str, postings: &[&str]) -> wr::Block {
        wr::Block::Transactions(wr::TransactionGroups {
            title: None,
            groups: vec![wr::Group {
                key: "k".to_owned(),
                label: "l".to_owned(),
                total: None,
                items: vec![wr::Item {
                    transaction: transaction.to_owned(),
                    postings: postings.iter().map(|&id| id.to_owned()).collect(),
                    amount: None,
                    note: None,
                }],
            }],
        })
    }

    fn wit_stat(value: wr::Cell) -> wr::Block {
        wr::Block::Stats(vec![wr::Stat {
            label: "l".to_owned(),
            value,
            tone: wr::Tone::Neutral,
        }])
    }

    fn wit_chart(y: &str, unit: &str) -> wr::Block {
        wr::Block::Chart(wr::Chart {
            title: None,
            kind: wr::ChartKind::Bar,
            series: vec![wr::Series {
                label: "l".to_owned(),
                points: vec![wr::Point {
                    x: wr::Cell::Empty,
                    y: y.to_owned(),
                }],
            }],
            unit: Some(unit.to_owned()),
        })
    }

    #[rstest]
    #[case::number(
        wit_stat(wr::Cell::Number("twenty".to_owned())),
        "`twenty` is not a decimal"
    )]
    #[case::percent(wit_stat(wr::Cell::Percent("5%".to_owned())), "`5%` is not a decimal")]
    #[case::amount(
        wit_stat(wr::Cell::Amount(wit_amount("1,5", "AUD"))),
        "`1,5` is not a decimal"
    )]
    #[case::blank_commodity(
        wit_stat(wr::Cell::Amount(wit_amount("1", " "))),
        "` ` is not a commodity code"
    )]
    #[case::day(
        wit_stat(wr::Cell::Date(wit_date(2026, 2, 30))),
        "`2026-02-30` is not a date"
    )]
    #[case::year(
        wit_stat(wr::Cell::Date(wit_date(70_000, 1, 1))),
        "`70000-01-01` is not a date"
    )]
    #[case::month(
        wit_stat(wr::Cell::Date(wit_date(2026, 200, 1))),
        "`2026-200-01` is not a date"
    )]
    #[case::point(wit_chart("NaN", "AUD"), "`NaN` is not a decimal")]
    #[case::unit(wit_chart("1", ""), "`` is not a commodity code")]
    #[case::long_value(
        wit_stat(wr::Cell::Number("é".repeat(65))),
        &format!("`{}…` is not a decimal", "é".repeat(64))
    )]
    #[case::transaction(
        wit_item("transaction_missing", &[]),
        "transaction `transaction_missing` is not in the ledger"
    )]
    #[case::posting(
        wit_item("transaction_01h455vb4pex5vsknk084sn02q", &["transaction_01h455vb4pex5vsknk084sn02q"]),
        "posting `transaction_01h455vb4pex5vsknk084sn02q` is not in the ledger"
    )]
    fn a_value_that_does_not_parse_is_named(#[case] block: wr::Block, #[case] problem: &str) {
        let report = wr::Report {
            title: "t".to_owned(),
            subtitle: None,
            sections: vec![wr::Section {
                title: None,
                collapsed: false,
                blocks: vec![block],
            }],
            warnings: vec![],
        };
        let message = document_from_wit(report).expect_err("the value is refused");
        assert!(message.starts_with(problem), "{message}");
    }

    #[test]
    fn a_choice_keeps_its_value_apart_from_its_label() {
        let kind = wr::ParamKind::Choice(vec![wr::ChoiceOption {
            value: "alex".to_owned(),
            label: "Alex's share".to_owned(),
        }]);
        assert_eq!(
            param_kind_from_wit(kind),
            rp::ParamKind::Choice(vec![
                rp::ChoiceOption::builder()
                    .value("alex")
                    .label("Alex's share")
                    .build()
            ])
        );
    }

    #[test]
    fn a_transaction_crosses_field_for_field() {
        let posting = PostingId::new();
        let id = TransactionId::new();
        let reversed = TransactionId::new();
        let transaction = rp::LedgerTransaction::builder()
            .id(id.clone())
            .date(date(2026, 8, 1))
            .description("Refund")
            .reconciliation(Reconciliation::Flagged)
            .tags(vec!["person:alex".to_owned()])
            .metadata(vec![RawMetaEntry::account_path(
                MetaKey::new("payer").expect("a valid key"),
                "Assets:Bank",
            )])
            .reverses(reversed.clone())
            .postings(vec![
                rp::LedgerPosting::builder()
                    .id(posting.clone())
                    .account("Liabilities:Card")
                    .amount(Amount::new(dec!(20.00), "AUD"))
                    .derived(true)
                    .tags(vec!["trip".to_owned()])
                    .price(Quote::PerUnit(Amount::new(dec!(1.50), "USD")))
                    .cost(
                        Cost::builder()
                            .basis(Quote::Total(Amount::new(dec!(25.00), "EUR")))
                            .build(),
                    )
                    .spread_from(date(2026, 8, 2))
                    .spread_until(date(2026, 8, 31))
                    .build(),
            ])
            .matched_postings(vec![posting.clone()])
            .build();

        assert_eq!(
            transaction_to_wit(&transaction),
            Ok(wl::Transaction {
                id: id.to_string(),
                date: wit_date(2026, 8, 1),
                description: "Refund".to_owned(),
                reconciliation: wt::Reconciliation::Flagged,
                tags: vec!["person:alex".to_owned()],
                metadata: vec![wt::MetaEntry {
                    key: "payer".to_owned(),
                    value: wt::MetaValue::Account("Assets:Bank".to_owned()),
                }],
                reverses: Some(reversed.to_string()),
                postings: vec![wl::Posting {
                    id: posting.to_string(),
                    account: "Liabilities:Card".to_owned(),
                    amount: Some(wit_amount("20.00", "AUD")),
                    derived: true,
                    tags: vec!["trip".to_owned()],
                    metadata: vec![],
                    price: Some(wt::Quote::PerUnit(wit_amount("1.50", "USD"))),
                    cost: Some(wt::Cost {
                        basis: wt::Quote::Total(wit_amount("25.00", "EUR")),
                        date: None,
                        label: None,
                    }),
                    spread_from: Some(wit_date(2026, 8, 2)),
                    spread_until: Some(wit_date(2026, 8, 31)),
                }],
                matched_postings: vec![posting.to_string()],
            })
        );
    }

    #[test]
    fn an_account_crosses_field_for_field() {
        let id = AccountId::new();
        let account = rp::LedgerAccount::builder()
            .id(id.clone())
            .path("Assets:Bank:Offset")
            .account_type(AccountType::Asset)
            .tags(vec!["person:alex".to_owned()])
            .commodities(vec![CommodityCode::new("AUD")])
            .opened_on(date(2025, 1, 2))
            .closed_on(date(2026, 3, 4))
            .archived(true)
            .build();
        assert_eq!(
            account_to_wit(account),
            Ok(wl::Account {
                id: id.to_string(),
                path: "Assets:Bank:Offset".to_owned(),
                account_type: wl::AccountType::Asset,
                tags: vec!["person:alex".to_owned()],
                commodities: vec!["AUD".to_owned()],
                opened_on: Some(wit_date(2025, 1, 2)),
                closed_on: Some(wit_date(2026, 3, 4)),
                archived: true,
            })
        );
    }

    #[test]
    fn settings_cross_field_for_field() {
        let settings = rp::LedgerSettings::builder()
            .today(date(2026, 8, 15))
            .display_commodity(CommodityCode::new("AUD"))
            .financial_year_start_month(7)
            .financial_year_start_day(1)
            .fortnightly_anchor(date(2026, 1, 5))
            .build();
        assert_eq!(
            settings_to_wit(&settings),
            wl::LedgerSettings {
                today: wit_date(2026, 8, 15),
                display_commodity: "AUD".to_owned(),
                financial_year_start_month: 7,
                financial_year_start_day: 1,
                fortnightly_anchor: Some(wit_date(2026, 1, 5)),
            }
        );
    }
}
