//! Importer registry types for the BorrowChecker import pipeline.
//!
//! This module provides [`Factory`], a lightweight `Clone` descriptor
//! that associates a stable format name with a dynamic function for
//! constructing a boxed [`super::Importer`].
//!
//! Plugins register factories at startup; the core engine looks them up by
//! name to drive imports without taking ownership of any concrete importer type.
//!
//! Both types are re-exported from the crate root as [`crate::ImporterFactory`] and
//! [`crate::ImporterRegistry`].

use std::sync::Arc;
use std::sync::LazyLock;

use super::Importer;

/// Type alias for the importer-construction closure stored in a [`Factory`].
type CreateFn = Arc<dyn Fn() -> Box<dyn Importer> + Send + Sync>;

/// A lightweight descriptor for a single importer format.
///
/// Each `Factory` bundles a stable format name with a dynamic function for
/// constructing a fresh [`Box<dyn Importer>`].
///
/// External code must use [`Factory::new`] to construct instances; the
/// struct's private fields prevent struct-literal construction outside this crate.
/// The `#[non_exhaustive]` attribute is retained for consistency with the project's
/// clippy settings.
///
/// Re-exported from the crate root as [`crate::ImporterFactory`].
///
/// # Example
///
/// ```rust
/// use bc_core::{ImportConfig, ImportError, Importer, ImporterFactory, ImportOutput, StatementLocation};
///
/// struct MyImporter;
///
/// impl Importer for MyImporter {
///     fn name(&self) -> &str { "my-format" }
///     fn import(&self, _config: &ImportConfig) -> Result<ImportOutput, ImportError> {
///         Ok(ImportOutput::default())
///     }
///     fn validate(&self, _config: &ImportConfig) -> Result<(), ImportError> {
///         Ok(())
///     }
///     fn source_location(&self, _config: &ImportConfig) -> Result<StatementLocation, ImportError> {
///         Err(ImportError::MissingField("source_file".to_owned()))
///     }
/// }
///
/// fn make_my_importer() -> Box<dyn Importer> {
///     Box::new(MyImporter)
/// }
///
/// let factory = ImporterFactory::new("my-format", make_my_importer);
/// assert_eq!(factory.name(), "my-format");
/// assert_eq!(factory.create().name(), "my-format");
/// ```
#[non_exhaustive]
#[derive(Clone)]
pub struct Factory {
    /// Stable format identifier (e.g. `"csv"`, `"ofx"`).
    name: String,
    /// Function that constructs a fresh boxed importer.
    create: CreateFn,
}

impl core::fmt::Debug for Factory {
    /// Formats the factory, showing only the `name` field.
    ///
    /// The closure addresses are unstable and convey no useful information,
    /// so only `name` is included in the debug output.
    #[inline]
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Factory")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// A collection of [`Factory`] instances that provides importer creation by
/// name for the BorrowChecker import pipeline.
///
/// `Registry` maintains an ordered list of factories, looked up by name.
/// Factories are iterated in insertion order.
///
/// Re-exported from the crate root as [`crate::ImporterRegistry`].
///
/// # Example
///
/// ```rust
/// use bc_core::{ImportConfig, ImportError, Importer, ImporterFactory, ImporterRegistry, ImportOutput, StatementLocation};
///
/// struct MyImporter;
///
/// impl Importer for MyImporter {
///     fn name(&self) -> &str { "my-format" }
///     fn import(&self, _config: &ImportConfig) -> Result<ImportOutput, ImportError> {
///         Ok(ImportOutput::default())
///     }
///     fn validate(&self, _config: &ImportConfig) -> Result<(), ImportError> {
///         Ok(())
///     }
///     fn source_location(&self, _config: &ImportConfig) -> Result<StatementLocation, ImportError> {
///         Err(ImportError::MissingField("source_file".to_owned()))
///     }
/// }
///
/// fn make_my_importer() -> Box<dyn Importer> {
///     Box::new(MyImporter)
/// }
///
/// let mut registry = ImporterRegistry::new();
/// registry.register(ImporterFactory::new("my-format", make_my_importer));
/// assert!(registry.create_for_name("my-format").is_some());
/// ```
#[non_exhaustive]
#[derive(Debug, Default)]
pub struct Registry {
    /// The ordered list of registered importer factories.
    factories: Vec<Factory>,
}

/// A [`Registry`] filled the first time an importer or a name is looked up.
///
/// Threads that look one up at once wait for a single fill.
pub type LazyRegistry = LazyLock<Registry, Box<dyn FnOnce() -> Registry + Send>>;

impl Registry {
    /// Creates an empty [`Registry`].
    ///
    /// # Returns
    ///
    /// A new, empty `Registry` with no registered factories.
    ///
    /// # Example
    ///
    /// ```rust
    /// use bc_core::ImporterRegistry;
    ///
    /// let registry = ImporterRegistry::new();
    /// ```
    #[inline]
    #[must_use = "constructs an empty `Registry` with no importers registered"]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a factory, returning `&mut self` for method chaining.
    ///
    /// Factories are stored in insertion order.
    ///
    /// # Arguments
    ///
    /// * `factory` - The [`Factory`] to register.
    ///
    /// # Returns
    ///
    /// `&mut self` to allow method chaining.
    ///
    /// # Example
    ///
    /// ```rust
    /// use bc_core::{Importer, ImporterFactory, ImporterRegistry, ImportConfig, ImportError, ImportOutput, StatementLocation};
    ///
    /// struct Stub;
    /// impl Importer for Stub {
    ///     fn name(&self) -> &str { "stub" }
    ///     fn import(&self, _: &ImportConfig) -> Result<ImportOutput, ImportError> { Ok(ImportOutput::default()) }
    ///     fn validate(&self, _: &ImportConfig) -> Result<(), ImportError> { Ok(()) }
    ///     fn source_location(&self, _: &ImportConfig) -> Result<StatementLocation, ImportError> { Err(ImportError::MissingField("source_file".to_owned())) }
    /// }
    ///
    /// fn make_stub() -> Box<dyn Importer> { Box::new(Stub) }
    ///
    /// let mut registry = ImporterRegistry::new();
    /// registry
    ///     .register(ImporterFactory::new("a", make_stub))
    ///     .register(ImporterFactory::new("b", make_stub));
    /// ```
    #[inline]
    pub fn register(&mut self, factory: Factory) -> &mut Self {
        self.factories.push(factory);
        self
    }

