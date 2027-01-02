//! What a report declares about itself and the values a run hands it.

use crate::Date;
use crate::report::ReportError;

/// What a report is and the parameters a run takes.
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ReportInfo {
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
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ChoiceOption {
    /// What the run receives.
    #[builder(into)]
    pub value: String,
    /// What a person sees.
    #[builder(into)]
    pub label: String,
}

/// What a parameter accepts.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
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
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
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
#[derive(bon::Builder, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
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

/// The values of one run, read by key.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Params(Vec<(String, ParamValue)>);

impl Params {
    /// Holds `values` as key and value pairs.
    #[inline]
    #[must_use = "constructs the values without reading them"]
    pub fn new(values: Vec<(String, ParamValue)>) -> Self {
        Self(values)
    }

    /// The value filed under `key`, if any.
    #[inline]
    #[must_use = "looks a value up and changes nothing"]
    pub fn get(&self, key: &str) -> Option<&ParamValue> {
        self.0
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, value)| value)
    }

    /// The value filed under `key`, which must be present.
    fn value(&self, key: &str) -> Result<&ParamValue, ReportError> {
        self.get(key)
            .ok_or_else(|| ReportError::InvalidParam(format!("{key}: no value")))
    }

    /// The text filed under `key`.
    ///
    /// # Errors
    ///
    /// Returns [`ReportError::InvalidParam`] when `key` has no value or its
    /// value is of another kind.
    #[inline]
    pub fn text(&self, key: &str) -> Result<&str, ReportError> {
        let ParamValue::Text(text) = self.value(key)? else {
            return Err(wrong_kind(key, "a text"));
        };
        Ok(text)
    }

    /// The date filed under `key`.
    ///
    /// # Errors
    ///
    /// Returns [`ReportError::InvalidParam`] when `key` has no value or its
    /// value is of another kind.
    #[inline]
    pub fn date(&self, key: &str) -> Result<&Date, ReportError> {
        let ParamValue::Date(date) = self.value(key)? else {
            return Err(wrong_kind(key, "a date"));
        };
        Ok(date)
    }

    /// The range filed under `key`.
    ///
    /// # Errors
    ///
    /// Returns [`ReportError::InvalidParam`] when `key` has no value or its
    /// value is of another kind.
    #[inline]
    pub fn range(&self, key: &str) -> Result<(&Date, &Date), ReportError> {
        let ParamValue::Range { from, until } = self.value(key)? else {
            return Err(wrong_kind(key, "a range"));
        };
        Ok((from, until))
    }

    /// The account filed under `key`.
    ///
    /// # Errors
    ///
    /// Returns [`ReportError::InvalidParam`] when `key` has no value or its
    /// value is of another kind.
    #[inline]
    pub fn account(&self, key: &str) -> Result<&str, ReportError> {
        let ParamValue::Account(path) = self.value(key)? else {
            return Err(wrong_kind(key, "an account"));
        };
        Ok(path)
    }

    /// The tag filed under `key`.
    ///
    /// # Errors
    ///
    /// Returns [`ReportError::InvalidParam`] when `key` has no value or its
    /// value is of another kind.
    #[inline]
    pub fn tag(&self, key: &str) -> Result<&str, ReportError> {
        let ParamValue::Tag(path) = self.value(key)? else {
            return Err(wrong_kind(key, "a tag"));
        };
        Ok(path)
    }

    /// The boolean filed under `key`.
    ///
    /// # Errors
    ///
    /// Returns [`ReportError::InvalidParam`] when `key` has no value or its
    /// value is of another kind.
    #[inline]
    pub fn boolean(&self, key: &str) -> Result<bool, ReportError> {
        let ParamValue::Boolean(flag) = self.value(key)? else {
            return Err(wrong_kind(key, "a boolean"));
        };
        Ok(*flag)
    }

    /// The choice filed under `key`.
    ///
    /// # Errors
    ///
    /// Returns [`ReportError::InvalidParam`] when `key` has no value or its
    /// value is of another kind.
    #[inline]
    pub fn choice(&self, key: &str) -> Result<&str, ReportError> {
        let ParamValue::Choice(value) = self.value(key)? else {
            return Err(wrong_kind(key, "a choice"));
        };
        Ok(value)
    }
}

/// The error for a value of another kind than `kind`, which carries its
/// article.
fn wrong_kind(key: &str, kind: &str) -> ReportError {
    ReportError::InvalidParam(format!("{key}: not {kind}"))
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::present("owner", Ok("alex"))]
    #[case::absent("missing", Err(ReportError::InvalidParam("missing: no value".into())))]
    #[case::wrong_kind("flag", Err(ReportError::InvalidParam("flag: not a choice".into())))]
    fn params_choice_reads_by_key(#[case] key: &str, #[case] expected: Result<&str, ReportError>) {
        let params = Params::new(vec![
            ("owner".into(), ParamValue::Choice("alex".into())),
            ("flag".into(), ParamValue::Boolean(true)),
        ]);
        assert_eq!(params.choice(key), expected);
    }

    #[test]
    fn params_range_returns_the_start_then_the_end() {
        let from = Date::new(2026, 7, 1);
        let until = Date::new(2027, 7, 1);
        let params = Params::new(vec![(
            "period".into(),
            ParamValue::Range {
                from: from.clone(),
                until: until.clone(),
            },
        )]);
        assert_eq!(params.range("period"), Ok((&from, &until)));
    }
}
