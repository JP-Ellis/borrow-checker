//! Write warnings handed from a save to the row that will show them.
//!
//! A new-transaction draft has no row to hold its warning band. The saving
//! host records the warnings here under the new id, and the existing-mode
//! detail that next mounts for that id takes them as its band.

#[cfg(target_arch = "wasm32")]
use leptos::prelude::*;

#[cfg(target_arch = "wasm32")]
use crate::components::toast::ToastAction;
#[cfg(target_arch = "wasm32")]
use crate::components::toast::ToastKind;
#[cfg(target_arch = "wasm32")]
use crate::components::toast::ToastStore;

/// A warning about a saved transaction: one the server raised, or the editor's
/// own about the imbalance it shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveWarning {
    /// The account whose leg carries the warning mark, if the warning concerns one.
    pub account_id: Option<String>,
    /// The display text.
    pub message: String,
}

impl From<bc_api::Warning> for SaveWarning {
    fn from(warning: bc_api::Warning) -> Self {
        Self {
            account_id: warning.account_id,
            message: warning.message,
        }
    }
}

/// One transaction's warnings, waiting for that transaction's detail to mount.
///
/// Holds a single slot: a later [`PendingWarnings::set`] replaces whatever an
/// earlier save left untaken.
#[cfg(target_arch = "wasm32")]
#[derive(Clone, Copy)]
pub struct PendingWarnings(StoredValue<Option<(String, Vec<SaveWarning>)>>);

#[cfg(target_arch = "wasm32")]
impl PendingWarnings {
    /// Records `warnings` for transaction `id`, replacing any untaken entry.
    ///
    /// # Arguments
    ///
    /// * `id` - The transaction the warnings belong to.
    /// * `warnings` - The warnings its detail should show.
    pub fn set(self, id: String, warnings: Vec<SaveWarning>) {
        self.0.set_value(Some((id, warnings)));
    }

    /// Takes the warnings recorded for `id`.
    ///
    /// # Arguments
    ///
    /// * `id` - The transaction whose detail is mounting.
    ///
    /// # Returns
    ///
    /// The recorded warnings, which leave the slot, or an empty list when the
    /// slot holds another transaction's warnings or nothing.
    #[must_use = "the warnings leave the slot, so dropping them loses them"]
    pub fn take(self, id: &str) -> Vec<SaveWarning> {
        self.0
            .try_update_value(|slot| take_matching(slot, id))
            .unwrap_or_default()
    }
}

/// Empties `slot` and returns its warnings when it belongs to `id`.
///
/// # Arguments
///
/// * `slot` - The pending entry, if any.
/// * `id` - The transaction asking for its warnings.
///
/// # Returns
///
/// The warnings for `id`, or an empty list with `slot` left untouched.
fn take_matching(slot: &mut Option<(String, Vec<SaveWarning>)>, id: &str) -> Vec<SaveWarning> {
    if slot.as_ref().is_some_and(|(held, _)| held == id) {
        slot.take().map_or_default(|(_, warnings)| warnings)
    } else {
        Vec::new()
    }
}

/// The toast text for a save that warned: a headline, then one line per warning.
///
/// # Arguments
///
/// * `warnings` - The save's warnings.
#[must_use = "builds the toast text without showing a toast"]
pub fn saved_with_warnings_message(warnings: &[SaveWarning]) -> String {
    core::iter::once("Transaction saved with warnings")
        .chain(warnings.iter().map(|w| w.message.as_str()))
        .collect::<Vec<_>>()
        .join("\n")
}

/// How the toast for a warned save behaves.
#[cfg(target_arch = "wasm32")]
pub enum WarnedToast {
    /// Auto-dismisses; the saved row's warning band carries the warnings.
    Transient,
    /// Stays until dismissed, with an optional action, because no band on
    /// screen carries the warnings.
    Sticky(Option<ToastAction>),
}

/// Pushes the toast for a created transaction.
///
/// A clean save gets a `Success` toast. A warned save gets a `Warn` toast
/// listing [`saved_with_warnings_message`], shaped by `warned`.
///
/// # Arguments
///
/// * `toasts` - The toast store.
/// * `warnings` - The save's warnings; empty for a clean save.
/// * `warned` - How a warned save's toast behaves; ignored for a clean save.
#[cfg(target_arch = "wasm32")]
pub fn toast_created(toasts: ToastStore, warnings: &[SaveWarning], warned: WarnedToast) {
    if warnings.is_empty() {
        toasts.push(ToastKind::Success, "Transaction saved", None);
        return;
    }
    let message = saved_with_warnings_message(warnings);
    match warned {
        WarnedToast::Transient => {
            toasts.push(ToastKind::Warn, message, None);
        }
        WarnedToast::Sticky(action) => {
            toasts.push_sticky(ToastKind::Warn, message, action);
        }
    }
}

/// Provides an empty [`PendingWarnings`] into context. Call once, at the app root.
#[cfg(target_arch = "wasm32")]
pub fn provide_pending_warnings() {
    provide_context(PendingWarnings(StoredValue::new(None)));
}

/// Reads the [`PendingWarnings`] from context.
///
/// # Returns
///
/// The app's slot, or a fresh empty one outside the app root.
#[cfg(target_arch = "wasm32")]
#[must_use = "returns the app's warning slot, or a fresh one outside the app"]
pub fn use_pending_warnings() -> PendingWarnings {
    use_context::<PendingWarnings>().unwrap_or_else(|| PendingWarnings(StoredValue::new(None)))
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;

    use super::SaveWarning;
    use super::saved_with_warnings_message;
    use super::take_matching;

    fn closed() -> SaveWarning {
        SaveWarning {
            account_id: Some("acct-cash".to_owned()),
            message: "account is closed".to_owned(),
        }
    }

    fn entry() -> (String, Vec<SaveWarning>) {
        ("tx-1".to_owned(), vec![closed()])
    }

    #[test]
    fn matching_id_takes_and_empties_the_slot() {
        let mut slot = Some(entry());
        let taken = take_matching(&mut slot, "tx-1");
        assert_eq!(taken, vec![closed()]);
        assert_eq!(slot, None);
    }

    #[test]
    fn other_id_takes_nothing_and_keeps_the_slot() {
        let mut slot = Some(entry());
        assert_eq!(take_matching(&mut slot, "tx-2"), Vec::new());
        assert_eq!(slot, Some(entry()));
    }

    #[test]
    fn message_puts_each_warning_on_its_own_line() {
        let warnings = [
            closed(),
            SaveWarning {
                account_id: None,
                message: "unbalanced by 12.50 AUD".to_owned(),
            },
        ];
        assert_eq!(
            saved_with_warnings_message(&warnings),
            "Transaction saved with warnings\naccount is closed\nunbalanced by 12.50 AUD"
        );
    }

    #[test]
    fn empty_slot_takes_nothing() {
        let mut slot = None;
        assert_eq!(take_matching(&mut slot, "tx-1"), Vec::new());
    }
}
