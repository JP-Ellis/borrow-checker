//! Line-oriented parser for the Beancount format.

use winnow::ModalResult;
use winnow::Parser;
use winnow::combinator::preceded;
use winnow::combinator::repeat;
use winnow::error::ParserError;
use winnow::token::take_till;
use winnow::token::take_while;

use crate::ast::Budget;
use crate::ast::BudgetPeriod;
use crate::ast::Directive;
use crate::ast::MetaEntry;
use crate::ast::MetaValue;
use crate::ast::Posting;
use crate::ast::PostingAmount;
use crate::ast::Transaction;
use crate::ast::TxFlag;

/// Undated directive keywords the importer knowingly ignores.
///
/// Listing them explicitly means an unrecognised keyword can be warned about
/// without also warning about every legitimate non-transaction line.
const TOLERATED_UNDATED: [&str; 6] = [
    "option", "plugin", "pushtag", "poptag", "pushmeta", "popmeta",
];

/// Dated directive keywords the importer knowingly ignores.
///
/// `open`, `close`, `commodity` and `balance` are parsed into their own
/// variants and so are absent here.
const TOLERATED_DATED: [&str; 7] = [
    "note", "price", "event", "document", "pad", "query", "custom",
];

/// Parses a complete Beancount file and returns its directives.
///
/// # Arguments
///
/// * `input` - The Beancount file content as a string slice.
///
/// # Returns
///
/// A list of parsed directives in document order.
///
/// # Errors
///
/// Returns a string describing the first parse error encountered.
pub(crate) fn parse(input: &str) -> Result<Vec<Directive>, String> {
    let mut directives = Vec::new();
    let mut lines = input.lines().enumerate().peekable();

    while let Some((idx, line)) = lines.next() {
        let line_no = idx.saturating_add(1);
        let trimmed = line.trim();

        if trimmed.is_empty()
            || trimmed.starts_with(';')
            || trimmed.starts_with('*')
            || trimmed.starts_with('#')
        {
            continue;
        }

        // An indented line belongs to the directive above it — a posting leg
        // or a metadata entry — and is never a top-level directive. A
        // transaction's body is consumed by `collect_body`; an indented line
        // reaching here follows a directive with no body.
        if line.starts_with([' ', '\t']) {
            continue;
        }

        if !trimmed.starts_with(|c: char| c.is_ascii_digit()) {
            directives.push(undated_directive(trimmed, line_no)?);
            continue;
        }

        // A Beancount directive needs at least "YYYY-MM-DD" (10 bytes); a
        // shorter digit-leading line is not a directive. A full-length prefix
        // that fails to parse as a date is a hard error, as before.
        let Some(date_str) = trimmed.get(..10) else {
            directives.push(Directive::Other);
            continue;
        };
        let mut date_input = date_str;
        let date = date(&mut date_input).map_err(|_| format!("invalid date in '{date_str}'"))?;
        let rest = trimmed.get(10..).unwrap_or_default().trim_start();

        if let Some((flag, r)) = rest
            .strip_prefix("* ")
            .map(|r| (TxFlag::Complete, r))
            .or_else(|| rest.strip_prefix("! ").map(|r| (TxFlag::Incomplete, r)))
            .or_else(|| rest.strip_prefix("txn ").map(|r| (TxFlag::Txn, r)))
        {
            let (payee, narration, tags) = parse_payee_narration(r.trim_start())?;
            let (postings, metadata) = collect_body(&mut lines)?;
            directives.push(Directive::Transaction(Transaction {
                date,
                flag,
                payee,
                narration,
                tags,
                postings,
                metadata,
                line: line_no,
            }));
        } else if let Some(r) = rest.strip_prefix("open ") {
            let body = r.split_once(';').map_or(r, |(before, _)| before).trim();
            let (account, tail) = body.split_once(char::is_whitespace).unwrap_or((body, ""));
            // A quoted booking method follows the currency list; it is not a code.
            let tail = tail.trim();
            let codes = tail.split_once('"').map_or(tail, |(before, _)| before);
            let currencies = codes
                .split(',')
                .map(str::trim)
                .filter(|code| !code.is_empty())
                .map(str::to_owned)
                .collect();
            directives.push(Directive::Open {
                date,
                account: account.to_owned(),
                currencies,
                line: line_no,
            });
        } else if let Some(r) = rest.strip_prefix("close ") {
            let account = r.split_once(';').map_or(r, |(before, _)| before).trim();
            directives.push(Directive::Close {
                date,
                account: account.to_owned(),
                line: line_no,
            });
        } else if let Some(r) = rest.strip_prefix("commodity ") {
            directives.push(Directive::Commodity {
                date,
                code: r.trim().to_owned(),
            });
        } else if let Some(r) = rest.strip_prefix("balance ") {
            // The amount may be an expression with inner spaces, so the
            // currency is the last word and the amount is everything between
            // it and the account. A `~ tolerance` before the currency is
            // dropped: the importer never checks the assertion.
            let r = r.split(';').next().unwrap_or(r).trim();
            let (account, rest) = r.split_once(' ').unwrap_or((r, ""));
            let (amount_str, currency) = rest.trim().rsplit_once(' ').unwrap_or((rest, ""));
            let amount_str = amount_str.split('~').next().unwrap_or(amount_str).trim();
            let amount = bc_expr::evaluate(amount_str)
                .map_err(|e| format!("bad balance amount: '{amount_str}': {e}"))?;
            let account = account.to_owned();
            let currency = currency.trim().to_owned();
            directives.push(Directive::Balance {
                date,
                account,
                amount,
                currency,
            });
        } else if let Some(r) = rest.strip_prefix("custom ") {
            directives.push(custom_directive(date, r.trim_start(), line_no));
        } else {
            directives.push(dated_directive(rest, line_no));
        }
    }

    Ok(directives)
}

/// Classifies a top-level line that does not begin with a date.
///
/// # Arguments
///
/// * `trimmed` - The line with surrounding whitespace removed.
/// * `line` - The 1-based source line number.
///
/// # Returns
///
/// [`Directive::Include`] for an `include`, [`Directive::Other`] for a
/// tolerated keyword, and [`Directive::Unknown`] otherwise.
///
/// # Errors
///
/// Returns an error if an `include` directive has no quoted path argument.
fn undated_directive(trimmed: &str, line: usize) -> Result<Directive, String> {
    let keyword = trimmed.split_whitespace().next().unwrap_or_default();

    if keyword == "include" {
        let rest = trimmed
            .get(keyword.len()..)
            .unwrap_or_default()
            .trim_start();
        let mut input = rest;
        let path = quoted_string(&mut input)
            .map_err(|_| format!("line {line}: include directive has no quoted path"))?;
        return Ok(Directive::Include { path, line });
    }

    if TOLERATED_UNDATED.contains(&keyword) {
        Ok(Directive::Other)
    } else {
        Ok(Directive::Unknown {
            keyword: keyword.to_owned(),
            line,
        })
    }
}

/// Classifies a dated line whose keyword has no dedicated AST variant.
///
/// `custom` is intercepted for `"budget"` before this list is consulted, so
/// it is never reached for that keyword — it stays in [`TOLERATED_DATED`]
/// because the list documents every keyword the importer knowingly ignores.
///
/// # Arguments
///
/// * `rest` - The portion of the line following the date, left-trimmed.
/// * `line` - The 1-based source line number.
///
/// # Returns
///
/// [`Directive::Other`] for a tolerated keyword, [`Directive::Unknown`]
/// otherwise.
fn dated_directive(rest: &str, line: usize) -> Directive {
    let keyword = rest.split_whitespace().next().unwrap_or_default();
    if TOLERATED_DATED.contains(&keyword) {
        Directive::Other
    } else {
        Directive::Unknown {
            keyword: keyword.to_owned(),
            line,
        }
    }
}

/// Classifies a `custom` directive: a Fava budget is parsed, anything else is
/// tolerated as [`Directive::Other`].
///
/// # Arguments
///
/// * `date` - The directive date.
/// * `rest` - The text after `custom `, left-trimmed.
/// * `line` - The 1-based source line number.
///
/// # Returns
///
/// [`Directive::Budget`] for `custom "budget" <Account> "<period>" <amount>
/// <Currency>`, [`Directive::MalformedBudget`] for a `"budget"` line that
/// does not fit that shape, and [`Directive::Other`] for any other custom
/// type.
fn custom_directive(date: bc_sdk::Date, rest: &str, line: usize) -> Directive {
    let mut input = rest;
    let Ok(kind) = quoted_string(&mut input) else {
        return Directive::Other;
    };
    if kind != "budget" {
        return Directive::Other;
    }
    match budget_body(date, input, line) {
        Ok(budget) => Directive::Budget(budget),
        Err(Malformed { reason, amountless }) => Directive::MalformedBudget {
            line,
            reason,
            amountless,
        },
    }
}

