// Editor-friendly working-buffer model for the editable transaction view.
//
// Mirrors the [`bc_api::Transaction`] shape but uses parse-in-progress string
// fields so an in-flight edit (a half-typed amount, a malformed date) is always
// representable. Conversion back to a [`bc_api::EditTransaction`] (with real
// parsing and validation) lives in [`Self::to_edit_transaction`].
//
// Public items are used by the UI layer and tested extensively. When compiling
// to wasm32-unknown-unknown, tests are excluded, making items appear unused to
// clippy on that target only.

use core::fmt;

use bc_api::AccountRef;
use bc_api::Amount;
use bc_api::CommodityInfo;
use bc_api::Cost;
use bc_api::EditPosting;
use bc_api::EditTransaction;
use bc_api::NewPosting;
use bc_api::NewTransaction;
use bc_api::Posting;
use bc_api::Quote;
use bc_api::Reconciliation;
use bc_api::TagInfo;
use bc_api::Transaction;
use bc_query::currency::MarkerError;
use bc_query::currency::resolve_marker;
use bc_query::currency::split_marked_amount;
use rust_decimal::Decimal;

use crate::components::meta_editor::model::MetaRow;
use crate::components::meta_editor::model::emit_rows;
use crate::components::meta_editor::model::push_blank_row;
use crate::components::meta_editor::model::rows_from_entries;
#[cfg(target_arch = "wasm32")]
use crate::components::num::format_amount;
#[cfg(target_arch = "wasm32")]
use crate::components::num::meta::display_meta_for;
use crate::components::transaction_row::cost::lift_cost_block;
use crate::pending_warnings::SaveWarning;

/// A single posting in the working buffer.
///
/// `amount` is the raw text the user is editing; an empty (whitespace-only)
/// value marks an elided leg whose amount is inferred to balance.
#[derive(Clone, Debug, PartialEq)]
#[expect(clippy::module_name_repetitions, reason = "name is correct per spec")]
pub struct EditablePosting {
    /// Existing posting ID, or `None` for a newly added leg.
    pub id: Option<String>,
    /// Stable per-row identity for keyed rendering; not persisted.
    pub uid: u64,
    /// Account this posting hits.
    pub account_id: String,
    /// Account display name (for the read view and picker label).
    pub account_name: String,
    /// Raw amount text; empty means elided.
    pub amount: String,
    /// ISO currency code for `amount`.
    pub currency: String,
    /// The backend's derived residual for this leg at load time, one entry per
    /// commodity, empty when there is none (a concrete amount, an ambiguous
    /// elision, or a zero residual). Never sent back to the backend — used only
    /// to seed the pristine ghost display in [`ghost_amounts`]; superseded by
    /// client-side derivation via [`derive_balance`] once the buffer is dirty.
    pub derived_residual: Vec<Amount>,
    /// Typed key-value metadata rows in display order.
    pub metadata: Vec<MetaRow>,
    /// Tags attached to this posting itself; transaction-level tags are not
    /// repeated here.
    pub tags: Vec<TagInfo>,
    /// Accrual spread start date, if set.
    pub spread_from: Option<jiff::civil::Date>,
    /// Accrual spread end date, if set.
    pub spread_until: Option<jiff::civil::Date>,
    /// Cost basis (`{}` / `{{}}`), edited through the cost chip, or `None`.
    pub cost: Option<Cost>,
    /// The cost chip's parse error while its buffers do not describe a cost.
    ///
    /// `cost` keeps the last valid basis meanwhile, so this is what stops
    /// [`EditableTransaction::to_edit_transaction`] and [`derive_balance`]
    /// from treating the stale value as the leg's cost.
    pub cost_error: Option<String>,
}

impl EditablePosting {
    /// Builds an [`EditablePosting`] from a read-model [`Posting`].
    ///
    /// # Arguments
    ///
    /// * `p` - The source posting.
    /// * `uid` - Stable per-row identity for keyed rendering.
    ///
    /// # Returns
    ///
    /// The editor-friendly posting; elided legs map to an empty `amount`. The
    /// write path is unaffected by a `Derived`/`Ambiguous` source amount — it
    /// is never written back, so a load-then-save round trip still nulls the
    /// leg out (see [`Self::derived_residual`]).
    #[must_use = "returns the editable copy; `p` is left unchanged"]
    pub fn from_posting(p: &Posting, uid: u64) -> Self {
        Self {
            id: Some(p.id.clone()),
            uid,
            account_id: p.account.id.clone(),
            account_name: p.account.name.clone(),
            amount: p.amount.stored().map_or_else(String::new, |stored| {
                let mut s = format!("{} {}", stored.currency_code, stored.value);
                if let Some(q) = &p.price {
                    // `Quote` is `#[non_exhaustive]`; a future variant renders
                    // no price rather than failing to compile.
                    let marker_amount = match q {
                        Quote::PerUnit(price) => Some(("@", price)),
                        Quote::Total(price) => Some(("@@", price)),
                        _ => None,
                    };
                    if let Some((marker, price)) = marker_amount {
                        #[expect(
                            clippy::format_push_string,
                            reason = "one small append; `write!` would need an infallible-Result dance for no benefit"
                        )]
                        s.push_str(&format!(" {marker} {} {}", price.currency_code, price.value));
                    }
                }
                s
            }),
            currency: p
                .amount
                .stored()
                .map_or_else(String::new, |a| a.currency_code.clone()),
            derived_residual: match &p.amount {
                bc_api::PostingAmount::Derived(amounts) => amounts.clone(),
                // `Stored` carries no residual; `Ambiguous` has none
                // attributable to this single leg; any future variant is
                // treated the same way until it is handled explicitly. The
                // named variants are listed alongside the wildcard because
                // `clippy::wildcard_enum_match_arm` requires it.
                bc_api::PostingAmount::Stored(_) | bc_api::PostingAmount::Ambiguous | _ => {
                    Vec::new()
                }
            },
            metadata: rows_from_entries(&p.metadata),
            tags: p.tags.clone(),
            spread_from: p.spread_from,
            spread_until: p.spread_until,
            cost: p.cost.clone(),
            cost_error: None,
        }
    }

    /// Returns whether this posting's amount is elided (inferred to balance).
    ///
    /// # Returns
    ///
    /// `true` when the raw amount text is empty or whitespace.
    #[must_use = "returns whether the amount is left to be inferred"]
    pub fn is_elided(&self) -> bool {
        self.amount.trim().is_empty()
    }

    /// Parses the leg's amount box, reading a bare number in the leg's currency.
    ///
    /// A marker in the box wins. A box without one (`12.50`, `-5 @ A$3`) is
    /// read as if prefixed with `currency`; an empty `currency` keeps
    /// [`parse_leg`]'s missing-marker error.
    ///
    /// # Arguments
    ///
    /// * `currencies` - The set of known commodities used to resolve markers.
    ///
    /// # Returns
    ///
    /// The parsed units and price.
    ///
    /// # Errors
    ///
    /// The [`parse_leg`] message for the box as typed.
    pub fn parse_amount(&self, currencies: &[CommodityInfo]) -> Result<ParsedLeg, String> {
        parse_leg(currencies, &self.amount).or_else(|err| {
            let code = self.currency.trim();
            if code.is_empty() || leading_marker_guess(&self.amount).is_some() {
                return Err(err);
            }
            parse_leg(currencies, &format!("{code} {}", self.amount.trim())).map_err(|_retry| err)
        })
    }
}

/// The full working buffer for an in-progress edit.
#[derive(Clone, Debug, PartialEq)]
#[expect(clippy::module_name_repetitions, reason = "name is correct per spec")]
pub struct EditableTransaction {
    /// Stable transaction ID (immutable).
    pub id: String,
    /// Raw date text (`YYYY-MM-DD`).
    pub date: String,
    /// Free-text description.
    pub description: String,
    /// Typed key-value metadata rows in display order.
    ///
    /// Absorbs what were the payee, note and extra-date fields. A row the editor
    /// has no control for still round-trips: it re-emits the entry it loaded
    /// with, untouched.
    pub metadata: Vec<MetaRow>,
    /// Reconciliation status (immutable in this view; echoed back unchanged).
    pub reconciliation: Reconciliation,
    /// Tags attached to the transaction itself, not to any posting.
    pub tags: Vec<TagInfo>,
    /// All postings in display order.
    pub postings: Vec<EditablePosting>,
}

impl From<&Transaction> for EditableTransaction {
    /// Builds an [`EditableTransaction`] from a read-model [`Transaction`].
    ///
    /// # Arguments
    ///
    /// * `tx` - The source transaction.
    ///
    /// # Returns
    ///
    /// The working buffer seeded from `tx`.
    fn from(tx: &Transaction) -> Self {
        Self {
            id: tx.id.clone(),
            date: tx.date.to_string(),
            description: tx.description.clone(),
            metadata: rows_from_entries(&tx.metadata),
            reconciliation: tx.reconciliation,
            tags: tx.tags.clone(),
            postings: tx
                .postings
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    EditablePosting::from_posting(p, u64::try_from(i).unwrap_or(u64::MAX))
                })
                .collect(),
        }
    }
}

impl EditableTransaction {
    /// Returns the currency of the first posting carrying a concrete amount.
    ///
    /// Used to seed the currency of newly added legs.
    ///
    /// # Returns
    ///
    /// The first present-amount currency code, or an empty string if none.
    #[must_use = "returns the currency to seed new legs with"]
    pub fn default_currency(&self) -> String {
        self.postings
            .iter()
            .find(|p| !p.is_elided())
            .map_or_default(|p| p.currency.clone())
    }

