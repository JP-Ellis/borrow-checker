//! Import profile management sub-commands: create, list, show, edit, remove.

mod numbers;

use bc_api::commands;
use clap::Subcommand;

use crate::context::AppContext;
use crate::error::CliError;
use crate::error::CliResult;
use crate::output::emit;

/// The wire format of a profile config document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConfigFormat {
    /// A TOML document.
    Toml,
    /// A JSON document.
    Json,
}

/// Chooses the config format from the source label and the document body.
///
/// A `.toml` or `.json` extension selects directly. Anything else — including
/// stdin, spelled `-` — is sniffed: a document whose first non-whitespace byte
/// is `{` is JSON, because a TOML document cannot begin with `{`.
///
/// # Arguments
///
/// * `label` - The `--config` argument: a file path, or `-` for stdin.
/// * `text` - The full document body.
///
/// # Returns
///
/// The [`ConfigFormat`] to parse `text` with.
fn config_format(label: &str, text: &str) -> ConfigFormat {
    match std::path::Path::new(label)
        .extension()
        .and_then(std::ffi::OsStr::to_str)
    {
        Some("toml") => ConfigFormat::Toml,
        Some("json") => ConfigFormat::Json,
        _ if text.trim_start().starts_with('{') => ConfigFormat::Json,
        _ => ConfigFormat::Toml,
    }
}

/// Parses a config document into a JSON value.
///
/// # Arguments
///
/// * `text` - The document body.
/// * `format` - The format to parse `text` as.
/// * `label` - The source name, used in error messages.
///
/// # Returns
///
/// The document as JSON. The service decides whether it is a usable config.
///
/// # Errors
///
/// Returns [`CliError::Arg`] if the document is malformed, or holds a number
/// that JSON storage would change.
fn parse_config(text: &str, format: ConfigFormat, label: &str) -> CliResult<serde_json::Value> {
    let (value, changed) = match format {
        ConfigFormat::Toml => {
            let invalid = |e| CliError::Arg(format!("invalid TOML in {label}: {e}"));
            let value: serde_json::Value = toml::from_str(text).map_err(invalid)?;
            let document = toml::de::DeTable::parse(text)
                .map_err(invalid)?
                .into_inner();
            let changed = numbers::changed_in_toml(label, &toml::de::DeValue::Table(document));
            (value, changed)
        }
        ConfigFormat::Json => {
            let invalid = |e| CliError::Arg(format!("invalid JSON in {label}: {e}"));
            let value: serde_json::Value = serde_json::from_str(text).map_err(invalid)?;
            let document = serde_json::from_str(text).map_err(invalid)?;
            (value, numbers::changed_in_json(label, document))
        }
    };
    match changed {
        None => Ok(value),
        Some(key) => Err(CliError::Arg(format!(
            "the number under '{key}' in {label} cannot be stored exactly; put it in quotes"
        ))),
    }
}

/// Reads and parses a profile config from a file, or from stdin.
///
/// # Arguments
///
/// * `label` - A file path, or `-` to read stdin.
///
/// # Returns
///
/// The parsed configuration as a [`serde_json::Value`].
///
/// # Errors
///
/// Returns [`CliError::Arg`] if the source cannot be read or does not parse.
fn load_config(label: &str) -> CliResult<serde_json::Value> {
    let text = if label == "-" {
        let mut buf = String::new();
        std::io::Read::read_to_string(&mut std::io::stdin(), &mut buf)
            .map_err(|e| CliError::Arg(format!("cannot read config from stdin: {e}")))?;
        buf
    } else {
        std::fs::read_to_string(label)
            .map_err(|e| CliError::Arg(format!("cannot read config file '{label}': {e}")))?
    };

    let source = if label == "-" { "stdin" } else { label };
    parse_config(&text, config_format(label, &text), source)
}

/// Arguments for the `profile` subcommand.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct Args {
    /// The import profile operation to perform.
    #[command(subcommand)]
    pub command: Command,
}

/// Available import profile operations.
#[derive(Debug, Subcommand)]
#[non_exhaustive]
pub enum Command {
    /// Create an import profile from a TOML or JSON config file.
    Create {
        /// Unique name for the profile.
        #[arg(long, value_name = "NAME")]
        name: String,
        /// Stable identifier of the importer plugin (e.g. `csv`).
        #[arg(long, value_name = "PLUGIN")]
        importer: String,
        /// Path to a TOML or JSON config file, or `-` to read stdin.
        #[arg(long, value_name = "FILE")]
        config: String,
    },
    /// List all import profiles.
    List,
    /// Print a profile's config as TOML, ready to edit and feed back in.
    Show {
        /// Name of the profile to show.
        #[arg(value_name = "NAME")]
        name: String,
    },
    /// Change a profile's name, importer, or config.
    Edit {
        /// Name of the profile to edit.
        #[arg(value_name = "NAME")]
        name: String,
        /// New name for the profile.
        #[arg(long = "name", value_name = "NEW_NAME")]
        new_name: Option<String>,
        /// New importer plugin identifier.
        #[arg(long, value_name = "PLUGIN")]
        importer: Option<String>,
        /// Path to a replacement TOML or JSON config file, or `-` for stdin.
        #[arg(long, value_name = "FILE")]
        config: Option<String>,
    },
    /// Remove an import profile by name.
    Remove {
        /// Name of the profile to remove.
        #[arg(value_name = "NAME")]
        name: String,
    },
}

