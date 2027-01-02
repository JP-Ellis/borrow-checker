# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

<!-- markdownlint-disable -->
## [0.1.0](https://github.com/JP-Ellis/borrow-checker/releases/tag/bc-expr/v0.1.0) - _2027-01-02_

### 🐛 Bug Fixes
-   _(budget)_ Refuse a target whose comma is not digit grouping
-   _(query)_ Say a number is too large when it overflows
-   _(bc-expr)_ Fix error docs, parse once in split

### 🚜 Refactor
-   Require Rust 1.100 and use the std APIs it brings
-   _(bc-expr)_ Share the amount evaluator

### 🎨 Styling
-   Stop aligning equals signs in TOML

