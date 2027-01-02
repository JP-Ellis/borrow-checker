# CLAUDE.md

This file provides guidance to AI agents when working with code in this
repository.

## Commands

Tasks run through `mise` (`mise tasks` lists them): `test`, `lint`, `format`,
`coverage`, `gen:api`, `dev:web`, `test:web`, `test:qa`, `build:server`,
`build:wasm`.

`web/` is the Svelte app that `borrow-checker serve` serves. `dev:web` runs Vite
in front of the dev database (`--reseed` replaces it). The app's own tasks are
`//web:build` (`--qa` adds the `/__test` pages), `//web:lint`, `//web:format`
and `//web:test`. The root `lint`, `format` and `test` include the last three.

`//web:test` needs `aubx playwright install chromium` once per Playwright
version, run from `web/`. Vitest runs `*.svelte.test.ts` in Chromium and every
other `*.test.ts` in Node, both with `bc-wasm` loaded. App code imports it from
`#lib/wasm.ts`. The global SCSS is compiled from `web/src/styles/`.
`docs/gui/component-standards.md` holds the conventions of the app.

A component's QA page is a file in `web/src/routes/__test/pages/`, shown at the
same path under `/__test`, and a card on the index page above it, which the QA
specs crawl.

**Check `bc-wasm` on `--target wasm32-unknown-unknown`.** `intl.rs` and
`bindings.rs` compile only there, so a native pass does not cover them.

**Build `--release` before a bulk CLI run.** Every `borrow-checker` invocation
opens the database, applies the backup policy and checks migrations; under the
debug profile that cost dominates a loop over a hundred accounts.

## `bc-api` and the `models` feature

`bc-api` is the contract of every command, and the serde wire format between
`bc-server` and its clients. Its `registry!` table lists every command once.
Each command's body is a `Handle` impl in `bc-service`. The browser's HTTP
client is generated, and the CLI's is `bc-cli/src/remote.rs`. `bc-server`
forwards `POST /rpc/{cmd}` to `bc_service::dispatch`. An entry starts with
`write` when the command changes stored data, and with `read` otherwise.

`bc-cli` parses arguments and prints results. It runs commands with
`ctx.backend.call::<commands::X>(args)` and never depends on `bc-core` or `sqlx`
outside its tests. The backend is the local ledger, or a server under
`--server`. A command must print the same stdout and exit with the same code on
both, which `tests/cli/parity.rs` checks. When it needs more from the engine,
add or extend a command. An operation that needs a file on this machine starts
with `ctx.backend.local("…")?`, which refuses a server. One on the ledger's own
files is a method in `bc-service/src/local.rs`. `serve` runs `bc-server` in
the same process, and `main.rs` dispatches it before a backend is chosen.

**A CLI build needs no web bundle.** `bc-server` embeds `web/build/` in a
release build and reads it from disk in a debug one. Without it a release
`serve` refuses to start, and a debug one answers a page with 503.
`mise run build:server` builds the bundle and then the CLI. The browser suite
leaves a bundle with the `/__test` pages there, which a release build of
`bc-server` refuses to embed. `mise run //web:build` replaces it.

DTO↔domain conversions live in the crate that owns the non-API side, as
`From`/`TryFrom` (the orphan rule forbids hosting them in `bc-service`).
`bc-models`-facing impls sit behind the optional `bc-api/models` feature, and
`bc-core`, `bc-config`, `bc-plugins` and `bc-query` each gain an `api` feature
for theirs, so the WASM bundle never pulls in `bc-models`.

**Run `mise run gen:api` after changing a DTO or the registry.** It writes the
TypeScript types and client to `web/src/lib/api/generated/contract.ts`, their
hash to `crates/bc-api/src/contract.sha256`, and serialised samples to
`e2e/contract/samples.ts`. `lint` fails when any is stale. Regenerate the hash
after a rebase conflict. `ts-rs` cannot see serde's `from`, `into` or
`deserialize_with`, a `Decimal` or a `jiff` type, so such a field needs a
`#[ts(…)]` attribute and a sample in
`crates/bc-api/src/bin/export-api/samples.rs`.

