# BorrowChecker — Design Specification

**Date:** 2026-03-20
**Updated:** 2026-06-14
**Status:** Approved
**Pun:** Rust's borrow checker + personal finance (borrowing money)

______________________________________________________________________

## 1. Overview

BorrowChecker is a distributable, open-source personal finance application written in Rust. It targets users who want the transparency and auditability of plain-text accounting tools (ledger, beancount) without the UX tax of writing transactions by hand, wrestling with CSV imports, or manually composing reports.

**Core principles:**

- No lock-in: data is always exportable to open formats
- Plain-text compatibility: ledger and beancount files are first-class citizens
- Extensible: a WASM plugin system lets the community add importers, processors, and reports
- Multiple surfaces: CLI for scripting and automation, and a self-hosted web server whose UI runs in any browser

______________________________________________________________________

## 2. Goals

- Full read/write compatibility with ledger and beancount file formats
- SQLite as the internal storage engine (fast, reliable, portable)
- Append-only event log in the core (audit trail, undo/redo, future sync)
- Double-entry accounting enforced at the core level
- Import profiles: account-bound importer configurations that eliminate import ambiguity
- Zero-based budgeting as the default model, with category tracking as a fallback; expense account hierarchy is the category tree (as in ledger/beancount)
- Fortnightly and financial-year periods as first-class budget intervals
- WASM plugin system with explicit ABI versioning and a graceful deprecation/grace-period policy
- Transaction processor pipeline (generalisation of categorisation)
- CLI and self-hosted web UI as the primary surfaces
- Structured CLI output (`--json`) for scripting and automation

## 3. Non-Goals (v1)

- Cloud sync and a mobile app (not planned)
- Investment/portfolio tracking (post-v1)
- Bank API integrations / Open Banking (post-v1; covered by importers in the meantime)
- Multi-user / shared accounts (post-v1)

______________________________________________________________________

## 4. Architecture

### 4.1 Cargo Workspace Layout

```
borrow-checker/
├── Cargo.toml                  # workspace root
├── crates/
│   ├── bc-models/              # shared domain types (accounts, transactions, budgets, etc.)
│   ├── bc-period/              # Period and its date maths; WASM-clean leaf crate
│   ├── bc-core/                # engine: event log, SQLite projections, business logic
│   ├── bc-config/              # configuration management (XDG + platform config hierarchy, settings loading)
│   ├── bc-otel/                # OpenTelemetry tracing setup
│   ├── bc-expr/                # amount expression evaluator (Beancount grammar), and the digit-grouping rule for typed amounts
│   ├── bc-query/               # transaction query language: parse, print, resolve, complete
│   ├── bc-plugins/             # WASM host runtime + plugin ABI bridge
│   ├── bc-sdk/                 # plugin author SDK (published to crates.io separately)
│   ├── bc-sdk-macros/          # proc-macro support for bc-sdk
│   ├── bc-seed/                # seeded E2E fixture and synthetic benchmark ledgers
│   ├── bc-cli/                 # the `borrow-checker` binary: arguments and output over bc-service
│   ├── bc-api/                 # serde wire contract, and its TypeScript export
│   ├── bc-service/             # every command's body, for the CLI and the web server
│   ├── bc-wasm/                # browser logic that must match the server: money, periods, queries, palette
│   └── bc-server/              # web server library: the web app and the RPC commands over HTTP
├── plugins/                    # first-party plugins: beancount, csv, ledger and ofx (formats), statement-split (report)
└── web/                        # Svelte web app that bc-server serves, with its generated TypeScript client
```

**Design philosophy — keep crates small and focused.** Each crate should have one clear purpose, a well-defined public API, and minimal dependencies. `bc-config` and `bc-otel` are examples. Functionality that several crates share gets a crate of its own.

**Dependency relationships:**

- `bc-models` is the shared vocabulary of the native crates. It depends on `bc-period` only
- `bc-core` depends on `bc-models`, and `bc-service` on `bc-core`
- `bc-service` holds one handler per command in `bc-api`. `bc-cli` and `bc-server` are its two callers
- `bc-cli` calls `bc-service` in-process, or a `bc-server` over HTTP, runs `bc-server` for `serve`, and has no dependency on `bc-core` or `sqlx` outside its tests. It uses `bc-models` to parse arguments, `bc-config` for settings and `bc-plugins` to read a plugin file it installs
- `bc-server` is the HTTP host over `bc-service`; it forwards each `POST /rpc/{cmd}` to `bc_service::dispatch` and each uploaded statement to `AppState::store_upload`
- The first-party format plugins under `plugins/` depend on `bc-sdk`, and the Beancount plugin on `bc-expr`
- `bc-plugins` depends on `bc-core` (bridges WASM into the engine)
- `bc-sdk` is standalone — plugin authors only need it, not the full workspace. `bc-service` uses its file name matcher on uploads.
- `bc-api` is the typed contract of every command: what `bc-cli` calls `bc-service` with, and the serde wire format between `bc-server` and its clients. The `export-api` binary renders the same registry to TypeScript, with the `fetch` client the web app calls, and `lint` fails when the committed file is stale. `bc-api` stays a thin contract with no service dependencies; all conversion arrows point *toward* it. Its `models` feature (native-only) adds a dependency on `bc-models`, so DTO↔domain `From`/`TryFrom` impls for basic scalar/enum/`Commodity` values can live in `bc-api` without leaking `bc-models` into the WASM build. Domain-walking conversions (account paths, tag resolution, `Transaction`/`AccountNode` assembly) live in `bc-core` as extension traits behind its opt-in `api` feature, not in `bc-api`. `bc-config`/`bc-plugins` similarly host their own DTO conversions behind an `api` feature.
- `bc-query` is the transaction query language, shared by `bc-wasm` and the engine. It builds for WASM and never depends on `bc-models`; its `api` feature reads currency markers from `bc-api`'s `CommodityInfo`.
- `bc-wasm` formats amounts, parses amount fields, balances the transaction editor's legs, reads a budget form's target and period, computes period windows and runs the command palette's highlighting and suggestions in the browser, over `bc-api`, `bc-expr` and `bc-query`. `mise run build:wasm` compiles it with `wasm-bindgen` exports for TypeScript into `web/src/lib/wasm/`, which is not committed.

### 4.2 Core Engine (`bc-core`)

The core owns two layers:

**Storage layer (SQLite via `sqlx`):**

| Table | Purpose |
| ------------------ | ---------------------------------------------------- |
| `events` | Append-only event log — never updated, never deleted |
| `accounts` | Projected read model |
| `transactions` | Projected read model |
| `balances` | Unused table in the initial schema. Balances are summed live from `postings` |
| `budgets` | Projected read model — budget lines anchored to accounts |
| `asset_valuations` | Projected read model — the history of who assessed a value and when; no balance is read from it |
| `asset_depreciations` | Projected read model — depreciation history per asset account |
| `loan_terms` | Projected read model — loan terms per asset account |
| `import_profiles` | Account-bound importer configurations |
| `report_definitions` | Named report plugin configurations |
| `meta` | Schema version, user preferences, last-sync cursor |

**Event vocabulary:**

```
AccountCreated / AccountArchived / AccountUnarchived / AccountClosed / AccountReopened
AccountOpenedOnChanged / AccountClosedOnChanged / AccountDescriptionChanged
AccountCommoditiesChanged / AccountTagsChanged / AccountAcquisitionChanged
AccountRenamed / AccountMoved
TransactionCreated / TransactionDeleted / TransactionReversed
TransactionDateChanged / TransactionDescriptionChanged
TransactionTagsChanged / TransactionMetadataChanged
TransactionReconciled
PostingRecategorised / PostingAmountChanged / PostingMetadataChanged / PostingTagsChanged / PostingSpreadChanged / PostingAnnotationChanged
PostingAdded / PostingRemoved
MetadataKeyRegistered / MetadataKeyRetyped / MetadataKeyRenamed / MetadataKeyDeleted
AssetValuationRecorded
DepreciationCalculated
LoanTermsSet
BudgetCreated / BudgetRevisionSet / BudgetRevisionRemoved / BudgetArchived
TransactionSourceAttached / TransactionSourceDetached
TransactionsMerged / TransactionUnmerged
ImportBatchDiscarded
```

**What the event log provides:**

- Undo/redo — walk the log backward/forward. `ImportBatchDiscarded` is
  deliberately excluded: it carries removal counts and the pre-discard backup's
  path, but no copy of the removed rows, so there is nothing to replay it
  against. Recovery from a discard is restoring that backup (see §4.6), not the
  event log.
- Full audit trail — every change is timestamped and sourced
- Time-travel queries — "what was my balance on 1 Jan?"
- Import idempotency — per-account source-reference deduplication
- Future sync — replicate events to a server or mobile device

**Double-entry accounting** is the model: a transaction is a set of postings whose
weights should sum to zero per commodity, consistent with ledger/beancount semantics.
Balance is *derived and advisory*, not an admission requirement — see §4.4.

### 4.3 Account Model

Accounts are classified by `AccountType` (Asset, Liability, Equity, Income, Expense) — the canonical double-entry roots. The five variants are stable and unlikely to change; `#[non_exhaustive]` covers rare future additions.

**Hierarchy via `parent_id`:**

Accounts form an arbitrary-depth tree through an optional `parent_id: Option<AccountId>`. A root account (`parent_id = None`) is the authority for its `AccountType`; child accounts inherit their root's type when a path is materialised by `account create`, which derives the type from the root segment and applies it to every segment it creates. `Service::create` checks the requested type against the parent's and rejects a contradiction, so both entry points agree. The hierarchy supports:

- Institution grouping: `Assets > Bank > Savings, Checking`
- Virtual sub-accounts: `Assets > Bank > Offset > Mine, Partner, Shared`
- Rollups: summing a subtree gives the parent balance; virtual sub-accounts of a joint account should always sum to the real account's bank-statement balance
- Beancount/ledger export: the colon-separated path is derived by walking the ancestor chain

No two sibling accounts share a name (`idx_accounts_sibling_unique`, a `UNIQUE` index on `(parent_id, name)` with the parent folded through `COALESCE` so root accounts — whose `parent_id` is `NULL` — are compared too). This is what makes a colon-separated path resolve to at most one account during import (see §5.2). An archived account still owns its name: renaming or reusing it requires archiving or renaming that account first.

An account carries two optional business dates, `opened_on` and `closed_on`. Neither is `archived_at`, which controls visibility in active lists and says nothing about when an account existed: an account closed years ago still belongs in reports covering the years it was open. Archiving takes nothing out of net worth: `report net-worth` counts an archived account and lists it, marked as archived, while it holds something. It takes nothing out of a parent's figures either: the sidebar roll-up, the account dashboard and the register count archived sub-accounts wherever they include sub-accounts, and the archived account itself stays out of the sidebar. Setting an opening date warns when the account itself holds earlier postings, with their number and the earliest date. A transaction dated outside a declared life warns and is written — a date outside an account's bounds is more often a wrong declaration than a wrong transaction, and refusing the posting would lose data to fix metadata. A closed account may not have an open descendant, and an archived account may not have an unarchived one — the two guards read the column they are named for, so archiving a subtree says nothing about whether it is closed. `close` and `archive` reject by default, naming the descendants that block them, and cascade on request.

**Balances derive from postings.** Every account's balance is the sum of its postings, whether it holds cash, a house or a loan to a friend. A recorded valuation posts the gap between the stated value and the posting balance as of the valuation date against a counterpart account. A valuation dated before an existing later one saves and warns that the later one's posted change did not account for it. A valuation in a commodity the account holds alongside another warns that net worth counts both. Valuation and depreciation require an asset account. Acquisition details (date, cost and depreciation policy) are optional data on an asset account. Depreciation reads them and fails without them. A cost carries the currency it was paid in, whatever the account's default commodity, and depreciation and book value are in the cost's currency. Depreciation recorded in another currency is left out of the book value, with a warning that states it. Labels such as `receivable` or `offset` are tags on the account.

