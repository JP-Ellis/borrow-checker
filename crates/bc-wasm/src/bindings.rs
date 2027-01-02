//! The functions TypeScript calls: conversions around the pure modules.
//!
//! A type of the API contract crosses as its JSON value, and `contract.ts`
//! declares it. A decimal or a date crosses as a string. An expected failure
//! is part of the returned value; a thrown error means the caller broke the
//! declared type.

use core::cmp::Ordering;
use std::rc::Rc;

use bc_api::AccountType;
use bc_api::Amount;
use bc_api::CommodityInfo;
use bc_api::Cost;
use bc_api::MetaEntryDto;
use bc_api::MetaKeyDefDto;
use bc_api::MetaValueCount;
use bc_api::MetaValueDto;
use bc_api::Period;
use bc_api::QueryCatalog;
use bc_api::QueryProblem;
use bc_api::Quote;
use bc_query::Span;
use bc_query::catalog::Snapshot;
use bc_query::print;
use bc_query::suggest::StoredValue;
use bc_query::suggest::SuggestionKind;
use jiff::civil::Date;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde::Serialize;
use tsify::JsValueSerdeExt as _;
use tsify::Ts;
use tsify::Tsify;
use wasm_bindgen::JsError;
use wasm_bindgen::JsValue;
use wasm_bindgen::prelude::wasm_bindgen;

use crate::budget;
use crate::chart;
use crate::cost;
use crate::cost::CostDraft;
use crate::intl;
use crate::intl::Notation;
use crate::legs;
use crate::legs::Leg;
use crate::legs::Settled;
use crate::markers;
use crate::meta;
use crate::meta::MetaDraft;
use crate::meta::SettledMeta;
use crate::money;
use crate::money::DisplayMeta;
use crate::offsets::to_byte;
use crate::offsets::to_utf16;
use crate::palette;
use crate::palette::HintLine;
use crate::palette::Load;
use crate::palette::Segment;
use crate::palette::ValueReply;
use crate::period;
use crate::period::DisplayWindow;
use crate::period_draft::PeriodDefaults;
use crate::period_draft::PeriodDraft;
use crate::period_draft::PeriodKind;
use crate::query;
use crate::query::Chip;
use crate::query::EditTarget;
use crate::query::QueryFacts;
use crate::query::SparklineBuckets;
use crate::spread::Spread;

/// The contract types the signatures below name.
#[wasm_bindgen(typescript_custom_section)]
const CONTRACT_TYPES: &str = r#"import type {
  AccountType,
  Amount,
  BudgetIntent,
  CommodityInfo,
  Cost,
  DecimalString,
  IsoDate,
  MetaEntryDto,
  MetaKeyDefDto,
  MetaTypeDto,
  MetaValueCount,
  MetaValueDto,
  Period,
  QueryCatalog,
  QueryProblem,
  Quote,
} from "../api/generated/contract.ts";"#;

/// What an amount field's text reads as.
#[derive(Debug, Serialize, Tsify)]
#[serde(untagged)]
pub enum ParsedAmount {
    /// The text is an amount.
    Parsed {
        /// The amount, in the currency its marker names.
        #[tsify(type = "Amount")]
        amount: Amount,
    },
    /// The text is not an amount.
    Failed {
        /// The reason, worded for the user.
        error: String,
    },
}

/// What a target box's text reads as.
#[derive(Debug, Serialize, Tsify)]
#[serde(untagged)]
pub enum TargetPreview {
    /// The server would store the text.
    Read {
        /// The value of an expression; `null` for a plain number or a blank box.
        #[tsify(type = "DecimalString | null")]
        value: Option<String>,
    },
    /// The server would refuse the text.
    Failed {
        /// The reason, worded for the user.
        error: String,
    },
}

/// The period a [`PeriodDraft`] describes.
#[derive(Debug, Serialize, Tsify)]
#[serde(untagged)]
pub enum ReadPeriod {
    /// The fields hold a period.
    Read {
        /// The period.
        #[tsify(type = "Period")]
        period: Period,
    },
    /// The fields hold no period.
    Failed {
        /// The reason, worded for the user.
        error: String,
    },
}

/// A half-open range of dates.
#[derive(Debug, Serialize, Tsify)]
pub struct DateRange {
    /// The first day.
    #[tsify(type = "IsoDate")]
    start: Date,
    /// The day after the last.
    #[tsify(type = "IsoDate")]
    until: Date,
}

