//! Metadata key-value arguments and the metadata key registry.
//!
//! This module owns the `--meta KEY=VALUE` grammar shared by the `transaction`
//! commands. `bc-service` gives each value its type.

use std::collections::HashMap;

use bc_api::BcError;
use bc_api::MetaEntryDto;
use bc_api::MetaTypeDto;
use bc_api::MetaValueDto;
use bc_api::commands;
use bc_models::MetaEntry;
use bc_models::MetaKey;
use clap::Subcommand;

use crate::context::AppContext;
use crate::error::CliError;
use crate::error::CliResult;
use crate::output::emit;

/// Arguments for the `meta` subcommand.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct Args {
    /// The registry operation to perform.
    #[command(subcommand)]
    pub command: Command,
}

/// Available registry operations.
#[derive(Debug, Subcommand)]
#[non_exhaustive]
pub enum Command {
    /// Register a key with an explicit type, before any value is written.
    ///
    /// Auto-registration infers a key's type from its first value, and
    /// inference never yields `account`. Declaring the type up front is what
    /// mints an account-typed key, and it stops a bad first value from freezing
    /// the wrong type. A key already registered keeps the type it holds.
    Register {
        /// The key to register.
        key: String,
        /// The type every value under it is coerced towards.
        #[arg(value_enum, value_name = "TYPE")]
        ty: TypeArg,
    },
    /// List every registered key with its type.
    List {
        /// Also count the entries stored under each key.
        #[arg(long)]
        usage: bool,
    },
    /// Change a key's type, refitting every entry stored under it.
    ///
    /// Widening to `text` keeps every value. Narrowing parses each one and
    /// flags whatever will not read as the new type; nothing is discarded.
    Retype {
        /// The registered key to retype.
        key: String,
        /// The type it should hold from now on.
        #[arg(value_enum, value_name = "TYPE")]
        ty: TypeArg,
    },
    /// Rename a key, carrying every entry under it across.
    Rename {
        /// The registered key to rename.
        from: String,
        /// Its new name.
        to: String,
    },
    /// Delete a key, and with `--force` every entry stored under it.
    ///
    /// A key that still has entries is refused without `--force`, because a
    /// cascade destroys rows nothing can rebuild afterwards.
    Delete {
        /// The registered key to delete.
        key: String,
        /// Delete the key's entries along with it.
        #[arg(long)]
        force: bool,
    },
}

/// CLI representation of [`MetaTypeDto`].
#[non_exhaustive]
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub enum TypeArg {
    /// Free text; anything reads as this, so a text key never mismatches.
    Text,
    /// An arbitrary-precision decimal number.
    Number,
    /// `true` or `false`.
    Boolean,
    /// A `YYYY-MM-DD` calendar date.
    Date,
    /// An RFC 3339 instant.
    Timestamp,
    /// A decimal value and a commodity code, e.g. `42.00 AUD`.
    Amount,
    /// A reference to an account, written as a path or an id.
    Account,
}

impl From<TypeArg> for MetaTypeDto {
    #[inline]
    fn from(arg: TypeArg) -> Self {
        match arg {
            TypeArg::Text => Self::Text,
            TypeArg::Number => Self::Number,
            TypeArg::Boolean => Self::Boolean,
            TypeArg::Date => Self::Date,
            TypeArg::Timestamp => Self::Timestamp,
            TypeArg::Amount => Self::Amount,
            TypeArg::Account => Self::Account,
        }
    }
}

/// Names the unit a count of metadata entries is measured in.
///
/// # Arguments
///
/// * `count` - How many entries.
///
/// # Returns
///
/// `"entry"` for exactly one, `"entries"` otherwise.
pub(crate) const fn entry_noun(count: u64) -> &'static str {
    if count == 1 { "entry" } else { "entries" }
}

