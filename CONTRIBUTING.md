# Contributing to BorrowChecker

Thank you for your interest in contributing!

## How to Contribute

1. Fork the repository on GitHub
1. Create a feature branch: `git checkout -b feat/my-feature`
1. Make your changes — see [Development Setup](#development-setup) below
1. Ensure all checks pass (see [Checks](#checks))
1. Commit using [Conventional Commits](https://www.conventionalcommits.org/) format
1. Open a pull request against `main`

## Development Setup

**Prerequisites:** Rust stable + nightly (for `cargo fmt`), [`prek`](https://github.com/j178/prek) (`cargo install prek`), `cargo-nextest`, [`mise`](https://mise.jdx.dev/)

```bash
git clone https://github.com/JP-Ellis/borrow-checker
cd borrow-checker
prek install           # install git hooks
cargo build --workspace
mise run build-plugins  # the plugin-loading tests need these
cargo nextest run --workspace
```

## Checks

```bash
cargo build --workspace                          # compile
cargo clippy --workspace --all-targets --all-features -- -D warnings  # lint
cargo +nightly fmt --check                       # format
mise run build-plugins                           # plugins that the tests load
cargo nextest run --workspace                    # test
```

## Commit Format

We use [Conventional Commits](https://www.conventionalcommits.org/):

| Type | Purpose |
|---|---|
| `feat:` | new feature |
| `fix:` | bug fix |
| `docs:` | documentation only |
| `chore:` | maintenance (CI, deps, tooling) |
| `refactor:` | code change with no feature/fix |
| `perf:` | performance improvement |
| `test:` | adding or updating tests |
| `revert:` | reverting a commit |

## Plugin Development

To write a BorrowChecker plugin, see the `bc-sdk` crate documentation.
Plugins are compiled to `wasm32-wasip2` and distributed as `.wasm` files.

An importer implements `bc_sdk::Importer`. A report plugin implements
`bc_sdk::report::Reporter`, reads the ledger through the `Ledger` it is given and
returns a document of tables, charts and notes. To run one:

```bash
borrow-checker plugin install my-report.wasm
borrow-checker report definition create --name monthly --reporter my-report --config monthly.toml
borrow-checker report describe monthly
borrow-checker report run monthly --param period=2026-07-01..2026-08-01
```

## Code of Conduct

This project follows the [Contributor Covenant](CODE_OF_CONDUCT.md).
