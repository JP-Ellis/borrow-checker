//! Checked changes to a transaction, and the transaction they leave.
//!
//! Everything here is pure: accounts, metadata values and lots are settled, and
//! tags stay as typed until [`Edit::apply`] is given their IDs.

use std::collections::HashSet;

use bc_api::PostingChanges;
use bc_models::MetaEntry;
use bc_models::MetaKey;
use bc_models::Metadata;
use bc_models::TagId;
use jiff::civil::Date;

use crate::commands::record::NewLeg;
use crate::typed::Tags;

/// Metadata and tag changes to one transaction or posting.
#[derive(Debug, Default)]
pub(super) struct Labels {
    /// Entries to write, typed, in order.
    pub entries: Vec<MetaEntry>,
    /// Keys to remove.
    pub cleared: Vec<MetaKey>,
    /// Tags to add, as typed.
    pub add_tags: Vec<String>,
    /// Tags to remove, as typed.
    pub remove_tags: Vec<String>,
}

impl Labels {
    /// Applies the metadata changes to `stored`.
    ///
    /// A written key keeps the position its first stored entry held, with every
    /// stored entry under it dropped and every new one inserted there. A key
    /// absent from `stored` appends. Everything else keeps its value and its
    /// position, because position is the display order.
    fn metadata(&self, stored: &Metadata) -> Metadata {
        let written: HashSet<&MetaKey> = self.entries.iter().map(MetaEntry::key).collect();
        let mut spliced: HashSet<&MetaKey> = HashSet::new();
        let mut out: Vec<MetaEntry> = Vec::new();
        for entry in stored.iter() {
            let key = entry.key();
            if self.cleared.contains(key) {
                continue;
            }
            if !written.contains(key) {
                out.push(entry.clone());
            } else if spliced.insert(key) {
                out.extend(self.entries.iter().filter(|e| e.key() == key).cloned());
            }
        }
        out.extend(
            self.entries
                .iter()
                .filter(|e| !spliced.contains(e.key()))
                .cloned(),
        );
        Metadata::new(out)
    }

    /// Applies the tag changes to `stored`.
    fn tag_ids(&self, stored: &[TagId], tags: &Tags) -> Vec<TagId> {
        retag(
            stored,
            &tags.ids(&self.add_tags),
            &tags.ids(&self.remove_tags),
        )
    }
}

/// Returns `stored` without `remove`, then each of `add` it does not hold.
fn retag(stored: &[TagId], add: &[TagId], remove: &[TagId]) -> Vec<TagId> {
    let mut out: Vec<TagId> = stored
        .iter()
        .filter(|tag| !remove.contains(tag))
        .cloned()
        .collect();
    for tag in add {
        if !out.contains(tag) {
            out.push(tag.clone());
        }
    }
    out
}

/// Returns the cost `changes` leave on a posting that held `stored`.
///
/// A new basis keeps the stored lot date and label unless `changes` name them
/// too, and a lot date or label alone keeps the stored basis.
///
/// # Arguments
///
/// * `stored` - The posting's cost before the change.
/// * `changes` - What changes.
///
/// # Returns
///
/// The cost, or `Err` when a lot date or label is given and the posting ends
/// with no cost to hold it.
pub(super) fn cost_after(
    stored: Option<&bc_models::Cost>,
    changes: &PostingChanges,
) -> Result<Option<bc_models::Cost>, LotWithoutCost> {
    let kept = match &changes.cost {
        None => stored.map(|cost| cost.basis().clone()),
        Some(basis) => basis.as_ref().map(Into::into),
    };
    let Some(basis) = kept else {
        return if changes.lot_date.is_some() || changes.lot_label.is_some() {
            Err(LotWithoutCost)
        } else {
            Ok(None)
        };
    };
    let date = changes
        .lot_date
        .or_else(|| stored.and_then(bc_models::Cost::date));
    let label = changes.lot_label.clone().or_else(|| {
        stored
            .and_then(bc_models::Cost::label)
            .map(ToOwned::to_owned)
    });
    Ok(Some(
        bc_models::Cost::builder()
            .basis(basis)
            .maybe_date(date)
            .maybe_label(label)
            .build(),
    ))
}

/// A lot date or label was given for a posting left without a cost.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct LotWithoutCost;

/// Checked changes to one stored posting.
#[derive(Debug)]
pub(super) struct PostingEdit {
    /// The changes as the client sent them, with each currency as registered.
    /// The amount, price and spread are read. The fields below settle the rest.
    pub changes: PostingChanges,
    /// The new account, or `None` to keep it.
    pub account: Option<bc_models::AccountId>,
    /// The cost the posting ends with, from [`cost_after`].
    pub cost: Option<bc_models::Cost>,
    /// Metadata and tag changes.
    pub labels: Labels,
}