/// Executes the `profile` subcommand.
///
/// # Arguments
///
/// * `args` - The parsed subcommand arguments.
/// * `ctx` - The application context.
///
/// # Errors
///
/// Returns a [`CliError`] if a config file cannot be read or parsed, or if a
/// service call fails.
#[inline]
pub async fn execute(args: Args, ctx: &AppContext) -> CliResult<()> {
    match args.command {
        Command::Create {
            name,
            importer,
            config,
        } => create(ctx, name, importer, config).await,
        Command::List => list(ctx).await,
        Command::Show { name } => show(ctx, name).await,
        Command::Edit {
            name,
            new_name,
            importer,
            config,
        } => edit(ctx, name, new_name, importer, config).await,
        Command::Remove { name } => remove(ctx, name).await,
    }
}

/// Creates an import profile from a config file.
///
/// # Arguments
///
/// * `ctx` - The application context.
/// * `name` - Unique name for the new profile.
/// * `importer` - Stable identifier of the importer plugin.
/// * `config` - Path to a TOML or JSON config file, or `-` for stdin.
///
/// # Errors
///
/// Returns [`CliError::Arg`] if the config cannot be read or parsed, or
/// [`CliError::Service`] if the config is refused or the name is taken.
async fn create(ctx: &AppContext, name: String, importer: String, config: String) -> CliResult<()> {
    let args = commands::CreateImportProfileArgs {
        name,
        importer,
        config: load_config(&config)?,
    };
    let reply = ctx
        .backend
        .call::<commands::CreateImportProfile>(args)
        .await?;
    emit(ctx, &reply, |profile| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!(
                "Created import profile '{}' ({}).",
                profile.name, profile.importer
            );
        }
    })
}

/// Lists all import profiles as a table of name, importer, and creation time,
/// oldest first.
///
/// `created_at` is truncated to whole seconds: jiff trims trailing zeros from
/// the fractional part, so an untruncated column varies in width between runs.
/// `--json` keeps the full precision.
///
/// # Arguments
///
/// * `ctx` - The application context.
///
/// # Errors
///
/// Returns [`CliError::Service`] if the profiles cannot be read, or
/// [`CliError::Json`] if JSON serialisation fails.
async fn list(ctx: &AppContext) -> CliResult<()> {
    let reply = ctx
        .backend
        .call::<commands::ListImportProfiles>(commands::NoArgs {})
        .await?;
    emit(ctx, &reply, |listing| {
        if listing.profiles.is_empty() {
            #[expect(clippy::print_stdout, reason = "CLI output")]
            {
                println!("No import profiles.");
            }
            return;
        }
        let mut profiles: Vec<&bc_api::ImportProfileInfo> = listing.profiles.iter().collect();
        profiles.sort_by_key(|profile| profile.created_at);
        let rows: Vec<Vec<String>> = profiles
            .into_iter()
            .map(|p| {
                vec![
                    p.name.clone(),
                    p.importer.clone(),
                    format!("{:.0}", p.created_at),
                ]
            })
            .collect();
        crate::output::print_table(&["NAME", "IMPORTER", "CREATED"], &rows);
    })
}

/// Recursively removes null-valued object keys from a JSON value.
///
/// TOML has no null, so a stored `"balance_column": null` cannot be rendered at
/// all. Dropping it is faithful rather than lossy for these configs: to serde,
/// an absent key and an explicit null mean the same thing for an `Option`
/// field. `profile show --json` remains the exact view.
///
/// Array elements are left untouched: unlike an object key, a null inside an
/// array is not equivalent to its absence — dropping it would shift every
/// later index. A null should never appear inside an array in the first
/// place; if one does, rendering as TOML fails loudly instead of silently
/// corrupting the array.
///
/// # Arguments
///
/// * `value` - The JSON value to strip.
///
/// # Returns
///
/// The same value with every null object key removed.
fn strip_nulls(value: serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Object(map) => serde_json::Value::Object(
            map.into_iter()
                .filter(|(_, v)| !v.is_null())
                .map(|(k, v)| (k, strip_nulls(v)))
                .collect(),
        ),
        serde_json::Value::Array(items) => {
            serde_json::Value::Array(items.into_iter().map(strip_nulls).collect())
        }
        other @ (serde_json::Value::Null
        | serde_json::Value::Bool(_)
        | serde_json::Value::Number(_)
        | serde_json::Value::String(_)) => other,
    }
}

