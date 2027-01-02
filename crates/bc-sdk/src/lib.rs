//! BorrowChecker Plugin SDK.
//!
//! Plugin authors depend on this crate, compile to `wasm32-wasip2`,
//! and distribute a single `.wasm` file.
//!
//! This crate has no dependencies on the rest of the BorrowChecker workspace.
//!
//! # Quick Start
//!
//! ```rust,ignore
//! use bc_sdk::{ImportConfig, ImportError, ImportOutput, Importer, StatementLocation};
//!
//! struct MyImporter;
//!
//! #[bc_sdk::importer]
//! impl Importer for MyImporter {
//!     fn name(&self) -> &str { "my-format" }
//!
//!     fn import(&self, config: ImportConfig) -> Result<ImportOutput, ImportError> {
//!         Ok(ImportOutput::default())
//!     }
//!
//!     fn validate(&self, config: ImportConfig) -> Result<(), ImportError> { Ok(()) }
//!
//!     fn source_location(&self, config: ImportConfig) -> Result<StatementLocation, ImportError> {
//!         StatementLocation::of_file("statements/june.txt")
//!     }
//! }
//! ```

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]

// Generate all guest WIT bindings from the wit/ directory.
// This module is re-exported as `__bindings` for use by bc-sdk-macros.
#[doc(hidden)]
#[expect(
    warnings,
    clippy::all,
    reason = "generated code from wit-bindgen may not conform to workspace lint rules"
)]
pub mod __bindings {
    wit_bindgen::generate!({
        path: "wit",
        world: "borrow-checker",
        pub_export_macro: true,
    });
}

// Guest bindings of the `report` world. The shared interfaces map onto
// `__bindings`, so that both worlds have one wire type each.
#[doc(hidden)]
#[expect(
    warnings,
    clippy::all,
    reason = "generated code from wit-bindgen may not conform to workspace lint rules"
)]
pub mod __report_bindings {
    wit_bindgen::generate!({
        path: "wit",
        world: "report",
        pub_export_macro: true,
        with: {
            "borrow-checker:sdk/types@0.1.0": crate::__bindings::borrow_checker::sdk::types,
            "borrow-checker:sdk/logger@0.1.0": crate::__bindings::borrow_checker::sdk::logger,
        },
    });
}

// Re-export the `export!` macro for use by the #[importer] proc-macro.
#[doc(hidden)]
pub use __bindings::export;

/// SDK ABI version this crate implements.
///
/// `0` marks the pre-public contract, which may change without notice; `1`
/// will be the first stable ABI. Plugins embed this value via the
/// `#[bc_sdk::importer]` or `#[bc_sdk::reporter]` macro so the host can
/// cross-check the binary.
pub const SDK_ABI: u32 = 0;
/// The `#[importer]` attribute macro — apply to `impl Importer for YourType`.
/// `#[importer(exporter)]` also exports `YourType`'s [`Exporter`] impl.
pub use bc_sdk_macros::importer;
/// The `#[reporter]` attribute macro — apply to
/// `impl Reporter for YourType`, the trait being [`report::Reporter`].
pub use bc_sdk_macros::reporter;

/// Structured logging macros for plugin authors.
///
/// These macros route log entries through the host's `tracing` subscriber at
/// runtime. The host attributes them to `target = "bc::plugin"`.
pub mod log;

pub mod alias;
pub mod export;
pub mod glob;
pub mod report;
pub mod types;

pub use alias::CommodityAlias;
pub use export::ExportAccount;
pub use export::ExportBalance;
pub use export::ExportBudget;
pub use export::ExportCommodity;
pub use export::ExportError;
pub use export::ExportFile;
pub use export::ExportLevel;
pub use export::ExportPosting;
pub use export::ExportSnapshot;
pub use export::ExportTransaction;
pub use export::Exporter;
/// The exact decimal type carried by [`Amount`]; re-exported so plugins need
/// no direct `rust_decimal` dependency.
pub use rust_decimal::Decimal;
pub use types::AccountClose;
pub use types::AccountOpen;
pub use types::Amount;
pub use types::Cost;
pub use types::Date;
pub use types::Directive;
pub use types::ImportConfig;
pub use types::ImportError;
pub use types::ImportOutput;
pub use types::MetaEntry;
pub use types::MetaValue;
pub use types::NativePosting;
pub use types::NativeTransaction;
pub use types::Quote;
pub use types::RawPosting;
pub use types::RawTransaction;
pub use types::Reconciliation;
pub use types::SourceLocation;
pub use types::SourceName;
pub use types::SourceOutcome;
pub use types::SourceStatus;
pub use types::StatementLocation;

/// The trait that every importer plugin must implement.
///
/// Apply `#[bc_sdk::importer]` to the `impl` block to generate the required
/// WASM export glue automatically.
///
/// # Requirements
///
/// The implementing type must also implement [`Default`] so the generated
/// export glue can instantiate it without arguments.
///
/// ## Compatibility invariant
///
/// This trait is intentionally parallel to `bc_core::Importer` in method
/// shape. If you change either trait's method signatures, you must update the
/// other and update the translation layer in `bc_plugins::translate`. The two
/// traits use different types (`bc_sdk` WIT wire types vs. `bc_core` domain
/// types); `bc_plugins::translate` is the authoritative bridge.
pub trait Importer: Default {
    /// A short, stable identifier for this importer (e.g. `"csv"`, `"ofx"`).
    fn name(&self) -> &str;

    /// Read and parse this importer's configured sources into directives.
    ///
    /// The importer resolves its own file paths from `config` and reads them
    /// from the host-preopened documents root (paths are relative to it).
    ///
    /// # Arguments
    ///
    /// * `config` - Opaque JSON configuration from the import profile.
    ///
    /// # Returns
    ///
    /// Directives in source order, and each source's outcome. An importer
    /// reading several sources may give up on one and carry on with the rest;
    /// it must then report that source as [`SourceStatus::Failed`], or its
    /// rows vanish without a trace.
    ///
    /// # Errors
    ///
    /// Returns [`ImportError`] on configuration, I/O, parse, or field errors
    /// that fail the import as a whole.
    fn import(&self, config: ImportConfig) -> Result<ImportOutput, ImportError>;

    /// Check `config` for internal coherence without reading any files.
    ///
    /// Reject configurations that are syntactically valid but meaningless, so
    /// the host can report them without running an import. The host calls this
    /// before every [`Importer::import`], and may also call it on its own when
    /// an import profile is saved.
    ///
    /// There is no default body: an importer with no rules yet must still say
    /// so by returning `Ok(())` explicitly, so that "nothing to check" is a
    /// deliberate statement rather than a silent fallback.
    ///
    /// Implementations must not perform I/O.
    ///
    /// # Arguments
    ///
    /// * `config` - Opaque JSON configuration from the import profile.
    ///
    /// # Errors
    ///
    /// Returns [`ImportError`] describing why the configuration is incoherent.
    fn validate(&self, config: ImportConfig) -> Result<(), ImportError>;

    /// Say where `config` makes [`Importer::import`] look for statements.
    ///
    /// The host stores an uploaded statement there, and refuses a file name
    /// the importer would not read.
    ///
    /// Implementations must not perform I/O.
    ///
    /// # Arguments
    ///
    /// * `config` - Opaque JSON configuration from the import profile.
    ///
    /// # Returns
    ///
    /// The directory and the file names read from it.
    ///
    /// # Errors
    ///
    /// Returns [`ImportError`] if the configuration names no file, or the
    /// importer reads none.
    fn source_location(&self, config: ImportConfig) -> Result<StatementLocation, ImportError>;
}
