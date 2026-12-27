//! E2E: `borrow-checker tag`.

#![expect(
    clippy::tests_outside_test_module,
    reason = "integration test file — tests/ directory is implicitly cfg(test)"
)]

use crate::cmd_snapshot;
use crate::common::TestContext;

#[test]
fn delete_of_an_unknown_tag_exits_2() {
    let ctx = TestContext::new();
    let mut cmd = ctx.command();
    cmd.args(["tag", "delete", "tag_01h455vb4pex5vsknk084sn02q"]);
    cmd_snapshot!(ctx, &mut cmd);
}
