//! CLI integration test harness.
//!
//! Each module corresponds to one subcommand or feature area.
//! `TestContext` in `common` provides an isolated DB + command runner.

mod common;
mod config;
mod help;
mod version;
// Subcommand test modules — uncommented as each command is implemented:
mod account;
mod account_life;
mod apply;
mod asset;
mod backup;
mod budget;
mod commodity;
mod export;
mod external;
mod import;
mod login;
mod meta;
mod parity;
mod plugin;
mod profile;
mod remote;
mod report;
mod restore;
mod serve;
mod sign_in;
mod statement_split;
mod sync;
mod tag;
mod token;
mod transaction;
mod transfer;

/// Capture binary output as a formatted snapshot string.
macro_rules! cmd_snapshot {
    ($ctx:expr, $cmd:expr) => {{
        let output = $ctx.run($cmd);
        insta::assert_snapshot!(output);
    }};
}
pub(crate) use cmd_snapshot;

/// Bind a snapshot suffix for parametrised tests.
macro_rules! set_snapshot_suffix {
    ($($expr:tt)*) => {
        let _guard = {
            let mut settings = insta::Settings::clone_current();
            settings.set_snapshot_suffix(format!($($expr)*));
            settings.bind_to_scope()
        };
    };
}
pub(crate) use set_snapshot_suffix;
