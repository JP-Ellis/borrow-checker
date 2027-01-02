//! Export sub-command: renders the ledger through an exporter plugin.
//!
//! A working export writes one file and, beside it, the sidecar that apply
//! resolves handles through. An archive export writes every file the exporter
//! returns under one directory.

use std::ffi::OsString;
use std::io::Write as _;
use std::path::Path;
use std::path::PathBuf;

use bc_api::ExportLevel;
use bc_api::ExportedFile;
use bc_api::Reply;
use bc_api::commands;
use jiff::civil::Date;

use crate::context::AppContext;
use crate::error::CliError;
use crate::error::CliResult;
use crate::period::PeriodArg;

// MARK: Arguments

/// How much bookkeeping the export carries.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub enum LevelArg {
    /// What a person edits day to day, with a sidecar for apply.
    Working,
    /// Full bookkeeping for a durable copy: the whole ledger unless the window
    /// or query flags narrow it.
    Archive,
}

impl From<LevelArg> for ExportLevel {
    #[inline]
    fn from(level: LevelArg) -> Self {
        match level {
            LevelArg::Working => Self::Working,
            LevelArg::Archive => Self::Archive,
        }
    }
}

/// Arguments for the `export` subcommand.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct Args {
    /// Output format: the name of a loaded exporter plugin (e.g. `beancount`).
    #[arg(long)]
    pub format: String,

    /// How much of the ledger's bookkeeping to export.
    #[arg(long, value_enum, default_value = "working")]
    pub level: LevelArg,

    /// Export the period instance containing `--date`.
    #[arg(long, value_enum, conflicts_with_all = ["from", "until"])]
    pub period: Option<PeriodArg>,

    /// A date within the `--period` (YYYY-MM-DD). Defaults to today.
    #[arg(long, value_name = "YYYY-MM-DD", requires = "period")]
    pub date: Option<String>,

    /// Export transactions on or after this date (YYYY-MM-DD).
    #[arg(long, value_name = "YYYY-MM-DD")]
    pub from: Option<String>,

    /// Export transactions before this date (YYYY-MM-DD).
    #[arg(long, value_name = "YYYY-MM-DD")]
    pub until: Option<String>,

    /// Export only transactions matching this query.
    #[arg(long, value_name = "QUERY")]
    pub query: Option<String>,

    /// Where to write. A file for a working export, a directory for an
    /// archive. An archive of a single file may go to stdout when omitted.
    #[arg(long, short = 'o', value_name = "OUTPUT")]
    pub output: Option<PathBuf>,

    /// Overwrite files the export would write that already exist: the
    /// working file and its sidecar, or the archive's files.
    #[arg(long)]
    pub force: bool,
}

// MARK: Execution

/// What an export wrote, as `--json` prints it.
#[derive(serde::Serialize)]
struct Written {
    /// Every file written.
    files: Vec<String>,
    /// How many transactions they hold.
    transactions: u64,
}

/// Executes the `export` subcommand.
///
/// # Errors
///
/// Returns [`CliError::Arg`] for a working export without `-o` or with `-o`
/// naming a directory, a file that exists without `--force` (listing every
/// one), an archive of several files without `-o`, and an exported path that
/// would leave the output directory. Returns [`CliError::Service`] for a
/// format no loaded exporter has, a name it cannot spell, a bad query or a
/// failed export, and [`CliError::Io`] when a file cannot be written.
#[inline]
pub async fn execute(args: Args, ctx: &AppContext) -> CliResult<()> {
    let level = ExportLevel::from(args.level);
    if level == ExportLevel::Working {
        let Some(path) = args.output.as_deref() else {
            return Err(CliError::Arg(
                "a working export needs -o <file>: the sidecar is written beside it".to_owned(),
            ));
        };
        if names_directory(path) {
            return Err(CliError::Arg(format!(
                "-o {} is a directory; a working export needs a file path",
                path.display()
            )));
        }
    }
    let (from, until) = window(&args, ctx).await?;
    let reply = ctx
        .backend
        .call::<commands::ExportLedger>(commands::ExportLedgerArgs {
            format: args.format.clone(),
            level,
            from,
            until,
            query: args.query.clone(),
        })
        .await?;
    let files = reply.value.files.as_slice();

    let Some(output) = args.output.as_deref() else {
        let [file] = files else {
            return Err(CliError::Arg(format!(
                "this export is {} files; give -o <directory>",
                files.len()
            )));
        };
        if ctx.json {
            return crate::output::emit(ctx, &reply, |_| {});
        }
        std::io::stdout()
            .lock()
            .write_all(file.contents.as_bytes())?;
        crate::output::warn_all(&messages(&reply));
        return Ok(());
    };

    let written = match level {
        ExportLevel::Working => {
            let [file] = files else {
                return Err(CliError::Arg(format!(
                    "a working export must be one file, but '{}' produced {}",
                    args.format,
                    files.len()
                )));
            };
            let sidecar = reply.value.sidecar.as_deref();
            write_working(output, file, sidecar, args.force)?
        }
        ExportLevel::Archive => write_tree(output, files, args.force)?,
    };
    let summary = Reply::with_warnings(
        Written {
            files: written.iter().map(|p| p.display().to_string()).collect(),
            transactions: reply.value.transactions,
        },
        reply.warnings,
    );
    crate::output::emit(ctx, &summary, |value| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!(
                "exported {} transaction(s) to {}",
                value.transactions,
                output.display()
            );
            for extra in written.iter().filter(|path| !path.starts_with(output)) {
                println!("wrote {}", extra.display());
            }
        }
    })
}

