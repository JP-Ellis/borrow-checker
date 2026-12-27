// Leptos-free working buffer behind the metadata editor.
//
// One [`MetaRow`] per editable row. A row that the user has not touched keeps
// only its `source` and re-emits it verbatim; a row the user has touched grows a
// [`MetaDraft`] holding the raw text of every control the row owns, and is
// rebuilt from that draft on save. Round-tripping is therefore structural: an
// entry the editor has no typed input for still survives a load-save cycle
// unchanged, as does one whose key is missing from the registry snapshot.
//
// This file is Leptos-free so `main.rs`'s `components_tests` shim can `include!`
// it and run its tests on the host.

use bc_api::MetaEntryDto;
use bc_api::MetaKeyDefDto;
use bc_api::MetaTypeDto;
use bc_api::MetaValueDto;
use bc_wasm::meta::MetaDraft;
use bc_wasm::meta::SettledMeta;
use bc_wasm::meta::registered_type;
use bc_wasm::meta::settle;

/// One editable row of an owner's metadata.
///
/// Equality is what the row *emits*, not how it is being edited: two rows are
/// equal when they serialise to the same entry. The dirty-gated save bar diffs
/// whole buffers, and a row edited back to the value it loaded with has changed
/// nothing.
#[derive(Clone, Debug)]
pub struct MetaRow {
    /// Stable per-row identity for keyed rendering and reordering; not persisted.
    pub uid: u64,
    /// The entry exactly as loaded, or `None` for a row the user added.
    pub source: Option<MetaEntryDto>,
    /// Present only once the user has touched this row.
    pub draft: Option<MetaDraft>,
}

/// How a row should be presented, derived from the registry snapshot and the
/// shape of the loaded value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    /// The key is typed and its value fits; offer the control for that type.
    Typed(MetaTypeDto),
    /// The store could not fit this value into its key's registered type as of
    /// the last write. Offer a text box and a live-parsed badge.
    Mismatched(MetaTypeDto),
    /// An account entry whose account was deleted: the path is frozen in text
    /// and the foreign key is gone.
    Tombstone,
    /// The key is absent from the registry snapshot, so the editor does not know
    /// what type to write. Render the canonical text read-only.
    Untyped,
}

impl PartialEq for MetaRow {
    fn eq(&self, other: &Self) -> bool {
        self.emitted() == other.emitted()
    }
}

impl MetaRow {
    /// Returns the entry this row serialises to, or `None` when it is pruned.
    ///
    /// A row with no draft re-emits its source verbatim, flag and all — which is
    /// what makes the round-trip guarantee independent of whether the editor has
    /// a control for the value's type. A drafted row emits what
    /// [`bc_wasm::meta::settle`] reads.
    #[must_use = "returns the entry to save, or `None` if the row is pruned"]
    pub fn emitted(&self) -> Option<MetaEntryDto> {
        self.settled()
            .map_or_else(|| self.source.clone(), |settled| settled.entry)
    }

    /// Reads the draft, or returns `None` for a row the user has not touched.
    #[must_use = "returns what the draft reads as and changes nothing"]
    pub fn settled(&self) -> Option<SettledMeta> {
        self.draft
            .as_ref()
            .map(|draft| settle(draft, self.was_flagged()))
    }

    /// Returns the key this row currently carries, preferring the draft's.
    #[must_use = "returns the row's current key and changes nothing"]
    pub fn key(&self) -> &str {
        match self.draft {
            Some(ref draft) => draft.key.as_str(),
            None => self.source.as_ref().map_or("", |entry| entry.key.as_str()),
        }
    }

    /// Returns whether the store flagged this row's loaded value.
    ///
    /// The flag is the store's verdict when the entry loaded, never a judgement
    /// on what the user has typed since.
    #[must_use = "returns whether the store flagged the loaded value"]
    pub fn was_flagged(&self) -> bool {
        self.source.as_ref().is_some_and(|entry| entry.mismatched)
    }

    /// Returns whether this row's value control holds nothing.
    #[must_use = "returns whether the value control is empty"]
    pub fn is_blank(&self) -> bool {
        self.settled()
            .map_or(self.source.is_none(), |settled| settled.blank)
    }

