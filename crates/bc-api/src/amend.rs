//! Partial changes to a stored transaction, naming accounts, tags and postings
//! as a person does.

use jiff::civil::Date;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde::Serialize;
use ts_rs::TS;

use crate::Amount;
use crate::PostingDraft;
use crate::Quote;
use crate::Spread;
use crate::Transaction;
use crate::TypedMeta;
use crate::accounts::double_option;

/// Names one stored transaction.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[expect(
    clippy::exhaustive_enums,
    reason = "a client builds this; the service matches every form"
)]
pub enum TransactionTarget {
    /// The transaction with this ID.
    Id {
        /// The transaction ID.
        id: String,
    },
    /// The one transaction with a posting on exactly this account and date.
    Find {
        /// The account, by ID or colon path. Its sub-accounts do not count.
        account: String,
        /// The transaction's date.
        #[ts(as = "crate::typescript::IsoDate")]
        date: Date,
        /// The signed amount of that posting, in any commodity.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(as = "Option<crate::typescript::DecimalString>", optional)]
        amount: Option<Decimal>,
    },
}

/// Names one posting of the transaction as stored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[expect(
    clippy::exhaustive_enums,
    reason = "a client builds this; the service matches every form"
)]
pub enum PostingSelector {
    /// The posting with this ID, or the one posting on this account.
    Named {
        /// A posting ID, or an account by ID or colon path.
        name: String,
    },
    /// The one posting on this account with this amount.
    AccountAmount {
        /// The account, by ID or colon path.
        account: String,
        /// The posting's stated amount.
        amount: Amount,
    },
}

/// Changes to the transaction itself; an absent field is left unchanged.
#[derive(bon::Builder, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[builder(on(String, into))]
#[non_exhaustive]
pub struct TransactionChanges {
    /// New date.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(as = "Option<crate::typescript::IsoDate>", optional)]
    pub date: Option<Date>,
    /// New description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub description: Option<String>,
    /// Metadata to write. The entries under a key replace every stored entry
    /// under it, where the first one stood. A new key goes last.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[builder(default)]
    #[ts(as = "Option<Vec<TypedMeta>>", optional)]
    pub set_metadata: Vec<TypedMeta>,
    /// Metadata keys to remove, with every entry under each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[builder(default)]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub clear_metadata: Vec<String>,
    /// Tags to add, each by ID or path. A path naming no tag creates it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[builder(default)]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub add_tags: Vec<String>,
    /// Tags to remove, each by ID or path. A path naming no tag is ignored.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[builder(default)]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub remove_tags: Vec<String>,
}

/// Changes to one stored posting; an absent field is left unchanged.
///
/// A field that can be cleared, a double option in Rust, is `null` on the wire
/// to clear it.
#[derive(bon::Builder, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[builder(on(String, into))]
#[non_exhaustive]
pub struct PostingChanges {
    /// New account, by ID or colon path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub account: Option<String>,
    /// New amount.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub amount: Option<Amount>,
    /// New price; `null` clears it.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "double_option"
    )]
    #[ts(optional)]
    pub price: Option<Option<Quote>>,
    /// New cost basis, which keeps the stored lot date and label; `null`
    /// clears the cost with both.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "double_option"
    )]
    #[ts(optional)]
    pub cost: Option<Option<Quote>>,
    /// New lot date. The posting must have a cost, stored or given here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(as = "Option<crate::typescript::IsoDate>", optional)]
    pub lot_date: Option<Date>,
    /// New lot label. The posting must have a cost, stored or given here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub lot_label: Option<String>,
    /// New accrual spread; `null` clears it.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "double_option"
    )]
    #[ts(optional)]
    pub spread: Option<Option<Spread>>,
    /// Metadata to write, as for [`TransactionChanges::set_metadata`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[builder(default)]
    #[ts(as = "Option<Vec<TypedMeta>>", optional)]
    pub set_metadata: Vec<TypedMeta>,
    /// Metadata keys to remove, with every entry under each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[builder(default)]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub clear_metadata: Vec<String>,
    /// Tags to add, each by ID or path. A path naming no tag creates it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[builder(default)]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub add_tags: Vec<String>,
    /// Tags to remove, each by ID or path. A path naming no tag is ignored.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[builder(default)]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub remove_tags: Vec<String>,
}

/// One change to a transaction's postings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[expect(
    clippy::exhaustive_enums,
    reason = "a client builds this; the service matches every form"
)]
pub enum PostingStep {
    /// Adds a posting after the existing ones.
    Add {
        /// The posting to add.
        posting: PostingDraft,
    },
    /// Changes a stored posting, which keeps its ID and import reference.
    Set {
        /// The posting to change.
        posting: PostingSelector,
        /// What changes; the rest is kept.
        changes: PostingChanges,
    },
    /// Removes a stored posting.
    Remove {
        /// The posting to remove.
        posting: PostingSelector,
    },
}

/// What `amend_transaction` wrote.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct AmendedTransaction {
    /// The transaction as stored.
    pub transaction: Transaction,
    /// The tag paths the call created, sorted.
    pub created_tags: Vec<String>,
}

impl AmendedTransaction {
    /// Creates a new [`AmendedTransaction`].
    ///
    /// # Arguments
    ///
    /// * `transaction` - The transaction as stored.
    /// * `created_tags` - The tag paths the call created, sorted.
    #[must_use = "constructs an `AmendedTransaction` reply; writes nothing"]
    #[inline]
    pub const fn new(transaction: Transaction, created_tags: Vec<String>) -> Self {
        Self {
            transaction,
            created_tags,
        }
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal_macros::dec;
    use serde_json::json;

    use super::PostingChanges;
    use super::PostingSelector;
    use super::PostingStep;
    use crate::Amount;
    use crate::Quote;
    use crate::Spread;

    #[rstest]
    #[case::absent_keeps(json!({}), PostingChanges::default())]
    #[case::null_clears(
        json!({ "price": null, "cost": null, "spread": null }),
        PostingChanges::builder().price(None).cost(None).spread(None).build()
    )]
    #[case::a_value_replaces(
        json!({
            "price": { "per_unit": { "value": "1.50", "currency_code": "AUD" } },
            "cost": { "total": { "value": "3.0", "currency_code": "AUD" } },
            "spread": { "from": "2026-01-01", "until": "2026-01-31" },
        }),
        PostingChanges::builder()
            .price(Some(Quote::PerUnit(Amount::new(dec!(1.50), "AUD"))))
            .cost(Some(Quote::Total(Amount::new(dec!(3.0), "AUD"))))
            .spread(Some(Spread::new(date(2026, 1, 1), date(2026, 1, 31))))
            .build()
    )]
    fn a_set_step_tells_absent_from_null(
        #[case] changes: serde_json::Value,
        #[case] expected: PostingChanges,
    ) {
        let wire = json!({
            "kind": "set",
            "posting": { "kind": "named", "name": "Expenses:Food" },
            "changes": changes,
        });
        let step = PostingStep::Set {
            posting: PostingSelector::Named {
                name: "Expenses:Food".to_owned(),
            },
            changes: expected,
        };
        assert_eq!(
            serde_json::from_value::<PostingStep>(wire.clone()).expect("reads"),
            step
        );
        assert_eq!(serde_json::to_value(&step).expect("writes"), wire);
    }
}