/// Prints a profile's config as TOML, with its metadata as leading comments.
///
/// TOML ignores the comment lines, so `profile show bank > bank.toml` can be
/// edited and fed straight back to `profile edit bank --config bank.toml`
/// with no stripping step.
///
/// # Arguments
///
/// * `ctx` - The application context.
/// * `name` - Name of the profile to show.
///
/// # Errors
///
/// Returns [`CliError::Service`] if no profile with that name exists, or
/// [`CliError::Arg`] if the stored config cannot be rendered as TOML.
async fn show(ctx: &AppContext, name: String) -> CliResult<()> {
    let reply = ctx
        .backend
        .call::<commands::GetImportProfile>(commands::GetImportProfileArgs { name })
        .await?;
    // `--json` shows a config that TOML cannot express.
    let body = if ctx.json {
        String::new()
    } else {
        toml::to_string_pretty(&strip_nulls(reply.value.config.clone()))
            .map_err(|e| CliError::Arg(format!("cannot render config as TOML: {e}")))?
    };
    emit(ctx, &reply, |profile| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("# profile: {} ({})", profile.name, profile.id);
            println!("# importer: {}", profile.importer);
            print!("{body}");
        }
    })
}

/// Changes a profile's name, importer, or config.
///
/// Unspecified fields keep their current values. Supplying none of them is an
/// error rather than a silent no-op.
///
/// # Arguments
///
/// * `ctx` - The application context.
/// * `name` - Name of the profile to edit.
/// * `new_name` - Optional replacement name.
/// * `importer` - Optional replacement importer identifier.
/// * `config` - Optional path to a replacement config file, or `-` for stdin.
///
/// # Errors
///
/// Returns [`CliError::Arg`] if no field was supplied or a config file cannot
/// be read or parsed, or [`CliError::Service`] if the profile does not exist,
/// the config is refused or the new name is taken.
async fn edit(
    ctx: &AppContext,
    name: String,
    new_name: Option<String>,
    importer: Option<String>,
    config: Option<String>,
) -> CliResult<()> {
    if new_name.is_none() && importer.is_none() && config.is_none() {
        return Err(CliError::Arg(
            "nothing to change: pass at least one of --name, --importer, --config".to_owned(),
        ));
    }
    let args = commands::UpdateImportProfileArgs {
        name,
        new_name,
        importer,
        config: config.as_deref().map(load_config).transpose()?,
    };
    let reply = ctx
        .backend
        .call::<commands::UpdateImportProfile>(args)
        .await?;
    emit(ctx, &reply, |profile| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Updated import profile '{}'.", profile.name);
        }
    })
}

