//! [`PluginReporter`]: a `bc_core::Reporter` backed by a WASM component.
//!
//! Each call instantiates the component in a fresh store, so no state passes
//! from one call to the next.

use core::fmt;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

use bc_core::ReportConfig;
use bc_core::ReportLedger;
use bc_core::ReporterError;
use bc_core::report_plugin::Document;
use bc_core::report_plugin::Info;
use bc_core::report_plugin::ParamValue;
use wasmtime::Engine;
use wasmtime::Store;
use wasmtime::component::Component;
use wasmtime::component::Linker;

use crate::registry::is_deprecated_abi;
use crate::report_host::LimitExceeded;
use crate::report_host::ReportHostCtx;
use crate::report_host::bindings::Report;
use crate::report_host::bindings::borrow_checker::sdk::report_types::ReportError;
use crate::report_host::bindings::exports::borrow_checker::sdk::reporter::Guest;
use crate::report_host::with_limits;
use crate::report_translate;
use crate::report_translate::cut_text;

/// A loaded report plugin.
///
/// A call blocks the calling thread, so make it from a thread that may block,
/// such as one of `tokio::task::spawn_blocking`. It is stopped after 10 seconds,
/// or when the ledger read running at that moment ends.
#[non_exhaustive]
pub struct PluginReporter {
    /// The stable plugin name queried from the component.
    name: String,
    /// The ABI version the plugin was compiled against.
    sdk_abi: u32,
    /// The `.wasm` file that was loaded.
    source_path: PathBuf,
    /// The engine every report plugin runs on.
    engine: Engine,
    /// The compiled component.
    component: Component,
    /// Resolves the component's imports.
    linker: Linker<ReportHostCtx>,
}

impl fmt::Debug for PluginReporter {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PluginReporter")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl PluginReporter {
    /// Creates a reporter from a compiled component and its metadata.
    ///
    /// # Arguments
    ///
    /// * `name` - The stable plugin name.
    /// * `sdk_abi` - The ABI version the plugin was compiled against.
    /// * `source_path` - The `.wasm` file.
    /// * `component` - The component, compiled for `linker`'s engine.
    /// * `linker` - Resolves the component's imports.
    pub(crate) fn new(
        name: String,
        sdk_abi: u32,
        source_path: PathBuf,
        component: Component,
        linker: Linker<ReportHostCtx>,
    ) -> Self {
        Self {
            name,
            sdk_abi,
            source_path,
            engine: linker.engine().clone(),
            component,
            linker,
        }
    }

    /// The ABI version the plugin was compiled against.
    #[inline]
    #[must_use = "returns the plugin's ABI version and changes nothing"]
    pub fn sdk_abi(&self) -> u32 {
        self.sdk_abi
    }

    /// The `.wasm` file the plugin was loaded from.
    #[inline]
    #[must_use = "returns the path the plugin was loaded from and changes nothing"]
    pub fn source_path(&self) -> &Path {
        &self.source_path
    }

    /// Whether the plugin was compiled against a deprecated ABI version, which
    /// stops loading at the next breaking ABI bump.
    #[inline]
    #[must_use = "returns whether the plugin's ABI is deprecated; emits no warning"]
    pub fn is_deprecated(&self) -> bool {
        is_deprecated_abi(self.sdk_abi)
    }

    /// Instantiates the plugin and makes one call to it, within the limits.
    ///
    /// # Arguments
    ///
    /// * `ledger` - The ledger the plugin may read, or `None` when it may not.
    /// * `call` - Calls one function of the plugin.
    ///
    /// # Errors
    ///
    /// Returns [`ReporterError`] when the plugin answers with an error,
    /// exceeds a limit or traps.
    fn call<T, F>(&self, ledger: Option<Arc<dyn ReportLedger>>, call: F) -> Result<T, ReporterError>
    where
        F: FnOnce(&Guest, &mut Store<ReportHostCtx>) -> wasmtime::Result<Result<T, ReportError>>
            + Send,
        T: Send,
    {
        with_limits(&self.engine, &self.name, ledger, |store| {
            let plugin = Report::instantiate(&mut *store, &self.component, &self.linker)?;
            call(plugin.borrow_checker_sdk_reporter(), store)
        })
        .map_err(|error| self.failure(&error))?
        .map_err(|error| match error {
            ReportError::InvalidConfig(message) => {
                ReporterError::InvalidConfig(cut_text(&message).into_owned())
            }
            ReportError::InvalidParam(message) => {
                ReporterError::InvalidParam(cut_text(&message).into_owned())
            }
            ReportError::Ledger(message) => ReporterError::Ledger(cut_text(&message).into_owned()),
            ReportError::Other(message) => self.unusable(&cut_text(&message)),
        })
    }

    /// The error for a call that ended without an answer.
    fn failure(&self, error: &wasmtime::Error) -> ReporterError {
        if let Some(limit) = error.downcast_ref::<LimitExceeded>() {
            return ReporterError::Limit(format!("plugin `{}` {limit}", self.name));
        }
        // The full error holds a WASM backtrace, and its root the reason.
        tracing::debug!(plugin = self.name, error = ?error, "report plugin call failed");
        self.unusable(&error.root_cause().to_string())
    }

    /// The error for a plugin that failed or returned something unusable.
    fn unusable(&self, problem: &str) -> ReporterError {
        ReporterError::Plugin(format!("plugin `{}`: {problem}", self.name))
    }
}

impl bc_core::Reporter for PluginReporter {
    #[inline]
    fn name(&self) -> &str {
        &self.name
    }

    #[inline]
    fn validate(&self, config: &ReportConfig) -> Result<(), ReporterError> {
        let json = config.to_json_string();
        self.call(None, |plugin, store| plugin.call_validate(store, &json))
    }

    #[inline]
    fn describe(
        &self,
        ledger: Arc<dyn ReportLedger>,
        config: &ReportConfig,
    ) -> Result<Info, ReporterError> {
        let json = config.to_json_string();
        let info = self.call(Some(ledger), |plugin, store| {
            plugin.call_describe(store, &json)
        })?;
        report_translate::info_from_wit(info).map_err(|problem| self.unusable(&problem))
    }

    #[inline]
    fn run(
        &self,
        ledger: Arc<dyn ReportLedger>,
        config: &ReportConfig,
        params: &[(String, ParamValue)],
    ) -> Result<Document, ReporterError> {
        let json = config.to_json_string();
        let values = params
            .iter()
            .map(|(key, value)| report_translate::param_to_wit(key, value))
            .collect::<Result<Vec<_>, _>>()?;
        let report = self.call(Some(ledger), |plugin, store| {
            plugin.call_run(store, &json, &values)
        })?;
        report_translate::document_from_wit(report).map_err(|problem| self.unusable(&problem))
    }
}

/// Asks a component that may be a report plugin for its name and ABI version.
///
/// # Arguments
///
/// * `component` - The component, compiled for `linker`'s engine.
/// * `linker` - Resolves the component's imports.
///
/// # Errors
///
/// Returns a wasmtime error when the component does not implement the
/// `report` world, traps or exceeds a limit.
pub(crate) fn probe(
    component: &Component,
    linker: &Linker<ReportHostCtx>,
) -> wasmtime::Result<(String, u32)> {
    with_limits(linker.engine(), "__probe__", None, |store| {
        let plugin = Report::instantiate(&mut *store, component, linker)?;
        let reporter = plugin.borrow_checker_sdk_reporter();
        Ok((
            reporter.call_name(&mut *store)?,
            reporter.call_sdk_abi(&mut *store)?,
        ))
    })
}