/// One leg of a draft, as the editor's inputs hold it.
#[derive(Debug, Deserialize, Tsify)]
pub struct LegDraft {
    /// The amount box's text; blank leaves the amount to be inferred.
    amount: String,
    /// The currency of a number typed without a marker; blank requires one.
    currency: String,
    /// The cost editor's text, or `null` when the leg has none.
    #[tsify(type = "CostDraft | null")]
    cost: Option<CostDraft>,
}

/// Amount-box text parted from the cost block it held.
#[derive(Debug, Serialize, Tsify)]
pub struct LiftedCost {
    /// The text left for the amount box.
    amount: String,
    /// The block, as the cost editor holds it.
    cost: CostDraft,
}

// MARK: Conversions

/// Reads a `DecimalString`.
fn decimal(text: &str) -> Result<Decimal, JsError> {
    text.parse()
        .map_err(|e| JsError::new(&format!("'{text}' is not a decimal: {e}")))
}

/// Reads a list of `DecimalString`.
fn decimal_list(texts: &[String]) -> Result<Vec<Decimal>, JsError> {
    texts.iter().map(|text| decimal(text)).collect()
}

/// Reads an `IsoDate`.
fn date(text: &str) -> Result<Date, JsError> {
    text.parse()
        .map_err(|e| JsError::new(&format!("'{text}' is not a date: {e}")))
}

/// An ordering as the `-1`, `0` or `1` a JavaScript comparison returns.
fn sign(ordering: Ordering) -> i8 {
    match ordering {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }
}

// MARK: Money

/// Formats an amount for the browser's locale, with its symbol and sign.
///
/// `meta` gives the symbol and the digits; the amount's own code is not read.
#[wasm_bindgen(js_name = formatAmount)]
pub fn format_amount(
    #[wasm_bindgen(unchecked_param_type = "Amount")] amount: &JsValue,
    meta: &Ts<DisplayMeta>,
    notation: &Ts<Notation>,
) -> Result<String, JsError> {
    let parsed = amount.into_serde::<Amount>()?;
    Ok(intl::format_as(
        &parsed.value,
        &meta.to_rust()?,
        notation.to_rust()?,
    ))
}

/// Writes an amount with its currency's marker and every digit, for a box whose
/// text `parseAmount` reads back.
#[wasm_bindgen(js_name = markedText)]
pub fn marked_text(
    #[wasm_bindgen(unchecked_param_type = "Amount")] amount: &JsValue,
    #[wasm_bindgen(unchecked_param_type = "readonly CommodityInfo[]")] currencies: &JsValue,
) -> Result<String, JsError> {
    let known = currencies.into_serde::<Vec<CommodityInfo>>()?;
    Ok(money::marked_text(&amount.into_serde()?, &known))
}

/// Compares two decimals by value, for use in a sort.
#[wasm_bindgen(js_name = compareDecimals, unchecked_return_type = "-1 | 0 | 1")]
pub fn compare_decimals(
    #[wasm_bindgen(unchecked_param_type = "DecimalString")] a: &str,
    #[wasm_bindgen(unchecked_param_type = "DecimalString")] b: &str,
) -> Result<i8, JsError> {
    Ok(sign(decimal(a)?.cmp(&decimal(b)?)))
}

/// `part / whole` as a number, for a CSS width or position only.
///
/// `null` when `whole` is zero or the ratio is out of range.
#[wasm_bindgen(unchecked_return_type = "number | null")]
pub fn fraction(
    #[wasm_bindgen(unchecked_param_type = "DecimalString")] part: &str,
    #[wasm_bindgen(unchecked_param_type = "DecimalString")] whole: &str,
) -> Result<JsValue, JsError> {
    let ratio = money::fraction(decimal(part)?, decimal(whole)?);
    Ok(ratio.map_or(JsValue::NULL, JsValue::from_f64))
}

/// A fraction as a percentage with at most two decimals: `"0.125"` as `12.5%`.
#[wasm_bindgen(js_name = percentText)]
pub fn percent_text(
    #[wasm_bindgen(unchecked_param_type = "DecimalString")] value: &str,
) -> Result<String, JsError> {
    Ok(bc_api::percent_text(decimal(value)?))
}

