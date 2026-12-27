//! BorrowChecker command layer behind the web server.
//!
//! [`AppState::open`] builds the services. [`AppState::call`] runs a command by
//! type and [`dispatch`] by name; both reach its [`Handle`] implementation.
//! `bc-server` adds only the HTTP transport.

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
pub use restore::confine_to_dir;
pub use state::AppState;