    /// Returns whether this row carries neither a key nor a value.
    ///
    /// Drives the `Backspace`-deletes-the-row rule.
    #[must_use = "returns whether the row has neither key nor value"]
    pub fn is_empty(&self) -> bool {
        match self.draft {
            Some(ref draft) => draft.key.trim().is_empty() && self.is_blank(),
            None => self.source.is_none(),
        }
    }
}

/// Classifies a row for presentation.
///
/// Mismatch is tested before tombstone: a flagged account entry keeps no account
/// link, so its frozen text is a failed value rather than a deleted account.
///
/// A tombstone stops being one the moment the user repoints it: the frozen path
/// describes the entry as loaded, and once a replacement account is picked it
/// describes nothing the row will save.
///
/// # Arguments
///
/// * `row` - The row to classify.
/// * `keys` - The registry snapshot.
#[must_use = "returns how the row should be presented and changes nothing"]
pub fn classify(row: &MetaRow, keys: &[MetaKeyDefDto]) -> RowKind {
    let Some(ty) = registered_type(keys, row.key()) else {
        // A key the snapshot does not know is untyped rather than broken. A row
        // the user created carries the type picked on the create row.
        return row
            .draft
            .as_ref()
            .map_or(RowKind::Untyped, |draft| RowKind::Typed(draft.ty));
    };
    if row.was_flagged() {
        return RowKind::Mismatched(ty);
    }
    let frozen_account = ty == MetaTypeDto::Account
        && row
            .draft
            .as_ref()
            .is_none_or(|draft| draft.account_id.trim().is_empty())
        && row
            .source
            .as_ref()
            .is_some_and(|entry| matches!(entry.value, MetaValueDto::Text(_)));
    if frozen_account {
        RowKind::Tombstone
    } else {
        RowKind::Typed(ty)
    }
}

/// Builds one row per loaded entry, in load order.
///
/// # Arguments
///
/// * `entries` - The owner's entries as loaded.
#[must_use = "returns new rows; they must be stored in the edit buffer"]
pub fn rows_from_entries(entries: &[MetaEntryDto]) -> Vec<MetaRow> {
    entries
        .iter()
        .enumerate()
        .map(|(index, entry)| MetaRow {
            uid: u64::try_from(index).unwrap_or(u64::MAX),
            source: Some(entry.clone()),
            draft: None,
        })
        .collect()
}

/// Serialises the buffer back into entries, in row order.
///
/// The emitted order is `position`; no position field crosses the wire.
///
/// # Arguments
///
/// * `rows` - The buffer.
#[must_use = "returns the entries to save; `rows` is left unchanged"]
pub fn emit_rows(rows: &[MetaRow]) -> Vec<MetaEntryDto> {
    rows.iter().filter_map(MetaRow::emitted).collect()
}

/// Returns the next free row identity.
///
/// # Arguments
///
/// * `rows` - The buffer.
#[must_use = "returns an unused `uid` without reserving it"]
pub fn next_uid(rows: &[MetaRow]) -> u64 {
    rows.iter()
        .map(|row| row.uid)
        .max()
        .map_or(0, |max| max.saturating_add(1))
}

/// Appends a blank row and returns its identity.
///
/// # Arguments
///
/// * `rows` - The buffer to append to.
/// * `default_commodity` - Commodity to seed the row's amount control with.
pub fn push_blank_row(rows: &mut Vec<MetaRow>, default_commodity: &str) -> u64 {
    let uid = next_uid(rows);
    rows.push(MetaRow {
        uid,
        source: None,
        draft: Some(MetaDraft::seed(None, &[], default_commodity)),
    });
    uid
}

/// Inserts a blank row directly below `uid` and returns the new row's identity.
///
/// # Arguments
///
/// * `rows` - The buffer to insert into.
/// * `uid` - The row to insert below.
/// * `default_commodity` - Commodity to seed the row's amount control with.
pub fn insert_row_below(rows: &mut Vec<MetaRow>, uid: u64, default_commodity: &str) -> u64 {
    let new_uid = next_uid(rows);
    let row = MetaRow {
        uid: new_uid,
        source: None,
        draft: Some(MetaDraft::seed(None, &[], default_commodity)),
    };
    match rows.iter().position(|r| r.uid == uid) {
        Some(index) => rows.insert(index.saturating_add(1), row),
        None => rows.push(row),
    }
    new_uid
}

