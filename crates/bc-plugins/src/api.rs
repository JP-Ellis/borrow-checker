//! Conversion from the loaded plugins into `bc_api::PluginInfo`.
//!
//! This module is gated behind the `api` feature. Because the source types
//! are local to this crate, the orphan rule permits `impl From` even though
//! the destination DTO lives in `bc-api`.

use std::path::Path;

use bc_core::Importer as _;
use bc_core::Reporter as _;

use crate::plugin_importer::PluginImporter;
use crate::plugin_reporter::PluginReporter;

/// Converts a loaded [`PluginImporter`] into the API [`bc_api::PluginInfo`]
/// snapshot that a client reads.
impl From<&PluginImporter> for bc_api::PluginInfo {
    fn from(plugin: &PluginImporter) -> Self {
        bc_api::PluginInfo::new(
            plugin.name().to_owned(),
            bc_api::PluginKind::Importer,
            plugin.sdk_abi(),
            file_name(plugin.source_path()),
            plugin.source_path().display().to_string(),
            plugin.is_deprecated(),
        )
    }
}

/// Converts a loaded [`PluginReporter`] into the API [`bc_api::PluginInfo`]
/// snapshot that a client reads.
impl From<&PluginReporter> for bc_api::PluginInfo {
    fn from(plugin: &PluginReporter) -> Self {
        bc_api::PluginInfo::new(
            plugin.name().to_owned(),
            bc_api::PluginKind::Reporter,
            plugin.sdk_abi(),
            file_name(plugin.source_path()),
            plugin.source_path().display().to_string(),
            plugin.is_deprecated(),
        )
    }
}

/// Returns the last component of a plugin's path, so that a WASM client
/// manipulates no path.
fn file_name(source_path: &Path) -> String {
    source_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_else(|| {
            // The registry loads only `*.wasm` files from directories, so the
            // name is absent only when it is not UTF-8.
            tracing::warn!(
                path = %source_path.display(),
                "plugin source path has no valid filename component"
            );
            ""
        })
        .to_owned()
}
