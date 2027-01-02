//! [`PluginRegistry`]: discovers and loads WASM plugins from directories.
//!
//! Call [`PluginRegistry::load`] with a list of search paths, then call
//! [`PluginRegistry::into_importer_registry`] to produce a
//! [`bc_core::ImporterRegistry`] pre-populated with all loaded importers.
//! [`PluginRegistry::build_reporter_registry`] does the same for the reporters.

use std::collections::HashSet;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

use bc_core::Importer as _;
use wasmtime::Store;
use wasmtime::component::Component;
use wasmtime::component::Linker;

use crate::PluginKind;
use crate::host::BcPlugin;
use crate::host::HostCtx;
use crate::host::bindings;
use crate::plugin_importer::PluginImporter;
use crate::plugin_reporter;
use crate::plugin_reporter::PluginReporter;
use crate::report_host;
use crate::report_host::ReportHostCtx;

/// Current ABI version supported by this host.
///
/// `0` marks the pre-public contract, which may change without notice; `1`
/// will be the first stable ABI.
pub const HOST_ABI_VERSION: u32 = 0;

/// Minimum ABI version that this host supports (hard floor — below this is an error).
pub const HOST_ABI_MIN: u32 = 0;

/// Minimum ABI version that is in the deprecation grace window.
///
/// Plugins whose `sdk_abi` is in the range `HOST_ABI_DEPRECATED_MIN ..< HOST_ABI_MIN`
/// are still loaded but emit a warning indicating that support will be dropped
/// in a future release. It equals [`HOST_ABI_MIN`] today (no grace window
/// exists yet), but the three-tier validation logic is wired up and ready.
pub const HOST_ABI_DEPRECATED_MIN: u32 = 0;

/// The longest name of a report plugin. Every error about the plugin repeats it.
const MAX_REPORTER_NAME_BYTES: usize = 128;

/// Errors that can occur during plugin registry initialisation.
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum RegistryError {
    /// The wasmtime engine could not be created.
    #[error("failed to create wasmtime engine: {0}")]
    Engine(String),
    /// A plugin WASM file could not be read.
    #[error("cannot read plugin file at {path}: {source}")]
    Io {
        /// Path to the file that could not be read.
        path: String,
        /// The underlying I/O error.
        #[source]
        source: std::io::Error,
    },
    /// The WASM bytes could not be compiled as a component.
    #[error("plugin compilation failed for {path}: {message}")]
    Compile {
        /// Path to the WASM file.
        path: String,
        /// The compilation error message.
        message: String,
    },
    /// The plugin's exported `name()` or `sdk_abi()` function could not be called.
    #[error("failed to query plugin metadata from {path}: {message}")]
    Probe {
        /// Path to the WASM file.
        path: String,
        /// The error message from the probe instantiation.
        message: String,
    },
    /// The name a report plugin gives itself is empty or too long.
    #[error(
        "the name of the report plugin {path} has {length} bytes; \
         it must have from 1 to {MAX_REPORTER_NAME_BYTES}"
    )]
    NameLength {
        /// Path to the WASM file.
        path: String,
        /// The length of the name in bytes.
        length: usize,
    },
    /// The name a plugin gives itself holds a control character.
    #[error("the name of the plugin {path} holds a control character")]
    NameControlCharacter {
        /// Path to the WASM file.
        path: String,
    },
    /// The plugin's ABI version is not supported by this host.
    #[error(
        "plugin '{name}' requires ABI v{sdk_abi}, host supports \
         v{HOST_ABI_DEPRECATED_MIN}–v{HOST_ABI_VERSION} \
         (deprecated floor v{HOST_ABI_DEPRECATED_MIN}, hard floor v{HOST_ABI_MIN})"
    )]
    UnsupportedAbi {
        /// The plugin name.
        name: String,
        /// The ABI version the plugin was compiled against.
        sdk_abi: u32,
    },
}

