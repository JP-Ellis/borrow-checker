//! Transaction, posting and cost domain types.

use jiff::Timestamp;
use jiff::civil::Date;

use crate::TagId;
use crate::metadata::Metadata;
use crate::money::Amount;
use crate::money::AmountError;
use crate::quote::Quote;
use crate::quote::weight_of;

crate::define_id!(TransactionId, "transaction");
crate::define_id!(PostingId, "posting");

/// Reconciliation state of a transaction: whether it has been confirmed
/// against an authoritative external source (bank/credit-card statement).
///
/// Re-exported from the crate root as [`crate::Reconciliation`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
#[serde(rename_all = "snake_case")]
pub enum Reconciliation {
    /// Not confirmed against any statement (default).
    Unreconciled,
    /// Flagged for attention — something needs review.
    Flagged,
    /// Confirmed against the bank/credit-card statement.
    Reconciled,
}

/// Cost basis for a posting: what the leg was acquired for, as a lot.
///
/// Beancount's `{105 AUD}` (per unit) or `{{210 AUD}}` (total), with the
/// optional lot date and label. A leg with a cost weighs at cost for
/// balancing (see [`crate::weight_of`]). Nothing reads the lot back as
/// inventory yet; lot booking is a separate feature.
///
/// # Example
///
/// ```
/// use bc_models::{Cost, Amount, CommodityCode, Quote};
/// use rust_decimal::Decimal;
///
/// let cost = Cost::builder()
///     .basis(Quote::PerUnit(Amount::new(Decimal::from(105), CommodityCode::new("AUD"))))
///     .build();
///
/// assert_eq!(cost.basis().amount().value(), Decimal::from(105));
/// assert!(cost.date().is_none());
/// ```
// NOTE: the field docstrings propagate to the setter methods on the builder, so
// keep them accurate and self-contained.
#[derive(bon::Builder, Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct Cost {
    /// The acquisition cost in the commodity given up, per unit of the
    /// posting's amount or in total, kept in the form the source stated it.
    basis: Quote,

    /// Calendar date assigned to this lot for `FIFO`/`LIFO` inventory tracking.
    /// `None` if lot dating is not required for this position.
    date: Option<Date>,

    /// Human-assigned label for manual lot identification (e.g. `"lot-2024-01"`).
    /// `None` if the lot has not been labelled.
    #[builder(into)]
    label: Option<String>,
}

impl Cost {
    /// Returns the cost basis, per unit or in total.
    #[inline]
    #[must_use = "returns the cost basis, per unit or in total"]
    pub fn basis(&self) -> &Quote {
        &self.basis
    }

    /// Returns the lot date, if any.
    #[inline]
    #[must_use = "returns the lot date, if any, and changes nothing"]
    pub fn date(&self) -> Option<Date> {
        self.date
    }

    /// Returns the lot label, if any.
    #[inline]
    #[must_use = "returns the lot label, if any, and changes nothing"]
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }
}

/// A single leg of a double-entry transaction.
///
/// # Example
///
/// ```
/// use bc_models::{Posting, PostingId, AccountId, Amount, CommodityCode};
/// use rust_decimal::Decimal;
///
/// let posting = Posting::builder()
///     .id(PostingId::new())
///     .account_id(AccountId::new())
///     .amount(Amount::new(Decimal::from(100), CommodityCode::new("AUD")))
///     .build();
///
/// assert_eq!(posting.amount().expect("amount set").commodity().to_string(), "AUD");
/// assert!(posting.cost().is_none());
/// ```
// NOTE: the field docstrings propagate to the setter methods on the builder, so
// keep them accurate and self-contained.
#[derive(bon::Builder, Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct Posting {
    /// Stable, opaque identifier for this posting. Assigned by `bc-core` when the
    /// parent transaction is persisted; do not generate outside the persistence layer.
    id: PostingId,

    /// The account this posting credits or debits.
    account_id: crate::AccountId,

    /// Monetary amount of this leg. Positive values are debits; negative values are credits.
    /// `None` means the amount is *elided*: its value is the residual that makes the
    /// transaction balance, computed by `bc-core` (Task 7). At most one posting per
    /// commodity may be elided in a given transaction.
    amount: Option<Amount>,

    /// Price annotation: what one unit (`@ 332 AUD`) or the whole leg
    /// (`@@ 6.37 AUD`) was exchanged for. Used for balancing when no cost is
    /// set; never booked as inventory. `None` for an unpriced leg.
    price: Option<Quote>,

    /// Cost basis, if the leg acquired a lot: Beancount's `{105 AUD}` /
    /// `{{210 AUD}}`. A leg with a cost weighs at cost for balancing.
    cost: Option<Cost>,

    /// Free-form typed key-value metadata for this posting leg, in display
    /// order. Repeated keys are permitted. Defaults to empty.
    #[builder(default)]
    metadata: Metadata,

    /// Tags applied specifically to this posting leg, in addition to any
    /// transaction-level tags. Defaults to empty.
    #[builder(default)]
    tag_ids: Vec<TagId>,

    /// Date from which this posting's amount is accrued (inclusive).
    ///
    /// When set alongside [`Posting::spread_until`], the budget engine counts
    /// only the proportional daily share of this amount for each display period.
    spread_from: Option<Date>,

    /// Date until which this posting's amount is accrued (inclusive, the last day of the spread).
    spread_until: Option<Date>,
}