/// Removes the row identified by `uid`, returning whether it was there.
///
/// # Arguments
///
/// * `rows` - The buffer.
/// * `uid` - The row to remove.
pub fn remove_row(rows: &mut Vec<MetaRow>, uid: u64) -> bool {
    let before = rows.len();
    rows.retain(|row| row.uid != uid);
    rows.len() != before
}

/// Moves the row identified by `uid` one place, returning whether it moved.
///
/// Row order is `position` on the wire, so this is the UI expression of a
/// cross-key reorder — real user intent that the whole-owner event shape exists
/// to preserve.
///
/// # Arguments
///
/// * `rows` - The buffer.
/// * `uid` - The row to move.
/// * `up` - Move towards the front when `true`, towards the back when `false`.
pub fn move_row(rows: &mut [MetaRow], uid: u64, up: bool) -> bool {
    let Some(index) = rows.iter().position(|row| row.uid == uid) else {
        return false;
    };
    let target = if up {
        if index == 0 {
            return false;
        }
        index.saturating_sub(1)
    } else {
        let next = index.saturating_add(1);
        if next >= rows.len() {
            return false;
        }
        next
    };
    rows.swap(index, target);
    true
}

/// Returns the first text-shaped value filed under `key`.
///
/// The collapsed transaction row's avatar initial and display name read `payee`
/// through this. An entry the store flagged is text-shaped, so it is reachable
/// and reads as the raw text the user typed — the honest thing to show in a name
/// cell.
///
/// # Arguments
///
/// * `entries` - The owner's entries.
/// * `key` - The key to look up.
#[must_use = "returns the first text value filed under `key`, if any"]
pub fn first_text_by_key<'a>(entries: &'a [MetaEntryDto], key: &str) -> Option<&'a str> {
    entries
        .iter()
        .filter(|entry| entry.key == key)
        .find_map(|entry| match entry.value {
            MetaValueDto::Text(ref text) => Some(text.as_str()),
            MetaValueDto::Number(_)
            | MetaValueDto::Boolean(_)
            | MetaValueDto::Date(_)
            | MetaValueDto::Timestamp(_)
            | MetaValueDto::Amount(_)
            | MetaValueDto::Account(_) => None,
        })
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_api::Amount;
    use bc_api::MetaEntryDto;
    use bc_api::MetaKeyDefDto;
    use bc_api::MetaTypeDto;
    use bc_api::MetaValueDto;
    use bc_wasm::meta::MetaDraft;
    use pretty_assertions::assert_eq;
    use rust_decimal::Decimal;

    use super::MetaRow;
    use super::RowKind;
    use super::classify;
    use super::emit_rows;
    use super::first_text_by_key;
    use super::insert_row_below;
    use super::move_row;
    use super::push_blank_row;
    use super::remove_row;
    use super::rows_from_entries;

    /// A fake account id in the backend's shape; not a real account.
    const ACCOUNT_ID: &str = "account_00000000000000000000000000";

    /// One entry of each of the seven types, under seven distinct keys.
    fn seven_entries() -> Vec<MetaEntryDto> {
        vec![
            MetaEntryDto::new("payee", MetaValueDto::Text("Generic Grocer".to_owned())),
            MetaEntryDto::new("invoice", MetaValueDto::Number(Decimal::new(150_250, 2))),
            MetaEntryDto::new("reimbursed", MetaValueDto::Boolean(true)),
            MetaEntryDto::new("cleared", MetaValueDto::Date(jiff::civil::date(2026, 5, 2))),
            MetaEntryDto::new(
                "seen-at",
                MetaValueDto::Timestamp(
                    jiff::Timestamp::from_second(1_700_000_000).expect("valid timestamp"),
                ),
            ),
            MetaEntryDto::new(
                "budgeted",
                MetaValueDto::Amount(Amount::new(Decimal::new(4_200, 2), "AUD")),
            ),
            MetaEntryDto::new("offset", MetaValueDto::Account(ACCOUNT_ID.to_owned())),
        ]
    }

    /// A registry snapshot typing every key `seven_entries` uses.
    fn registry() -> Vec<MetaKeyDefDto> {
        vec![
            MetaKeyDefDto::new("payee", MetaTypeDto::Text),
            MetaKeyDefDto::new("invoice", MetaTypeDto::Number),
            MetaKeyDefDto::new("reimbursed", MetaTypeDto::Boolean),
            MetaKeyDefDto::new("cleared", MetaTypeDto::Date),
            MetaKeyDefDto::new("seen-at", MetaTypeDto::Timestamp),
            MetaKeyDefDto::new("budgeted", MetaTypeDto::Amount),
            MetaKeyDefDto::new("offset", MetaTypeDto::Account),
        ]
    }

    /// A draft holding `text` under `ty`, with the other controls blank.
    fn draft(ty: MetaTypeDto, key: &str, text: &str) -> MetaDraft {
        MetaDraft {
            key: key.to_owned(),
            ty,
            text: text.to_owned(),
            boolean: false,
            commodity: String::new(),
            account_id: String::new(),
        }
    }

    #[test]
    fn an_untouched_buffer_re_emits_every_entry_verbatim() {
        let mut entries = seven_entries();
        entries.push(MetaEntryDto::flagged("cleared", "not-a-date"));
        entries.push(MetaEntryDto::new(
            "shipment",
            MetaValueDto::Text("in transit".to_owned()),
        ));
        let rows = rows_from_entries(&entries);
        assert_eq!(
            emit_rows(&rows),
            entries,
            "an untouched row re-emits its source verbatim, whether or not the editor \
             has a control for its type and whether or not the registry knows its key"
        );
    }

    #[test]
    fn a_blank_row_is_pruned_and_its_neighbour_survives() {
        let mut rows = rows_from_entries(&[MetaEntryDto::new(
            "payee",
            MetaValueDto::Text("Generic Grocer".to_owned()),
        )]);
        push_blank_row(&mut rows, "AUD");
        push_blank_row(&mut rows, "AUD");
        assert_eq!(
            emit_rows(&rows),
            vec![MetaEntryDto::new(
                "payee",
                MetaValueDto::Text("Generic Grocer".to_owned())
            )]
        );
    }

    #[test]
    fn a_key_the_backend_would_reject_is_pruned_not_sent() {
        // The backend answers an invalid key by failing the whole transaction.
        // Metadata can never block a save, so a row holding one is dropped the
        // way a blank row already is.
        let rows = vec![
            MetaRow {
                uid: 0,
                source: None,
                draft: Some(draft(MetaTypeDto::Text, "due date", "tuesday")),
            },
            MetaRow {
                uid: 1,
                source: None,
                draft: Some(draft(MetaTypeDto::Text, "1nvoice", "7")),
            },
            MetaRow {
                uid: 2,
                source: None,
                draft: Some(draft(MetaTypeDto::Text, "payee", "Generic Grocer")),
            },
        ];
        assert_eq!(
            emit_rows(&rows),
            vec![MetaEntryDto::new(
                "payee",
                MetaValueDto::Text("Generic Grocer".to_owned())
            )],
            "the two unusable keys go, and the valid row beside them survives"
        );
    }

    #[test]
    fn an_emitted_key_is_normalised() {
        let rows = vec![MetaRow {
            uid: 0,
            source: None,
            draft: Some(draft(MetaTypeDto::Text, "  Payee  ", "Generic Grocer")),
        }];
        assert_eq!(
            emit_rows(&rows),
            vec![MetaEntryDto::new(
                "payee",
                MetaValueDto::Text("Generic Grocer".to_owned())
            )],
            "the key crosses the wire in the form the backend stores it in"
        );
    }

    #[test]
    fn a_row_only_just_appended_is_not_yet_wrong() {
        let mut rows = Vec::new();
        push_blank_row(&mut rows, "AUD");
        let row = rows.first().expect("pushed row");
        assert_eq!(
            row.settled().and_then(|s| s.key_error),
            None,
            "a blank key on a blank row is a row not filled in, not a row in error"
        );
    }

    #[test]
    fn an_untouched_row_is_never_hinted() {
        let rows = rows_from_entries(&seven_entries());
        for row in &rows {
            assert_eq!(row.settled().and_then(|s| s.key_error), None);
        }
    }

    #[test]
    fn a_valued_row_with_no_key_is_pruned() {
        let rows = vec![MetaRow {
            uid: 0,
            source: None,
            draft: Some(draft(MetaTypeDto::Text, "  ", "orphaned")),
        }];
        assert_eq!(emit_rows(&rows), Vec::new());
    }

    #[test]
    fn repeated_keys_keep_their_order() {
        let entries = vec![
            MetaEntryDto::new("note", MetaValueDto::Text("first".to_owned())),
            MetaEntryDto::new("payee", MetaValueDto::Text("Generic Grocer".to_owned())),
            MetaEntryDto::new("note", MetaValueDto::Text("second".to_owned())),
        ];
        let rows = rows_from_entries(&entries);
        assert_eq!(
            emit_rows(&rows),
            entries,
            "a key is not a slot; two entries under one key are two entries"
        );
    }

    #[test]
    fn a_reorder_moves_a_row_across_keys() {
        let entries = vec![
            MetaEntryDto::new("note", MetaValueDto::Text("first".to_owned())),
            MetaEntryDto::new("payee", MetaValueDto::Text("Generic Grocer".to_owned())),
            MetaEntryDto::new("note", MetaValueDto::Text("second".to_owned())),
        ];
        let mut rows = rows_from_entries(&entries);
        assert!(move_row(&mut rows, 2, true), "the last row moves up");
        assert_eq!(
            emit_rows(&rows),
            vec![
                MetaEntryDto::new("note", MetaValueDto::Text("first".to_owned())),
                MetaEntryDto::new("note", MetaValueDto::Text("second".to_owned())),
                MetaEntryDto::new("payee", MetaValueDto::Text("Generic Grocer".to_owned())),
            ],
            "a cross-key reorder is real user intent and survives serialisation"
        );
    }

    #[test]
    fn a_reorder_at_either_end_does_nothing() {
        let mut rows = rows_from_entries(&seven_entries());
        assert!(!move_row(&mut rows, 0, true));
        assert!(!move_row(&mut rows, 6, false));
        assert!(!move_row(&mut rows, 99, true), "an absent row never moves");
    }

    #[test]
    fn an_account_key_holding_text_is_a_tombstone() {
        let rows = rows_from_entries(&[MetaEntryDto::new(
            "offset",
            MetaValueDto::Text("Assets:Bank:Savings".to_owned()),
        )]);
        let row = rows.first().expect("one row");
        assert_eq!(classify(row, &registry()), RowKind::Tombstone);
    }

    #[test]
    fn a_repointed_tombstone_stops_being_one() {
        let mut rows = rows_from_entries(&[MetaEntryDto::new(
            "offset",
            MetaValueDto::Text("Assets:Bank:Savings".to_owned()),
        )]);
        let row = rows.first_mut().expect("one row");
        let mut repointed = MetaDraft::seed(row.source.as_ref(), &registry(), "AUD");
        repointed.account_id = ACCOUNT_ID.to_owned();
        row.draft = Some(repointed);
        assert_eq!(
            classify(row, &registry()),
            RowKind::Typed(MetaTypeDto::Account),
            "the frozen path describes the entry as loaded, and a picked account \
             replaces it"
        );
        assert_eq!(
            emit_rows(&rows),
            vec![MetaEntryDto::new(
                "offset",
                MetaValueDto::Account(ACCOUNT_ID.to_owned())
            )]
        );
    }

    #[test]
    fn a_flagged_account_entry_is_a_mismatch_not_a_tombstone() {
        let rows = rows_from_entries(&[MetaEntryDto::flagged("offset", "Assets:Bank:Savings")]);
        let row = rows.first().expect("one row");
        assert_eq!(
            classify(row, &registry()),
            RowKind::Mismatched(MetaTypeDto::Account),
            "a flagged account entry keeps no account link, so there is nothing to tombstone"
        );
    }

    #[test]
    fn a_key_the_registry_does_not_know_is_untyped() {
        let rows = rows_from_entries(&[MetaEntryDto::new(
            "shipment",
            MetaValueDto::Text("in transit".to_owned()),
        )]);
        let row = rows.first().expect("one row");
        assert_eq!(classify(row, &registry()), RowKind::Untyped);
    }

    #[test]
    fn a_key_typed_in_another_case_is_the_registered_key() {
        let row = MetaRow {
            uid: 0,
            source: None,
            draft: Some(draft(MetaTypeDto::Text, "Invoice", "7")),
        };
        assert_eq!(
            classify(&row, &registry()),
            RowKind::Typed(MetaTypeDto::Number),
            "the backend lowercases a key, so `Invoice` is the registered `invoice` \
             rather than a new key waiting to be created"
        );
    }

    #[test]
    fn a_created_key_takes_the_type_picked_on_its_row() {
        let row = MetaRow {
            uid: 0,
            source: None,
            draft: Some(draft(MetaTypeDto::Number, "shipment", "7")),
        };
        assert_eq!(
            classify(&row, &registry()),
            RowKind::Typed(MetaTypeDto::Number)
        );
    }

    #[test]
    fn every_registered_key_classifies_as_its_type() {
        let rows = rows_from_entries(&seven_entries());
        let kinds: Vec<RowKind> = rows.iter().map(|row| classify(row, &registry())).collect();
        assert_eq!(
            kinds,
            vec![
                RowKind::Typed(MetaTypeDto::Text),
                RowKind::Typed(MetaTypeDto::Number),
                RowKind::Typed(MetaTypeDto::Boolean),
                RowKind::Typed(MetaTypeDto::Date),
                RowKind::Typed(MetaTypeDto::Timestamp),
                RowKind::Typed(MetaTypeDto::Amount),
                RowKind::Typed(MetaTypeDto::Account),
            ]
        );
    }

    #[test]
    fn a_touched_row_emits_unflagged_text_even_when_it_still_does_not_parse() {
        let mut rows = rows_from_entries(&[MetaEntryDto::flagged("cleared", "not-a-date")]);
        let row = rows.first_mut().expect("one row");
        row.draft = Some(draft(MetaTypeDto::Date, "cleared", "still not a date"));
        assert_eq!(
            emit_rows(&rows),
            vec![MetaEntryDto::new(
                "cleared",
                MetaValueDto::Text("still not a date".to_owned())
            )],
            "the flag never crosses the wire inwards; the write path derives it afresh"
        );
    }

    #[test]
    fn repairing_a_flagged_row_still_sends_text() {
        let mut rows = rows_from_entries(&[MetaEntryDto::flagged("cleared", "not-a-date")]);
        let row = rows.first_mut().expect("one row");
        row.draft = Some(draft(MetaTypeDto::Date, "cleared", "2026-05-02"));
        assert_eq!(
            emit_rows(&rows),
            vec![MetaEntryDto::new(
                "cleared",
                MetaValueDto::Text("2026-05-02".to_owned())
            )],
            "the editor constructs no typed variant to repair anything; the write \
             path's rescue case parses the text and clears the flag"
        );
    }

    #[test]
    fn repairing_a_flagged_amount_sends_only_what_was_typed() {
        let mut rows = rows_from_entries(&[MetaEntryDto::flagged("budgeted", "about forty bucks")]);
        let row = rows.first_mut().expect("one row");
        let mut repaired = MetaDraft::seed(row.source.as_ref(), &registry(), "AUD");
        repaired.text = "42.00 USD".to_owned();
        row.draft = Some(repaired);
        assert_eq!(
            emit_rows(&rows),
            vec![MetaEntryDto::new(
                "budgeted",
                MetaValueDto::Text("42.00 USD".to_owned())
            )],
            "a flagged row is one text box, so the seeded commodity must not be \
             appended behind what the user typed"
        );
    }

    #[test]
    fn repairing_a_flagged_boolean_keeps_the_typed_text() {
        let mut rows = rows_from_entries(&[MetaEntryDto::flagged("reimbursed", "yes")]);
        let row = rows.first_mut().expect("one row");
        let mut repaired = MetaDraft::seed(row.source.as_ref(), &registry(), "AUD");
        repaired.text = "true".to_owned();
        row.draft = Some(repaired);
        assert_eq!(
            emit_rows(&rows),
            vec![MetaEntryDto::new(
                "reimbursed",
                MetaValueDto::Text("true".to_owned())
            )],
            "the checkbox is not the control on a flagged row, so its state must \
             not stand in for the text"
        );
    }

    #[test]
    fn clearing_a_flagged_row_prunes_it() {
        let mut rows = rows_from_entries(&[MetaEntryDto::flagged("reimbursed", "yes")]);
        let row = rows.first_mut().expect("one row");
        let mut cleared = MetaDraft::seed(row.source.as_ref(), &registry(), "AUD");
        cleared.text = String::new();
        row.draft = Some(cleared);
        assert_eq!(emit_rows(&rows), Vec::new());
    }

    #[test]
    fn a_drafted_row_of_each_type_emits_its_typed_variant() {
        let mut rows: Vec<MetaRow> = Vec::new();
        for entry in seven_entries() {
            let uid = push_blank_row(&mut rows, "AUD");
            let row = rows.iter_mut().find(|r| r.uid == uid).expect("pushed row");
            row.draft = Some(MetaDraft::seed(Some(&entry), &registry(), "AUD"));
        }
        assert_eq!(
            emit_rows(&rows),
            seven_entries(),
            "seeding a draft from an entry and emitting it back is the identity"
        );
    }

    #[test]
    fn a_row_inserted_below_lands_next_to_its_origin() {
        let entries = vec![
            MetaEntryDto::new("payee", MetaValueDto::Text("Generic Grocer".to_owned())),
            MetaEntryDto::new("note", MetaValueDto::Text("weekly".to_owned())),
        ];
        let mut rows = rows_from_entries(&entries);
        let uid = insert_row_below(&mut rows, 0, "AUD");
        assert_eq!(rows.get(1).map(|row| row.uid), Some(uid));
        assert_eq!(
            emit_rows(&rows),
            entries,
            "the inserted blank row is pruned and the order is otherwise untouched"
        );
    }

    #[test]
    fn removing_a_row_drops_exactly_that_row() {
        let entries = vec![
            MetaEntryDto::new("payee", MetaValueDto::Text("Generic Grocer".to_owned())),
            MetaEntryDto::new("note", MetaValueDto::Text("weekly".to_owned())),
        ];
        let mut rows = rows_from_entries(&entries);
        assert!(remove_row(&mut rows, 0));
        assert!(!remove_row(&mut rows, 0), "the row is gone");
        assert_eq!(
            emit_rows(&rows),
            vec![MetaEntryDto::new(
                "note",
                MetaValueDto::Text("weekly".to_owned())
            )]
        );
    }

    #[test]
    fn an_empty_row_reports_itself_empty() {
        let mut rows = rows_from_entries(&seven_entries());
        let uid = push_blank_row(&mut rows, "AUD");
        let blank = rows.iter().find(|row| row.uid == uid).expect("pushed row");
        assert!(blank.is_empty());
        let loaded = rows.first().expect("a loaded row");
        assert!(!loaded.is_empty());
    }

    #[test]
    fn first_text_by_key_reaches_a_flagged_entry() {
        let entries = vec![
            MetaEntryDto::new("invoice", MetaValueDto::Number(Decimal::new(7, 0))),
            MetaEntryDto::flagged("payee", "Generic Grocer"),
            MetaEntryDto::new("payee", MetaValueDto::Text("Other Merchant".to_owned())),
        ];
        assert_eq!(
            first_text_by_key(&entries, "payee"),
            Some("Generic Grocer"),
            "a flagged entry is text-shaped, so it reads as what the user typed"
        );
    }

    #[test]
    fn first_text_by_key_skips_non_text_values() {
        let entries = vec![MetaEntryDto::new(
            "payee",
            MetaValueDto::Number(Decimal::new(7, 0)),
        )];
        assert_eq!(first_text_by_key(&entries, "payee"), None);
        assert_eq!(first_text_by_key(&entries, "absent"), None);
    }
}
