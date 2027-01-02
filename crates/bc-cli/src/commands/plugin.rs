//! Plugin management sub-commands.

use bc_api::BcError;
use bc_api::Reply;
use bc_api::commands;
use clap::Subcommand;

use crate::backend::SERVER_PATH;
use crate::context::AppContext;
use crate::error::CliResult;
use crate::file_name::is_plain_name;
use crate::output::emit;
use crate::output::printable_line;

/// Arguments for the `plugin` subcommand.
#[non_exhaustive]
#[derive(Debug, clap::Args)]
pub struct Args {
    /// The plugin operation to perform.
    #[command(subcommand)]
    pub command: Command,
}

/// Available plugin operations.
#[derive(Debug, Subcommand)]
#[non_exhaustive]
pub enum Command {
    /// List installed plugins.
    List,
    /// Install a plugin from a `.wasm` file or an https:// URL.
    Install {
        /// Path to a local `.wasm` file, or an `http(s)://` URL.
        #[arg(value_name = "SOURCE")]
        source: String,
    },
    /// Remove an installed plugin by name.
    Remove {
        /// Name of the plugin to remove.
        #[arg(value_name = "NAME")]
        name: String,
    },
}

/// Executes the `plugin` subcommand.
///
/// # Errors
///
/// Returns [`crate::error::CliError`] on I/O or not-found errors.
#[inline]
pub async fn execute(args: Args, ctx: &AppContext) -> CliResult<()> {
    match args.command {
        Command::List => list(ctx).await,
        Command::Install { source } => install(&source, ctx),
        Command::Remove { name } => remove(&name, ctx),
    }
}

/// Returns `true` if `source` looks like an HTTP(S) URL.
fn is_url(source: &str) -> bool {
    source.starts_with("http://") || source.starts_with("https://")
}

/// What `plugin install` installed.
#[derive(Debug, serde::Serialize)]
struct Installed {
    /// The plugin's self-reported name.
    installed: String,
    /// Where its `.wasm` file now is.
    path: std::path::PathBuf,
}

/// Lists all loaded plugins, emitting their name, kind, ABI, and source path.
async fn list(ctx: &AppContext) -> CliResult<()> {
    let reply = ctx
        .backend
        .call::<commands::ListPlugins>(commands::NoArgs {})
        .await?;
    emit(ctx, &reply, |plugins| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        if plugins.is_empty() {
            println!("No plugins installed.");
        }
        #[expect(clippy::print_stdout, reason = "CLI output")]
        for plugin in plugins {
            println!(
                "{}  [{}]  (ABI v{})  {}",
                printable_line(&plugin.name),
                plugin.kind,
                plugin.sdk_abi,
                plugin.source_path
            );
        }
    })?;
    if !reply.value.is_empty() {
        ctx.backend.note_if_remote(SERVER_PATH);
    }
    Ok(())
}

/// Returns the file in `dest_dir` that holds the plugin called `name`.
///
/// # Arguments
///
/// * `name` - The plugin's name, which its author chose or the user typed.
/// * `dest_dir` - The plugin directory.
///
/// # Errors
///
/// Returns [`crate::error::CliError`] if `name` is not a plain file name and could lead
/// out of `dest_dir`.
fn plugin_path(name: &str, dest_dir: &std::path::Path) -> CliResult<std::path::PathBuf> {
    if !is_plain_name(name) {
        return Err(crate::error::CliError::Arg(format!(
            "the plugin name {name:?} is not a plain file name"
        )));
    }
    Ok(dest_dir.join(format!("{name}.wasm")))
}

/// Copies a `.wasm` plugin into `dest_dir`, naming it by its self-reported plugin name.
///
/// The destination filename is derived from the plugin's `name()` export
/// (e.g. `"ledger"` → `ledger.wasm`), not from the source filename. This
/// ensures `plugin install` and `plugin remove` use consistent naming.
///
/// It replaces an installed file of that name, unless the file is a plugin of
/// the other kind, which import profiles or report definitions may name.
///
/// # Arguments
///
/// * `source` - Path to the source `.wasm` file.
/// * `dest_dir` - Directory to install into. Created if it does not exist.
///
/// # Returns
///
/// The canonical plugin name from the WASM component, and the installed file.
///
/// # Errors
///
/// Returns [`crate::error::CliError`] if the source is not a `.wasm` file, the
/// plugin metadata cannot be queried, the plugin's name is not a plain file
/// name, a plugin of the other kind has the name, the directory cannot be
/// created, or any file copy fails.
fn install_to_dir(
    source: &std::path::Path,
    dest_dir: &std::path::Path,
) -> CliResult<(String, std::path::PathBuf)> {
    if source.extension().and_then(|e| e.to_str()) != Some("wasm") {
        return Err(crate::error::CliError::Arg(
            "source must be a .wasm file".to_owned(),
        ));
    }

    let meta = bc_plugins::query_metadata(source)
        .map_err(|e| crate::error::CliError::Arg(format!("cannot read plugin metadata: {e}")))?;
    let wasm_dest = plugin_path(&meta.name, dest_dir)?;

    if let Ok(held) = bc_plugins::query_metadata(&wasm_dest)
        && held.kind != meta.kind
    {
        return Err(crate::error::CliError::Arg(format!(
            "the installed plugin '{name}' is of kind {}, and this one is of kind {}; \
             run `plugin remove {name}` first to replace it",
            held.kind,
            meta.kind,
            name = meta.name,
        )));
    }

    std::fs::create_dir_all(dest_dir).map_err(crate::error::CliError::Io)?;

    std::fs::copy(source, &wasm_dest).map_err(crate::error::CliError::Io)?;

    Ok((meta.name, wasm_dest))
}