/// Why a budget line does not read as a budget.
struct Malformed {
    /// What was wrong with the line.
    reason: String,
    /// The line stops after its period: no amount and no currency.
    amountless: bool,
}

impl From<String> for Malformed {
    fn from(reason: String) -> Self {
        Self {
            reason,
            amountless: false,
        }
    }
}

/// Parses the `<Account> "<period>" <amount> <Currency>` tail of a budget
/// directive.
///
/// # Arguments
///
/// * `date` - The directive date.
/// * `input` - The text after `custom "budget"`.
/// * `line` - The 1-based source line number.
///
/// # Errors
///
/// Returns a message naming the missing or unreadable part: the account, the
/// quoted period word, the amount, the currency, or an amount that does not
/// evaluate. The message carries no line number; the caller adds the
/// location.
fn budget_body(date: bc_sdk::Date, input: &str, line: usize) -> Result<Budget, Malformed> {
    let body = input.split(';').next().unwrap_or(input).trim();
    if body.is_empty() {
        return Err("budget directive has no account".to_owned().into());
    }
    let (account, after_account) = body
        .split_once(char::is_whitespace)
        .ok_or_else(|| "budget directive has no period".to_owned())?;
    let mut after_account = after_account.trim_start();
    let word = quoted_string(&mut after_account)
        .map_err(|_| "budget directive has no quoted period".to_owned())?;
    let period =
        BudgetPeriod::parse(&word).ok_or_else(|| format!("unknown budget period '{word}'"))?;
    let tail = after_account.trim();
    if tail.is_empty() {
        return Err(Malformed {
            reason: "budget directive has no amount".to_owned(),
            amountless: true,
        });
    }
    let (amount_str, currency) = tail.rsplit_once(char::is_whitespace).ok_or_else(|| {
        format!("budget directive needs an amount and a currency, found '{tail}'")
    })?;
    let currency = currency.trim();
    if !is_commodity_code(currency) {
        return Err(format!(
            "budget directive has no currency: '{currency}' is not a commodity code"
        )
        .into());
    }
    let amount_str = amount_str.trim();
    let (amount, expression) =
        bc_expr::split(amount_str).map_err(|e| format!("bad budget amount '{amount_str}': {e}"))?;
    Ok(Budget {
        date,
        account: account.to_owned(),
        period,
        amount,
        expression,
        currency: currency.to_owned(),
        line,
    })
}

/// Reports whether `token` is a Beancount commodity code: an ASCII capital
/// followed by capitals, digits or any of `'._-`.
///
/// # Arguments
///
/// * `token` - The candidate, already trimmed.
fn is_commodity_code(token: &str) -> bool {
    let mut chars = token.chars();
    chars.next().is_some_and(|c| c.is_ascii_uppercase())
        && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || "'._-".contains(c))
}

/// Parses the payee/narration/tags portion of a transaction header.
///
/// # Arguments
///
/// * `s` - The string slice after the flag character.
///
/// # Returns
///
/// A tuple of `(Option<payee>, narration, tags)`. Tags are `#`-prefixed
/// tokens following the quoted strings, in source order with the `#`
/// stripped; `^`-prefixed link tokens are recognised and ignored. A trailing
/// `;` comment is stripped before tags are collected, and empty `#` tokens are
/// dropped.
///
/// # Errors
///
/// Returns an error if the number of quoted strings is not 1 or 2.
fn parse_payee_narration(s: &str) -> Result<(Option<String>, String, Vec<String>), String> {
    let mut input = s;
    let strings: Vec<String> = repeat(0.., preceded(take_till(0.., '"'), quoted_string))
        .parse_next(&mut input)
        .unwrap_or_default();
    if input.contains('"') {
        return Err(format!("unterminated string in: '{s}'"));
    }
    // A trailing `;` comment must not contribute tags; strip it first (mirrors
    // `parse_posting`). Empty `#` tokens are dropped.
    let tag_region = input.split(';').next().unwrap_or(input);
    let tags: Vec<String> = tag_region
        .split_whitespace()
        .filter_map(|token| token.strip_prefix('#'))
        .filter(|tag| !tag.is_empty())
        .map(str::to_owned)
        .collect();
    match strings.as_slice() {
        [only] => Ok((None, only.clone(), tags)),
        [payee, narration] => Ok((Some(payee.clone()), narration.clone(), tags)),
        _ => Err(format!(
            "expected 1 or 2 quoted strings, got {}: '{s}'",
            strings.len()
        )),
    }
}

/// Collects the indented lines following a transaction header.
///
/// A body line is either a posting or a `key: value` metadata entry. A
/// metadata entry attaches to the leg above it, and to the transaction itself
/// when no leg has been seen yet, which is beancount's own rule.
///
/// # Arguments
///
/// * `lines` - A peekable iterator over remaining input lines.
///
/// # Returns
///
/// The postings, and the transaction's own metadata entries.
///
/// # Errors
///
/// Returns an error if any posting line fails to parse.
fn collect_body<'a>(
    lines: &mut core::iter::Peekable<impl Iterator<Item = (usize, &'a str)>>,
) -> Result<(Vec<Posting>, Vec<MetaEntry>), String> {
    let mut postings: Vec<Posting> = Vec::new();
    let mut metadata: Vec<MetaEntry> = Vec::new();
    while let Some(&(_, next)) = lines.peek() {
        let starts_indented = next.starts_with(' ') || next.starts_with('\t');
        if !starts_indented {
            break;
        }
        // We just peeked successfully, so `next()` must return `Some`.
        let Some((_, line)) = lines.next() else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') {
            continue;
        }
        if let Some(entry) = parse_meta_line(trimmed) {
            match postings.last_mut() {
                Some(posting) => posting.metadata.push(entry),
                None => metadata.push(entry),
            }
            continue;
        }
        postings.push(parse_posting(trimmed)?);
    }
    Ok((postings, metadata))
}

/// Reads an indented line as a `key: value` metadata entry.
///
/// A key is `[a-z][A-Za-z0-9_-]*` followed by a colon and then whitespace or
/// the end of the line, which is what separates `note: hello` from the account
/// path `Assets:Bank` — an account's first character is uppercase, and no
/// space follows its colons. Without this rule a metadata line parses as a
/// posting on an account literally named `note:`.
///
/// A quoted value owns every character up to its closing quote, `;` included,
/// so a trailing comment is stripped only outside the quotes.
///
/// # Arguments
///
/// * `line` - A trimmed line from a transaction's body.
///
/// # Returns
///
/// The entry, or `None` when the line is not metadata.
fn parse_meta_line(line: &str) -> Option<MetaEntry> {
    let (key, rest) = line.split_once(':')?;
    let mut chars = key.chars();
    if !chars.next().is_some_and(|c| c.is_ascii_lowercase()) {
        return None;
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return None;
    }
    if !rest.is_empty() && !rest.starts_with([' ', '\t']) {
        return None;
    }
    let stated = rest.trim_start();
    let raw = if stated.starts_with('"') {
        let mut input = stated;
        match quoted_string(&mut input) {
            Ok(text) => {
                return Some(MetaEntry {
                    key: key.to_owned(),
                    value: MetaValue::Text(text),
                });
            }
            // An unterminated quote leaves nothing to tell a comment from the
            // string, so the line is kept whole rather than cut at a `;` that
            // may belong to the value.
            Err(_error) => stated,
        }
    } else {
        stated.split(';').next().unwrap_or(stated).trim_end()
    };
    Some(MetaEntry {
        key: key.to_owned(),
        value: parse_meta_value(raw),
    })
}

/// Reports whether a token is spelled like a beancount currency code.
///
/// Beancount writes a currency in upper case, so a lower-case or
/// space-carrying token after a number is prose and the line is text. Without
/// this, `invoice: 1502 rev B` becomes an amount denominated in `rev B`.
///
/// # Arguments
///
/// * `token` - The text following the number, already trimmed.
///
/// # Returns
///
/// Whether `token` can be a currency code.
fn is_currency(token: &str) -> bool {
    let mut chars = token.chars();
    chars.next().is_some_and(|c| c.is_ascii_uppercase())
        && chars.all(|c| {
            c.is_ascii_uppercase() || c.is_ascii_digit() || matches!(c, '\'' | '.' | '_' | '-')
        })
}