impl Posting {
    /// Returns the posting ID.
    #[inline]
    #[must_use = "returns the posting's ID and changes nothing"]
    pub fn id(&self) -> &PostingId {
        &self.id
    }

    /// Returns the account ID.
    #[inline]
    #[must_use = "returns the ID of the account this posting is against"]
    pub fn account_id(&self) -> &crate::AccountId {
        &self.account_id
    }

    /// Returns the posting amount, or `None` when this leg is elided
    /// (its amount is the residual that balances the transaction).
    #[must_use = "returns the posting amount, or `None` if the leg is elided"]
    #[inline]
    pub fn amount(&self) -> Option<&Amount> {
        self.amount.as_ref()
    }

    /// Returns the cost basis, if any.
    #[inline]
    #[must_use = "returns the posting's cost basis, if any"]
    pub fn cost(&self) -> Option<&Cost> {
        self.cost.as_ref()
    }

    /// Returns the price annotation, if any.
    #[inline]
    #[must_use = "returns the posting's price annotation, if any"]
    pub fn price(&self) -> Option<&Quote> {
        self.price.as_ref()
    }

    /// Returns the amount this leg contributes to balancing.
    ///
    /// Beancount's rule, via [`weight_of`]: at cost if a cost is set, else
    /// at price if a price is set, else the amount itself. `None` when the
    /// amount is elided.
    ///
    /// # Errors
    ///
    /// Returns [`AmountError::Overflow`] if a per-unit product overflows.
    pub fn weight(&self) -> Result<Option<Amount>, AmountError> {
        self.amount()
            .map(|amount| weight_of(amount, self.cost(), self.price()))
            .transpose()
    }

    /// Returns this posting's metadata entries.
    #[inline]
    #[must_use = "returns the posting's metadata and changes nothing"]
    pub fn metadata(&self) -> &Metadata {
        &self.metadata
    }

    /// Returns the posting-level tag IDs.
    #[inline]
    #[must_use = "returns only the tags set on the posting itself"]
    pub fn tag_ids(&self) -> &[TagId] {
        &self.tag_ids
    }

    /// Returns the accrual spread start date, if set.
    #[inline]
    #[must_use = "returns the start of the accrual spread, if set"]
    pub fn spread_from(&self) -> Option<Date> {
        self.spread_from
    }

    /// Returns the accrual spread end date (inclusive, the last day of the spread), if set.
    #[inline]
    #[must_use = "returns the inclusive end of the accrual spread, if set"]
    pub fn spread_until(&self) -> Option<Date> {
        self.spread_until
    }
}