/// Parses the text of an amount field, whose number may be an expression.
///
/// Text with no currency marker takes `defaultCode`, or fails when that is
/// `null`.
#[wasm_bindgen(js_name = parseAmount)]
#[expect(
    clippy::needless_pass_by_value,
    reason = "wasm-bindgen passes an optional string by value"
)]
pub fn parse_amount(
    text: &str,
    #[wasm_bindgen(js_name = defaultCode, unchecked_param_type = "string | null")]
    default_code: Option<String>,
    #[wasm_bindgen(unchecked_param_type = "readonly CommodityInfo[]")] currencies: &JsValue,
) -> Result<Ts<ParsedAmount>, JsError> {
    let known = currencies.into_serde::<Vec<CommodityInfo>>()?;
    let parsed = match money::parse_amount(text, default_code.as_deref(), &known) {
        Ok(amount) => ParsedAmount::Parsed { amount },
        Err(error) => ParsedAmount::Failed { error },
    };
    Ok(parsed.into_ts()?)
}

// MARK: Charts

/// Places every point of a chart's series on one axis that includes zero, for
/// geometry only.
///
/// `null` when there is no series or no point, the series differ in length, or
/// the totals are out of range.
#[wasm_bindgen(js_name = chartScale, unchecked_return_type = "ChartScale | null")]
pub fn chart_scale(
    #[wasm_bindgen(unchecked_param_type = "readonly (readonly DecimalString[])[]")]
    series: &JsValue,
    stacked: bool,
) -> Result<JsValue, JsError> {
    let parsed = series
        .into_serde::<Vec<Vec<String>>>()?
        .iter()
        .map(|values| decimal_list(values))
        .collect::<Result<Vec<_>, _>>()?;
    match chart::scale(&parsed, stacked) {
        Some(scale) => Ok(scale.into_ts()?.into()),
        None => Ok(JsValue::NULL),
    }
}

/// Each value over the sum of all of them, for geometry only.
///
/// `null` when a value is negative, or the sum is zero or out of range.
#[wasm_bindgen(js_name = chartShares, unchecked_return_type = "number[] | null")]
pub fn chart_shares(
    #[wasm_bindgen(unchecked_param_type = "readonly DecimalString[]")] values: &JsValue,
) -> Result<JsValue, JsError> {
    let parsed = decimal_list(&values.into_serde::<Vec<String>>()?)?;
    match chart::shares(&parsed) {
        Some(shares) => Ok(JsValue::from_serde(&shares)?),
        None => Ok(JsValue::NULL),
    }
}

// MARK: Currencies

/// The first marker (a code, symbol or alias) that `commodities` claim twice.
///
/// `null` when each marker names one commodity.
#[wasm_bindgen(js_name = firstConflict, unchecked_return_type = "Conflict | null")]
pub fn first_conflict(
    #[wasm_bindgen(unchecked_param_type = "readonly CommodityInfo[]")] commodities: &JsValue,
) -> Result<JsValue, JsError> {
    let drafts = commodities.into_serde::<Vec<CommodityInfo>>()?;
    match markers::first_conflict(&drafts) {
        Some(conflict) => Ok(conflict.into_ts()?.into()),
        None => Ok(JsValue::NULL),
    }
}

// MARK: Transaction editor

/// Reads every leg of a draft and derives its balance.
///
/// One call feeds the hints under the typing and the saved transaction. A leg
/// whose `state` is `invalid` must not be saved.
#[wasm_bindgen(js_name = settleLegs)]
pub fn settle_legs(
    #[wasm_bindgen(unchecked_param_type = "readonly LegDraft[]")] legs: &JsValue,
    #[wasm_bindgen(unchecked_param_type = "readonly CommodityInfo[]")] currencies: &JsValue,
) -> Result<Ts<Settled>, JsError> {
    let drafts = legs.into_serde::<Vec<LegDraft>>()?;
    let known = currencies.into_serde::<Vec<CommodityInfo>>()?;
    let read: Vec<Leg<'_>> = drafts
        .iter()
        .map(|draft| Leg {
            amount: &draft.amount,
            currency: &draft.currency,
            cost: draft
                .cost
                .as_ref()
                .map_or(Ok(None), |text| text.parse(&known)),
        })
        .collect();
    Ok(legs::settle(&read, &known).into_ts()?)
}

/// The amount-box text of a stored amount and price, which `settleLegs` reads
/// back.
#[wasm_bindgen(js_name = legText)]
pub fn leg_text(
    #[wasm_bindgen(unchecked_param_type = "Amount")] amount: &JsValue,
    #[wasm_bindgen(unchecked_param_type = "Quote | null")] price: &JsValue,
) -> Result<String, JsError> {
    let units = amount.into_serde::<Amount>()?;
    let quote = price.into_serde::<Option<Quote>>()?;
    Ok(legs::amount_text(&units, quote.as_ref()))
}

