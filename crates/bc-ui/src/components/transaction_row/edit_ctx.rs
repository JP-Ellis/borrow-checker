//! Shared edit context for the editable transaction detail view.

use bc_api::AccountRef;
use bc_api::CommodityInfo;
use bc_api::TagInfo;
use leptos::prelude::*;

use crate::components::transaction_row::editable::EditableTransaction;
use crate::pending_warnings::SaveWarning;

/// Context shared across the editable detail view via Leptos context.
///
/// The detail view is always editable: edits flow into `working`, which is
/// diffed against the pristine `original` snapshot to drive the dirty-gated save
/// bar. Discarding restores `working` from `original`.
#[derive(Clone)]
pub struct TxEditCtx {
    /// The dirty working buffer.
    pub working: RwSignal<EditableTransaction>,
    /// The pristine buffer to diff against / restore on discard.
    pub original: StoredValue<EditableTransaction>,
    /// All selectable accounts for the per-row picker.
    pub accounts: Signal<Vec<AccountRef>>,
    /// All known tags, populated asynchronously after context creation.
    pub all_tags: RwSignal<Vec<TagInfo>>,
    /// All known currencies, populated asynchronously after context creation.
    pub currencies: RwSignal<Vec<CommodityInfo>>,
    /// Monotonic counter bumped whenever `working` is reset externally (discard).
    ///
    /// Per-posting inputs that mirror `working` into local signals watch this to
    /// re-seed themselves after a reset without coupling to every keystroke.
    pub reset_epoch: RwSignal<u32>,
    /// Original ids of the legs that matched the active filter's posting-scoped
    /// predicates, or `None` when the register is unfiltered. Drives the
    /// open-time dimming hint on non-matching leg rows; a static snapshot that
    /// is not updated as the buffer is edited.
    pub matched: StoredValue<Option<Vec<String>>>,
    /// Warnings from the last save, shown in the band above the save bar and
    /// as a mark on each leg whose account a warning names.
    pub warnings: RwSignal<Vec<SaveWarning>>,
}

impl TxEditCtx {
    /// Creates a context seeded from `original`.
    ///
    /// `all_tags` and `currencies` start empty and are populated asynchronously
    /// by the owning component after creation. `warnings` starts empty.
    ///
    /// # Arguments
    ///
    /// * `original` - The pristine working buffer.
    /// * `accounts` - All selectable accounts.
    /// * `matched` - Original ids of filter-matched legs, or `None` when
    ///   unfiltered; drives the open-time dimming hint.
    ///
    /// # Returns
    ///
    /// The new context.
    #[must_use = "returns the new editing context for the caller to hold"]
    pub fn new(
        original: EditableTransaction,
        accounts: Signal<Vec<AccountRef>>,
        matched: Option<Vec<String>>,
    ) -> Self {
        Self {
            working: RwSignal::new(original.clone()),
            original: StoredValue::new(original),
            accounts,
            all_tags: RwSignal::new(Vec::new()),
            currencies: RwSignal::new(Vec::new()),
            reset_epoch: RwSignal::new(0),
            matched: StoredValue::new(matched),
            warnings: RwSignal::new(Vec::new()),
        }
    }

    /// Returns whether the working buffer differs from the original.
    ///
    /// # Returns
    ///
    /// `true` when the working buffer is not value-equal to the original.
    #[must_use = "returns whether there are unsaved changes and saves nothing"]
    pub fn dirty(&self) -> bool {
        self.working.with(|w| self.original.with_value(|o| w != o))
    }

    /// Restores the working buffer from the pristine original snapshot.
    ///
    /// Bumps `reset_epoch` so per-posting inputs mirroring `working` re-seed
    /// themselves from the restored buffer.
    pub fn discard(&self) {
        self.working.set(self.original.get_value());
        self.reset_epoch.update(|e| *e = e.wrapping_add(1));
    }
}