/// A double-entry accounting transaction.
///
/// All postings' weights should sum to zero per commodity; `bc-core` warns
/// on a write that does not (see [`Self::balanced`]).
///
/// # Builder design — `id` and `created_at` are required
///
/// Unlike [`crate::Tag`], [`crate::Account`], and [`crate::Commodity`],
/// `Transaction` and [`Posting`] do **not** use `#[builder(default)]`
/// on `id` or `created_at`. The reason is stability: transaction IDs must survive
/// event-sourcing replay (re-processing the same import batch must produce the
/// same IDs), so callers are required to supply a deterministic or pre-allocated
/// ID rather than letting the model generate a fresh random one. `created_at` is
/// similarly explicit so that import replays can preserve the original timestamp.
///
/// # Example
///
/// ```
/// use bc_models::{Transaction, TransactionId, Reconciliation};
/// use jiff::{civil::date, Timestamp};
///
/// let tx = Transaction::builder()
///     .id(TransactionId::new())
///     .date(date(2026, 1, 15))
///     .description("Groceries")
///     .reconciliation(Reconciliation::Reconciled)
///     .created_at(Timestamp::now())
///     .build();
///
/// assert_eq!(tx.description(), "Groceries");
/// assert!(tx.postings().is_empty());
/// ```
// NOTE: the field docstrings propagate to the setter methods on the builder, so
// keep them accurate and self-contained.
#[derive(bon::Builder, Debug, Clone, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct Transaction {
    /// Stable, opaque identifier for this transaction. Assigned by `bc-core` on
    /// persistence; do not generate outside the persistence layer.
    id: TransactionId,

    /// Calendar date on which the transaction occurred (no time-of-day component).
    /// This is the *value date*, not the date the record was created in the system.
    date: Date,

    /// Description of this transaction as it appeared at its source: the
    /// imported statement narration, or the text a user typed when entering it
    /// by hand.
    ///
    /// Always present, never edited after creation, and part of the
    /// deduplication key — importers rely on it to recognise a transaction they
    /// have already seen. User annotation belongs in [`Self::metadata`].
    #[builder(into)]
    description: String,

    /// All posting legs of this transaction. Their weights should sum to zero
    /// per commodity — `bc-core` warns on a write that does not. Defaults to
    /// empty.
    #[builder(default)]
    postings: Vec<Posting>,

    /// Reconciliation state of this transaction: whether it has been confirmed
    /// against an authoritative external source (bank/credit-card statement).
    reconciliation: Reconciliation,

    /// Tags applied at the transaction level, shared across all posting legs.
    /// Defaults to empty.
    #[builder(default)]
    tag_ids: Vec<TagId>,

    /// Free-form typed key-value metadata for this transaction, in display
    /// order. Repeated keys are permitted. Defaults to empty.
    #[builder(default)]
    metadata: Metadata,

    /// Timestamp recorded when this transaction was first persisted. Callers
    /// constructing a new transaction should pass [`jiff::Timestamp::now()`].
    created_at: Timestamp,

    /// The transaction this one reverses, when it is a reversal. `None` for an
    /// ordinary transaction.
    reverses: Option<TransactionId>,
}

impl Transaction {
    /// Returns the transaction ID.
    #[inline]
    #[must_use = "returns the transaction's ID and changes nothing"]
    pub fn id(&self) -> &TransactionId {
        &self.id
    }

    /// Returns the transaction date.
    #[inline]
    #[must_use = "returns the transaction's date and changes nothing"]
    pub fn date(&self) -> Date {
        self.date
    }

    /// Returns the description.
    #[inline]
    #[must_use = "returns the transaction's description and changes nothing"]
    pub fn description(&self) -> &str {
        &self.description
    }

    /// Returns this transaction's metadata entries.
    #[inline]
    #[must_use = "returns the transaction's own metadata and changes nothing"]
    pub fn metadata(&self) -> &Metadata {
        &self.metadata
    }

    /// Returns the postings.
    #[inline]
    #[must_use = "returns the transaction's postings and changes nothing"]
    pub fn postings(&self) -> &[Posting] {
        &self.postings
    }

    /// Returns the reconciliation state.
    #[inline]
    #[must_use = "returns the reconciliation state without reconciling anything"]
    pub fn reconciliation(&self) -> Reconciliation {
        self.reconciliation
    }

    /// Returns the transaction-level tag IDs.
    #[inline]
    #[must_use = "returns only the transaction-level tag IDs"]
    pub fn tag_ids(&self) -> &[TagId] {
        &self.tag_ids
    }