/// Discovers and loads WASM plugins from one or more directories.
///
/// Call [`PluginRegistry::load`] with a list of search paths, then call
/// [`build_importer_registry`](Self::build_importer_registry) to produce a
/// [`bc_core::ImporterRegistry`] pre-populated with all loaded importers, and
/// [`build_reporter_registry`](Self::build_reporter_registry) for the reporters.
/// Individual plugin metadata is accessible via [`plugins`](Self::plugins) and
/// [`reporters`](Self::reporters).
/// A clone shares the loaded plugins.
#[derive(Clone)]
#[non_exhaustive]
pub struct PluginRegistry {
    /// Successfully loaded plugin importers, wrapped in `Arc` for sharing.
    importers: Vec<Arc<PluginImporter>>,
    /// Successfully loaded report plugins, wrapped in `Arc` for sharing.
    reporters: Vec<Arc<PluginReporter>>,
}

impl PluginRegistry {
    /// Scans `paths` for `*.wasm` plugin files, probes each for metadata, and loads them.
    ///
    /// Paths are searched in order. Within each directory, plugins are loaded
    /// in filesystem order. A plugin in an earlier path takes precedence over
    /// a plugin with the same name in a later path, whatever their kinds.
    ///
    /// Failures to load individual plugins are logged as warnings and skipped
    /// rather than aborting the entire load.
    ///
    /// # Arguments
    ///
    /// * `paths` - Directories to scan for plugin files.
    /// * `documents_root` - Host directory preopened read-only as each
    ///   importer's filesystem root, or `None` for metadata-only contexts. A
    ///   report plugin sees no files.
    ///
    /// # Returns
    ///
    /// A [`PluginRegistry`] containing all successfully loaded plugins.
    ///
    /// # Errors
    ///
    /// Returns [`RegistryError`] if the wasmtime engine cannot be created.
    #[inline]
    pub fn load(paths: &[PathBuf], documents_root: Option<&Path>) -> Result<Self, RegistryError> {
        let hosts = Hosts::new()?;
        let mut registry = Self {
            importers: Vec::new(),
            reporters: Vec::new(),
        };
        let mut seen_names: HashSet<String> = HashSet::new();

        for dir in paths {
            registry.load_dir(dir, &hosts, documents_root, &mut seen_names);
        }

        Ok(registry)
    }

