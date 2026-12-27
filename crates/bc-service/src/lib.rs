//! BorrowChecker command layer behind the web server and the CLI.
//!
//! [`AppState::open`] builds the services for a server, and
//! [`AppState::open_shared`] for one command that may run beside it.
//! [`AppState::call`] runs a command by type and [`dispatch`] by name; both
//! reach its [`Handle`] implementation. `bc-server` adds only the HTTP
//! transport.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]

pub(crate) mod api;
mod commands;
mod dispatch;
mod pending_restore;
mod restore;
mod state;

pub use dispatch::Handle;
pub use dispatch::dispatch;
pub use dispatch::parse_args;
pub use pending_restore::settle_pending_restore;
pub use restore::confine_to_dir;
pub use state::AppState;
