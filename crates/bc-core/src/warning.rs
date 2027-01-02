//! Advisory warnings raised by write paths that accept their input anyway.
//!
//! The project's governing principle is "warn, don't block": guardrails inform
//! rather than gatekeep, and hard errors are reserved for genuinely
//! unrepresentable states. A [`Warning`] is what that principle produces — the
//! write happened, and something about it is worth saying.

use std::collections::HashMap;

use bc_models::AccountId;
use jiff::civil::Date;
use rust_decimal::Decimal;

use crate::SkipCause;

/// Something worth telling the user about a write that nonetheless succeeded.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub enum Warning {
    /// A posting's commodity is outside its account's non-empty declared list.
    ///
    /// Compared by code, not by id: a [`bc_models::Amount`] carries a
    /// [`bc_models::CommodityCode`] and no id, so the account's declared ids are
    /// resolved to codes to compare. `commodities.code` is not unique across
    /// exchanges, so an account declaring one exchange's BTC accepts a posting
    /// coded `BTC` from any exchange. The posting carries nothing finer, so no
    /// stricter comparison is available.
    CommodityOutsideAccountList {
        /// The account holding the posting.
        account_id: AccountId,
        /// The account's colon-joined path, for display.
        account_path: String,
        /// The commodity code the posting used.
        commodity_code: String,
    },
    /// A transaction dated before its account's declared opening date.
    PostingBeforeAccountOpened {
        /// The account holding the posting.
        account_id: AccountId,
        /// The account's colon-joined path, for display.
        account_path: String,
        /// The transaction's value date.
        date: Date,
        /// The account's declared opening date.
        opened_on: Date,
    },
    /// An account given an opening date later than postings it already holds.
    PostingsBeforeNewOpeningDate {
        /// The account given the date.
        account_id: AccountId,
        /// The account's colon-joined path, for display.
        account_path: String,
        /// How many of the account's own postings are dated before
        /// `opened_on`. Never zero.
        count: u64,
        /// The earliest of their dates.
        earliest: Date,
        /// The account's new opening date.
        opened_on: Date,
    },
    /// A transaction dated after its account's declared closing date.
    PostingAfterAccountClosed {
        /// The account holding the posting.
        account_id: AccountId,
        /// The account's colon-joined path, for display.
        account_path: String,
        /// The transaction's value date.
        date: Date,
        /// The account's declared closing date.
        closed_on: Date,
    },
    /// A posting written into an archived account.
    PostingIntoArchivedAccount {
        /// The account holding the posting.
        account_id: AccountId,
        /// The account's colon-joined path, for display.
        account_path: String,
    },
    /// A posting's price or cost is stated in the posting's own commodity.
    ///
    /// Beancount accepts `7.85 AUD @ 332 AUD` and weighs it as
    /// `7.85 × 332 AUD`; the write does the same, so the residual matches the
    /// ledger's. The shape is almost always a source error worth fixing.
    QuoteInOwnCommodity {
        /// The account holding the posting.
        account_id: AccountId,
        /// The account's colon-joined path, for display.
        account_path: String,
        /// The commodity both the amount and the quote use.
        commodity_code: String,
    },
    /// A saved transaction whose postings do not balance.
    ///
    /// Raised when one transaction is created or edited. An import does not
    /// raise it, because a one-sided statement row is its normal case.
    Unbalanced {
        /// What the postings leave over by weight, one amount per commodity,
        /// positive for a surplus. Empty when a total exceeds the decimal
        /// range.
        surplus: Vec<bc_models::Amount>,
    },
    /// A merge whose two legs were not equal and opposite.
    ///
    /// The merge still fuses the pair — "warn, don't block" — leaving the
    /// survivor unbalanced by this amount. A follow-up
    /// `transaction edit --add` can balance the residual.
    UnbalancedMerge {
        /// The survivor's leg plus the absorbed leg, in their shared commodity.
        residual: bc_models::Amount,
    },
    /// A merge that moved the survivor to the absorbed transaction's earlier
    /// date.
    MergeMovedDate {
        /// The survivor's date before the merge.
        from: Date,
        /// The survivor's date after the merge.
        to: Date,
    },
    /// A budget revision's target sign differs from an adjacent revision's.
    ///
    /// Usually a sign-convention slip, such as an income target entered as
    /// positive beside one entered as negative.
    BudgetSignFlip {
        /// The budget holding both revisions.
        budget_id: bc_models::BudgetId,
        /// The written revision's effective-from date.
        effective_from: Date,
        /// The disagreeing neighbour's effective-from date.
        neighbour_effective_from: Date,
    },
    /// A posting's spread ends before it starts.
    ///
    /// The posting is stored as stated, but the accrual figures, which spread
    /// its amount over the window, leave it out.
    InvertedSpread {
        /// The account holding the posting.
        account_id: AccountId,
        /// The account's colon-joined path, for display.
        account_path: String,
        /// The stated first day of the spread.
        spread_from: Date,
        /// The stated last day of the spread.
        spread_until: Date,
    },
    /// An asset has a valuation dated after the one just recorded.
    ///
    /// The later valuation's posted change was measured without the new one,
    /// so re-recording the later valuation restores the balance it states.
    LaterValuationExists {
        /// The valued account.
        account_id: AccountId,
        /// The account's colon-joined path, for display.
        account_path: String,
        /// The date of the later valuation.
        later: Date,
    },
    /// An account is valued in one commodity while holding another.
    ///
    /// Net worth adds the valuation's balance and the other commodity's
    /// balance, so the account counts twice until the other one is cleared.
    OtherCommodityHeld {
        /// The valued account.
        account_id: AccountId,
        /// The account's colon-joined path, for display.
        account_path: String,
        /// The other commodity, with a nonzero balance as of the valuation date.
        commodity: String,
    },
    /// An asset has depreciation recorded in another currency than its cost.
    ///
    /// Nothing converts it, so the asset's book value leaves it out.
    DepreciationInOtherCommodity {
        /// The depreciated account.
        account_id: AccountId,
        /// The account's colon-joined path, for display.
        account_path: String,
        /// The total recorded in the other currency.
        depreciated: bc_models::Amount,
        /// The currency of the account's acquisition cost.
        cost_commodity: String,
    },
    /// An importer declaration disagrees with the stored account.
    ///
    /// Declarations never overwrite a stored value, so the stored value stays.
    DeclarationConflict {
        /// The account the declaration names.
        account_id: AccountId,
        /// The account's colon-joined path, for display.
        account_path: String,
        /// The declared field that disagrees.
        field: DeclaredField,
        /// The stored value, rendered for display.
        stored: String,
        /// The declared value, rendered for display.
        declared: String,
    },
    /// A statement's running balance disagrees with the ledger's.
    ///
    /// The import still writes every row.
    BalanceDrift(BalanceDrift),
    /// An importer declaration that bc-core refused to apply.
    ///
    /// Raised when the account service refuses a step of the declaration with
    /// a validation error: an account it cannot create, an opening date it
    /// will not set, a commodity list it will not take, or a close it will
    /// not make. A dry run raises the same warning for a refusal it predicts.
    /// The import continues and the account keeps its stored state.
    DeclarationNotApplied {
        /// The account the declaration names.
        account_id: AccountId,
        /// The account's colon-joined path, for display.
        account_path: String,
        /// Why bc-core refused the declaration.
        reason: String,
    },
}