/// The cost editor's text for a stored cost.
#[wasm_bindgen(js_name = costDraft)]
pub fn cost_draft(
    #[wasm_bindgen(unchecked_param_type = "Cost")] cost: &JsValue,
) -> Result<Ts<CostDraft>, JsError> {
    let stored = cost.into_serde::<Cost>()?;
    Ok(CostDraft::from_cost(Some(&stored)).into_ts()?)
}

/// Parts a `{…}` cost block from amount-box text.
///
/// `null` when there is no block, or a malformed one. Leave a malformed block in
/// the box, where `settleLegs` names its fault.
#[wasm_bindgen(js_name = liftCostBlock, unchecked_return_type = "LiftedCost | null")]
pub fn lift_cost_block(text: &str) -> Result<JsValue, JsError> {
    match cost::lift_cost_block(text) {
        Some(Ok((amount, block))) => Ok(LiftedCost {
            amount,
            cost: block,
        }
        .into_ts()?
        .into()),
        Some(Err(_)) | None => Ok(JsValue::NULL),
    }
}

/// The label of a cost chip, such as `{ +A$105.00 · 2024-03-01 }`.
///
/// `meta` writes the basis, whose own code is not read.
#[wasm_bindgen(js_name = costText)]
pub fn cost_text(
    #[wasm_bindgen(unchecked_param_type = "Cost")] cost: &JsValue,
    meta: &Ts<DisplayMeta>,
) -> Result<String, JsError> {
    let display = meta.to_rust()?;
    Ok(cost::chip_text(&cost.into_serde::<Cost>()?, |amount| {
        intl::format_amount(&amount.value, &display)
    }))
}

/// A price as `@ …` per unit, or `@@ …` in total.
///
/// `meta` writes the amount, whose own code is not read.
#[wasm_bindgen(js_name = quoteText)]
pub fn quote_text(
    #[wasm_bindgen(unchecked_param_type = "Quote")] quote: &JsValue,
    meta: &Ts<DisplayMeta>,
) -> Result<String, JsError> {
    let display = meta.to_rust()?;
    Ok(cost::quote_text(&quote.into_serde::<Quote>()?, |amount| {
        intl::format_amount(&amount.value, &display)
    }))
}

/// The spread a leg starts with: three months from the transaction's date, both
/// ends included.
///
/// `date` is the date box's text. `null` when it is not a date.
#[wasm_bindgen(js_name = defaultSpread, unchecked_return_type = "Spread | null")]
pub fn default_spread(date: &str) -> Result<JsValue, JsError> {
    match date.trim().parse::<Date>() {
        Ok(day) => Ok(Spread::starting_on(day).into_ts()?.into()),
        Err(_) => Ok(JsValue::NULL),
    }
}

/// The text of a spread chip.
///
/// `date` is the transaction's date box. A spread that starts on it shows only
/// its last day.
#[wasm_bindgen(js_name = spreadLabel)]
pub fn spread_label(
    #[wasm_bindgen(unchecked_param_type = "IsoDate")] from: &str,
    #[wasm_bindgen(unchecked_param_type = "IsoDate")] until: &str,
    #[wasm_bindgen(js_name = date)] tx_date: &str,
) -> Result<String, JsError> {
    let spread = Spread {
        from: date(from)?,
        until: date(until)?,
    };
    Ok(spread.label(tx_date.trim().parse().ok()))
}

// MARK: Metadata

/// The controls of a metadata row, seeded from the entry it loaded with.
///
/// A `null` entry gives a blank row, whose amount control takes
/// `defaultCommodity`.
#[wasm_bindgen(js_name = seedMeta)]
pub fn seed_meta(
    #[wasm_bindgen(unchecked_param_type = "MetaEntryDto | null")] entry: &JsValue,
    #[wasm_bindgen(unchecked_param_type = "readonly MetaKeyDefDto[]")] keys: &JsValue,
    #[wasm_bindgen(js_name = defaultCommodity)] default_commodity: &str,
) -> Result<Ts<MetaDraft>, JsError> {
    let source = entry.into_serde::<Option<MetaEntryDto>>()?;
    let known = keys.into_serde::<Vec<MetaKeyDefDto>>()?;
    Ok(MetaDraft::seed(source.as_ref(), &known, default_commodity).into_ts()?)
}

