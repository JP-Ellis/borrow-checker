//! wasmtime Component Model host bindings generated from the bc-sdk WIT.
//!
//! The `bindgen!` macro reads the WIT files at compile time and generates
//! Rust types for calling into importer plugins.

/// Wasmtime-generated bindings for the `borrow-checker` WIT world.
#[expect(
    clippy::inline_modules,
    reason = "the module scopes the bindgen output under one name"
)]
pub(crate) mod bindings {
    wasmtime::component::bindgen!({
        path: "../bc-sdk/wit",
        world: "borrow-checker",
        additional_derives: [PartialEq],
    });
}

/// Type alias for the wasmtime-generated `BorrowChecker` world bindings.
pub(crate) type BcPlugin = bindings::BorrowChecker;
use bindings::borrow_checker::sdk::logger;
use wasmtime_wasi::FsPerms;
use wasmtime_wasi::ResourceTable;
use wasmtime_wasi::WasiCtx;
use wasmtime_wasi::WasiCtxBuilder;
use wasmtime_wasi::WasiCtxView;
use wasmtime_wasi::WasiView;

/// A host directory a plugin sees in place of one below its filesystem root.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Overlay {
    /// The directory the plugin sees, relative to the root and in plain
    /// `a/b` form.
    pub guest: String,
    /// The host directory that stands in for it.
    pub host: std::path::PathBuf,
}

impl Overlay {
    /// Shows `host` to a plugin as `guest`.
    ///
    /// # Arguments
    ///
    /// * `guest` - The directory the plugin sees, relative to the root, with
    ///   no `.` or `..` in it.
    /// * `host` - The host directory that stands in for it.
    ///
    /// # Returns
    ///
    /// The overlay.
    #[inline]
    #[must_use = "describes an overlay without applying it"]
    pub fn new(guest: impl Into<String>, host: impl Into<std::path::PathBuf>) -> Self {
        Self {
            guest: guest.into(),
            host: host.into(),
        }
    }
}

/// Context provided to the WASM host, implementing `WasiView`.
pub(crate) struct HostCtx {
    /// The resource table used by WASI.
    table: ResourceTable,
    /// The WASI context state.
    wasi: WasiCtx,
    /// The name of the plugin this context belongs to, used as a tracing field.
    plugin_name: String,
}

impl HostCtx {
    /// Creates a `HostCtx`, preopening `documents_root` read-only when supplied.
    ///
    /// # Arguments
    ///
    /// * `plugin_name` - Name attached to the plugin's log entries.
    /// * `documents_root` - Host directory exposed read-only to the plugin as
    ///   its filesystem root, or `None` for metadata-only contexts (probes).
    /// * `overlays` - Directories shown in place of those below the root.
    ///
    /// # Errors
    ///
    /// Returns a wasmtime error if a preopen cannot be established (e.g. the
    /// root does not exist).
    #[inline]
    pub(crate) fn new(
        plugin_name: impl Into<String>,
        documents_root: Option<&std::path::Path>,
        overlays: &[Overlay],
    ) -> wasmtime::Result<Self> {
        let mut wasi = WasiCtxBuilder::new();
        if let Some(root) = documents_root {
            wasi.preopened_dir(root, ".", FsPerms::ReadOnly)?;
        }
        // The guest resolves a path against the longest preopen that holds it.
        for overlay in overlays {
            wasi.preopened_dir(&overlay.host, &overlay.guest, FsPerms::ReadOnly)?;
        }
        Ok(Self {
            table: ResourceTable::new(),
            wasi: wasi.build(),
            plugin_name: plugin_name.into(),
        })
    }
}

impl WasiView for HostCtx {
    #[inline]
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

impl logger::Host for HostCtx {
    #[inline]
    fn log(&mut self, level: logger::LogLevel, message: String, fields: Vec<logger::LogField>) {
        emit_log(&self.plugin_name, level, &message, &fields);
    }
}

/// `text` without its control characters, which could drive the terminal that
/// shows the log. A newline or tab becomes a space.
fn printable(text: &str) -> String {
    text.replace(['\n', '\t'], " ")
        .replace(char::is_control, "")
}

/// Re-emits a plugin log entry through the host's `tracing` subscriber.
///
/// The entry is attributed to `target = "bc::plugin"` with a `plugin` field
/// identifying the calling plugin and an `extra_fields` field containing all
/// structured key-value pairs the plugin attached. The plugin's control
/// characters are dropped.
///
/// # Arguments
///
/// * `plugin` - The plugin that logged the entry.
/// * `level` - The severity of the entry.
/// * `message` - The text of the entry.
/// * `fields` - The key-value pairs the plugin attached.
pub(crate) fn emit_log(
    plugin: &str,
    level: logger::LogLevel,
    message: &str,
    fields: &[logger::LogField],
) {
    let extra: String = fields
        .iter()
        .map(|f| format!("{} = {}", printable(&f.key), printable(&f.value)))
        .collect::<Vec<_>>()
        .join(", ");
    let shown = printable(message);

    match level {
        logger::LogLevel::Trace => {
            tracing::trace!(target: "bc::plugin", plugin, extra_fields = %extra, "{shown}");
        }
        logger::LogLevel::Debug => {
            tracing::debug!(target: "bc::plugin", plugin, extra_fields = %extra, "{shown}");
        }
        logger::LogLevel::Info => {
            tracing::info!(target: "bc::plugin", plugin, extra_fields = %extra, "{shown}");
        }
        logger::LogLevel::Warn => {
            tracing::warn!(target: "bc::plugin", plugin, extra_fields = %extra, "{shown}");
        }
        logger::LogLevel::Error => {
            tracing::error!(target: "bc::plugin", plugin, extra_fields = %extra, "{shown}");
        }
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use std::sync::Arc;

    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn a_log_entry_holds_no_control_character_of_the_plugin() {
        let hostile = "a\u{1b}[31m\u{9b}2J\nb";
        let mut ctx = HostCtx::new("demo", None, &[]).expect("the context is created");
        let log = tempfile::NamedTempFile::new().expect("a temporary file");
        let writer = log.reopen().expect("the file opens twice");
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(Arc::new(writer))
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            logger::Host::log(
                &mut ctx,
                logger::LogLevel::Info,
                hostile.to_owned(),
                vec![logger::LogField {
                    key: hostile.to_owned(),
                    value: hostile.to_owned(),
                }],
            );
        });

        let text = std::fs::read_to_string(log.path()).expect("the log is text");
        let shown = "a[31m2J b";
        assert!(text.contains(&format!("{shown} = {shown}")), "{text:?}");
        assert_eq!(text.matches(shown).count(), 3, "{text:?}");
    }
}