impl PostingEdit {
    /// Applies the changes to `stored`, which keeps its ID and everything the
    /// changes do not name.
    fn apply(&self, stored: &bc_models::Posting, tags: &Tags) -> bc_models::Posting {
        let amount = match &self.changes.amount {
            None => stored.amount().cloned(),
            Some(amount) => Some(amount.into()),
        };
        let price = match &self.changes.price {
            None => stored.price().cloned(),
            Some(price) => price.as_ref().map(Into::into),
        };
        // Each stored half is kept on its own, so a half-open spread survives.
        let (spread_from, spread_until) = match self.changes.spread {
            None => (stored.spread_from(), stored.spread_until()),
            Some(None) => (None, None),
            Some(Some(spread)) => (Some(spread.from), Some(spread.until)),
        };
        bc_models::Posting::builder()
            .id(stored.id().clone())
            .account_id(
                self.account
                    .clone()
                    .unwrap_or_else(|| stored.account_id().clone()),
            )
            .maybe_amount(amount)
            .maybe_cost(self.cost.clone())
            .maybe_price(price)
            .metadata(self.labels.metadata(stored.metadata()))
            .tag_ids(self.labels.tag_ids(stored.tag_ids(), tags))
            .maybe_spread_from(spread_from)
            .maybe_spread_until(spread_until)
            .build()
    }
}

/// Every change one command makes, checked.
#[derive(Default)]
pub(super) struct Edit {
    /// The new date, or `None` to keep it.
    pub date: Option<Date>,
    /// The new description, or `None` to keep it.
    pub description: Option<String>,
    /// Metadata and tag changes to the transaction.
    pub labels: Labels,
    /// Postings to append, in order.
    pub add: Vec<NewLeg>,
    /// Stored postings to change, each named once.
    pub set: Vec<(bc_models::PostingId, PostingEdit)>,
    /// Stored postings to drop, none of them in `set`.
    pub remove: Vec<bc_models::PostingId>,
}

impl Edit {
    /// Returns every tag to add and every tag to remove, as typed.
    pub(super) fn tag_texts(&self) -> (Vec<&str>, Vec<&str>) {
        let owners = || {
            core::iter::once(&self.labels).chain(self.set.iter().map(|(_, change)| &change.labels))
        };
        let added = owners()
            .flat_map(|labels| &labels.add_tags)
            .chain(self.add.iter().flat_map(NewLeg::tag_texts))
            .map(String::as_str)
            .collect();
        let removed = owners()
            .flat_map(|labels| &labels.remove_tags)
            .map(String::as_str)
            .collect();
        (added, removed)
    }