// MARK: Helpers

/// Returns the sidecar path for an export: `<export>.bc.json`.
#[must_use = "returns the sidecar path for `export` without creating it"]
pub(crate) fn sidecar_path(export: &Path) -> PathBuf {
    let mut name: OsString = export.as_os_str().to_owned();
    name.push(".bc.json");
    PathBuf::from(name)
}

/// The text of each warning in `reply`.
fn messages<T>(reply: &Reply<T>) -> Vec<&str> {
    reply.warnings.iter().map(|w| w.message.as_str()).collect()
}

/// Resolves `--period`/`--date` or `--from`/`--until` into a date window.
async fn window(args: &Args, ctx: &AppContext) -> CliResult<(Option<Date>, Option<Date>)> {
    if let Some(period) = args.period {
        if matches!(period, PeriodArg::Custom) {
            return Err(CliError::Arg(
                "--period custom is not supported by export; use --from and --until".to_owned(),
            ));
        }
        let anchor = crate::commands::parse_date_or_today(args.date.as_deref())?;
        let inputs = crate::period::ledger_inputs(&ctx.backend).await?;
        let (start, end) = crate::period::resolve(period, &inputs)?.range_containing(anchor);
        return Ok((Some(start), Some(end)));
    }
    let parse = |value: Option<&str>| {
        value
            .map(|v| crate::commands::parse_date_or_today(Some(v)))
            .transpose()
    };
    Ok((parse(args.from.as_deref())?, parse(args.until.as_deref())?))
}

/// Whether `path` names a directory: an existing one, or one spelled with a
/// trailing separator.
fn names_directory(path: &Path) -> bool {
    path.is_dir()
        || path
            .as_os_str()
            .to_string_lossy()
            .ends_with(std::path::is_separator)
}

/// Creates the directory that holds `path`.
fn create_parent(path: &Path) -> CliResult<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    Ok(())
}

/// Writes `contents` to `path`, creating its parent directories.
fn write_file(path: &Path, contents: &str) -> CliResult<()> {
    create_parent(path)?;
    std::fs::write(path, contents)?;
    Ok(())
}

/// Refuses, naming every one, the `targets` that already exist, unless
/// `force` allows overwriting them.
fn refuse_existing(targets: &[PathBuf], force: bool) -> CliResult<()> {
    if force {
        return Ok(());
    }
    let existing: Vec<String> = targets
        .iter()
        .filter(|target| target.exists())
        .map(|target| target.display().to_string())
        .collect();
    if existing.is_empty() {
        return Ok(());
    }
    Err(CliError::Arg(format!(
        "export would overwrite {}; pass --force to overwrite",
        existing.join(", ")
    )))
}

