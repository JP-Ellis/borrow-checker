//! Output helpers for human-readable tables and JSON.

#![expect(
    clippy::print_stdout,
    reason = "CLI binary: stdout is the intended output channel"
)]

use bc_api::Reply;

use crate::auth_client::printable;
use crate::context::AppContext;
use crate::error::CliResult;

/// Prints a command's reply.
///
/// Each warning goes to stderr. Stdout gets the whole reply as JSON under
/// `--json`, warnings included, and otherwise whatever `render` prints.
///
/// # Arguments
///
/// * `ctx` - The application context, which knows whether `--json` is set.
/// * `reply` - What the command answered.
/// * `render` - Prints the value for a person.
///
/// # Errors
///
/// Returns [`crate::error::CliError::Json`] if serialisation fails.
pub fn emit<T>(ctx: &AppContext, reply: &Reply<T>, render: impl FnOnce(&T)) -> CliResult<()>
where
    T: serde::Serialize,
{
    let warnings: Vec<&str> = reply.warnings.iter().map(|w| w.message.as_str()).collect();
    warn_all(&warnings);
    if ctx.json {
        return print_json(reply);
    }
    render(&reply.value);
    Ok(())
}

/// Serialises `value` to pretty-printed JSON and prints it to stdout.
///
/// # Errors
///
/// Returns [`crate::error::CliError::Json`] if serialisation fails.
#[inline]
pub fn print_json<T>(value: &T) -> CliResult<()>
where
    T: serde::Serialize,
{
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

/// Prints a formatted table with column headers and rows to stdout.
///
/// Uses [`comfy_table`] with an ASCII style for clean, portable terminal
/// output without box-drawing characters.
///
/// # Arguments
///
/// * `headers` - Column header labels.
/// * `rows` - Table rows; each inner `Vec<String>` is one row of cell values.
#[inline]
pub fn print_table(headers: &[&str], rows: &[Vec<String>]) {
    println!("{}", format_table(headers, rows));
}

/// Renders a table in the same ASCII style [`print_table`] prints, without
/// the trailing newline.
///
/// # Arguments
///
/// * `headers` - Column header labels.
/// * `rows` - Table rows; each inner `Vec<String>` is one row of cell values.
#[inline]
#[must_use = "returns the rendered table without printing it"]
pub fn format_table(headers: &[&str], rows: &[Vec<String>]) -> String {
    format_aligned_table(headers, rows, &[])
}

/// Renders a table as [`format_table`] does, with some columns lined up on
/// their right edge, header included.
///
/// # Arguments
///
/// * `headers` - Column header labels.
/// * `rows` - Table rows; each inner `Vec<String>` is one row of cell values.
/// * `right` - The indexes of the columns to line up on the right.
#[must_use = "returns the rendered table without printing it"]
pub fn format_aligned_table(headers: &[&str], rows: &[Vec<String>], right: &[usize]) -> String {
    let mut table = comfy_table::Table::new();
    table
        .load_style(comfy_table::presets::ASCII_NO_BORDERS)
        .set_header(headers.to_vec());
    for row in rows {
        table.add_row(row.clone());
    }
    for index in right {
        if let Some(column) = table.column_mut(*index) {
            column.set_cell_alignment(comfy_table::CellAlignment::Right);
        }
    }
    table.to_string()
}

/// Formats `amounts` as `0.5 BTC, 100.00 USD`.
#[must_use = "returns the amounts as display text without printing them"]
pub fn format_amounts(amounts: &[bc_api::Amount]) -> String {
    amounts
        .iter()
        .map(|amount| format!("{} {}", amount.value, amount.currency_code))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Prints one `warning:` line per warning to stderr. A warning can quote a
/// plugin, so each is made [`printable_line`].
pub fn warn_all<W>(warnings: &[W])
where
    W: core::fmt::Display,
{
    for warning in warnings {
        #[expect(clippy::print_stderr, reason = "CLI output")]
        {
            eprintln!("warning: {}", printable_line(&warning.to_string()));
        }
    }
}

/// Makes `text`, which a plugin wrote, safe to print on one line: a newline or
/// tab becomes a space, and other control characters go.
#[must_use = "returns the cleaned text"]
pub fn printable_line(text: &str) -> String {
    printable(&text.replace(['\n', '\t'], " "))
}

/// Makes `text` safe to print as [`printable_line`] does, but keeps its lines.
#[must_use = "returns the cleaned text"]
pub fn printable_text(text: &str) -> String {
    text.split('\n')
        .map(printable_line)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Formats `value` rounded half away from zero and padded to `decimals` places.
#[must_use = "returns the rounded, padded text and leaves `value` unmodified"]
pub fn format_at(value: rust_decimal::Decimal, decimals: u8) -> String {
    let mut rounded = value.round_dp_with_strategy(
        u32::from(decimals),
        rust_decimal::RoundingStrategy::MidpointAwayFromZero,
    );
    rounded.rescale(u32::from(decimals));
    rounded.to_string()
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;

    use super::*;

    #[rstest]
    #[case(dec!(-12345.6700), 2, "-12345.67")]
    #[case(dec!(-0.05), 2, "-0.05")]
    #[case(dec!(3), 2, "3.00")]
    #[case(dec!(0.125), 2, "0.13")]
    #[case(dec!(1.5), 0, "2")]
    fn formats_at_precision(#[case] value: Decimal, #[case] decimals: u8, #[case] expected: &str) {
        assert_eq!(format_at(value, decimals), expected);
    }
}