    /// Loads each `*.wasm` file of one directory.
    fn load_dir(
        &mut self,
        dir: &Path,
        hosts: &Hosts,
        documents_root: Option<&Path>,
        seen_names: &mut HashSet<String>,
    ) {
        let entries = match std::fs::read_dir(dir) {
            Ok(e) => e,
            Err(e) => {
                tracing::debug!(dir = %dir.display(), error = %e, "plugin dir not accessible, skipping");
                return;
            }
        };

        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("wasm") {
                self.load_file(path, hosts, documents_root, seen_names);
            }
        }
    }

    /// Loads one plugin file, or logs a warning and skips it.
    fn load_file(
        &mut self,
        path: PathBuf,
        hosts: &Hosts,
        documents_root: Option<&Path>,
        seen_names: &mut HashSet<String>,
    ) {
        let (
            crate::PluginMetadata {
                name,
                sdk_abi,
                kind,
            },
            component,
        ) = match hosts.probe(&path) {
            Ok(probed) => probed,
            Err(e) => {
                tracing::warn!(wasm = %path.display(), error = %e, "cannot load plugin, skipping");
                return;
            }
        };
        if seen_names.contains(&name) {
            tracing::warn!(
                wasm = %path.display(),
                name,
                "duplicate plugin name, the plugin loaded first takes precedence"
            );
            return;
        }
        if !validate_abi(&path, &name, sdk_abi) {
            return;
        }

        seen_names.insert(name.clone());
        tracing::info!(name, sdk_abi, ?kind, "loaded plugin");
        match kind {
            PluginKind::Importer => self.importers.push(Arc::new(PluginImporter::new(
                name,
                sdk_abi,
                path,
                hosts.importer.engine().clone(),
                component,
                hosts.importer.clone(),
                documents_root.map(Path::to_owned),
            ))),
            PluginKind::Reporter => self.reporters.push(Arc::new(PluginReporter::new(
                name,
                sdk_abi,
                path,
                component,
                hosts.reporter.clone(),
            ))),
        }
    }

    /// Returns the number of successfully loaded plugins.
    ///
    /// # Returns
    ///
    /// The count of loaded plugins.
    #[inline]
    #[must_use = "returns the number of loaded plugins and changes nothing"]
    pub fn len(&self) -> usize {
        self.importers.len().saturating_add(self.reporters.len())
    }

    /// Returns `true` if no plugins were loaded.
    ///
    /// # Returns
    ///
    /// `true` if the registry contains no plugins.
    #[inline]
    #[must_use = "returns whether no plugins were loaded and changes nothing"]
    pub fn is_empty(&self) -> bool {
        self.importers.is_empty() && self.reporters.is_empty()
    }

    /// Returns an iterator over the loaded `PluginImporter` instances.
    ///
    /// Each item carries the full plugin metadata (`name`, `sdk_abi`, `source_path`)
    /// as well as the compiled WASM component.
    ///
    /// # Returns
    ///
    /// An iterator of `&Arc<PluginImporter>`.
    #[inline]
    pub fn plugins(&self) -> impl Iterator<Item = &Arc<PluginImporter>> {
        self.importers.iter()
    }

    /// Returns an iterator over the loaded report plugins.
    #[inline]
    pub fn reporters(&self) -> impl Iterator<Item = &Arc<PluginReporter>> {
        self.reporters.iter()
    }

    /// Returns the loaded plugin called `name`, to use as an exporter.
    ///
    /// # Arguments
    ///
    /// * `name` - The plugin's stable name, e.g. `"beancount"`.
    ///
    /// # Returns
    ///
    /// The plugin, or `None` when none by that name is loaded. A plugin that
    /// does not export still answers here; its `export` returns
    /// [`bc_core::ExportError::Unsupported`].
    #[inline]
    #[must_use = "returns the named plugin, if loaded, without running an export"]
    pub fn exporter(&self, name: &str) -> Option<Arc<PluginImporter>> {
        self.importers
            .iter()
            .find(|plugin| plugin.name() == name)
            .map(Arc::clone)
    }

    /// Builds a [`bc_core::ImporterRegistry`] pre-populated with all loaded
    /// plugin importers without consuming `self`.
    ///
    /// This is the preferred method when you need to retain access to plugin
    /// metadata (via [`plugins`](Self::plugins)) after building the registry.
    ///
    /// # Returns
    ///
    /// A [`bc_core::ImporterRegistry`] with one factory per loaded plugin.
    #[inline]
    #[must_use = "returns a new importer registry holding the loaded plugins"]
    pub fn build_importer_registry(&self) -> bc_core::ImporterRegistry {
        let mut registry = bc_core::ImporterRegistry::new();
        for importer_arc in &self.importers {
            let name = importer_arc.name().to_owned();
            let create_imp = Arc::clone(importer_arc);
            registry.register(bc_core::ImporterFactory::new(name, move || {
                Box::new(PluginImporterRef(Arc::clone(&create_imp)))
            }));
        }
        registry
    }

    /// Builds a [`bc_core::ReporterRegistry`] of the loaded report plugins.
    #[inline]
    #[must_use = "returns a new reporter registry holding the loaded plugins"]
    pub fn build_reporter_registry(&self) -> bc_core::ReporterRegistry {
        let mut registry = bc_core::ReporterRegistry::new();
        for reporter in &self.reporters {
            registry.register(Arc::<PluginReporter>::clone(reporter));
        }
        registry
    }

    /// Consumes this registry and returns a [`bc_core::ImporterRegistry`]
    /// pre-populated with all loaded plugin importers.
    ///
    /// For new code, prefer [`build_importer_registry`](Self::build_importer_registry)
    /// which does not consume `self` and allows continued access to plugin metadata.
    ///
    /// # Returns
    ///
    /// A [`bc_core::ImporterRegistry`] with one factory per loaded plugin.
    #[inline]
    #[must_use = "consumes the plugin registry; keep the returned importer registry"]
    pub fn into_importer_registry(self) -> bc_core::ImporterRegistry {
        self.build_importer_registry()
    }
}