    /// Appends a blank posting seeded with the buffer's default currency and a
    /// fresh `uid` (max existing + 1), returning the new uid.
    ///
    /// # Returns
    ///
    /// The `uid` assigned to the new posting.
    pub fn push_blank_posting(&mut self) -> u64 {
        let uid = self
            .postings
            .iter()
            .map(|p| p.uid)
            .max()
            .map_or(0, |m| m.saturating_add(1));
        let currency = self.default_currency();
        self.postings.push(EditablePosting {
            id: None,
            uid,
            account_id: String::new(),
            account_name: String::new(),
            amount: String::new(),
            currency,
            derived_residual: Vec::new(),
            metadata: Vec::new(),
            tags: vec![],
            spread_from: None,
            spread_until: None,
            cost: None,
            cost_error: None,
        });
        uid
    }

    /// Serialises the working buffer into a [`EditTransaction`] for submission.
    ///
    /// # Arguments
    ///
    /// * `currencies` - The set of known commodities used to resolve amount markers.
    ///
    /// # Returns
    ///
    /// The desired transaction state.
    ///
    /// # Errors
    ///
    /// Returns [`EditError`] when the date or an amount fails to parse (including
    /// when the amount marker is missing or unknown), a posting has no account,
    /// or more than one leg is elided. An unbalanced (but otherwise representable)
    /// transaction is **not** an error.
    pub fn to_edit_transaction(
        &self,
        currencies: &[CommodityInfo],
    ) -> Result<EditTransaction, EditError> {
        let (date, postings) = self.parse_for_write(currencies)?;
        Ok(EditTransaction::new(
            self.id.clone(),
            date,
            self.description.clone(),
            emit_rows(&self.metadata),
            self.reconciliation,
            self.tags.clone(),
            postings,
        ))
    }

    /// Serialises the working buffer into a [`NewTransaction`] for creation.
    ///
    /// # Arguments
    ///
    /// * `currencies` - The set of known commodities used to resolve amount markers.
    ///
    /// # Returns
    ///
    /// The transaction to create; a single blank amount stays elided.
    ///
    /// # Errors
    ///
    /// The same conditions as [`Self::to_edit_transaction`].
    pub fn to_new_transaction(
        &self,
        currencies: &[CommodityInfo],
    ) -> Result<NewTransaction, EditError> {
        let (date, postings) = self.parse_for_write(currencies)?;
        Ok(NewTransaction::new(
            date,
            self.description.clone(),
            emit_rows(&self.metadata),
            self.reconciliation,
            self.tags.clone(),
            postings
                .into_iter()
                .map(|p| {
                    NewPosting::new(
                        p.account_id,
                        p.amount,
                        p.metadata,
                        p.tags,
                        p.spread_from,
                        p.spread_until,
                    )
                    .with_price(p.price)
                    .with_cost(p.cost)
                })
                .collect(),
        ))
    }

    /// Parses the date and every leg, shared by both write conversions.
    fn parse_for_write(
        &self,
        currencies: &[CommodityInfo],
    ) -> Result<(jiff::civil::Date, Vec<EditPosting>), EditError> {
        let date = self
            .date
            .trim()
            .parse::<jiff::civil::Date>()
            .map_err(|e| EditError::Date(e.to_string()))?;

        let mut elided = 0_usize;
        let mut postings = Vec::with_capacity(self.postings.len());
        for (index, p) in self.postings.iter().enumerate() {
            if p.account_id.trim().is_empty() {
                return Err(EditError::MissingAccount { index });
            }
            if let Some(message) = &p.cost_error {
                return Err(EditError::Cost {
                    index,
                    message: message.clone(),
                });
            }
            let (amount, price) = if p.is_elided() {
                elided = elided.saturating_add(1);
                (None, None)
            } else {
                let leg = p
                    .parse_amount(currencies)
                    .map_err(|message| EditError::Amount { index, message })?;
                (Some(Amount::new(leg.value, leg.code)), leg.price)
            };
            postings.push(
                EditPosting::new(
                    p.id.clone(),
                    p.account_id.clone(),
                    amount,
                    emit_rows(&p.metadata),
                    p.tags.clone(),
                    p.spread_from,
                    p.spread_until,
                )
                .with_price(price)
                .with_cost(p.cost.clone()),
            );
        }
        if elided >= 2 {
            return Err(EditError::Ambiguous);
        }
        Ok((date, postings))
    }

    /// Builds the buffer for a transaction that does not exist yet.
    ///
    /// # Arguments
    ///
    /// * `seed` - Account for the first leg, or `None` for two blank legs.
    /// * `currency` - Currency seeded onto the first leg when there is a seed.
    /// * `today` - The draft's date.
    ///
    /// # Returns
    ///
    /// An unreconciled draft with an empty `payee` metadata row and two legs.
    #[must_use = "returns an unsaved draft; nothing is written to the ledger"]
    pub fn new_draft(seed: Option<&AccountRef>, currency: &str, today: jiff::civil::Date) -> Self {
        let mut metadata = Vec::new();
        push_blank_row(&mut metadata, currency);
        if let Some(draft) = metadata.first_mut().and_then(|row| row.draft.as_mut()) {
            "payee".clone_into(&mut draft.key);
        }
        let mut draft = Self {
            id: String::new(),
            date: today.to_string(),
            description: String::new(),
            metadata,
            reconciliation: Reconciliation::Unreconciled,
            tags: Vec::new(),
            postings: Vec::new(),
        };
        draft.push_blank_posting();
        if let Some(account) = seed
            && let Some(leg) = draft.postings.first_mut()
        {
            leg.account_id.clone_from(&account.id);
            leg.account_name.clone_from(&account.name);
            currency.clone_into(&mut leg.currency);
        }
        draft.push_blank_posting();
        draft
    }

    /// Describes an [`EditError`] naming the leg it concerns.
    ///
    /// A leg-indexed error reads `Leg {n} ({account}): {detail}` with `n`
    /// counted from 1, dropping the parenthesis when the leg has no account
    /// name. `Date` and `Ambiguous` keep their [`fmt::Display`] text.
    ///
    /// # Arguments
    ///
    /// * `err` - The error from a conversion of this buffer.
    #[must_use = "returns the error message for the caller to show"]
    pub fn describe_error(&self, err: &EditError) -> String {
        let (index, detail) = match err {
            EditError::Amount { index, message } => (*index, message.clone()),
            EditError::Cost { index, message } => (*index, format!("cost: {message}")),
            EditError::MissingAccount { index } => (*index, "no account".to_owned()),
            EditError::MissingCurrency { index } => (*index, "no currency".to_owned()),
            EditError::Date(_) | EditError::Ambiguous => return err.to_string(),
        };
        let n = index.saturating_add(1);
        match self.postings.get(index).map(|p| p.account_name.as_str()) {
            Some(name) if !name.is_empty() => format!("Leg {n} ({name}): {detail}"),
            Some(_) | None => format!("Leg {n}: {detail}"),
        }
    }
}

/// The advisory warning for an unbalanced buffer, or `None` for any other state.
///
/// # Arguments
///
/// * `state` - The buffer's [`BalanceState`].
/// * `currencies` - The served commodity set, for amount formatting.
#[must_use = "returns the warning; it is not raised by this call"]
pub fn unbalanced_warning(
    state: &BalanceState,
    currencies: &[CommodityInfo],
) -> Option<SaveWarning> {
    let BalanceState::Unbalanced { delta } = state else {
        return None;
    };
    let rendered = render_amounts(delta, currencies);
    Some(SaveWarning {
        account_id: None,
        message: format!("unbalanced by {rendered}"),
    })
}

/// Renders amounts as the balance line does: each with its own display
/// metadata, joined by `, `, with nothing summed across commodities.
///
/// The `num` formatter exists only on `wasm32`, so native builds (the test
/// binary) fall back to the plain decimal and code.
///
/// # Arguments
///
/// * `amounts` - The amounts to render.
/// * `currencies` - The served commodity set, for symbols and decimals.
#[cfg(target_arch = "wasm32")]
#[must_use = "returns the joined amounts text without displaying it"]
pub fn render_amounts(amounts: &[Amount], currencies: &[CommodityInfo]) -> String {
    amounts
        .iter()
        .map(|a| format_amount(&a.value, &display_meta_for(&a.currency_code, currencies)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Native fallback for [`render_amounts`].
#[cfg(not(target_arch = "wasm32"))]
#[must_use = "returns the joined amounts text without displaying it"]
pub fn render_amounts(amounts: &[Amount], _currencies: &[CommodityInfo]) -> String {
    amounts
        .iter()
        .map(|a| format!("{} {}", a.value, a.currency_code))
        .collect::<Vec<_>>()
        .join(", ")
}

/// A parsed amount box: units, their currency, and an optional price.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedLeg {
    /// The units, signed.
    pub value: Decimal,
    /// Canonical currency code of the units.
    pub code: String,
    /// Price annotation (`@` per unit, `@@` total), if typed.
    pub price: Option<Quote>,
}

/// Parses the amount box: a marked amount, then optionally `@@` or `@` and
/// a second marked amount.
///
/// Requires a resolvable currency marker on each amount (`$100`, `AUD 100`,
/// `100 AUD`); a bare number is an error. The numeric parts may carry
/// comma/space grouping. A cost block is never accepted here — the cost chip
/// is its only editor.
///
/// # Arguments
///
/// * `currencies` - The set of known commodities to match against.
/// * `input` - The raw amount-box text.
///
/// # Returns
///
/// The parsed units and price.
///
/// # Errors
///
/// Returns a human-readable message when a marker is missing/unknown/ambiguous,
/// a number does not parse, the price is negative or missing after `@`, the
/// text holds a cost block (naming what is wrong with a malformed one), or
/// anything follows the price.
pub fn parse_leg(currencies: &[CommodityInfo], input: &str) -> Result<ParsedLeg, String> {
    if let Some(lifted) = lift_cost_block(input) {
        // A well-formed block is lifted into the chip as it is typed, so one
        // that reaches here is malformed, or sits in a buffer seeded with it.
        return Err(lifted
            .err()
            .unwrap_or_else(|| "set the cost with the { cost chip".to_owned()));
    }
    let (units_text, price_part) = match input.split_once("@@") {
        Some((u, rest)) => (u, Some((true, rest))),
        None => match input.split_once('@') {
            Some((u, rest)) => (u, Some((false, rest))),
            None => (input, None),
        },
    };
    let (value, code) = parse_marked_amount(currencies, units_text)?;
    let price = match price_part {
        None => None,
        Some((is_total, rest)) => {
            if rest.trim().is_empty() {
                return Err("price needs an amount (e.g. @ A$300)".to_owned());
            }
            if let Some(at) = rest.find('@') {
                #[expect(
                    clippy::string_slice,
                    reason = "`at` is the byte index of an ASCII '@'"
                )]
                let tail = rest[at..].trim();
                return Err(format!("unexpected '{tail}' after the price"));
            }
            let (p_value, p_code) = parse_marked_amount(currencies, rest)?;
            if p_value.is_sign_negative() {
                return Err("negative price not allowed".to_owned());
            }
            let amount = Amount::new(p_value, p_code);
            Some(if is_total {
                Quote::Total(amount)
            } else {
                Quote::PerUnit(amount)
            })
        }
    };
    Ok(ParsedLeg { value, code, price })
}

