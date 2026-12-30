# Web UI — Development Guide

## Prerequisites

Install all tooling via [mise](https://mise.jdx.dev/):

```sh
mise install
```

This installs the Rust toolchain and all other required tools declared in
`mise.toml`.

## Running in development mode

```sh
mise run dev:web
```

This builds `bc-wasm`, seeds `.dev-db/borrow-checker.db` if it is absent, then
runs two processes:

- **`borrow-checker serve`** (background) — answers `/rpc`, `/uploads` and
  `/auth` on `127.0.0.1:7171` from the dev database.
- **Vite** (foreground) — serves the app from `web/`, hot-reloads it, and proxies
  `/rpc`, `/uploads` and `/auth` to the server.

Open `http://127.0.0.1:1421`. The QA pages are at `/__test`. `--port` changes the
port, and `--address 0.0.0.0` serves the LAN. `--reseed` replaces the database.

To try sign-in, set `[server.auth] public-url` to Vite's own origin, such as
`http://127.0.0.1:1421`. The provider then sends the browser back through Vite,
and the cookie belongs to the origin that serves the app.
`dev:web` sets `XDG_CONFIG_HOME` to `.dev-db/config`, so put `[server.auth]` in
`.dev-db/config/borrow-checker/config.toml`.

A change to a Rust crate, `bc-wasm` included, needs the task restarted.

Global styles are in `web/src/styles/`. A component's styles are in its own
`<style lang="scss">`.

The app follows the system's light or dark setting. To see the other theme, change
the setting in the browser's developer tools, or press the theme button on a QA
page.

## Where a test goes

| The test is about | It goes in | It runs in |
| --- | --- | --- |
| Money, period or query rules | An `rstest` table in `crates/bc-wasm` | `mise run test` |
| A pure TypeScript function | `*.test.ts` beside the module | `mise run //web:test`, in Node |
| One component or page: its states, focus and keys | `*.svelte.test.ts` beside the component, or `page.svelte.test.ts` beside a `+page.svelte` | `mise run //web:test`, in Chromium |
| A flow across pages, a stored effect, layout | `e2e/web/*.spec.ts` | `mise run test:web` |

A rule tested in one layer is not repeated in the next. A component test stubs
`fetch` and runs the real `bc-wasm`. `lib/testing/Harness.svelte` renders a
component with the stores it reads from context. Vitest's browser is phone-sized
until a test calls `page.viewport`.

Each component and page state has a QA page: a file under
`web/src/routes/__test/pages/`, shown at the same path under `/__test`. Add a
card for it to the index page above, because the layout checks visit only the
pages they can reach by link. A QA page reads fixed values and calls no
command. SvelteKit warns about a file named `page.svelte` or `error.svelte`, so
such a page is an `index.svelte` in a directory of that name.

## Building a release

```sh
mise run build:server
```

Builds the app into `web/build/`, then builds `target/release/borrow-checker`
with it embedded.
[Run the web server](../deploy/server.md) covers installing it.

## QA page checks

`mise run test:qa` checks every QA page automatically: APCA contrast floors
for the colour tokens, and layout (page overflow, clipped text, content cut
off by a clipping container, render errors) at 375 and 1440 px in both
themes. See `e2e/CLAUDE.md`.

To screenshot one, run `mise run dev:web` and drive Chrome directly:

```sh
google-chrome-stable --headless=new --disable-gpu --no-sandbox \
  --window-size=1400,900 --virtual-time-budget=8000 \
  --screenshot=target/shot.png http://127.0.0.1:1421/__test/component/<route>
```
