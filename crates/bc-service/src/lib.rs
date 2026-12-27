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
mod core_handles;
mod dispatch;
mod leg;
mod local;
mod pending_restore;
mod restore;
mod state;
mod typed;

pub use core_handles::CoreHandles;
pub use dispatch::Handle;
pub use dispatch::dispatch;
pub use dispatch::parse_args;
pub use leg::render_leg;
pub use local::Rekeyed;
pub use restore::confine_to_dir;
pub use state::AppState;
pub use typed::Tags;
