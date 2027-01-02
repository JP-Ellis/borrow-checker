//! Command bodies, one sub-module per domain.
//!
//! Each body is the [`Handle`](crate::Handle) impl of one command in
//! [`bc_api::commands`]. Outputs are `bc_api` types, so no client sees a
//! `bc-core` type.
#![expect(
    clippy::unused_async_trait_impl,
    reason = "`Handle::handle` is async for every command, and some bodies await nothing"
)]

pub(crate) mod accounts;
pub(crate) mod amend;
pub(crate) mod apply;
pub(crate) mod assets;
pub(crate) mod backup;
pub(crate) mod budget;
pub(crate) mod commodities;
pub(crate) mod export;
pub(crate) mod import;
pub(crate) mod metadata;
pub(crate) mod plugins;
pub(crate) mod profiles;
pub(crate) mod query;
pub(crate) mod record;
pub(crate) mod report_plugins;
pub(crate) mod reports;
pub(crate) mod settings;
pub(crate) mod sources;
pub(crate) mod tags;
pub(crate) mod transfers;