/// Types the value half of a metadata line.
///
/// Beancount's value grammar is wider than the seven types the host holds, so
/// a currency code, a `#`-prefixed tag and every unrecognised form all land
/// as text. That is what they are once they leave beancount's own semantics.
///
/// # Arguments
///
/// * `raw` - The value text, comment stripped and trimmed.
///
/// # Returns
///
/// The typed value.
fn parse_meta_value(raw: &str) -> MetaValue {
    if raw.starts_with('"') {
        let mut input = raw;
        if let Ok(text) = quoted_string(&mut input) {
            return MetaValue::Text(text);
        }
    }
    if raw == "TRUE" {
        return MetaValue::Boolean(true);
    }
    if raw == "FALSE" {
        return MetaValue::Boolean(false);
    }
    if raw.len() == 10 {
        let mut input = raw;
        if let Ok(parsed) = date(&mut input)
            && input.is_empty()
        {
            return MetaValue::Date(parsed);
        }
    }
    if let Some((value, currency)) = raw.rsplit_once(' ')
        && is_currency(currency.trim())
        && let Ok(parsed) = bc_expr::evaluate(value)
    {
        return MetaValue::Amount(PostingAmount {
            value: parsed,
            currency: currency.trim().to_owned(),
        });
    }
    if let Ok(parsed) = bc_expr::evaluate(raw) {
        return MetaValue::Number(parsed);
    }
    // An account path is capitalised and colon-separated. A bare capitalised
    // word with no colon is a currency code, which has no type of its own.
    if raw.contains(':') && raw.starts_with(|c: char| c.is_ascii_uppercase()) {
        return MetaValue::Account(raw.to_owned());
    }
    MetaValue::Text(raw.to_owned())
}

/// Parses a single posting line.
///
/// The amount and currency are optional: Beancount lets a posting omit them
/// entirely (e.g. `  Assets:Bank`), leaving the tool to derive the elided
/// amount so the transaction balances. A line with an account but no
/// double-space-separated amount parses to a `None` amount; a line that has
/// an amount section but a malformed number or missing currency still
/// errors.
///
/// The text after the account is read as units (`N CCY`), an optional cost
/// block (`{N CCY, YYYY-MM-DD, "label"}` in any order, or `{{…}}` for a
/// total), and an optional price (`@ N CCY` per unit, `@@ N CCY` total).
///
/// # Arguments
///
/// * `line` - A trimmed posting line (without leading whitespace).
///
/// # Returns
///
/// A [`Posting`] with an account, an optional amount/currency, and the price
/// and cost annotations the leg states.
///
/// # Errors
///
/// Returns an error if the posting has a malformed amount, currency, price
/// or cost block.
fn parse_posting(line: &str) -> Result<Posting, String> {
    let line_no_comment = line.split(';').next().unwrap_or(line).trim_end();

    // Find a double-space separator between the account and amount. Its
    // absence means the amount is elided, not an error.
    let Some(split_pos) = line_no_comment
        .as_bytes()
        .windows(2)
        .position(|w| w.first().copied() == Some(b' ') && w.get(1).copied() == Some(b' '))
    else {
        return Ok(Posting {
            account: line_no_comment.trim().to_owned(),
            amount: None,
            price: None,
            cost: None,
            metadata: Vec::new(),
        });
    };

    let account = line_no_comment
        .get(..split_pos)
        .unwrap_or_default()
        .trim()
        .to_owned();
    let rest = line_no_comment.get(split_pos..).unwrap_or_default().trim();
    let Annotations { units, cost, price } = split_annotations(rest, line_no_comment)?;

    let last_space = units
        .rfind(' ')
        .ok_or_else(|| format!("posting missing currency: '{units}'"))?;

    let amount_str = units.get(..last_space).unwrap_or_default().trim();
    // `last_space` is the byte index of ' ', so `last_space + 1` points to the
    // next character. Since ' ' is a single-byte ASCII codepoint the resulting
    // index is always on a UTF-8 boundary; we use `.get()` for safety.
    let currency_start = last_space.saturating_add(1);
    let currency = units
        .get(currency_start..)
        .unwrap_or_default()
        .trim()
        .to_owned();
    let value = bc_expr::evaluate(amount_str)
        .map_err(|e| format!("bad posting amount '{amount_str}' in: '{line_no_comment}': {e}"))?;

    let cost = cost
        .map(|(inner, total)| parse_cost_block(inner, total, line_no_comment))
        .transpose()?;
    let price = price
        .map(|(text, total)| parse_price(text, total, line_no_comment))
        .transpose()?;

    Ok(Posting {
        account,
        amount: Some(PostingAmount { value, currency }),
        price,
        cost,
        metadata: Vec::new(),
    })
}

/// The three parts of a posting's amount text, still unparsed.
///
/// Each annotation is its inner text plus whether it is the total form
/// (`{{…}}` / `@@`).
struct Annotations<'a> {
    /// The `N CCY` units text.
    units: &'a str,
    /// The text between the braces of a cost block, and whether it is `{{…}}`.
    cost: Option<(&'a str, bool)>,
    /// The text after the price marker, and whether it is `@@`.
    price: Option<(&'a str, bool)>,
}

/// Splits a posting's amount text into units, cost block and price.
///
/// Beancount orders them `UNITS [{COST} | {{COST}}] [@ PRICE | @@ PRICE]`.
///
/// # Arguments
///
/// * `rest` - The trimmed text after the account.
/// * `line` - The posting line without its comment, for diagnostics.
///
/// # Returns
///
/// The [`Annotations`] of the text.
///
/// # Errors
///
/// Returns an error if a cost block is not closed, or text follows the cost
/// block that is not a price.
fn split_annotations<'a>(rest: &'a str, line: &str) -> Result<Annotations<'a>, String> {
    let (units, after_units) = match rest.find('{') {
        Some(open) => (
            rest.get(..open).unwrap_or_default().trim(),
            rest.get(open..).unwrap_or_default(),
        ),
        None => match rest.find(" @") {
            Some(at) => (
                rest.get(..at).unwrap_or_default().trim(),
                rest.get(at..).unwrap_or_default().trim_start(),
            ),
            None => (rest, ""),
        },
    };

    let (cost, after_cost) = if let Some(inner_start) = after_units.strip_prefix("{{") {
        let close = inner_start
            .find("}}")
            .ok_or_else(|| format!("cost block is not closed in: '{line}'"))?;
        let after = inner_start
            .get(close.saturating_add(2)..)
            .unwrap_or_default()
            .trim();
        (
            Some((inner_start.get(..close).unwrap_or_default().trim(), true)),
            after,
        )
    } else if let Some(inner_start) = after_units.strip_prefix('{') {
        let close = inner_start
            .find('}')
            .ok_or_else(|| format!("cost block is not closed in: '{line}'"))?;
        let after = inner_start
            .get(close.saturating_add(1)..)
            .unwrap_or_default()
            .trim();
        (
            Some((inner_start.get(..close).unwrap_or_default().trim(), false)),
            after,
        )
    } else {
        (None, after_units)
    };

    let price = if let Some(text) = after_cost.strip_prefix("@@") {
        Some((text.trim(), true))
    } else if let Some(text) = after_cost.strip_prefix('@') {
        Some((text.trim(), false))
    } else if after_cost.is_empty() {
        None
    } else {
        return Err(format!(
            "unexpected '{after_cost}' after the cost block in: '{line}'"
        ));
    };

    Ok(Annotations { units, cost, price })
}

/// Reads an `N CCY` figure where `N` may be a number expression.
///
/// # Arguments
///
/// * `text` - The figure text.
///
/// # Returns
///
/// The amount, or `None` when `text` is not `N CCY`.
fn amount_with_currency(text: &str) -> Option<bc_sdk::Amount> {
    let (value, currency) = text.rsplit_once(' ')?;
    let currency = currency.trim();
    if !is_currency(currency) {
        return None;
    }
    let value = bc_expr::evaluate(value).ok()?;
    Some(bc_sdk::Amount::new(value, currency))
}

/// Reads the text after `@` or `@@`.
///
/// # Arguments
///
/// * `text` - The figure text after the marker.
/// * `total` - `true` for `@@`.
/// * `line` - The posting line without its comment, for diagnostics.
///
/// # Returns
///
/// The price in its stated form.
///
/// # Errors
///
/// Returns an error if the text is not `N CCY` or the figure is negative.
fn parse_price(text: &str, total: bool, line: &str) -> Result<bc_sdk::Quote, String> {
    let amount = amount_with_currency(text)
        .ok_or_else(|| format!("bad price '{text}' in: '{line}': expected 'N CCY'"))?;
    if amount.value.is_sign_negative() && !amount.value.is_zero() {
        return Err(format!("negative price not allowed in: '{line}'"));
    }
    Ok(if total {
        bc_sdk::Quote::Total(amount)
    } else {
        bc_sdk::Quote::PerUnit(amount)
    })
}

/// Splits a cost block's inner text into components on top-level commas.
///
/// A comma flanked by an ASCII digit on both sides is a digit-group
/// separator (Beancount's lexer reads `1,502.50` as one `NUMBER` token, and
/// [`bc_expr::evaluate`] already accepts it), so it stays inside its
/// component rather than splitting it.
///
/// # Arguments
///
/// * `inner` - The text between the cost block's braces.
///
/// # Returns
///
/// The trimmed, non-empty components, in their written order.
fn cost_components(inner: &str) -> Vec<&str> {
    let mut components = Vec::new();
    let mut start = 0;
    for (index, ch) in inner.char_indices() {
        if ch != ',' {
            continue;
        }
        let prev_digit = inner[..index]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_ascii_digit());
        let next_digit = inner[index.saturating_add(1)..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit());
        if prev_digit && next_digit {
            continue;
        }
        components.push(&inner[start..index]);
        start = index.saturating_add(1);
    }
    components.push(&inner[start..]);
    components
        .into_iter()
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .collect()
}

