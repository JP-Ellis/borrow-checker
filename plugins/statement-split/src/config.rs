//! The saved config of a statement split report.

use std::collections::HashSet;

use bc_sdk::report::ReportError;
use serde::Deserialize;

/// The name of the share whose purchases no one owner answers for.
pub const CONFLICT: &str = "Conflict";

/// The name of the group of payments.
pub const PAYMENT: &str = "Payment";

/// The name of the row that adds up the others.
pub const TOTAL: &str = "Total";

/// The names the report gives its own rows and groups, which the label of an
/// owner or of another account would collide with.
pub const RESERVED_LABELS: [&str; 3] = [CONFLICT, PAYMENT, TOTAL];

/// What the key of each transaction group starts with, unless the group is an
/// owner's. An owner's group has the owner's label as its key.
pub const RESERVED_PREFIX: &str = "report:";

/// One person or purpose that takes a share of the card.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Owner {
    /// The name shown in the report.
    pub label: String,
    /// The tag that gives a purchase to this owner, absent for the default
    /// owner.
    pub tag: Option<String>,
    /// The account this owner's share is paid from.
    pub envelope: String,
}

/// The saved config.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// The card.
    pub account: String,
    /// The last day of a statement, 1 to 31.
    pub close_day: u8,
    /// The account whose subtree holds the envelopes.
    pub funding: String,
    /// Who shares the card.
    pub owners: Vec<Owner>,
    /// The metadata key holding the date the bank processed a row.
    #[serde(default = "default_processed_key")]
    pub processed_key: String,
    /// The metadata key naming the statement a row belongs to.
    #[serde(default = "default_statement_key")]
    pub statement_key: String,
}

/// The `processed_key` of a config that names none.
fn default_processed_key() -> String {
    "processed".to_owned()
}

/// The `statement_key` of a config that names none.
fn default_statement_key() -> String {
    "statement".to_owned()
}

/// Whether `path` is `ancestor` or lies beneath it.
fn is_within(path: &str, ancestor: &str) -> bool {
    path.strip_prefix(ancestor)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(':'))
}

/// `tag` in the form that equal tags share. The ledger ignores the case of a
/// tag, by Rust's per-character lowercase mapping.
fn fold(tag: &str) -> String {
    tag.chars().flat_map(char::to_lowercase).collect()
}

impl Config {
    /// Reads and checks a saved config.
    ///
    /// # Errors
    ///
    /// Returns [`ReportError::InvalidConfig`] when the text is not a config or
    /// the config is incoherent.
    pub fn parse(json: &str) -> Result<Self, ReportError> {
        let config: Self = serde_json::from_str(json)?;
        config.validate()?;
        Ok(config)
    }

    /// The owner of everything that no tag claims.
    ///
    /// # Panics
    ///
    /// Panics on a config that [`Config::parse`] did not check.
    pub fn default_owner(&self) -> &Owner {
        self.owners
            .iter()
            .find(|owner| owner.tag.is_none())
            .expect("parse requires a default owner")
    }

    /// The owner whose tag is `tag` or an ancestor of it, ignoring case.
    pub fn owner_of_tag(&self, tag: &str) -> Option<&Owner> {
        let tag = fold(tag);
        self.owners.iter().find(|owner| {
            owner
                .tag
                .as_deref()
                .is_some_and(|owned| is_within(&tag, &fold(owned)))
        })
    }

    /// The owner whose envelope is exactly `account`.
    pub fn owner_of_envelope(&self, account: &str) -> Option<&Owner> {
        self.owners.iter().find(|owner| owner.envelope == account)
    }

    /// Whether `account` is the funding account or lies beneath it.
    pub fn in_funding(&self, account: &str) -> bool {
        is_within(account, &self.funding)
    }

