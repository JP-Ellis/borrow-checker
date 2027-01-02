# GUI Architecture

> Update when architectural decisions change, not when the code diverges from
> it.

## Crate Roles

| Crate | Compile target | Role |
| ----------- | --------------- | -------------------------------------------------------------------- |
| `bc-period` | native + WASM | Leaf crate holding `Period` and its boundary maths. No domain dependencies. |
| `bc-api` | native + WASM | Serde types and the command contract, with `Reply`, `Warning` and `BcError`. No transport code. No native-only dependency unless the `models` feature is on. |
| `bc-query` | native + WASM | Transaction query language: parser, printer, resolver, completion context. Never depends on `bc-models`. |
| `bc-wasm` | native + WASM | The browser logic that must match the server: money, amounts, periods, the transaction query and the command palette. A `wasm-bindgen` module for TypeScript. Compiled natively for its tests. |
| `bc-service` | native | Command bodies and `dispatch`. |
| `bc-server` | native | axum host; serves `POST /rpc/{cmd}` over `bc_service::dispatch` and the embedded `web/` app. |
| `bc-models` | native | The domain types: accounts, transactions, budgets. `bc-wasm` uses them in its native tests only. |

`bc-wasm` runs in the browser, on `wasm32-unknown-unknown`. The plugins run in
Wasmtime inside the server, on `wasm32-wasip2`.

## API Boundary Rules

1. `bc-api`, `bc-query` and `bc-wasm` compile to `wasm32-unknown-unknown`. `lint`
   runs Clippy on them for that target, and so does CI.
1. `bc-wasm` never depends on `bc-core`. `bc-models` is a dev-dependency for
   native targets only.
1. `bc-service` holds all command logic, and is where `bc-core` meets
   `bc-api`. `bc-cli` calls it and imports `bc-core` in tests only. `bc-core`,
   `bc-config`, `bc-plugins` and `bc-query` each import `bc-api` under an optional
   `api` feature for their own DTO conversion, never for command logic.
1. All commands return `Result<Reply<T>, BcError>` where `T` is a `bc-api` type.
1. A monetary amount is a `rust_decimal::Decimal`, never an `f64`.
1. An ID is a `String`, the text form of its `mti` newtype.
1. A `bc-api` wire type derives `Serialize`, `Deserialize`, `TS`, `Clone` and
   `Debug`.

## Build Pipeline

**Development** — `mise run dev:web` runs the server against the dev
database with Vite hot-reloading the app in front of it. Vite listens on
`127.0.0.1:1421` by default; `--address` and `--port` change that, and
`--address 0.0.0.0` serves the LAN. The server stays on loopback behind
Vite's proxy.

**Release** — `mise run build:server` builds the app into `web/build/`, then
builds `borrow-checker`, whose `bc-server` embeds that bundle at compile time
via `rust-embed`. A release build made without the bundle runs every command
except `serve`, which refuses to start. A debug build reads the bundle from disk
on each request.

`mise run //web:build --qa` adds the `/__test` pages and a `.qa` file. The
browser suite builds the app that way and drives a debug server. `bc-server`'s
build script fails a release build that would embed a bundle with that file.

**Serving** — `bc-server` answers a path it has no file for with `index.html`, so
the app's router handles it. A path under `_app/`, or one with an extension, is
404 instead. An open tab whose next chunk a deploy removed reloads on that 404.
Files under `_app/immutable/` may be cached for a year, and every other answer is
revalidated.

**`bc-wasm` for TypeScript** — `mise run build:wasm` runs `wasm-pack` and writes
the module and its `.d.ts` to `web/src/lib/wasm/`, which is gitignored. The
`.d.ts` imports contract types from `web/src/lib/api/generated/contract.ts`. The
task does nothing when no Rust input has changed. A caller initialises the
module once, with `init()` in the browser or `initSync()` with the file's bytes
in Node.

**WASM-only check:**

```sh
cargo clippy -p bc-api -p bc-query -p bc-wasm --target wasm32-unknown-unknown
```

### CSS Build Pipeline

Vite compiles the global styles from `web/src/styles/`, which
`web/src/app.scss` uses, and each component's `<style lang="scss">`.

## Command Conventions

- Names: `snake_case` verb-noun — `list_accounts`, `get_account_stats`
- A new command needs two things, and does not compile without both:
  1. An entry in the `registry!` table in `crates/bc-api/src/commands.rs`: `read`
     or `write`, a marker type, the wire name, the arguments and the output.
     Arguments are a named struct in `crates/bc-api/src/commands/<domain>.rs`,
     or `NoArgs`.
  1. A body: `impl Handle<commands::MyCommand> for AppState` in
     `crates/bc-service/src/commands/<domain>.rs`
- A body returns `Reply::new(value)`, or `Reply::with_warnings(value, warnings)`
  when the call succeeded and something about it is worth saying. A finding
  that is the content of a report, such as an import preview's, stays in the
  value.