/// An account field an importer declaration can state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum DeclaredField {
    /// The date the account opened.
    OpenedOn,
    /// The date the account closed.
    ClosedOn,
    /// The commodities the account holds.
    Commodities,
}

impl std::fmt::Display for DeclaredField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match *self {
            Self::OpenedOn => "opened_on",
            Self::ClosedOn => "closed_on",
            Self::Commodities => "commodities",
        })
    }
}

/// A statement's running balance that disagrees with the ledger's.
///
/// `reported` is the source's balance and `derived` is the ledger's balance
/// for the series account and its sub-accounts at the end of `date`; the
/// difference is `reported - derived`.
#[derive(Debug, Clone, PartialEq, Eq, bon::Builder, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct BalanceDrift {
    /// The series account the balances belong to.
    pub account_id: AccountId,
    /// The account's colon-joined path, for display.
    #[builder(into)]
    pub account_path: String,
    /// The commodity the balances are stated in.
    #[builder(into)]
    pub commodity_code: String,
    /// The date at the end of which the balances were compared.
    pub date: Date,
    /// The balance the source reports.
    pub reported: Decimal,
    /// The balance the ledger derives.
    pub derived: Decimal,
    /// Which comparison point drifted.
    pub kind: DriftKind,
}

/// Which comparison point of a statement a [`BalanceDrift`] names.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub enum DriftKind {
    /// The balance before the statement's first row.
    Opening,
    /// The balance after the statement's last row.
    Closing,
    /// The difference between source and ledger changed between two rows.
    Changed {
        /// The difference (`reported - derived`) at the previous comparison.
        before: Decimal,
        /// The previous comparison date, the exclusive start of the window
        /// the difference moved in.
        since: Date,
        /// Where in the source the drift was found, for display.
        location: Option<String>,
        /// The likely cause, when one can be named.
        cause: Option<DriftCause>,
    },
}

/// The likely cause of a [`DriftKind::Changed`] drift.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub enum DriftCause {
    /// The row's leg on the series account was skipped.
    LegSkipped {
        /// Why the leg was skipped.
        cause: SkipCause,
    },
    /// The user deleted the row's leg or transaction.
    LegDeleted,
    /// The source's balance does not follow from the previous balance and this row's amount.
    SourceStep,
}

/// Formats `value` with an explicit sign; zero prints as `0`.
fn signed(value: Decimal) -> String {
    if value.is_zero() {
        "0".to_owned()
    } else if value.is_sign_positive() {
        format!("+{value}")
    } else {
        value.to_string()
    }
}

/// Lists `surplus` as `1 AUD, -4 USD`, or says it is out of range when empty.
fn surplus_text(surplus: &[bc_models::Amount]) -> String {
    if surplus.is_empty() {
        return "more than can be added up".to_owned();
    }
    surplus
        .iter()
        .map(|amount| format!("{} {}", amount.value(), amount.commodity()))
        .collect::<Vec<_>>()
        .join(", ")
}

impl std::fmt::Display for BalanceDrift {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self {
            account_path,
            commodity_code,
            date,
            reported,
            derived,
            kind,
            ..
        } = self;
        let diff = reported
            .checked_sub(*derived)
            .map_or_else(|| "?".to_owned(), signed);
        let prefix = format!("{account_path} {commodity_code}");
        match kind {
            DriftKind::Opening => write!(
                f,
                "{prefix} opening balance differs: source {reported}, ledger {derived} ({diff}) at end of {date}"
            ),
            DriftKind::Closing => write!(
                f,
                "{prefix} closing balance differs: source {reported}, ledger {derived} ({diff}) at end of {date}"
            ),
            DriftKind::Changed {
                before,
                since,
                location,
                cause,
            } => {
                write!(
                    f,
                    "{prefix} balance difference moved {} → {diff} in ({since}, {date}]",
                    signed(*before)
                )?;
                if let Some(at) = location {
                    write!(f, " at {at}")?;
                }
                match cause {
                    Some(DriftCause::LegSkipped { cause: skip }) => {
                        write!(f, " (leg skipped: {})", skip.label())
                    }
                    Some(DriftCause::LegDeleted) => write!(f, " (leg deleted)"),
                    Some(DriftCause::SourceStep) => {
                        write!(f, " (source balance disagrees with the row's amount)")
                    }
                    None => Ok(()),
                }
            }
        }
    }
}