    /// Refuses a config under which a share could not be worked out.
    fn validate(&self) -> Result<(), ReportError> {
        let refuse = |message: String| Err(ReportError::InvalidConfig(message));

        for (field, value) in [
            ("account", &self.account),
            ("funding", &self.funding),
            ("processed_key", &self.processed_key),
            ("statement_key", &self.statement_key),
        ] {
            if value.is_empty() {
                return refuse(format!("{field}: must not be empty"));
            }
        }
        // The ledger lowercases metadata keys.
        if self.statement_key.eq_ignore_ascii_case(&self.processed_key) {
            return refuse(format!(
                "statement_key: `{}` is also the processed_key",
                self.statement_key
            ));
        }
        if self.in_funding(&self.account) {
            return refuse(format!(
                "account: `{}` is within the funding account `{}`",
                self.account, self.funding
            ));
        }
        if !(1..=31).contains(&self.close_day) {
            return refuse(format!("close_day: {} is outside 1 to 31", self.close_day));
        }
        match self
            .owners
            .iter()
            .filter(|owner| owner.tag.is_none())
            .count()
        {
            1 => {}
            0 => {
                return refuse(
                    "owners: every owner has a tag; exactly one must have none".to_owned(),
                );
            }
            untagged => {
                return refuse(format!(
                    "owners: {untagged} owners have no tag; exactly one must"
                ));
            }
        }

        let mut labels = HashSet::new();
        let mut tags = HashSet::new();
        let mut envelopes = HashSet::new();
        for owner in &self.owners {
            let label = owner.label.as_str();
            if label.is_empty() {
                return refuse("owners: a label is empty".to_owned());
            }
            if RESERVED_LABELS.contains(&label) {
                return refuse(format!(
                    "owners: the label `{label}` is one the report uses"
                ));
            }
            if label.starts_with(RESERVED_PREFIX) {
                return refuse(format!(
                    "owners: the label `{label}` starts with `{RESERVED_PREFIX}`, which the report uses"
                ));
            }
            if !labels.insert(label) {
                return refuse(format!("owners: the label `{label}` appears twice"));
            }
            if let Some(tag) = owner.tag.as_deref() {
                if tag.trim() != tag {
                    return refuse(format!(
                        "owners: the tag `{tag}` starts or ends with a space"
                    ));
                }
                if tag.split(':').any(str::is_empty) {
                    return refuse(format!("owners: the tag `{tag}` has an empty segment"));
                }
                if tag.starts_with('#') {
                    return refuse(format!("owners: the tag `{tag}` starts with `#`"));
                }
                if !tags.insert(fold(tag)) {
                    return refuse(format!("owners: the tag `{tag}` appears twice"));
                }
            }
            let envelope = owner.envelope.as_str();
            if envelope.is_empty() {
                return refuse(format!("owners: the envelope of `{label}` is empty"));
            }
            if !envelopes.insert(envelope) {
                return refuse(format!("owners: the envelope `{envelope}` appears twice"));
            }
            if !self.in_funding(envelope) {
                return refuse(format!(
                    "owners: the envelope `{envelope}` is not under `{}`",
                    self.funding
                ));
            }
        }

        // A tag beneath two owners would have no single owner.
        let owned = || self.owners.iter().filter_map(|owner| owner.tag.as_deref());
        for tag in owned() {
            let folded = fold(tag);
            if let Some(ancestor) = owned().find(|other| {
                let other = fold(other);
                other != folded && is_within(&folded, &other)
            }) {
                return refuse(format!(
                    "owners: the tag `{tag}` lies beneath the tag `{ancestor}`"
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_sdk::report::ReportError;
    use bc_sdk::report::Reporter;
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;
    use crate::StatementSplitReport;

    const EXAMPLE: &str = r#"{
        "account": "Liabilities:Card",
        "close_day": 15,
        "funding": "Assets:Bank:Offset",
        "owners": [
            { "label": "Alex",    "tag": "alex",    "envelope": "Assets:Bank:Offset:Alex" },
            { "label": "Sam",     "tag": "sam",     "envelope": "Assets:Bank:Offset:Sam" },
            { "label": "Holiday", "tag": "holiday", "envelope": "Assets:Bank:Offset:Holiday" },
            { "label": "Joint",                     "envelope": "Assets:Bank:Offset:Joint" }
        ]
    }"#;

    /// The example config with one piece of its text replaced.
    fn edited(from: &str, to: &str) -> String {
        assert!(EXAMPLE.contains(from), "the example holds {from}");
        EXAMPLE.replacen(from, to, 1)
    }

    fn label(owner: Option<&Owner>) -> Option<&str> {
        owner.map(|found| found.label.as_str())
    }

    #[test]
    fn the_example_config_parses_with_default_keys() {
        let config = Config::parse(EXAMPLE).expect("the example is valid");

        assert_eq!(config.account, "Liabilities:Card");
        assert_eq!(config.close_day, 15);
        assert_eq!(config.processed_key, "processed");
        assert_eq!(config.statement_key, "statement");
        assert_eq!(config.default_owner().label, "Joint");
    }

    #[rstest]
    #[case::no_default_owner(
        edited(r#""label": "Joint","#, r#""label": "Joint", "tag": "joint","#),
        "owners: every owner has a tag; exactly one must have none"
    )]
    #[case::two_default_owners(
        edited(r#""tag": "sam","#, ""),
        "owners: 2 owners have no tag; exactly one must"
    )]
    #[case::repeated_tag(
        edited(r#""tag": "sam""#, r#""tag": "alex""#),
        "owners: the tag `alex` appears twice"
    )]
    #[case::repeated_envelope(
        edited("Offset:Sam", "Offset:Alex"),
        "owners: the envelope `Assets:Bank:Offset:Alex` appears twice"
    )]
    #[case::close_day_zero(
        edited(r#""close_day": 15"#, r#""close_day": 0"#),
        "close_day: 0 is outside 1 to 31"
    )]
    #[case::close_day_32(
        edited(r#""close_day": 15"#, r#""close_day": 32"#),
        "close_day: 32 is outside 1 to 31"
    )]
    #[case::envelope_outside_funding(
        edited("Assets:Bank:Offset:Alex", "Assets:Other:Alex"),
        "owners: the envelope `Assets:Other:Alex` is not under `Assets:Bank:Offset`"
    )]
    #[case::nested_owner_tags(
        edited(r#""tag": "sam""#, r#""tag": "alex:gift""#),
        "owners: the tag `alex:gift` lies beneath the tag `alex`"
    )]
    #[case::unknown_field(
        edited(r#""close_day""#, r#""colour": "red", "close_day""#),
        "unknown field `colour`"
    )]
    #[case::repeated_tag_in_another_case(
        edited(r#""tag": "sam""#, r#""tag": "Alex""#),
        "owners: the tag `Alex` appears twice"
    )]
    #[case::nested_owner_tags_in_another_case(
        edited(r#""tag": "sam""#, r#""tag": "ALEX:gift""#),
        "owners: the tag `ALEX:gift` lies beneath the tag `alex`"
    )]
    #[case::first_nested_tag_in_config_order(
        edited(r#""tag": "sam""#, r#""tag": "alex:gift""#)
            .replacen(r#""tag": "holiday""#, r#""tag": "alex:trip""#, 1),
        "owners: the tag `alex:gift` lies beneath the tag `alex`"
    )]
    #[case::repeated_label(
        edited(r#""label": "Sam""#, r#""label": "Alex""#),
        "owners: the label `Alex` appears twice"
    )]
    #[case::empty_label(
        edited(r#""label": "Sam""#, r#""label": """#),
        "owners: a label is empty"
    )]
    #[case::label_conflict(
        edited(r#""label": "Sam""#, r#""label": "Conflict""#),
        "owners: the label `Conflict` is one the report uses"
    )]
    #[case::label_payment(
        edited(r#""label": "Sam""#, r#""label": "Payment""#),
        "owners: the label `Payment` is one the report uses"
    )]
    #[case::label_total(
        edited(r#""label": "Sam""#, r#""label": "Total""#),
        "owners: the label `Total` is one the report uses"
    )]
    #[case::label_like_a_group_key(
        edited(r#""label": "Sam""#, r#""label": "report:Payment""#),
        "owners: the label `report:Payment` starts with `report:`, which the report uses"
    )]
    #[case::card_is_funding(
        edited(r#""Liabilities:Card""#, r#""Assets:Bank:Offset""#),
        "account: `Assets:Bank:Offset` is within the funding account `Assets:Bank:Offset`"
    )]
    #[case::card_beneath_funding(
        edited(r#""Liabilities:Card""#, r#""Assets:Bank:Offset:Card""#),
        "account: `Assets:Bank:Offset:Card` is within the funding account `Assets:Bank:Offset`"
    )]
    #[case::empty_tag(
        edited(r#""tag": "sam""#, r#""tag": """#),
        "owners: the tag `` has an empty segment"
    )]
    #[case::empty_tag_segment(
        edited(r#""tag": "sam""#, r#""tag": "sam::gift""#),
        "owners: the tag `sam::gift` has an empty segment"
    )]
    #[case::tag_with_leading_space(
        edited(r#""tag": "sam""#, r#""tag": " sam""#),
        "owners: the tag ` sam` starts or ends with a space"
    )]
    #[case::tag_with_trailing_tab(
        edited(r#""tag": "sam""#, r#""tag": "sam\t""#),
        "starts or ends with a space"
    )]
    #[case::tag_with_hash(
        edited(r#""tag": "sam""#, r##""tag": "#sam""##),
        "owners: the tag `#sam` starts with `#`"
    )]
    #[case::empty_account(edited(r#""Liabilities:Card""#, r#""""#), "account: must not be empty")]
    #[case::empty_funding(
        edited(r#""funding": "Assets:Bank:Offset""#, r#""funding": """#),
        "funding: must not be empty"
    )]
    #[case::empty_envelope(
        edited(r#""Assets:Bank:Offset:Sam""#, r#""""#),
        "owners: the envelope of `Sam` is empty"
    )]
    #[case::empty_processed_key(
        edited(r#""close_day""#, r#""processed_key": "", "close_day""#),
        "processed_key: must not be empty"
    )]
    #[case::empty_statement_key(
        edited(r#""close_day""#, r#""statement_key": "", "close_day""#),
        "statement_key: must not be empty"
    )]
    #[case::one_key_for_both(
        edited(r#""close_day""#, r#""statement_key": "processed", "close_day""#),
        "statement_key: `processed` is also the processed_key"
    )]
    #[case::one_key_in_two_cases(
        edited(r#""close_day""#, r#""statement_key": "Processed", "close_day""#),
        "statement_key: `Processed` is also the processed_key"
    )]
    fn validate_refuses(#[case] config: String, #[case] message: &str) {
        let refusal = StatementSplitReport.validate(&config);

        assert!(
            matches!(&refusal, Err(ReportError::InvalidConfig(m)) if m.contains(message)),
            "{refusal:?}"
        );
    }

    #[rstest]
    #[case::itself("alex", "alex", Some("Alex"))]
    #[case::a_child("alex", "alex:gift", Some("Alex"))]
    #[case::a_longer_name("alex", "alexander", None)]
    #[case::another_tag("alex", "food", None)]
    #[case::ledger_tag_in_another_case("alex", "Alex:Gift", Some("Alex"))]
    #[case::config_tag_in_another_case("ALEX", "alex:gift", Some("Alex"))]
    #[case::beyond_ascii("Émile", "émile", Some("Alex"))]
    fn owner_of_tag_matches_the_tag_and_its_children(
        #[case] configured: &str,
        #[case] tag: &str,
        #[case] owner: Option<&str>,
    ) {
        let config = Config::parse(&edited(
            r#""tag": "alex""#,
            &format!(r#""tag": "{configured}""#),
        ))
        .expect("the config is valid");

        assert_eq!(label(config.owner_of_tag(tag)), owner);
    }

    #[rstest]
    #[case::funding_itself("Assets:Bank:Offset", true, None)]
    #[case::envelope("Assets:Bank:Offset:Alex", true, Some("Alex"))]
    #[case::beneath_an_envelope("Assets:Bank:Offset:Alex:Spare", true, None)]
    #[case::sharing_a_prefix("Assets:Bank:Offset2", false, None)]
    fn an_account_is_placed_within_funding(
        #[case] account: &str,
        #[case] funded: bool,
        #[case] owner: Option<&str>,
    ) {
        let config = Config::parse(EXAMPLE).expect("the example is valid");

        assert_eq!(config.in_funding(account), funded);
        assert_eq!(label(config.owner_of_envelope(account)), owner);
    }
}