**A report plugin targets the `report` world**, in `crates/bc-sdk/wit/report.wit`.
It reads the ledger through the `ledger` interface, which has no write function,
and returns a document of typed blocks. An importer targets the `borrow-checker`
world, which cannot read the ledger. `bc-core` checks the document, `bc-plugins`
hosts the plugin and `bc-service` runs it. The reporter the tests run is
`crates/bc-plugins/tests/fixtures/report/`, and the `mode` in its config picks
what a run does. It is staged in `target/plugin-fixtures/`, which no shipped
build reads.

Only scalar, enum and `Commodity` conversions belong in `bc-api`. Presentation
logic that walks the domain (account paths, tag resolution, `Transaction` and
`AccountNode` assembly) is a `bc-core` extension trait (`AccountNodeExt`,
`TransactionExt`, `AuditEntryExt`), which keeps every dependency arrow pointing
at `bc-api`.

## `bc-wasm`

`bc-wasm` holds the browser logic that must match the server: money formatting,
amount parsing, the transaction editor's arithmetic, a budget form's target,
intent and period, the currency marker rule, period windows, chart scaling, what
the pages do with the transaction query and the command palette's highlighting,
suggestions and keys. `mise run build:wasm` builds it into `web/src/lib/wasm/`,
which is gitignored. `dev:web`, `//web:build`, `//web:lint` and `//web:test` run
it first, and it does nothing when its sources are unchanged.

- Every module compiles natively and carries its test tables, except two.
  `intl.rs` and `bindings.rs` compile only for WASM.
- Every module is private, and only `bindings.rs` exports. The WASM build
  therefore reports a function that no binding reaches as dead code.
- `bindings.rs` holds conversions only. A decimal or date crosses as a string,
  and a contract type is named from `contract.ts`. A failure the user can cause
  is part of the return value. A thrown error means a bug in the caller.
- `bc-query` counts bytes and JavaScript counts UTF-16 units. An offset the
  browser uses goes through `offsets.rs`. A `QueryProblem` keeps the server's
  byte offsets, which only `queryFailure` reads.
- An optional handle parameter is `Option<CatalogRef>`. An
  `Option<CatalogHandle>` would free the caller's handle.
- No money value becomes a float. `fraction`, `chartScale` and `chartShares`
  return floats, for geometry only.

## Code conventions

Clippy runs every group at `warn` and says what it wants. Two rules it does not
enforce:

- Hoist `use` to the top of the enclosing module, `mod tests` included, never
  inside a function body unless a name collision forces it.

- Keep test code out of coverage. Mark every `#[cfg(test)]` module with

  ```rust
  #[cfg_attr(coverage_nightly, coverage(off))]
  ```

  and every crate root with

  ```rust
  #![cfg_attr(coverage_nightly, feature(coverage_attribute))]
  ```

Tests use `rstest` for parameterised cases and `insta` for snapshots.

## Test data

**Never use real personal or financial data** in tests, fixtures or doc
examples: account numbers, real amounts, people's names. Invent obviously
fake values (account `123456789`). Real data has leaked into this public repo
before and needed a history rewrite. Real chains, banks and places (a
supermarket, a city) are fine as payees and descriptions.

**Round any statistic derived from real data** before it enters a spec,
fixture default, test or commit message — `--skew 0.30`, not `0.32`. Posting
counts, transaction rates and leg ratios reconstruct a profile of real
financial behaviour.

## Gotchas

**Plugin-loading tests need built plugins.** The `bc-plugins` integration
tests, the `bc-cli` export, apply, import, sync, parity, remote and statement
split tests, its plugin install, plugin list and plugin report tests, and the
`bc-server` upload tests load `wasm32-wasip2` artifacts.
`mise run build-plugins` stages them: the first-party plugins in
`target/plugins/` and the fixture reporter in `target/plugin-fixtures/`. The
tests fail in a checkout that has not built them. To verify unrelated work,
exclude them:

```sh
cargo nextest run --workspace \
  -E 'not package(bc-plugins)
    and not (binary_id(bc-cli::cli)
      and test(/^((export|apply|import|sync|parity|remote|statement_split)::|plugin::listing|report::report_(definition|run))/))
    and not (package(bc-cli) and test(/^commands::plugin::tests::installing/))
    and not (binary_id(/^bc-server::(http|auth)$/) and test(/upload/))'
```

Plugin *unit* tests run natively, where `usize` is 64-bit; only the integration
tests exercise the real 32-bit target.

**A plain `#[expect]` can fail on the other target.** `lint` checks `bc-api`,
`bc-query` and `bc-wasm` on native and on `wasm32-unknown-unknown`, and the
plugins on native and on `wasm32-wasip2`. A lint that fires on one target leaves
the `#[expect]` unfulfilled on the other, which is an error too. Change the code
so that the lint does not fire. Where that is not possible, limit the
expectation to its target with `cfg_attr`, as `crates/bc-wasm/src/lib.rs` does
for `dead_code`.

**The pre-commit hook runs workspace-wide lint** on any staged `.rs` file,
including a cold `wasm32-wasip2` build of the plugins. A deliberately
non-compiling intermediate commit in a multi-crate migration takes
`--no-verify`; never stub a downstream crate to satisfy the hook.

**Amounts are TEXT decimal strings, so SQLite cannot sum them.** `SUM` returns
a `real`. Every balance aggregation stays in Rust `rust_decimal`.

## Design principles

**Warn, don't block.** An unbalanced transaction saves with a warning; editing
a reconciled one is allowed with a warning. Hard errors are for
unrepresentable states: no postings, two or more elided postings, a lone
elided posting. The blocking checks outside them refuse a stale base,
because neither overwrite direction is recoverable without a merge view, or
refuse a write to a reversal (or reversing or merging one), because the
reversal is derived from its original. A whole-transaction edit whose base is
stale fails. `transaction apply` refuses a file whose sidecar does not match it,
and a file naming an account renamed or moved since export. It also refuses each
transaction changed, reconciled or deleted since export.

**Stored data is live.** Merged migrations never change, so a schema change is
a new, tested migration. A new field in stored JSON needs `#[serde(default)]` or
a migration that rewrites old rows. See `crates/bc-core/migrations/README.md`.

## Workflow

- **Copilot auto-reviews every PR.** Do not add it as a reviewer.

- **Fix in passing before deferring.** Size each piece of off-path work found
  while implementing:

  - *Trivial to minor:* fix it now, as a standalone commit, a stacked PR, or a
    spun-off PR when the current one does not depend on it.
  - *Medium:* fix it when it fits the PR's theme; ask first when it would widen
    what a reviewer must understand. A subagent can take it in parallel.
  - *Substantial and rote* (well-scoped, clear benefit): open the PR directly.
  - *Substantial and subtle:* file an issue for discussion.

  What remains gets an issue, linked into its parent epic's checklist, only
  when it is worth fixing: the outcome is a wrong money figure, lost data or a
  silent change to stored data, or ordinary use triggers it, or it is a feature
  worth scheduling on its own. Name its trigger and outcome for one user with
  one ledger. List the rest in the PR body as known limitations: a missing test
  with no user-visible failure, a race needing two concurrent writers, a parser
  edge that fails loudly, a cosmetic glitch that clears on the next action.
  Never defer a wrong-money or data-loss bug without an issue.

- **A merge's `Closes #N` can be wrong.** A PR that merely references an issue
  closes it too. For each issue a merge closed, confirm the symbol or line it
  names actually changed. Squash merges make `git rev-list main..branch`
  useless for this.