/// Executes the `meta` subcommand.
///
/// # Errors
///
/// Returns [`CliError::Arg`] for an invalid key, and [`CliError::Service`] when
/// the command fails.
pub async fn execute(args: Args, ctx: &AppContext) -> CliResult<()> {
    match args.command {
        Command::Register { key, ty } => register(ctx, &key, ty.into()).await,
        Command::List { usage: false } => list(ctx).await,
        Command::List { usage: true } => list_with_usage(ctx).await,
        Command::Retype { key, ty } => retype(ctx, &key, ty.into()).await,
        Command::Rename { from, to } => rename(ctx, &from, &to).await,
        Command::Delete { key, force } => delete(ctx, &key, force).await,
    }
}

/// Registers one key with an explicit type.
async fn register(ctx: &AppContext, raw_key: &str, ty: MetaTypeDto) -> CliResult<()> {
    let args = commands::RegisterMetadataKeyArgs {
        key: parse_meta_key(raw_key)?.to_string(),
        ty,
    };
    let reply = ctx
        .backend
        .call::<commands::RegisterMetadataKey>(args)
        .await?;
    emit(ctx, &reply, |registered| {
        let key = &registered.key;
        let label = registered.ty.label();
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            if registered.created {
                println!("Registered '{key}' as {label}");
            } else {
                println!("Key '{key}' is already {label}");
            }
        }
    })
}

/// Lists every registered key.
async fn list(ctx: &AppContext) -> CliResult<()> {
    let reply = ctx
        .backend
        .call::<commands::ListMetadataKeys>(commands::NoArgs {})
        .await?;
    emit(ctx, &reply, |keys| {
        let rows: Vec<Vec<String>> = keys
            .iter()
            .map(|def| {
                vec![
                    def.key.clone(),
                    def.ty.label().to_owned(),
                    def.created_at.map_or_default(|t| t.to_string()),
                ]
            })
            .collect();
        print_keys(&["KEY", "TYPE", "REGISTERED"], &rows);
    })
}

/// Lists every registered key with the entries stored under it.
async fn list_with_usage(ctx: &AppContext) -> CliResult<()> {
    let reply = ctx
        .backend
        .call::<commands::MetadataUsage>(commands::NoArgs {})
        .await?;
    emit(ctx, &reply, |keys| {
        let rows: Vec<Vec<String>> = keys
            .iter()
            .map(|entry| {
                vec![
                    entry.key.clone(),
                    entry.ty.label().to_owned(),
                    entry.created_at.to_string(),
                    entry.usage.transactions.to_string(),
                    entry.usage.postings.to_string(),
                    entry.mismatched.to_string(),
                ]
            })
            .collect();
        print_keys(
            &["KEY", "TYPE", "REGISTERED", "TX", "POST", "MISMATCHED"],
            &rows,
        );
    })
}

/// Prints one row per key, or says the registry is empty.
fn print_keys(headers: &[&str], rows: &[Vec<String>]) {
    if rows.is_empty() {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("No metadata keys.");
        }
        return;
    }
    crate::output::print_table(headers, rows);
}

/// Retypes one key.
async fn retype(ctx: &AppContext, raw_key: &str, ty: MetaTypeDto) -> CliResult<()> {
    let key = parse_meta_key(raw_key)?;
    let args = commands::RetypeMetadataKeyArgs {
        key: key.to_string(),
        ty,
    };
    let reply = ctx
        .backend
        .call::<commands::RetypeMetadataKey>(args)
        .await?;
    emit(ctx, &reply, |counts| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            if counts.from == ty {
                println!("Key '{key}' is already {}", ty.label());
            } else {
                println!(
                    "Retyped '{key}': {} -> {} ({} refitted, {} mismatched)",
                    counts.from.label(),
                    ty.label(),
                    counts.refitted,
                    counts.mismatched
                );
            }
        }
    })
}

/// Renames one key.
async fn rename(ctx: &AppContext, raw_from: &str, raw_to: &str) -> CliResult<()> {
    let from = parse_meta_key(raw_from)?;
    let to = parse_meta_key(raw_to)?;
    let args = commands::RenameMetadataKeyArgs {
        from: from.to_string(),
        to: to.to_string(),
    };
    let reply = ctx
        .backend
        .call::<commands::RenameMetadataKey>(args)
        .await?;
    emit(ctx, &reply, |&carried| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            // A rename to the same name answers zero without counting, so the
            // count would misreport a key that has entries.
            if from == to {
                println!("Key '{from}' is already named that");
            } else {
                println!(
                    "Renamed '{from}' to '{to}' ({carried} {} carried)",
                    entry_noun(carried)
                );
            }
        }
    })
}