/// Removes an import profile by name.
///
/// # Arguments
///
/// * `ctx` - The application context.
/// * `name` - Name of the profile to remove.
///
/// # Errors
///
/// Returns [`CliError::Service`] if no profile with that name exists, or the
/// delete fails.
async fn remove(ctx: &AppContext, name: String) -> CliResult<()> {
    let args = commands::DeleteImportProfileArgs { name: name.clone() };
    let reply = ctx
        .backend
        .call::<commands::DeleteImportProfile>(args)
        .await?;
    emit(ctx, &reply, |&()| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Removed import profile '{name}'.");
        }
    })
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    #[test]
    fn toml_and_json_configs_produce_the_same_value() {
        let from_toml = parse_config(
            "account = \"Assets:Bank:Checking\"\nsource_dir = \"Assets/Bank/Checking\"\n",
            ConfigFormat::Toml,
            "bank.toml",
        )
        .expect("TOML config should parse");
        let from_json = parse_config(
            r#"{"account": "Assets:Bank:Checking", "source_dir": "Assets/Bank/Checking"}"#,
            ConfigFormat::Json,
            "bank.json",
        )
        .expect("JSON config should parse");

        assert_eq!(from_toml, from_json);
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test code with known structure")]
    fn nested_tables_survive_the_toml_conversion() {
        let value = parse_config(
            "account = \"Assets:Bank:Checking\"\n\n[preamble]\nstrategy = \"skip_lines\"\nlines = 3\n",
            ConfigFormat::Toml,
            "bank.toml",
        )
        .expect("TOML config should parse");

        assert_eq!(value["preamble"]["strategy"], "skip_lines");
        assert_eq!(value["preamble"]["lines"], 3_i32);
    }

    #[test]
    fn extensions_select_the_format() {
        assert_eq!(config_format("bank.toml", "{}"), ConfigFormat::Toml);
        assert_eq!(config_format("bank.json", "a = 1"), ConfigFormat::Json);
    }

    #[test]
    fn unknown_extensions_and_stdin_are_sniffed() {
        assert_eq!(config_format("-", "  {\"a\": 1}"), ConfigFormat::Json);
        assert_eq!(config_format("-", "a = 1"), ConfigFormat::Toml);
        assert_eq!(config_format("bank.conf", "{\"a\": 1}"), ConfigFormat::Json);
        assert_eq!(config_format("bank.conf", "a = 1"), ConfigFormat::Toml);
    }

    #[rstest]
    #[case::toml_decimal(ConfigFormat::Toml, "[header]\nkey = 0.1234567890123456789", false)]
    #[case::toml_drifts_on_reading(ConfigFormat::Toml, "key = 123456789.12345679", false)]
    #[case::toml_infinity(ConfigFormat::Toml, "key = [inf]", false)]
    #[case::toml_zeros(ConfigFormat::Toml, "key = [1_000.50, -0.0, 1e3, 0xff]", true)]
    #[case::toml_integer(ConfigFormat::Toml, "key = -9223372036854775808", true)]
    #[case::json_integer(ConfigFormat::Json, r#"{"key": 123456789012345678901}"#, false)]
    #[case::json_decimal(
        ConfigFormat::Json,
        r#"{"a": [{"key": -1.2345678901234567891}]}"#,
        false
    )]
    #[case::json_underflow(ConfigFormat::Json, r#"{"key": 1e-400}"#, false)]
    #[case::json_zeros(ConfigFormat::Json, r#"{"key": [1.10, 0.0, 12E+2, 100]}"#, true)]
    #[case::json_text(ConfigFormat::Json, r#"{"key": "123456789012345678901"}"#, true)]
    #[case::json_unsigned(ConfigFormat::Json, r#"{"key": 18446744073709551615}"#, true)]
    fn a_number_that_would_change_is_refused_without_quoting_it(
        #[case] format: ConfigFormat,
        #[case] text: &str,
        #[case] kept: bool,
    ) {
        let message = parse_config(text, format, "bank.conf")
            .err()
            .map(|error| error.to_string());
        let refusal = "the number under 'key' in bank.conf cannot be stored exactly; \
                       put it in quotes";
        assert_eq!(message, (!kept).then(|| refusal.to_owned()));
    }

    #[test]
    fn malformed_input_names_the_source() {
        let err = parse_config("this is not = = toml", ConfigFormat::Toml, "bank.toml")
            .expect_err("malformed TOML must be rejected");
        assert!(
            err.to_string().contains("bank.toml"),
            "error must name the source, got: {err}"
        );
    }

    #[test]
    fn load_config_reports_a_missing_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("absent.toml");
        let label = missing.to_str().expect("path is UTF-8");
        let err = load_config(label).expect_err("a missing file must be an error");
        assert!(
            err.to_string().contains("absent.toml"),
            "error must name the path, got: {err}"
        );
    }

    #[test]
    fn strip_nulls_removes_null_entries_recursively() {
        let value = serde_json::json!({
            "account": "Assets:Bank:Checking",
            "payee_column": null,
            "preamble": { "strategy": "none", "lines": null },
        });

        let stripped = strip_nulls(value);

        assert_eq!(
            stripped,
            serde_json::json!({
                "account": "Assets:Bank:Checking",
                "preamble": { "strategy": "none" },
            })
        );
    }

    #[test]
    fn strip_nulls_preserves_nulls_inside_arrays() {
        let value = serde_json::json!({
            "columns": ["Date", null, "Amount"],
            "nested": [{ "name": "Date", "skip": null }],
        });

        let stripped = strip_nulls(value);

        assert_eq!(
            stripped,
            serde_json::json!({
                "columns": ["Date", null, "Amount"],
                "nested": [{ "name": "Date" }],
            })
        );
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test code with known structure")]
    fn a_stripped_config_renders_as_toml() {
        let value = serde_json::json!({
            "account": "Assets:Bank:Checking",
            "payee_column": null,
            "preamble": { "strategy": "skip_lines", "lines": 3_i32 },
        });

        let rendered = toml::to_string_pretty(&strip_nulls(value)).expect("config renders as TOML");
        let reparsed = parse_config(&rendered, ConfigFormat::Toml, "rendered")
            .expect("rendered TOML reparses");

        assert_eq!(reparsed["account"], "Assets:Bank:Checking");
        assert_eq!(reparsed["preamble"]["lines"], 3_i32);
        assert!(reparsed.get("payee_column").is_none());
    }
}