/// Reads a metadata row's controls.
///
/// One call feeds the hints under the typing and the saved entry. `flagged` is
/// the loaded entry's `mismatched`. A row the user has not touched saves the
/// entry it loaded with.
#[wasm_bindgen(js_name = settleMeta)]
pub fn settle_meta(draft: &Ts<MetaDraft>, flagged: bool) -> Result<Ts<SettledMeta>, JsError> {
    Ok(meta::settle(&draft.to_rust()?, flagged).into_ts()?)
}

/// A metadata value as text, such as `42.00 AUD`.
#[wasm_bindgen(js_name = metaText)]
pub fn meta_text(
    #[wasm_bindgen(unchecked_param_type = "MetaValueDto")] value: &JsValue,
) -> Result<String, JsError> {
    Ok(meta::canonical_text(&value.into_serde::<MetaValueDto>()?))
}

// MARK: Budget forms

/// What a budget's target box reads as, by the rule the server stores it with.
///
/// Unlike `parseAmount`, it takes no currency marker and no spaces between
/// digits, because the server refuses both.
#[wasm_bindgen(js_name = previewTarget)]
pub fn preview_target(text: &str) -> Result<Ts<TargetPreview>, JsError> {
    let preview = match budget::preview_target(text) {
        Ok(value) => TargetPreview::Read {
            value: value.map(|v| v.to_string()),
        },
        Err(error) => TargetPreview::Failed { error },
    };
    Ok(preview.into_ts()?)
}

/// The intent the server gives a new budget on an account of `accountType`.
#[wasm_bindgen(js_name = defaultIntentFor, unchecked_return_type = "BudgetIntent")]
pub fn default_intent_for(
    #[wasm_bindgen(js_name = accountType, unchecked_param_type = "AccountType")]
    account_type: &JsValue,
) -> Result<JsValue, JsError> {
    let intent = budget::default_intent_for(account_type.into_serde::<AccountType>()?);
    Ok(JsValue::from_serde(&intent)?)
}

/// The fields of a period editor that opens on `period`.
#[wasm_bindgen(js_name = periodDraft)]
pub fn period_draft(
    #[wasm_bindgen(unchecked_param_type = "Period")] period: &JsValue,
    defaults: &Ts<PeriodDefaults>,
) -> Result<Ts<PeriodDraft>, JsError> {
    let stored = period.into_serde::<Period>()?;
    let draft = PeriodDraft::from_period(&stored, defaults.to_rust()?)
        .ok_or_else(|| JsError::new("no editor for this kind of period"))?;
    Ok(draft.into_ts()?)
}

/// `draft` after the user picks `kind`.
///
/// `original` is the period the editor opened on, which a flip away and back
/// restores.
#[wasm_bindgen(js_name = switchPeriod)]
pub fn switch_period(
    draft: &Ts<PeriodDraft>,
    kind: &Ts<PeriodKind>,
    #[wasm_bindgen(unchecked_param_type = "Period")] original: &JsValue,
    defaults: &Ts<PeriodDefaults>,
) -> Result<Ts<PeriodDraft>, JsError> {
    let opened = original.into_serde::<Period>()?;
    let switched = draft
        .to_rust()?
        .switch_to(kind.to_rust()?, &opened, defaults.to_rust()?);
    Ok(switched.into_ts()?)
}

/// The period that `draft` describes, by the server's own checks.
#[wasm_bindgen(js_name = readPeriod)]
pub fn read_period(draft: &Ts<PeriodDraft>) -> Result<Ts<ReadPeriod>, JsError> {
    let read = match draft.to_rust()?.to_period() {
        Ok(period) => ReadPeriod::Read { period },
        Err(error) => ReadPeriod::Failed { error },
    };
    Ok(read.into_ts()?)
}

// MARK: Periods

/// The window of `period` that contains `date`.
#[wasm_bindgen(js_name = periodWindow)]
pub fn period_window(
    #[wasm_bindgen(unchecked_param_type = "Period")] period: &JsValue,
    #[wasm_bindgen(js_name = date, unchecked_param_type = "IsoDate")] on: &str,
) -> Result<Ts<DateRange>, JsError> {
    let (start, until) = period.into_serde::<Period>()?.range_containing(date(on)?);
    Ok(DateRange { start, until }.into_ts()?)
}

