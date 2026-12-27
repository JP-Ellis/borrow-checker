# CLAUDE.md — e2e/

Guidance for AI agents working on end-to-end tests: Playwright against
`borrow-checker-server`.

## Package manager

Use **aube** (not npm/pnpm/yarn). `aubx` replaces `npx`.
The lockfile is `aube-lock.yaml`; never commit `package-lock.json`.

```sh
aube install          # install dependencies
mise run //e2e:lint   # type-check the specs
```

## Running tests

From the repo root:

```sh
mise run test:web     # build the plugins, web bundle, server and CLI; seed; run every project
mise run test:qa      # the same build, then only the QA checks
```

To run part of it once `web:prepare` has built and seeded, from this directory:

```sh
aubx playwright test --project=web web/editor.spec.ts   # `--project web <file>` reads the file as a project
```

Each Playwright version needs `aubx playwright install chromium` once.

## Writing specs

- **Every test has its own server.** Import `test` and `expect` from
  `web/support/app.ts`. Its `app` fixture copies `fixtures/template.db`, starts
  `borrow-checker-server` on the copy and points `baseURL` at it. Writes never
  reach another test, so assert exact counts, edit any seeded row and pick
  plain names.
- **Set state up per test, with `beforeEach`.** A `beforeAll` hook gets a server
  of its own, which is gone before the first test starts.
- **`app` reaches behind the UI.** `app.cli(…)` runs `borrow-checker` on the
  test's database. `web/support/db.ts` reads the file at `app.dbPath`.
  `app.docs` is the server's `import.documents-root`, empty at start.
- **Plugins are opt-in.** `test.use({ plugins: true })` loads the built plugins
  into the server and the CLI. Each process then takes seconds to start, so
  only specs that import for real ask for it, with a longer timeout.
- **A failed test keeps its files.** The database, backups and `server.log` stay
  in `test-results/<project>/<test>/app-*/`; the report links the log.
- **Three projects.** `web` drives the flows. `qa` checks the `/__test` QA pages
  (APCA contrast floors, layout at 375 and 1440 px in both themes).
  `qa-discover` crawls `/__test` into `qa/.routes.json` and must run first in
  its own invocation, because Playwright collects every spec before any test
  runs. `test:web` runs all three; `mise run test:qa` runs only the QA checks.
- **The client uses `fetch`,** so `page.route('**/rpc/<command>', …)` can hold
  a request open or fail it. Use it to reach save-race and error paths. Wrap a
  mocked success in `reply()` from `web/support/rpc.ts`; a mocked failure is
  `{ kind, detail }` with its status.
- **Two contexts stand in for two people.** `browser.newContext()` gives each
  page its own browser state against the same server.

## Selectors

Specs assert on the DOM (paths, text, ARIA labels), never on pixels. Prefer
`getByRole`, `getByLabel` and `getByText`. Use `getByTestId` only when no
semantic alternative exists. Never select by Stylance class name, which changes
on recompilation.

Assert with web-first matchers (`await expect(locator)…`), which retry until
the page settles. A value read once, such as `await locator.count()`, does not.

A scroll position is the exception: `scrollTop` and bounding-rect containment
are the only way to assert a scroll anchor held, so specs covering scroll
behavior assert on those directly.

## Seed contents

`crates/bc-seed/src/fixture.rs` builds the seed. Its inventory snapshot,
`crates/bc-seed/src/snapshots/bc_seed__fixture__tests__fixture_inventory.snap`,
records the transactions per account, the posting counts, the unbalanced
transactions and the payees. A spec that pins a count reads it from the
snapshot. A seed change that moves a pinned count shows up as a snapshot diff;
check every spec citing `fixture.rs` before accepting it.

## Dates and the clock

Specs run against the real system clock. `bc-seed` generates its data relative
to *now* (month offsets, not absolute dates), so assertions must be relative
too — derive expected months from the current date rather than hard-coding
them, or a run on the 1st of a month will fail.
