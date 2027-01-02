# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

<!-- markdownlint-disable -->
## [0.1.0](https://github.com/JP-Ellis/borrow-checker/releases/tag/bc-sdk-macros/v0.1.0) - _2027-01-02_

### 🚀 Features
-   _(sdk)_ Add the Reporter trait, the ledger interface and #[reporter]
-   _(sdk)_ [**breaking**] Let an importer say where its statements live
-   _(sdk)_ [**breaking**] Add the exporter interface to the plugin world
-   _(import)_ [**breaking**] Report each source file's outcome from importers
-   _(sdk)_ [**breaking**] Parse returns an ordered list of directives
-   _(bc-sdk)_ Add importer validate hook
-   _(sdk)_ Add bc-sdk-macros #[importer] macro

### 🚜 Refactor
-   _(bc-sdk)_ Require Importer::validate explicitly
-   Parse(config) sourcing ABI, drop detect
-   _(plugins)_ Address PR review feedback

### 🎨 Styling
-   Stop aligning equals signs in TOML

### 📚 Documentation
-   Clear the rustdoc warnings

### 🧪 Testing
-   _(sdk-macros)_ Add unit tests for generate_importer_export

### ⚙️ Miscellaneous Tasks
-   _(ci)_ Configure coverage
-   Housekeeping for bc-sdk and bc-sdk-macros