/// The start of the window after the one at `start`, or before it.
#[wasm_bindgen(js_name = stepWindow, unchecked_return_type = "IsoDate")]
pub fn step_window(
    #[wasm_bindgen(unchecked_param_type = "Period")] period: &JsValue,
    #[wasm_bindgen(unchecked_param_type = "IsoDate")] start: &str,
    forward: bool,
) -> Result<String, JsError> {
    let granularity = period.into_serde::<Period>()?;
    Ok(period::step_window(&granularity, date(start)?, forward).to_string())
}

/// The label of the window at `start`, such as `June 2026`.
#[wasm_bindgen(js_name = windowLabel)]
pub fn window_label(
    #[wasm_bindgen(unchecked_param_type = "Period")] period: &JsValue,
    #[wasm_bindgen(unchecked_param_type = "IsoDate")] start: &str,
) -> Result<String, JsError> {
    let granularity = period.into_serde::<Period>()?;
    Ok(period::window_label(&granularity, date(start)?))
}

// MARK: Query

/// The server's query catalog, read once and passed to each call that needs it.
///
/// `free()` releases it; otherwise it goes when the handle is collected.
#[wasm_bindgen]
#[derive(Clone, Debug)]
pub struct CatalogHandle(Rc<Snapshot>);

#[wasm_bindgen]
impl CatalogHandle {
    /// Reads the catalog `query_catalog` returns.
    #[wasm_bindgen(constructor)]
    pub fn new(
        #[wasm_bindgen(unchecked_param_type = "QueryCatalog")] catalog: &JsValue,
    ) -> Result<Self, JsError> {
        let parsed = catalog.into_serde::<QueryCatalog>()?;
        Ok(Self(Rc::new(Snapshot::from(parsed))))
    }

    /// A second handle on the same catalog, for [`CatalogRef::share`].
    #[wasm_bindgen(skip_typescript)]
    pub fn share(&self) -> Self {
        self.clone()
    }
}

#[wasm_bindgen]
extern "C" {
    /// A borrowed [`CatalogHandle`]. An `Option<CatalogHandle>` parameter would
    /// take the caller's handle away, and wasm-bindgen has no optional
    /// reference.
    pub type CatalogRef;

    /// Calls [`CatalogHandle::share`].
    #[wasm_bindgen(method, catch)]
    fn share(this: &CatalogRef) -> Result<CatalogHandle, JsValue>;
}

/// One chip per top-level conjunct of `query`.
///
/// With a `null` catalog, chips show their text and carry no problems.
#[wasm_bindgen]
pub fn chips(
    query: &str,
    #[wasm_bindgen(unchecked_param_type = "CatalogHandle | null")] catalog: Option<CatalogRef>,
) -> Result<Vec<Ts<Chip>>, JsValue> {
    let shared = catalog.map(|handle| handle.share()).transpose()?;
    query::chips(query, shared.as_ref().map(|handle| handle.0.as_ref()))
        .iter()
        .map(|chip| chip.into_ts().map_err(|e| JsError::from(e).into()))
        .collect()
}

/// `query` after a palette commit of `added` to `target`.
///
/// The palette commits only text that parses, so other text throws. Blank text
/// appends nothing, or removes what `target` names.
#[wasm_bindgen(js_name = commitQuery)]
pub fn commit_query(query: &str, target: &Ts<EditTarget>, added: &str) -> Result<String, JsError> {
    let expr = if added.trim().is_empty() {
        None
    } else {
        let parsed = bc_query::parse(added)
            .map_err(|e| JsError::new(&format!("'{added}' is not a query: {}", e.message)))?;
        Some(parsed)
    };
    Ok(query::commit(query, &target.to_rust()?, expr))
}

/// `query` without the top-level conjunct whose canonical text is `conjunct`.
#[wasm_bindgen(js_name = removeConjunct)]
pub fn remove_conjunct(query: &str, conjunct: &str) -> String {
    query::remove_conjunct(query, conjunct)
}

/// A server's query error as one sentence, quoting the text each problem
/// concerns.
///
/// `query` is the text of the request that failed. The problems keep the
/// server's byte offsets.
#[wasm_bindgen(js_name = queryFailure)]
pub fn query_failure(
    query: &str,
    #[wasm_bindgen(unchecked_param_type = "readonly QueryProblem[]")] problems: &JsValue,
) -> Result<String, JsError> {
    let parsed = problems.into_serde::<Vec<QueryProblem>>()?;
    Ok(query::failure(query, &parsed))
}

/// What the pages read from `query`.
#[wasm_bindgen(js_name = queryFacts)]
pub fn query_facts(query: &str) -> Result<Ts<QueryFacts>, JsError> {
    Ok(query::facts(query).into_ts()?)
}

