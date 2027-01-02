# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

<!-- markdownlint-disable -->
## [0.1.0](https://github.com/JP-Ellis/borrow-checker/releases/tag/bc-plugins/v0.1.0) - _2027-01-02_

### 🚀 Features
-   _(plugins)_ Scaffold the statement split report
-   _(sdk)_ Make Date Copy and Hash
-   _(plugins)_ List report plugins with their kind
-   _(plugins)_ Load and run report plugins
-   _(core)_ Fill metadata on rows already imported
-   _(cli)_ Check statements with `import upload --dry-run`
-   _(cli)_ Add --no-flag to transaction apply
-   _(sdk)_ [**breaking**] Let an importer say where its statements live
-   _(cli)_ [**breaking**] Run transaction apply through the command layer
-   _(cli)_ [**breaking**] Run export through the command layer
-   _(cli)_ Run tag, transfer and plugin commands through one backend
-   _(api)_ Report where a plugin was loaded from
-   _(export)_ Mark a narrowed archive's balances in the file
-   _(cli)_ Apply an edited beancount export
-   _(beancount)_ Carry the budget period and write tracking-only budgets
-   _(plugins)_ Host the exporter interface
-   _(sdk)_ [**breaking**] Carry an optional native block on raw transactions and postings
-   _(import)_ [**breaking**] Report each source file's outcome from importers
-   _(csv)_ Accept several date formats, tried in order
-   _(beancount)_ Emit open and close directives
-   _(sdk)_ [**breaking**] Parse returns an ordered list of directives
-   _(beancount)_ Pass price and cost to the host
-   _(bc-sdk)_ Carry price and cost across the WIT
-   _(bc-plugins)_ Translate plugin metadata entries
-   _(bc-sdk)_ Carry amounts as decimal strings
-   _(bc-core)_ Add Importer config validation
-   _(bc-sdk)_ Carry source location for diagnostics
-   _(bc-plugins)_ Add ipc-gated PluginInfo conversion
-   _(plugins)_ Drop TOML sidecar, probe WASM
-   _(plugins)_ Logger WIT import and host impl
-   _(plugins)_ Implement bc-plugins wasmtime host
-   Add workspace root and library crate stubs

### 🐛 Bug Fixes
-   _(plugins)_ Refuse an importer whose name holds a control character
-   _(cli)_ Refuse to install a plugin over one of the other kind
-   _(core)_ Bound a report document's items and quoted text
-   _(plugins)_ Keep a plugin's control characters out of logs and names
-   _(plugins)_ Bound every text a report plugin hands the host
-   _(plugins)_ Bound what a report plugin asks of the ledger
-   _(core)_ Export leg amounts at their commodity's decimals
-   _(lint)_ Drop expectations clippy 1.100 leaves unfulfilled
-   _(beancount)_ Nest a tag with a slash in both directions
-   _(roundtrip)_ Spell nested tag paths with a slash
-   _(roundtrip)_ Treat a flattened line break as unchanged
-   _(beancount)_ Balance unbalanced transactions in the archive
-   _(core)_ Plan stored creates and unwritable transactions up front
-   _(plugins)_ Report a failed export plugin as a plugin error
-   _(plugins)_ Keep the ABI deprecation window at ABI 0
-   _(beancount)_ Parse Beancount's number grammar
-   _(bc-plugins)_ Run guest calls off the async runtime
-   _(bc-plugins)_ Locate a dropped metadata key
-   _(beancount)_ Keep escaping includes distinct
-   _(bc-core)_ Require Importer::validate explicitly
-   _(bc-plugins)_ Guard unset documents_root
-   Address review findings on PR #131
-   _(beancount)_ Restore multi-commodity warning
-   _(plugins)_ TryFrom in translate.rs
-   _(plugins)_ Narrow clippy expect on bindgen module
-   _(sdk)_ Doc examples and #[inline] on HostCtx
-   _(plugins)_ Harden plugin host
-   _(plugins)_ Complete plugin system implementation
-   _(plugins)_ Preserve BadValue variant and add inline

### 🚜 Refactor
-   _(api)_ Drop the commands and fields that no client reads
-   _(api)_ [**breaking**] Rename `bc-ipc` to `bc-api`
-   _(app)_ [**breaking**] Delete the desktop app
-   Parse(config) sourcing ABI, drop detect
-   Require at least one posting per raw tx
-   Multi-posting raw transaction model
-   Address second-round review comments
-   _(wit)_ Rename world to 'borrow-checker'
-   _(plugins)_ Address PR review feedback

### 🎨 Styling
-   Stop aligning equals signs in TOML
-   _(toml)_ Order manifest tables by the Cargo schema

### 📚 Documentation
-   Correct wording left over from AccountKind, share two folds
-   Correct directive docs
-   Clear the rustdoc warnings
-   _(bc-plugins)_ Name BadValue in wit_posting's errors
-   Describe validate as it actually behaves

### 🧪 Testing
-   _(bc-plugins)_ Pin include line in escape diag
-   _(bc-plugins)_ Pin beancount include sandboxing
-   _(bc-sdk)_ Fix task 1 review findings
-   _(bc-plugins)_ Pin validate at the host boundary
-   _(bc-sdk)_ Cover source-location line/row math
-   _(bc-plugins)_ Source files via preopen
-   _(bc-plugins)_ Supply account in csv fixture
-   Add trivial tests to all crates

### ⚙️ Miscellaneous Tasks
-   _(ci)_ Configure coverage
-   Add cargo-machete to CI and pre-commit hook
-   Add linting and formatting tools