/// Queries lightweight metadata from a plugin WASM component without registering it.
///
/// Creates temporary engines and linkers, compiles the WASM, and calls the
/// component's exported `name()` and `sdk_abi()` functions to extract identity
/// information. Useful for install/validation workflows that need plugin identity
/// before placing the file in the plugin directory.
///
/// # Arguments
///
/// * `wasm_path` - Path to the `.wasm` file to probe.
///
/// # Returns
///
/// A [`crate::PluginMetadata`] containing the plugin's name, ABI version and
/// kind.
///
/// # Errors
///
/// Returns [`RegistryError`] if the engine cannot be created, the file cannot
/// be read, the WASM fails to compile, the file is neither an importer nor a
/// report plugin, the plugin's name holds a control character, or a report
/// plugin's name is empty or longer than 128 bytes.
pub fn query_metadata(wasm_path: &std::path::Path) -> Result<crate::PluginMetadata, RegistryError> {
    Hosts::new()?
        .probe(wasm_path)
        .map(|(metadata, _component)| metadata)
}

/// Thin newtype that delegates [`bc_core::Importer`] to an `Arc<PluginImporter>`.
///
/// This allows the factory's `create` closure to return `Box<dyn Importer>`
/// pointing to the same underlying component without cloning or re-compiling it.
struct PluginImporterRef(Arc<PluginImporter>);

/// Every method must delegate to `self.0`; none may be left to a trait default.
///
/// A defaulted method that this impl forgets to forward compiles cleanly and
/// silently returns the default instead of reaching WASM. [`bc_core::Importer`]
/// therefore declares every method without a body, so an omitted forward here
/// is a compile error.
impl bc_core::Importer for PluginImporterRef {
    #[inline]
    fn name(&self) -> &str {
        self.0.name()
    }

    #[inline]
    fn import(
        &self,
        config: &bc_core::ImportConfig,
    ) -> Result<bc_core::ImportOutput, bc_core::ImportError> {
        self.0.import(config)
    }

    #[inline]
    fn validate(&self, config: &bc_core::ImportConfig) -> Result<(), bc_core::ImportError> {
        self.0.validate(config)
    }

    #[inline]
    fn source_location(
        &self,
        config: &bc_core::ImportConfig,
    ) -> Result<bc_core::StatementLocation, bc_core::ImportError> {
        self.0.source_location(config)
    }
}

/// Builds a wasmtime [`Linker`] with WASI and the bc-sdk logger host import wired up.
///
/// # Errors
///
/// Returns [`RegistryError::Engine`] if WASI or the logger import cannot be added.
fn build_linker(engine: &wasmtime::Engine) -> Result<Linker<HostCtx>, RegistryError> {
    let mut linker: Linker<HostCtx> = Linker::new(engine);
    wasmtime_wasi::p2::add_to_linker_sync(&mut linker)
        .map_err(|e| RegistryError::Engine(format!("failed to add WASI to linker: {e}")))?;

    // Add host imports (logger interface).
    bindings::borrow_checker::sdk::logger::add_to_linker::<
        HostCtx,
        wasmtime::component::HasSelf<HostCtx>,
    >(&mut linker, |ctx| ctx)
    .map_err(|e| RegistryError::Engine(format!("failed to add host imports to linker: {e}")))?;

    Ok(linker)
}