    /// Applies the changes to `current`, keeping every posting they do not
    /// name.
    ///
    /// # Arguments
    ///
    /// * `current` - The transaction as stored.
    /// * `tags` - The IDs of the tags [`Self::tag_texts`] lists.
    ///
    /// # Returns
    ///
    /// The transaction to write.
    pub(super) fn apply(
        &self,
        current: &bc_models::Transaction,
        tags: &Tags,
    ) -> bc_models::Transaction {
        let mut postings: Vec<bc_models::Posting> = current
            .postings()
            .iter()
            .filter(|p| !self.remove.contains(p.id()))
            .map(|p| {
                self.set
                    .iter()
                    .find(|(id, _)| id == p.id())
                    .map_or_else(|| p.clone(), |(_, change)| change.apply(p, tags))
            })
            .collect();
        postings.extend(self.add.iter().map(|leg| leg.build(tags)));
        bc_models::Transaction::builder()
            .id(current.id().clone())
            .date(self.date.unwrap_or_else(|| current.date()))
            .description(
                self.description
                    .clone()
                    .unwrap_or_else(|| current.description().to_owned()),
            )
            .metadata(self.labels.metadata(current.metadata()))
            .postings(postings)
            .tag_ids(self.labels.tag_ids(current.tag_ids(), tags))
            .reconciliation(current.reconciliation())
            .created_at(*current.created_at())
            .build()
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_api::PostingChanges;
    use bc_models::Cost;
    use bc_models::MetaEntry;
    use bc_models::MetaKey;
    use bc_models::MetaValue;
    use bc_models::Metadata;
    use bc_models::Posting;
    use bc_models::PostingId;
    use bc_models::Quote;
    use bc_models::TagId;
    use bc_models::Transaction;
    use jiff::civil::Date;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;

    use super::Edit;
    use super::Labels;
    use super::LotWithoutCost;
    use super::PostingEdit;
    use super::cost_after;
    use super::retag;
    use crate::typed::Tags;

    fn aud(value: Decimal) -> bc_models::Amount {
        bc_models::Amount::new(value, bc_models::CommodityCode::new("AUD"))
    }

    fn key(name: &str) -> MetaKey {
        MetaKey::new(name).expect("valid key")
    }

    /// Builds text entries from `key=value` pairs, in order.
    fn entries(pairs: &[(&str, &str)]) -> Vec<MetaEntry> {
        pairs
            .iter()
            .map(|&(name, value)| MetaEntry::new(key(name), MetaValue::Text(value.to_owned())))
            .collect()
    }

    /// A cost of `basis` AUD a unit, with a lot date and label.
    fn lot(basis: Decimal, on: Date, label: &str) -> Cost {
        Cost::builder()
            .basis(Quote::PerUnit(aud(basis)))
            .date(on)
            .label(label)
            .build()
    }

    /// A posting that fills every field.
    fn stored() -> Posting {
        Posting::builder()
            .id(PostingId::new())
            .account_id(bc_models::AccountId::new())
            .amount(aud(dec!(50)))
            .cost(lot(dec!(1), date(2026, 1, 1), "lot-a"))
            .price(Quote::PerUnit(aud(dec!(2))))
            .metadata(Metadata::new(entries(&[("note", "a")])))
            .tag_ids(vec![TagId::new()])
            .spread_from(date(2026, 1, 1))
            .spread_until(date(2026, 1, 31))
            .build()
    }

    /// Checks `changes` against `posting`, which they leave on its account.
    fn change(posting: &Posting, changes: PostingChanges) -> PostingEdit {
        PostingEdit {
            account: None,
            cost: cost_after(posting.cost(), &changes).expect("a lot with its cost"),
            labels: Labels::default(),
            changes,
        }
    }

    /// Changes only the amount, to 45 AUD.
    fn amount_only() -> PostingChanges {
        PostingChanges::builder()
            .amount(bc_api::Amount::new(dec!(45), "AUD"))
            .build()
    }

    #[test]
    fn a_change_keeps_what_it_does_not_name() {
        let before = stored();
        let after = change(&before, amount_only()).apply(&before, &Tags::default());
        assert_eq!(after.id(), before.id());
        assert_eq!(after.account_id(), before.account_id());
        assert_eq!(after.amount(), Some(&aud(dec!(45))));
        assert_eq!(after.cost(), before.cost());
        assert_eq!(after.price(), before.price());
        assert_eq!(after.tag_ids(), before.tag_ids());
        assert_eq!(after.spread_from(), before.spread_from());
        assert_eq!(after.spread_until(), before.spread_until());
        assert_eq!(after.metadata(), before.metadata());
    }

    #[test]
    fn a_change_keeps_a_half_open_spread() {
        let before = Posting::builder()
            .id(PostingId::new())
            .account_id(bc_models::AccountId::new())
            .amount(aud(dec!(50)))
            .spread_from(date(2026, 1, 1))
            .build();
        let after = change(&before, amount_only()).apply(&before, &Tags::default());
        assert_eq!(after.spread_from(), Some(date(2026, 1, 1)));
        assert_eq!(after.spread_until(), None);
    }

    #[test]
    fn null_clears_the_price_cost_and_spread() {
        let before = stored();
        let changes = PostingChanges::builder()
            .price(None)
            .cost(None)
            .spread(None)
            .build();
        let after = change(&before, changes).apply(&before, &Tags::default());
        assert_eq!(after.price(), None);
        assert_eq!(after.cost(), None);
        assert_eq!((after.spread_from(), after.spread_until()), (None, None));
    }

    #[rstest]
    #[case::nothing_named(
        PostingChanges::default(),
        Ok(Some(lot(dec!(1), date(2026, 1, 1), "lot-a")))
    )]
    #[case::a_basis_keeps_the_lot(
        PostingChanges::builder()
            .cost(Some(bc_api::Quote::PerUnit(bc_api::Amount::new(dec!(2), "AUD"))))
            .build(),
        Ok(Some(lot(dec!(2), date(2026, 1, 1), "lot-a")))
    )]
    #[case::a_lot_date_keeps_the_basis_and_label(
        PostingChanges::builder().lot_date(date(2026, 2, 2)).build(),
        Ok(Some(lot(dec!(1), date(2026, 2, 2), "lot-a")))
    )]
    #[case::a_label_keeps_the_basis_and_date(
        PostingChanges::builder().lot_label("lot-b").build(),
        Ok(Some(lot(dec!(1), date(2026, 1, 1), "lot-b")))
    )]
    #[case::a_label_on_a_cleared_cost(
        PostingChanges::builder().cost(None).lot_label("lot-b").build(),
        Err(LotWithoutCost)
    )]
    fn a_stored_cost_after_a_change(
        #[case] changes: PostingChanges,
        #[case] expected: Result<Option<Cost>, LotWithoutCost>,
    ) {
        let before = lot(dec!(1), date(2026, 1, 1), "lot-a");
        assert_eq!(cost_after(Some(&before), &changes), expected);
    }

    #[test]
    fn an_edit_keeps_postings_no_step_names_and_appends_new_state_in_place() {
        let (first, second, third) = (stored(), stored(), stored());
        let current = Transaction::builder()
            .id(bc_models::TransactionId::new())
            .date(date(2026, 3, 1))
            .description("Grocery shopping")
            .postings(vec![first.clone(), second.clone(), third.clone()])
            .metadata(Metadata::new(entries(&[("note", "a")])))
            .tag_ids(vec![TagId::new()])
            .reconciliation(bc_models::Reconciliation::Reconciled)
            .created_at(jiff::Timestamp::UNIX_EPOCH)
            .build();
        let edit = Edit {
            set: vec![(third.id().clone(), change(&third, amount_only()))],
            remove: vec![first.id().clone()],
            ..Edit::default()
        };

        let updated = edit.apply(&current, &Tags::default());

        let [kept, changed] = updated.postings() else {
            panic!("two postings expected");
        };
        assert_eq!(kept, &second);
        assert_eq!(changed.id(), third.id());
        assert_eq!(changed.amount(), Some(&aud(dec!(45))));
        assert_eq!(
            (updated.id(), updated.date(), updated.description()),
            (current.id(), current.date(), current.description())
        );
        assert_eq!(updated.metadata(), current.metadata());
        assert_eq!(updated.tag_ids(), current.tag_ids());
        assert_eq!(updated.reconciliation(), current.reconciliation());
    }

    #[test]
    fn retag_adds_once_and_removes_only_what_it_names() {
        let a = TagId::new();
        let b = TagId::new();
        let c = TagId::new();
        assert_eq!(
            retag(&[a.clone(), b.clone()], &[a.clone(), c.clone()], &[b]),
            vec![a, c]
        );
    }

    #[rstest]
    #[case::a_replaced_key_keeps_its_place(
        &[("payee", "Grocer"), ("note", "shop")], &[("payee", "Other")], &[],
        &["payee=Other", "note=shop"]
    )]
    #[case::a_repeated_key_splices_at_its_first_place(
        &[("note", "first"), ("payee", "Grocer"), ("note", "second")],
        &[("note", "only"), ("note", "also")], &[],
        &["note=only", "note=also", "payee=Grocer"]
    )]
    #[case::a_new_key_appends_in_order(
        &[("payee", "Grocer")], &[("invoice", "1502"), ("due", "soon")], &[],
        &["payee=Grocer", "invoice=1502", "due=soon"]
    )]
    #[case::a_cleared_key_loses_every_entry(
        &[("note", "first"), ("payee", "Grocer"), ("note", "second")], &[], &["note"],
        &["payee=Grocer"]
    )]
    #[case::a_clear_and_a_replacement_apply_together(
        &[("note", "shop"), ("payee", "Grocer"), ("due", "soon")],
        &[("payee", "Other")], &["note"],
        &["payee=Other", "due=soon"]
    )]
    #[case::nothing_named(
        &[("payee", "Grocer"), ("note", "shop")], &[], &[],
        &["payee=Grocer", "note=shop"]
    )]
    fn metadata_after_a_change(
        #[case] before: &[(&str, &str)],
        #[case] written: &[(&str, &str)],
        #[case] cleared: &[&str],
        #[case] expected: &[&str],
    ) {
        let labels = Labels {
            entries: entries(written),
            cleared: cleared.iter().map(|name| key(name)).collect(),
            ..Labels::default()
        };
        let after = labels.metadata(&Metadata::new(entries(before)));
        let pairs: Vec<String> = after
            .iter()
            .map(|e| format!("{}={}", e.key(), e.value().canonical()))
            .collect();
        assert_eq!(pairs, expected);
    }
}
