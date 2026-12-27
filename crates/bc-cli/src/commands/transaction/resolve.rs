//! Looking up the accounts, metadata keys and tags an edit names.

use bc_service::AppState;
use bc_service::Tags;

use super::changes::Changes;
use super::changes::Resolved;
use super::spec;
use crate::error::CliError;
use crate::error::CliResult;

/// Looks up everything `changes` names.
///
/// A metadata value that does not fit its key's type is reported on stderr.
///
/// # Errors
///
/// Returns [`CliError::Arg`] when `--account` names no account, and
/// [`CliError::Service`] from the key registry.
pub(super) async fn resolved(
    state: &AppState,
    changes: Changes,
    lookup: &spec::Lookup<'_>,
    tags: &Tags,
) -> CliResult<Resolved> {
    let account = match &changes.account {
        Some(text) => {
            Some(lookup(text).ok_or_else(|| CliError::Arg(format!("no account '{text}'")))?)
        }
        None => None,
    };
    let mut entries = Vec::with_capacity(changes.meta.len());
    for (key, raw) in &changes.meta {
        let (entry, warning) = state.typed_entry(key.clone(), raw).await?;
        entries.push(entry);
        if let Some(flagged) = warning {
            crate::output::warn_all(&[flagged.message]);
        }
    }
    Ok(Resolved {
        tags: tags.ids(&changes.tags),
        untags: tags.ids(&changes.untags),
        account,
        entries,
        changes,
    })
}