impl std::fmt::Display for Warning {
    #[expect(clippy::too_many_lines, reason = "one arm of text per warning")]
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Self::CommodityOutsideAccountList {
                ref account_path,
                ref commodity_code,
                ..
            } => write!(
                f,
                "{account_path} does not declare {commodity_code} among the commodities it holds"
            ),
            Self::PostingBeforeAccountOpened {
                ref account_path,
                date,
                opened_on,
                ..
            } => write!(
                f,
                "{account_path} is dated {date} but the account opened on {opened_on}"
            ),
            Self::PostingsBeforeNewOpeningDate {
                ref account_path,
                count: 1,
                earliest,
                opened_on,
                ..
            } => write!(
                f,
                "{account_path} has 1 posting dated before it opened on {opened_on}, on {earliest}"
            ),
            Self::PostingsBeforeNewOpeningDate {
                ref account_path,
                count,
                earliest,
                opened_on,
                ..
            } => write!(
                f,
                "{account_path} has {count} postings dated before it opened on {opened_on}, the earliest on {earliest}"
            ),
            Self::PostingAfterAccountClosed {
                ref account_path,
                date,
                closed_on,
                ..
            } => write!(
                f,
                "{account_path} is dated {date} but the account closed on {closed_on}"
            ),
            Self::PostingIntoArchivedAccount {
                ref account_path, ..
            } => write!(f, "{account_path} is archived"),
            Self::QuoteInOwnCommodity {
                ref account_path,
                ref commodity_code,
                ..
            } => write!(
                f,
                "{account_path} is quoted in {commodity_code}, its own commodity"
            ),
            Self::Unbalanced { ref surplus } => {
                write!(f, "unbalanced by {}", surplus_text(surplus))
            }
            Self::UnbalancedMerge { ref residual } => write!(
                f,
                "merge left a residual of {} {}",
                residual.value(),
                residual.commodity()
            ),
            Self::MergeMovedDate { from, to } => {
                write!(f, "merge moved the date from {from} to {to}")
            }
            Self::BudgetSignFlip {
                effective_from,
                neighbour_effective_from,
                ..
            } => write!(
                f,
                "the revision from {effective_from} has the opposite target sign to the one from {neighbour_effective_from}"
            ),
            Self::DeclarationConflict {
                ref account_path,
                field,
                ref stored,
                ref declared,
                ..
            } => write!(
                f,
                "{account_path}: declared {field} {declared} differs from stored {stored}; kept {stored}"
            ),
            Self::DeclarationNotApplied {
                ref account_path,
                ref reason,
                ..
            } => write!(f, "{account_path}: declaration not applied: {reason}"),
            Self::BalanceDrift(ref drift) => std::fmt::Display::fmt(drift, f),
            Self::InvertedSpread {
                ref account_path,
                spread_from,
                spread_until,
                ..
            } => write!(
                f,
                "{account_path} spreads from {spread_from} until {spread_until}, which ends before \
                 it starts; accrual figures leave the posting out"
            ),
            Self::LaterValuationExists {
                ref account_path,
                later,
                ..
            } => write!(
                f,
                "{account_path} has a valuation dated {later}; re-record it, as its posted change did not account for this one"
            ),
            Self::OtherCommodityHeld {
                ref account_path,
                ref commodity,
                ..
            } => write!(
                f,
                "{account_path} also holds {commodity}; net worth counts both until that balance is cleared"
            ),
            Self::DepreciationInOtherCommodity {
                ref account_path,
                ref depreciated,
                ref cost_commodity,
                ..
            } => write!(
                f,
                "{account_path} has {} {} of depreciation recorded, but its cost is in \
                 {cost_commodity}; the book value leaves that depreciation out",
                depreciated.value(),
                depreciated.commodity()
            ),
        }
    }
}

/// A value paired with the warnings raised while producing it.
///
/// The write succeeded either way; `warnings` is advisory.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_structs,
    reason = "stable two-field carrier, exhaustively destructured by its callers"
)]
pub struct Warned<T> {
    /// The value produced.
    pub value: T,
    /// Warnings raised while producing it. Empty is the common case.
    pub warnings: Vec<Warning>,
}

impl<T> Warned<T> {
    /// Pairs a value with its warnings.
    #[inline]
    #[must_use = "pairs the value with its warnings; dropping this loses both"]
    pub const fn new(value: T, warnings: Vec<Warning>) -> Self {
        Self { value, warnings }
    }

    /// Wraps a value that raised no warnings.
    #[inline]
    #[must_use = "wraps the value with no warnings; dropping this loses the value"]
    pub const fn clean(value: T) -> Self {
        Self {
            value,
            warnings: Vec::new(),
        }
    }

    /// Discards the warnings and returns the value.
    #[inline]
    #[must_use = "returns the wrapped value and discards any warnings"]
    pub fn into_inner(self) -> T {
        self.value
    }
}

/// The per-account facts the guard needs, fetched once per distinct account.
struct Guard {
    /// The account's colon-joined path, for display.
    path: String,
    /// Whether the account is archived.
    archived: bool,
    /// The account's declared opening date, if any.
    opened_on: Option<Date>,
    /// The account's declared closing date, if any.
    closed_on: Option<Date>,
    /// Allowed commodity codes, resolved from the account's declared ids.
    /// Empty means unrestricted.
    commodity_codes: Vec<String>,
}

/// Checks that a transaction's postings balance.
///
/// # Arguments
///
/// * `postings` - Every posting of the transaction.
///
/// # Returns
///
/// [`Warning::Unbalanced`], or `None` when the postings balance or an elided
/// leg absorbs what the others leave over.
pub(crate) fn check_balance(postings: &[bc_models::Posting]) -> Option<Warning> {
    let Ok(surplus) = crate::residual::surplus_of_postings(postings) else {
        return Some(Warning::Unbalanced {
            surplus: Vec::new(),
        });
    };
    (!surplus.is_empty()).then(|| Warning::Unbalanced {
        surplus: surplus
            .iter()
            .map(|(code, value)| bc_models::Amount::new(value, code))
            .collect(),
    })
}