/// Instantiates a component that may be an importer to ask for its name and
/// ABI version.
///
/// A temporary `Store` is created and discarded after the calls.
///
/// # Errors
///
/// Returns a wasmtime error if instantiation or a call fails.
fn probe_importer(
    component: &Component,
    linker: &Linker<HostCtx>,
) -> wasmtime::Result<(String, u32)> {
    let mut store = Store::new(linker.engine(), HostCtx::new("__probe__", None, &[])?);
    let plugin = BcPlugin::instantiate(&mut store, component, linker)?;
    let importer = plugin.borrow_checker_sdk_importer();
    Ok((
        importer.call_name(&mut store)?,
        importer.call_sdk_abi(&mut store)?,
    ))
}

/// The linkers of both plugin worlds, each on an engine of its own.
struct Hosts {
    /// Resolves the imports of an importer.
    importer: Linker<HostCtx>,
    /// Resolves the imports of a report plugin. Its engine interrupts guests.
    reporter: Linker<ReportHostCtx>,
}

impl Hosts {
    /// Creates the engines and linkers.
    ///
    /// # Errors
    ///
    /// Returns [`RegistryError::Engine`] if an engine or linker cannot be
    /// created.
    fn new() -> Result<Self, RegistryError> {
        let engine = wasmtime::Engine::new(&wasmtime::Config::default())
            .map_err(|e| RegistryError::Engine(e.to_string()))?;
        let reporter = report_host::engine()
            .and_then(|e| report_host::linker(&e))
            .map_err(|e| RegistryError::Engine(format!("report plugins: {e:#}")))?;
        Ok(Self {
            importer: build_linker(&engine)?,
            reporter,
        })
    }

    /// Reads and compiles a plugin file, and asks it what it is.
    ///
    /// # Returns
    ///
    /// The plugin's metadata, and the component compiled for the engine of
    /// its kind.
    ///
    /// # Errors
    ///
    /// Returns [`RegistryError`] if the file cannot be read or compiled, or
    /// answers neither as an importer nor as a report plugin, or if its name
    /// is one that [`checked_metadata`] refuses.
    fn probe(&self, path: &Path) -> Result<(crate::PluginMetadata, Component), RegistryError> {
        let bytes = std::fs::read(path).map_err(|source| RegistryError::Io {
            path: path.display().to_string(),
            source,
        })?;
        let compile = |engine: &wasmtime::Engine| {
            Component::new(engine, &bytes).map_err(|e| RegistryError::Compile {
                path: path.display().to_string(),
                message: e.to_string(),
            })
        };

        let importer = compile(self.importer.engine())?;
        let not_importer = match probe_importer(&importer, &self.importer) {
            Ok((name, sdk_abi)) => {
                let metadata = checked_metadata(path, name, sdk_abi, PluginKind::Importer)?;
                return Ok((metadata, importer));
            }
            Err(e) => e,
        };

        let reporter = compile(self.reporter.engine())?;
        match plugin_reporter::probe(&reporter, &self.reporter) {
            Ok((name, sdk_abi)) => Ok((
                checked_metadata(path, name, sdk_abi, PluginKind::Reporter)?,
                reporter,
            )),
            Err(not_reporter) => Err(RegistryError::Probe {
                path: path.display().to_string(),
                message: format!(
                    "as an importer: {not_importer:#}; as a reporter: {not_reporter:#}"
                ),
            }),
        }
    }
}

