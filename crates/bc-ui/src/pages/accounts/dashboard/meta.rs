// The dashboard's metadata line.
//
// Leptos-free and also mounted natively via `include!` in `main.rs`'s
// `pages_tests` shim, which is why this header uses `//` rather than `//!`.

use bc_ipc::AccountDetail;

/// The account's default commodity, and open and close dates.
///
/// Parts the account lacks are left out.
///
/// # Arguments
///
/// * `detail` - The account.
///
/// # Returns
///
/// The parts joined by ` · `, such as `AUD · opened 2026-01-05`, or an
/// empty string when the account has none of them.
#[must_use = "returns the joined metadata text without displaying it"]
pub(crate) fn meta_text(detail: &AccountDetail) -> String {
    let mut parts: Vec<String> = detail
        .commodity_codes
        .first()
        .cloned()
        .into_iter()
        .collect();
    parts.extend(detail.opened_on.map(|d| format!("opened {d}")));
    parts.extend(detail.closed_on.map(|d| format!("closed {d}")));
    parts.join(" \u{b7} ")
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_ipc::AccountDetail;
    use bc_ipc::AccountType;
    use jiff::civil::date;
    use pretty_assertions::assert_eq;

    use super::meta_text;

    fn detail(commodities: &[&str]) -> AccountDetail {
        AccountDetail::builder()
            .id("a1")
            .name("Cheque")
            .path("Assets :: Cheque")
            .account_type(AccountType::Asset)
            .commodity_codes(commodities.iter().map(|c| (*c).to_owned()).collect())
            .tags(vec![])
            .event_count(0)
            .build()
    }

    #[test]
    fn every_part_in_order() {
        let mut d = detail(&["AUD", "USD"]);
        d.opened_on = Some(date(2026, 1, 5));
        d.closed_on = Some(date(2026, 10, 31));
        assert_eq!(
            meta_text(&d),
            "AUD \u{b7} opened 2026-01-05 \u{b7} closed 2026-10-31"
        );
    }

    #[test]
    fn missing_parts_are_skipped() {
        let mut d = detail(&[]);
        assert_eq!(meta_text(&d), "");
        d.closed_on = Some(date(2026, 10, 31));
        assert_eq!(meta_text(&d), "closed 2026-10-31");
    }
}