- `bc_service::dispatch` and the TypeScript contract expand from the registry. No
  other list of commands exists.
- `mise run gen:api` renders the registry to
  `web/src/lib/api/generated/contract.ts`: a type per DTO, a `Commands` map, and
  `call(name, args)`, which resolves to the `Reply` or throws an `ApiError`
  holding the `BcError`, with the text its Rust `Display` gives as the message.
  Its `mayHaveRun` is true when no answer from the command arrived, so a write
  must not be repeated without a look at the ledger. `lint` runs
  `gen:api --check` and fails on a stale file.
- `gen:api` also writes the SHA-256 of `contract.ts` to
  `crates/bc-api/src/contract.sha256`, which `bc_api::contract_hash()` returns. A
  client with a bearer token must send it, any other client may, and the server
  refuses one that differs. After a rebase, regenerate both files.
- In TypeScript a field is optional only when its DTO says `#[serde(default)]`.
  Every other `Option` is `T | null` and must be written, so a forgotten field is
  a type error instead of a cleared value.
- An amount is a `DecimalString`. `decimalString(text)` makes one from text, or
  returns `null`.
- `ts-rs` has no type for `Decimal` or `jiff`, so those fields name one from
  `crates/bc-api/src/typescript.rs` in `#[ts(as = "…")]`. A container with
  serde's `from` or `into` states its TypeScript type itself. Both also get a
  sample in `crates/bc-api/src/bin/export-api/samples.rs`, which `e2e/contract`
  type-checks against the generated types.
- In-process callers use `AppState::call::<C>(args)`
- `bc-server` routes `POST /rpc/{cmd}` to `bc_service::dispatch`, and
  `PUT /uploads/{profile}/{filename}` to `AppState::store_upload`
- `contract.ts` also has `upload(profile, file)`, which fails as `call` does, and
  `MAX_BODY_MIB`, the largest request body. `bc-server` enforces the same
  constant from `bc-api`.

## Import → Statement Upload

On the import page (`web/src/lib/import/`) each profile that can run has an Upload control beside
Preview. It sends the chosen files one at a time to `PUT /uploads/{profile}/{filename}`, and
the profile's panel lists what became of each. The page then previews the profile if at least one
file is on the server. If none is, the panel returns to what it showed.

- An upload is a state of the page's one `ImportRun`, so no preview, commit, release or second
  upload starts during it.
- A file over `MAX_BODY_MIB` is refused without being sent. The server answers 413 and closes
  the connection before the whole body has arrived, so its answer can be lost.
- A file whose upload got no answer reads "unanswered". Sending it again is safe, because the server
  accepts a file it already holds.
- If the user leaves the page, the remaining files are still sent and a toast reports them.

## Reports

`/reports` lists the saved reports, and `/reports/<name>` shows one. The app has one component per
kind of block, so a new report plugin needs no change in `web/`. The CLI creates and edits the
definitions.

- The list asks `describe_report` for each installed report. A report that cannot describe itself
  says why on its card. One whose plugin is not loaded is no link.
- A parameter is `p.<key>` in the address, so that no key meets one of the shell's. A missing key
  takes the report's default. The page names a key that gives a value the report did not use.
- The page runs the report again after a write and when the window regains focus. It loads the
  parameters again at the same times, because a write can add a choice or move a default.
- The last document stays, dimmed, while a run is under way. An editor open in it stays open. A run
  that fails for other parameters hides the document until a run answers, and an unsaved edit in it
  is kept. A run that fails for the same parameters leaves the document under the error.
- What the reader folded and opened follows the title of a section and the key of a group to the next
  document.

## Settings → Backup Panel

An editable settings surface (backup directory, retain-count, retain-days, auto-pre-migration
toggle) with a dirty-gated save/discard bar shown only while the draft differs from the saved
settings. A "Create backup now" action triggers a manual snapshot, and a list of the open ledger's
backups each expose confirm-gated Restore and Delete actions. Each needs a second click; Restore's
label warns that BorrowChecker will restart to apply the swap. After a restore the page asks the
server for a minute whether it is back, then reloads or says that it is not. The retain-count field notes that
retention applies per automatic kind and never removes a manual backup.

The deep link `/settings?section=backup&backup=<path>` opens the panel with that backup
highlighted and scrolled into view. It matches by path, or failing that by file name. Import
History's "Restore snapshot" uses it. When the path matches no listed backup, the panel shows a
notice that retention or a delete removed it.

## Settings → Currencies Panel

`/settings?section=currencies` edits the commodity registry behind the same kind of save bar. A
marker (code, symbol or alias) that two commodities claim blocks Save. Save sends each edited commodity as a `patch_commodity` holding only the changed fields. A create or an edit
that fails stays staged, while a refused delete is dropped.

## Settings → Accounts Panel