/// Describes a plugin from its answers to a probe.
///
/// # Errors
///
/// Returns [`RegistryError::NameLength`] if `name` is a report plugin's and is
/// empty or longer than [`MAX_REPORTER_NAME_BYTES`], or
/// [`RegistryError::NameControlCharacter`] if it holds a control character.
fn checked_metadata(
    path: &Path,
    name: String,
    sdk_abi: u32,
    kind: PluginKind,
) -> Result<crate::PluginMetadata, RegistryError> {
    if kind == PluginKind::Reporter && (name.is_empty() || name.len() > MAX_REPORTER_NAME_BYTES) {
        return Err(RegistryError::NameLength {
            path: path.display().to_string(),
            length: name.len(),
        });
    }
    if name.contains(char::is_control) {
        return Err(RegistryError::NameControlCharacter {
            path: path.display().to_string(),
        });
    }
    Ok(crate::PluginMetadata {
        name,
        sdk_abi,
        kind,
    })
}

/// Whether a plugin of this ABI version loads only until the grace window
/// closes, at the next breaking ABI bump.
///
/// The window is `HOST_ABI_DEPRECATED_MIN ..< HOST_ABI_MIN`.
#[expect(
    clippy::absurd_extreme_comparisons,
    clippy::impossible_comparisons,
    reason = "ABI 0 is the u32 floor, so HOST_ABI_MIN == HOST_ABI_DEPRECATED_MIN == 0 and the grace \
              window is empty; the expectation goes unfulfilled, and the build fails, once the floor rises"
)]
pub(crate) fn is_deprecated_abi(sdk_abi: u32) -> bool {
    sdk_abi >= HOST_ABI_DEPRECATED_MIN && sdk_abi < HOST_ABI_MIN
}

/// Validates the ABI version queried from the WASM component.
///
/// Returns `true` if the ABI is within the supported range (emitting a warning
/// for deprecated-but-still-loaded versions). Returns `false` for hard
/// out-of-range values, which causes the plugin to be skipped.
#[expect(
    clippy::absurd_extreme_comparisons,
    reason = "ABI 0 is the u32 floor, so both `<` comparisons are always false today; \
              they take effect once HOST_ABI_MIN or HOST_ABI_DEPRECATED_MIN rises"
)]
fn validate_abi(path: &Path, name: &str, sdk_abi: u32) -> bool {
    if sdk_abi > HOST_ABI_VERSION || sdk_abi < HOST_ABI_DEPRECATED_MIN {
        tracing::warn!(
            wasm = %path.display(),
            plugin = name,
            sdk_abi,
            host_abi_version = HOST_ABI_VERSION,
            host_abi_min = HOST_ABI_DEPRECATED_MIN,
            "plugin ABI version not supported, skipping"
        );
        return false;
    }
    if sdk_abi < HOST_ABI_MIN {
        tracing::warn!(
            wasm = %path.display(),
            plugin = name,
            sdk_abi,
            host_abi_min = HOST_ABI_MIN,
            "plugin uses a deprecated ABI version and will not be loadable in a future release"
        );
    }
    true
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::empty(0, false)]
    #[case::longest(128, true)]
    #[case::too_long(129, false)]
    fn a_report_plugin_is_refused_for_the_length_of_its_name(
        #[case] length: usize,
        #[case] accepted: bool,
    ) {
        let probed = checked_metadata(
            Path::new("demo.wasm"),
            "n".repeat(length),
            0,
            PluginKind::Reporter,
        );

        let expected = if accepted {
            Ok("n".repeat(length))
        } else {
            Err(format!(
                "the name of the report plugin demo.wasm has {length} bytes; \
                 it must have from 1 to 128"
            ))
        };
        assert_eq!(
            probed
                .map(|metadata| metadata.name)
                .map_err(|e| e.to_string()),
            expected
        );
    }

    #[rstest]
    #[case::importer(PluginKind::Importer)]
    #[case::reporter(PluginKind::Reporter)]
    fn a_plugin_is_refused_for_a_control_character_in_its_name(#[case] kind: PluginKind) {
        let name = "\u{1b}[31mred".to_owned();
        let refused = checked_metadata(Path::new("demo.wasm"), name, 0, kind).expect_err("refused");
        assert_eq!(
            refused.to_string(),
            "the name of the plugin demo.wasm holds a control character"
        );
    }
}
