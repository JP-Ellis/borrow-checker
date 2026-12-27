//! What a metadata row's controls hold: the entry it saves, or why not.
//!
//! [`settle`] answers both at once, so the hints under the typing and the
//! entry that is saved come from one reading. Metadata never blocks a save: a
//! value that does not fit its type is saved as text, which the server flags.

use bc_api::Amount;
use bc_api::MetaEntryDto;
use bc_api::MetaKeyDefDto;
use bc_api::MetaKeyProblem;
use bc_api::MetaTypeDto;
use bc_api::MetaValueDto;
use bc_api::validate_meta_key;
use jiff::Timestamp;
use jiff::civil::Date;
use rust_decimal::Decimal;
#[cfg(target_arch = "wasm32")]
use serde::Deserialize;
#[cfg(target_arch = "wasm32")]
use serde::Serialize;
#[cfg(target_arch = "wasm32")]
use serde::Serializer;
#[cfg(target_arch = "wasm32")]
use tsify::Tsify;

/// A row's in-flight edit: the key, the type it is being edited as, and the raw
/// text of every control the row owns.
///
/// One draft carries all six controls rather than an enum per type so switching
/// the type on a create row never discards what the user already typed.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(target_arch = "wasm32", derive(Deserialize, Serialize, Tsify))]
#[expect(
    clippy::exhaustive_structs,
    reason = "each user interface builds one from its inputs"
)]
#[expect(
    clippy::module_name_repetitions,
    reason = "the TypeScript name, beside `LegDraft` and `CostDraft`"
)]
pub struct MetaDraft {
    /// The key this row files its value under.
    pub key: String,
    /// The type the row is being edited as.
    #[cfg_attr(target_arch = "wasm32", tsify(type = "MetaTypeDto"))]
    pub ty: MetaTypeDto,
    /// Raw text for the text, number, date and timestamp controls, the numeric
    /// half of an amount, and any value being repaired as text.
    pub text: String,
    /// State of the boolean checkbox.
    pub boolean: bool,
    /// Commodity code paired with `text` for an amount.
    pub commodity: String,
    /// Account id chosen in the picker.
    pub account_id: String,
}

/// What a drafted row reads as.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(target_arch = "wasm32", derive(Serialize, Tsify))]
#[non_exhaustive]
#[expect(clippy::module_name_repetitions, reason = "the TypeScript name")]
pub struct SettledMeta {
    /// The entry to save, or `null` when the row is left out: its value is
    /// blank, or the server would refuse its key.
    #[cfg_attr(target_arch = "wasm32", tsify(type = "MetaEntryDto | null"))]
    pub entry: Option<MetaEntryDto>,
    /// Whether the value control holds nothing. A checkbox never does.
    pub blank: bool,
    /// Why the key is unusable. A row with neither key nor value is not yet
    /// filled in, so it has no problem.
    #[cfg_attr(
        target_arch = "wasm32",
        serde(serialize_with = "serialize_problem"),
        tsify(type = "string | null")
    )]
    pub key_error: Option<MetaKeyProblem>,
    /// Why the value does not fit its type, such as `not a date`. The entry
    /// then holds it as text.
    #[cfg_attr(target_arch = "wasm32", tsify(type = "string | null"))]
    pub value_error: Option<String>,
}

/// Writes a key problem as the sentence it displays as.
#[cfg(target_arch = "wasm32")]
#[expect(clippy::ref_option, reason = "serde passes a reference to the field")]
fn serialize_problem<S>(problem: &Option<MetaKeyProblem>, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    problem
        .map(|reason| reason.to_string())
        .serialize(serializer)
}

impl MetaDraft {
    /// Seeds a draft from a loaded entry, or a blank one when `source` is `None`.
    ///
    /// # Arguments
    ///
    /// * `source` - The entry as loaded, if this row has one.
    /// * `keys` - The registry snapshot, which decides the type when it knows the key.
    /// * `default_commodity` - Commodity to seed a fresh amount row with.
    #[must_use = "returns the seeded `MetaDraft` without attaching it to a row"]
    pub fn seed(
        source: Option<&MetaEntryDto>,
        keys: &[MetaKeyDefDto],
        default_commodity: &str,
    ) -> Self {
        let key = source.map_or_default(|entry| entry.key.clone());
        let ty = registered_type(keys, &key)
            .or_else(|| source.map(|entry| entry.value.ty()))
            .unwrap_or(MetaTypeDto::Text);
        let mut draft = Self {
            key,
            ty,
            text: String::new(),
            boolean: false,
            commodity: default_commodity.to_owned(),
            account_id: String::new(),
        };
        if let Some(entry) = source {
            match entry.value {
                MetaValueDto::Boolean(flag) => draft.boolean = flag,
                MetaValueDto::Amount(ref amount) => {
                    draft.text = amount.value.to_string();
                    draft.commodity.clone_from(&amount.currency_code);
                }
                MetaValueDto::Account(ref id) => draft.account_id.clone_from(id),
                MetaValueDto::Text(_)
                | MetaValueDto::Number(_)
                | MetaValueDto::Date(_)
                | MetaValueDto::Timestamp(_) => draft.text = canonical_text(&entry.value),
            }
        }
        draft
    }
}

