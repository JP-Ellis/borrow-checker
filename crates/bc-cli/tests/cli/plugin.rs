//! What a plugin that does not load does to each command.

use pretty_assertions::assert_eq;
use rstest::rstest;

use crate::common::TestContext;

/// What stderr says about the file [`stage_broken`] writes.
pub(crate) const BROKEN: &str = "plugin compilation failed, skipping";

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