    /// Returns the ID of the transaction this one reverses, if it is a reversal.
    #[inline]
    #[must_use = "returns the ID of the reversed transaction, if a reversal"]
    pub fn reverses(&self) -> Option<&TransactionId> {
        self.reverses.as_ref()
    }

    /// Returns the creation timestamp.
    #[inline]
    #[must_use = "returns when the transaction was created and changes nothing"]
    pub fn created_at(&self) -> &Timestamp {
        &self.created_at
    }

    /// Returns the effective tags for `posting`: the transaction's tags followed
    /// by any posting-only tags, de-duplicated, preserving first-seen order.
    #[must_use = "returns the merged transaction and posting tags as a new `Vec`"]
    pub fn effective_tag_ids(&self, posting: &Posting) -> Vec<TagId> {
        let mut out: Vec<TagId> = self.tag_ids.clone();
        for t in posting.tag_ids() {
            if !out.contains(t) {
                out.push(t.clone());
            }
        }
        out
    }

    /// Returns the number of postings whose amount is elided (`None`).
    #[must_use = "returns how many postings have no amount"]
    #[inline]
    pub fn elided_count(&self) -> usize {
        self.postings
            .iter()
            .filter(|p| p.amount().is_none())
            .count()
    }

    /// Returns `true` if the transaction balances to zero per commodity *by
    /// weight* (see [`Posting::weight`]) once a single elided leg (if any) is
    /// resolved to the residual. Two or more elided legs are ambiguous and
    /// never balance. A transaction with no concrete (non-elided) legs never
    /// balances — a lone elided posting has nothing to balance against. A
    /// posting whose weight, or a commodity whose running total, overflows
    /// [`rust_decimal::Decimal`]'s range also never balances.
    #[must_use = "returns whether the postings balance; it does not alter them"]
    pub fn balanced(&self) -> bool {
        if self.elided_count() > 1 {
            return false;
        }
        let mut balances = crate::Balances::new();
        let mut concrete = 0_usize;
        for p in &self.postings {
            let Ok(weight) = p.weight() else {
                return false;
            };
            if let Some(w) = weight {
                concrete = concrete.saturating_add(1);
                if balances.try_add(&w).is_err() {
                    return false;
                }
            }
        }
        // A transaction needs at least one concrete leg to be meaningful.
        if concrete == 0 {
            return false;
        }
        // With exactly one elided leg, it absorbs the residual → balanced iff a
        // single commodity remains (the elided leg's commodity is unknown but
        // assumed to match). With zero elided legs, balanced iff empty.
        if self.elided_count() == 1 {
            balances.len() <= 1
        } else {
            balances.is_empty()
        }
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;

    use super::*;
    use crate::AccountId;
    use crate::Quote;
    use crate::TagId;
    use crate::metadata::MetaEntry;
    use crate::metadata::MetaKey;
    use crate::metadata::MetaValue;
    use crate::money::Amount;
    use crate::money::CommodityCode;

    // --- TransactionId ---

    #[test]
    fn transaction_id_has_correct_prefix() {
        let id = TransactionId::new();
        assert!(id.to_string().starts_with("transaction_"));
    }

    #[test]
    fn transaction_id_round_trips_through_string() {
        let id = TransactionId::new();
        let s = id.to_string();
        let parsed: TransactionId = s.parse().expect("parse should succeed");
        assert_eq!(id, parsed);
    }

    #[test]
    fn transaction_id_serializes_to_bare_string() {
        let id = TransactionId::new();
        let json = serde_json::to_string(&id).expect("serialize should succeed");
        assert!(json.starts_with('"'));
        assert!(!json.contains('{'));
    }

    // --- PostingId ---

    #[test]
    fn posting_id_has_correct_prefix() {
        let id = PostingId::new();
        assert!(id.to_string().starts_with("posting_"));
    }

    #[test]
    fn posting_id_round_trips_through_string() {
        let id = PostingId::new();
        let s = id.to_string();
        let parsed: PostingId = s.parse().expect("parse should succeed");
        assert_eq!(id, parsed);
    }

    #[test]
    fn posting_id_serializes_to_bare_string() {
        let id = PostingId::new();
        let json = serde_json::to_string(&id).expect("serialize should succeed");
        assert!(json.starts_with('"'));
        assert!(!json.contains('{'));
    }

    #[test]
    fn reconciliation_variants_exist() {
        _ = (
            Reconciliation::Unreconciled,
            Reconciliation::Flagged,
            Reconciliation::Reconciled,
        );
    }

    #[test]
    fn reconciliation_default_builds() {
        let tx = Transaction::builder()
            .id(TransactionId::new())
            .date(date(2026, 1, 1))
            .description("t")
            .reconciliation(Reconciliation::Flagged)
            .created_at(Timestamp::now())
            .build();
        assert_eq!(tx.reconciliation(), Reconciliation::Flagged);
    }

    #[test]
    fn posting_stores_amount() {
        let posting = Posting::builder()
            .id(PostingId::new())
            .account_id(crate::AccountId::new())
            .amount(Amount::new(dec!(100.00), CommodityCode::new("AUD")))
            .build();
        assert_eq!(
            posting
                .amount()
                .expect("amount should be set")
                .commodity()
                .to_string(),
            "AUD"
        );
    }

    #[test]
    fn posting_builder_works() {
        let p = Posting::builder()
            .id(PostingId::new())
            .account_id(crate::AccountId::new())
            .amount(Amount::new(dec!(100), CommodityCode::new("AUD")))
            .build();
        assert!(p.cost().is_none());
        assert_eq!(p.tag_ids(), []);
    }

    #[test]
    fn cost_keeps_the_stated_form() {
        let per_unit = Cost::builder()
            .basis(Quote::PerUnit(Amount::new(
                dec!(105),
                CommodityCode::new("AUD"),
            )))
            .build();
        assert!(!per_unit.basis().is_total());
        assert_eq!(per_unit.basis().amount().value(), dec!(105));

        let total = Cost::builder()
            .basis(Quote::Total(Amount::new(
                dec!(210),
                CommodityCode::new("AUD"),
            )))
            .label("lot-a")
            .build();
        assert!(total.basis().is_total());
        assert_eq!(total.label(), Some("lot-a"));
    }

    #[test]
    fn transaction_has_tag_ids() {
        let tx = Transaction::builder()
            .id(TransactionId::new())
            .date(date(2026, 1, 1))
            .description("Test")
            .reconciliation(Reconciliation::Reconciled)
            .created_at(Timestamp::now())
            .build();
        assert_eq!(tx.tag_ids(), []);
    }

    #[test]
    fn posting_with_spread_roundtrips_serde() {
        let posting = Posting::builder()
            .id(PostingId::new())
            .account_id(crate::AccountId::new())
            .amount(Amount::new(
                Decimal::new(5000, 2),
                CommodityCode::new("AUD"),
            ))
            .spread_from(date(2026, 9, 1))
            .spread_until(date(2027, 3, 12))
            .build();
        assert_eq!(posting.spread_from(), Some(date(2026, 9, 1)));
        assert_eq!(posting.spread_until(), Some(date(2027, 3, 12)));
        let json = serde_json::to_string(&posting).expect("ser");
        let back: Posting = serde_json::from_str(&json).expect("de");
        assert_eq!(posting, back);
    }

    #[test]
    fn posting_without_spread_has_none_fields() {
        let posting = Posting::builder()
            .id(PostingId::new())
            .account_id(crate::AccountId::new())
            .amount(Amount::new(dec!(50.00), CommodityCode::new("AUD")))
            .build();
        assert!(posting.spread_from().is_none());
        assert!(posting.spread_until().is_none());
    }

    #[test]
    fn elided_posting_has_no_amount() {
        let p = Posting::builder()
            .id(PostingId::new())
            .account_id(crate::AccountId::new())
            .maybe_amount(None)
            .build();
        assert!(p.amount().is_none());
    }

    fn make_posting(
        account_id: crate::AccountId,
        value: rust_decimal::Decimal,
        commodity: &str,
    ) -> Posting {
        Posting::builder()
            .id(PostingId::new())
            .account_id(account_id)
            .amount(Amount::new(value, CommodityCode::new(commodity)))
            .build()
    }

    fn make_elided_posting(account_id: crate::AccountId) -> Posting {
        Posting::builder()
            .id(PostingId::new())
            .account_id(account_id)
            .maybe_amount(None)
            .build()
    }

    fn balanced_fixture() -> Transaction {
        Transaction::builder()
            .id(TransactionId::new())
            .date(date(2026, 1, 15))
            .description("Balanced")
            .reconciliation(Reconciliation::Unreconciled)
            .created_at(Timestamp::now())
            .postings(vec![
                make_posting(crate::AccountId::new(), dec!(100), "AUD"),
                make_posting(crate::AccountId::new(), dec!(-100), "AUD"),
            ])
            .build()
    }

    fn one_elided_fixture() -> Transaction {
        Transaction::builder()
            .id(TransactionId::new())
            .date(date(2026, 1, 15))
            .description("One elided")
            .reconciliation(Reconciliation::Unreconciled)
            .created_at(Timestamp::now())
            .postings(vec![
                make_posting(crate::AccountId::new(), dec!(-100), "AUD"),
                make_elided_posting(crate::AccountId::new()),
            ])
            .build()
    }

    fn two_elided_fixture() -> Transaction {
        Transaction::builder()
            .id(TransactionId::new())
            .date(date(2026, 1, 15))
            .description("Two elided")
            .reconciliation(Reconciliation::Unreconciled)
            .created_at(Timestamp::now())
            .postings(vec![
                make_elided_posting(crate::AccountId::new()),
                make_elided_posting(crate::AccountId::new()),
            ])
            .build()
    }

    fn one_sided_fixture() -> Transaction {
        Transaction::builder()
            .id(TransactionId::new())
            .date(date(2026, 1, 15))
            .description("One sided")
            .reconciliation(Reconciliation::Unreconciled)
            .created_at(Timestamp::now())
            .postings(vec![make_posting(
                crate::AccountId::new(),
                dec!(-39),
                "AUD",
            )])
            .build()
    }

    fn lone_elided_fixture() -> Transaction {
        Transaction::builder()
            .id(TransactionId::new())
            .date(date(2026, 1, 15))
            .description("Lone elided")
            .reconciliation(Reconciliation::Unreconciled)
            .created_at(Timestamp::now())
            .postings(vec![make_elided_posting(crate::AccountId::new())])
            .build()
    }

    #[test]
    fn balanced_true_when_sums_zero() {
        let tx = balanced_fixture();
        assert!(tx.balanced());
        assert_eq!(tx.elided_count(), 0);
    }

    #[test]
    fn balanced_true_with_single_elided_leg() {
        let tx = one_elided_fixture();
        assert_eq!(tx.elided_count(), 1);
        assert!(tx.balanced());
    }

    #[test]
    fn unbalanced_when_two_elided() {
        let tx = two_elided_fixture();
        assert_eq!(tx.elided_count(), 2);
        assert!(!tx.balanced());
    }

    #[test]
    fn unbalanced_one_sided_no_elision() {
        let tx = one_sided_fixture();
        assert!(!tx.balanced());
    }

    #[test]
    fn lone_elided_posting_not_balanced() {
        let tx = lone_elided_fixture();
        assert_eq!(tx.elided_count(), 1);
        assert!(!tx.balanced());
    }

    #[test]
    fn effective_tags_union_dedupes() {
        let shared = TagId::new();
        let only_posting = TagId::new();
        let p = Posting::builder()
            .id(PostingId::new())
            .account_id(crate::AccountId::new())
            .amount(Amount::new(dec!(1), CommodityCode::new("AUD")))
            .tag_ids(vec![shared.clone(), only_posting.clone()])
            .build();
        let tx = Transaction::builder()
            .id(TransactionId::new())
            .date(date(2026, 1, 1))
            .description("d")
            .postings(vec![p.clone()])
            .tag_ids(vec![shared.clone()])
            .reconciliation(Reconciliation::Unreconciled)
            .created_at(Timestamp::now())
            .build();
        assert_eq!(tx.effective_tag_ids(&p), vec![shared, only_posting]);
    }

    fn meta(name: &str, text: &str) -> MetaEntry {
        MetaEntry::new(
            MetaKey::new(name).expect("key should be valid"),
            MetaValue::Text(text.to_owned()),
        )
    }

    #[test]
    fn transaction_metadata_defaults_to_empty() {
        let tx = Transaction::builder()
            .id(TransactionId::new())
            .date(date(2026, 1, 15))
            .description("Groceries")
            .reconciliation(Reconciliation::Unreconciled)
            .created_at(Timestamp::now())
            .build();
        assert!(tx.metadata().is_empty());
    }

    #[test]
    fn transaction_metadata_preserves_order_through_serde() {
        let tx = Transaction::builder()
            .id(TransactionId::new())
            .date(date(2026, 1, 15))
            .description("Groceries")
            .reconciliation(Reconciliation::Unreconciled)
            .created_at(Timestamp::now())
            .metadata(Metadata::new(vec![
                meta("payee", "Generic Grocer"),
                meta("note", "weekly shop"),
                meta("note", "paid in cash"),
            ]))
            .build();

        let json = serde_json::to_string(&tx).expect("serialize should succeed");
        let back: Transaction = serde_json::from_str(&json).expect("deserialize should succeed");

        let keys: Vec<&str> = back.metadata().iter().map(|e| e.key().as_str()).collect();
        assert_eq!(keys, vec!["payee", "note", "note"]);
        assert_eq!(
            back.metadata()
                .get_first_text(&MetaKey::new("payee").expect("key should be valid")),
            Some("Generic Grocer")
        );
    }

    #[test]
    fn posting_metadata_defaults_to_empty() {
        let posting = Posting::builder()
            .id(PostingId::new())
            .account_id(crate::AccountId::new())
            .amount(Amount::new(dec!(100), CommodityCode::new("AUD")))
            .build();
        assert!(posting.metadata().is_empty());
    }

    #[test]
    fn posting_with_metadata_cost_and_tag_ids_round_trips() {
        let tag_id = TagId::new();
        let cost_basis = Cost::builder()
            .basis(Quote::Total(Amount::new(
                dec!(500),
                CommodityCode::new("USD"),
            )))
            .build();
        let posting = Posting::builder()
            .id(PostingId::new())
            .account_id(crate::AccountId::new())
            .amount(Amount::new(dec!(10), CommodityCode::new("AAPL")))
            .metadata(Metadata::new(vec![meta("note", "lot purchase memo")]))
            .cost(cost_basis)
            .tag_ids(vec![tag_id.clone()])
            .build();

        assert_eq!(
            posting
                .metadata()
                .get_first_text(&MetaKey::new("note").expect("key should be valid")),
            Some("lot purchase memo")
        );
        let cost = posting.cost().expect("cost should be set");
        assert_eq!(cost.basis().amount().value(), dec!(500));
        assert_eq!(cost.basis().amount().commodity().to_string(), "USD");
        assert_eq!(posting.tag_ids().len(), 1);
        assert_eq!(
            posting.tag_ids().first().expect("tag should exist"),
            &tag_id
        );

        let json = serde_json::to_string(&posting).expect("serialize should succeed");
        let back: Posting = serde_json::from_str(&json).expect("deserialize should succeed");
        assert_eq!(posting, back);
    }

    #[test]
    fn weight_of_an_elided_leg_is_none() {
        let p = Posting::builder()
            .id(PostingId::new())
            .account_id(AccountId::new())
            .build();
        assert_eq!(p.weight().expect("weighs"), None);
    }

    #[test]
    fn weight_uses_price_when_no_cost() {
        let p = Posting::builder()
            .id(PostingId::new())
            .account_id(AccountId::new())
            .amount(Amount::new(dec!(4.00), CommodityCode::new("USD")))
            .price(Quote::Total(Amount::new(
                dec!(6.37),
                CommodityCode::new("AUD"),
            )))
            .build();
        assert_eq!(
            p.weight().expect("weighs"),
            Some(Amount::new(dec!(6.37), CommodityCode::new("AUD")))
        );
    }

    #[test]
    fn balanced_fx_purchase_with_total_price() {
        let tx = Transaction::builder()
            .id(TransactionId::new())
            .date(date(2026, 1, 15))
            .description("Software")
            .reconciliation(Reconciliation::Unreconciled)
            .created_at(Timestamp::now())
            .postings(vec![
                Posting::builder()
                    .id(PostingId::new())
                    .account_id(AccountId::new())
                    .amount(Amount::new(dec!(-6.37), CommodityCode::new("AUD")))
                    .build(),
                Posting::builder()
                    .id(PostingId::new())
                    .account_id(AccountId::new())
                    .amount(Amount::new(dec!(4.00), CommodityCode::new("USD")))
                    .price(Quote::Total(Amount::new(
                        dec!(6.37),
                        CommodityCode::new("AUD"),
                    )))
                    .build(),
            ])
            .build();
        assert!(tx.balanced());
    }

    #[test]
    fn balanced_sale_at_cost_with_elided_gains() {
        // -2 AAPL {105 AUD} weighs -210 AUD; +290 AUD cash; gains leg elided.
        let tx = Transaction::builder()
            .id(TransactionId::new())
            .date(date(2026, 6, 1))
            .description("Sell 2 AAPL")
            .reconciliation(Reconciliation::Unreconciled)
            .created_at(Timestamp::now())
            .postings(vec![
                Posting::builder()
                    .id(PostingId::new())
                    .account_id(AccountId::new())
                    .amount(Amount::new(dec!(-2), CommodityCode::new("AAPL")))
                    .cost(
                        Cost::builder()
                            .basis(Quote::PerUnit(Amount::new(
                                dec!(105),
                                CommodityCode::new("AUD"),
                            )))
                            .build(),
                    )
                    .price(Quote::PerUnit(Amount::new(
                        dec!(150),
                        CommodityCode::new("AUD"),
                    )))
                    .build(),
                Posting::builder()
                    .id(PostingId::new())
                    .account_id(AccountId::new())
                    .amount(Amount::new(dec!(290), CommodityCode::new("AUD")))
                    .build(),
                Posting::builder()
                    .id(PostingId::new())
                    .account_id(AccountId::new())
                    .build(),
            ])
            .build();
        assert!(tx.balanced());
    }

    #[test]
    fn unbalanced_when_only_the_price_side_is_off() {
        let tx = Transaction::builder()
            .id(TransactionId::new())
            .date(date(2026, 1, 15))
            .description("Software")
            .reconciliation(Reconciliation::Unreconciled)
            .created_at(Timestamp::now())
            .postings(vec![
                Posting::builder()
                    .id(PostingId::new())
                    .account_id(AccountId::new())
                    .amount(Amount::new(dec!(-6.37), CommodityCode::new("AUD")))
                    .build(),
                Posting::builder()
                    .id(PostingId::new())
                    .account_id(AccountId::new())
                    .amount(Amount::new(dec!(4.00), CommodityCode::new("USD")))
                    .price(Quote::Total(Amount::new(
                        dec!(6.12),
                        CommodityCode::new("AUD"),
                    )))
                    .build(),
            ])
            .build();
        assert!(!tx.balanced());
    }

    #[test]
    fn unbalanced_when_a_running_total_overflows() {
        let leg = || {
            Posting::builder()
                .id(PostingId::new())
                .account_id(AccountId::new())
                .amount(Amount::new(Decimal::MAX, CommodityCode::new("AUD")))
                .build()
        };
        let tx = Transaction::builder()
            .id(TransactionId::new())
            .date(date(2026, 1, 15))
            .description("Overflow")
            .reconciliation(Reconciliation::Unreconciled)
            .created_at(Timestamp::now())
            .postings(vec![leg(), leg()])
            .build();
        assert!(!tx.balanced());
    }

    #[test]
    fn unbalanced_when_a_weight_overflows() {
        let tx = Transaction::builder()
            .id(TransactionId::new())
            .date(date(2026, 1, 15))
            .description("Overflow")
            .reconciliation(Reconciliation::Unreconciled)
            .created_at(Timestamp::now())
            .postings(vec![
                Posting::builder()
                    .id(PostingId::new())
                    .account_id(AccountId::new())
                    .amount(Amount::new(dec!(2), CommodityCode::new("USD")))
                    .price(Quote::PerUnit(Amount::new(
                        Decimal::MAX,
                        CommodityCode::new("AUD"),
                    )))
                    .build(),
                Posting::builder()
                    .id(PostingId::new())
                    .account_id(AccountId::new())
                    .amount(Amount::new(dec!(-6.37), CommodityCode::new("AUD")))
                    .build(),
            ])
            .build();
        assert!(!tx.balanced());
    }
}
