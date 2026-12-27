# Web UI — Development Guide

## Prerequisites

Install all tooling via [mise](https://mise.jdx.dev/):

```sh
mise install
```

This installs the Rust toolchain, `trunk`, `stylance` and all other required
tools declared in `mise.toml`.

## Running in development mode

```sh
mise run dev:web
```

This seeds `.dev-db/borrow-checker.db` if it is absent, then runs three
processes:

- **`borrow-checker-server`** (background) — answers `/rpc` on
  `127.0.0.1:7171` from the dev database.
- **`stylance --watch`** (background) — watches `*.module.scss` files and regenerates
  `style/bundle.scss` on each change, enabling CSS-only hot-reload without a full WASM
  rebuild.
- **`trunk serve`** (foreground) — compiles the Leptos WASM bundle, watches for Rust
  source changes, and hot-reloads the page. It proxies `/rpc` to the server.

Open `http://127.0.0.1:1421`. `--port` changes the port, and
`--address 0.0.0.0` serves the LAN. To reseed the database, stop the task,
delete `.dev-db/` and run it again.

A change to the server's own crates needs the task restarted.

### Styles

Global styles are authored in `crates/bc-ui/style/main.scss` and compiled by Trunk automatically — no separate `sass` command needed. Add new global partials by `@use`-ing them in `main.scss`.

Component styles use Stylance (`.module.scss` files). The `stylance --watch` process (started by `mise run dev:web`) recompiles `style/bundle.scss` on change.

To test dark mode during development, add `data-theme="dark"` to the `<html>` element in `index.html` temporarily.

## The Svelte app (`web/`)

`web/` is the app that will replace `bc-ui`. `borrow-checker-server` serves
`bc-ui` until then.

### Running it

```sh
mise run //web:dev
```

The task builds `bc-wasm`, seeds `.dev-db/` if it is absent, starts the server on
`127.0.0.1:7171` and runs Vite in front of it on `http://127.0.0.1:1421`. The QA
pages are at `/__test`. `--address` and `--port` work as they do for `dev:web`.
`--reseed` replaces the database.

### Where a test goes

| The test is about | It goes in | It runs in |
| --- | --- | --- |
| Money, period or query rules | An `rstest` table in `crates/bc-wasm` | `mise run test` |
| A pure TypeScript function | `*.test.ts` beside the module | `mise run //web:test`, in Node |
| One component or page: its states, focus and keys | `*.svelte.test.ts` beside the component, or `page.svelte.test.ts` beside a `+page.svelte` | `mise run //web:test`, in Chromium |
| A flow across pages, a stored effect, layout | `e2e/web/*.spec.ts` | `mise run test:web:svelte` |

A rule tested in one layer is not repeated in the next. A component test stubs
`fetch` and runs the real `bc-wasm`. `lib/testing/Harness.svelte` renders a
component with the stores it reads from context. Vitest's browser is phone-sized
until a test calls `page.viewport`.

Each component and page state has a QA page: a file under
`web/src/routes/__test/pages/`, shown at the same path under `/__test`. Add a
card for it to the index page above, because the layout checks visit only the
pages they can reach by link. A QA page reads fixed values and calls no
command. SvelteKit warns about a file named `page.svelte` or `error.svelte`, so such
a page is an `index.svelte` in a directory of that name.

### Adding a spec to the Svelte run

The Leptos run collects every spec in `e2e/`. The Svelte run collects the files
named in `e2e/svelte-specs.ts`. When a page lands in `web/`:

1. Add its spec files to that list, sorted. Split a file first when some of its
   tests need a page that has not landed.
1. Leave the assertions as they are, because both UIs must pass them.
1. Run `mise run test:web` and `mise run test:web:svelte`.

## Building a release

```sh
mise run build:server
```

Compiles the Leptos frontend for release into `crates/bc-ui/dist-web/`, then
builds `target/release/borrow-checker-server` with that bundle embedded.
[Run the web server](../deploy/server.md) covers installing it.

## Headless component screenshots

Component QA routes under `/__test/component/*` are compiled in under
`debug_assertions` and render from seeded fixtures with no API calls, so they can
be screenshotted without a server.

1. **Regenerate the Stylance bundle first.** `style/bundle.scss` is generated and
   gitignored, so a fresh checkout has a stale copy missing any newly-added
   module classes — and `trunk serve` alone does not run Stylance. Without this
   step the screenshot silently renders with rules missing. Re-run after every
   SCSS edit; Trunk picks up the change automatically.

   ```sh
   cd crates/bc-ui && stylance .
   ```

1. **Serve:** `trunk serve` from `crates/bc-ui` (port 1420).

1. **Shoot:** drive Chrome directly.

   ```sh
   google-chrome-stable --headless=new --disable-gpu --no-sandbox \
     --window-size=1400,900 --virtual-time-budget=8000 \
     --screenshot=/tmp/shot.png http://127.0.0.1:1420/__test/component/<route>
   ```

   For interaction, `puppeteer-core` against the same `executablePath` works;
   add a per-character delay on typing and settle time after each action so
   Leptos reactivity lands before the capture.

When a screenshot looks wrong, check whether the class is applied but the rule
is absent (`getComputedStyle` in `page.evaluate`) — a correct class with a
transparent computed background means the bundle is stale, so return to step 1.

**Limitation: components that call the server on mount show its errors this
way.** With no server behind `trunk serve`, every `/rpc` call fails and the
component renders its error state. Use `mise run dev:web`, which serves the
same `/__test` routes with a server behind them, or the browser suite.

`mise run test:qa` checks every QA route automatically: APCA contrast floors
for the colour tokens, and layout (page overflow, clipped text, content cut
off by a clipping container, render errors) at 375 and 1440 px in both
themes. See `e2e/CLAUDE.md`.

## Notes

- `crates/bc-ui/Trunk.toml` fixes the port of a bare `trunk serve` at
  **1420**. `mise run dev:web` listens on **1421**.
