// Pure display-metadata resolution for monetary formatting. No Leptos or WASM
// here, so it is host-tested natively.

use bc_api::CommodityInfo;
use bc_wasm::money::DisplayMeta;

/// Resolves formatting metadata for `code` against the served currency set.
///
/// Falls back to sane defaults (2 decimals; ISO when `code` is three ASCII
/// uppercase letters) when the code is absent or the set has not loaded yet,
/// so amounts never render blank.
///
/// # Arguments
///
/// * `code` - The currency code to resolve.
/// * `currencies` - The served commodity set.
///
/// # Returns
///
/// The resolved [`DisplayMeta`].
#[must_use = "returns the display metadata to format amounts in `code`"]
pub fn display_meta_for(code: &str, currencies: &[CommodityInfo]) -> DisplayMeta {
    if let Some(c) = currencies
        .iter()
        .find(|c| c.code.eq_ignore_ascii_case(code))
    {
        return DisplayMeta {
            code: c.code.clone(),
            symbol: c.symbol.clone().unwrap_or_else(|| c.code.clone()),
            decimals: c.decimals,
            is_iso: c.is_iso,
            symbol_after: c.symbol_after,
        };
    }
    let looks_iso = code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase());
    DisplayMeta {
        code: code.to_owned(),
        symbol: code.to_owned(),
        decimals: 2,
        is_iso: looks_iso,
        symbol_after: false,
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    fn aud() -> CommodityInfo {
        CommodityInfo::new(
            "commodity_1",
            "AUD",
            Some("A$".to_owned()),
            vec![],
            2,
            true,
            false,
        )
    }

    #[test]
    fn resolves_known_code_case_insensitively() {
        let set = vec![aud()];
        let m = display_meta_for("aud", &set);
        assert_eq!(m.symbol, "A$");
        assert_eq!(m.decimals, 2);
        assert!(m.is_iso);
    }

    #[test]
    fn unknown_iso_like_code_falls_back() {
        let m = display_meta_for("USD", &[]);
        assert_eq!(m.symbol, "USD");
        assert_eq!(m.decimals, 2);
        assert!(m.is_iso);
    }

    #[test]
    fn unknown_non_iso_code_is_not_iso() {
        let m = display_meta_for("DOGE", &[]);
        assert!(!m.is_iso);
    }
}