/// Checks a transaction's postings against their accounts, returning advisory
/// warnings. Never fails a write: every finding is a [`Warning`].
///
/// `date` is the transaction's value date. Postings carry no date of their own,
/// so it is the only business date available to compare against an account's
/// declared life. Both bounds are inclusive.
///
/// # Arguments
///
/// * `conn` - An open connection or transaction to read accounts through.
/// * `date` - The transaction's value date.
/// * `postings` - The postings to check.
///
/// # Errors
///
/// Returns [`crate::BcError`] only on database read failure. A posting whose
/// account does not exist yields no warning — referential integrity is not
/// this function's job.
pub(crate) async fn check_postings(
    conn: &mut sqlx::SqliteConnection,
    date: Date,
    postings: &[bc_models::Posting],
) -> crate::BcResult<Vec<Warning>> {
    let mut guards: HashMap<AccountId, Guard> = HashMap::new();
    let mut warnings = Vec::new();

    for posting in postings {
        let account_id = posting.account_id().clone();
        if !guards.contains_key(&account_id) {
            let Some(guard) = load_guard(&mut *conn, &account_id).await? else {
                continue;
            };
            guards.insert(account_id.clone(), guard);
        }
        let Some(guard) = guards.get(&account_id) else {
            continue;
        };

        if guard.archived {
            warnings.push(Warning::PostingIntoArchivedAccount {
                account_id: account_id.clone(),
                account_path: guard.path.clone(),
            });
        }

        if let Some(opened_on) = guard.opened_on
            && date < opened_on
        {
            warnings.push(Warning::PostingBeforeAccountOpened {
                account_id: account_id.clone(),
                account_path: guard.path.clone(),
                date,
                opened_on,
            });
        }

        if let Some(closed_on) = guard.closed_on
            && date > closed_on
        {
            warnings.push(Warning::PostingAfterAccountClosed {
                account_id: account_id.clone(),
                account_path: guard.path.clone(),
                date,
                closed_on,
            });
        }

        if !guard.commodity_codes.is_empty()
            && let Some(amount) = posting.amount()
        {
            let code = amount.commodity().as_str();
            if !guard.commodity_codes.iter().any(|c| c == code) {
                warnings.push(Warning::CommodityOutsideAccountList {
                    account_id: account_id.clone(),
                    account_path: guard.path.clone(),
                    commodity_code: code.to_owned(),
                });
            }
        }

        // The cost is checked when present, else the price — the same
        // precedence as the weight, so the warning names the quote that is
        // actually weighed.
        if let Some(amount) = posting.amount() {
            let own = amount.commodity();
            let quote = posting
                .cost()
                .map(bc_models::Cost::basis)
                .or(posting.price());
            if quote.is_some_and(|q| q.commodity() == own) {
                warnings.push(Warning::QuoteInOwnCommodity {
                    account_id: account_id.clone(),
                    account_path: guard.path.clone(),
                    commodity_code: own.as_str().to_owned(),
                });
            }
        }
    }

    Ok(warnings)
}

/// Checks an account's opening date against the postings it already holds.
///
/// Counts the account's own postings, and none of its sub-accounts'.
///
/// # Arguments
///
/// * `conn` - An open connection or transaction to read through.
/// * `id` - The account to check.
/// * `opened_on` - The account's opening date, which is inclusive.
///
/// # Returns
///
/// [`Warning::PostingsBeforeNewOpeningDate`], or `None` when no posting is
/// dated before `opened_on` or no such account exists.
///
/// # Errors
///
/// Returns [`crate::BcError`] on database read failure or an unreadable stored
/// date.
pub(crate) async fn check_opening_date(
    conn: &mut sqlx::SqliteConnection,
    id: &AccountId,
    opened_on: Date,
) -> crate::BcResult<Option<Warning>> {
    let (count, min_date): (i64, Option<String>) = sqlx::query_as(
        "SELECT COUNT(*), MIN(date) FROM postings WHERE account_id = ? AND date < ?",
    )
    .bind(id.to_string())
    .bind(opened_on.to_string())
    .fetch_one(&mut *conn)
    .await?;
    let Some(raw) = min_date else {
        return Ok(None);
    };
    let Some(guard) = load_guard(conn, id).await? else {
        return Ok(None);
    };
    Ok(Some(Warning::PostingsBeforeNewOpeningDate {
        account_id: id.clone(),
        account_path: guard.path,
        count: u64::try_from(count)
            .map_err(|e| crate::BcError::BadData(format!("negative posting count: {e}")))?,
        earliest: raw
            .parse()
            .map_err(|e| crate::BcError::BadData(format!("posting date '{raw}': {e}")))?,
        opened_on,
    }))
}