/// Returns the type the registry snapshot holds for `key`.
///
/// The backend normalises a key to ASCII lowercase, so the lookup ignores case:
/// a key typed `Payee` is the registered `payee` and must not read as an
/// unregistered key needing creation.
///
/// # Arguments
///
/// * `keys` - The registry snapshot.
/// * `key` - The key to look up.
#[must_use = "returns the registered type of `key`, if the registry has it"]
pub fn registered_type(keys: &[MetaKeyDefDto], key: &str) -> Option<MetaTypeDto> {
    keys.iter()
        .find(|def| def.key.eq_ignore_ascii_case(key))
        .map(|def| def.ty)
}

/// Renders a value in the canonical string form the backend parses back.
///
/// Mirrors `bc_models::MetaValue::canonical`, which is unreachable here: the
/// WASM bundle must never pull in `bc-models`. The forms must stay identical
/// because what the editor emits is parsed by `MetaType::parse_value`, that
/// method's inverse.
///
/// # Arguments
///
/// * `value` - The value to render.
#[must_use = "returns the canonical string form of `value`"]
pub fn canonical_text(value: &MetaValueDto) -> String {
    match *value {
        MetaValueDto::Text(ref text) => text.clone(),
        MetaValueDto::Number(number) => number.to_string(),
        MetaValueDto::Boolean(flag) => flag.to_string(),
        MetaValueDto::Date(day) => day.to_string(),
        MetaValueDto::Timestamp(stamp) => stamp.to_string(),
        MetaValueDto::Amount(ref amount) => {
            format!("{} {}", amount.value, amount.currency_code)
        }
        MetaValueDto::Account(ref id) => id.clone(),
    }
}

/// Reads a drafted row.
///
/// A row the store flagged is one text box whatever its key's type. It saves
/// exactly what the user typed, and the write path parses it and derives the
/// flag afresh.
///
/// # Arguments
///
/// * `draft` - The row's controls.
/// * `flagged` - Whether the store flagged the value the row loaded with.
///
/// # Returns
///
/// The entry to save, and what is wrong with the key or the value.
#[must_use = "returns the reading; the draft is unchanged"]
pub fn settle(draft: &MetaDraft, flagged: bool) -> SettledMeta {
    let blank = if flagged {
        draft.text.trim().is_empty()
    } else {
        is_blank(draft)
    };
    let (value, fits) = if flagged {
        (
            MetaValueDto::Text(draft.text.clone()),
            text_parses_as(draft.ty, &draft.text),
        )
    } else {
        typed_value(draft).map_or_else(
            || (MetaValueDto::Text(raw_text(draft)), blank),
            |value| (value, true),
        )
    };
    let key = validate_meta_key(draft.key.trim());
    SettledMeta {
        key_error: key
            .as_ref()
            .err()
            .copied()
            .filter(|problem| !(blank && matches!(problem, MetaKeyProblem::Empty))),
        entry: key
            .ok()
            .filter(|_| !blank)
            .map(|name| MetaEntryDto::new(name, value)),
        blank,
        value_error: (!fits).then(|| misfit(draft.ty)),
    }
}

/// Words a value that does not fit `ty`.
fn misfit(ty: MetaTypeDto) -> String {
    let article = match ty {
        MetaTypeDto::Amount | MetaTypeDto::Account => "an",
        MetaTypeDto::Text
        | MetaTypeDto::Number
        | MetaTypeDto::Boolean
        | MetaTypeDto::Date
        | MetaTypeDto::Timestamp => "a",
    };
    format!("not {article} {}", ty.label())
}

