//! What a plugin that does not load does to each command.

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

/// Each built plugin has its name replaced by one of the same length that
/// leads out of the plugin directory.
#[rstest]
#[case::importer("beancount", "../escape")]
#[case::reporter("fixture", "../evil")]
fn installing_a_plugin_whose_name_is_a_path_writes_nothing(
    #[case] plugin: &str,
    #[case] name: &str,
) {
    let ctx = TestContext::new();
    let source = stage_plugins(&ctx, &[plugin]).join(format!("{plugin}.wasm"));
    let mut bytes = std::fs::read(&source).expect("read plugin");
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
    std::fs::write(&source, bytes).expect("write plugin");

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