An import profile carries a name, an importer identifier and a config blob. It holds no account reference.

**Cross-cutting labels via an entity-based tag model:**

The primary hierarchy can only express one grouping at a time. Cross-cutting concerns — ownership (mine / partner / shared), institution grouping across types, liquidity flags — are expressed as tag references on accounts.

Tags are first-class entities stored in a `tags` table with `id`, `name`, `parent_id` (self-referential for tag hierarchy), and `description`. `Account` holds `tag_ids: Vec<TagId>` — stable opaque references that survive renames. Human-readable paths are derived on demand via `TagForest::path_of(id) -> Option<TagPath>`: a `TagPath` is an ordered sequence of non-empty segments (`["institution", "commbank"]`) that serialises as a colon-joined string (`institution:commbank`).

Across the API every tag is a `TagInfo { id, path }`: reads fill `path` from the forest, and writes read only `id`, so a rename never invalidates what a client holds.

The `account_tags` join table links accounts to their tags in the database.

Example tag paths: `institution:commbank`, `owner:mine`, `owner:shared`, `liquid`.

**Expense categorisation is the account hierarchy:**

Fine-grained expense categories (`Expenses:Food:Restaurants`, `Expenses:Health:Gym`, etc.) are represented as `Expense`-type accounts in the account tree, exactly as in ledger/beancount. There is no separate envelope or category entity. A `Budget` (see §7) is the mechanism for attaching allocation targets and period rules to any account; multiple budgets can exist per account (e.g., per-person sub-budgets on a shared expense account).

Cross-cutting expense views are handled via tags on postings and accounts, enabling queries like "all food spend regardless of context" or "all spending tagged `person:me`" — without duplicating the account hierarchy.

### 4.4 Transaction Model

A `Transaction` carries a canonical `date` (the sort key) and one narrative
field, `description`: the raw imported narration, usually the only text a bank
export provides. It is never edited after creation and is part of the
deduplication key, so importers can recognise a transaction they have already
seen.

**Everything else annotating a transaction is metadata.** `metadata: Metadata`
holds an ordered list of typed key-value entries, and `Posting` carries the
same field for leg-level annotation. Secondary dates a source supplies
(posted, value, settlement), a cleaned counterparty, a user's note — each is an
ordinary key, none holds a privileged position, and repeated keys are permitted
with insertion order as display order. Every key is registered globally against
one of seven value types (`text`, `number`, `boolean`, `date`, `timestamp`,
`amount`, `account`); a value that will not coerce to its key's type is stored
as text and flagged rather than rejected.

The line between a field and a key is what business logic reads: `date`,
`description`, `reconciliation`, `Posting::amount`, `price` and `cost` stay structural
because they carry invariants or drive computation. Beancount draws the same
line — `cost` and `price` are syntax, metadata is the escape hatch.

**Reconciliation is the only status axis.** `enum Reconciliation { Unreconciled, Flagged, Reconciled }`.
Finalisation is structural (a derived balance), and voiding is a reversal link.
`Flagged` is an attention marker.

**Balance is derived, never stored.** `balanced()` sums posting weights to
zero per commodity after resolving an elided leg. It is false when there are no
concrete legs, when the residual is non-zero for any commodity, when two or
more legs are elided, or when a commodity's running total overflows
`Decimal`'s range.