/// Reads the inside of a `{…}` or `{{…}}` cost block.
///
/// Components are comma-separated and may come in any order: one `N CCY`
/// amount, one `YYYY-MM-DD` date, one `"label"`. A block without an amount
/// (or with Beancount's `*` merge marker) selects a lot from inventory,
/// which needs booking this importer does not do.
///
/// # Arguments
///
/// * `inner` - The text between the braces.
/// * `total` - `true` for `{{…}}`.
/// * `line` - The posting line without its comment, for diagnostics.
///
/// # Returns
///
/// The cost basis with its lot date and label.
///
/// # Errors
///
/// Returns an error for a lot selection, a negative amount, a repeated
/// component, or a component that is none of the three.
fn parse_cost_block(inner: &str, total: bool, line: &str) -> Result<bc_sdk::Cost, String> {
    let mut amount: Option<bc_sdk::Amount> = None;
    let mut lot_date: Option<bc_sdk::Date> = None;
    let mut label: Option<String> = None;
    let mut selects_lot = false;

    for component in cost_components(inner) {
        if component == "*" {
            selects_lot = true;
        } else if component.starts_with('"') {
            let mut input = component;
            let text = quoted_string(&mut input).map_err(|_e| {
                format!(
                    "bad cost component '{component}' in: '{line}': expected 'N CCY', a YYYY-MM-DD date or a \"label\""
                )
            })?;
            if !input.trim().is_empty() {
                return Err(format!(
                    "bad cost component '{component}' in: '{line}': expected 'N CCY', a YYYY-MM-DD date or a \"label\""
                ));
            }
            if label.replace(text).is_some() {
                return Err(format!("cost block has two labels in: '{line}'"));
            }
        } else if component.len() == 10
            && let Ok(parsed) = date(&mut { component })
        {
            if lot_date.replace(parsed).is_some() {
                return Err(format!("cost block has two dates in: '{line}'"));
            }
        } else if let Some(parsed) = amount_with_currency(component) {
            if amount.replace(parsed).is_some() {
                return Err(format!("cost block has two amounts in: '{line}'"));
            }
        } else {
            return Err(format!(
                "bad cost component '{component}' in: '{line}': expected 'N CCY', a YYYY-MM-DD date or a \"label\""
            ));
        }
    }

    let Some(amount) = amount.filter(|_| !selects_lot) else {
        return Err(format!(
            "lot selection needs inventory booking, not supported yet (#518) in: '{line}'"
        ));
    };
    if amount.value.is_sign_negative() && !amount.value.is_zero() {
        return Err(format!("negative cost not allowed in: '{line}'"));
    }
    Ok(bc_sdk::Cost::builder()
        .basis(if total {
            bc_sdk::Quote::Total(amount)
        } else {
            bc_sdk::Quote::PerUnit(amount)
        })
        .maybe_date(lot_date)
        .maybe_label(label)
        .build())
}

/// Parses a strict `YYYY-MM-DD` date into a [`bc_sdk::Date`].
///
/// # Arguments
///
/// * `input` - The remaining input; the date prefix is consumed on success.
///
/// # Returns
///
/// The parsed [`bc_sdk::Date`].
///
/// # Errors
///
/// Backtracks if the input is not a `YYYY-MM-DD` date.
fn date(input: &mut &str) -> ModalResult<bc_sdk::Date> {
    let year: i32 = take_while(4, |c: char| c.is_ascii_digit())
        .try_map(str::parse)
        .parse_next(input)?;
    let _ = '-'.parse_next(input)?;
    let month: u8 = take_while(2, |c: char| c.is_ascii_digit())
        .try_map(str::parse)
        .parse_next(input)?;
    let _ = '-'.parse_next(input)?;
    let day: u8 = take_while(2, |c: char| c.is_ascii_digit())
        .try_map(str::parse)
        .parse_next(input)?;
    bc_sdk::Date::try_new(year, month, day).map_err(|_| winnow::error::ErrMode::from_input(input))
}