/// The draft's value in its own type, or `None` when the controls do not hold
/// one.
fn typed_value(draft: &MetaDraft) -> Option<MetaValueDto> {
    let text = draft.text.trim();
    match draft.ty {
        MetaTypeDto::Text => Some(MetaValueDto::Text(draft.text.clone())),
        MetaTypeDto::Boolean => Some(MetaValueDto::Boolean(draft.boolean)),
        MetaTypeDto::Number => text.parse::<Decimal>().ok().map(MetaValueDto::Number),
        MetaTypeDto::Date => text.parse::<Date>().ok().map(MetaValueDto::Date),
        MetaTypeDto::Timestamp => text.parse::<Timestamp>().ok().map(MetaValueDto::Timestamp),
        MetaTypeDto::Amount => {
            let code = draft.commodity.trim();
            if code.is_empty() {
                return None;
            }
            let number = text.parse::<Decimal>().ok()?;
            Some(MetaValueDto::Amount(Amount::new(number, code)))
        }
        MetaTypeDto::Account => {
            let id = draft.account_id.trim();
            (!id.is_empty()).then(|| MetaValueDto::Account(id.to_owned()))
        }
    }
}

/// Returns whether `text` parses as `ty` the way the write path will parse it.
///
/// Mirrors `bc_models::MetaType::parse_value`, which is unreachable here: the
/// WASM bundle must never pull in `bc-models`. It trims nothing, because that
/// method trims nothing either.
///
/// `account` is the one type this cannot answer, because an account id is a
/// typed id whose parser lives in `bc-models`. A flagged account row therefore
/// reads as unparsed, which is what an account path — the text such an entry
/// actually holds — is.
///
/// # Arguments
///
/// * `ty` - The key's registered type.
/// * `text` - The raw text the row would send.
#[must_use = "returns whether the write path would accept `text` as `ty`"]
fn text_parses_as(ty: MetaTypeDto, text: &str) -> bool {
    match ty {
        MetaTypeDto::Text => true,
        MetaTypeDto::Number => text.parse::<Decimal>().is_ok(),
        MetaTypeDto::Boolean => text == "true" || text == "false",
        MetaTypeDto::Date => text.parse::<Date>().is_ok(),
        MetaTypeDto::Timestamp => text.parse::<Timestamp>().is_ok(),
        MetaTypeDto::Amount => text.split_once(' ').is_some_and(|(value, commodity)| {
            !commodity.is_empty() && value.parse::<Decimal>().is_ok()
        }),
        MetaTypeDto::Account => false,
    }
}

/// Returns whether a draft holds no value at all.
///
/// A checkbox always holds a value, so a boolean row is never blank.
fn is_blank(draft: &MetaDraft) -> bool {
    match draft.ty {
        MetaTypeDto::Boolean => false,
        MetaTypeDto::Account => draft.account_id.trim().is_empty() && draft.text.trim().is_empty(),
        MetaTypeDto::Text
        | MetaTypeDto::Number
        | MetaTypeDto::Date
        | MetaTypeDto::Timestamp
        | MetaTypeDto::Amount => draft.text.trim().is_empty(),
    }
}