That derivation extends to *account balances*, not only `balanced()`. An elided
leg absorbs its transaction's residual — the negation of its sibling legs' sum —
and it stays correct when a sibling changes. Database reads resolve it
in-stream (`bc-core`'s `legs` module). Callers that hold whole transactions
(search, report, api, import) use the same arithmetic in `residual`
(`residual_of`, `residual_of_postings`). Nothing is stored.

The residual is a **per-commodity vector**: with concrete legs in several
commodities, each commodity's residual is contributed independently and no
rate is ever consulted (FX conversion is #233). `balanced()` is unchanged and
still reports false when more than one commodity remains, so a
multi-commodity residual is flagged while still counting toward balances —
warn, don't block.

**Stale edits are refused.** `edit_if_unchanged` carries the base the editor
loaded; if the stored transaction has moved on, the save fails with a
conflict and the draft stays on screen. Stale-base refusals are the only
blocking checks outside unrepresentable states; `transaction apply` applies
the same rule per transaction.

**A leg is weighed, not just summed.** `Posting::price` (`@`/`@@`) and
`Posting::cost` (`{}`/`{{}}`) are each a `Quote`, kept in the form the source
stated — per unit or total — because neither converts to the other exactly.
For balancing and the residual a leg contributes its *weight*
(`Posting::weight`): at cost if a cost is set, else at price if a price is
set, else the amount itself, exactly Beancount's rule. So
`4.00 USD @@ 6.37 AUD` against `-6.37 AUD` balances, and `-2 ETH @ 300 AUD`
funds an elided gains leg in AUD. Account balances still move by the amount:
the ETH account holds ETH. A quote in the leg's own commodity is weighed as
written and warned about (`Warning::QuoteInOwnCommodity`). A cost is stored on
the leg and weighed; nothing reads it back as inventory — lot booking is its
own feature.

Two or more elided legs cannot be written through the app — validation rejects
that shape (see **Storing is permissive** below). The balance engine still
handles it defensively, for a database hand-edited outside the app: such a
transaction has a residual that is real but not attributable to any single leg,
so it contributes to no balance at all. That is what `Residual::Ambiguous` and
`PostingAmount::Ambiguous` represent — a state the reader tolerates, not one
the writer can produce.

**Amount elision.** `Posting.amount: Option<Amount>` — `None` marks the leg that
absorbs the residual, exactly as in ledger and beancount. At most one leg per
transaction may be elided.

**Storing is permissive.** Validation rejects only structurally impossible
transactions: an empty posting list, two or more elided legs (the residual is
ambiguous), or a lone posting that is itself elided (no amount at all anywhere).
Everything else persists — including a fully-concrete unbalanced transaction.

This matters because a one-sided CSV import is the normal case, not an error: a
row saying `Assets:Bank:Checking -$50` with no counter-leg *must* persist so the
account balance moves and the UI can surface it for categorisation. Unbalanced
transactions therefore still count toward balances; `balanced()` is a quality
flag that gates *reconciliation* only, never creation. Creating or editing one
transaction warns with what its legs leave over per commodity
(`Warning::Unbalanced`); an import does not. See §5.2 for how
importers produce these and §4.5 for how views filter them.

A transaction with some legs persisted and others still pending — an account
one of its document legs names does not exist yet — is a normal intermediate
state, not a defect. The elided leg is usually what makes this safe to leave
alone: it keeps its `amount` as `None`, so a later import pass can attach the
pending leg to the same transaction without rewriting anything already stored
(see §5.3). The exception is a row where the elided leg is the *only* one that
resolved; keeping it elided would discard the document's sole statement of
value, so the residual is materialised onto it, and a later pass leaves that
amount as it found it (#350).

Editing a transaction fully replaces its posting set, and import provenance
survives that replace: a modified leg keeps its source reference, and a deleted
leg leaves a tombstoned one (see §5.3), so a re-import neither duplicates the
legs that remain nor resurrects the ones that are gone.

A **reversal** is derived data. `transactions.reverses` links it to its
original, and `refresh_reversals` rebuilds its date, tags, metadata and
postings (negated amounts, everything else copied) on every write to the
original. Only its description and reconciliation belong to the user. Every
other write to a reversal is refused, naming the original, and a reversal
can be neither reversed nor merged. Deleting an original deletes its
reversals, and the delete reports how many.

**Tags** apply at both transaction and posting level. A transaction's tags flow
*down* to every posting — never the reverse — so `effective_tag_ids` for a
posting is the union of its own tags and its transaction's. This union is
computed, not materialised.

### 4.5 Query & Filtering (global filter)

One query, written in the `bc-query` language, filters every view app-wide.
A query is a boolean expression over terms. Terms name a built-in field
(`description:`, `account:`, `tag:`, `status:`, `date:`, `amount:`,
`commodity:`, `any:(…)`) or a typed metadata key (`@payee:coffee`). Adjacent
terms combine with AND; `or`, `-` and parentheses do the rest. A bare word
searches the description. Every view recomputes against the query.

The command palette edits the query as text, with highlighting, autocomplete
and a hint line. Inside a text key's value, autocomplete offers the values
that key already holds. Each top-level conjunct is one chip. A palette commit
ANDs onto the stored query; one opened from a chip replaces that conjunct in
place, and one opened from "edit query" replaces the whole query.

**The query and window live in the URL.** `?q=<query>&period=<granularity>&start=<YYYY-MM-DD>`
is the only store of the palette query and the accounts display window;
`period` and `start` are absent for all time. Internal links carry the whole
query string, so both follow the user across pages. A palette commit, a chip
removal, a granularity change and the restore toast's **Clear** push a history
entry. ◀/▶, jump to latest and the out-of-period "View" action replace it, so
back undoes edits and skips browsing. A hand-edited URL is rewritten to
canonical form in place: an unknown or half-specified window reads as all time,
and `start` snaps to its period.

**A cold start replays the last location.** The shell mirrors every location to
`localStorage` (`bc.last_location`, written by `web/src/lib/shell/Shell.svelte`).
When a tab's first load lands at bare `/`, it replaces that entry with the
saved location. A restored query or window raises an Info toast with
**Clear**; a reload, a link or back/forward restores silently. `localStorage`
is shared across tabs, so a `sessionStorage` mark (`bc.tab_seen`) tells a reload
from a first load. The debug `/__test` routes are never mirrored or replayed.

**The query never prunes.** `Service::search` returns whole transactions
annotated with which legs matched (`MatchedTransaction { transaction, matched_postings }`),
so a consumer decides its own presentation rather than receiving a
pre-truncated, possibly unbalanced transaction.

**The matcher evaluates the expression once per leg.** A leg that satisfies it
is a matching leg, and a transaction matches when it has one.

- Transaction-level fields (`date`, description text, `status`) hold on every
  leg or on none.
- `account:` and `amount:` test the leg itself.
- A `tag:` or `@key` term holds on a leg when the leg or its transaction carries
  the value.
- `any:(X)` holds on every leg of a transaction in which some leg satisfies X.
- An elided leg compares through its residual, the amount that balances the
  other legs.
- `-` negates on the leg, so `-account:Bank` matches the other legs of a
  transaction that touches the bank.

**SQL is a candidate filter; Rust is the source of truth.** The generated SQL
produces a deliberate superset; exact matching happens in Rust, in the query
engine's `Matcher`. This is what preserves commodity integrity. Comparing
magnitudes in SQL would let `amount:>=USD50` match a BTC amount, so amounts are
never finally compared in SQL anywhere, including the budget actuals path.

A `status:balanced` or `status:unbalanced` term has no SQL form at all, since
amounts are TEXT. A query using one hydrates every candidate and asks
`Transaction::balanced()`, the same verdict the API DTO carries for the row's
unbalanced pill.

Consumers interpret the shared filter through their own lens:

| View | Interpretation |
| ------------- | -------------------------------------------------------------------------- |
| Register | The sidebar account is one more per-leg conjunct: a row belongs when one scope leg satisfies the query. The stats tiles and the sparkline use the same rule. The register sends its display window only when the query has no `date` term anywhere; a top-level `date` term sets the stats and sparkline span. ⇥ moves the window to the period holding the newest posting that matches the account, rollup and query, keeping the granularity; it is disabled while the query has a `date` term. Non-matching legs are dimmed, never dropped |
| Balances | The register's rule: a transaction counts when one of the viewed account's legs satisfies the query, and the figure sums that account's own legs across them. A muted unfiltered figure is shown alongside for context |
| Sparklines | The same rule, bucketed. Top-level `date` terms set the span and drive bucket granularity; when every `date` term is nested, the span is all time |
| Budgets | Actuals-only lens: the filter narrows what counts toward actuals; targets never change and no budget is pruned. **Top-level `date` and balance-`status` conjuncts are stripped** — the period navigator is the sole driver, since a filter range does not align with budget period grids, and actuals assume double entry, which an unbalanced transaction violates. Such terms nested inside `or`, `-` or `any:` still apply |

### 4.6 Backup & Restore (`bc-core`)

Snapshots are taken via SQLite `VACUUM INTO` to a temp file, then atomically renamed into place — a backup is a standalone file with no `-wal`/`-shm` sidecars.

**Pools.** Each database carries a ledger ID, a `ledger_…` TypeID stored under the `ledger-id` key in `meta` and minted on first open. Managed backups live in `{dir}/{ledger-id}/` as `{stamp}.{kind}.sqlite`; listing, rotation and restore candidates come only from the open database's pool, so ledgers sharing a backup directory never see or prune each other's backups. A moved or renamed file keeps its ID and its pool. A restore keeps the open database's ID whatever the candidate carries, so restoring any backup, legacy or foreign, keeps the database in this ledger's pool. Files of the form `{stamp}.{kind}.sqlite` directly in `{dir}` are unattributed: nothing lists, rotates or deletes them, and moving one into a ledger's pool directory adopts it.

**Kinds** (encoded in the filename suffix):

| Kind | Trigger |
| --------------- | -------------------------------------------------------------------------------------- |
| `manual` | User-initiated, from the CLI or the GUI Settings panel |
| `pre-migration` | Automatic, taken before applying schema migrations when `auto-pre-migration` is enabled and the database file already existed and was non-empty |
| `pre-restore` | Automatic safety snapshot taken just before a restore swap; the snapshot step skips rotation so it can never prune a `pre-restore` backup being restored, and the next ordinary backup reconciles the count |
| `pre-import` | Automatic when `auto-pre-import` is enabled. An `import run` or `sync` sweep takes one before its first write — once per sweep, not once per profile, and not at all when nothing parses. A `transaction apply` takes one before it writes, and none when its plan writes nothing |
| `pre-discard` | Automatic, taken before an `import discard` run when `auto-pre-discard` is enabled |

**Retention** is configured in the `[backup]` section (`dir`, `retain-count` default 5, `retain-days` unset, `auto-pre-migration` default true, `auto-pre-import` default true, `auto-pre-discard` default true). Each automatic kind (`pre-migration`, `pre-import`, `pre-discard`, `pre-restore`) is rotated against its own backups under a conservative union: a backup is kept if it is among the `retain-count` newest of its kind **or** newer than `retain-days`; it is pruned only if it satisfies neither. A burst of imports therefore cannot evict a `pre-migration` snapshot. `manual` backups are never pruned; only an explicit delete removes one. When both limits are unset, nothing is pruned. On disk, `retain-count = 0` is the sentinel for "unlimited" (an absent key falls back to the default of 5).

**Delete and rekey.** `backup delete <file-name>` (and the GUI's per-row delete) removes one backup from the open ledger's pool; it accepts only a bare `{stamp}.{kind}.sqlite` name, so nothing outside the pool is reachable. `backup list` shows the pool. A hand-made copy of a database file carries its source's ledger ID and shares its pool; run `backup rekey` on the copy to give it a fresh ID. Rekey refuses while another process holds the database, and moves no files.

**Restore** validates the candidate first (copy to a temp directory, refuse a file that does not already hold a ledger, then open it, which runs migrations), then takes a `pre-restore` safety snapshot, then swaps the candidate in. The CLI closes its pool and swaps in-process. The web UI has the server write a restore-marker beside the database and exit, and whichever process opens the database next, server or CLI, takes the snapshot and applies the swap before any connection is opened. A CLI command refuses while a server that has yet to exit still holds the database. A swap that fails is cancelled, never retried, because a retry would replace edits made since. The swap copies the candidate to a temp file, refuses it if the file no longer holds a ledger, stamps the open database's ledger ID into it, clears stale `-wal`/`-shm` sidecars left by the replaced database and installs the copy by atomic rename, so an interrupted restore leaves the live database untouched rather than corrupted. Both copies include what the candidate committed to a `-wal` beside it, which is where a ledger file keeps its latest changes while it is open and after a CLI command exits. The copy only reads the candidate's files, and reads them twice: a pair that did not change between the readings is a state SQLite can recover from, and a candidate that keeps changing is refused. A `-wal` beside a file outside WAL mode, such as a backup copied over an old ledger, belongs to another database and is ignored.

**Locks.** A process that has the old file open would go on writing to it after a swap, and those writes would be lost. So a swap needs the database to itself, which two lock files beside it enforce:

| Lock file | Held shared by | Held exclusively by |
| ---------------- | ----------------------------------------- | ------------------------------------------------------------------------ |
| `<db>.lock` | nobody | the server for its lifetime, `backup rekey`, and a swap |
| `<db>.open-lock` | a CLI command, from before it opens the database until it exits | a swap, and a server while it writes the restore-marker |

A swap takes `<db>.lock` first and `<db>.open-lock` second, and holds both from before the `pre-restore` snapshot until the new file is in place. The snapshot therefore holds every write the swap replaces. A CLI command that restores closes its pool and releases its share before it asks for the exclusive lock, so no lock is ever upgraded. A command that finds a restore-marker releases its share, takes both locks, applies the swap and starts over.

A restore waits two seconds for running commands. Then it is refused, with no marker written and no snapshot taken, and the user restores again once the command has finished. A server that finds a restore-marker while a command still has the database open cancels the restore, like any other swap that fails. A command that starts during a swap waits up to 30 seconds for it. The kernel releases the locks of a killed process, and the lock files are never deleted.

In a read-only directory with no `<db>.open-lock`, a command runs without the lock, because a swap has to write to the same directory.

### 4.7 Configuration (`bc-config`)

**Configuration** layers built-in defaults, `~/.config/borrow-checker/config.toml`,
`./borrow-checker.toml` and `BC_*` environment variables, in rising priority.
Keys are kebab-case (`display-commodity`, `[db] path`, `[backup] retain-count`);
snake_case is accepted, and one file spelling a key both ways is an error. An
environment variable puts `__` between a table and its key: `BC_DB__PATH`,
`BC_BACKUP__RETAIN_COUNT`; the single-underscore `BC_BACKUP_DIR` is an error
naming its replacement. A list is one string in the environment.
`BC_SERVER__ALLOWED_HOSTS` is comma-separated. `BC_PLUGINS__DIRS` is separated
as `PATH` is, by `:`, or by `;` on Windows, because a comma can be part of a
directory name: `BC_PLUGINS__DIRS=/opt/bc/plugins:/srv/bc/plugins`. It replaces
the list from the files, empty entries are dropped, and an empty value leaves
the list empty. A `[plugins] dirs` string in a file splits the same way.
`BC_SERVER` and `BC_TOKEN` set `[remote] url` and
`[remote] token`, and never touch the `[server]` table. A `[remote] token` in a
file is sent only to the origin of the `[remote] url` in the same file, while
`BC_TOKEN` goes to whichever server is chosen. A token prints as
`[redacted]`, and a syntax error names its line without quoting it. A relative
path in a file resolves against the
directory of that file's canonical path, so a symlinked user config anchors
paths beside its target; a relative path from the environment or `--db-path`
resolves against the working directory. A config that fails to load stops the
app and the CLI instead of falling back to defaults.

`[server.auth]` makes the server sign people in through an OIDC provider. Its
five keys (`issuer`, `client-id`, `client-secret-file`, `public-url` and
`group`) are required together, and it excludes `[server] token`. The server
then keeps users, browser sessions and tokens in the *auth file*, a SQLite
database at `<db file name>.auth` beside the ledger, readable by its owner
alone. It holds secrets only as SHA-256 hashes. It is separate from the ledger
so that a ledger backup does not contain it, and a restore cannot bring back a
revoked token. Losing it signs everybody out. The `/auth/` routes that sign
people in and manage tokens need the caller's identity, so they are not commands
of the `bc-api` registry. Their bodies are `bc-api` types. The login of another
computer waits in memory until a person approves it and the computer collects its
token. See `docs/deploy/server.md`.

______________________________________________________________________

## 5. Format Compatibility

### 5.1 Built-in Formats

| Format | v1 | Later |
| ------------------ | -------------- | ----- |
| Ledger | ✅ read | — |
| Beancount | ✅ read + write | — |
| CSV (configurable) | ✅ import | — |
| OFX/QFX | ✅ import | — |
| QIF | — | ✅ |
| CAMT.053 | — | ✅ |
| JSON/YAML (native) | — | ✅ |

Formats are importer plugins under `plugins/`, built against `bc-sdk`. Post-v1 formats follow the same path.

### 5.2 Importer Trait

```rust
pub trait Importer {
    fn name(&self) -> &str;
    fn import(&self, config: &ImportConfig) -> Result<ImportOutput, ImportError>;
    fn validate(&self, config: &ImportConfig) -> Result<(), ImportError>;
    fn source_location(&self, config: &ImportConfig) -> Result<StatementLocation, ImportError>;
}
```

`validate` checks a config for internal coherence without touching the filesystem, so an incoherent profile can be rejected without running an import. It runs before every `import`, and may also be called on its own. It has **no default body**: an importer with no rules yet returns `Ok(())` explicitly, so that a delegating wrapper which forgets to forward it fails to compile instead of silently accepting everything.

`source_location` names the directory a profile's statements live in, relative to the documents root, and the file names read there: one exact name, or a pattern with a single `*`. The CSV importer answers from `source_dir` and `source_glob`, the others from `source_file`. It reads no files. An upload is stored where it points (see §5.3). The host and the CSV importer match a pattern with the same function, `bc_sdk::glob::matches`.

The importer is a **pure parsing concern** — it converts bytes to an ordered list of `Directive` values: a transaction (`RawTransaction`), an `open` or a `close`, in source order, each with its own optional `SourceLocation`. Accounts live **on the postings**: each `RawTransaction` carries one or more `RawPosting` legs, and every leg names its own account **path** (e.g. `Assets:Bank:Checking`). Multi-account formats (Ledger, Beancount) name each leg's account directly; row-oriented formats (CSV, OFX) take every leg's account path from the importer's own config blob rather than from the file — one leg per row by default, though a CSV profile may configure further legs (a fee, the other side of a trade) that the same row also feeds. A leg's `amount` is optional — `None` marks an elided residual that balances the transaction. The optional `SourceLocation { display, uri }` each directive carries lets an importer name where a row or declaration came from (a file path and row number, an API response, …) for diagnostics; `display` is free-form and `uri` is an optional machine-addressable form.

Account **path → id** resolution happens later, in `bc-core` at persistence time, centralised in `AccountResolver`: it loads one snapshot of every account — archived included — per import run, then walks a path's segments down the parent/child tree. Matching is exact and case-sensitive, since Beancount capitalises its roots and Ledger permits spaces inside a segment; normalising would invent ambiguity rather than remove it. A path naming no account skips only that leg — never the rest of the row — and is never auto-created; the missing paths are collected into a deduplicated, sorted report so the user can create the accounts and re-run (see §5.3 for how a later run completes what an earlier one skipped).

**Declarations.** An `open` (date, account path, commodity codes) or a `close` (date, account path) states a fact about an account. `run_with` applies the declarations before it resolves tags or posting legs, so a leg into an account opened in the same file resolves in the same run, and the stored `opened_on` and `closed_on` are in place when the posting checks run. An `open` naming a missing account creates it, with its ancestors as groups. On an existing account it fills each empty field (`opened_on`, the commodity list) and leaves a stored value alone: a differing value raises `Warning::DeclarationConflict` naming the field, and a stored list that holds the same commodities in another order is no conflict. An `open` with no commodities says nothing about the stored list. A `close` of a missing account is an unresolved path and never creates one. A `close` on an open account closes it with `Cascade::Reject`; a refusal from the account service (an open descendant, a date before `opened_on`) becomes `Warning::DeclarationNotApplied` and the account stays open. A commodity code that does not resolve to exactly one commodity joins the unresolved commodities and the rest of the `open` still applies; declarations never create commodities. The declarations apply in date order, since a Beancount ledger is date-ordered whatever its layout. Within one date, opens apply before closes, and closes apply deepest path first, so a parent closing on its child's date is not blocked by that child. Ties keep source order. A second declaration for one path in a run is a diagnostic, and the first in that order applies. A dry run applies the same rules with its writes diverted, and reports the accounts it would create. The plan and the outcome also list, in application order, each `open` that creates its account or fills an empty `opened_on` and each `close` that closes an open account, with the declared date; a declaration that changes no date, conflicts or is refused is left out. Re-running an import writes nothing and warns about nothing, since every field compares equal.

**Source outcomes.** Beside its directives, `import` returns one `SourceOutcome` per source it read: parsed, with the number of directives it yielded, or failed, with the reason. An importer reading several sources, such as the CSV importer over every file its glob matches, reports a file it cannot read or parse as failed and carries on with the rest. An `ImportError` still fails the import as a whole. An importer that fails as a whole on any bad source may report each source as parsed, or none. The engine carries the outcomes onto the plan and the outcome. A failed source is a dry-run blocker, `unreadable_files`. A committing run still writes what parsed, since a re-run after fixing the file picks up its rows without duplicating the others, and the CLI exits 5.

A commodity code crossing the ABI is **final**. An importer applies its own aliases (Beancount's and CSV's `commodity_aliases`, resolved at the directive's date) before it emits a code, and the host resolves the code as given.

> **Importer factories.** `ImporterFactory` (in `bc-core`) pairs an importer's name with a constructor. `ImporterRegistry` holds the factories, and `create_for_name` returns a fresh importer by name.

### 5.3 Import Profiles

Import profiles live in `bc-core` and name a reusable importer plus its config:

```rust
struct ImportProfile {
    id: ProfileId,                   // newtype wrapper around TypeId (see ID convention below)
    name: String,                    // e.g. "Bank Savings"
    importer: String,                // e.g. "commbank-au"
    config: ImportConfig,            // column mappings, date formats, target account, etc.
    created_at: Timestamp,
}
```

Account binding is **not** a profile concern: it lives on each `RawPosting`
(see §5.2). A single-account profile's target account is carried inside its
opaque `config` blob and stamped onto the emitted leg.

**ID convention:** All ID types (`ProfileId`, `AccountId`, `TransactionId`, etc.) are newtype wrappers around a typed prefixed ID from the [`mti`](https://crates.io/crates/mti) crate. This produces human-readable, type-safe IDs like `profile_01h455vb4pex5vsknk084sn02q` — the prefix makes the type visible in logs and debug output, and the Rust newtype ensures IDs are never confused with each other at compile time. All ID types are defined in `bc-models`.

**Uploads.** `AppState::store_upload` puts a statement where the profile's importer says it reads (`source_location`, §5.2), so the next run of the profile picks it up. A run is never told which file to read. A name the importer would not read is refused. The profile's directory is created if it is missing. The write goes through a directory handle confined to the documents root, so neither `..`, an absolute path nor a symlink leads out. The bytes go to a file in a staging directory beside the target, `.bc-upload-*`, which no importer looks into. A hard link then gives the finished file its name, and fails if the name exists. The same content under the same name succeeds without a write. Other content under it is a `Conflict`, and so is a name that differs from an existing one only in case or Unicode form: the engine counts equal rows in two files as separate rows, unless the profile sets `files_overlap` (see below). Only `remove_statement` deletes one.

**Overlapping exports.** Some banks only export the full history, so each new file repeats the last one. A CSV profile with `files_overlap = true` counts a row that several files hold as often as it occurs in the file that repeats it most. The importer merges the files before the host allocates occurrences, so the rows an earlier run stored keep their slots and only the new ones import. A file may add backdated rows or omit a row an older file held. The omitted row stays in the ledger. Each file must list every row of the days it covers: two equal purchases on a day split between files would count as one.

**Upload previews.** `preview_upload` takes statements inline as base64. It applies the same name and conflict checks as an upload, then dry-runs the profile. The importer sees a private temporary copy of the profile's directory, with the accepted statements added, in place of the real one. Equal rows in two files and printed balances therefore come out as they would after the upload. An importer that reads one file also sees the files beside it and the directories below, so includes resolve. A missing directory counts as empty. Nothing under the documents root or in the ledger changes.

**Removing a statement.** `list_statements` names the files a profile reads, and `remove_statement` deletes one, uploaded or not. A batch does not record its files, so the command asks the ledger instead. It dry-runs the profile with the file and without it. Every source reference that the profile's batches wrote, or that the run with the file recognises, has to be recognised in the run without it. Otherwise the ledger may hold postings that no other file accounts for, and the removal is a `Conflict`. Editing the profile, or renaming an account it names, leaves references that no run recognises, so its files stay until the change is undone or the batches are discarded. Every profile that reads the file is checked, since another one may have imported it. A file that does not parse, one whose rows other files repeat, and one whose batch was discarded are all removable when nothing else is unaccounted for. When a profile does not parse at all, the file is removable only if the profile has no imported postings and no batch of the same importer has lost its profile. The ledger does not change.

Multiple profiles can reference the same importer with different configuration. All CLI and web import operations work on profiles, not raw importers.

> **Deduplication:** Import idempotency is provided by per-**posting** source
> references (`transaction_sources`), not per-transaction. Every persisted leg
> carries a `posting_id` and a `SourceRef` scoped to its owning account,
> fingerprinted on `(date, narration, amount, reference)` with an occurrence
> ordinal — allocated per `(account, fingerprint)` — to disambiguate
> legitimately-identical rows; the `UNIQUE(account_id, fingerprint, occurrence)`
> key makes re-importing the same document a no-op. An elided leg fingerprints
> an *absent* amount (the value and commodity components render empty) rather
> than its resolved residual, because the residual is derived and would change
> if a sibling leg later changed — fingerprinting a computed value would make
> the dedup key itself unstable.
>
> The key identifies the statement *row*, not its content. It takes only what
> distinguishes one row from another on a statement — date, narration, amount,
> reference — and leaves out everything a document may also state about the
> leg: price, cost basis, metadata, tags. A source is treated as immutable
> institution data that later exports repeat; corrections belong in the app,
> where an edited posting keeps its reference and is recognised on the next
> re-import. A source whose content changed between imports is therefore not
> an amendment: a row whose identity is unchanged dedups and keeps the stored
> posting as the user left it, and a row whose identity changed is a new row.
> Loosening the key per profile (#272) fits this reading; tightening it would
> only turn recognised rows into duplicates.
>
> A transaction's legs can therefore arrive across several import runs: one
> pass books the legs whose accounts already exist, and a later pass — after
> the missing accounts are created — attaches the rest to the same
> transaction rather than creating a duplicate. Before attaching, the run
> corroborates the candidate: every posting already on it must be explained by
> a leg of the document transaction being imported, and how it is explained
> turns on whether it carries provenance. A posting an import wrote is
> explained **by its reference** — the leg matching the `(account, fingerprint, occurrence)` the reference recorded. Every component comes from the
> reference rather than the posting, so an edit that corrects an amount or
> recategorises the leg moves the posting but never its reference, and the
> document's remaining legs can still arrive. A posting carrying no provenance
> is one the user wrote, in all likelihood the very leg an earlier pass could
> not resolve; it is explained **by adoption** — an unresolved leg on its
> account holding the same amount — and provenance is then recorded against
> that posting instead of a duplicate being inserted. A candidate with a
> posting explained neither way belongs to some other document: it is left
> alone and reported as a warning rather than risk grafting a leg onto the
> wrong transaction. Matching on references rather than on current amounts is
> also what keeps corroboration independent of the derived residual.
> Per-profile loosened fingerprints and transfer-leg merging remain deferred
> (see #266).
>
> Which of these two explanations applied is recorded on the reference itself,
> as `owns_posting`: true for a posting the import wrote, false for one it
> adopted. The column exists for discard (see below) — undoing a run must
> delete the postings it created but only detach its references from postings
> it merely adopted, and current-state matching alone cannot tell the two
> apart once the run is history.
>
> A source reference outlives the posting it names. Deleting a leg clears the
> reference's `posting_id` rather than deleting the reference, leaving a
> tombstone: a `NULL` `posting_id` records a leg the source document contained
> and the user has since removed. The tombstone still occupies its
> `(account_id, fingerprint, occurrence)` slot, so re-importing the same
> document does **not** recreate a leg the user deliberately deleted, and it
> keeps its original `account_id` even where an edit recategorised the posting
> — the reference describes the source document, not the edited state.
> `SourceService::detach` remains the explicit "forget this provenance"
> action, and does delete the row. The one case where a tombstone does not
> outlive the deletion that created it: discarding the batch that wrote it (see
> below) deletes the tombstone along with every other reference the batch
> owns, freeing its slot — the run is undone, so nothing is left for a
> re-import to guard against.
>
> Deleting a whole transaction asks the same question one level up, and the
> user answers it. Keeping provenance (the default) turns each reference into
> an orphan: `transaction_id` moves to `deleted_transaction_id`, the slot stays
> claimed, and a re-import skips the row, including legs that newly resolve,
> since rebuilding them would resurrect part of what was rejected. Forgetting
> provenance lets the cascade take the references, and a re-import recreates
> the transaction. `import rejected` lists leg tombstones and orphan groups, and
> `import rejected release` deletes them: a leg singly, so the next import
> reattaches it, and an orphan group whole, so the next import recreates the
> transaction rather than a fragment of it. The import outcome reports
> rejected legs as `skipped_rejected`, apart from legs it could not persist.
>
> **Filling metadata.** A profile may start to map a column to a metadata key
> after its rows were imported. `import run --fill-metadata` then adds that key
> to the transactions and legs those rows made. It is opt-in, because it also
> brings back a key the user deleted. A fill only adds entries. A key the
> transaction or leg already holds is left alone whatever its value, and nothing
> besides metadata changes. Running it again adds nothing. The plan and the
> outcome count, for each key, the transactions that gain it and those left out,
> by reason. A transaction counts once for each key, its legs included, and as
> gaining the key when any part of it does. The run checks again as it writes
> each transaction, so a key added meanwhile is left alone. It skips, with a
> diagnostic, a row whose transaction was deleted or unmerged meanwhile.
>
> A fill finds its target through the source references, so an edited or
> recategorised leg is still found. A row that gains a leg in the same run is
> filled too. A deleted leg is skipped, and so is a row whose every leg was
> deleted. The reserved keys (see *Reserved keys*) are never filled. Otherwise a
> value is stored as a fresh import stores it: one that does not fit its key's
> type is flagged, and a key the row repeats keeps every value. A reconciled
> transaction is filled, stays reconciled, and is counted. A reversal follows its
> original.
>
> Identical rows differ only in their occurrence, which follows document order,
> and a bank may list them in another order next time. A key is therefore filled
> only when every identical row of the run states the same values for it, and the
> run lists at least as many of them as the ledger has stored. Otherwise it is
> skipped and counted as ambiguous. A row's own entries need one leg that meets
> this rule.
>
> On a merged transaction, the side that survived is filled and the absorbed
> side is skipped. Entries of the absorbed side would stay with the survivor
> after an unmerge, and a change to its posting would make `unmerge` refuse.
> After an unmerge, the next fill reaches it.
>
> Each fill appends the metadata events an edit would, and records the
> transaction before and after it in `import_batch_edits`. Discarding the batch
> removes an entry only when the event log shows that it is the one the fill
> added. The recorded state carries the position of the fill's last event, and
> the discard follows the entry from there. It keeps the entry when its value was
> changed or removed since, or its leg was removed, even if the user or a later
> fill added an equal one again. It also keeps it when a merge absorbed an equal
> entry, as a merge keeps one of the two, and when another key was renamed to its
> key. Other changes to the transaction do not matter. A transaction counts as a
> kept edit when an entry of the fill was kept or already gone, or when the
> transaction is gone. A fill does not block the discard of the import that
> created the transaction. It does block the discard of an earlier
> `transaction apply` that edited it.
>
> Each import run is recorded in `import_batches` — the profile (if any), the
> importer, `started_at`, `finished_at`, `discarded_at`, and counts of new
> transactions, attached postings, and the two causes a posting is skipped for
> — an account path naming no existing account, and anything else — held side
> by side rather than as a total plus a subset of it. `finished_at`
> and the counts are set together when the run completes; a run that aborted
> before then has neither, so it is never misread as one that completed and
> did nothing. `import discard <batch-id>` (`bc-cli`; see §8.1) undoes a run:
> every posting it created is deleted along with its references (a tombstone
> included, per above), a posting it only adopted is detached but kept, and
> any transaction left holding no postings is deleted too, taking along
> whatever other batches' references happened to be riding on it.
> Discard frees the batch's orphans, the references a whole-transaction
> delete kept, along with its tombstones. A surviving
> transaction's remaining legs are renumbered, since every other writer treats
> `postings.position` as contiguous from zero. Another batch's reference that
> merely adopted a deleted posting is reported separately from one swept away
> with its transaction: the first is left as a tombstone, keeping its slot,
> and only the second is gone. Every tag the run created (recorded in
> `import_batch_tags`, ancestors included) is deleted unless something else
> has since named it — a membership added by hand or by a later run, a budget
> filter, or a child tag that stays — in which case it is kept and counted
> separately. Declarations reverse the same way (recorded in
> `import_batch_accounts`): an account the run created, ancestors included, is
> deleted deepest first unless something still names it — a posting, a child
> account, a tag, a valuation, a budget, a source or a metadata value — or it
> has been edited since the run, in which case it is kept and counted
> separately. An edit is an account event beyond the count the batch recorded
> after its own last write to that account; a field the run filled on an
> existing account is cleared only while the stored value still equals the
> filled one, so a later edit survives, and a filled `closed_on` stays when the
> account's parent is closed. Edits reverse from `import_batch_edits`, which
> a round-trip apply and a metadata fill write (a fill reverses entry by entry,
> see *Filling metadata*): a transaction an apply edited is restored to its
> recorded state before, postings, posting IDs and reconciliation included,
> only while it still equals the recorded state after; one changed,
> reconciled or deleted since is kept as it is and counted separately, and
> the legs the run added to it lose their references but stay. A transaction
> the run deleted is re-inserted with its own IDs, and every reference its
> delete kept as an orphan reattaches. A reversal the run deleted is
> restored and then rebuilt from its original, so it matches the original as
> it now stands; one whose original is gone stays deleted. A discard that
> empties an original deletes its reversals. Discard
> means the run never happened, not that it is reverted — there is no
> undiscard. It is refused outright when a later, undiscarded batch owns a
> live leg on a transaction this batch owns a live leg on: removing this
> batch's leg would leave the later one describing money from nowhere. It is
> refused too when a later batch edited or deleted a transaction this batch
> created or edited, since only the later edit's record describes the
> transaction as it now stands. A later fill counts only against an apply
> that edited the same transaction. The error names the later batches, newest
> first, as the order to discard them in. A refused discard writes nothing
> and takes no snapshot. Otherwise it
> takes a `pre-discard` snapshot (`backup.auto-pre-discard`, see
> §4.6) before writing, and records one `ImportBatchDiscarded` event carrying
> the removal counts and that snapshot's path, or none when the policy took no
> snapshot. `discards()` reads both back for the batch history. Restoring that
> snapshot is the recovery path if a discard turns out to be a mistake.

### 5.4 Round Trip

A ledger slice can leave as text, be edited elsewhere (by hand or by an AI agent), and come back as one reversible change.

**Exporters.** A plugin that also exports implements `bc_sdk::Exporter` beside `Importer` and is built with `#[bc_sdk::importer(exporter)]`. `export(snapshot)` returns the files of its format, or `ExportError::Unspellable` listing every name the format cannot hold (an account, a tag, a commodity, a metadata key, a price or cost on an elided leg). The host's `RoundTripService::export` builds the snapshot from a transaction query: ids become paths, and metadata splits into the entries the export spells (the first per key, when the value fits its key's type) and the ones it omits. A **working** export holds the selected transactions under short handles and only the accounts and commodities they name. A handle is the shortest suffix of the transaction's id, at least four characters long, that no other transaction in the ledger shares at export time, so two exports never give one handle to two transactions. A later transaction can share an older handle. Apply is unaffected, because it resolves handles through that export's sidecar. It prints each leg amount at its commodity's number of decimals, and at more when the amount has more significant digits, whatever scale the source file gave it. Prices, costs and metadata keep their stored scale. An **archive** export holds every account, commodity and budget, the transactions under their full ids with posting ids as posting handles, and each account's month-end balances, every figure at its stored scale; the Beancount plugin lays it out as `main.bean` including `accounts.bean`, `budgets.bean` and one file per month. Beancount rejects an unbalanced transaction, so at archive level each one gains an elided leg on the synthetic account `Equity:BorrowChecker:Unbalanced`, marked `bc-synthetic: TRUE`, which the importer drops on the way back in. Beancount nests a tag with `/`, and its tag grammar holds no `:`, so the plugin maps the separator both ways: it writes the tag path `trip:2024` as `#trip/2024`, and reads `#trip/2024`, from an export or a plain Beancount file, as `trip:2024`. A tag whose name holds `/` has no spelling and fails the export by name.

**Reserved keys.** Metadata key `bc` and every key starting `bc-` belong to the round trip: `bc` is a handle, `bc-tags`, `bc-spread-from` and `bc-spread-until` carry a leg's tags and spread, and `bc-delete: TRUE` marks a transaction for removal. An export refuses a transaction that carries a reserved key as user metadata. The importer strips a reserved entry whose value reads as its key's type and leaves any other in the metadata, where apply refuses it by name. A transaction's flag maps to reconciliation (`*` reconciled, `!` flagged, `txn` unreconciled) only when the transaction or one of its legs carries a reserved key; a plain Beancount file imports as before.

**Sidecar and apply.** A working export writes a sidecar beside the file, `<export>.bc.json`, recording the ledger's id, the export's start time, the highest event `seq` committed before the export read anything, and every exported transaction under its handle. `transaction apply` parses the edited file and plans against the sidecar and the stored state without writing. Pre-flight refuses the whole file, listing every problem, for a parse failure, a name the ledger does not hold (apply creates no accounts, tags, commodities or keys), a price, a cost or a spread the ledger refuses, an unknown or repeated handle, a handled transaction whose date moved, or an account renamed or moved since export (an event above the sidecar's watermark, or stamped after its start time, which a restore to an older backup leaves as the only sign) whose subtree holds an account the exported transactions or the file's legs name, since a freed path may now name another account. An unregistered currency or an inverted spread is allowed on a figure the transaction was exported with, wherever the edit moves it. The file is read on its own, in a private temporary directory, so an `include` in it is a problem too. Each transaction then gets one action: a block equal to its snapshot is skipped, one without a handle is created, one marked `bc-delete` is deleted, and any other is an edit carrying back every field the file does not spell. The writer spells a line break inside a string as a space, so a description, text value or cost label that equals the stored one once its line breaks are flattened reads as unchanged and keeps the stored text. A statement leg (a posting with a live source reference) must survive in one of two ways. It can stay as it was, or it can become legs on its own account or that account's descendants, in the same commodity, whose stated amounts sum to it exactly. In the second case the first of those legs in file order keeps its posting ID and source reference, so a re-import of the statement adds nothing. A statement leg with a price or a cost may move whole to a descendant but not be divided, since a total price or cost has no one division, and no part may carry a price or a cost. A file leg that two statement legs could each have become is refused as ambiguous. A transaction whose statement leg goes any other way is refused, and so is one changed since export; the rest still apply. A reversal changed in the file is refused as well, since its original is the place to edit it; an unchanged one is skipped. Every edit and create lands flagged for review. `--no-flag` leaves an edited transaction in the state it had and creates a new one unreconciled. A second apply of the same file skips what the first one wrote: a transaction already equal to the file counts as applied when it is flagged or still in its exported state. The whole run is one `bc-apply` import batch, recording each edited or deleted transaction's state before and after, so `import discard` of that batch restores the edits that nobody has touched since and re-inserts the deleted transactions with their own ids and references (§5.3). Apply warns without blocking in two cases. A created transaction that repeats, by account, date and amount, a statement leg of an exported transaction the file no longer names reads as that transaction without its `bc:` line, and its money would count twice. A written leg's spread that ends before it starts leaves the leg out of every accrual.

**Writing the files.** The command layer returns the files as text and the client writes them. It refuses a path that would leave the output directory on any platform. `export` refuses to overwrite any file it would write, the working file and its sidecar or the archive's files, unless given `--force`. An archive narrowed by `--from`, `--until`, `--period` or `--query` holds only the selected transactions, so its balance assertions count those alone. Its `main.bean` opens with a comment saying so, and each month file repeats it above its `balance` lines.

______________________________________________________________________

## 6. Plugin System

### 6.1 Runtime

- **`bc-plugins`**: WASM host runtime using [wasmtime](https://wasmtime.dev/) directly, with the guest interface described in WIT and bound via `wit-bindgen`
- **`bc-sdk`**: Standalone crate published to crates.io. Plugin authors depend on this, compile to `wasm32-wasip2`, and distribute a single `.wasm` file.
- **Plugin discovery**: plugins load from `BORROW_CHECKER_PLUGIN_DIR`, then the directories in the `[plugins] dirs` config key, then `~/.local/share/borrow-checker/plugins/`.

### 6.2 ABI Versioning

The SDK uses a **single integer ABI version**, separate from semver. Only breaking changes increment it; additive changes use capability negotiation (plugins query at runtime whether a host function exists).

**Support window policy:** A new ABI version is announced at release N. The previous version is deprecated and dropped no earlier than release N+2 — giving plugin authors at least one full release cycle to migrate.

| BorrowChecker | Supported ABIs | Notes |
| ------------- | -------------- | ------------------------- |
| 0.x | `[1]` | Initial release |
| 1.x | `[1, 2]` | v1 deprecated, v2 active |
| 2.x | `[2, 3]` | v1 dropped, v2 deprecated |

During the grace period the host loads deprecated-ABI plugins via a compatibility shim and warns the user, with a link to the migration guide, when it loads them. `serve` loads its plugins before it listens. Any other command loads them when it first needs one, so a command that uses no plugin says nothing about them.

**Before the first public release** this policy is not yet in force. ABI 0 is pre-public and may change; ABI 1 will be the first stable ABI, and the table above begins there. There are no plugins outside this repository, so the WIT world may gain or change exported functions without incrementing `SDK_ABI`; the mitigation is simply that all first-party plugins are rebuilt in the same change. Note the consequence: a stale `.wasm` fails to instantiate and is skipped at load with a generic probe error rather than the ABI-mismatch diagnostic, because the host must instantiate a component before it can call `sdk_abi()`. Once the app is public, every such change requires a real ABI bump and the support window above.

### 6.3 Plugin Phases

**Phase 1 — Importers (Milestone 6, critical)**

Plugins implement the `Importer` trait. Registered by name; referenced in import profiles.

**Phase 2 — Transaction Processors (Milestone 8)**

A general-purpose pipeline that runs after import, before committing events. Each processor receives a `PendingTransaction` plus read-only context (account history, FX rates, user prefs) and returns a modified transaction or a review flag.

```rust
fn process(tx: PendingTransaction, ctx: &TransactionContext) -> ProcessorResult
```

Example processors: merchant normalisation, auto-categorisation, auto-split, FX enrichment, tax flagging, recurring detection, anomaly flagging, account auto-assignment. Processors declare a priority; pipeline order is deterministic and configurable.

**Phase 3 — Report Generators (Milestone 9)**

A report plugin implements the `Reporter` trait of `bc_sdk::report`, marked `#[bc_sdk::reporter]`. It targets the `report` world in `crates/bc-sdk/wit/report.wit`. Importers target the `borrow-checker` world, which has no `ledger` import, so an importer cannot read the ledger. A component implements one of the two worlds, and two loaded plugins never share a name, whatever their kinds. `plugin install` replaces an installed plugin of the same name and kind, and refuses to replace one of the other kind.

```wit
world report {
    import logger;
    import ledger;
    export reporter;
}
```

- **`reporter`**: `validate` checks a config without reading the ledger. `describe` returns a title, a description and the parameters a run takes. `run` returns the document. A parameter is a text, date, range, account, tag, boolean or choice. The host checks every value against the description before it calls `run`.
- **`ledger`** only reads: `transactions` matching a query (see §4.5), `accounts`, `balances` of an account on a list of dates, `tags` and `settings`. The settings include today's date on the ledger's machine. The plugin gets no files and no network.
- **The document** is a title, sections and warnings. A section holds blocks of five kinds: `stats`, `table`, `chart`, `transactions` and `note`. A block holds data, never markup: amounts, dates, accounts and tags are typed, and each frontend formats them. The plugin names transactions by ID, and the host replaces each ID with the whole transaction. The host refuses a document that breaks a rule, such as an unknown ID or a row with a missing cell.

| Limit | Value |
| ----- | ----- |
| Time per call | 10 s of wall clock, ledger reads included |
| Memory per call | 256 MiB |
| Dates per `balances` call | 4,096 |
| Query per `transactions` call | 64 KiB |
| Account path per `balances` call | 4 KiB |
| Items per document, all groups together | 100,000 |

A call over the time or memory limit, or a document with too many items, fails with an error that names the plugin. An oversized ledger request returns an error to the plugin. A ledger read in progress is not interrupted, so a call can outlast its 10 s by the length of one read.

A **report definition** is a unique name, a report plugin and its config, stored in `report_definitions`. The name takes letters, digits, `_` and `-`, at most 64, starting with a letter or digit. Saving one whose plugin is not loaded is a warning. Running it is an error. `list_report_definitions`, `create_report_definition`, `get_report_definition`, `update_report_definition` and `delete_report_definition` manage definitions. `describe_report` and `run_report` call the plugin. A run stores nothing.

The ledger reads of a run share the connection pool and no transaction. A write in the middle of a run can leave a report whose parts disagree, and running it again corrects it.

**`statement-split`** is the first-party report plugin. It divides each statement of a credit card between the people who share the card, and compares each share with what the payment drew from their envelope. Its config names the card (`account`), the last day of a statement (`close_day`), the account the payment is drawn from (`funding`) and the `owners`. The card's first listed commodity is the report's, and a card that lists none is refused. An owner has a `label`, an `envelope` within `funding`, and the `tag` that gives them a purchase. Exactly one owner has no `tag` and takes every purchase that names no owner. A purchase is on the statement that holds its processed date, which an import files as transaction metadata under `processed_key` (default `processed`). Metadata under `statement_key` (default `statement`) overrides that with the month the statement closes in, `YYYY-MM`. Both keys are read from the posting on the card first, then from the transaction. A transaction with neither is placed by its transaction date and listed under "Needs attention". A payment pays the statement its override names. Without a usable override, it pays the statement before the one its processed date, or else its transaction date, falls in. The report's one parameter, `statement`, takes a month or `overview`.

**Phase 4 — UI Extensions (Milestone 10, web UI only)**

Plugins declare named pages. The web UI loads them as panels; each page gets a tab in the top bar. Requires Phase 3 to be meaningful.

______________________________________________________________________

## 7. Budgeting

### 7.1 Model

Default methodology is **zero-based budgeting** (every dollar assigned to a purpose). Users who don't want zero-based budgeting attach no allocation target to their accounts — they become plain category trackers. The data model is identical; it's a workflow preference.

**There is no separate envelope entity.** Budget categories are `Expense`-type accounts in the account tree (see §4.3). A `Budget` is a permanent anchor on an account; everything else about it lives in time-ordered revisions, each governing from its `effective_from` date until the next one begins:

```
Budget {
    id:             BudgetId
    account_id:     AccountId       // required — always anchored to an account
    created_at:     Timestamp
    archived_at:    Option<Timestamp>
}

BudgetRevision {
    id:             BudgetRevisionId
    budget_id:      BudgetId
    effective_from: Date            // unique per budget
    name:           Option<String>  // e.g. "Weekly repayment", "Person: me"
    target:         Option<Amount>  // None = tracking-only, no allocation target
    target_expr:    Option<String>  // source expression, e.g. "(30 / 4)"; None = literal
    period:         BudgetPeriod    // see §7.2
    rollover:       RolloverPolicy  // carry forward / reset / cap at target
    intent:         BudgetIntent    // Limit / Goal / Estimate; see "Intent and verdict"
    tag_filter:     Option<TagId>   // postings matching this tag count against this budget;
                                    //   None = all postings to this account
    created_at:     Timestamp
}
```

When a revision has a `target_expr`, its `target` is the expression's value, re-evaluated on every write. A revision whose target sign differs from an adjacent revision's saves with a warning.

**Multiple budgets per account** are allowed and expected. Examples:

- `Liabilities:Mortgage` — one budget for weekly repayments, another tracking accrued interest
- `Expenses:Haircuts` — one budget filtered to `#person:me` ($30/month), one to `#person:wife` ($60/month)
- Any account type may carry budgets; the restriction to `Expense`-type accounts is a workflow convention, not a data model constraint

**Rollup uses the account tree.** Parent accounts aggregate their children's actuals and budget totals upward automatically — no separate grouping entity is needed. `Expenses:Health` rolls up `Expenses:Health:Gym`, `Expenses:Health:Pharmacy`, etc.

**Budget assignment vs. reporting dimensions:**

Two orthogonal mechanisms exist for categorising spending:

- `posting.account_id` → **where** the money was categorised (the expense account IS the category; one account per posting; satisfies double-entry balance)
- `posting.tag_ids` / `account.tag_ids` → **how** to slice for reporting (multi-dimensional; many tags per entity; enables cross-cutting views like "all spending tagged `person:me`" or "all postings tagged `context:holiday`")

Example: a gym posting to `Expenses:Health:Gym`, tagged `person:me`. This counts against the gym account budget, and also appears in any "personal spending" report filtered by `person:me` — without double-counting.

**Posting-to-budget matching:**

A posting matches a `Budget` row when `posting.account_id` is the budget's account **or any descendant** in the account tree, and either `budget.tag_filter` is `None` or the posting carries that tag. The implementation uses a recursive CTE (`WITH RECURSIVE acct_tree`) to resolve all descendant accounts at query time. A budget on `Expenses:Health` therefore matches postings to `Expenses:Health:Gym` as well as directly to `Expenses:Health`. The subtree rule is what makes such a budget useful: `account create` materialises every ancestor of a path (§4.3), so an intermediate account like `Expenses:Health` commonly holds no postings of its own and draws its whole actual from its descendants.

A budget counts every posting in its scope inclusively, the way Fava does: a parent budget's total already includes everything its sub-budgets claim. Display needs a second answer — which single row a posting belongs to — and that is a separate partition, not a second matching pass.

**Spread postings count by daily share.** A posting with both `spread_from` and `spread_until` set, and `spread_from <= spread_until`, counts over the inclusive day range between them, and its transaction date plays no part. A spread that ends before it starts counts toward no period. A posting with only one end set counts on its transaction date, like an unspread posting. With `N` days in the spread and leg amount `A`, the running share before day `d` is `A × days(spread_from, d) ÷ N`, clamped to `[0, A]` and rounded to the larger of the commodity's precision and the stored amount's decimal places; the share of `[s, e)` is the running share at `e` less the running share at `s`. Taking differences of rounded running totals makes adjacent shares add up exactly to their union and the whole spread add up exactly to `A`. Every figure on the budget page uses the share: budget rows, `↳ unallocated` and `↳ unbudgeted` rows, account rows and the header totals. A row's transaction list shows a spread posting once, at its share of the window, followed by its full amount and spread range: a 1,200 AUD bill spread over 2026 lists in March at 101.92, then `(1,200.00 · 1 Jan–31 Dec)`.

**Partition (ownership for display).** Each budget's scope is its account chain (type root down to its own account) plus its tag chain (`None` when unfiltered, else the filter tag's ancestors down to itself). Scope `A` contains scope `B` when `B`'s account chain starts with `A`'s and, whenever `A` filters on a tag, `B`'s tag chain starts with it too. A posting's owner is the most specific budget among every scope that matches it — the one no other matching scope strictly contains. When a posting's minimal matches are two scopes that neither contains, ownership is shared between them; this happens only when the scopes overlap without nesting (for example `Food #household` and `Groceries`, unfiltered, both containing `Groceries #household` but neither containing the other), and it always produces a double-counted row (see below). Where two minimal, incomparable scopes tie on containment, the row on the deeper account is preferred, then the one with the deeper tag chain — this tie-break only ever fires between overlapping scopes, so it never hides a double count.

**Rollup follows the account tree**, envelopes inclusive: a budget's own row sums every posting anywhere in its scope, matched or owned by a sub-budget or not, and an account row without its own budget sums its children per commodity. When its children agree on a commodity it shows one figure; when they do not it lists each commodity's total, ordered by code, zero totals included (`120.00 AUD · 0.00 USD`), and has no verdict. Each row also breaks its total into segments for the progress bar: `claimed` (spend a sub-budget or the budget's own scope has already accounted for), `unallocated` (spend an envelope owns outright; a budget without sub-budgets counts all its spend as claimed), and `unbudgeted` (spend beneath it that matches no budget at all). A row whose actuals span commodities draws no bar, since its segments share no scale.

**Mixed windows.** A budget window whose periods target two or more commodities (200 AUD monthly, then a revision to 150 USD) is *mixed*: its row shows no actual, target or verdict, and the CLI prints `mixed`. Each period sub-row keeps its own figures in its own commodity. A mixed budget blanks its ancestors' figures too, since they cannot sum across commodities.

**Rollover carry stops at three boundaries.** A surplus does not pass across a change of target commodity, between a targeted and a tracking-only revision, or between two tracking-only revisions. The first period after such a boundary starts with no rollover.

**`↳ unallocated`.** Every budget that has sub-budgets (an *envelope*) gains a leftover row for the postings it owns itself — those that match no more specific budget. Its target, when the envelope has one, is the envelope's target minus its sub-budgets' targets in the same commodity (`None`, and the row shown mixed, when a sub-budget targets a different commodity or its own window is mixed; the row keeps its single-commodity actual but has no target or verdict, whereas an envelope whose own window is mixed shows its `↳ unallocated` row with no figures at all). An envelope is **over-allocated** when that unallocated target is non-zero and its sign is opposite to the envelope's own target's sign — magnitude over-allocation read in the envelope's own orientation, since target sign is otherwise just orientation (a drawdown envelope with more than 100% of its budget promised out still reads over-allocated, not under). Once its window has started, an over-allocated envelope's `↳ unallocated` row is red whatever its spend, and counts red in the header summary: a ratio against a target of the wrong sign would read green. In the envelope's transaction list its own postings carry the bucket `↳ unallocated` and every other posting names the sub-budget that owns it; an account row above names the envelope instead, since several envelopes can share one account row. A sub-budget nests under its innermost envelope, so when a deeper unfiltered budget exists (`Groceries`), a filtered envelope over it (`Food #household`) nests its sub-budget (`Groceries #household`) under the deeper one and shows no `↳ unallocated` row for it.

**`↳ unbudgeted`.** Only account rows under the `Income` and `Expense` type roots gain a row for postings that match no budget at all — balance-sheet accounts (`Asset`, `Liability`, `Equity`) never do, since an unbudgeted balance there is just an untracked balance, not overspend. Its postings are valued in the type root's *report commodity*: the commodity most of the root's budgets use in the window (each budget counting its target's commodity, else the one its postings were valued in), ties going to the lowest code. A posting with no rate into it is unvalued. A root has no report commodity only when no budget under it names one: each is tracking-only and matched nothing, or mixed, or outside the window. One budget that names a commodity is enough, so a root with a mixed budget and an AUD budget reports in AUD. Without a report commodity, each unbudgeted posting counts at its own amount, and the row lists one total per commodity (`300.00 AUD`, or `300.00 AUD · 99.00 CHF · 123.00 USD`) and draws no bar when there are several. The header's unbudgeted summary has one entry per root and commodity with a non-zero total (`300.00 AUD, 123.00 USD unbudgeted expenses`). The row is omitted when every commodity's total is zero and every posting behind it was valuable; it still appears at zero when it holds postings with no known value (an unvaluable amount would otherwise vanish silently). An unbudgeted posting lands under the nearest account row at or above its account, not under a budget row: a budget row sums only its own postings, so a posting on a budgeted account dated before that budget's first revision goes to the account row above. Only when no account row survives above it (the type root itself merged with a budget) does it fall under the nearest budget row.

**Row labels** are relative to the parent row, not absolute: a budget row shows its revision name when it has one, else its account path with everything the parent row's account already names stripped off, followed by `#` and its tag path with everything the parent's tag filter already names stripped off, when both parts are present (e.g. `Groceries #household` under `Food #household` reads `Groceries`); either half is dropped when it adds nothing, and a tag-only label (the account part empty) is the bare tag path with no `#`, since the UI renders it as a tag chip instead (e.g. `#person:a` under an unfiltered `Haircuts` reads `person:a`). An account row without its own budget shows its account's leaf name. Leftover rows always show `↳ unallocated` or `↳ unbudgeted`, never a relative label.

**Double-counted, flagged not resolved.** A posting is double-counted when two of the budget rows it matches overlap without either nesting the other — the same condition that produces a shared owner above. This is evaluated from each posting's *full* match set, not just its owner: two matches can each have a more specific match elsewhere in the tree and still overlap with each other. The row flagged is the lowest common ancestor of the two overlapping rows — the row where their totals rejoin and a naive sum would double it. The tree does not resolve the overlap; it flags the row, and the user resolves it by splitting the transaction, removing a conflicting tag, or narrowing one of the budgets.

Budget anchoring is permanent: a `Budget` cannot be re-anchored to a different account. Account restructuring (e.g., splitting `Expenses:Food` into sub-accounts) requires archiving affected budgets and creating replacements on the new accounts.

**Intent and verdict.** Every budget revision carries an intent — `Limit` (stay within the target: spending, a drawdown), `Goal` (reach at least the target: savings, expected income) or `Estimate` (land near the target: interest accrual, a known bill) — defaulting to `Limit` on an `Expense`-type account and `Goal` everywhere else. A row's target is paced across its window: the reference an in-progress window judges against is `target × elapsed_days ÷ window_days` (elapsed counts today, so an open window's reference is never zero); a closed window's reference is the full target, and a future window has no verdict at all. The ratio `actual ÷ reference` is then classified by intent into three bands: `Limit` is red above 100%, warn from 85% to 100% inclusive, green below 85%; `Goal` is red below 85%, warn from 85% up to (not including) 100%, green at 100% or above; `Estimate` is green from 95% to 105% inclusive, warn from 85% up to 95% or above 105% up to 115%, red outside that. A row's own verdict never propagates past its own row; the tree separately tracks the worst verdict among every row beneath it, for the dot a collapsed row shows.

Conflict detection beyond double-counting is a UI concern. The event log records raw postings; resolution is not enforced at the storage layer.

### 7.2 Budget Periods

| Period | Notes |
| ------------------ | ------------------------------------------------ |
| Daily | Calendar day |
| Weekly | Monday to Sunday |
| Fortnightly | Anchor: specific date, 14-day stride |
| Monthly | Calendar month |
| Quarterly | Jan/Apr/Jul/Oct or custom start month |
| Financial Quarter | FY-aligned quarter; anchor: configured financial year start month |
| Financial Year | Configurable start month/day, carried by each budget's period |
| Calendar Year | January 1 |
| Custom | N days / N weeks / N months |

**Periods follow the calendar.** A revision starts on any date and does not move the periods. A period with a revision inside it stays one period: its target adds each revision's target times its share of the period's days, and `budget status` reports the whole period under the name and intent of the revision in force on the date asked about. The rollover policy applies only where a period starts, under the revision in force there. A budget that starts partway through a period has a share of its target for that first period. Two revisions do start a new period on their own date: one that changes the period, which cuts the old one short, and any one with a `Custom` period, which has no calendar and counts from the revision's `effective_from`.

**Fortnightly anchor:** a specific date (e.g. "my pay cycle starts 3 March 2026"). Every fortnight is derived as a 14-day stride from this anchor — no ambiguity. Each budget's period carries its own anchor. The configured anchor seeds the budget forms' defaults and drives the GUI period navigation and the CLI.

**Financial year start** is a global preference that seeds the budget forms' defaults and drives the GUI period navigation and the CLI. Each budget's period carries its own start. The preference is prompted during onboarding, with locale-based defaults:

| Locale | Default FY start |
| ------------------------ | ---------------- |
| 🇦🇺 Australia / 🇳🇿 NZ | 1 July |
| 🇬🇧 UK | 6 April |
| 🇺🇸 US (federal) | 1 October |
| 🇺🇸 US (personal) / Europe | 1 January |

**Mixed-period display:** all budgets normalise to a user-chosen display period (monthly by default). An annual `Car Registration` budget that accumulates monthly is displayed correctly alongside monthly grocery budgets.

______________________________________________________________________

## 8. Frontends

### 8.1 CLI (`bc-cli`)

The CLI parses arguments and prints results. Each subcommand calls the commands of `bc-api` through a `Backend`. `Backend::Local` runs their `bc-service` handlers in-process on the local ledger. `Backend::Remote` sends them to a `bc-server`. The few operations on local files are listed at the end of this section. The web server runs the same handlers, so both apply one set of rules and return the same errors.

`--server <url>`, else `BC_SERVER`, else `[remote] url` selects the server, and an empty value selects the local ledger. Remote mode opens no local ledger. Stdout and the exit code match local mode. Errors about the connection exit 1. The client sends each request once: it never retries, follows no redirect and uses no proxy, because a repeated request could record a transaction twice. `Command::WRITES` marks the commands that change stored data. Before the first one the CLI names the server on stderr, and when a connection is lost during one it says that the change may have been made. The server's settings decide periods and the display commodity, while a date left out means today on the client. An external subcommand gets `BC_SERVER` and `BC_TOKEN` in place of `BC_DB__PATH`. A token from the config file goes only to the server beside it (see §4.7). When it is not sent, the CLI says so, and `BC_TOKEN` is empty for the subcommand. See `docs/deploy/server.md`.

`serve` runs `bc-server` in the CLI's process, on the local ledger only. It ignores `BC_SERVER` and `[remote] url`, refuses `--server`, and holds the database lock until it stops. It exits with status 75 after a restore, for its supervisor to start it again. `--open` opens the page in a browser once the server listens. It prints no result, so `--json` changes nothing, and its log goes to stderr at level `info`. A release build without the web bundle refuses to serve.

Every other built-in subcommand on the local ledger, except `completions`, opens it first, which applies a pending restore and then any pending migration. A command shares the database with a server and with other commands. `backup rekey` refuses while a server runs, and `restore` refuses while a server or another command has the database open (see §4.6).

Commands:

```
borrow-checker account [list|create|tag|archive|close|reopen|set-opened-on|balance]
borrow-checker transaction [list|add|edit|mark|reverse|delete|apply]
borrow-checker asset [record-valuation|depreciate|set-loan-terms|amortization|book-value]
borrow-checker profile [create|list|show|edit|remove]
borrow-checker import run --profile <name> [--dry-run] [--fill-metadata]
borrow-checker import upload --profile <name> [--dry-run] <path>...
borrow-checker import files --profile <name>
borrow-checker import remove --profile <name> <file>
borrow-checker import list
borrow-checker import discard <batch-id>
borrow-checker import rejected [--account <path>]
borrow-checker import rejected release <id>...
borrow-checker sync --profile <name> | --all [--dry-run]
borrow-checker export --format beancount [--level working|archive] [--period <period> [--date <date>] | [--from <date>] [--until <date>]] [--query <query>] [-o <path>] [--force]
borrow-checker report [net-worth|summary|categories]
borrow-checker report definition [create|list|show|edit|remove]
borrow-checker report describe <name>
borrow-checker report run <name> [--param <key>=<value>]...
borrow-checker budget [list|create|revise|archive|status|update]
borrow-checker tag [create|rename|delete|list]
borrow-checker meta [register|list|retype|rename|delete]
borrow-checker commodity [list|create|update|delete]
borrow-checker merge <survivor> <absorbed> [--flag]
borrow-checker unmerge <transaction>
borrow-checker suggest-transfers
borrow-checker backup [create|list|delete|rekey]
borrow-checker restore <backup>
borrow-checker plugin [install|list|remove]
borrow-checker serve [--bind <addr>] [--open]
borrow-checker login [<url>] [--with-token]
borrow-checker logout [<url>] [--everywhere]
borrow-checker token [create|list|revoke]
borrow-checker completions <bash|elvish|fish|powershell|zsh>
```

Importers source their own files from the profile config (see §5.2), so `import run` takes no file argument and no account argument: each `RawPosting` names its own account path, resolved to an id in `bc-core` at persistence time (see §5.2, §5.3). `import` is a subcommand group: `run` executes a profile, `upload` stores statements for one, `files` lists those it reads, `remove` deletes one, `list` shows every run newest first with its outcome, and `discard <batch-id>` undoes one (see §5.3) — reported the same way `run` is. `rejected` lists the statement rows a re-import skips because the user deleted them, leg tombstones and whole-transaction orphan groups, and `rejected release <id>` frees them for the next import (see §5.3).

`run --dry-run` resolves the profile and reports what it would do without writing: the account paths that would not resolve, the commodity codes that are not registered, the rows that would be skipped and why, the tags and accounts that would be created, the declarations that conflict with a stored account or would be refused, and the per-account totals that would post. A `close` naming a missing account counts as an unresolved account, and an `open` naming an unregistered commodity as an unresolved commodity. It is the same run with its writes diverted, not a second implementation, so it cannot drift from what `run` does. The report leads with what is broken rather than what would succeed, because it exists for profile tuning. A dry run opens no batch and so leaves nothing to `list` or `discard`. It exits non-zero after printing when the plan has a blocker, as `sync --dry-run` does.

`run --fill-metadata` also adds the metadata keys that rows already imported state and their transactions lack (see §5.3). With `--dry-run` it prints the same counts and writes nothing. `sync` has no such flag.

`import upload` stores each file where the profile reads (see §5.3), under the file's own name. It does not run the import. In local mode it calls `AppState::store_upload`, and in remote mode it sends `PUT /uploads/{profile}/{filename}`. Files go one at a time, in the order given, and a refused file does not stop the ones after it. The command stops at a failure that every file would meet: no connection, a refused token or an unknown profile. When a connection is lost after the file was sent, the file may be stored. Running the command again is safe, because an identical file is accepted. Under `--json`, `value.files` holds each `path` with an `outcome` whose `status` is `stored` with its `file_name` and `already_present`, `refused` or `unknown` with its `error`, or `not_sent`. The command exits 5 when a file was refused and the rest were handled, as `sync` does when a source file fails. It exits 2 for an unknown profile, and 1 when it stopped for another reason or the ledger's machine failed to write a file.

`import upload --dry-run` runs `preview_upload` (see §5.3) on all the files at once. It prints what an upload would do with each file, then the plan that `import run --dry-run` would print once the accepted ones are stored. Under `--json`, each `outcome` has the `status` `accepted` with `already_present`, or `refused` with its `error`. `value.run` holds the plan, or `null` when no file was accepted. It exits 5 when a file would be refused, and otherwise as `import run --dry-run` does.

`transaction mark <state> <id>...` sets the reconciliation state, `unreconciled`, `flagged` or `reconciled`, through `set_reconciliation`. A reversal can be marked, since its state is the user's. An unbalanced transaction cannot be marked reconciled. Marking a transaction that is already in the state changes nothing and reports it as marked. IDs are marked one at a time, and a refused one does not stop the others, so there is no check of all IDs first: each mark is its own write, and running the command again is harmless. Any other failure, such as a lost connection, stops the command. Under `--json`, `value.reconciliation` is the state asked for and `value.transactions` holds each `id` with an `outcome` whose `status` is `marked`, `failed` with its `error`, or `not_sent`. The command exits 2 when every refused ID is unknown, and 1 otherwise.

`sync` is the sweep over the same command, `sync_profiles`: `--profile <name>` runs one profile, `--all` runs every profile in name order, and `--dry-run` plans each without writing. A committing sweep takes one `pre-import` snapshot before its first write, not one per profile, and still opens one batch per profile so any one import stays independently discardable. A profile whose importer fails is recorded and the sweep continues; the command then exits non-zero after printing, naming the snapshot and every batch id. A run that stops after its batch opened — a write or the batch close failed — leaves that batch open with every row written before the stop, and the report names it so `import discard` can undo it; the rows are never rolled back. Under `--dry-run` it also exits non-zero when any profile has a *blocker* — a source file its importer could not read or parse, an unresolved account or commodity, whether a posting or a declaration names it, or a posting skipped for any other cause — which is the gate a bootstrap script sequences before the real sweep. Warnings never block. A committing run whose only fault is a failed source file exits 5 after printing, with every file that parsed committed; each profile's row names `N of M files failed` and lists each failed file with its reason. `import run` and `sync --profile` do the same work and exit with the same error for the same failure; `import run` prints the detailed per-profile plan, `sync` one row per profile. Under `--json` both print the same report: the snapshot, then per profile an `outcome` whose `status` is `planned` with its `blockers`, `committed` with its batch id and warnings, or `failed` with its stage, message and any open batch. `import run` prints it for a failed run too. A sweep's failures share one exit code, since several profiles have no single error to forward.

Import profiles are created and edited from the CLI. `profile create` takes the
importer's opaque config as a TOML or JSON file (`--config <FILE>`, or `-` for
stdin); TOML is converted to JSON inside `bc-cli`, so `bc-core` and the plugin
ABI continue to see a single JSON blob. Profile names are unique and are the
identifier every surface uses. An unrecognised `--importer` is a warning, not
an error: the plugin may not be installed yet, and `import` errors at the point
of use.

`report definition` manages the saved definitions of report plugins (see §6.3) as `profile` manages import profiles, with the same config files. `report run` reads each `--param` by the kind that `describe_report` gives, with a range as `FROM..UNTIL`, and refuses an undeclared key before the run. It prints the document as text: a chart as a table of its series, a collapsed section in full, and a `!` beside a figure, row or note whose tone is `warn` or `bad`. The document's warnings go to stderr. The text output drops the control characters in a plugin's text. A newline or tab becomes a space, except that a note keeps its newlines. `--json` prints the text as the plugin wrote it.

`csv` and `json` native export are post-v1 additions (see §5.1 format compatibility table) and will extend the `--format` option when implemented.

All commands but `serve` and `completions` support `--json` for structured output. `account`, `asset`, `tag`, `meta`, `commodity`, `merge`, `unmerge`, `suggest-transfers`, `plugin`, `backup`, `restore`, `budget`, `report`, `profile`, `import`, `sync`, `export` and `transaction` print the reply the web client gets, `{"value": …, "warnings": […]}`, where `value` is `null` for a command that returns nothing. With `-o`, `export` puts the paths it wrote in `value.files`. Warnings go to stderr with or without `--json`. An `import run` or `sync` report instead holds each profile's own warnings, on stdout. An error goes to stderr and sets the exit code: 2 for an unknown ID or name, 3 for an account already in the requested state, 4 for one not in the state the operation needs, 5 for input files to fix, 1 for anything else. Shell completions are generated on demand via `borrow-checker completions <bash|elvish|fish|powershell|zsh>`.

Backup (`backup create`, or `backup` alone, `backup list`, `backup delete`, `backup rekey`) and restore (see §4.6) are CLI commands over the `bc-service` commands the web UI uses. `restore` takes a file name from `backup list`, or a path: a name without a directory always means a pooled backup, so a file in the current directory is `./name`. `backup --output`, `backup rekey`, `restore <path>`, `plugin install` and `plugin remove` work on local files only, refuse a server and have no web equivalent.

### 8.2 Web UI (`web/`, `bc-server`)

`bc-server` embeds the built `web/` app and serves it beside `POST /rpc/{cmd}` and `PUT /uploads/{profile}/{filename}`. An upload carries one statement of up to 64 MiB as raw bytes, passes the same request checks as a command, and answers `Reply<StoredUpload>` (see §5.3). It is written only once the whole body has arrived. Without `[server.auth]`, browsers do not sign in, and a client that is not a browser may send the `[server] token`. With it (see §4.7), every command and upload needs a browser session or a token that the server issued, and a page without either redirects to sign-in. In both cases a bearer token replaces the same-origin check and requires a contract hash. The server refuses a hash that differs from its own, with or without a token; see `docs/deploy/server.md`.

Layout: **a top bar over one page**. The top bar holds the page tabs, the filter chips, the new-transaction button and the command palette. The filter and the period are in the URL and follow the user from page to page (see §4.5).

- **Dashboard** (`/`) is a placeholder. It is planned as the home screen: net worth, spend this month, budget remaining and recent transactions
- **Accounts** (`/accounts`): the account tree on the left. On the right, the figures and chart of the selected account above its register. A transaction opens in place, below its row, for reading and editing
- **Budget** (`/budget`): the budget tree for one period. A row opens its transactions and its revisions
- **Import** (`/import`): upload, preview and run each import profile, and undo an earlier run
- **Reports** (`/reports`): the saved reports. Each opens as a page with its parameters in the address. Its transactions open in place for editing (see §6.3)
- **Plugins** (`/plugins`): the loaded plugins
- **Settings** (`/settings`):
  - General: the configuration, read-only
  - Currencies: edit the commodity registry behind a save bar
  - Accounts: edit every account, archived included, in tree order behind a save bar; add accounts as draft rows; close, reopen, archive and unarchive with an inline preview of what cascades
  - Backup: edit backup settings, trigger a manual backup, and restore from or delete an existing snapshot (see §4.6)
  - Transfers: merge or dismiss pairs of transactions that look like one transfer. Money leaving a liability for an asset is suggested only once the ledger holds such a transfer between the same two accounts, because it is usually a card purchase that equals an unrelated deposit

______________________________________________________________________

## 9. Milestone Summary

> This table is a high-level design reference. Live tracking of outstanding work
> happens in [GitHub issues](https://github.com/JP-Ellis/borrow-checker/issues)
> (epics with sub-issues), not in a roadmap document.

| Milestone | Description | Depends on |
| --------- | ------------------------------------------------ | ---------- |
| 0 | Project foundation (workspace, CI, docs) | — |
| 1 | Core engine (`bc-core`, SQLite, event log) | 0 |
| 2 | Format compatibility (importer plugins) | 1 |
| 3 | CLI (`bc-cli`) | 1, 2 |
| 5 | Budgeting (account-anchored budgets, tag-filtered sub-budgets, allocation, all periods) | 1 |
| 5A | Illiquid asset tracking (valuations, depreciation, loan terms) | 1, 5 |
| 6 | Plugin Phase 1: Importers | 2, 3 |
| 7 | Web UI (`web/`, `bc-server`) | 1, 2, 5 |
| 8 | Plugin Phase 2: Transaction Processors | 6 |
| 9 | Plugin Phase 3: Report Generators | 8 |
| 10 | Plugin Phase 4: UI Extensions | 7, 9 |
| 11 | Sync & multi-device — not planned | 10 |

______________________________________________________________________

## 10. Key Technical Decisions

| Decision | Choice | Rationale |
| ---------------------- | -------------------------------------------- | ---------------------------------------------------------------- |
| Storage | SQLite via `sqlx` | Portable, zero-server, fast for single-user workloads |
| Event log | Append-only SQLite table | Audit trail, undo/redo, future sync without full CQRS overhead |
| WASM runtime | wasmtime + WIT / `wit-bindgen` | Component-model interfaces; WASI preopens let importers read their own files |
| UI framework | Svelte (TypeScript), served by `bc-server` | Types generated from the Rust contract; real DOM for accessibility and charting; no Rust build to see an edit |
| Filter exactness | Coarse in SQL, exact in Rust | SQL magnitude comparison cannot respect commodity; the superset is narrowed by the query engine's `Matcher` |
| Transaction admission | Permissive; balance is a derived flag | One-sided imports are the normal case and must persist to be categorised |
| Plugin ABI versioning | Integer ABI + N+2 grace period | Simple, explicit, protects the community ecosystem |
| Budget default | Zero-based; expense accounts are categories | Most intentional model; degrades gracefully to category tracking; round-trips cleanly with ledger/beancount |
| Importer/account split | Importer = parser, Profile = account binding | Clean separation; same parser serves multiple accounts |
| ID types | `mti` newtype wrappers (e.g. `profile_01h…`) | Type-safe, log-readable, no ID confusion across domain types |

**Why Svelte for the web app.** The app is a static TypeScript bundle, and
`bc-server` embeds it. `gen:api` renders the types and the client from the
`bc-api` registry, so a changed command is a type error in the app. Vite shows
an edit at once, with no Rust build. The app renders to the DOM, which gives it
CSS, browser accessibility and developer tools, and Playwright and Vitest can
drive it. Logic that must match the server stays in Rust, in `bc-wasm`.

**Rejected: Slint as the UI framework.** Its web target renders to a canvas,
with weak accessibility and no CSS or browser developer tools. It has no mature
charting library for the sparkline and the budget bars, and one vendor licenses
it. A proof of concept reproduced the accounts page. Its language, startup time
and binary size were good.
