//! Currency metadata shared between the native backend and WASM frontend.
//!
//! Currency/commodity metadata ([`CommodityInfo`]) is served by
//! `bc-server` rather than hardcoded here.

use jiff::civil::Date;
use serde::Deserialize;
use serde::Serialize;
use ts_rs::TS;

use crate::accounts::double_option;

/// A registered commodity/currency.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[non_exhaustive]
pub struct CommodityInfo {
    /// Stable commodity id.
    pub id: String,
    /// Canonical code (e.g. `"AUD"`).
    pub code: String,
    /// Display symbol, if recorded.
    pub symbol: Option<String>,
    /// Alternate input markers (e.g. `["AU$"]`).
    pub aliases: Vec<String>,
    /// Minor-unit digits shown when formatting (e.g. `2`, `0`, `8`).
    pub decimals: u8,
    /// Whether this is an ISO 4217 currency (drives `Intl.NumberFormat` style).
    pub is_iso: bool,
    /// Whether the symbol follows the amount (ignored for ISO currencies).
    pub symbol_after: bool,
    /// Full name (e.g. `"Australian Dollar"`), if recorded.
    #[serde(default)]
    pub name: Option<String>,
    /// Exchange or market where it trades (e.g. `"NASDAQ"`), if recorded.
    #[serde(default)]
    pub exchange: Option<String>,
    /// Free-text description, if recorded.
    #[serde(default)]
    pub description: Option<String>,
    /// First date on which it is valid, if bounded.
    #[serde(default)]
    #[ts(as = "Option<crate::typescript::IsoDate>")]
    pub active_from: Option<Date>,
    /// Last date on which it is valid, if bounded.
    #[serde(default)]
    #[ts(as = "Option<crate::typescript::IsoDate>")]
    pub active_until: Option<Date>,
}

impl CommodityInfo {
    /// Creates a [`CommodityInfo`] with no name, exchange, description or
    /// active dates.
    #[must_use = "constructs a `CommodityInfo` without registering the commodity"]
    #[inline]
    pub fn new(
        id: impl Into<String>,
        code: impl Into<String>,
        symbol: Option<String>,
        aliases: Vec<String>,
        decimals: u8,
        is_iso: bool,
        symbol_after: bool,
    ) -> Self {
        Self {
            id: id.into(),
            code: code.into(),
            symbol,
            aliases,
            decimals,
            is_iso,
            symbol_after,
            name: None,
            exchange: None,
            description: None,
            active_from: None,
            active_until: None,
        }
    }
}

/// A set of changes to one commodity; an absent field is left unchanged.
///
/// A field that can be cleared, a double option in Rust, is `null` on the wire
/// to clear it. The code never changes.
#[derive(bon::Builder, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[builder(on(String, into))]
#[non_exhaustive]
pub struct CommodityPatch {
    /// New full name; `null` clears it.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "double_option"
    )]
    #[ts(optional)]
    pub name: Option<Option<String>>,
    /// New display symbol; `null` clears it.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "double_option"
    )]
    #[ts(optional)]
    pub symbol: Option<Option<String>>,
    /// New exchange or market; `null` clears it.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "double_option"
    )]
    #[ts(optional)]
    pub exchange: Option<Option<String>>,
    /// New description; `null` clears it.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "double_option"
    )]
    #[ts(optional)]
    pub description: Option<Option<String>>,
    /// Input markers to add. One the commodity already has is refused.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[builder(default)]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub add_aliases: Vec<String>,
    /// Input markers to remove. One the commodity does not have is refused.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[builder(default)]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub remove_aliases: Vec<String>,
    /// New minor-unit digit count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub decimals: Option<u8>,
    /// Whether this is an ISO 4217 currency.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub is_iso: Option<bool>,
    /// Whether the symbol follows the amount.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub symbol_after: Option<bool>,
    /// New first valid date; `null` clears it.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "double_option"
    )]
    #[ts(as = "Option<Option<crate::typescript::IsoDate>>", optional)]
    pub active_from: Option<Option<Date>>,
    /// New last valid date; `null` clears it.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "double_option"
    )]
    #[ts(as = "Option<Option<crate::typescript::IsoDate>>", optional)]
    pub active_until: Option<Option<Date>>,
}

// MARK: models conversions

#[cfg(feature = "models")]
impl From<&bc_models::Commodity> for CommodityInfo {
    /// Converts a [`bc_models::Commodity`] to an API [`CommodityInfo`].
    ///
    /// The reverse of [`TryFrom<CommodityInfo>`]. Kept as a `From` impl now
    /// that bc-api depends on bc-models via the `models` feature.
    #[inline]
    fn from(c: &bc_models::Commodity) -> Self {
        Self {
            id: c.id().to_string(),
            code: c.code().to_owned(),
            symbol: c.symbol().map(ToOwned::to_owned),
            aliases: c.aliases().to_vec(),
            decimals: c.decimals(),
            is_iso: c.is_iso(),
            symbol_after: c.symbol_after(),
            name: c.name().map(ToOwned::to_owned),
            exchange: c.exchange().map(ToOwned::to_owned),
            description: c.description().map(ToOwned::to_owned),
            active_from: c.active_from(),
            active_until: c.active_until(),
        }
    }
}