/// Guesses the marker a caller was attempting when [`split_marked_amount`]
/// gives up entirely (`MarkerError::Missing`): the run of non-numeric
/// characters leading the (optionally signed) input, if any.
///
/// `split_marked_amount` only accepts a glued marker immediately followed by
/// a number, so a *registered* marker typed alone (`"AAPL"`, mid-edit, no
/// amount yet) falls through to `Missing` exactly like a *genuinely
/// unregistered* one (`"X$6.37"`) — this only extracts the candidate text;
/// [`parse_marked_amount`] then runs it back through [`resolve_marker`] to
/// tell the two apart. A bare number (`6.37`) has no such prefix.
fn leading_marker_guess(input: &str) -> Option<&str> {
    let trimmed = input.trim();
    let unsigned = trimmed.trim_prefix(['-', '+']);
    let end = unsigned
        .char_indices()
        .find(|&(_, c)| c.is_ascii_digit() || c == '.')
        .map_or(unsigned.len(), |(i, _)| i);
    #[expect(
        clippy::string_slice,
        reason = "`end` is a char boundary: either `unsigned.len()` or the byte index of an ASCII digit/dot"
    )]
    let prefix = unsigned[..end].trim();
    if prefix.is_empty() {
        None
    } else {
        Some(prefix)
    }
}

/// Parses one marked amount into `(value, canonical_code)`.
///
/// Shared by the amount box (units and price) and the cost chip's basis, so
/// every field that takes a marked amount reports the same messages.
///
/// # Arguments
///
/// * `currencies` - The set of known commodities used to resolve markers.
/// * `input` - The raw text, e.g. `A$105` or `AUD 105`.
///
/// # Returns
///
/// The value and the canonical currency code.
///
/// # Errors
///
/// A message naming the missing, unknown or ambiguous marker, `empty
/// amount`, or the decimal parse failure.
pub fn parse_marked_amount(
    currencies: &[CommodityInfo],
    input: &str,
) -> Result<(Decimal, String), String> {
    let (number, code) = split_marked_amount(currencies, input).map_err(|e| match e {
        MarkerError::Missing => {
            // `split_marked_amount` gave up on the whole input, not just a
            // marker — check whether it merely lacks an amount (a registered
            // marker typed alone) before naming a bad marker.
            match leading_marker_guess(input).map(|m| resolve_marker(currencies, m)) {
                Some(Err(MarkerError::Unknown(m))) => format!("unknown currency '{m}'"),
                None | Some(Ok(_) | Err(MarkerError::Missing | MarkerError::Ambiguous(_))) => {
                    "amount needs a currency (e.g. A$100)".to_owned()
                }
            }
        }
        MarkerError::Unknown(m) => format!("unknown currency '{m}'"),
        MarkerError::Ambiguous(m) => format!("ambiguous currency '{m}'"),
    })?;
    let cleaned: String = number
        .chars()
        .filter(|c| *c != ',' && !c.is_whitespace())
        .collect();
    if cleaned.is_empty() {
        return Err("empty amount".to_owned());
    }
    let value = cleaned.parse::<Decimal>().map_err(|e| e.to_string())?;
    Ok((value, code))
}

/// Weighs a working-buffer leg for balancing: cost beats price beats units.
///
/// # Arguments
///
/// * `p` - The leg.
/// * `currencies` - The set of known commodities used to resolve markers.
///
/// # Returns
///
/// `Ok(None)` for an elided leg; otherwise the weight.
///
/// # Errors
///
/// The `parse_leg` message when the amount box does not parse, or
/// `"amount overflows"` when a per-unit product overflows.
pub fn leg_weight(
    p: &EditablePosting,
    currencies: &[CommodityInfo],
) -> Result<Option<Amount>, String> {
    if p.is_elided() {
        return Ok(None);
    }
    let leg = p.parse_amount(currencies)?;
    let quote = p.cost.as_ref().map(|c| &c.basis).or(leg.price.as_ref());
    match quote {
        Some(q) => q
            .weigh(leg.value)
            .map(Some)
            .ok_or_else(|| "amount overflows".to_owned()),
        None => Ok(Some(Amount::new(leg.value, leg.code))),
    }
}

/// Parses a comma-separated tag buffer into a list of trimmed, non-empty tags.
///
/// Test-only helper.
#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
#[must_use = "returns the parsed tags; `input` is left unchanged"]
fn parse_tags(input: &str) -> Vec<String> {
    input
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

/// A hard error that prevents serialising the working buffer.
///
/// Only the genuinely unrepresentable is an error; an unbalanced transaction is
/// not (it commits with a warning).
#[derive(Clone, Debug, PartialEq)]
pub enum EditError {
    /// The transaction date does not parse.
    Date(String),
    /// A posting amount does not parse.
    Amount {
        /// Index of the offending posting.
        index: usize,
        /// Parser message.
        message: String,
    },
    /// A posting's cost chip holds text that does not describe a cost.
    Cost {
        /// Index of the offending posting.
        index: usize,
        /// Parser message.
        message: String,
    },
    /// A posting has no account selected.
    MissingAccount {
        /// Index of the offending posting.
        index: usize,
    },
    /// A present-amount posting has no currency.
    ///
    /// Kept for API compatibility; superseded by the marker requirement in
    /// [`parse_leg`] which errors before this variant can be constructed.
    #[expect(
        dead_code,
        reason = "marker requirement supersedes this path; kept for API safety"
    )]
    MissingCurrency {
        /// Index of the offending posting.
        index: usize,
    },
    /// More than one elided leg — the balancing remainder is ambiguous.
    Ambiguous,
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Date(m) => write!(f, "invalid date: {m}"),
            Self::Amount { index, message } => {
                write!(
                    f,
                    "invalid amount on posting {}: {message}",
                    index.saturating_add(1)
                )
            }
            Self::Cost { index, message } => {
                write!(f, "posting {} cost: {message}", index.saturating_add(1))
            }
            Self::MissingAccount { index } => {
                write!(f, "posting {} has no account", index.saturating_add(1))
            }
            Self::MissingCurrency { index } => {
                write!(f, "posting {} has no currency", index.saturating_add(1))
            }
            Self::Ambiguous => write!(f, "more than one leg has a blank amount"),
        }
    }
}

/// The balance state of a working buffer, for the live balance indicator.
#[derive(Clone, Debug, PartialEq)]
pub enum BalanceState {
    /// All concrete legs net to zero.
    Balanced,
    /// Exactly one elided leg; `remainder` is the value it will infer.
    Inferred {
        /// The amounts the elided leg will take to balance, one per commodity
        /// in first-seen order. Never empty and never holds a zero.
        remainder: Vec<Amount>,
    },
    /// All amounts present but they do not net to zero (commits with a warning).
    Unbalanced {
        /// The non-zero net per commodity (positive means a surplus), in
        /// first-seen order. Never empty and never holds a zero.
        delta: Vec<Amount>,
    },
    /// More than one elided leg — inference is ambiguous (hard error).
    Ambiguous,
    /// At least one concrete amount failed to parse (hard error).
    Invalid,
    /// No concrete amounts to balance against.
    Empty,
}

/// Derives the [`BalanceState`] of a working buffer.
///
/// Mirrors `bc_models::Transaction::balanced` semantics: two-or-more elided legs
/// are ambiguous; a single elided leg infers the remainder; otherwise the
/// concrete legs must net to zero.
///
/// Totals are the per-commodity sums of each leg's weight ([`leg_weight`]), so
/// a priced leg lands in its price commodity.
///
/// # Arguments
///
/// * `working` - The working buffer.
/// * `currencies` - The set of known commodities used to resolve amount markers.
///
/// # Returns
///
/// The derived balance state.
#[must_use = "returns the buffer's balance state and changes nothing"]
pub fn derive_balance(working: &EditableTransaction, currencies: &[CommodityInfo]) -> BalanceState {
    let elided = working.postings.iter().filter(|p| p.is_elided()).count();
    if elided >= 2 {
        return BalanceState::Ambiguous;
    }
    if working.postings.iter().any(|p| p.cost_error.is_some()) {
        return BalanceState::Invalid;
    }
    // Per-commodity running totals in first-seen order, mirroring `Balances`.
    let mut totals: Vec<(String, Decimal)> = Vec::new();
    let mut any = false;
    for p in working.postings.iter().filter(|p| !p.is_elided()) {
        match leg_weight(p, currencies) {
            Ok(Some(w)) => {
                match totals.iter_mut().find(|(c, _)| *c == w.currency_code) {
                    Some((_, running)) => *running = running.saturating_add(w.value),
                    None => totals.push((w.currency_code, w.value)),
                }
                any = true;
            }
            Ok(None) | Err(_) => return BalanceState::Invalid,
        }
    }
    if !any {
        return BalanceState::Empty;
    }
    if elided == 1 {
        let remainder: Vec<Amount> = totals
            .into_iter()
            .filter(|(_, v)| !v.is_zero())
            .map(|(code, v)| Amount::new(Decimal::ZERO.saturating_sub(v), code))
            .collect();
        // Every commodity cancelled out: the elided leg absorbs nothing, but the
        // transaction still balances with it present.
        if remainder.is_empty() {
            return BalanceState::Balanced;
        }
        return BalanceState::Inferred { remainder };
    }
    let delta: Vec<Amount> = totals
        .into_iter()
        .filter(|(_, v)| !v.is_zero())
        .map(|(code, v)| Amount::new(v, code))
        .collect();
    if delta.is_empty() {
        BalanceState::Balanced
    } else {
        BalanceState::Unbalanced { delta }
    }
}