/// Parses a single `"`-delimited string, unescaping `\`-prefixed characters.
///
/// # Arguments
///
/// * `input` - The remaining input, expected to start at a `"`.
///
/// # Returns
///
/// The unescaped string contents.
///
/// # Errors
///
/// Backtracks if the input does not start with `"` or the string is
/// unterminated.
fn quoted_string(input: &mut &str) -> ModalResult<String> {
    let _ = '"'.parse_next(input)?;
    let mut buf = String::new();
    loop {
        let mut chars = input.chars();
        match chars.next() {
            Some('"') => {
                *input = chars.as_str();
                return Ok(buf);
            }
            Some('\\') => {
                let escaped = chars.next();
                *input = chars.as_str();
                if let Some(c) = escaped {
                    buf.push(c);
                }
            }
            Some(c) => {
                *input = chars.as_str();
                buf.push(c);
            }
            None => return Err(winnow::error::ErrMode::from_input(input)),
        }
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_sdk::Amount;
    use bc_sdk::Cost;
    use bc_sdk::Date;
    use bc_sdk::Quote;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;

    use super::*;
    use crate::ast::Directive;
    use crate::ast::TxFlag;

    #[test]
    fn parses_complete_transaction_with_payee_and_narration() {
        let input = "2025-01-15 * \"Woolworths\" \"Weekly groceries\"\n  Expenses:Food   50.00 AUD\n  Assets:Bank    -50.00 AUD\n";
        let directives = parse(input).expect("parse");
        let first = directives
            .first()
            .expect("should have at least one directive");
        let Directive::Transaction(tx) = first else {
            panic!("expected Transaction directive")
        };
        assert_eq!(tx.date, bc_sdk::Date::new(2025, 1, 15));
        assert_eq!(tx.flag, TxFlag::Complete);
        assert_eq!(tx.payee.as_deref(), Some("Woolworths"));
        assert_eq!(tx.narration, "Weekly groceries");
        assert_eq!(tx.postings.len(), 2);
        let first_posting = tx.postings.first().expect("should have postings");
        let amount = first_posting.amount.as_ref().expect("explicit amount");
        assert_eq!(amount.value, dec!(50.00));
        assert_eq!(amount.currency, "AUD");
    }

    #[test]
    fn parses_transaction_narration_only() {
        let input = "2025-01-15 * \"Just a narration\"\n  X:Y    1.00 AUD\n  X:Z   -1.00 AUD\n";
        let directives = parse(input).expect("parse");
        let first = directives
            .first()
            .expect("should have at least one directive");
        let Directive::Transaction(tx) = first else {
            panic!("expected Transaction directive")
        };
        assert_eq!(tx.payee, None);
        assert_eq!(tx.narration, "Just a narration");
    }

    #[test]
    fn parses_payee_narration_with_non_whitespace_separator() {
        let input = "2025-01-15 * \"Payee\"X\"Narration\"\n  X:Y    1.00 AUD\n  X:Z   -1.00 AUD\n";
        let directives = parse(input).expect("parse");
        let first = directives
            .first()
            .expect("should have at least one directive");
        let Directive::Transaction(tx) = first else {
            panic!("expected Transaction directive")
        };
        assert_eq!(tx.payee.as_deref(), Some("Payee"));
        assert_eq!(tx.narration, "Narration");
    }

    #[test]
    fn txn_keyword_parses_as_a_transaction() {
        let input =
            "2025-01-15 txn \"Payee\" \"Narration\"\n  X:Y    1.00 AUD\n  X:Z   -1.00 AUD\n";
        let directives = parse(input).expect("parse");
        let Some(Directive::Transaction(tx)) = directives.first() else {
            panic!("expected Transaction directive")
        };
        assert_eq!(tx.flag, TxFlag::Txn);
        assert_eq!(tx.payee.as_deref(), Some("Payee"));
        assert_eq!(tx.narration, "Narration");
        assert_eq!(tx.postings.len(), 2);
    }

    #[test]
    fn parses_incomplete_flag() {
        let input = "2025-01-15 ! \"Pending\"\n  X:Y    1.00 AUD\n  X:Z   -1.00 AUD\n";
        let directives = parse(input).expect("parse");
        let first = directives
            .first()
            .expect("should have at least one directive");
        let Directive::Transaction(tx) = first else {
            panic!("expected Transaction directive")
        };
        assert_eq!(tx.flag, TxFlag::Incomplete);
    }

    #[test]
    fn parses_open_directive() {
        let input = "2025-01-01 open Assets:Bank AUD\n";
        let directives = parse(input).expect("parse");
        let first = directives
            .first()
            .expect("should have at least one directive");
        assert!(matches!(first, Directive::Open { account, .. } if account == "Assets:Bank"));
    }

    #[rstest]
    #[case::no_currency("2019-03-01 open Assets:Bank:Checking", &[])]
    #[case::one("2019-03-01 open Assets:Bank:Checking AUD", &["AUD"])]
    #[case::several("2019-03-01 open Assets:Broker AUD,XTS", &["AUD", "XTS"])]
    #[case::spaced_list("2019-03-01 open Assets:Broker AUD, XTS", &["AUD", "XTS"])]
    #[case::booking("2019-03-01 open Assets:Broker XTS \"FIFO\"", &["XTS"])]
    #[case::comment("2019-03-01 open Assets:Bank:Checking AUD ; opened online", &["AUD"])]
    fn open_currencies(#[case] line: &str, #[case] expected: &[&str]) {
        let directives = parse(line).expect("parse");
        let Some(Directive::Open {
            currencies, line, ..
        }) = directives.first()
        else {
            panic!("not an open")
        };
        assert_eq!(currencies, expected);
        assert_eq!(*line, 1);
    }

    #[test]
    fn close_carries_its_line() {
        let directives =
            parse("; header\n2019-03-01 close Assets:Bank:Checking ; done\n").expect("parse");
        assert_eq!(
            directives,
            vec![Directive::Close {
                date: Date::new(2019, 3, 1),
                account: "Assets:Bank:Checking".to_owned(),
                line: 2,
            }]
        );
    }

    #[test]
    fn open_with_metadata_lines_is_one_directive() {
        let input = "2019-03-01 open Assets:Bank:Checking AUD ; opened online\n  \
                     note: \"x\"\n  export: TRUE\n";
        let directives = parse(input).expect("parse");
        assert_eq!(
            directives,
            vec![Directive::Open {
                date: Date::new(2019, 3, 1),
                account: "Assets:Bank:Checking".to_owned(),
                currencies: vec!["AUD".to_owned()],
                line: 1,
            }]
        );
    }

    #[test]
    fn parses_commodity_directive() {
        let input = "2025-01-01 commodity AUD\n";
        let directives = parse(input).expect("parse");
        let first = directives
            .first()
            .expect("should have at least one directive");
        assert!(matches!(first, Directive::Commodity { code, .. } if code == "AUD"));
    }

    #[test]
    fn comment_lines_skipped() {
        let input =
            "; comment\n* also comment\n2025-01-15 * \"X\"\n  A:B   1.00 AUD\n  A:C  -1.00 AUD\n";
        let directives = parse(input).expect("parse");
        assert_eq!(directives.len(), 1);
        let first = directives
            .first()
            .expect("should have at least one directive");
        assert!(matches!(first, Directive::Transaction(_)));
    }

    #[test]
    fn transaction_line_number_is_the_header_line_not_line_one() {
        // A comment and a blank line precede the transaction, so the header
        // sits on line 3. This catches both an off-by-one and a bug that
        // anchors the count to the wrong line (e.g. the first posting).
        let input = "; comment\n\n2025-01-15 * \"Woolworths\" \"Groceries\"\n  Expenses:Food   50.00 AUD\n  Assets:Bank  -50.00 AUD\n";
        let directives = parse(input).expect("parse");
        let Directive::Transaction(tx) = directives.first().expect("directive") else {
            panic!("expected Transaction directive")
        };
        assert_eq!(
            tx.line, 3,
            "header is on line 3, not the first posting line"
        );
    }

    #[test]
    fn parse_date_rejects_invalid_separators() {
        let mut bad = "2025X01Y15";
        assert!(date(&mut bad).is_err(), "non-hyphen separators should fail");
        let mut good = "2025-01-15";
        assert!(date(&mut good).is_ok(), "valid date should parse");
    }

    #[test]
    fn date_parses_hyphenated() {
        let mut input = "2025-01-15 rest";
        let d = date(&mut input).expect("date");
        assert_eq!(d, bc_sdk::Date::new(2025, 1, 15));
        assert_eq!(input, " rest");
    }

    #[test]
    fn date_rejects_non_hyphen_separator() {
        let mut input = "2025X01Y15";
        assert!(date(&mut input).is_err());
    }

    #[test]
    fn quoted_string_reads_escapes() {
        let mut input = r#""a\"b" tail"#;
        let s = quoted_string(&mut input).expect("string");
        assert_eq!(s, "a\"b");
        assert_eq!(input, " tail");
    }

    #[test]
    fn quoted_string_unterminated_errors() {
        let mut input = r#""oops"#;
        assert!(quoted_string(&mut input).is_err());
    }

    #[test]
    fn parse_rejects_invalid_full_length_date() {
        let input = "2025-13-45 * \"Groceries\"\n";
        assert!(parse(input).is_err());
    }

    #[test]
    fn parse_treats_short_digit_leading_line_as_other() {
        let input = "2025\n";
        let directives = parse(input).expect("parse");
        assert_eq!(directives, vec![Directive::Other]);
    }

    #[test]
    fn parse_rejects_unterminated_quoted_string() {
        let input = "2025-01-15 * \"Payee\" \"Unterminated\n";
        assert!(parse(input).is_err());
    }

    #[test]
    fn parse_posting_without_amount_is_elided() {
        let input =
            "2025-01-15 * \"Payee\" \"Elided leg\"\n  Expenses:Food   50.00 AUD\n  Assets:Bank\n";
        let directives = parse(input).expect("parse");
        let Directive::Transaction(tx) = directives.first().expect("directive") else {
            panic!("expected Transaction directive")
        };
        assert_eq!(tx.postings.len(), 2);
        let explicit = tx.postings.first().expect("first posting");
        let amount = explicit.amount.as_ref().expect("explicit amount");
        assert_eq!(amount.value, dec!(50.00));
        assert_eq!(amount.currency, "AUD");
        let elided = tx.postings.get(1).expect("second posting");
        assert_eq!(elided.account, "Assets:Bank");
        assert_eq!(elided.amount, None);
    }

    #[test]
    fn parse_posting_with_malformed_amount_still_errors() {
        let input =
            "2025-01-15 * \"Payee\" \"Bad amount\"\n  Expenses:Food   fifty AUD\n  Assets:Bank\n";
        assert!(parse(input).is_err());
    }

    #[test]
    fn parse_transaction_header_collects_tags_in_order() {
        let input =
            "2025-06-27 * \"Payee\" \"Narration\" #alice #groceries\n  A:B   1.00 AUD\n  A:C\n";
        let directives = parse(input).expect("parse");
        let Directive::Transaction(tx) = directives.first().expect("directive") else {
            panic!("expected Transaction directive")
        };
        assert_eq!(tx.tags, vec!["alice".to_owned(), "groceries".to_owned()]);
    }

    #[test]
    fn parse_transaction_header_without_tags_is_empty() {
        let input = "2025-01-15 * \"Payee\" \"Narration\"\n  A:B   1.00 AUD\n  A:C  -1.00 AUD\n";
        let directives = parse(input).expect("parse");
        let Directive::Transaction(tx) = directives.first().expect("directive") else {
            panic!("expected Transaction directive")
        };
        assert!(tx.tags.is_empty());
    }

    #[test]
    fn parse_transaction_header_ignores_tags_in_comment() {
        let input =
            "2025-06-27 * \"Payee\" \"Narration\" #real ; note #fake\n  A:B   1.00 AUD\n  A:C\n";
        let directives = parse(input).expect("parse");
        let Directive::Transaction(tx) = directives.first().expect("directive") else {
            panic!("expected Transaction directive")
        };
        assert_eq!(
            tx.tags,
            vec!["real".to_owned()],
            "a #token inside a trailing ; comment must not be collected as a tag"
        );
    }

    #[test]
    fn parse_transaction_header_ignores_link_tokens() {
        let input = "2025-01-15 * \"Payee\" \"Narration\" ^some-link #alice\n  A:B   1.00 AUD\n  A:C  -1.00 AUD\n";
        let directives = parse(input).expect("parse");
        let Directive::Transaction(tx) = directives.first().expect("directive") else {
            panic!("expected Transaction directive")
        };
        assert_eq!(tx.tags, vec!["alice".to_owned()]);
    }

    #[test]
    fn parses_include_directive() {
        let directives = parse("include \"ledger/2025-01.bean\"\n").expect("parse");
        assert_eq!(
            directives,
            vec![Directive::Include {
                path: "ledger/2025-01.bean".to_owned(),
                line: 1,
            }]
        );
    }

    #[test]
    fn parses_include_path_containing_spaces_and_colons() {
        // The path is a quoted string, so neither a space nor the account
        // separator terminates it.
        let directives = parse("include \"my ledger/a:b.bean\"\n").expect("parse");
        assert_eq!(
            directives,
            vec![Directive::Include {
                path: "my ledger/a:b.bean".to_owned(),
                line: 1,
            }]
        );
    }

    #[test]
    fn include_without_a_quoted_path_is_a_parse_error() {
        // An include the parser cannot read is not a warning: the importer would
        // have no way to know what it failed to pull in.
        let err = parse("include ledger.bean\n").expect_err("malformed include must fail");
        assert!(
            err.contains("include") && err.contains("1"),
            "the error names the directive and its line: {err}"
        );
    }

    #[test]
    fn tolerated_undated_directives_are_other() {
        let directives =
            parse("option \"title\" \"Household\"\nplugin \"beancount.plugins.auto\"\n")
                .expect("parse");
        assert_eq!(directives, vec![Directive::Other, Directive::Other]);
    }

    #[test]
    fn tolerated_dated_directives_are_other() {
        let directives = parse(
            "2025-01-01 custom \"fava-option\" \"x\" \"y\"\n2025-01-02 note Assets:Bank \"hi\"\n",
        )
        .expect("parse");
        assert_eq!(directives, vec![Directive::Other, Directive::Other]);
    }

    #[rstest::rstest]
    #[case("\"daily\" 5.00 AUD", BudgetPeriod::Daily, dec!(5.00), None)]
    #[case("\"weekly\" 50.00 AUD", BudgetPeriod::Weekly, dec!(50.00), None)]
    #[case("\"monthly\" 500.00 AUD", BudgetPeriod::Monthly, dec!(500.00), None)]
    #[case("\"quarterly\" 1,500.00 AUD", BudgetPeriod::Quarterly, dec!(1500.00), None)]
    #[case("\"yearly\" 0.00 AUD", BudgetPeriod::Yearly, dec!(0.00), None)]
    #[case("\"yearly\" -1200.00 AUD", BudgetPeriod::Yearly, dec!(-1200.00), None)]
    #[case(
        "\"daily\" (100,000 * 0.05 / 365 / 2) AUD",
        BudgetPeriod::Daily,
        dec!(6.8493150684931506849315068495),
        Some("(100,000 * 0.05 / 365 / 2)")
    )]
    #[case("\"monthly\"   500.00   AUD  ; a comment", BudgetPeriod::Monthly, dec!(500.00), None)]
    fn parses_budget_directive(
        #[case] tail: &str,
        #[case] period: BudgetPeriod,
        #[case] amount: Decimal,
        #[case] expression: Option<&str>,
    ) {
        let input = format!("2026-01-01 custom \"budget\" Expenses:Widgets {tail}\n");
        let directives = parse(&input).expect("parse");
        assert_eq!(
            directives,
            vec![Directive::Budget(Budget {
                date: bc_sdk::Date::new(2026, 1, 1),
                account: "Expenses:Widgets".to_owned(),
                period,
                amount,
                expression: expression.map(str::to_owned),
                currency: "AUD".to_owned(),
                line: 1,
            })]
        );
    }

    #[test]
    fn non_budget_custom_directive_is_other() {
        let directives = parse("2026-01-01 custom \"fava-option\" \"x\" \"y\"\n").expect("parse");
        assert_eq!(directives, vec![Directive::Other]);
    }

    #[rstest::rstest]
    #[case("\"fortnightly\" 5.00 AUD", "unknown budget period 'fortnightly'")]
    #[case("\"monthly\" (1 + 2 AUD", "expected ')' at end of input")]
    #[case("\"monthly\"", "no amount")]
    #[case("\"monthly\" 500.00", "needs an amount and a currency")]
    #[case("\"monthly\" (1 + 2)", "'2)' is not a commodity code")]
    #[case("\"monthly\" 500.00 aud", "'aud' is not a commodity code")]
    #[case("\"Monthly\" 500.00 AUD", "unknown budget period 'Monthly'")]
    #[case("", "no period")]
    #[case("monthly 500.00 AUD", "no quoted period")]
    fn malformed_budget_directive_is_carried(#[case] tail: &str, #[case] fragment: &str) {
        let input = format!("2026-01-01 custom \"budget\" Expenses:Widgets {tail}\n");
        let directives = parse(&input).expect("a malformed budget does not fail the parse");
        let [
            Directive::MalformedBudget {
                line,
                reason,
                amountless,
            },
        ] = directives.as_slice()
        else {
            panic!("expected one MalformedBudget, got {directives:?}");
        };
        assert_eq!(*line, 1);
        assert!(reason.contains(fragment), "{reason}");
        assert_eq!(*amountless, fragment == "no amount");
    }

    #[test]
    fn budget_with_empty_body_is_carried() {
        let directives = parse("2026-01-01 custom \"budget\"\n").expect("parse");
        let [Directive::MalformedBudget { reason, .. }] = directives.as_slice() else {
            panic!("expected one MalformedBudget, got {directives:?}");
        };
        assert!(reason.contains("no account"), "{reason}");
    }

    #[test]
    fn malformed_budget_does_not_block_following_transaction() {
        let input = "2026-01-01 custom \"budget\" Expenses:Widgets \"monthly\"\n\
                     2026-01-02 * \"Generic Store\" \"Widgets\"\n  Expenses:Widgets  5.00 AUD\n  Assets:Bank\n";
        let directives = parse(input).expect("parse");
        assert_eq!(directives.len(), 2);
        assert!(matches!(
            directives.first(),
            Some(Directive::MalformedBudget { .. })
        ));
        assert!(matches!(directives.get(1), Some(Directive::Transaction(_))));
    }

    #[test]
    fn unrecognised_undated_keyword_is_unknown() {
        let directives = parse("; a comment\nfrobnicate whatever\n").expect("parse");
        assert_eq!(
            directives,
            vec![Directive::Unknown {
                keyword: "frobnicate".to_owned(),
                line: 2,
            }]
        );
    }

    #[test]
    fn unrecognised_dated_keyword_is_unknown() {
        // A keyword this parser does not handle must announce itself rather
        // than vanish.
        let directives = parse("2025-01-01 frobnicate Assets:A\n").expect("parse");
        assert_eq!(
            directives,
            vec![Directive::Unknown {
                keyword: "frobnicate".to_owned(),
                line: 1,
            }]
        );
    }

    #[test]
    fn indented_lines_are_never_top_level_directives() {
        // Metadata hanging off a directive is indented. Treating it as a
        // top-level directive would warn about every metadata key in the ledger.
        let directives =
            parse("2025-01-01 open Assets:Bank AUD\n  export: \"schwab\"\n").expect("parse");
        assert_eq!(
            directives,
            vec![Directive::Open {
                date: bc_sdk::Date::new(2025, 1, 1),
                account: "Assets:Bank".to_owned(),
                currencies: vec!["AUD".to_owned()],
                line: 1,
            }]
        );
    }

    /// Extracts the sole transaction from a parsed file.
    fn only_transaction(input: &str) -> Transaction {
        let directives = parse(input).expect("parse");
        let first = directives.into_iter().next().expect("one directive");
        let Directive::Transaction(tx) = first else {
            panic!("expected a transaction directive")
        };
        tx
    }

    /// Beancount's value grammar is wider than the seven types the host holds,
    /// so a currency code and a tag land as text.
    #[test]
    fn a_metadata_value_takes_the_type_its_syntax_states() {
        assert_eq!(
            parse_meta_value("\"hello!\""),
            MetaValue::Text("hello!".to_owned())
        );
        assert_eq!(parse_meta_value("TRUE"), MetaValue::Boolean(true));
        assert_eq!(parse_meta_value("FALSE"), MetaValue::Boolean(false));
        assert_eq!(
            parse_meta_value("2026-01-15"),
            MetaValue::Date(bc_sdk::Date::new(2026, 1, 15))
        );
        assert_eq!(
            parse_meta_value("1502.50"),
            MetaValue::Number(dec!(1502.50))
        );
        assert_eq!(
            parse_meta_value("42.00 AUD"),
            MetaValue::Amount(PostingAmount {
                value: dec!(42.00),
                currency: "AUD".to_owned(),
            })
        );
        assert_eq!(
            parse_meta_value("Assets:Bank:Savings"),
            MetaValue::Account("Assets:Bank:Savings".to_owned())
        );
        assert_eq!(parse_meta_value("AUD"), MetaValue::Text("AUD".to_owned()));
        assert_eq!(
            parse_meta_value("#holiday"),
            MetaValue::Text("#holiday".to_owned())
        );
        assert_eq!(
            parse_meta_value("bare words"),
            MetaValue::Text("bare words".to_owned())
        );
    }

    #[test]
    fn metadata_attaches_to_the_transaction_before_any_leg() {
        let tx = only_transaction(
            "2026-01-15 * \"Generic Grocer\" \"Weekly shop\"\n\
             \x20 note: reimbursable\n\
             \x20 invoice: 1502\n\
             \x20 Expenses:Food   50.00 AUD\n\
             \x20 Assets:Bank    -50.00 AUD\n",
        );

        assert_eq!(
            tx.metadata,
            vec![
                MetaEntry {
                    key: "note".to_owned(),
                    value: MetaValue::Text("reimbursable".to_owned()),
                },
                MetaEntry {
                    key: "invoice".to_owned(),
                    value: MetaValue::Number(dec!(1502)),
                },
            ]
        );
        assert_eq!(tx.postings.len(), 2);
        assert!(
            tx.postings.iter().all(|p| p.metadata.is_empty()),
            "no leg was named before these entries"
        );
    }

    #[test]
    fn metadata_after_a_leg_attaches_to_that_leg() {
        let tx = only_transaction(
            "2026-01-15 * \"Weekly shop\"\n\
             \x20 Expenses:Health   100.00 AUD\n\
             \x20   note: appointment\n\
             \x20 Assets:Bank      -100.00 AUD\n",
        );

        assert!(tx.metadata.is_empty(), "the entry belongs to the first leg");
        let first = tx.postings.first().expect("two legs");
        assert_eq!(
            first.metadata,
            vec![MetaEntry {
                key: "note".to_owned(),
                value: MetaValue::Text("appointment".to_owned()),
            }]
        );
        assert!(tx.postings.get(1).expect("two legs").metadata.is_empty());
    }

    /// Metadata permits repeated keys, so both survive.
    #[test]
    fn a_repeated_metadata_key_keeps_both_entries() {
        let tx = only_transaction(
            "2026-01-15 * \"Weekly shop\"\n\
             \x20 note: first\n\
             \x20 note: second\n\
             \x20 Assets:Bank    -50.00 AUD\n",
        );

        let values: Vec<&MetaValue> = tx.metadata.iter().map(|e| &e.value).collect();
        assert_eq!(
            values,
            vec![
                &MetaValue::Text("first".to_owned()),
                &MetaValue::Text("second".to_owned()),
            ]
        );
    }

    /// Before metadata was parsed, every indented line was a posting, so
    /// `note: hello` became a leg on an account named `note:`.
    #[test]
    fn a_metadata_line_is_no_longer_read_as_a_posting() {
        let tx = only_transaction(
            "2026-01-15 * \"Weekly shop\"\n\
             \x20 note: hello\n\
             \x20 Assets:Bank    -50.00 AUD\n",
        );

        let accounts: Vec<&str> = tx.postings.iter().map(|p| p.account.as_str()).collect();
        assert_eq!(accounts, vec!["Assets:Bank"]);
    }

    /// An account path is capitalised and takes no space after its colon, so
    /// it must not be mistaken for a metadata key.
    #[test]
    fn an_account_line_is_not_metadata() {
        assert_eq!(parse_meta_line("Assets:Bank    -50.00 AUD"), None);
        assert_eq!(parse_meta_line("a:b"), None, "a value needs whitespace");
        assert_eq!(parse_meta_line("no colon here"), None);
    }

    /// A trailing comment is not part of the value.
    #[test]
    fn a_metadata_value_drops_its_trailing_comment() {
        assert_eq!(
            parse_meta_line("note: hello ; and a comment"),
            Some(MetaEntry {
                key: "note".to_owned(),
                value: MetaValue::Text("hello".to_owned()),
            })
        );
    }

    /// A quoted value owns its own semicolons, so the comment rule must not
    /// cut one in half.
    #[test]
    fn a_quoted_metadata_value_keeps_its_semicolons() {
        assert_eq!(
            parse_meta_line(r#"note: "a;b" ; and a comment"#),
            Some(MetaEntry {
                key: "note".to_owned(),
                value: MetaValue::Text("a;b".to_owned()),
            })
        );
    }

    /// An unterminated quote leaves no comment to strip, so the line survives
    /// whole instead of losing everything past its first semicolon.
    #[test]
    fn an_unterminated_quoted_value_keeps_its_whole_text() {
        assert_eq!(
            parse_meta_line(r#"note: "hello ; world"#),
            Some(MetaEntry {
                key: "note".to_owned(),
                value: MetaValue::Text(r#""hello ; world"#.to_owned()),
            })
        );
    }

    /// A key with nothing after it is still a key. Read as a posting it would
    /// put a leg on an account named `note:`.
    #[test]
    fn a_metadata_key_with_no_value_is_still_metadata() {
        let tx = only_transaction(
            "2026-01-15 * \"Weekly shop\"\n\
             \x20 note:\n\
             \x20 Assets:Bank    -50.00 AUD\n",
        );

        assert_eq!(
            tx.metadata,
            vec![MetaEntry {
                key: "note".to_owned(),
                value: MetaValue::Text(String::new()),
            }]
        );
        let accounts: Vec<&str> = tx.postings.iter().map(|p| p.account.as_str()).collect();
        assert_eq!(accounts, vec!["Assets:Bank"]);
    }

    /// A number followed by prose is prose. Only an upper-case token after a
    /// number denominates an amount.
    #[test]
    fn a_number_followed_by_prose_is_text() {
        assert_eq!(
            parse_meta_value("1502 rev B"),
            MetaValue::Text("1502 rev B".to_owned())
        );
        assert_eq!(
            parse_meta_value("42.00 aud"),
            MetaValue::Text("42.00 aud".to_owned())
        );
    }

    #[test]
    fn a_balance_amount_may_carry_digit_groups() {
        let directives =
            parse("2026-01-31 balance Assets:Bank  1,234,567.89 AUD\n").expect("parses");
        assert_eq!(
            directives,
            vec![Directive::Balance {
                date: bc_sdk::Date::new(2026, 1, 31),
                account: "Assets:Bank".to_owned(),
                amount: dec!(1234567.89),
                currency: "AUD".to_owned(),
            }]
        );
    }

    #[test]
    fn a_balance_amount_may_be_an_expression() {
        let directives =
            parse("2026-01-31 balance Assets:Bank  (1,000.00 - 250.00) AUD\n").expect("parses");
        assert_eq!(
            directives,
            vec![Directive::Balance {
                date: bc_sdk::Date::new(2026, 1, 31),
                account: "Assets:Bank".to_owned(),
                amount: dec!(750.00),
                currency: "AUD".to_owned(),
            }]
        );
    }

    #[test]
    fn a_balance_line_drops_its_trailing_comment() {
        let directives = parse("2026-01-31 balance Assets:Bank  1,000.00 AUD ; closing balance\n")
            .expect("parses");
        assert_eq!(
            directives,
            vec![Directive::Balance {
                date: bc_sdk::Date::new(2026, 1, 31),
                account: "Assets:Bank".to_owned(),
                amount: dec!(1000.00),
                currency: "AUD".to_owned(),
            }]
        );
    }

    #[test]
    fn a_balance_tolerance_is_read_past() {
        let directives =
            parse("2026-01-31 balance Assets:Bank  1,000.00 ~ 0.01 AUD\n").expect("parses");
        assert_eq!(
            directives,
            vec![Directive::Balance {
                date: bc_sdk::Date::new(2026, 1, 31),
                account: "Assets:Bank".to_owned(),
                amount: dec!(1000.00),
                currency: "AUD".to_owned(),
            }]
        );
    }

    #[test]
    fn a_malformed_balance_amount_names_the_reason() {
        let err = parse("2026-01-31 balance Assets:Bank  1,000, AUD\n").expect_err("rejects");
        assert_eq!(
            err,
            "bad balance amount: '1,000,': unexpected ',' after the number"
        );
    }

    #[test]
    fn a_posting_amount_may_be_an_expression() {
        let posting = parse_posting("Assets:Bank  (-1,200.00 + 350.00) AUD").expect("parses");
        assert_eq!(
            posting.amount,
            Some(PostingAmount {
                value: dec!(-850.00),
                currency: "AUD".to_owned(),
            })
        );
    }

    #[test]
    fn a_posting_amount_may_carry_digit_groups() {
        let posting = parse_posting("Assets:Bank  -1,234,567.89 AUD").expect("parses");
        assert_eq!(
            posting.amount,
            Some(PostingAmount {
                value: dec!(-1234567.89),
                currency: "AUD".to_owned(),
            })
        );
    }

    #[test]
    fn a_malformed_posting_amount_names_the_reason() {
        let err = parse_posting("Assets:Bank  (1 + 2 AUD").expect_err("rejects");
        assert_eq!(
            err,
            "bad posting amount '(1 + 2' in: 'Assets:Bank  (1 + 2 AUD': expected ')' at end of input"
        );
    }

    fn units(value: Decimal, currency: &str) -> Option<PostingAmount> {
        Some(PostingAmount {
            value,
            currency: currency.to_owned(),
        })
    }

    #[rstest]
    #[case::per_unit(
        "Assets:Crypto  -2 ETH @ 300 AUD",
        units(dec!(-2), "ETH"),
        Some(Quote::PerUnit(Amount::new(dec!(300), "AUD")))
    )]
    #[case::total(
        "Expenses:Software  4.00 USD @@ 6.37 AUD",
        units(dec!(4.00), "USD"),
        Some(Quote::Total(Amount::new(dec!(6.37), "AUD")))
    )]
    #[case::expression_units(
        "Assets:Crypto  (1 + 1) ETH @ 300 AUD",
        units(dec!(2), "ETH"),
        Some(Quote::PerUnit(Amount::new(dec!(300), "AUD")))
    )]
    #[case::expression_price(
        "Assets:Crypto  2 ETH @ (600 / 2) AUD",
        units(dec!(2), "ETH"),
        Some(Quote::PerUnit(Amount::new(dec!(300), "AUD")))
    )]
    #[case::comment_after(
        "Assets:Crypto  2 ETH @ 300 AUD ; bought",
        units(dec!(2), "ETH"),
        Some(Quote::PerUnit(Amount::new(dec!(300), "AUD")))
    )]
    #[case::unpriced("Assets:Bank  -6.37 AUD", units(dec!(-6.37), "AUD"), None)]
    fn a_price_is_read_in_its_stated_form(
        #[case] line: &str,
        #[case] amount: Option<PostingAmount>,
        #[case] price: Option<Quote>,
    ) {
        let posting = parse_posting(line).expect("parses");
        assert_eq!(posting.amount, amount);
        assert_eq!(posting.price, price);
        assert_eq!(posting.cost, None);
    }

    #[rstest]
    #[case::per_unit(
        "Assets:Shares  2 AAPL {105 AUD}",
        Cost::builder().basis(Quote::PerUnit(Amount::new(dec!(105), "AUD"))).build()
    )]
    #[case::total(
        "Assets:Shares  2 AAPL {{210 AUD}}",
        Cost::builder().basis(Quote::Total(Amount::new(dec!(210), "AUD"))).build()
    )]
    #[case::with_date(
        "Assets:Shares  2 AAPL {105 AUD, 2024-03-01}",
        Cost::builder()
            .basis(Quote::PerUnit(Amount::new(dec!(105), "AUD")))
            .date(Date::new(2024, 3, 1))
            .build()
    )]
    #[case::with_label_then_date(
        "Assets:Shares  2 AAPL {\"lot-a\", 2024-03-01, 105 AUD}",
        Cost::builder()
            .basis(Quote::PerUnit(Amount::new(dec!(105), "AUD")))
            .date(Date::new(2024, 3, 1))
            .label("lot-a")
            .build()
    )]
    #[case::total_with_label(
        "Assets:Shares  2 AAPL {{210 AUD, \"lot-a\"}}",
        Cost::builder()
            .basis(Quote::Total(Amount::new(dec!(210), "AUD")))
            .label("lot-a")
            .build()
    )]
    #[case::digit_group_in_amount(
        "Assets:Shares  2 AAPL {1,502.50 AUD}",
        Cost::builder().basis(Quote::PerUnit(Amount::new(dec!(1502.50), "AUD"))).build()
    )]
    #[case::digit_group_in_total_with_date(
        "Assets:Shares  2 AAPL {{3,005.00 AUD, 2024-03-01}}",
        Cost::builder()
            .basis(Quote::Total(Amount::new(dec!(3005.00), "AUD")))
            .date(Date::new(2024, 3, 1))
            .build()
    )]
    fn a_cost_block_is_read_in_any_component_order(#[case] line: &str, #[case] cost: Cost) {
        let posting = parse_posting(line).expect("parses");
        assert_eq!(posting.amount, units(dec!(2), "AAPL"));
        assert_eq!(posting.cost, Some(cost));
        assert_eq!(posting.price, None);
    }

    #[test]
    fn a_sale_carries_both_cost_and_price() {
        let posting = parse_posting("Assets:Shares  -2 AAPL {105 AUD, 2024-03-01} @ 150 AUD")
            .expect("parses");
        assert_eq!(posting.amount, units(dec!(-2), "AAPL"));
        assert_eq!(
            posting.cost,
            Some(
                Cost::builder()
                    .basis(Quote::PerUnit(Amount::new(dec!(105), "AUD")))
                    .date(Date::new(2024, 3, 1))
                    .build()
            )
        );
        assert_eq!(
            posting.price,
            Some(Quote::PerUnit(Amount::new(dec!(150), "AUD")))
        );
    }

    #[rstest]
    #[case::empty_block(
        "Assets:Shares  -2 AAPL {}",
        "lot selection needs inventory booking, not supported yet (#518) in: 'Assets:Shares  -2 AAPL {}'"
    )]
    #[case::date_only(
        "Assets:Shares  -2 AAPL {2024-03-01}",
        "lot selection needs inventory booking, not supported yet (#518) in: 'Assets:Shares  -2 AAPL {2024-03-01}'"
    )]
    #[case::label_only(
        "Assets:Shares  -2 AAPL {\"lot-a\"}",
        "lot selection needs inventory booking, not supported yet (#518) in: 'Assets:Shares  -2 AAPL {\"lot-a\"}'"
    )]
    #[case::merge_marker(
        "Assets:Shares  -2 AAPL {105 AUD, *}",
        "lot selection needs inventory booking, not supported yet (#518) in: 'Assets:Shares  -2 AAPL {105 AUD, *}'"
    )]
    #[case::negative_price(
        "Assets:Crypto  2 ETH @ -300 AUD",
        "negative price not allowed in: 'Assets:Crypto  2 ETH @ -300 AUD'"
    )]
    #[case::negative_cost(
        "Assets:Shares  2 AAPL {-105 AUD}",
        "negative cost not allowed in: 'Assets:Shares  2 AAPL {-105 AUD}'"
    )]
    #[case::two_amounts(
        "Assets:Shares  2 AAPL {105 AUD, 106 AUD}",
        "cost block has two amounts in: 'Assets:Shares  2 AAPL {105 AUD, 106 AUD}'"
    )]
    #[case::two_dates(
        "Assets:Shares  2 AAPL {105 AUD, 2024-03-01, 2024-03-02}",
        "cost block has two dates in: 'Assets:Shares  2 AAPL {105 AUD, 2024-03-01, 2024-03-02}'"
    )]
    #[case::two_labels(
        "Assets:Shares  2 AAPL {105 AUD, \"a\", \"b\"}",
        "cost block has two labels in: 'Assets:Shares  2 AAPL {105 AUD, \"a\", \"b\"}'"
    )]
    #[case::unclosed(
        "Assets:Shares  2 AAPL {105 AUD",
        "cost block is not closed in: 'Assets:Shares  2 AAPL {105 AUD'"
    )]
    #[case::bad_cost_amount(
        "Assets:Shares  2 AAPL {105}",
        "bad cost component '105' in: 'Assets:Shares  2 AAPL {105}': expected 'N CCY', a YYYY-MM-DD date or a \"label\""
    )]
    #[case::price_missing_currency(
        "Assets:Crypto  2 ETH @ 300",
        "bad price '300' in: 'Assets:Crypto  2 ETH @ 300': expected 'N CCY'"
    )]
    #[case::trailing_text(
        "Assets:Crypto  2 ETH @ 300 AUD extra",
        "bad price '300 AUD extra' in: 'Assets:Crypto  2 ETH @ 300 AUD extra': expected 'N CCY'"
    )]
    #[case::text_after_cost(
        "Assets:Shares  2 AAPL {105 AUD} extra",
        "unexpected 'extra' after the cost block in: 'Assets:Shares  2 AAPL {105 AUD} extra'"
    )]
    #[case::label_with_trailing_junk(
        "Assets:Shares  2 AAPL {\"lot-a\" junk, 105 AUD}",
        "bad cost component '\"lot-a\" junk' in: 'Assets:Shares  2 AAPL {\"lot-a\" junk, 105 AUD}': expected 'N CCY', a YYYY-MM-DD date or a \"label\""
    )]
    #[case::unclosed_total(
        "Assets:Shares  2 AAPL {{210 AUD",
        "cost block is not closed in: 'Assets:Shares  2 AAPL {{210 AUD'"
    )]
    #[case::unterminated_label(
        "Assets:Shares  2 AAPL {105 AUD, \"unterminated}",
        "bad cost component '\"unterminated' in: 'Assets:Shares  2 AAPL {105 AUD, \"unterminated}': expected 'N CCY', a YYYY-MM-DD date or a \"label\""
    )]
    fn an_annotation_error_names_the_line(#[case] line: &str, #[case] expected: &str) {
        assert_eq!(parse_posting(line).expect_err("rejects"), expected);
    }

    #[test]
    fn a_metadata_number_may_carry_digit_groups_or_arithmetic() {
        assert_eq!(
            parse_meta_value("1,502.50"),
            MetaValue::Number(dec!(1502.50))
        );
        assert_eq!(parse_meta_value("(90 / 4)"), MetaValue::Number(dec!(22.5)));
        assert_eq!(
            parse_meta_value("1,000 AUD"),
            MetaValue::Amount(PostingAmount {
                value: dec!(1000),
                currency: "AUD".to_owned(),
            })
        );
        assert_eq!(
            parse_meta_value("(1,000,000 * 3 / 100 / 365) AUD"),
            MetaValue::Amount(PostingAmount {
                value: dec!(82.19178082191780821917808219),
                currency: "AUD".to_owned(),
            })
        );
    }
}
