//! What a command answers on success: its value and the warnings it raised.

use serde::Deserialize;
use serde::Serialize;
use ts_rs::TS;

use crate::Amount;

/// The success body of every command.
///
/// # Example
///
/// ```rust
/// let reply = bc_api::Reply::new("transaction_1".to_owned());
/// let json = serde_json::to_string(&reply).expect("serialises");
/// assert_eq!(json, r#"{"value":"transaction_1","warnings":[]}"#);
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct Reply<T> {
    /// The command's output; `null` for a command that returns nothing.
    pub value: T,
    /// What is worth saying about a call that succeeded anyway; empty in the
    /// common case. Findings that are a report's content stay in `value`.
    pub warnings: Vec<Warning>,
}

impl<T> Reply<T> {
    /// Creates a reply without warnings.
    ///
    /// # Arguments
    ///
    /// * `value` - The command's output.
    ///
    /// # Returns
    ///
    /// The reply.
    #[must_use = "constructs a `Reply` without sending it"]
    #[inline]
    pub const fn new(value: T) -> Self {
        Self {
            value,
            warnings: Vec::new(),
        }
    }

    /// Creates a reply that carries the warnings the call raised.
    ///
    /// # Arguments
    ///
    /// * `value` - The command's output.
    /// * `warnings` - The warnings, in display order.
    ///
    /// # Returns
    ///
    /// The reply.
    #[must_use = "constructs a `Reply` without sending it"]
    #[inline]
    pub fn with_warnings<I>(value: T, warnings: I) -> Self
    where
        I: IntoIterator,
        I::Item: Into<Warning>,
    {
        Self {
            value,
            warnings: warnings.into_iter().map(Into::into).collect(),
        }
    }
}

/// An advisory note about a call that succeeded anyway.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct Warning {
    /// What the warning is about, for a client that branches on it.
    pub kind: WarningKind,
    /// The account the warning concerns, if it concerns one, so a client can
    /// mark that leg.
    pub account_id: Option<String>,
    /// The warning's display text.
    pub message: String,
    /// The amounts `message` states, for a client that formats money itself.
    /// An [`WarningKind::Unbalanced`] warning has one per commodity left over;
    /// it has none when a total exceeds the decimal range. Every other kind
    /// has none.
    pub amounts: Vec<Amount>,
}

impl Warning {
    /// Creates a new [`Warning`].
    ///
    /// # Arguments
    ///
    /// * `kind` - What the warning is about.
    /// * `account_id` - The account the warning concerns, if any.
    /// * `message` - The display text.
    ///
    /// # Returns
    ///
    /// The warning.
    #[must_use = "constructs a `Warning` without reporting it anywhere"]
    #[inline]
    pub fn new(kind: WarningKind, account_id: Option<String>, message: impl Into<String>) -> Self {
        Self {
            kind,
            account_id,
            message: message.into(),
            amounts: Vec::new(),
        }
    }

    /// Attaches the amounts the message states.
    ///
    /// # Arguments
    ///
    /// * `amounts` - The amounts, in the order the message lists them.
    #[must_use = "returns the warning with its amounts"]
    #[inline]
    pub fn with_amounts(mut self, amounts: Vec<Amount>) -> Self {
        self.amounts = amounts;
        self
    }
}

/// What a [`Warning`] is about.
///
/// All but the last eight mirror `bc_core::Warning`'s variants.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum WarningKind {
    /// A posting's commodity is outside its account's declared list.
    CommodityOutsideAccountList,
    /// A transaction is dated before its account opened, or an account's new
    /// opening date falls after postings it already holds.
    PostingBeforeAccountOpened,
    /// A transaction is dated after its account closed.
    PostingAfterAccountClosed,
    /// A posting names an archived account.
    PostingIntoArchivedAccount,
    /// A price or cost is quoted in the commodity it prices.
    QuoteInOwnCommodity,
    /// A saved transaction does not balance.
    Unbalanced,
    /// A merged transaction does not balance.
    UnbalancedMerge,
    /// A merge moved the surviving transaction to an earlier date.
    MergeMovedDate,
    /// A budget revision's target has the opposite sign to a neighbour's.
    BudgetSignFlip,
    /// A posting's spread ends before it starts.
    InvertedSpread,
    /// A later valuation of the asset already exists.
    LaterValuationExists,
    /// The account holds a commodity the write left alone.
    OtherCommodityHeld,
    /// Depreciation is recorded in another currency than the asset's cost.
    DepreciationInOtherCommodity,
    /// A source declares an account differently from the stored one.
    DeclarationConflict,
    /// A source's printed balance differs from the ledger's.
    BalanceDrift,
    /// A source's declaration was refused.
    DeclarationNotApplied,
    /// The call created a tag that did not exist.
    TagCreated,
    /// A metadata value does not fit its key's type.
    MetadataMismatch,
    /// A removed posting came from an import.
    ImportedPostingRemoved,
    /// A saved import profile names an importer that is not loaded.
    ImporterNotInstalled,
    /// A saved import profile's importer refuses its config.
    ProfileConfigInvalid,
    /// A saved report definition names a report plugin that is not loaded.
    ReporterNotInstalled,
    /// A narrowed archive's balance assertions count only the transactions it
    /// holds.
    NarrowedArchive,
    /// A transaction in an applied file deserves a look; the message names it.
    AppliedTransaction,
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use serde_json::json;

    use crate::Reply;
    use crate::Warning;
    use crate::WarningKind;

    #[test]
    fn the_envelope_carries_the_value_and_its_warnings() {
        let reply = Reply::with_warnings(
            (),
            [
                Warning::new(
                    WarningKind::PostingAfterAccountClosed,
                    Some("account_1".to_owned()),
                    "Assets:Cash closed on 2026-01-31",
                ),
                Warning::new(WarningKind::BudgetSignFlip, None, "the target changes sign"),
            ],
        );

        let wire = serde_json::to_value(&reply).expect("serialises");

        assert_eq!(
            wire,
            json!({
                "value": null,
                "warnings": [
                    {
                        "kind": "posting_after_account_closed",
                        "account_id": "account_1",
                        "message": "Assets:Cash closed on 2026-01-31",
                        "amounts": [],
                    },
                    {
                        "kind": "budget_sign_flip",
                        "account_id": null,
                        "message": "the target changes sign",
                        "amounts": [],
                    },
                ],
            })
        );
        let read: Reply<()> = serde_json::from_value(wire).expect("deserialises");
        assert_eq!(read, reply);
    }
}