/// Deletes one key.
///
/// The service's refusal names the counts, and this adds the flag that gets
/// past it.
async fn delete(ctx: &AppContext, raw_key: &str, force: bool) -> CliResult<()> {
    let key = parse_meta_key(raw_key)?;
    let args = commands::DeleteMetadataKeyArgs {
        key: key.to_string(),
        force,
    };
    let reply = match ctx.backend.call::<commands::DeleteMetadataKey>(args).await {
        // The key is valid, so the only thing left to refuse is its entries.
        Err(BcError::Validation(msg)) if !force => {
            return Err(CliError::Arg(format!(
                "{msg}\n       pass --force to delete the key and its entries"
            )));
        }
        result => result?,
    };
    emit(ctx, &reply, |removed| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!(
                "Deleted '{key}' ({} transaction {} and {} posting {} removed)",
                removed.transactions,
                entry_noun(removed.transactions),
                removed.postings,
                entry_noun(removed.postings)
            );
        }
    })
}

/// Splits one `--meta KEY=VALUE` argument into its key and its raw value.
///
/// The split is on the **first** `=`, so a value may contain further ones. A
/// key never can: [`MetaKey`] admits only `[a-z][a-z0-9_-]*`.
///
/// # Arguments
///
/// * `spec` - One `--meta` argument, as typed.
///
/// # Returns
///
/// The normalised key and the value text, which may be empty.
///
/// # Errors
///
/// Returns [`CliError::Arg`] when `spec` holds no `=`, or when the key is not
/// a valid metadata key.
pub(crate) fn parse_meta_arg(spec: &str) -> CliResult<(MetaKey, String)> {
    let Some((raw_key, value)) = spec.split_once('=') else {
        return Err(CliError::Arg(format!(
            "invalid --meta '{spec}': expected KEY=VALUE"
        )));
    };
    let key = MetaKey::new(raw_key)
        .map_err(|e| CliError::Arg(format!("invalid metadata key '{raw_key}': {e}")))?;
    Ok((key, value.to_owned()))
}

/// Parses one `--clear-meta KEY` argument.
///
/// # Arguments
///
/// * `raw_key` - The key to clear, as typed.
///
/// # Returns
///
/// The normalised key.
///
/// # Errors
///
/// Returns [`CliError::Arg`] when `raw_key` is not a valid metadata key.
pub(crate) fn parse_meta_key(raw_key: &str) -> CliResult<MetaKey> {
    MetaKey::new(raw_key)
        .map_err(|e| CliError::Arg(format!("invalid metadata key '{raw_key}': {e}")))
}

/// Applies a scope's `--meta` and `--clear-meta` arguments to a stored list.
///
/// A key named by `entries` keeps the position its first stored entry held,
/// with every stored entry under it dropped and every new one inserted there;
/// a key absent from `current` appends. A key named by `cleared` loses every
/// entry. Everything else keeps its value and its position, because position
/// orders an owner's entries globally and is the display order.
///
/// # Arguments
///
/// * `current` - The stored list.
/// * `entries` - The replacement entries, in argument order.
/// * `cleared` - The keys to remove entirely.
///
/// # Returns
///
/// The amended list.
pub(crate) fn apply_changes(
    current: &bc_models::Metadata,
    entries: &[MetaEntry],
    cleared: &[MetaKey],
) -> bc_models::Metadata {
    let replaced: std::collections::HashSet<MetaKey> =
        entries.iter().map(|e| e.key().clone()).collect();
    let mut spliced: std::collections::HashSet<MetaKey> = std::collections::HashSet::new();

    let mut out: Vec<MetaEntry> = Vec::new();
    for entry in current.iter() {
        if cleared.contains(entry.key()) {
            continue;
        }
        if replaced.contains(entry.key()) {
            if spliced.insert(entry.key().clone()) {
                out.extend(entries.iter().filter(|e| e.key() == entry.key()).cloned());
            }
            continue;
        }
        out.push(entry.clone());
    }
    for entry in entries {
        if !spliced.contains(entry.key()) {
            out.push(entry.clone());
        }
    }
    bc_models::Metadata::new(out)
}