/// Raw `accounts` columns needed to build a [`Guard`]: name, `parent_id`,
/// `archived_at`, `opened_on`, `closed_on`.
type GuardRow = (
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// Fetches one account's guard facts, or `None` if no such account exists.
async fn load_guard(
    conn: &mut sqlx::SqliteConnection,
    id: &AccountId,
) -> crate::BcResult<Option<Guard>> {
    let row: Option<GuardRow> = sqlx::query_as(
        "SELECT name, parent_id, archived_at, opened_on, closed_on \
             FROM accounts WHERE id = ?",
    )
    .bind(id.to_string())
    .fetch_optional(&mut *conn)
    .await?;

    let Some((name, parent_id, archived_at, opened_on, closed_on)) = row else {
        return Ok(None);
    };

    let mut segments = vec![name];
    let mut cursor = parent_id;
    while let Some(parent) = cursor {
        let next: Option<(String, Option<String>)> =
            sqlx::query_as("SELECT name, parent_id FROM accounts WHERE id = ?")
                .bind(&parent)
                .fetch_optional(&mut *conn)
                .await?;
        let Some((parent_name, grandparent)) = next else {
            break;
        };
        segments.push(parent_name);
        cursor = grandparent;
    }
    segments.reverse();

    Ok(Some(Guard {
        path: segments.join(":"),
        archived: archived_at.is_some(),
        opened_on: parse_date_column(opened_on.as_deref(), "opened_on")?,
        closed_on: parse_date_column(closed_on.as_deref(), "closed_on")?,
        commodity_codes: load_allowed_codes(conn, id).await?,
    }))
}

/// Parses a nullable `YYYY-MM-DD` column, naming it in any error.
fn parse_date_column(raw: Option<&str>, column: &str) -> crate::BcResult<Option<Date>> {
    raw.map(|s| {
        s.parse::<Date>()
            .map_err(|e| crate::BcError::BadData(format!("invalid {column} '{s}': {e}")))
    })
    .transpose()
}

/// Fetches the codes of an account's declared commodities, in declaration order.
///
/// Joins through to `commodities` because `account_commodities` stores ids
/// while a posting's [`bc_models::Amount`] carries only a code.
async fn load_allowed_codes(
    conn: &mut sqlx::SqliteConnection,
    id: &AccountId,
) -> crate::BcResult<Vec<String>> {
    sqlx::query_scalar(
        "SELECT c.code FROM account_commodities ac \
         JOIN commodities c ON c.id = ac.commodity_id \
         WHERE ac.account_id = ? ORDER BY ac.position",
    )
    .bind(id.to_string())
    .fetch_all(&mut *conn)
    .await
    .map_err(crate::BcError::from)
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_models::AccountId;
    use bc_models::Amount;
    use bc_models::CommodityCode;
    use bc_models::Cost;
    use bc_models::Posting;
    use bc_models::PostingId;
    use bc_models::Quote;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;

    use super::BalanceDrift;
    use super::DeclaredField;
    use super::DriftCause;
    use super::DriftKind;
    use super::SkipCause;
    use super::Warned;
    use super::Warning;
    use super::check_balance;
    use super::check_postings;

    /// Builds a `BalanceDrift` on `Assets:Bank` in AUD.
    fn drift(
        kind: DriftKind,
        date: jiff::civil::Date,
        reported: Decimal,
        derived: Decimal,
    ) -> Warning {
        Warning::BalanceDrift(BalanceDrift {
            account_id: bc_models::AccountId::new(),
            account_path: "Assets:Bank".to_owned(),
            commodity_code: "AUD".to_owned(),
            date,
            reported,
            derived,
            kind,
        })
    }

    /// A `Changed` drift from +50 to +80 over (2026-10-13, 2026-10-14].
    fn changed(location: Option<&str>, cause: Option<DriftCause>) -> Warning {
        drift(
            DriftKind::Changed {
                before: dec!(50),
                since: date(2026, 10, 13),
                location: location.map(str::to_owned),
                cause,
            },
            date(2026, 10, 14),
            dec!(4210),
            dec!(4130),
        )
    }

    #[rstest]
    #[case::opening(
        drift(DriftKind::Opening, date(2026, 9, 30), dec!(1000), dec!(950)),
        "Assets:Bank AUD opening balance differs: source 1000, ledger 950 (+50) at end of 2026-09-30"
    )]
    #[case::closing(
        drift(DriftKind::Closing, date(2026, 10, 31), dec!(4210), dec!(4130)),
        "Assets:Bank AUD closing balance differs: source 4210, ledger 4130 (+80) at end of 2026-10-31"
    )]
    #[case::closing_negative(
        drift(DriftKind::Closing, date(2026, 10, 31), dec!(100), dec!(130)),
        "Assets:Bank AUD closing balance differs: source 100, ledger 130 (-30) at end of 2026-10-31"
    )]
    #[case::closing_zero(
        drift(DriftKind::Closing, date(2026, 10, 31), dec!(100), dec!(100)),
        "Assets:Bank AUD closing balance differs: source 100, ledger 100 (0) at end of 2026-10-31"
    )]
    #[case::changed_source_step(
        changed(Some("oct.csv row 23"), Some(DriftCause::SourceStep)),
        "Assets:Bank AUD balance difference moved +50 → +80 in (2026-10-13, 2026-10-14] at oct.csv row 23 (source balance disagrees with the row's amount)"
    )]
    #[case::changed_leg_skipped(
        changed(
            Some("oct.csv row 23"),
            Some(DriftCause::LegSkipped { cause: SkipCause::UnresolvedCommodity })
        ),
        "Assets:Bank AUD balance difference moved +50 → +80 in (2026-10-13, 2026-10-14] at oct.csv row 23 (leg skipped: unregistered commodity)"
    )]
    #[case::changed_leg_deleted(
        changed(Some("oct.csv row 23"), Some(DriftCause::LegDeleted)),
        "Assets:Bank AUD balance difference moved +50 → +80 in (2026-10-13, 2026-10-14] at oct.csv row 23 (leg deleted)"
    )]
    #[case::changed_bare(
        changed(None, None),
        "Assets:Bank AUD balance difference moved +50 → +80 in (2026-10-13, 2026-10-14]"
    )]
    fn balance_drift_display(#[case] warning: Warning, #[case] expected: &str) {
        assert_eq!(warning.to_string(), expected);
    }

    /// Registers AUD and BTC, returning their ids in that order.
    async fn seed_commodities(
        pool: &sqlx::SqlitePool,
    ) -> (bc_models::CommodityId, bc_models::CommodityId) {
        let svc = crate::commodity::Service::new(pool.clone());
        let aud = svc
            .create(
                &bc_models::Commodity::builder()
                    .code("AUD")
                    .name("Australian Dollar")
                    .decimals(2_u8)
                    .is_iso(true)
                    .symbol_after(false)
                    .build(),
            )
            .await
            .expect("register AUD");
        let btc = svc
            .create(
                &bc_models::Commodity::builder()
                    .code("BTC")
                    .name("Bitcoin")
                    .decimals(8_u8)
                    .is_iso(false)
                    .symbol_after(false)
                    .build(),
            )
            .await
            .expect("register BTC");
        (aud.id().clone(), btc.id().clone())
    }

    /// A single-leg posting list against `account` in `code`.
    fn one_leg(account: bc_models::AccountId, code: &str) -> Vec<Posting> {
        vec![
            Posting::builder()
                .id(PostingId::new())
                .account_id(account)
                .amount(Amount::new(dec!(50.00), CommodityCode::new(code)))
                .build(),
        ]
    }

    #[sqlx::test(migrations = "./migrations")]
    #[expect(clippy::indexing_slicing, reason = "test with known length")]
    async fn commodity_outside_a_declared_list_warns(pool: sqlx::SqlitePool) {
        let (aud, _btc) = seed_commodities(&pool).await;
        let accounts = crate::account::Service::new(pool.clone());
        let id = accounts
            .create()
            .name("Checking")
            .account_type(bc_models::AccountType::Asset)
            .commodity_ids(&[aud])
            .call()
            .await
            .expect("create account");

        let mut conn = pool.acquire().await.expect("acquire");
        let warnings = check_postings(&mut conn, date(2022, 3, 3), &one_leg(id, "BTC"))
            .await
            .expect("check postings");

        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(
            matches!(
                warnings[0],
                Warning::CommodityOutsideAccountList { ref commodity_code, .. }
                    if commodity_code == "BTC"
            ),
            "{warnings:?}"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn commodity_inside_a_declared_list_is_silent(pool: sqlx::SqlitePool) {
        let (aud, _btc) = seed_commodities(&pool).await;
        let accounts = crate::account::Service::new(pool.clone());
        let id = accounts
            .create()
            .name("Checking")
            .account_type(bc_models::AccountType::Asset)
            .commodity_ids(&[aud])
            .call()
            .await
            .expect("create account");

        let mut conn = pool.acquire().await.expect("acquire");
        let warnings = check_postings(&mut conn, date(2022, 3, 3), &one_leg(id, "AUD"))
            .await
            .expect("check postings");

        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_empty_commodity_list_is_unrestricted(pool: sqlx::SqlitePool) {
        seed_commodities(&pool).await;
        let accounts = crate::account::Service::new(pool.clone());
        let id = accounts
            .create()
            .name("Checking")
            .account_type(bc_models::AccountType::Asset)
            .call()
            .await
            .expect("create account");

        let mut conn = pool.acquire().await.expect("acquire");
        let warnings = check_postings(&mut conn, date(2022, 3, 3), &one_leg(id, "BTC"))
            .await
            .expect("check postings");

        assert!(
            warnings.is_empty(),
            "an empty list must not restrict: {warnings:?}"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    #[expect(clippy::indexing_slicing, reason = "test with known length")]
    async fn a_date_before_opened_on_warns(pool: sqlx::SqlitePool) {
        let accounts = crate::account::Service::new(pool.clone());
        let id = accounts
            .create()
            .name("Checking")
            .account_type(bc_models::AccountType::Asset)
            .opened_on(date(2020, 1, 1))
            .call()
            .await
            .expect("create account");

        let mut conn = pool.acquire().await.expect("acquire");
        let warnings = check_postings(&mut conn, date(2019, 5, 1), &one_leg(id, "AUD"))
            .await
            .expect("check postings");

        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(
            matches!(
                warnings[0],
                Warning::PostingBeforeAccountOpened { date: d, opened_on, .. }
                    if d == date(2019, 5, 1) && opened_on == date(2020, 1, 1)
            ),
            "{warnings:?}"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    #[expect(clippy::indexing_slicing, reason = "test with known length")]
    async fn a_date_after_closed_on_warns(pool: sqlx::SqlitePool) {
        let accounts = crate::account::Service::new(pool.clone());
        let id = accounts
            .create()
            .name("Checking")
            .account_type(bc_models::AccountType::Asset)
            .call()
            .await
            .expect("create account");
        sqlx::query("UPDATE accounts SET closed_on = ?1 WHERE id = ?2")
            .bind("2024-06-30")
            .bind(id.to_string())
            .execute(&pool)
            .await
            .expect("seed closed_on");

        let mut conn = pool.acquire().await.expect("acquire");
        let warnings = check_postings(&mut conn, date(2025, 1, 15), &one_leg(id, "AUD"))
            .await
            .expect("check postings");

        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(
            matches!(warnings[0], Warning::PostingAfterAccountClosed { .. }),
            "{warnings:?}"
        );
    }

    /// Both bounds are inclusive, so a transaction dated exactly on either one
    /// sits inside the account's life.
    async fn assert_date_inside_life_is_silent(pool: sqlx::SqlitePool, when: jiff::civil::Date) {
        let accounts = crate::account::Service::new(pool.clone());
        let id = accounts
            .create()
            .name("Checking")
            .account_type(bc_models::AccountType::Asset)
            .opened_on(date(2020, 1, 1))
            .call()
            .await
            .expect("create account");
        sqlx::query("UPDATE accounts SET closed_on = ?1 WHERE id = ?2")
            .bind("2024-06-30")
            .bind(id.to_string())
            .execute(&pool)
            .await
            .expect("seed closed_on");

        let mut conn = pool.acquire().await.expect("acquire");
        let warnings = check_postings(&mut conn, when, &one_leg(id, "AUD"))
            .await
            .expect("check postings");

        assert!(
            warnings.is_empty(),
            "{when} must be inside the life: {warnings:?}"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_date_on_opened_on_is_silent(pool: sqlx::SqlitePool) {
        assert_date_inside_life_is_silent(pool, date(2020, 1, 1)).await;
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_date_mid_life_is_silent(pool: sqlx::SqlitePool) {
        assert_date_inside_life_is_silent(pool, date(2022, 3, 3)).await;
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_date_on_closed_on_is_silent(pool: sqlx::SqlitePool) {
        assert_date_inside_life_is_silent(pool, date(2024, 6, 30)).await;
    }

    #[sqlx::test(migrations = "./migrations")]
    #[expect(clippy::indexing_slicing, reason = "test with known length")]
    async fn an_archived_account_warns(pool: sqlx::SqlitePool) {
        let accounts = crate::account::Service::new(pool.clone());
        let id = accounts
            .create()
            .name("Checking")
            .account_type(bc_models::AccountType::Asset)
            .call()
            .await
            .expect("create account");
        sqlx::query("UPDATE accounts SET archived_at = ?1 WHERE id = ?2")
            .bind(jiff::Timestamp::now().to_string())
            .bind(id.to_string())
            .execute(&pool)
            .await
            .expect("seed archived_at");

        let mut conn = pool.acquire().await.expect("acquire");
        let warnings = check_postings(&mut conn, date(2022, 3, 3), &one_leg(id, "AUD"))
            .await
            .expect("check postings");

        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(
            matches!(warnings[0], Warning::PostingIntoArchivedAccount { .. }),
            "{warnings:?}"
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    #[expect(clippy::indexing_slicing, reason = "test with known length")]
    async fn a_quote_in_the_legs_own_commodity_warns(pool: sqlx::SqlitePool) {
        let accounts = crate::account::Service::new(pool.clone());
        let id = accounts
            .create()
            .name("Fees")
            .account_type(bc_models::AccountType::Expense)
            .call()
            .await
            .expect("create account");
        let posting = Posting::builder()
            .id(PostingId::new())
            .account_id(id.clone())
            .amount(Amount::new(dec!(7.85), "AUD"))
            .price(Quote::PerUnit(Amount::new(dec!(332), "AUD")))
            .build();

        let mut conn = pool.acquire().await.expect("acquire");
        let warnings = check_postings(&mut conn, date(2022, 3, 3), &[posting])
            .await
            .expect("check postings");

        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(
            warnings[0],
            Warning::QuoteInOwnCommodity {
                account_id: id,
                account_path: "Fees".to_owned(),
                commodity_code: "AUD".to_owned(),
            }
        );
        assert_eq!(
            warnings[0].to_string(),
            "Fees is quoted in AUD, its own commodity"
        );
    }

    /// The cost is what the weight uses when both are stated, so it is the
    /// cost, not the price, that the warning checks.
    #[sqlx::test(migrations = "./migrations")]
    #[expect(clippy::indexing_slicing, reason = "test with known length")]
    async fn a_cost_in_the_legs_own_commodity_warns(pool: sqlx::SqlitePool) {
        let accounts = crate::account::Service::new(pool.clone());
        let id = accounts
            .create()
            .name("Fees")
            .account_type(bc_models::AccountType::Expense)
            .call()
            .await
            .expect("create account");
        let posting = Posting::builder()
            .id(PostingId::new())
            .account_id(id.clone())
            .amount(Amount::new(dec!(2), "USD"))
            .cost(
                Cost::builder()
                    .basis(Quote::Total(Amount::new(dec!(3), "USD")))
                    .build(),
            )
            .price(Quote::PerUnit(Amount::new(dec!(1.5), "AUD")))
            .build();

        let mut conn = pool.acquire().await.expect("acquire");
        let warnings = check_postings(&mut conn, date(2022, 3, 3), &[posting])
            .await
            .expect("check postings");

        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(
            warnings[0],
            Warning::QuoteInOwnCommodity {
                account_id: id,
                account_path: "Fees".to_owned(),
                commodity_code: "USD".to_owned(),
            }
        );
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_quote_in_another_commodity_is_silent(pool: sqlx::SqlitePool) {
        let accounts = crate::account::Service::new(pool.clone());
        let id = accounts
            .create()
            .name("Fees")
            .account_type(bc_models::AccountType::Expense)
            .call()
            .await
            .expect("create account");
        let posting = Posting::builder()
            .id(PostingId::new())
            .account_id(id)
            .amount(Amount::new(dec!(4), "USD"))
            .price(Quote::Total(Amount::new(dec!(6.37), "AUD")))
            .build();

        let mut conn = pool.acquire().await.expect("acquire");
        let warnings = check_postings(&mut conn, date(2022, 3, 3), &[posting])
            .await
            .expect("check postings");

        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_archived_account_outside_its_life_warns_twice(pool: sqlx::SqlitePool) {
        let accounts = crate::account::Service::new(pool.clone());
        let id = accounts
            .create()
            .name("Checking")
            .account_type(bc_models::AccountType::Asset)
            .opened_on(date(2020, 1, 1))
            .call()
            .await
            .expect("create account");
        sqlx::query("UPDATE accounts SET closed_on = ?1, archived_at = ?2 WHERE id = ?3")
            .bind("2024-06-30")
            .bind(jiff::Timestamp::now().to_string())
            .bind(id.to_string())
            .execute(&pool)
            .await
            .expect("seed closed_on and archived_at");

        let mut conn = pool.acquire().await.expect("acquire");
        let warnings = check_postings(&mut conn, date(2025, 1, 15), &one_leg(id, "AUD"))
            .await
            .expect("check postings");

        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(
            warnings
                .iter()
                .any(|w| matches!(w, Warning::PostingIntoArchivedAccount { .. })),
            "{warnings:?}"
        );
        assert!(
            warnings
                .iter()
                .any(|w| matches!(w, Warning::PostingAfterAccountClosed { .. })),
            "{warnings:?}"
        );
    }

    /// A single elided-leg posting list against `account` — no amount, so the
    /// commodity check has nothing to compare.
    fn one_elided_leg(account: bc_models::AccountId) -> Vec<Posting> {
        vec![
            Posting::builder()
                .id(PostingId::new())
                .account_id(account)
                .build(),
        ]
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_elided_posting_skips_the_commodity_check_only(pool: sqlx::SqlitePool) {
        let (aud, _btc) = seed_commodities(&pool).await;
        let accounts = crate::account::Service::new(pool.clone());
        let id = accounts
            .create()
            .name("Checking")
            .account_type(bc_models::AccountType::Asset)
            .commodity_ids(&[aud])
            .opened_on(date(2020, 1, 1))
            .call()
            .await
            .expect("create account");
        sqlx::query("UPDATE accounts SET archived_at = ?1 WHERE id = ?2")
            .bind(jiff::Timestamp::now().to_string())
            .bind(id.to_string())
            .execute(&pool)
            .await
            .expect("seed archived_at");

        let mut conn = pool.acquire().await.expect("acquire");
        let warnings = check_postings(&mut conn, date(2019, 5, 1), &one_elided_leg(id))
            .await
            .expect("check postings");

        // The archived and pre-opening checks fire; the commodity check has no
        // amount to inspect and stays silent.
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(
            warnings
                .iter()
                .any(|w| matches!(w, Warning::PostingIntoArchivedAccount { .. })),
            "{warnings:?}"
        );
        assert!(
            warnings
                .iter()
                .any(|w| matches!(w, Warning::PostingBeforeAccountOpened { .. })),
            "{warnings:?}"
        );
        assert!(
            !warnings
                .iter()
                .any(|w| matches!(w, Warning::CommodityOutsideAccountList { .. })),
            "{warnings:?}"
        );
    }

    /// A leg of `value` in `code`, with an optional price.
    fn leg(value: Decimal, code: &str, price: Option<Quote>) -> Posting {
        Posting::builder()
            .id(PostingId::new())
            .account_id(AccountId::new())
            .amount(Amount::new(value, code))
            .maybe_price(price)
            .build()
    }

    /// An AUD leg of `value`.
    fn aud(value: Decimal) -> Posting {
        leg(value, "AUD", None)
    }

    /// Two shares sold at A$150, held at a cost of A$105.
    fn share_sale() -> Posting {
        Posting::builder()
            .id(PostingId::new())
            .account_id(AccountId::new())
            .amount(Amount::new(dec!(-2), "AAPL"))
            .cost(
                Cost::builder()
                    .basis(Quote::PerUnit(Amount::new(dec!(105), "AUD")))
                    .build(),
            )
            .price(Quote::PerUnit(Amount::new(dec!(150), "AUD")))
            .build()
    }

    /// A leg whose amount is elided.
    fn elided() -> Posting {
        Posting::builder()
            .id(PostingId::new())
            .account_id(AccountId::new())
            .build()
    }

    #[rstest]
    #[case::balanced(vec![aud(dec!(5)), aud(dec!(-5))], None)]
    #[case::one_sided(vec![aud(dec!(-50.00))], Some("unbalanced by -50.00 AUD"))]
    #[case::each_commodity(
        vec![aud(dec!(6)), leg(dec!(-4), "USD", None), aud(dec!(-5))],
        Some("unbalanced by 1 AUD, -4 USD")
    )]
    #[case::a_price_weighs(
        vec![leg(dec!(4), "USD", Some(Quote::Total(Amount::new(dec!(6.37), "AUD")))), aud(dec!(-6.37))],
        None
    )]
    #[case::a_cost_outweighs_a_price(
        vec![share_sale(), aud(dec!(300))],
        Some("unbalanced by 90 AUD")
    )]
    #[case::an_elided_leg_absorbs_the_rest(
        vec![aud(dec!(6)), leg(dec!(4), "USD", None), elided()],
        None
    )]
    #[case::out_of_range(
        vec![aud(Decimal::MAX), aud(Decimal::MAX)],
        Some("unbalanced by more than can be added up")
    )]
    fn check_balance_names_what_is_left_over(
        #[case] postings: Vec<Posting>,
        #[case] expected: Option<&str>,
    ) {
        let message = check_balance(&postings).map(|w| w.to_string());
        assert_eq!(message.as_deref(), expected);
    }

    #[test]
    fn clean_carries_no_warnings() {
        let warned = Warned::clean(7_u32);
        assert_eq!(warned.value, 7);
        assert_eq!(warned.warnings, []);
    }

    #[test]
    fn into_inner_discards_warnings() {
        let warned = Warned::new(
            7_u32,
            vec![Warning::PostingIntoArchivedAccount {
                account_id: bc_models::AccountId::new(),
                account_path: "Assets:BankA:Checking".to_owned(),
            }],
        );
        assert_eq!(warned.into_inner(), 7);
    }

    #[test]
    fn warning_display_names_the_account_and_the_dates() {
        let warning = Warning::PostingBeforeAccountOpened {
            account_id: bc_models::AccountId::new(),
            account_path: "Assets:BankA:Checking".to_owned(),
            date: date(2019, 5, 1),
            opened_on: date(2020, 1, 1),
        };
        let rendered = warning.to_string();
        assert!(rendered.contains("Assets:BankA:Checking"), "{rendered}");
        assert!(rendered.contains("2019-05-01"), "{rendered}");
        assert!(rendered.contains("2020-01-01"), "{rendered}");
    }

    #[test]
    fn declaration_warnings_display() {
        let id = bc_models::AccountId::new();
        let mut lines: Vec<String> = [
            (DeclaredField::OpenedOn, "2020-01-01", "2021-02-03"),
            (DeclaredField::ClosedOn, "2020-01-01", "2021-02-03"),
            (DeclaredField::Commodities, "XTS", "AUD, XTS"),
        ]
        .into_iter()
        .map(|(field, stored, declared)| {
            Warning::DeclarationConflict {
                account_id: id.clone(),
                account_path: "Assets:Bank:Checking".to_owned(),
                field,
                stored: stored.to_owned(),
                declared: declared.to_owned(),
            }
            .to_string()
        })
        .collect();
        lines.push(
            Warning::DeclarationNotApplied {
                account_id: id,
                account_path: "Assets:Bank".to_owned(),
                reason: "has open children".to_owned(),
            }
            .to_string(),
        );
        insta::assert_snapshot!(lines.join("\n"));
    }
}