/// The buckets an account's sparkline fetches.
///
/// `firstActivity` is the account's earliest activity, and `today` bounds an
/// all-time window.
#[wasm_bindgen(js_name = sparklineBuckets)]
pub fn sparkline_buckets(
    query: &str,
    window: &Ts<DisplayWindow>,
    #[wasm_bindgen(js_name = firstActivity, unchecked_param_type = "IsoDate | null")]
    first_activity: Option<String>,
    #[wasm_bindgen(unchecked_param_type = "IsoDate")] today: &str,
) -> Result<Ts<SparklineBuckets>, JsError> {
    let first = first_activity.map(|text| date(&text)).transpose()?;
    let buckets = query::sparkline_buckets(query, &window.to_rust()?, first, date(today)?);
    Ok(buckets.into_ts()?)
}

// MARK: Palette

/// The palette's text and caret, and the facts its suggestions come from.
#[derive(Debug, Deserialize, Tsify)]
pub struct PaletteInput {
    /// The input's text.
    text: String,
    /// The caret.
    cursor: usize,
    /// Whether the latest catalog load failed. With no catalog, a hint says so.
    catalog_failed: bool,
    /// The day that period suggestions start from.
    #[tsify(type = "IsoDate")]
    today: Date,
    /// The last values fetched for a `lookup`, however old.
    #[tsify(type = "StoredValues | null")]
    stored: Option<StoredValues>,
}

/// The values `metadata_values` returned for a [`ValueLookup`].
#[derive(Debug, Deserialize, Tsify)]
pub struct StoredValues {
    /// The key fetched.
    key: String,
    /// The needle fetched with.
    needle: String,
    /// The values, in the server's order.
    #[tsify(type = "readonly MetaValueCount[]")]
    values: Vec<MetaValueCount>,
}

/// Everything the palette shows for one text and caret.
#[derive(Debug, Serialize, Tsify)]
pub struct PaletteView {
    /// The input, split into styled runs.
    segments: Vec<Segment>,
    /// The hint area, errors first.
    hints: Vec<HintLine>,
    /// The dropdown, best first.
    suggestions: Vec<SuggestionRow>,
    /// The token under the caret.
    replace: TextRange,
    /// The part of `replace` before the caret, which the suggestions match.
    typed: TextRange,
    /// The stored values the dropdown wants, when the caret sits in a text
    /// key's value.
    #[tsify(type = "ValueLookup | null")]
    lookup: Option<ValueLookup>,
}

/// One dropdown row.
#[derive(Debug, Serialize, Tsify)]
pub struct SuggestionRow {
    /// The text it inserts.
    insert: String,
    /// What the row shows.
    label: String,
    /// A short description beside the label; may be empty.
    detail: String,
    /// Whether `label` is an account's full path.
    is_account: bool,
}

/// A half-open range of a text, as `String.slice` takes it.
#[derive(Debug, Serialize, Tsify)]
pub struct TextRange {
    /// The first unit.
    start: usize,
    /// The unit after the last.
    end: usize,
}

/// A text key whose stored values the dropdown wants.
#[derive(Debug, Serialize, Tsify)]
pub struct ValueLookup {
    /// The key.
    key: String,
    /// The text each value must contain.
    needle: String,
}

/// A text for the input, and where its caret goes.
#[derive(Debug, Serialize, Tsify)]
pub struct PlacedText {
    /// The text.
    text: String,
    /// The caret.
    cursor: usize,
}

/// What Enter does.
#[derive(Debug, Serialize, Tsify)]
#[serde(rename_all = "snake_case")]
pub enum EnterOutcome {
    /// Pass this query to `commitQuery`; empty when the input is blank.
    Commit(String),
    /// Keep editing this text.
    Edit(PlacedText),
}

impl TextRange {
    /// The range of `text` that `span` covers.
    fn new(text: &str, span: Span) -> Self {
        Self {
            start: to_utf16(text, span.start),
            end: to_utf16(text, span.end),
        }
    }
}

impl PlacedText {
    /// `text` with the caret at byte `at`.
    fn new(text: String, at: usize) -> Self {
        Self {
            cursor: to_utf16(&text, at),
            text,
        }
    }
}

