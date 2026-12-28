//! Report types: net worth and category totals.

use jiff::civil::Date;
use serde::Deserialize;
use serde::Serialize;
use ts_rs::TS;

use crate::AccountRef;
use crate::Amount;

/// Net worth over the asset and liability accounts, archived included, from
/// the `net_worth` command.
///
/// `total` counts the holdings already in the report commodity and those a
/// rate converts. Every other holding is in `unvalued`.
#[derive(bon::Builder, Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct NetWorth {
    /// Sum of every valued holding. Its commodity is the report's.
    pub total: Amount,
    /// Every holding, by account name and then commodity code. An account
    /// holding nothing has one zero row in the report commodity, or no row if
    /// it is archived.
    pub holdings: Vec<NetWorthHolding>,
    /// Holdings a rate turned into part of `total`, summed by commodity, each
    /// in its own commodity.
    pub converted: Vec<Amount>,
    /// Holdings no rate could value, summed by commodity. Not in `total`.
    pub unvalued: Vec<Amount>,
}

/// An account's balance in one commodity, and how it entered the total.
#[derive(bon::Builder, Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct NetWorthHolding {
    /// The account, named by its full path.
    pub account: AccountRef,
    /// Whether the account is archived.
    pub archived: bool,
    /// The balance in its own commodity.
    pub balance: Amount,
    /// Whether, and how, `balance` reached the total.
    pub valuation: HoldingValuation,
}

/// How a holding entered a net-worth total.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum HoldingValuation {
    /// It is in the report commodity and counts as it stands.
    Native,
    /// A rate converted it, and `amount` is what counts.
    Converted {
        /// The holding's value in the report commodity.
        amount: Amount,
    },
    /// No rate was available, so the total leaves it out.
    Unvalued,
}

/// Postings totalled by account over a window and rolled up the account tree,
/// from the `category_report` command.
///
/// Amounts are at full precision. A posting in a commodity other than the
/// report's is excluded and counted, never converted.
#[derive(bon::Builder, Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct CategoryReport {
    /// First day of the window.
    #[ts(as = "crate::typescript::IsoDate")]
    pub start: Date,
    /// Exclusive end of the window.
    #[ts(as = "crate::typescript::IsoDate")]
    pub end: Date,
    /// One row per account with activity and per ancestor of one, each parent
    /// before its children.
    pub rows: Vec<CategoryRow>,
    /// Sum of every counted posting. Its commodity is the report's.
    pub total: Amount,
    /// Matched postings whose value is not, or not wholly, in `rows`, because
    /// it is in another commodity or could not be computed.
    pub excluded_postings: u32,
    /// Transactions with more than one posting without an amount. Those
    /// postings are left out of `rows` and of `excluded_postings`.
    pub ambiguous_transactions: u32,
}

/// One account's figures in a category report.
#[derive(bon::Builder, Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct CategoryRow {
    /// The account, named by its full path.
    pub account: AccountRef,
    /// Depth in the account tree; a root is at zero.
    pub depth: u32,
    /// Sum of the account's own postings.
    pub own: Amount,
    /// `own` plus the same for every descendant.
    pub rolled_up: Amount,
}
