//! What a report declares about its parameters, and the check of a run's
//! values against it.

use std::collections::HashMap;

use jiff::civil::Date;

use super::Error;

/// What a report is and the parameters a run takes.
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
pub struct Info {
    /// The name shown for the report.
    #[builder(into)]
    pub title: String,
    /// One line saying what the report answers.
    #[builder(into)]
    pub description: String,
    /// The parameters, in the order to ask for them.
    #[builder(default)]
    pub params: Vec<ParamSpec>,
}

/// One value a [`ParamKind::Choice`] offers.
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
pub struct ChoiceOption {
    /// What the run receives.
    #[builder(into)]
    pub value: String,
    /// What a person sees.
    #[builder(into)]
    pub label: String,
}

/// What a parameter accepts.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParamKind {
    /// A string.
    Text,
    /// A calendar date.
    Date,
    /// Two dates, inclusive start and exclusive end.
    Range,
    /// An account path.
    Account,
    /// A tag path.
    Tag,
    /// A flag.
    Boolean,
    /// One value out of a listed set.
    Choice(Vec<ChoiceOption>),
}

/// The value of a parameter, in the variant of its [`ParamKind`].
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParamValue {
    /// A string.
    Text(String),
    /// A calendar date.
    Date(Date),
    /// A span of days.
    Range {
        /// The first day.
        from: Date,
        /// The day after the last.
        until: Date,
    },
    /// An account path.
    Account(String),
    /// A tag path.
    Tag(String),
    /// A flag.
    Boolean(bool),
    /// The [`ChoiceOption::value`] of one listed option.
    Choice(String),
}

/// One parameter of a run.
#[non_exhaustive]
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
pub struct ParamSpec {
    /// What the value is filed under.
    #[builder(into)]
    pub key: String,
    /// What a person sees.
    #[builder(into)]
    pub label: String,
    /// A run without a value is refused.
    #[builder(default)]
    pub required: bool,
    /// What the parameter accepts.
    pub kind: ParamKind,
    /// The value of a parameter the caller omits.
    pub default: Option<ParamValue>,
}

/// Resolves the values of a run against what the report declares.
///
/// A given value wins over the default. A parameter with neither is left out
/// unless it is required.
///
/// # Returns
///
/// The values in the order of `specs`.
///
/// # Errors
///
/// Returns [`Error::InvalidParam`] for a key no spec names or given twice, a
/// required parameter without a value, and a given or default value that its
/// spec does not accept.
#[inline]
pub fn check_params(
    specs: &[ParamSpec],
    given: Vec<(String, ParamValue)>,
) -> Result<Vec<(String, ParamValue)>, Error> {
    let mut values = HashMap::with_capacity(given.len());
    for (key, value) in given {
        if !specs.iter().any(|spec| spec.key == key) {
            return Err(invalid(&key, "unknown parameter"));
        }
        if values.insert(key.clone(), value).is_some() {
            return Err(invalid(&key, "given more than once"));
        }
    }

    let mut checked = Vec::with_capacity(specs.len());
    for spec in specs {
        let Some(value) = values.remove(&spec.key).or_else(|| spec.default.clone()) else {
            if spec.required {
                return Err(invalid(&spec.key, "a value is required"));
            }
            continue;
        };
        check_value(spec, &value)?;
        checked.push((spec.key.clone(), value));
    }
    Ok(checked)
}

