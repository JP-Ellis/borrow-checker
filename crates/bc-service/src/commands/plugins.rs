//! Command handlers for plugin operations.

use std::path::Path;
use std::sync::Arc;
use std::sync::LazyLock;

use bc_api::Reply;
use bc_plugins::PluginRegistry;

use crate::AppState;
use crate::Handle;

// MARK: Command handlers

/// List all installed plugins.
///
/// Plugins load once and are not hot-reloaded, so the list is fixed for the
/// life of the process.
///
/// # Errors
///
/// This command never fails: a plugin that does not load is logged and left
/// out. The `Result` wrapper matches every other command.
impl Handle<bc_api::commands::ListPlugins> for AppState {
    async fn handle(
        &self,
        _args: bc_api::commands::NoArgs,
    ) -> Result<Reply<Vec<bc_api::PluginInfo>>, bc_api::BcError> {
        Ok(Reply::new(collect_plugin_info(
            (**self.plugin_registry).as_ref(),
        )))
    }
}

// MARK: Loading

/// The plugins, compiled the first time one is needed. It holds `None` if the
/// Wasmtime engine cannot be created.
pub(crate) type LazyPlugins =
    LazyLock<Option<PluginRegistry>, Box<dyn FnOnce() -> Option<PluginRegistry> + Send>>;

/// The reporters by name, collected the first time one is needed.
pub(crate) type LazyReporters =
    LazyLock<bc_core::ReporterRegistry, Box<dyn FnOnce() -> bc_core::ReporterRegistry + Send>>;

/// Prepares to load the plugins in the configured search paths, each
/// preopening `import.documents-root`.
///
/// Compiling them takes far longer than most commands, which use none.
///
/// # Arguments
///
/// * `settings` - The settings the host loaded at startup.
///
/// # Returns
///
/// The registry, not yet loaded. A failure to load is logged then, and the
/// host runs without plugins.
pub(crate) fn lazy_plugins(settings: &bc_config::Settings) -> LazyPlugins {
    let paths = settings.plugin_paths().to_vec();
    let documents_root = settings.documents_root().map(Path::to_path_buf);
    LazyLock::new(Box::new(move || {
        PluginRegistry::load(&paths, documents_root.as_deref())
            .inspect_err(|e| {
                tracing::warn!(
                    error = %e,
                    "plugin registry failed to initialise; no plugins will be available"
                );
            })
            .ok()
    }))
}

/// Prepares to collect the importers.
///
/// # Arguments
///
/// * `plugins` - The plugins, loaded when an importer is first needed.
/// * `register` - Adds importers beside the loaded plugins.
///
/// # Returns
///
/// The registry, not yet filled.
pub(crate) fn lazy_importers(
    plugins: &Arc<LazyPlugins>,
    register: impl FnOnce(&mut bc_core::ImporterRegistry) + Send + 'static,
) -> Arc<bc_core::LazyImporterRegistry> {
    let source = Arc::clone(plugins);
    Arc::new(LazyLock::new(Box::new(move || {
        let mut registry = (**source).as_ref().map_or_else(
            bc_core::ImporterRegistry::new,
            PluginRegistry::build_importer_registry,
        );
        register(&mut registry);
        registry
    })))
}

/// Prepares to collect the reporters.
///
/// # Arguments
///
/// * `plugins` - The plugins, loaded when a reporter is first needed.
/// * `register` - Adds reporters beside the loaded plugins.
///
/// # Returns
///
/// The registry, not yet filled.
pub(crate) fn lazy_reporters(
    plugins: &Arc<LazyPlugins>,
    register: impl FnOnce(&mut bc_core::ReporterRegistry) + Send + 'static,
) -> Arc<LazyReporters> {
    let source = Arc::clone(plugins);
    Arc::new(LazyLock::new(Box::new(move || {
        let mut registry = (**source).as_ref().map_or_else(
            bc_core::ReporterRegistry::new,
            PluginRegistry::build_reporter_registry,
        );
        register(&mut registry);
        registry
    })))
}

/// Describes every plugin in `registry`.
///
/// # Arguments
///
/// * `registry` - The registry, if it loaded.
///
/// # Returns
///
/// One [`bc_api::PluginInfo`] per loaded plugin, importers first, each kind in
/// load order. Empty without a registry.
pub(crate) fn collect_plugin_info(registry: Option<&PluginRegistry>) -> Vec<bc_api::PluginInfo> {
    registry.map_or_else(Vec::new, |loaded| {
        loaded
            .plugins()
            .map(|p| bc_api::PluginInfo::from(p.as_ref()))
            .chain(
                loaded
                    .reporters()
                    .map(|p| bc_api::PluginInfo::from(p.as_ref())),
            )
            .collect()
    })
}