    /// Creates an importer for the named format, or `None` if not registered.
    ///
    /// Performs a linear scan over the registered factories and returns an importer
    /// from the first factory whose name matches exactly.
    ///
    /// # Arguments
    ///
    /// * `name` - The format name to look up (e.g. `"csv"`, `"ofx"`).
    ///
    /// # Returns
    ///
    /// `Some(Box<dyn Importer>)` if the format is registered, or `None`.
    #[inline]
    #[must_use = "returns a new importer, or `None` for an unregistered name"]
    pub fn create_for_name(&self, name: &str) -> Option<Box<dyn Importer>> {
        self.factories
            .iter()
            .find(|f| f.name() == name)
            .map(Factory::create)
    }

    /// Returns an iterator over registered format names, in insertion order.
    ///
    /// # Returns
    ///
    /// An iterator yielding `&str` format names.
    ///
    /// # Example
    ///
    /// ```rust
    /// use bc_core::{Importer, ImporterFactory, ImporterRegistry, ImportConfig, ImportError, ImportOutput, StatementLocation};
    ///
    /// struct Stub;
    /// impl Importer for Stub {
    ///     fn name(&self) -> &str { "stub" }
    ///     fn import(&self, _: &ImportConfig) -> Result<ImportOutput, ImportError> { Ok(ImportOutput::default()) }
    ///     fn validate(&self, _: &ImportConfig) -> Result<(), ImportError> { Ok(()) }
    ///     fn source_location(&self, _: &ImportConfig) -> Result<StatementLocation, ImportError> { Err(ImportError::MissingField("source_file".to_owned())) }
    /// }
    ///
    /// fn make_stub() -> Box<dyn Importer> { Box::new(Stub) }
    ///
    /// let mut registry = ImporterRegistry::new();
    /// registry
    ///     .register(ImporterFactory::new("csv", make_stub))
    ///     .register(ImporterFactory::new("ofx", make_stub));
    /// let names: Vec<_> = registry.names().collect();
    /// assert_eq!(names, &["csv", "ofx"]);
    /// ```
    #[inline]
    pub fn names(&self) -> impl Iterator<Item = &str> + '_ {
        self.factories.iter().map(Factory::name)
    }
}

impl Factory {
    /// Constructs a new [`Factory`].
    ///
    /// # Arguments
    ///
    /// * `name` - A stable, short identifier for the format (e.g. `"csv"`).
    /// * `create` - A function that constructs and returns a fresh [`Box<dyn Importer>`].
    ///
    /// # Returns
    ///
    /// A new [`Factory`] wrapping the provided name and function.
    ///
    /// # Example
    ///
    /// ```rust
    /// use bc_core::{ImportConfig, ImportError, Importer, ImporterFactory, ImportOutput, StatementLocation};
    ///
    /// struct NullImporter;
    /// impl Importer for NullImporter {
    ///     fn name(&self) -> &str { "null" }
    ///     fn import(&self, _config: &ImportConfig) -> Result<ImportOutput, ImportError> {
    ///         Ok(ImportOutput::default())
    ///     }
    ///     fn validate(&self, _config: &ImportConfig) -> Result<(), ImportError> {
    ///         Ok(())
    ///     }
    ///     fn source_location(&self, _config: &ImportConfig) -> Result<StatementLocation, ImportError> {
    ///         Err(ImportError::MissingField("source_file".to_owned()))
    ///     }
    /// }
    ///
    /// fn make_null() -> Box<dyn Importer> { Box::new(NullImporter) }
    ///
    /// let factory = ImporterFactory::new("null", make_null);
    /// assert_eq!(factory.name(), "null");
    /// ```
    #[inline]
    #[must_use = "constructs a `Factory` without registering it"]
    pub fn new(
        name: impl Into<String>,
        create: impl Fn() -> Box<dyn Importer> + Send + Sync + 'static,
    ) -> Self {
        Self {
            name: name.into(),
            create: Arc::new(create),
        }
    }