/// Removes a plugin by name from `dest_dir`.
///
/// # Arguments
///
/// * `name` - The plugin name to remove (e.g. `"ledger"`).
/// * `dest_dir` - The plugin directory to remove from.
///
/// # Errors
///
/// Returns [`crate::error::CliError`] if `name` is not a plain file name, the
/// plugin is not found or the file cannot be deleted.
fn remove_from_dir(name: &str, dest_dir: &std::path::Path) -> CliResult<()> {
    let wasm_path = plugin_path(name, dest_dir)?;

    if !wasm_path.exists() {
        return Err(BcError::NotFound(format!("plugin '{name}'")).into());
    }

    std::fs::remove_file(&wasm_path).map_err(crate::error::CliError::Io)?;
    Ok(())
}

/// Downloads a URL to a temp file and returns the temp file path.
///
/// # Arguments
///
/// * `url` - The HTTP(S) URL to download from.
///
/// # Returns
///
/// A named temporary file containing the downloaded bytes.
///
/// # Errors
///
/// Returns [`crate::error::CliError`] if the temporary file cannot be created,
/// the HTTP request fails, or writing the response body fails.
fn download_to_temp(url: &str) -> CliResult<tempfile::NamedTempFile> {
    let mut tmp = tempfile::Builder::new()
        .suffix(".wasm")
        .tempfile()
        .map_err(crate::error::CliError::Io)?;

    let bytes = reqwest::blocking::get(url)
        .and_then(reqwest::blocking::Response::error_for_status)
        .and_then(reqwest::blocking::Response::bytes)
        .map_err(|e| crate::error::CliError::Arg(format!("download failed: {e}")))?;

    std::io::Write::write_all(&mut tmp, &bytes).map_err(crate::error::CliError::Io)?;
    Ok(tmp)
}

/// Installs a plugin from a local file path or https:// URL.
///
/// # Arguments
///
/// * `source` - A local filesystem path to a `.wasm` file, or an `http(s)://` URL.
/// * `ctx` - The application context, whose backend must be local.
///
/// # Errors
///
/// Returns [`crate::error::CliError`] if the backend is not local, the user
/// data directory cannot be determined, the download fails (for URLs), or the file cannot be installed.
fn install(source: &str, ctx: &AppContext) -> CliResult<()> {
    ctx.backend.local("plugin install")?;
    let dest_dir = bc_config::user_plugin_dir().ok_or_else(|| {
        crate::error::CliError::Arg("cannot determine user data directory".to_owned())
    })?;

    let (installed, path) = if is_url(source) {
        let tmp = download_to_temp(source)?;
        install_to_dir(tmp.path(), &dest_dir)?
    } else {
        install_to_dir(std::path::Path::new(source), &dest_dir)?
    };

    let reply = Reply::new(Installed { installed, path });
    emit(ctx, &reply, |plugin| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!(
                "Installed plugin '{}' to {}",
                plugin.installed,
                plugin.path.display()
            );
        }
    })
}

