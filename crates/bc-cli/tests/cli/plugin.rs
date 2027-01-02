//! What a plugin that does not load does to each command, and what a hostile
//! plugin name does.

use pretty_assertions::assert_eq;
use rstest::rstest;

use crate::common::TestContext;
use crate::export::stage_plugins;
use crate::remote::files_under;

/// What stderr says about the file [`stage_broken`] writes.
pub(crate) const BROKEN: &str = "cannot load plugin, skipping";

/// Puts a file that is not a WASM component in the `plugins` directory of
/// `ctx`'s home, and returns the directory.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
pub(crate) fn stage_broken(ctx: &TestContext) -> std::path::PathBuf {
    let dir = ctx.home_dir.path().join("plugins");
    std::fs::create_dir_all(&dir).expect("create plugin dir");
    std::fs::write(dir.join("broken.wasm"), "not a component").expect("write plugin");
    dir
}

#[rstest]
#[case::needs_no_plugin(&["account", "list"], 0_i32, false)]
#[case::lists_plugins(&["plugin", "list"], 0_i32, true)]
#[case::exports(&["export", "--format", "beancount", "--level", "archive"], 2_i32, true)]
fn only_a_command_that_uses_plugins_reports_a_broken_one(
    #[case] args: &[&str],
    #[case] code: i32,
    #[case] reported: bool,
) {
    let ctx = TestContext::new();

    let output = ctx
        .command()
        .env("BORROW_CHECKER_PLUGIN_DIR", stage_broken(&ctx))
        .args(args)
        .output()
        .expect("command ran");

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        (output.status.code(), stderr.contains(BROKEN)),
        (Some(code), reported),
        "{stderr}"
    );
}

/// Puts the built `plugin` in the `plugins` directory of `ctx`'s home, with its
/// name replaced by `name` of the same length, and returns the file.
#[expect(clippy::expect_used, reason = "test helper — panics are acceptable")]
fn stage_renamed(ctx: &TestContext, plugin: &str, name: &str) -> std::path::PathBuf {
    let file = stage_plugins(ctx, &[plugin]).join(format!("{plugin}.wasm"));
    let mut bytes = std::fs::read(&file).expect("read plugin");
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
    let ctx = TestContext::new();
    let source = stage_renamed(&ctx, plugin, name);

    let output = ctx
        .command()
        .args(["plugin", "install"])
        .arg(&source)
        .output()
        .expect("command ran");

    let stderr = String::from_utf8_lossy(&output.stderr);
    let installed: Vec<_> = files_under(ctx.home_dir.path())
        .into_iter()
        .filter(|path| path.extension().is_some_and(|e| e == "wasm") && *path != source)
        .collect();
    assert_eq!(
        (output.status.code(), installed),
        (Some(1_i32), Vec::new()),
        "{stderr}"
    );
    assert!(stderr.contains(name), "{stderr}");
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
    let ctx = TestContext::new();
    let old = match existing {
        Existing::Importer => stage_plugins(&ctx, &["csv"]).join("csv.wasm"),
        Existing::Reporter => stage_renamed(&ctx, "fixture", "fixtura"),
        Existing::Broken => stage_broken(&ctx).join("broken.wasm"),
    };
    let old_bytes = std::fs::read(old).expect("read the existing file");
    let source = stage_plugins(&ctx, &["fixture"]).join("fixture.wasm");
    let source_bytes = std::fs::read(&source).expect("read the source");
    let install = || {
        ctx.command()
            .args(["plugin", "install"])
            .arg(&source)
            .output()
            .expect("command ran")
    };
    assert!(install().status.success(), "the first install");
    let installed = files_under(ctx.home_dir.path())
        .into_iter()
        .find(|path| path.ends_with("fixture.wasm") && *path != source)
        .expect("the plugin is installed");
    std::fs::write(&installed, &old_bytes).expect("replace the installed file");

    let output = install();

    let stderr = String::from_utf8_lossy(&output.stderr);
    let held = std::fs::read(&installed).expect("read the installed file");
    assert_eq!(
        (
            output.status.success(),
            held == source_bytes,
            held == old_bytes
        ),
        (replaced, replaced, !replaced),
        "{stderr}"
    );
    assert_eq!(
        stderr.contains("importer") && stderr.contains("reporter"),
        !replaced,
        "{stderr}"
    );
}

#[rstest]
#[case::importer("beancount", "\u{1b}[31mevil")]
#[case::reporter("fixture", "\u{1b}[31mab")]
fn listing_skips_a_plugin_whose_name_holds_a_control_character(
    #[case] plugin: &str,
    #[case] name: &str,
) {
    let ctx = TestContext::new();
    let file = stage_renamed(&ctx, plugin, name);

    let output = ctx
        .command()
        .env(
            "BORROW_CHECKER_PLUGIN_DIR",
            file.parent().expect("a parent"),
        )
        .args(["plugin", "list"])
        .output()
        .expect("command ran");

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "No plugins installed.\n",
        "{stderr}"
    );
    assert!(stderr.contains(BROKEN), "{stderr}");
}