`/settings?section=accounts` lists every account, archived ones included and dimmed, in sidebar
tree order. Each row edits its fields in place: name, parent, description, tags, commodities,
opening date, a closing date on a closed account, and the acquisition record on an asset.
`+ add account` appends a draft row, whose parent picker offers only open, active accounts of the
chosen type. Edits and drafts are staged; a dirty-gated save/discard bar counts them and appears
only while one exists. Save sends each changed row as a patch against the event count it was
loaded with. A toast lists the warnings of a saved edit until dismissed, such as postings dated
before a new opening date. A failed re-read of the list shows
`// reload failed` with a retry, disabled while a save runs, and a failed tag load shows its own
notice with a retry.

Three query params open the panel on a task, applied once after the accounts load. The panel then
replaces the URL with plain `?section=accounts`, so a reload does not repeat it:

- `new=<type>` opens a draft row typed by an account-type label (`asset`, `liability`, `equity`,
  `income`, `expense`). Any other value, an empty one included, opens an untyped draft.
- `parent=<id>` starts that draft under the account `id`, and applies only with `new=`. A known
  parent sets the draft's type; an unknown one is dropped. The dashboard's `+ sub-account` links
  here.
- `focus=<id>` scrolls to the row of the account `id` and focuses its name. The dashboard's `edit`
  links here.

An empty `parent=` or `focus=` counts as absent.

A row whose save finds a newer event count shows the conflict with a per-row `reload`, which
replaces that row with the stored account and drops its draft. The other rows keep their edits.

Each row's lifecycle actions open an inline panel under it. Close previews the open descendants,
non-zero balances and postings after the chosen date. Archive previews the active descendants
and nudges when the account has no close date. A non-empty cascade needs its "these too" box
ticked before confirm. Reopen and unarchive run at once. The actions stay disabled while the row
is dirty or a save runs.

A cost is read as an amount: grouping, an expression and a currency marker all work. A bare number
is in the account's default commodity, or the display currency when the account names none, and the
row shows that currency before the save. A stored cost keeps its currency when the account's
default commodity changes. The box shows every stored digit with the currency's marker, such as
`A$12,000`.

The panel (`web/src/lib/settings/accounts/`) re-reads the list after every save, a failed one
included. A write that got no answer stays staged and says so, until the list shows that
it landed.

## Settings → Transfers Panel

`/settings?section=transfers` lists pairs of one-posting transactions that look like two halves of
one transfer. Merge keeps the debit's transaction and moves the credit's posting into it. The toast
that follows offers Undo, and lists any warning. Dismiss hides a pair in this browser tab until
Refresh or until the panel opens again; nothing is stored.

`merge_transactions` takes no expected version. The panel asks for the suggestions again just before
it merges, and merges nothing when the pair changed or is gone.

## URL State

`FilterStore` (`web/src/lib/stores/filter.svelte.ts`) derives the global filter and the
accounts display window from the URL query string, and every write is a router
navigation. The pure codec is `web/src/lib/url-state.ts`. The shell
(`web/src/lib/shell/Shell.svelte`) mirrors each location to `localStorage`
(`bc.last_location`) and replays it when a tab's first load lands at bare `/`;
a `sessionStorage` mark (`bc.tab_seen`) keeps a reload from replaying.

The URL carries only the period kind. Its parameters (the fortnightly anchor and
the start of the financial year) come from settings, which load before the shell
mounts.

A `tx` parameter on `/accounts/:id` names a transaction to open. The register
moves the window to cover its date (the month holding it when the window is all
time) and expands its row. Every other URL write drops `tx`, so it opens once.
Warnings from a "View" toast travel beside it in `TransactionLink`
(`web/src/lib/stores/transaction-link.ts`), never in the URL.

## Wire Shapes

A success body is `{"value": …, "warnings": [{"kind", "account_id", "message", "amounts"}]}`
for every command. `kind` is a `WarningKind`, so a client branches on it without
reading `message`. `amounts` holds the money `message` states, for a client that
formats it in the user's locale; only `unbalanced` fills it. `call` in
`contract.ts` resolves to the whole body.

A failure body is a `BcError`: `{"kind": "not_found", "detail": …}`. The status
is 404 for `not_found`, 409 for `conflict`, `contract_mismatch` and the
account-state kinds (`already_archived`, `already_closed`, `not_archived`,
`not_closed`), 422 for `validation`, `query` and `preflight`, and 500 for
`internal`. A 401 comes from the server's own sign-in or a sign-in proxy, and
`contract.ts` turns it into `signed_out` whatever its body holds.

## Error Propagation

```
bc-core error  →  bc-service handler  maps to  BcError  →  web app ErrorBanner
```

`bc-service` maps every `bc-core` error to a `BcError` variant before returning.
The conversion in `crates/bc-core/src/api.rs` names every core variant, so a new
one does not compile until it has a kind.
The web app shows the error's message in an inline banner.
