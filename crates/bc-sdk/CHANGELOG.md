# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

<!-- markdownlint-disable -->
## [0.1.0](https://github.com/JP-Ellis/borrow-checker/releases/tag/bc-sdk/v0.1.0) - _2027-01-02_

### 🚀 Features
-   _(sdk)_ Make Date Copy and Hash
-   _(core)_ Read the ledger for report plugins
-   _(sdk)_ Add the Reporter trait, the ledger interface and #[reporter]
-   _(sdk)_ Add the report document and parameter types
-   _(sdk)_ [**breaking**] Let an importer say where its statements live
-   _(export)_ Mark a narrowed archive's balances in the file
-   _(beancount)_ Carry the budget period and write tracking-only budgets
-   _(sdk)_ [**breaking**] Add the exporter interface to the plugin world
-   _(sdk)_ [**breaking**] Carry an optional native block on raw transactions and postings
-   _(import)_ [**breaking**] Report each source file's outcome from importers
-   _(sdk)_ [**breaking**] Parse returns an ordered list of directives
-   _(bc-sdk)_ Carry price and cost across the WIT
-   _(bc-plugin-csv)_ Map any column to a metadata key
-   _(bc-core)_ Take typed metadata from importers
-   _(bc-sdk)_ Carry typed metadata across the ABI
-   _(bc-sdk)_ Carry amounts as decimal strings
-   _(bc-sdk)_ Add importer validate hook
-   _(bc-sdk)_ Carry source location for diagnostics
-   _(plugins)_ Logger WIT import and host impl
-   _(sdk)_ Add bc-sdk-macros #[importer] macro
-   _(sdk)_ Add bc-sdk with WIT interface and guest bindings
-   Add workspace root and library crate stubs

### 🐛 Bug Fixes
-   _(plugins)_ Bound every text a report plugin hands the host
-   _(plugins)_ Bound what a report plugin asks of the ledger
-   _(beancount)_ Nest a tag with a slash in both directions
-   _(roundtrip)_ Spell nested tag paths with a slash
-   _(beancount)_ Balance unbalanced transactions in the archive
-   _(beancount)_ Check commodity aliases as CSV does
-   _(beancount)_ Read digit groups in a cost block
-   _(bc-core)_ Resolve trimmed commodity codes
-   _(csv)_ Polish review nits from headerless CSV
-   _(sdk)_ No-op plugin logs off-wasm
-   _(bc-sdk)_ Export RawPosting from crate root
-   _(sdk)_ Doc examples and #[inline] on HostCtx
-   _(plugins)_ Harden plugin host
-   _(plugins)_ Complete plugin system implementation
-   _(sdk)_ Pub_export_macro and RawTransaction test

### 🚜 Refactor
-   _(sdk)_ Share commodity aliases across importers
-   _(bc-sdk)_ Require Importer::validate explicitly
-   Parse(config) sourcing ABI, drop detect
-   Require at least one posting per raw tx
-   Multi-posting raw transaction model
-   _(wit)_ Rename world to 'borrow-checker'
-   _(plugins)_ Address PR review feedback

### 🎨 Styling
-   Stop aligning equals signs in TOML
-   Move trait bounds into where clauses

### 📚 Documentation
-   Name the person in tag examples `alice`
-   Correct wording left over from AccountKind, share two folds
-   _(bc-sdk)_ Say who normalises a metadata key
-   Describe validate as it actually behaves
-   Parallel-trait invariants, fix doctest lambdas

### 🧪 Testing
-   _(sdk)_ Report counts, not snapshot contents, in conversion test panics
-   _(bc-sdk)_ Fix task 1 review findings
-   Add trivial tests to all crates

### ⚙️ Miscellaneous Tasks
-   Tidy leftovers from removing AccountKind
-   _(ci)_ Configure coverage
-   Housekeeping for bc-sdk and bc-sdk-macros
-   Add linting and formatting tools