#[cfg(feature = "models")]
impl TryFrom<CommodityInfo> for bc_models::Commodity {
    type Error = crate::BcError;

    /// Builds a [`bc_models::Commodity`] from an API [`CommodityInfo`]. A blank
    /// id yields a fresh commodity (create); a populated id round-trips
    /// (update).
    #[inline]
    fn try_from(info: CommodityInfo) -> Result<Self, Self::Error> {
        let id =
            if info.id.is_empty() {
                None
            } else {
                Some(info.id.parse::<bc_models::CommodityId>().map_err(|e| {
                    crate::BcError::Validation(format!("invalid commodity id: {e}"))
                })?)
            };
        Ok(bc_models::Commodity::builder()
            .code(info.code)
            .aliases(info.aliases)
            .decimals(info.decimals)
            .is_iso(info.is_iso)
            .symbol_after(info.symbol_after)
            .maybe_symbol(info.symbol)
            .maybe_name(info.name)
            .maybe_exchange(info.exchange)
            .maybe_description(info.description)
            .maybe_active_from(info.active_from)
            .maybe_active_until(info.active_until)
            .maybe_id(id)
            .build())
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;

    use super::CommodityInfo;

    #[test]
    #[expect(clippy::unwrap_used, reason = "unwrap is acceptable in test code")]
    fn commodity_info_round_trips() {
        let c = CommodityInfo::new(
            "commodity_x",
            "AUD",
            Some("A$".to_owned()),
            vec!["AU$".to_owned()],
            2,
            true,
            false,
        );
        let json = serde_json::to_string(&c).unwrap();
        assert_eq!(serde_json::from_str::<CommodityInfo>(&json).unwrap(), c);
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(feature = "models")]
mod models_tests {
    use pretty_assertions::assert_eq;

    use super::CommodityInfo;

    #[test]
    fn try_from_valid_id_round_trips() {
        let id = bc_models::CommodityId::new();
        let info = CommodityInfo::new(
            id.to_string(),
            "AUD",
            Some("A$".to_owned()),
            vec![],
            2,
            true,
            false,
        );
        let commodity = bc_models::Commodity::try_from(info).expect("valid id parses");
        assert_eq!(commodity.id(), &id);
        assert_eq!(commodity.code(), "AUD");
    }

    #[test]
    fn try_from_blank_id_creates_new() {
        let info = CommodityInfo::new(String::new(), "USD", None, vec![], 2, true, false);
        let commodity = bc_models::Commodity::try_from(info).expect("blank id creates");
        assert_eq!(commodity.code(), "USD");
    }

    #[test]
    fn try_from_invalid_id_errors() {
        let info = CommodityInfo::new("not-an-id", "USD", None, vec![], 2, true, false);
        let err = bc_models::Commodity::try_from(info).expect_err("invalid id must fail");
        assert!(matches!(err, crate::BcError::Validation(_)));
    }

    #[test]
    fn commodity_round_trips_all_fields() {
        let original = bc_models::Commodity::builder()
            .code("BTC")
            .symbol("₿")
            .aliases(vec!["XBT".to_owned(), "BTC".to_owned()])
            .decimals(8)
            .is_iso(false)
            .symbol_after(true)
            .name("Bitcoin")
            .exchange("Example Exchange")
            .description("A cryptocurrency")
            .active_from(jiff::civil::date(2009, 1, 3))
            .active_until(jiff::civil::date(2099, 12, 31))
            .build();

        let info = CommodityInfo::from(&original);
        let expected = CommodityInfo {
            id: original.id().to_string(),
            code: "BTC".to_owned(),
            symbol: Some("₿".to_owned()),
            aliases: vec!["XBT".to_owned(), "BTC".to_owned()],
            decimals: 8,
            is_iso: false,
            symbol_after: true,
            name: Some("Bitcoin".to_owned()),
            exchange: Some("Example Exchange".to_owned()),
            description: Some("A cryptocurrency".to_owned()),
            active_from: Some(jiff::civil::date(2009, 1, 3)),
            active_until: Some(jiff::civil::date(2099, 12, 31)),
        };
        assert_eq!(info, expected);

        let back = bc_models::Commodity::try_from(info).expect("round-trips back to model");
        assert_eq!(CommodityInfo::from(&back), expected);
    }
}