/// Returns the amount(s) to render as `uid`'s ghost/inferred display, or an
/// empty `Vec` when nothing should be shown.
///
/// While the working buffer is pristine (`dirty == false`), the backend's
/// [`EditablePosting::derived_residual`] — seeded at load time — is trusted
/// verbatim. Once the buffer is dirty, [`derive_balance`] takes over so the
/// display reflects the in-progress edit the backend has not seen; it derives
/// per commodity, so a multi-commodity residual survives the handover intact.
/// A stated (non-elided) posting, a zero or
/// ambiguous residual, or a balanced/unbalanced/invalid/empty working buffer
/// all yield an empty `Vec`.
///
/// # Arguments
///
/// * `working` - The working buffer.
/// * `dirty` - Whether `working` differs from its pristine snapshot.
/// * `uid` - The posting to compute a ghost display for.
/// * `currencies` - The set of known commodities used to resolve amount markers.
///
/// # Returns
///
/// The amount(s) to display, one per commodity; empty when there is nothing
/// to show.
#[must_use = "returns the ghost amounts for the caller to display"]
pub fn ghost_amounts(
    working: &EditableTransaction,
    dirty: bool,
    uid: u64,
    currencies: &[CommodityInfo],
) -> Vec<Amount> {
    let Some(p) = working.postings.iter().find(|p| p.uid == uid) else {
        return Vec::new();
    };
    if !p.is_elided() {
        return Vec::new();
    }
    if !dirty {
        return p.derived_residual.clone();
    }
    match derive_balance(working, currencies) {
        BalanceState::Inferred { remainder } => remainder,
        BalanceState::Balanced
        | BalanceState::Unbalanced { .. }
        | BalanceState::Ambiguous
        | BalanceState::Invalid
        | BalanceState::Empty => Vec::new(),
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
pub mod tests {
    use bc_api::AccountRef;
    use bc_api::Amount;
    use bc_api::CommodityInfo;
    use bc_api::Cost;
    use bc_api::Posting;
    use bc_api::PostingAmount;
    use bc_api::Quote;
    use bc_api::Reconciliation;
    use bc_api::TagInfo;
    use bc_api::Transaction;
    use jiff::civil::Date;
    use pretty_assertions::assert_eq;
    use pretty_assertions::assert_ne;
    use rstest::rstest;
    use rust_decimal::Decimal;

    use super::BalanceState;
    use super::EditError;
    use super::EditablePosting;
    use super::EditableTransaction;
    use super::derive_balance;
    use super::ghost_amounts;
    use super::leg_weight;
    use super::parse_leg;
    use super::parse_tags;
    use super::unbalanced_warning;
    use crate::components::meta_editor::model::MetaDraft;
    use crate::components::meta_editor::model::emit_rows;
    use crate::components::meta_editor::model::push_blank_row;
    use crate::components::meta_editor::model::rows_from_entries;

    /// A fake account id in the backend's shape; not a real account.
    const ACCOUNT_ID: &str = "account_00000000000000000000000000";

    /// A metadata list holding one entry of each of the seven types, one entry
    /// the store flagged, one under a key no registry snapshot would know, and a
    /// repeated key. Nothing here is real data.
    fn exotic_metadata() -> Vec<bc_api::MetaEntryDto> {
        use bc_api::MetaEntryDto;
        use bc_api::MetaValueDto;
        vec![
            MetaEntryDto::new("payee", MetaValueDto::Text("Generic Grocer".to_owned())),
            MetaEntryDto::new("invoice", MetaValueDto::Number(Decimal::new(150_250, 2))),
            MetaEntryDto::new("reimbursed", MetaValueDto::Boolean(true)),
            MetaEntryDto::new("cleared", MetaValueDto::Date(Date::constant(2026, 5, 2))),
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
            MetaEntryDto::flagged("cleared", "not-a-date"),
            MetaEntryDto::new("shipment", MetaValueDto::Text("in transit".to_owned())),
            MetaEntryDto::new("shipment", MetaValueDto::Text("delivered".to_owned())),
        ]
    }

    fn two_balanced_postings() -> Vec<Posting> {
        vec![
            Posting::new(
                "p1",
                AccountRef::new("checking", "Checking"),
                PostingAmount::Stored(Amount::new(Decimal::new(-8_420, 2), "AUD")),
                vec![],
                vec![],
                None,
                None,
            ),
            Posting::new(
                "p2",
                AccountRef::new("groceries", "Groceries"),
                PostingAmount::Stored(Amount::new(Decimal::new(8_420, 2), "AUD")),
                vec![],
                vec![],
                None,
                None,
            ),
        ]
    }

    /// A one-entry registry containing AUD with symbol "A$".
    fn registry() -> Vec<CommodityInfo> {
        vec![CommodityInfo::new(
            "c2",
            "AUD",
            Some("A$".to_owned()),
            vec![],
            2,
            true,
            false,
        )]
    }

    /// `registry()` plus USD, for the cross-commodity residual tests.
    fn registry_multi() -> Vec<CommodityInfo> {
        let mut r = registry();
        r.push(CommodityInfo::new(
            "c3",
            "USD",
            Some("US$".to_owned()),
            vec![],
            2,
            false,
            false,
        ));
        r
    }

    fn sample_tx() -> Transaction {
        Transaction::new(
            "tx-1",
            Date::constant(2026, 4, 30),
            "weekly shop",
            exotic_metadata(),
            Reconciliation::Unreconciled,
            vec![TagInfo::new("t-work", "work")],
            vec![
                Posting::new(
                    "p-1",
                    AccountRef::new("acct-checking", "Assets :: Checking"),
                    PostingAmount::Stored(Amount::new(Decimal::new(-8_420, 2), "AUD")),
                    vec![],
                    vec![],
                    None,
                    None,
                ),
                Posting::new(
                    "p-2",
                    AccountRef::new("acct-groceries", "Expenses :: Groceries"),
                    PostingAmount::Derived(vec![]),
                    exotic_metadata(),
                    vec![TagInfo::new("t-x", "tag-x")],
                    None,
                    None,
                ),
            ],
            vec![],
            true,
        )
    }

    /// A two-posting transaction with concrete AUD amounts on both legs.
    fn sample_two_posting_tx() -> Transaction {
        Transaction::new(
            "tx-2",
            Date::constant(2026, 4, 30),
            "weekly shop",
            vec![],
            Reconciliation::Unreconciled,
            vec![],
            vec![
                Posting::new(
                    "p-1",
                    AccountRef::new("acct-checking", "Assets :: Checking"),
                    PostingAmount::Stored(Amount::new(Decimal::new(-8_420, 2), "AUD")),
                    vec![],
                    vec![],
                    None,
                    None,
                ),
                Posting::new(
                    "p-2",
                    AccountRef::new("acct-groceries", "Expenses :: Groceries"),
                    PostingAmount::Stored(Amount::new(Decimal::new(8_420, 2), "AUD")),
                    vec![],
                    vec![],
                    None,
                    None,
                ),
            ],
            vec![],
            true,
        )
    }

    #[test]
    fn from_transaction_maps_scalars_and_postings() {
        let e = EditableTransaction::from(&sample_tx());
        assert_eq!(e.id, "tx-1");
        assert_eq!(e.date, "2026-04-30");
        assert_eq!(e.description, "weekly shop");
        assert_eq!(emit_rows(&e.metadata), exotic_metadata());
        assert_eq!(e.tags, vec![TagInfo::new("t-work", "work")]);
        assert_eq!(e.postings.len(), 2);
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test code with known length")]
    fn present_amount_posting_round_trips_fields() {
        let e = EditableTransaction::from(&sample_tx());
        let p = &e.postings[0];
        assert_eq!(p.id.as_deref(), Some("p-1"));
        assert_eq!(p.account_id, "acct-checking");
        assert_eq!(p.account_name, "Assets :: Checking");
        assert_eq!(p.amount, "AUD -84.20");
        assert_eq!(p.currency, "AUD");
        assert!(!p.is_elided());
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test code with known length")]
    fn elided_posting_has_blank_amount() {
        let e = EditableTransaction::from(&sample_tx());
        let p = &e.postings[1];
        assert_eq!(p.amount, "");
        assert!(p.is_elided());
        assert_eq!(emit_rows(&p.metadata), exotic_metadata());
        assert_eq!(p.tags, vec![TagInfo::new("t-x", "tag-x")]);
    }

    #[test]
    fn default_currency_is_first_present() {
        let e = EditableTransaction::from(&sample_tx());
        assert_eq!(e.default_currency(), "AUD");
    }

    #[test]
    fn from_posting_builds_editable_posting() {
        let p = Posting::new(
            "p-9",
            AccountRef::new("a", "A :: B"),
            PostingAmount::Stored(Amount::new(Decimal::new(1_250, 2), "USD")),
            vec![],
            vec![],
            Some(Date::constant(2026, 1, 1)),
            Some(Date::constant(2026, 1, 31)),
        );
        let ep = EditablePosting::from_posting(&p, 0);
        assert_eq!(ep.amount, "USD 12.50");
        assert_eq!(ep.currency, "USD");
        assert_eq!(ep.spread_from, Some(Date::constant(2026, 1, 1)));
        assert_eq!(ep.spread_until, Some(Date::constant(2026, 1, 31)));
    }

    fn ep(amount: &str, currency: &str) -> EditablePosting {
        EditablePosting {
            id: Some("p".to_owned()),
            uid: 0,
            account_id: "a".to_owned(),
            account_name: "A".to_owned(),
            amount: amount.to_owned(),
            currency: currency.to_owned(),
            derived_residual: vec![],
            metadata: vec![],
            tags: vec![],
            spread_from: None,
            spread_until: None,
            cost: None,
            cost_error: None,
        }
    }

    /// Registry entry for a non-ISO commodity with no symbol.
    fn registry_shares() -> Vec<CommodityInfo> {
        let mut r = registry();
        r.push(CommodityInfo::new(
            "c9",
            "AAPL",
            None,
            vec![],
            0,
            false,
            true,
        ));
        r
    }

    fn ep_cost(amount: &str, currency: &str, cost: Cost) -> EditablePosting {
        EditablePosting {
            cost: Some(cost),
            ..ep(amount, currency)
        }
    }

    fn per_unit_aud(cents: i64) -> Quote {
        Quote::PerUnit(Amount::new(Decimal::new(cents, 2), "AUD"))
    }

    /// Builds an elided [`EditablePosting`] (blank amount) seeded with a
    /// backend-derived residual, for [`ghost_amounts`] pristine-path tests.
    fn ep_derived(currency_amounts: Vec<Amount>) -> EditablePosting {
        EditablePosting {
            derived_residual: currency_amounts,
            ..ep("", "")
        }
    }

    fn et(postings: Vec<EditablePosting>) -> EditableTransaction {
        EditableTransaction {
            id: "tx".to_owned(),
            date: "2026-04-30".to_owned(),
            description: String::new(),
            metadata: vec![],
            reconciliation: Reconciliation::Unreconciled,
            tags: vec![],
            postings,
        }
    }

    #[test]
    #[expect(
        clippy::assertions_on_result_states,
        reason = "unwrap_err is banned in tests by config; is_err is the correct check here"
    )]
    fn parse_amount_handles_sign_commas_spaces() {
        assert_eq!(
            parse_leg(&registry(), "AUD -1,234.50").map(|l| l.value),
            Ok(Decimal::new(-123_450, 2))
        );
        assert_eq!(
            parse_leg(&registry(), "AUD 8420.00").map(|l| l.value),
            Ok(Decimal::new(842_000, 2))
        );
        assert!(parse_leg(&registry(), "").is_err());
        assert!(parse_leg(&registry(), "abc").is_err());
    }

    #[test]
    #[expect(
        clippy::assertions_on_result_states,
        reason = "is_err is the correct check for the missing-marker case"
    )]
    fn parse_amount_requires_marker() {
        assert!(parse_leg(&registry(), "100").is_err());
        assert_eq!(
            parse_leg(&registry(), "A$100").map(|l| (l.value, l.code)),
            Ok((rust_decimal::Decimal::new(100, 0), "AUD".to_owned()))
        );
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test code with known length")]
    #[expect(
        clippy::assertions_on_result_states,
        reason = "is_ok is the correct check for the round-trip case"
    )]
    fn from_transaction_seeds_marked_amount() {
        let t = sample_two_posting_tx();
        let e = EditableTransaction::from(&t);
        assert!(parse_leg(&registry(), &e.postings[0].amount).is_ok());
    }

    #[test]
    fn parse_leg_plain_amount_has_no_price() {
        let leg = parse_leg(&registry(), "AUD -1,234.50").expect("parses");
        assert_eq!(leg.value, Decimal::new(-123_450, 2));
        assert_eq!(leg.code, "AUD");
        assert_eq!(leg.price, None);
    }

    #[test]
    fn parse_leg_reads_a_total_price() {
        let leg = parse_leg(&registry_multi(), "US$4.00 @@ A$6.37").expect("parses");
        assert_eq!(leg.code, "USD");
        assert_eq!(
            leg.price,
            Some(Quote::Total(Amount::new(Decimal::new(637, 2), "AUD")))
        );
    }

    #[test]
    fn parse_leg_reads_a_per_unit_price() {
        let leg = parse_leg(&registry_multi(), "USD 4.00 @ AUD 1.59").expect("parses");
        assert_eq!(leg.price, Some(per_unit_aud(159)));
    }

    #[rstest]
    #[case::negative_price("US$4.00 @@ A$-6.37", "negative price not allowed")]
    #[case::missing_price_total("US$4.00 @@", "price needs an amount (e.g. @ A$300)")]
    #[case::missing_price_unit("US$4.00 @ ", "price needs an amount (e.g. @ A$300)")]
    #[case::cost_block("AAPL 2 {A$105}", "set the cost with the { cost chip")]
    #[case::unclosed_cost_block("AAPL 2 {A$105", "cost block needs a closing }")]
    #[case::two_prices("US$4.00 @ A$1.59 @ A$2", "unexpected '@ A$2' after the price")]
    #[case::unknown_price_marker("US$4.00 @@ X$6.37", "unknown currency 'X$'")]
    #[case::bare_price("US$4.00 @@ 6.37", "amount needs a currency (e.g. A$100)")]
    fn parse_leg_errors(#[case] input: &str, #[case] message: &str) {
        assert_eq!(parse_leg(&registry_multi(), input), Err(message.to_owned()));
    }

    #[test]
    fn parse_leg_registered_marker_alone_is_missing_amount_not_unknown() {
        // "AAPL" typed alone (mid-edit, no number yet) is a registered marker,
        // unlike the genuinely unregistered "X$" in `case::unknown_price_marker`
        // above — both fall through `split_marked_amount` to the same
        // `MarkerError::Missing`, but only the unregistered one should be
        // reported as an unknown currency.
        assert_eq!(
            parse_leg(&registry_shares(), "AAPL"),
            Err("amount needs a currency (e.g. A$100)".to_owned())
        );
    }

    #[test]
    fn leg_weight_prefers_cost_then_price_then_units() {
        let r = registry_shares();
        let costed = ep_cost(
            "AAPL 2",
            "AAPL",
            Cost::new(per_unit_aud(10_500), None, None),
        );
        assert_eq!(
            leg_weight(&costed, &r),
            Ok(Some(Amount::new(Decimal::new(21_000, 2), "AUD")))
        );
        let priced = ep("AAPL -2 @ A$150", "AAPL");
        assert_eq!(
            leg_weight(&priced, &r),
            Ok(Some(Amount::new(Decimal::new(-300, 0), "AUD")))
        );
        let plain = ep("AAPL 2", "AAPL");
        assert_eq!(
            leg_weight(&plain, &r),
            Ok(Some(Amount::new(Decimal::TWO, "AAPL")))
        );
        assert_eq!(leg_weight(&ep("", "AAPL"), &r), Ok(None));
    }

    #[test]
    fn balance_fx_shape_weighs_at_price() {
        let s = derive_balance(
            &et(vec![ep("US$4.00 @@ A$6.37", "USD"), ep("A$-6.37", "AUD")]),
            &registry_multi(),
        );
        assert_eq!(s, BalanceState::Balanced);
    }

    #[test]
    fn balance_crypto_shape_infers_gains_in_price_commodity() {
        let mut r = registry();
        r.push(CommodityInfo::new(
            "c8",
            "ETH",
            None,
            vec![],
            8,
            false,
            true,
        ));
        let s = derive_balance(
            &et(vec![
                ep("ETH -2 @ A$300", "ETH"),
                ep("A$500", "AUD"),
                ep("", "AUD"),
            ]),
            &r,
        );
        assert_eq!(
            s,
            BalanceState::Inferred {
                remainder: vec![Amount::new(Decimal::new(100, 0), "AUD")]
            }
        );
    }

    #[test]
    fn balance_sale_weighs_at_cost_not_price() {
        let r = registry_shares();
        let s = derive_balance(
            &et(vec![
                ep_cost(
                    "AAPL -2 @ A$150",
                    "AAPL",
                    Cost::new(per_unit_aud(10_500), None, None),
                ),
                ep("A$300", "AUD"),
                ep("", "AUD"),
            ]),
            &r,
        );
        assert_eq!(
            s,
            BalanceState::Inferred {
                remainder: vec![Amount::new(Decimal::new(-90, 0), "AUD")]
            }
        );
    }

    #[test]
    fn balance_overflowing_weight_is_invalid() {
        let r = registry_shares();
        let huge = ep_cost(
            "AAPL 2",
            "AAPL",
            Cost::new(Quote::PerUnit(Amount::new(Decimal::MAX, "AUD")), None, None),
        );
        assert_eq!(derive_balance(&et(vec![huge]), &r), BalanceState::Invalid);
    }

    #[test]
    fn parse_tags_splits_and_trims() {
        assert_eq!(
            parse_tags("work,  income "),
            vec!["work".to_owned(), "income".to_owned()]
        );
        assert_eq!(parse_tags("  "), Vec::<String>::new());
    }

    #[test]
    fn balance_zero_sum_is_balanced() {
        let s = derive_balance(
            &et(vec![ep("AUD -84.20", "AUD"), ep("AUD 84.20", "AUD")]),
            &registry(),
        );
        assert_eq!(s, BalanceState::Balanced);
    }

    #[test]
    fn balance_single_elided_infers_remainder() {
        let s = derive_balance(
            &et(vec![ep("AUD -84.20", "AUD"), ep("", "AUD")]),
            &registry(),
        );
        assert_eq!(
            s,
            BalanceState::Inferred {
                remainder: vec![Amount::new(Decimal::new(84_20, 2), "AUD")]
            }
        );
    }

    #[test]
    fn balance_two_elided_is_ambiguous() {
        let s = derive_balance(&et(vec![ep("", "AUD"), ep("", "AUD")]), &registry());
        assert_eq!(s, BalanceState::Ambiguous);
    }

    #[test]
    fn balance_nonzero_sum_is_unbalanced() {
        let s = derive_balance(
            &et(vec![ep("AUD -84.20", "AUD"), ep("AUD 80.00", "AUD")]),
            &registry(),
        );
        assert_eq!(
            s,
            BalanceState::Unbalanced {
                delta: vec![Amount::new(Decimal::new(-4_20, 2), "AUD")]
            }
        );
    }

    #[test]
    fn balance_unparsable_amount_is_invalid() {
        let s = derive_balance(
            &et(vec![ep("xx", "AUD"), ep("AUD 1.00", "AUD")]),
            &registry(),
        );
        assert_eq!(s, BalanceState::Invalid);
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test code with known length")]
    fn balance_cost_error_is_invalid() {
        let mut w = et(vec![ep("AUD 1.00", "AUD"), ep("AUD -1.00", "AUD")]);
        w.postings[0].cost_error = Some("unknown currency 'X$'".to_owned());
        assert_eq!(derive_balance(&w, &registry()), BalanceState::Invalid);
    }

    #[test]
    fn balance_no_concrete_amounts_is_empty() {
        let s = derive_balance(&et(vec![ep("", "AUD")]), &registry());
        assert_eq!(s, BalanceState::Empty);
    }

    #[test]
    fn ghost_amounts_pristine_single_commodity_shows_backend_value() {
        let residual = vec![Amount::new(Decimal::new(-8_420, 2), "AUD")];
        let w = et(vec![
            ep("AUD 84.20", "AUD"),
            EditablePosting {
                uid: 1,
                ..ep_derived(residual.clone())
            },
        ]);
        assert_eq!(ghost_amounts(&w, false, 1, &registry()), residual);
    }

    #[test]
    fn ghost_amounts_pristine_multi_commodity_shows_every_commodity() {
        let residual = vec![
            Amount::new(Decimal::new(-8_420, 2), "AUD"),
            Amount::new(Decimal::new(-1_000, 2), "USD"),
        ];
        let w = et(vec![EditablePosting {
            uid: 1,
            ..ep_derived(residual.clone())
        }]);
        assert_eq!(ghost_amounts(&w, false, 1, &registry()), residual);
    }

    #[test]
    fn balance_multi_commodity_infers_one_remainder_per_commodity() {
        let s = derive_balance(
            &et(vec![
                ep("AUD 84.20", "AUD"),
                ep("USD 10.00", "USD"),
                ep("", "AUD"),
            ]),
            &registry_multi(),
        );
        assert_eq!(
            s,
            BalanceState::Inferred {
                remainder: vec![
                    Amount::new(Decimal::new(-84_20, 2), "AUD"),
                    Amount::new(Decimal::new(-10_00, 2), "USD"),
                ]
            },
            "each commodity's residual is derived independently, never summed"
        );
    }

    #[test]
    fn balance_multi_commodity_unbalanced_keeps_commodities_apart() {
        let s = derive_balance(
            &et(vec![ep("AUD 84.20", "AUD"), ep("USD 10.00", "USD")]),
            &registry_multi(),
        );
        assert_eq!(
            s,
            BalanceState::Unbalanced {
                delta: vec![
                    Amount::new(Decimal::new(84_20, 2), "AUD"),
                    Amount::new(Decimal::new(10_00, 2), "USD"),
                ]
            }
        );
    }

    #[test]
    fn balance_drops_commodities_that_cancel_to_zero() {
        let s = derive_balance(
            &et(vec![
                ep("AUD 84.20", "AUD"),
                ep("AUD -84.20", "AUD"),
                ep("USD 10.00", "USD"),
                ep("", "AUD"),
            ]),
            &registry_multi(),
        );
        assert_eq!(
            s,
            BalanceState::Inferred {
                remainder: vec![Amount::new(Decimal::new(-10_00, 2), "USD")]
            },
            "AUD nets to zero and is omitted; only USD remains outstanding"
        );
    }

    #[test]
    fn ghost_amounts_dirty_multi_commodity_keeps_every_commodity() {
        // Regression: the dirty branch used to hand off to a `derive_balance`
        // that summed unlike commodities into one figure under the first
        // currency seen, so editing any field (even the payee) turned a correct
        // `-84.20 AUD, -10.00 USD` ghost into a fabricated `-94.20 AUD`.
        let w = et(vec![
            ep("AUD 84.20", "AUD"),
            ep("USD 10.00", "USD"),
            EditablePosting {
                uid: 1,
                ..ep("", "AUD")
            },
        ]);
        assert_eq!(
            ghost_amounts(&w, true, 1, &registry_multi()),
            vec![
                Amount::new(Decimal::new(-84_20, 2), "AUD"),
                Amount::new(Decimal::new(-10_00, 2), "USD"),
            ],
            "a dirty buffer must not collapse commodities into a single amount"
        );
    }

    #[test]
    fn ghost_amounts_pristine_zero_residual_is_blank() {
        let w = et(vec![EditablePosting {
            uid: 1,
            ..ep_derived(vec![])
        }]);
        assert_eq!(ghost_amounts(&w, false, 1, &registry()), Vec::new());
    }

    #[test]
    fn ghost_amounts_pristine_ambiguous_is_blank() {
        // `EditablePosting::from_posting` maps an `Ambiguous` source amount to
        // an empty `derived_residual`, same as a zero `Derived` residual.
        let p = Posting::new(
            "p-1",
            AccountRef::new("a", "A"),
            PostingAmount::Ambiguous,
            vec![],
            vec![],
            None,
            None,
        );
        let ep = EditablePosting::from_posting(&p, 1);
        assert_eq!(ep.derived_residual, Vec::new());
        let w = et(vec![ep]);
        assert_eq!(ghost_amounts(&w, false, 1, &registry()), Vec::new());
    }

    #[test]
    fn ghost_amounts_dirty_ignores_stale_backend_seed() {
        // A backend-seeded residual that no longer matches the (now dirty)
        // buffer must not leak through — dirty always defers to client-side
        // derivation over the current typed values.
        let stale_residual = vec![Amount::new(Decimal::new(9_99_99, 2), "AUD")];
        let w = et(vec![
            ep("AUD -84.20", "AUD"),
            EditablePosting {
                uid: 1,
                ..ep_derived(stale_residual)
            },
        ]);
        let expected = vec![Amount::new(Decimal::new(84_20, 2), "AUD")];
        assert_eq!(ghost_amounts(&w, true, 1, &registry()), expected);
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test code with known length")]
    fn ghost_amounts_switches_to_client_derived_after_sibling_edit() {
        let residual = vec![Amount::new(Decimal::new(-8_420, 2), "AUD")];
        let mut w = et(vec![
            ep("AUD 84.20", "AUD"),
            EditablePosting {
                uid: 1,
                ..ep_derived(residual.clone())
            },
        ]);
        assert_eq!(ghost_amounts(&w, false, 1, &registry()), residual);

        // The user edits the sibling leg's amount; the buffer is now dirty.
        w.postings[0].amount = "AUD 90.00".to_owned();
        let expected = vec![Amount::new(Decimal::new(-90_00, 2), "AUD")];
        assert_eq!(ghost_amounts(&w, true, 1, &registry()), expected);
    }

    #[test]
    fn ghost_amounts_stated_leg_is_blank() {
        let w = et(vec![ep("AUD 84.20", "AUD")]);
        assert_eq!(ghost_amounts(&w, false, 0, &registry()), Vec::new());
        assert_eq!(ghost_amounts(&w, true, 0, &registry()), Vec::new());
    }

    #[test]
    fn from_transaction_includes_every_leg_regardless_of_filtering() {
        // `EditableTransaction::from` takes only the `Transaction` — it has no
        // `matched_postings`/filter parameter to apply, so a filtered register
        // view can never change which legs (or how many) populate the working
        // buffer, nor therefore the residual any elided leg is seeded with.
        // Filtering (`TxEditCtx::matched`) is a separate, display-only overlay
        // consulted solely by the dimming hint in `posting_row.rs`.
        let t = sample_two_posting_tx();
        let w = EditableTransaction::from(&t);
        assert_eq!(w.postings.len(), t.postings.len());
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test code with known length")]
    fn to_edit_does_not_materialize_derived_residual() {
        let tx = Transaction::new(
            "tx-1",
            Date::constant(2026, 4, 30),
            "",
            vec![],
            Reconciliation::Unreconciled,
            vec![],
            vec![
                Posting::new(
                    "p-1",
                    AccountRef::new("checking", "Checking"),
                    PostingAmount::Stored(Amount::new(Decimal::new(-8_420, 2), "AUD")),
                    vec![],
                    vec![],
                    None,
                    None,
                ),
                Posting::new(
                    "p-2",
                    AccountRef::new("groceries", "Groceries"),
                    PostingAmount::Derived(vec![Amount::new(Decimal::new(8_420, 2), "AUD")]),
                    vec![],
                    vec![],
                    None,
                    None,
                ),
            ],
            vec![],
            true,
        );
        let w = EditableTransaction::from(&tx);
        assert_eq!(
            w.postings[1].derived_residual,
            vec![Amount::new(Decimal::new(8_420, 2), "AUD")]
        );
        assert_eq!(w.postings[1].amount, "");

        // Saving without editing anything must still null the elided leg out —
        // the backend-derived value seeds the display only, never the write path.
        let out = w.to_edit_transaction(&registry()).expect("valid");
        assert_eq!(out.postings[1].amount, None);
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test code with known length")]
    fn to_edit_maps_present_and_elided() {
        let w = et(vec![ep("AUD -84.20", "AUD"), ep("", "AUD")]);
        let out = w.to_edit_transaction(&registry()).expect("valid");
        assert_eq!(out.id, "tx");
        assert_eq!(out.date, jiff::civil::Date::constant(2026, 4, 30));
        assert_eq!(out.postings.len(), 2);
        assert_eq!(
            out.postings[0].amount,
            Some(Amount::new(Decimal::new(-84_20, 2), "AUD"))
        );
        assert_eq!(out.postings[1].amount, None);
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test code with known length")]
    fn to_edit_preserves_existing_ids_and_new_leg_none() {
        let mut w = et(vec![ep("AUD -10.00", "AUD"), ep("AUD 10.00", "AUD")]);
        w.postings[1].id = None;
        let out = w.to_edit_transaction(&registry()).expect("valid");
        assert_eq!(out.postings[0].id.as_deref(), Some("p"));
        assert_eq!(out.postings[1].id, None);
    }

    #[test]
    #[expect(
        clippy::assertions_on_result_states,
        reason = "unwrap_err is banned in tests by config; is_ok is the correct check here"
    )]
    fn to_edit_unbalanced_still_succeeds() {
        let w = et(vec![ep("AUD -84.20", "AUD"), ep("AUD 1.00", "AUD")]);
        assert!(w.to_edit_transaction(&registry()).is_ok());
    }

    #[test]
    fn to_edit_bad_date_errors() {
        let mut w = et(vec![ep("AUD -1.00", "AUD"), ep("AUD 1.00", "AUD")]);
        w.date = "not-a-date".to_owned();
        assert!(matches!(
            w.to_edit_transaction(&registry()),
            Err(EditError::Date(_))
        ));
    }

    #[test]
    fn to_edit_two_elided_errors() {
        let w = et(vec![ep("", "AUD"), ep("", "AUD")]);
        assert_eq!(
            w.to_edit_transaction(&registry()),
            Err(EditError::Ambiguous)
        );
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test code with known length")]
    fn to_edit_missing_account_errors() {
        let mut w = et(vec![ep("AUD -1.00", "AUD"), ep("AUD 1.00", "AUD")]);
        w.postings[0].account_id = String::new();
        assert_eq!(
            w.to_edit_transaction(&registry()),
            Err(EditError::MissingAccount { index: 0 })
        );
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test code with known length")]
    fn to_edit_bad_amount_errors() {
        let mut w = et(vec![ep("xx", "AUD"), ep("AUD 1.00", "AUD")]);
        w.postings[0].amount = "xx".to_owned();
        assert!(matches!(
            w.to_edit_transaction(&registry()),
            Err(EditError::Amount { index: 0, .. })
        ));
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test code with known length")]
    fn to_edit_cost_error_errors_even_with_a_valid_stale_cost() {
        let mut w = et(vec![
            ep_cost(
                "AAPL 2",
                "AAPL",
                Cost::new(per_unit_aud(10_500), None, None),
            ),
            ep("AUD -210.00", "AUD"),
        ]);
        w.postings[0].cost_error = Some("unknown currency 'X$'".to_owned());
        assert!(matches!(
            w.to_edit_transaction(&registry_shares()),
            Err(EditError::Cost { index: 0, .. })
        ));
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test code with known length")]
    fn from_transaction_assigns_unique_uids() {
        let t = sample_two_posting_tx();
        let e = EditableTransaction::from(&t);
        assert_eq!(e.postings.len(), 2);
        assert_ne!(e.postings[0].uid, e.postings[1].uid);
    }

    #[test]
    fn push_blank_posting_returns_fresh_uid() {
        let t = sample_two_posting_tx();
        let mut e = EditableTransaction::from(&t);
        let max_before = e.postings.iter().map(|p| p.uid).max().unwrap_or(0);
        let new_uid = e.push_blank_posting();
        assert_eq!(e.postings.len(), 3);
        assert!(new_uid > max_before);
        assert_eq!(e.postings.last().map(|p| p.uid), Some(new_uid));
    }

    #[test]
    fn untouched_metadata_survives_a_save_byte_identically() {
        // The guarantee this whole design rests on: `to_edit_transaction`
        // rebuilds a transaction from this struct, so anything metadata does not
        // carry through is silently deleted on save. An untouched row re-emits
        // its source verbatim, which makes the guarantee independent of whether
        // the editor has a control for the value's type.
        let t = Transaction::new(
            "tx-1",
            Date::constant(2026, 4, 30),
            "",
            exotic_metadata(),
            Reconciliation::Unreconciled,
            vec![],
            two_balanced_postings(),
            vec![],
            true,
        );
        let e = EditableTransaction::from(&t);
        let edit = e.to_edit_transaction(&registry()).expect("valid");
        assert_eq!(
            edit.metadata,
            exotic_metadata(),
            "every entry survives, including the flagged one, the unregistered key, \
             the repeated key and the types the editor renders read-only"
        );
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test code with known length")]
    fn untouched_posting_metadata_survives_a_save_byte_identically() {
        let e = EditableTransaction::from(&sample_tx());
        let edit = e.to_edit_transaction(&registry()).expect("valid");
        assert_eq!(edit.postings[1].metadata, exotic_metadata());
        assert_eq!(
            edit.postings[0].metadata,
            Vec::new(),
            "a leg that carried nothing still carries nothing"
        );
    }

    #[test]
    fn editing_one_row_leaves_its_neighbours_verbatim() {
        let t = Transaction::new(
            "tx-1",
            Date::constant(2026, 4, 30),
            "",
            exotic_metadata(),
            Reconciliation::Unreconciled,
            vec![],
            two_balanced_postings(),
            vec![],
            true,
        );
        let mut e = EditableTransaction::from(&t);
        let row = e.metadata.first_mut().expect("a payee row");
        row.draft = Some(MetaDraft::seed(row.source.as_ref(), &[], "AUD"));
        if let Some(ref mut draft) = row.draft {
            draft.text = "Other Merchant".to_owned();
        }
        let edit = e.to_edit_transaction(&registry()).expect("valid");
        let mut expected = exotic_metadata();
        if let Some(first) = expected.first_mut() {
            *first = bc_api::MetaEntryDto::new(
                "payee",
                bc_api::MetaValueDto::Text("Other Merchant".to_owned()),
            );
        }
        assert_eq!(edit.metadata, expected);
    }

    #[test]
    fn a_blank_metadata_row_is_pruned_not_blocking() {
        let mut e = et(vec![ep("AUD -1.00", "AUD"), ep("AUD 1.00", "AUD")]);
        push_blank_row(&mut e.metadata, "AUD");
        let edit = e
            .to_edit_transaction(&registry())
            .expect("a blank metadata row never blocks a save");
        assert_eq!(edit.metadata, Vec::new());
    }

    #[test]
    fn unparsable_metadata_never_blocks_a_save() {
        // Metadata adds nothing to `EditError`. A value that will not parse goes
        // out as text for the backend to flag, exactly as a repair does.
        let mut e = et(vec![ep("AUD -1.00", "AUD"), ep("AUD 1.00", "AUD")]);
        e.metadata = rows_from_entries(&[bc_api::MetaEntryDto::new(
            "cleared",
            bc_api::MetaValueDto::Date(Date::constant(2026, 5, 2)),
        )]);
        let row = e.metadata.first_mut().expect("one row");
        row.draft = Some(MetaDraft {
            key: "cleared".to_owned(),
            ty: bc_api::MetaTypeDto::Date,
            text: "not-a-date".to_owned(),
            boolean: false,
            commodity: String::new(),
            account_id: String::new(),
        });
        let edit = e
            .to_edit_transaction(&registry())
            .expect("metadata can never block a save");
        assert_eq!(
            edit.metadata,
            vec![bc_api::MetaEntryDto::new(
                "cleared",
                bc_api::MetaValueDto::Text("not-a-date".to_owned())
            )]
        );
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test code with known length")]
    fn from_posting_renders_price_and_copies_cost() {
        let cost = Cost::new(per_unit_aud(10_500), None, Some("lot-a".to_owned()));
        let p = Posting::new(
            "p1",
            AccountRef::new("brok", "Brokerage"),
            PostingAmount::Stored(Amount::new(Decimal::new(400, 2), "USD")),
            vec![],
            vec![],
            None,
            None,
        )
        .with_price(Some(Quote::Total(Amount::new(Decimal::new(637, 2), "AUD"))))
        .with_cost(Some(cost.clone()));
        let e = EditablePosting::from_posting(&p, 0);
        assert_eq!(e.amount, "USD 4.00 @@ AUD 6.37");
        assert_eq!(e.cost, Some(cost.clone()));

        let edit = et(vec![e, ep("A$-6.37", "AUD")])
            .to_edit_transaction(&registry_multi())
            .expect("serialises");
        assert_eq!(
            edit.postings[0].price,
            Some(Quote::Total(Amount::new(Decimal::new(637, 2), "AUD")))
        );
        assert_eq!(edit.postings[0].cost, Some(cost));
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test code with known length")]
    fn elided_leg_keeps_its_cost_and_weighs_none() {
        let e = ep_cost("", "AAPL", Cost::new(per_unit_aud(10_500), None, None));
        assert_eq!(leg_weight(&e, &registry_shares()), Ok(None));
        let edit = et(vec![ep("A$-210", "AUD"), e])
            .to_edit_transaction(&registry_shares())
            .expect("serialises");
        assert_eq!(edit.postings[1].amount, None);
        assert!(edit.postings[1].cost.is_some());
    }

    // MARK: New drafts

    fn seed() -> AccountRef {
        AccountRef::new(ACCOUNT_ID, "Assets:Cash")
    }

    fn leg(account_id: &str, name: &str, amount: &str) -> EditablePosting {
        let mut t = EditableTransaction::new_draft(None, "AUD", Date::constant(2026, 3, 1));
        let mut p = t.postings.remove(0);
        account_id.clone_into(&mut p.account_id);
        name.clone_into(&mut p.account_name);
        amount.clone_into(&mut p.amount);
        p
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test code with known length")]
    fn new_draft_seeds_the_account_and_a_blank_leg() {
        let d = EditableTransaction::new_draft(Some(&seed()), "AUD", Date::constant(2026, 3, 1));
        assert_eq!(d.postings.len(), 2);
        assert_eq!(d.postings[0].account_id, ACCOUNT_ID);
        assert_eq!(d.postings[0].currency, "AUD");
        assert!(d.postings.iter().all(|p| p.amount.is_empty()));
        assert!(d.postings.iter().all(|p| p.id.is_none()));
        assert_eq!(d.postings[1].account_id, "");
        assert_eq!(d.reconciliation, Reconciliation::Unreconciled);
        assert_eq!(d.date, "2026-03-01");
        assert_eq!(d.id, "");
        assert_eq!(d.description, "");
        assert_eq!(d.metadata.len(), 1);
        assert_eq!(d.metadata[0].draft.as_ref().expect("draft").key, "payee");
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test code with known length")]
    fn new_draft_without_a_seed_has_two_blank_legs() {
        let d = EditableTransaction::new_draft(None, "AUD", Date::constant(2026, 3, 1));
        assert_eq!(d.postings.len(), 2);
        assert!(d.postings.iter().all(|p| p.account_id.is_empty()));
        assert!(d.postings.iter().all(|p| p.amount.is_empty()));
        assert_ne!(d.postings[0].uid, d.postings[1].uid);
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test code with known length")]
    fn to_new_transaction_elides_a_single_blank_amount() {
        let mut d = EditableTransaction::new_draft(None, "AUD", Date::constant(2026, 3, 1));
        d.postings[0] = leg("a1", "Assets:Cash", "-12.50 AUD");
        d.postings[1] = leg("a2", "Expenses:Food", "");
        let tx = d.to_new_transaction(&registry()).expect("converts");
        assert_eq!(tx.postings.len(), 2);
        assert!(tx.postings[0].amount.is_some());
        assert!(tx.postings[1].amount.is_none());
        assert_eq!(tx.reconciliation, Reconciliation::Unreconciled);
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test code with known length")]
    fn to_new_transaction_with_two_blanks_is_ambiguous() {
        let mut d = EditableTransaction::new_draft(None, "AUD", Date::constant(2026, 3, 1));
        d.postings[0] = leg("a1", "Assets:Cash", "");
        d.postings[1] = leg("a2", "Expenses:Food", "");
        assert_eq!(d.to_new_transaction(&registry()), Err(EditError::Ambiguous));
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test code with known length")]
    fn describe_error_names_the_leg_and_account() {
        let mut d = EditableTransaction::new_draft(None, "AUD", Date::constant(2026, 3, 1));
        d.postings[0] = leg("a1", "Assets:Cash", "-1 AUD");
        d.postings[1] = leg("a2", "Expenses:Food", "abc");
        let err = d.to_new_transaction(&registry()).expect_err("bad amount");
        assert!(
            d.describe_error(&err).starts_with("Leg 2 (Expenses:Food):"),
            "{}",
            d.describe_error(&err)
        );
    }

    #[test]
    fn describe_error_drops_the_parenthesis_without_an_account_name() {
        let d = EditableTransaction::new_draft(None, "AUD", Date::constant(2026, 3, 1));
        let err = EditError::MissingAccount { index: 0 };
        assert_eq!(d.describe_error(&err), "Leg 1: no account");
        assert_eq!(
            d.describe_error(&EditError::Ambiguous),
            EditError::Ambiguous.to_string()
        );
    }

    #[rstest]
    #[case::bare_takes_the_leg_currency("12.50", "AUD", Ok((Decimal::new(1250, 2), "AUD")))]
    #[case::bare_negative("-5", "AUD", Ok((Decimal::new(-5, 0), "AUD")))]
    #[case::marker_wins("US$5", "AUD", Ok((Decimal::new(5, 0), "USD")))]
    #[case::empty_currency_still_errors("12.50", "", Err("amount needs a currency (e.g. A$100)"))]
    #[case::unknown_marker_keeps_its_error("X$5", "AUD", Err("unknown currency 'X$'"))]
    fn parse_amount_falls_back_to_the_leg_currency(
        #[case] amount: &str,
        #[case] currency: &str,
        #[case] expected: Result<(Decimal, &str), &str>,
    ) {
        let parsed = ep(amount, currency)
            .parse_amount(&registry_multi())
            .map(|l| (l.value, l.code));
        assert_eq!(
            parsed,
            expected
                .map(|(v, c)| (v, c.to_owned()))
                .map_err(ToOwned::to_owned)
        );
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test code with known length")]
    fn a_bare_amount_on_the_seeded_leg_converts_in_its_currency() {
        let mut d =
            EditableTransaction::new_draft(Some(&seed()), "AUD", Date::constant(2026, 3, 1));
        "12.50".clone_into(&mut d.postings[0].amount);
        d.postings[1] = leg("a2", "Expenses:Food", "");
        let tx = d.to_new_transaction(&registry()).expect("converts");
        assert_eq!(
            tx.postings[0].amount,
            Some(Amount::new(Decimal::new(1250, 2), "AUD"))
        );
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test code with known length")]
    fn to_new_transaction_carries_price_cost_tags_metadata_and_spread() {
        let mut currencies = registry_multi();
        currencies.extend(registry_shares().into_iter().filter(|c| c.code == "AAPL"));
        let cost = Cost::new(per_unit_aud(10_500), None, None);
        let from = Date::constant(2026, 3, 1);
        let until = Date::constant(2026, 5, 31);

        let mut d = EditableTransaction::new_draft(None, "AUD", Date::constant(2026, 3, 1));
        "Fake fare".clone_into(&mut d.description);
        d.metadata = rows_from_entries(&exotic_metadata());
        d.tags = vec![TagInfo::new("t-work", "work")];
        d.postings[0] = EditablePosting {
            tags: vec![TagInfo::new("t-x", "tag-x")],
            metadata: rows_from_entries(&exotic_metadata()),
            spread_from: Some(from),
            spread_until: Some(until),
            ..leg("a1", "Assets:Wallet", "US$4.00 @@ A$6.37")
        };
        d.postings[1] = EditablePosting {
            cost: Some(cost.clone()),
            ..leg("a2", "Assets:Shares", "AAPL 2")
        };
        d.push_blank_posting();
        "a3".clone_into(&mut d.postings[2].account_id);

        let tx = d.to_new_transaction(&currencies).expect("converts");
        assert_eq!(tx.description, "Fake fare");
        assert_eq!(tx.metadata, exotic_metadata());
        assert_eq!(tx.tags, vec![TagInfo::new("t-work", "work")]);
        assert_eq!(tx.postings.len(), 3);

        let priced = &tx.postings[0];
        assert_eq!(priced.account_id, "a1");
        assert_eq!(
            priced.amount,
            Some(Amount::new(Decimal::new(400, 2), "USD"))
        );
        assert_eq!(
            priced.price,
            Some(Quote::Total(Amount::new(Decimal::new(637, 2), "AUD")))
        );
        assert_eq!(priced.tags, vec![TagInfo::new("t-x", "tag-x")]);
        assert_eq!(priced.metadata, exotic_metadata());
        assert_eq!(
            (priced.spread_from, priced.spread_until),
            (Some(from), Some(until))
        );

        let costed = &tx.postings[1];
        assert_eq!(costed.amount, Some(Amount::new(Decimal::TWO, "AAPL")));
        assert_eq!(costed.cost, Some(cost));
        assert_eq!(costed.price, None);

        assert_eq!(tx.postings[2].amount, None);
    }

    #[test]
    #[expect(clippy::indexing_slicing, reason = "test code with known length")]
    fn a_seeded_account_without_a_commodity_fails_on_its_leg() {
        let mut d = EditableTransaction::new_draft(Some(&seed()), "", Date::constant(2026, 3, 1));
        "12.50".clone_into(&mut d.postings[0].amount);
        d.postings[1] = leg("a2", "Expenses:Food", "");
        let err = d.to_new_transaction(&registry()).expect_err("no marker");
        assert!(
            d.describe_error(&err).starts_with("Leg 1 (Assets:Cash):"),
            "{}",
            d.describe_error(&err)
        );
    }

    #[rstest]
    #[case::balanced(BalanceState::Balanced, None)]
    #[case::inferred(
        BalanceState::Inferred { remainder: vec![Amount::new(Decimal::ONE, "AUD")] },
        None
    )]
    #[case::unbalanced(
        BalanceState::Unbalanced { delta: vec![Amount::new(Decimal::ONE, "AUD")] },
        Some("unbalanced by 1 AUD")
    )]
    #[case::two_commodities(
        BalanceState::Unbalanced {
            delta: vec![
                Amount::new(Decimal::ONE, "AUD"),
                Amount::new(Decimal::NEGATIVE_ONE, "USD"),
            ],
        },
        Some("unbalanced by 1 AUD, -1 USD")
    )]
    #[case::empty(BalanceState::Empty, None)]
    fn unbalanced_warning_only_for_unbalanced(
        #[case] state: BalanceState,
        #[case] expected: Option<&str>,
    ) {
        let warning = unbalanced_warning(&state, &registry());
        assert_eq!(warning.as_ref().map(|w| w.message.as_str()), expected);
        assert_eq!(warning.and_then(|w| w.account_id), None);
    }
}
