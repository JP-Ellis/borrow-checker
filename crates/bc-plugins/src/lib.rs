//! WASM host runtime and plugin ABI bridge for BorrowChecker.
//!
//! Loads `.wasm` plugin files via the WASM Component Model (wasmtime),
//! probes their metadata via exported `name()` / `sdk_abi()` functions,
//! and bridges them into `bc-core`'s
//! [`ImporterRegistry`](bc_core::ImporterRegistry) and
//! [`ReporterRegistry`](bc_core::ReporterRegistry).

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]

#[cfg(feature = "api")]
mod api;
pub(crate) mod host;
pub(crate) mod plugin_importer;
pub(crate) mod plugin_reporter;
pub(crate) mod registry;
pub(crate) mod report_host;
pub(crate) mod report_translate;
pub(crate) mod translate;

/// What a plugin does.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginKind {
    /// Reads statements, and may export the ledger.
    Importer,
    /// Builds a report from the ledger.
    Reporter,
}

impl core::fmt::Display for PluginKind {
    #[inline]
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Importer => "importer",
            Self::Reporter => "reporter",
        })
    }
}

/// Lightweight metadata queried from a plugin WASM component.
///
/// Returned by [`query_metadata`] for use by install/validation workflows
/// that need plugin identity without loading a full registry.
#[non_exhaustive]
#[derive(Debug, Clone)]
pub struct PluginMetadata {
    /// The stable plugin name (e.g. `"csv"`).
    pub name: String,
    /// The SDK ABI version the plugin was compiled against.
    pub sdk_abi: u32,
    /// What the plugin does.
    pub kind: PluginKind,
}

pub use host::Overlay;
pub use plugin_importer::PluginImporter;
pub use plugin_reporter::PluginReporter;
pub use registry::PluginRegistry;
pub use registry::RegistryError;
pub use registry::query_metadata;
