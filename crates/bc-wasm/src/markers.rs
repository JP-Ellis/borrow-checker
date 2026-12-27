//! The rule that a currency marker (a code, symbol or alias) names one
//! commodity.

use std::collections::HashMap;
use std::collections::HashSet;

use bc_api::CommodityInfo;
#[cfg(target_arch = "wasm32")]
use serde::Serialize;
#[cfg(target_arch = "wasm32")]
use tsify::Tsify;

/// A marker that means two things.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(target_arch = "wasm32", derive(Serialize, Tsify))]
#[expect(clippy::exhaustive_structs, reason = "a marker and its claimants")]
pub struct Conflict {
    /// The marker.
    pub marker: String,
    /// The codes that claim it. They are equal when one commodity claims it
    /// twice.
    pub codes: [String; 2],
}

/// The first marker that two commodities claim, or one commodity claims twice.
///
/// Codes compare without case, symbols and aliases exactly. A symbol or alias
/// that repeats its own commodity's code is allowed, and a blank symbol is no
/// marker. Two commodities with the same code are not reported.
///
/// `bc-core` checks each write against the stored commodities by
/// `check_ambiguity`. This looks at a whole set of drafts before any is written.
///
/// # Arguments
///
/// * `commodities` - Every commodity as it would be stored.
///
/// # Returns
///
/// The conflict that should stop a save, or `None`.
#[must_use = "returns the first marker conflict, which should block saving"]
pub fn first_conflict(commodities: &[CommodityInfo]) -> Option<Conflict> {
    let mut owners: HashMap<String, &str> = HashMap::new();
    for commodity in commodities {
        let code = commodity.code.as_str();
        let markers = || {
            commodity
                .symbol
                .iter()
                .filter(|symbol| !symbol.is_empty())
                .chain(&commodity.aliases)
        };

        let mut seen = HashSet::new();
        if let Some(repeated) = markers().find(|marker| !seen.insert(*marker)) {
            return Some(Conflict {
                marker: repeated.clone(),
                codes: [code.to_owned(), code.to_owned()],
            });
        }

        for marker in core::iter::once(code.to_uppercase()).chain(markers().cloned()) {
            match owners.get(&marker) {
                Some(&owner) if owner != code => {
                    return Some(Conflict {
                        marker,
                        codes: [owner.to_owned(), code.to_owned()],
                    });
                }
                Some(_) => {}
                None => {
                    owners.insert(marker, code);
                }
            }
        }
    }
    None
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    /// A commodity with these markers.
    fn commodity(code: &str, symbol: &str, aliases: &[&str]) -> CommodityInfo {
        CommodityInfo::new(
            "",
            code,
            Some(symbol.to_owned()),
            aliases.iter().map(|&alias| alias.to_owned()).collect(),
            2,
            true,
            false,
        )
    }

    #[rstest]
    #[case::symbol_and_alias(
        &[commodity("USD", "$", &[]), commodity("EUR", "€", &["$"])],
        Some(("$", ["USD", "EUR"]))
    )]
    #[case::code_and_alias(
        &[commodity("usd", "", &[]), commodity("EUR", "", &["USD"])],
        Some(("USD", ["usd", "EUR"]))
    )]
    #[case::symbol_repeated_by_an_alias(
        &[commodity("NAD", "N$", &["N$"])],
        Some(("N$", ["NAD", "NAD"]))
    )]
    #[case::symbol_equal_to_its_own_code(&[commodity("ETH", "ETH", &[])], None)]
    #[case::two_blank_symbols(&[commodity("ACME", "", &[]), commodity("XYZ", "", &[])], None)]
    #[case::distinct_markers(
        &[commodity("USD", "$", &["US$"]), commodity("AUD", "A$", &["AU$"])],
        None
    )]
    fn first_conflict_cases(
        #[case] commodities: &[CommodityInfo],
        #[case] expected: Option<(&str, [&str; 2])>,
    ) {
        assert_eq!(
            first_conflict(commodities),
            expected.map(|(marker, codes)| Conflict {
                marker: marker.to_owned(),
                codes: codes.map(str::to_owned),
            }),
        );
    }
}
