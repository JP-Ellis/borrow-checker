//! Delete outcome, provenance and rejected-source DTOs.

use jiff::civil::Date;

use crate::Amount;

/// What a transaction delete did to the transaction's import provenance.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[non_exhaustive]
pub struct DeleteOutcome {
    /// Imported legs whose references were kept, so a re-import skips them.
    pub references_kept: u64,
    /// Imported legs whose references were dropped, so a re-import offers
    /// them again.
    pub references_forgotten: u64,
    /// Reversals of the transaction, deleted with it.
    pub reversals_deleted: u64,
}

impl DeleteOutcome {
    /// Creates a [`DeleteOutcome`].
    ///
    /// # Arguments
    ///
    /// * `references_kept` - Imported legs whose references were kept.
    /// * `references_forgotten` - Imported legs whose references were dropped.
    /// * `reversals_deleted` - Reversals of the transaction, deleted with it.
    #[must_use = "constructs a `DeleteOutcome` report; deletes nothing"]
    #[inline]
    pub const fn new(
        references_kept: u64,
        references_forgotten: u64,
        reversals_deleted: u64,
    ) -> Self {
        Self {
            references_kept,
            references_forgotten,
            reversals_deleted,
        }
    }
}

/// How much import provenance a transaction carries.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[non_exhaustive]
pub struct TransactionProvenance {
    /// Imported legs attached to the transaction, one reference each.
    pub rows: u64,
    /// Paths of the accounts those legs were imported into (e.g.
    /// `Assets:Bank:Everyday`).
    pub accounts: Vec<String>,
}

impl TransactionProvenance {
    /// Creates a [`TransactionProvenance`].
    ///
    /// # Arguments
    ///
    /// * `rows` - Imported legs attached to the transaction.
    /// * `accounts` - Paths of the accounts those legs were imported into.
    #[must_use = "constructs a `TransactionProvenance` from the given facts"]
    #[inline]
    pub const fn new(rows: u64, accounts: Vec<String>) -> Self {
        Self { rows, accounts }
    }
}

/// One rejected statement leg: a source reference with no live posting.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[non_exhaustive]
pub struct RejectedLeg {
    /// The `source_ref_…` ID to release.
    pub reference: String,
    /// Path of the account the statement row was on (e.g.
    /// `Assets:Bank:Everyday`).
    pub account: String,
    /// The statement row's date.
    #[ts(as = "crate::typescript::IsoDate")]
    pub date: Date,
    /// The statement row's narration.
    pub narration: String,
    /// The statement row's amount; `None` for an elided leg.
    pub amount: Option<Amount>,
}

impl RejectedLeg {
    /// Creates a [`RejectedLeg`].
    ///
    /// # Arguments
    ///
    /// * `reference` - The `source_ref_…` ID to release.
    /// * `account` - Path of the account the row was on.
    /// * `date` - The row's date.
    /// * `narration` - The row's narration.
    /// * `amount` - The row's amount; `None` for an elided leg.
    #[must_use = "constructs a `RejectedLeg` record; releases no reference"]
    #[inline]
    pub const fn new(
        reference: String,
        account: String,
        date: Date,
        narration: String,
        amount: Option<Amount>,
    ) -> Self {
        Self {
            reference,
            account,
            date,
            narration,
            amount,
        }
    }
}

/// A rejected statement row, as the user would release it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum RejectedRow {
    /// A leg deleted from a transaction that still exists.
    Leg {
        /// The live transaction the leg was deleted from.
        transaction_id: String,
        /// The deleted leg.
        leg: RejectedLeg,
    },
    /// Every leg of a deleted transaction.
    Transaction {
        /// The deleted transaction's ID.
        deleted_transaction_id: String,
        /// Its rejected legs.
        legs: Vec<RejectedLeg>,
    },
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use jiff::civil::date;
    use rust_decimal::Decimal;

    use super::*;

    #[test]
    fn a_rejected_transaction_row_carries_its_kind_tag() {
        let row = RejectedRow::Transaction {
            deleted_transaction_id: "transaction_1".to_owned(),
            legs: vec![RejectedLeg::new(
                "source_ref_1".to_owned(),
                "Assets:Bank:Checking".to_owned(),
                date(2026, 1, 3),
                "COFFEE".to_owned(),
                Some(Amount::new(Decimal::new(-450, 2), "AUD")),
            )],
        };
        insta::assert_json_snapshot!(row);
    }
}