/// The text of a value that does not fit its type, for the write path to flag.
fn raw_text(draft: &MetaDraft) -> String {
    if draft.ty == MetaTypeDto::Amount {
        format!("{} {}", draft.text.trim(), draft.commodity.trim())
            .trim()
            .to_owned()
    } else {
        draft.text.clone()
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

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

    /// Whether an unflagged row holding `draft` reports a misfit value.
    fn misfits(draft: &MetaDraft) -> bool {
        settle(draft, false).value_error.is_some()
    }

    #[rstest]
    #[case(MetaTypeDto::Text, "anything at all", true)]
    #[case(MetaTypeDto::Number, "1502.50", true)]
    #[case(MetaTypeDto::Number, "not-a-number", false)]
    #[case(MetaTypeDto::Date, "2026-05-02", true)]
    #[case(MetaTypeDto::Date, "2026-13-99", false)]
    #[case(MetaTypeDto::Timestamp, "2023-11-14T22:13:20Z", true)]
    #[case(MetaTypeDto::Timestamp, "yesterday", false)]
    fn the_live_parse_predicate_reads_the_text_controls(
        #[case] ty: MetaTypeDto,
        #[case] text: &str,
        #[case] expected: bool,
    ) {
        assert_eq!(!misfits(&draft(ty, "k", text)), expected);
    }

    #[test]
    fn a_boolean_always_parses() {
        assert!(!misfits(&draft(MetaTypeDto::Boolean, "k", "")));
    }

    #[test]
    fn an_amount_needs_a_number_and_a_commodity() {
        let mut d = draft(MetaTypeDto::Amount, "budgeted", "42.00");
        assert!(misfits(&d), "no commodity");
        d.commodity = "AUD".to_owned();
        assert!(!misfits(&d));
        d.text = "lots".to_owned();
        assert!(misfits(&d), "no number");
    }

    #[test]
    fn an_account_needs_a_picked_id() {
        let mut d = draft(MetaTypeDto::Account, "offset", "Assets:Bank");
        assert!(misfits(&d), "typed text is not a picked account");
        d.account_id = ACCOUNT_ID.to_owned();
        assert!(!misfits(&d));
    }

    #[test]
    fn canonical_text_renders_each_type_in_the_form_the_backend_parses() {
        let rendered: Vec<String> = seven_entries()
            .iter()
            .map(|entry| canonical_text(&entry.value))
            .collect();
        assert_eq!(
            rendered,
            vec![
                "Generic Grocer".to_owned(),
                "1502.50".to_owned(),
                "true".to_owned(),
                "2026-05-02".to_owned(),
                "2023-11-14T22:13:20Z".to_owned(),
                "42.00 AUD".to_owned(),
                ACCOUNT_ID.to_owned(),
            ],
            "these are MetaType::parse_value's accepted forms; drifting from them \
             turns a round trip into a mismatch"
        );
    }

    #[rstest]
    #[case("due date", Some(MetaKeyProblem::InvalidChar { found: ' ' }))]
    #[case("1nvoice", Some(MetaKeyProblem::LeadingChar { found: '1' }))]
    #[case("due-date", None)]
    #[case("Due-Date", None)]
    fn the_hint_names_the_rule_the_key_broke(
        #[case] key: &str,
        #[case] expected: Option<MetaKeyProblem>,
    ) {
        let row = draft(MetaTypeDto::Text, key, "a value");
        assert_eq!(settle(&row, false).key_error, expected);
    }

    #[test]
    fn a_valued_row_with_no_key_is_hinted() {
        let row = draft(MetaTypeDto::Text, "  ", "orphaned");
        assert_eq!(settle(&row, false).key_error, Some(MetaKeyProblem::Empty));
    }

    #[rstest]
    #[case(MetaTypeDto::Text, "anything", true)]
    #[case(MetaTypeDto::Number, "1502.50", true)]
    #[case(MetaTypeDto::Number, "1502.50 ", false)]
    #[case(MetaTypeDto::Boolean, "true", true)]
    #[case(MetaTypeDto::Boolean, "yes", false)]
    #[case(MetaTypeDto::Date, "2026-05-02", true)]
    #[case(MetaTypeDto::Timestamp, "2023-11-14T22:13:20Z", true)]
    #[case(MetaTypeDto::Amount, "42.00 AUD", true)]
    #[case(MetaTypeDto::Amount, "42.00", false)]
    #[case(MetaTypeDto::Amount, "42.00 ", false)]
    #[case(MetaTypeDto::Account, ACCOUNT_ID, false)]
    fn the_badge_reads_the_text_the_way_the_write_path_will(
        #[case] ty: MetaTypeDto,
        #[case] text: &str,
        #[case] expected: bool,
    ) {
        assert_eq!(
            text_parses_as(ty, text),
            expected,
            "these are MetaType::parse_value's accepted forms, untrimmed"
        );
    }

    #[rstest]
    #[case::number(MetaTypeDto::Number, "1,234.50", "1,234.50", "not a number")]
    #[case::amount(MetaTypeDto::Amount, " 1,234.50 ", "1,234.50 AUD", "not an amount")]
    #[case::date(MetaTypeDto::Date, "2026-13-99", "2026-13-99", "not a date")]
    fn a_misfit_value_is_saved_as_text_with_a_reason(
        #[case] ty: MetaTypeDto,
        #[case] text: &str,
        #[case] saved: &str,
        #[case] error: &str,
    ) {
        let row = MetaDraft {
            commodity: "AUD".to_owned(),
            ..draft(ty, "invoice", text)
        };
        assert_eq!(
            settle(&row, false),
            SettledMeta {
                entry: Some(MetaEntryDto::new(
                    "invoice",
                    MetaValueDto::Text(saved.to_owned())
                )),
                blank: false,
                key_error: None,
                value_error: Some(error.to_owned()),
            }
        );
    }

    #[test]
    fn a_cleared_value_is_left_out_without_an_error() {
        let row = draft(MetaTypeDto::Number, "invoice", " ");
        assert_eq!(
            settle(&row, false),
            SettledMeta {
                entry: None,
                blank: true,
                key_error: None,
                value_error: None,
            }
        );
    }
}