/// A [`PaletteInput`] and its catalog, as [`palette`] takes them.
struct PaletteState {
    /// The input's text.
    text: String,
    /// The caret's byte offset.
    cursor: usize,
    /// The catalog; empty when `load` is not `Ready`.
    catalog: Rc<Snapshot>,
    /// Whether `catalog` is the ledger's own.
    load: Load,
    /// The day that period suggestions start from.
    today: Date,
    /// The last values fetched.
    reply: Option<ValueReply>,
}

impl PaletteState {
    /// Reads the arguments every palette function takes.
    fn new(input: &Ts<PaletteInput>, catalog: Option<CatalogRef>) -> Result<Self, JsValue> {
        let read = input.to_rust().map_err(JsError::from)?;
        let shared = catalog.map(|handle| handle.share()).transpose()?;
        Ok(Self {
            cursor: to_byte(&read.text, read.cursor),
            text: read.text,
            load: Load::from_store(shared.is_some(), read.catalog_failed),
            catalog: shared.map_or_default(|handle| handle.0),
            today: read.today,
            reply: read.stored.map(|stored| ValueReply {
                key: stored.key,
                needle: stored.needle,
                values: stored.values.into_iter().map(StoredValue::from).collect(),
            }),
        })
    }

    /// The analysis of the text at its caret.
    fn analyse(&self) -> palette::Analysis {
        palette::analyse(
            &self.text,
            self.cursor,
            self.catalog.as_ref(),
            self.load,
            self.today,
            self.reply.as_ref(),
        )
    }
}

/// What the palette shows for `input`.
///
/// Every offset the palette functions take or return counts UTF-16 units, as
/// the DOM does.
#[wasm_bindgen(js_name = analysePalette)]
pub fn analyse_palette(
    input: &Ts<PaletteInput>,
    #[wasm_bindgen(unchecked_param_type = "CatalogHandle | null")] catalog: Option<CatalogRef>,
) -> Result<Ts<PaletteView>, JsValue> {
    let state = PaletteState::new(input, catalog)?;
    let analysis = state.analyse();
    let view = PaletteView {
        segments: analysis.segments,
        hints: analysis.hints,
        suggestions: analysis
            .suggestions
            .into_iter()
            .map(|suggestion| SuggestionRow {
                insert: suggestion.insert,
                label: suggestion.label,
                detail: suggestion.detail,
                is_account: suggestion.kind == SuggestionKind::Account,
            })
            .collect(),
        replace: TextRange::new(&state.text, analysis.replace),
        typed: TextRange::new(&state.text, analysis.typed),
        lookup: analysis.lookup.map(|query| ValueLookup {
            key: query.key,
            needle: query.needle,
        }),
    };
    Ok(view.into_ts().map_err(JsError::from)?)
}

/// The input once the suggestion at `index` is inserted.
///
/// `null` when `analysePalette` offers no such suggestion for `input`.
#[wasm_bindgen(js_name = acceptSuggestion, unchecked_return_type = "PlacedText | null")]
pub fn accept_suggestion(
    input: &Ts<PaletteInput>,
    #[wasm_bindgen(unchecked_param_type = "CatalogHandle | null")] catalog: Option<CatalogRef>,
    index: usize,
) -> Result<JsValue, JsValue> {
    let state = PaletteState::new(input, catalog)?;
    let analysis = state.analyse();
    let accepted = analysis.suggestions.get(index).and_then(|suggestion| {
        palette::accept(&state.text, analysis.span_for(suggestion), suggestion)
    });
    match accepted {
        Some((text, at)) => Ok(PlacedText::new(text, at)
            .into_ts()
            .map_err(JsError::from)?
            .into()),
        None => Ok(JsValue::NULL),
    }
}

/// What Enter does with the suggestion at `selected` highlighted.
#[wasm_bindgen(js_name = enterPalette)]
pub fn enter_palette(
    input: &Ts<PaletteInput>,
    #[wasm_bindgen(unchecked_param_type = "CatalogHandle | null")] catalog: Option<CatalogRef>,
    selected: usize,
) -> Result<Ts<EnterOutcome>, JsValue> {
    let state = PaletteState::new(input, catalog)?;
    let outcome = match palette::enter(
        &state.text,
        state.cursor,
        Some(selected),
        state.catalog.as_ref(),
        state.load,
        state.today,
        state.reply.as_ref(),
    ) {
        palette::Enter::Commit(expr) => EnterOutcome::Commit(expr.as_ref().map_or_default(print)),
        palette::Enter::Edit(text, at) => EnterOutcome::Edit(PlacedText::new(text, at)),
    };
    Ok(outcome.into_ts().map_err(JsError::from)?)
}
