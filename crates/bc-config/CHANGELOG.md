# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

<!-- markdownlint-disable -->
## [0.1.0](https://github.com/JP-Ellis/borrow-checker/releases/tag/bc-config/v0.1.0) - _2027-01-02_

### 🚀 Features
-   _(config)_ Add the [server.auth] table
-   _(server)_ [**breaking**] Delete the `borrow-checker-server` binary
-   _(cli)_ Run commands on a server with `--server`
-   _(config)_ Add server and remote tokens that no output prints
-   _(core)_ Rotate each backup kind on its own; never prune manual
-   _(bc-config)_ Add a [server] bind setting
-   _(bc-config)_ Write backup keys in file's spelling
-   _(bc-config)_ Adopt kebab-case tables and env
-   _(bc-config)_ Normalise and anchor config files
-   _(bc-config)_ Add the pre-discard snapshot setting
-   _(bc-config)_ Add pre-import backup setting
-   _(bc-config)_ Add documents_root setting
-   _(bc-config)_ Persist [backup] section to config
-   _(bc-config)_ Add [backup] settings section
-   _(bc-config)_ Add ipc-gated SettingsInfo conversion
-   _(cli)_ URL install, move plugin dir to config
-   _(config)_ Add debug tracing to config loading
-   _(cli)_ Integrate plugin registry
-   _(bc-config)_ Use XDG + native config dir hierarchy
-   _(bc-config)_ Add Settings from config

### 🐛 Bug Fixes
-   _(config)_ Read plugins.dirs from the environment
-   _(config)_ Refuse an issuer that cannot match at sign-in
-   _(config)_ Require https for the issuer and keep its text
-   _(bc-server)_ Guard against CSRF and rebinding
-   _(bc-config)_ Reject table keys at the top level
-   _(bc-config)_ Gate the Unix-only OsString import
-   _(bc-config)_ Keep relative backup dir on save
-   _(bc-config)_ Anchor ~user like any relative path
-   _(bc-config)_ Reject retired keys and bad env
-   _(bc-config)_ Persist cleared retain_count
-   Address PR review comments on settings page
-   _(bc-ui)_ Address review findings on PR #133
-   _(plugins)_ Complete plugin system implementation
-   _(ci)_ Resolve clippy and Windows test failures
-   _(bc-models)_ Re-export PeriodBuildError

### 🚜 Refactor
-   _(api)_ Drop the commands and fields that no client reads
-   _(api)_ [**breaking**] Rename `bc-ipc` to `bc-api`
-   _(app)_ [**breaking**] Delete the desktop app
-   Require Rust 1.100 and use the std APIs it brings
-   Move command bodies into bc-service
-   Address second-round review comments
-   _(cli)_ Consolidate db_path into Settings
-   _(plugins)_ Address PR review feedback
-   _(config,cli)_ Move db-path to bc-config
-   _(milestone/1)_ Address final code review findings

### 🎨 Styling
-   Stop aligning equals signs in TOML
-   _(toml)_ Order manifest tables by the Cargo schema

### 📚 Documentation
-   Clear the rustdoc warnings
-   _(bc-config)_ Correct anchor's empty-value claim

### 🧪 Testing
-   _(config)_ Use an absolute path on Windows too
-   _(service)_ Pin the import snapshot flags to their config
-   _(bc-config)_ Cover backup key removal

### ⚙️ Miscellaneous Tasks
-   _(ci)_ Configure coverage
-   _(ci)_ Switch to setup-rust-toolchain
-   Remove TOML sidecar generation
-   Resolve new lints

