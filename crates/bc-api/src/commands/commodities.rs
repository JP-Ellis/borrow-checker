//! Arguments of the commodity commands.

/// Arguments for the `find_commodity` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct FindCommodityArgs {
    /// A commodity's code, symbol or alias.
    pub marker: String,
}

/// Arguments for the `patch_commodity` command.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
pub struct PatchCommodityArgs {
    /// Commodity ID.
    pub id: String,
    /// The changes to apply.
    pub patch: crate::CommodityPatch,
}