/// Checks one value against the kind its spec declares.
fn check_value(spec: &ParamSpec, value: &ParamValue) -> Result<(), Error> {
    let key = &spec.key;
    match (&spec.kind, value) {
        (ParamKind::Text, ParamValue::Text(_))
        | (ParamKind::Date, ParamValue::Date(_))
        | (ParamKind::Account, ParamValue::Account(_))
        | (ParamKind::Tag, ParamValue::Tag(_))
        | (ParamKind::Boolean, ParamValue::Boolean(_)) => Ok(()),
        (ParamKind::Range, ParamValue::Range { from, until }) => {
            if until < from {
                return Err(invalid(key, "the range ends before it starts"));
            }
            Ok(())
        }
        (ParamKind::Choice(options), ParamValue::Choice(choice)) => {
            if !options.iter().any(|option| option.value == *choice) {
                return Err(invalid(
                    key,
                    &format!("`{choice}` is not one of the choices"),
                ));
            }
            Ok(())
        }
        (kind, _) => {
            let expected = match kind {
                ParamKind::Text => "a text",
                ParamKind::Date => "a date",
                ParamKind::Range => "a range",
                ParamKind::Account => "an account",
                ParamKind::Tag => "a tag",
                ParamKind::Boolean => "a boolean",
                ParamKind::Choice(_) => "a choice",
            };
            Err(invalid(key, &format!("expected {expected}")))
        }
    }
}

/// The error for the parameter `key`.
fn invalid(key: &str, problem: &str) -> Error {
    Error::InvalidParam(format!("{key}: {problem}"))
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    fn statement(default: &str) -> ParamSpec {
        let option = |value: &str| ChoiceOption::builder().value(value).label(value).build();
        ParamSpec::builder()
            .key("statement")
            .label("Statement")
            .required(true)
            .kind(ParamKind::Choice(vec![option("latest"), option("2026-12")]))
            .default(ParamValue::Choice(default.into()))
            .build()
    }

    fn of_kind(key: &str, kind: ParamKind) -> ParamSpec {
        ParamSpec::builder()
            .key(key)
            .label(key)
            .required(true)
            .kind(kind)
            .build()
    }

    #[rstest]
    #[case::default_fills(vec![], Ok(vec![("statement".into(), ParamValue::Choice("latest".into()))]))]
    #[case::given_wins_over_default(
        vec![("statement".into(), ParamValue::Choice("2026-12".into()))],
        Ok(vec![("statement".into(), ParamValue::Choice("2026-12".into()))])
    )]
    #[case::unknown_key(vec![("nope".into(), ParamValue::Boolean(true))], Err("nope: unknown parameter"))]
    #[case::wrong_kind(vec![("statement".into(), ParamValue::Boolean(true))], Err("statement: expected a choice"))]
    #[case::outside_set(vec![("statement".into(), ParamValue::Choice("1999-01".into()))], Err("statement: `1999-01` is not one of the choices"))]
    #[case::given_twice(
        vec![
            ("statement".into(), ParamValue::Choice("latest".into())),
            ("statement".into(), ParamValue::Choice("2026-12".into())),
        ],
        Err("statement: given more than once")
    )]
    fn check_params_against_a_choice_spec(
        #[case] given: Vec<(String, ParamValue)>,
        #[case] expected: Result<Vec<(String, ParamValue)>, &str>,
    ) {
        let checked = check_params(&[statement("latest")], given);
        assert_eq!(
            checked.map_err(|e| e.to_string()),
            expected.map_err(|m| Error::InvalidParam(m.into()).to_string())
        );
    }

    #[test]
    fn an_optional_param_without_value_or_default_is_left_out() {
        let note = ParamSpec::builder()
            .key("note")
            .label("Note")
            .kind(ParamKind::Text)
            .build();
        assert_eq!(check_params(&[note], vec![]), Ok(vec![]));
    }

    #[rstest]
    #[case::required_without_value(
        of_kind("from", ParamKind::Date),
        vec![],
        "from: a value is required"
    )]
    #[case::range_ends_before_it_starts(
        of_kind("window", ParamKind::Range),
        vec![(
            "window".into(),
            ParamValue::Range { from: date(2026, 7, 2), until: date(2026, 7, 1) },
        )],
        "window: the range ends before it starts"
    )]
    #[case::default_outside_set(
        statement("1999-01"),
        vec![],
        "statement: `1999-01` is not one of the choices"
    )]
    fn check_params_refuses(
        #[case] spec: ParamSpec,
        #[case] given: Vec<(String, ParamValue)>,
        #[case] message: &str,
    ) {
        let error = check_params(&[spec], given).expect_err("the value is refused");
        assert_eq!(
            error.to_string(),
            Error::InvalidParam(message.into()).to_string()
        );
    }
}