/// Writes a working export to `path` and its sidecar beside it.
///
/// The sidecar goes first: a failure writing it leaves no export file without
/// one.
///
/// # Returns
///
/// Every path written.
///
/// # Errors
///
/// Returns [`CliError::Arg`] naming each target that exists, unless `force` is
/// set, or a sidecar that cannot be written, and [`CliError::Io`] when the
/// export file cannot be.
fn write_working(
    path: &Path,
    file: &ExportedFile,
    sidecar: Option<&str>,
    force: bool,
) -> CliResult<Vec<PathBuf>> {
    let beside = sidecar.map(|text| (sidecar_path(path), text));
    let written: Vec<PathBuf> = core::iter::once(path.to_path_buf())
        .chain(beside.iter().map(|(target, _)| target.clone()))
        .collect();
    refuse_existing(&written, force)?;
    if let Some((target, text)) = beside {
        create_parent(&target)?;
        std::fs::write(&target, text)
            .map_err(|e| CliError::Arg(format!("cannot write {}: {e}", target.display())))?;
    }
    write_file(path, &file.contents)?;
    Ok(written)
}

/// Writes every file under `dir`, refusing a path that leaves it and, unless
/// `force` is set, a file that already exists.
///
/// Every path is checked before the first write.
fn write_tree(dir: &Path, files: &[ExportedFile], force: bool) -> CliResult<Vec<PathBuf>> {
    let targets: Vec<PathBuf> = files
        .iter()
        .map(|file| {
            if stays_inside(&file.path) {
                Ok(dir.join(&file.path))
            } else {
                Err(CliError::Arg(format!(
                    "the exporter returned the path '{}', which is outside the output directory",
                    file.path
                )))
            }
        })
        .collect::<CliResult<_>>()?;
    refuse_existing(&targets, force)?;
    for (target, file) in targets.iter().zip(files) {
        write_file(target, &file.contents)?;
    }
    Ok(targets)
}

/// Whether `path`, as an exporter returned it, stays under the directory it is
/// joined to on every platform: names separated by single `/`s, each of them
/// an [`is_plain_name`].
fn stays_inside(path: &str) -> bool {
    path.split('/').all(is_plain_name)
}

/// Whether `name`, as a plugin or a user gave it, is one file name on every
/// platform.
///
/// The rule reads the text, so it answers alike everywhere. It refuses a path
/// and every name that Windows gives another meaning: drive letters,
/// backslashes, streams, device names, and names ending in a dot or a space,
/// which Windows trims.
pub(crate) fn is_plain_name(name: &str) -> bool {
    !name.is_empty()
        && !name.ends_with(['.', ' '])
        && !name.contains(['/', '\\', ':'])
        && !name.contains(char::is_control)
        && !is_device(name)
}

/// Whether Windows opens a device for `name`, whatever its extension.
fn is_device(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end()
        .to_ascii_uppercase();
    let numbered = |prefix: &str| {
        stem.strip_prefix(prefix)
            .is_some_and(|rest| matches!(rest.as_bytes(), [b'1'..=b'9']))
    };
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT")
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_api::ExportedFile;
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::write_tree;

    #[rstest]
    #[case::file("main.bean", true)]
    #[case::nested("ledger/2026.bean", true)]
    #[case::dots_in_a_name("a..b.bean", true)]
    #[case::device_as_a_prefix("console.bean", true)]
    #[case::parent("../x", false)]
    #[case::parent_inside("a/../../x", false)]
    #[case::current("./x", false)]
    #[case::absolute("/etc/x", false)]
    #[case::empty("", false)]
    #[case::empty_part("a//x", false)]
    #[case::windows_parent("..\\x", false)]
    #[case::windows_absolute("C:\\x", false)]
    #[case::windows_drive_relative("C:x", false)]
    #[case::windows_share("\\\\host\\share\\x", false)]
    #[case::windows_trimmed_parent(".. /x", false)]
    #[case::windows_device("nul.bean", false)]
    #[case::windows_numbered_device("a/com1", false)]
    fn an_archive_writes_only_inside_its_directory(#[case] path: &str, #[case] written: bool) {
        let root = tempfile::tempdir().expect("tempdir");
        let dir = root.path().join("out");
        let files = [
            ExportedFile::new("first.bean", "1"),
            ExportedFile::new(path, "2"),
        ];

        let outcome = write_tree(&dir, &files, false);

        assert_eq!(outcome.is_ok(), written, "got {outcome:?}");
        assert_eq!(dir.join("first.bean").exists(), written);
        if written {
            let text = std::fs::read_to_string(dir.join(path)).expect("the file");
            assert_eq!(text, "2");
        }
    }
}