/// Removes a plugin by name from the user plugin directory.
///
/// # Arguments
///
/// * `name` - The plugin name to remove.
/// * `ctx` - The application context, whose backend must be local.
///
/// # Errors
///
/// Returns [`crate::error::CliError`] if the backend is not local, the user
/// data directory cannot be determined or the plugin is not found.
fn remove(name: &str, ctx: &AppContext) -> CliResult<()> {
    ctx.backend.local("plugin remove")?;
    let dest_dir = bc_config::user_plugin_dir().ok_or_else(|| {
        crate::error::CliError::Arg("cannot determine user data directory".to_owned())
    })?;
    remove_from_dir(name, &dest_dir)?;
    emit(ctx, &Reply::new(()), |&()| {
        #[expect(clippy::print_stdout, reason = "CLI output")]
        {
            println!("Removed plugin '{name}'.");
        }
    })
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;
    use crate::error::exit_code;

    #[test]
    fn is_url_recognises_http_and_https() {
        assert!(is_url("http://example.com/plugin.wasm"));
        assert!(is_url("https://example.com/plugin.wasm"));
        assert!(!is_url("/local/path/plugin.wasm"));
        assert!(!is_url("relative/plugin.wasm"));
        assert!(!is_url("plugin.wasm"));
    }

    #[test]
    fn remove_from_dir_returns_not_found_for_missing_plugin() {
        let dest_dir = tempfile::tempdir().expect("tempdir");
        let refused = remove_from_dir("nonexistent", dest_dir.path()).expect_err("absent");
        assert_eq!(
            (exit_code(&refused), refused.to_string()),
            (2_i32, "not found: plugin 'nonexistent'".to_owned())
        );
    }

    #[rstest]
    #[case::parent("../victim")]
    #[case::below("nested/victim")]
    #[case::absolute("/victim")]
    #[case::windows_parent("..\\victim")]
    #[case::empty("")]
    fn remove_from_dir_refuses_a_name_that_is_not_a_plain_file_name(#[case] name: &str) {
        let root = tempfile::tempdir().expect("tempdir");
        let dest_dir = root.path().join("plugins");
        std::fs::create_dir_all(dest_dir.join("nested")).expect("create dirs");
        let files = [
            root.path().join("victim.wasm"),
            dest_dir.join("nested/victim.wasm"),
            dest_dir.join(".wasm"),
        ];
        for file in &files {
            std::fs::write(file, "").expect("write");
        }

        let refused = remove_from_dir(name, &dest_dir).expect_err("refused");

        assert!(
            matches!(refused, crate::error::CliError::Arg(_)),
            "{refused}"
        );
        assert!(files.iter().all(|file| file.exists()), "{refused}");
    }

    #[test]
    fn install_to_dir_rejects_non_wasm_extension() {
        let src_dir = tempfile::tempdir().expect("tempdir");
        let bad = src_dir.path().join("plugin.txt");
        std::fs::write(&bad, b"not wasm").expect("write");
        let dest_dir = tempfile::tempdir().expect("tempdir");
        let result = install_to_dir(&bad, dest_dir.path());
        assert!(result.is_err(), "non-.wasm source must be rejected");
    }

    /// Writes the built `plugin` to `dir`, with its name replaced by `name` of
    /// the same length, and returns the file.
    fn stage(dir: &std::path::Path, plugin: &str, name: &str) -> std::path::PathBuf {
        let staged = if plugin == "fixture" {
            "plugin-fixtures"
        } else {
            "plugins"
        };
        let built = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target")
            .join(staged)
            .join(format!("{plugin}.wasm"));
        let mut bytes = std::fs::read(&built).unwrap_or_else(|e| {
            panic!("{}: {e}: run `mise run build-plugins`", built.display());
        });
        let found: Vec<usize> = bytes
            .windows(plugin.len())
            .enumerate()
            .filter_map(|(at, window)| (window == plugin.as_bytes()).then_some(at))
            .collect();
        for at in found {
            bytes
                .get_mut(at..at.saturating_add(name.len()))
                .expect("in range")
                .copy_from_slice(name.as_bytes());
        }
        let file = dir.join("source.wasm");
        std::fs::write(&file, bytes).expect("write plugin");
        file
    }

    #[rstest]
    #[case::importer("beancount", "../escape")]
    #[case::reporter("fixture", "../evil")]
    fn installing_a_plugin_whose_name_is_a_path_writes_nothing(
        #[case] plugin: &str,
        #[case] name: &str,
    ) {
        let root = tempfile::tempdir().expect("tempdir");
        let source = stage(root.path(), plugin, name);

        let refused = install_to_dir(&source, &root.path().join("plugins")).expect_err("refused");

        assert!(refused.to_string().contains(name), "{refused}");
        let files: Vec<_> = std::fs::read_dir(root.path())
            .expect("read dir")
            .map(|entry| entry.expect("entry").path())
            .collect();
        assert_eq!(files, [source]);
    }

    /// What already has the name of the plugin to install.
    #[derive(Debug, Clone, Copy)]
    enum Existing {
        /// An importer.
        Importer,
        /// Another build of the reporter.
        Reporter,
        /// A file that is not a plugin.
        Broken,
    }

    #[rstest]
    #[case::other_kind(Existing::Importer, false)]
    #[case::same_kind(Existing::Reporter, true)]
    #[case::not_a_plugin(Existing::Broken, true)]
    fn installing_replaces_any_file_but_a_plugin_of_the_other_kind(
        #[case] existing: Existing,
        #[case] replaced: bool,
    ) {
        let root = tempfile::tempdir().expect("tempdir");
        let dest_dir = root.path().join("plugins");
        let read = |file: &std::path::Path| std::fs::read(file).expect("read");
        let old = match existing {
            Existing::Importer => read(&stage(root.path(), "csv", "csv")),
            Existing::Reporter => read(&stage(root.path(), "fixture", "fixtura")),
            Existing::Broken => b"not a component".to_vec(),
        };
        let source = stage(root.path(), "fixture", "fixture");
        let (_, installed) = install_to_dir(&source, &dest_dir).expect("the first install");
        std::fs::write(&installed, &old).expect("replace the installed file");

        let outcome = install_to_dir(&source, &dest_dir);

        let held = read(&installed);
        assert_eq!(
            (held == read(&source), held == old),
            (replaced, !replaced),
            "{outcome:?}"
        );
        let message = outcome.err().map(|e| e.to_string());
        assert_eq!(message.is_none(), replaced, "{message:?}");
        assert!(
            message.is_none_or(|m| m.contains("importer") && m.contains("reporter")),
            "the refusal names both kinds"
        );
    }
}