/// Renders one entry as `key=value`, marking a flagged one with a leading `!`.
///
/// An account value renders as its path when `paths` holds one, and as its ID
/// otherwise, which is all that is left of a deleted account.
///
/// # Arguments
///
/// * `entry` - The entry to render.
/// * `paths` - Colon path of each account, by ID.
pub(crate) fn render_entry(entry: &MetaEntryDto, paths: &HashMap<String, String>) -> String {
    let flag = if entry.mismatched { "!" } else { "" };
    format!("{flag}{}={}", entry.key, value_text(&entry.value, paths))
}

/// Renders a metadata value as text, an account as [`render_entry`] does.
///
/// # Arguments
///
/// * `value` - The value to render.
/// * `paths` - Colon path of each account, by ID.
pub(crate) fn value_text(value: &MetaValueDto, paths: &HashMap<String, String>) -> String {
    match value {
        MetaValueDto::Text(text) => text.clone(),
        MetaValueDto::Number(number) => number.to_string(),
        MetaValueDto::Boolean(flag) => flag.to_string(),
        MetaValueDto::Date(day) => day.to_string(),
        MetaValueDto::Timestamp(stamp) => stamp.to_string(),
        MetaValueDto::Amount(amount) => format!("{} {}", amount.value, amount.currency_code),
        MetaValueDto::Account(id) => paths.get(id).unwrap_or(id).clone(),
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_models::MetaValue;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal_macros::dec;

    use super::*;

    #[test]
    fn meta_arg_splits_on_the_first_equals() {
        let (key, value) = parse_meta_arg("payee=Generic Grocer").expect("valid spec");
        assert_eq!(key.as_str(), "payee");
        assert_eq!(value, "Generic Grocer");
    }

    #[test]
    fn meta_arg_keeps_later_equals_in_the_value() {
        let (key, value) = parse_meta_arg("query=a=b=c").expect("valid spec");
        assert_eq!(key.as_str(), "query");
        assert_eq!(value, "a=b=c");
    }

    #[test]
    fn meta_arg_normalises_the_key() {
        let (key, _value) = parse_meta_arg("Invoice=1502").expect("valid spec");
        assert_eq!(key.as_str(), "invoice");
    }

    #[test]
    fn meta_arg_accepts_an_empty_value() {
        let (_key, value) = parse_meta_arg("note=").expect("valid spec");
        assert_eq!(value, "");
    }

    #[test]
    fn meta_arg_without_an_equals_is_rejected() {
        let err = parse_meta_arg("payee").expect_err("no '=' is not a pair");
        assert_eq!(
            err.to_string(),
            "invalid --meta 'payee': expected KEY=VALUE"
        );
    }

    #[test]
    fn meta_arg_with_an_invalid_key_is_rejected() {
        let err = parse_meta_arg("1nvoice=1502").expect_err("keys start with a letter");
        assert_eq!(
            err.to_string(),
            "invalid metadata key '1nvoice': metadata key must start with a letter, found '1'"
        );
    }

    #[test]
    fn a_flagged_entry_renders_with_a_leading_bang() {
        let key = MetaKey::new("invoice").expect("valid key");
        let entry = MetaEntryDto::from(&MetaEntry::mismatch(key, "not-a-number"));
        assert_eq!(
            render_entry(&entry, &HashMap::new()),
            "!invoice=not-a-number"
        );
    }

    /// The printed form must read back as the value under the same key.
    #[rstest]
    #[case(MetaValue::Text("Generic Grocer".to_owned()))]
    #[case(MetaValue::Number(dec!(1502.50)))]
    #[case(MetaValue::Boolean(true))]
    #[case(MetaValue::Date(jiff::civil::date(2026, 4, 15)))]
    #[case(MetaValue::Timestamp(jiff::Timestamp::UNIX_EPOCH))]
    #[case(MetaValue::Amount(bc_models::Amount::new(dec!(42.00), "AUD")))]
    #[case::an_account_without_a_path(MetaValue::Account(bc_models::AccountId::new()))]
    fn a_value_renders_in_its_canonical_form(#[case] value: MetaValue) {
        let shown = value_text(&MetaValueDto::from(&value), &HashMap::new());
        assert_eq!(shown, value.canonical());
    }

    /// Builds text entries from `key=value` pairs, in order.
    fn entries(pairs: &[(&str, &str)]) -> Vec<MetaEntry> {
        pairs
            .iter()
            .map(|&(key, value)| {
                MetaEntry::new(
                    MetaKey::new(key).expect("valid key"),
                    MetaValue::Text(value.to_owned()),
                )
            })
            .collect()
    }

    /// Reads an amended list back as `key=value` pairs, in order.
    fn pairs(metadata: &bc_models::Metadata) -> Vec<String> {
        metadata
            .iter()
            .map(|e| render_entry(&MetaEntryDto::from(e), &HashMap::new()))
            .collect()
    }

    /// Names one key for `--clear-meta`.
    fn keys(names: &[&str]) -> Vec<MetaKey> {
        names
            .iter()
            .map(|&name| MetaKey::new(name).expect("valid key"))
            .collect()
    }

    #[test]
    fn a_replaced_key_keeps_the_place_its_first_entry_held() {
        let current = bc_models::Metadata::new(entries(&[
            ("payee", "Generic Grocer"),
            ("note", "weekly shop"),
        ]));
        let amended = apply_changes(&current, &entries(&[("payee", "Other Grocer")]), &[]);
        assert_eq!(pairs(&amended), ["payee=Other Grocer", "note=weekly shop"]);
    }

    /// Position orders an owner's entries globally, so replacing a key that
    /// held several entries drops all of them and lands the new ones where the
    /// first one was, rather than at the end.
    #[test]
    fn replacing_a_repeated_key_splices_every_new_entry_at_its_first_position() {
        let current = bc_models::Metadata::new(entries(&[
            ("note", "first"),
            ("payee", "Generic Grocer"),
            ("note", "second"),
        ]));
        let amended = apply_changes(
            &current,
            &entries(&[("note", "only"), ("note", "also")]),
            &[],
        );
        assert_eq!(
            pairs(&amended),
            ["note=only", "note=also", "payee=Generic Grocer"]
        );
    }

    #[test]
    fn a_key_the_list_did_not_hold_appends_in_argument_order() {
        let current = bc_models::Metadata::new(entries(&[("payee", "Generic Grocer")]));
        let amended = apply_changes(
            &current,
            &entries(&[("invoice", "1502"), ("due", "2026-04-15")]),
            &[],
        );
        assert_eq!(
            pairs(&amended),
            ["payee=Generic Grocer", "invoice=1502", "due=2026-04-15"]
        );
    }

    #[test]
    fn clearing_a_key_removes_every_entry_under_it() {
        let current = bc_models::Metadata::new(entries(&[
            ("note", "first"),
            ("payee", "Generic Grocer"),
            ("note", "second"),
        ]));
        let amended = apply_changes(&current, &[], &keys(&["note"]));
        assert_eq!(pairs(&amended), ["payee=Generic Grocer"]);
    }

    /// A clear and a replacement naming different keys apply to one list
    /// without either disturbing the other's position.
    #[test]
    fn a_clear_and_a_replacement_apply_together() {
        let current = bc_models::Metadata::new(entries(&[
            ("note", "weekly shop"),
            ("payee", "Generic Grocer"),
            ("due", "2026-04-15"),
        ]));
        let amended = apply_changes(
            &current,
            &entries(&[("payee", "Other Grocer")]),
            &keys(&["note"]),
        );
        assert_eq!(pairs(&amended), ["payee=Other Grocer", "due=2026-04-15"]);
    }

    #[test]
    fn an_amendment_naming_nothing_leaves_the_list_alone() {
        let current = bc_models::Metadata::new(entries(&[
            ("payee", "Generic Grocer"),
            ("note", "weekly shop"),
        ]));
        let amended = apply_changes(&current, &[], &[]);
        assert_eq!(
            pairs(&amended),
            ["payee=Generic Grocer", "note=weekly shop"]
        );
    }
}