    /// Returns the stable format identifier for this factory.
    ///
    /// # Returns
    ///
    /// The `name` supplied at construction time (e.g. `"csv"`, `"ofx"`).
    #[inline]
    #[must_use = "returns the factory's format name and changes nothing"]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Constructs and returns a fresh boxed importer for this format.
    ///
    /// Delegates to the `create` function supplied at construction time.
    /// Each call produces an independent importer instance.
    ///
    /// # Returns
    ///
    /// A [`Box<dyn Importer>`] ready for use.
    #[inline]
    #[must_use = "returns a fresh importer that the caller must use or drop"]
    pub fn create(&self) -> Box<dyn Importer> {
        (self.create)()
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    struct StubImporter;

    impl super::Importer for StubImporter {
        fn name(&self) -> &'static str {
            "stub"
        }

        fn import(
            &self,
            _config: &super::super::Config,
        ) -> Result<super::super::Output, super::super::Error> {
            Ok(super::super::Output::default())
        }

        fn validate(&self, _config: &super::super::Config) -> Result<(), super::super::Error> {
            Ok(())
        }

        fn source_location(
            &self,
            _config: &super::super::Config,
        ) -> Result<super::super::StatementLocation, super::super::Error> {
            Err(super::super::Error::MissingField("source_file".to_owned()))
        }
    }

    fn create_stub() -> Box<dyn super::Importer> {
        Box::new(StubImporter)
    }

    #[test]
    fn factory_name_returns_registered_name() {
        let f = Factory::new("stub", create_stub);
        assert_eq!(f.name(), "stub");
    }

    #[test]
    fn factory_create_returns_importer_with_correct_name() {
        let f = Factory::new("stub", create_stub);
        let imp = f.create();
        assert_eq!(imp.name(), "stub");
    }

    #[test]
    fn registry_create_for_name_returns_correct_importer() {
        let mut reg = Registry::new();
        reg.register(Factory::new("stub", create_stub));
        let imp = reg
            .create_for_name("stub")
            .expect("stub should be registered");
        assert_eq!(imp.name(), "stub");
    }

    #[test]
    fn registry_create_for_name_returns_none_for_unknown_format() {
        let reg = Registry::new();
        assert!(reg.create_for_name("unknown").is_none());
    }

    #[test]
    fn registry_names_iterates_in_insertion_order() {
        let mut reg = Registry::new();
        reg.register(Factory::new("csv", create_stub))
            .register(Factory::new("ofx", create_stub));
        let names: Vec<_> = reg.names().collect();
        assert_eq!(names, &["csv", "ofx"]);
    }

    #[test]
    fn registry_register_is_chainable() {
        let mut reg = Registry::new();
        reg.register(Factory::new("a", create_stub))
            .register(Factory::new("b", create_stub));
        let names: Vec<_> = reg.names().collect();
        assert_eq!(names, &["a", "b"]);
    }

    #[test]
    fn factory_create_returns_distinct_instance_each_call() {
        use pretty_assertions::assert_ne;
        // Use a non-ZST importer so the allocator returns distinct addresses for
        // each heap allocation (ZSTs may share a sentinel address).
        #[expect(dead_code, reason = "field exists solely to make the type non-ZST")]
        struct SizedStub(u8);
        impl super::Importer for SizedStub {
            fn name(&self) -> &'static str {
                "sized-stub"
            }

            fn import(
                &self,
                _config: &super::super::Config,
            ) -> Result<super::super::Output, super::super::Error> {
                Ok(super::super::Output::default())
            }

            fn validate(&self, _config: &super::super::Config) -> Result<(), super::super::Error> {
                Ok(())
            }

            fn source_location(
                &self,
                _config: &super::super::Config,
            ) -> Result<super::super::StatementLocation, super::super::Error> {
                Err(super::super::Error::MissingField("source_file".to_owned()))
            }
        }
        fn create_sized() -> Box<dyn super::Importer> {
            Box::new(SizedStub(0))
        }
        let f = Factory::new("sized-stub", create_sized);
        let a = f.create();
        let b = f.create();
        // Each call must produce a new allocation — raw pointers must differ.
        let a_ptr = core::ptr::from_ref::<dyn super::Importer>(&*a).cast::<u8>();
        let b_ptr = core::ptr::from_ref::<dyn super::Importer>(&*b).cast::<u8>();
        assert_ne!(a_ptr, b_ptr);
    }
}
