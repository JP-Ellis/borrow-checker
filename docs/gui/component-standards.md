# Component Standards

> Read after `architecture.md`. These are the conventions of `web/` that one
> component does not show. [Where a test goes](development.md#where-a-test-goes)
> covers tests and QA pages.

## File Layout

```
web/src/
  routes/           — one directory per page, and the `/__test` QA pages
  lib/shell/        — top bar and command palette
  lib/components/   — components that several pages use
  lib/<page>/       — components of one page
  lib/stores/       — state read from context
  lib/testing/      — fixtures and the test harness
  styles/           — global SCSS: tokens, base, mixins, shell, utilities
```

A component starts in the directory of the page that uses it. Move it to
`lib/components/` when a second page needs it.

A file's extension says what it holds:

| File | Holds |
| --- | --- |
| `*.svelte` | Markup, and the state that only this markup needs |
| `*.svelte.ts` | State with rules of its own, as a class or a function that uses runes |
| `*.ts` | Pure functions, tested in Node |

## Loaders and Views

A `+page.svelte` or a `*Section.svelte` loads data and gives it to a view. The
view takes everything through its props. A QA page or a test can then show any
state of the view without a server. `BackupSection.svelte` loads for
`Backup.svelte`, and `CurrenciesSection.svelte` for `Currencies.svelte`.

Edits that wait for Save are a class in a `.svelte.ts` file, such as
`CurrencyDrafts`. It holds only what the user changed, so a reload of the list
keeps every edit.

## Loading Data

`resource(key, load)` in `web/src/lib/resource.svelte.ts` runs a read command
and repeats it when the key changes:

```ts
const stats = resource(
  () => ({ args: statsArgs(query, window), writes: writes.value }),
  async ({ args }) => (await call('get_account_stats', args)).value,
);
```

- Call it while the component initialises.
- Put everything the request depends on in the key. Keys compare by their JSON.
- Return `undefined` from the key to load nothing.
- `value` stays while a new key loads and after a failure. It can therefore
  answer the previous key. Compare `valueKey` with the current key before you
  show a figure under a new heading.
- Put `useWriteEpoch().value` in the key of a page's data. The page then reloads
  after a write made outside it, such as in the new-transaction overlay.
- Call `refetch()` when the window regains focus, if another window could have
  changed the data.

`current(args, run)` in `web/src/lib/requests.svelte.ts` does the last three: it
reloads after a write and on focus, and its `value` is `undefined` until the
reply for the present arguments arrives.

A list that grows a page at a time has its own class, because a resource
replaces its value. `web/src/lib/accounts/register-pages.svelte.ts` holds the
register's rows.

While data loads, set `aria-busy` and dim the last value. When there is no last
value, show a `SkeletonBar` or a line of text. An empty list has its own text,
so that it never looks like a failure or a load.

## Writing Data

A component shows a change once the server has confirmed it. No update is
optimistic.

1. Disable the control while the command runs, so that a second press sends
   nothing.
1. On success, call `writes.bump()`. Refresh each store the write can change,
   such as the catalog after an account is renamed.
1. On failure, show the message beside the control and keep what the user typed.

`ApiError.mayHaveRun` is true when no answer arrived. Say that the change may
have been made, and do not send it again by itself.

A command can finish after the user has left the page. `onDestroy` sets a flag,
and a failure that arrives later goes to `toasts.pushSticky`.
`web/src/lib/account-lifecycle/write.svelte.ts` is a short example of all of
this.

`asApiError(cause)` turns any rejection into an `ApiError`. `ErrorBanner` shows
one inline. `loadErrorText` words a failed load, and quotes the part of the
filter at fault when the server refused the filter.

## Stores

A store in `web/src/lib/stores/` is a context with a `use…` and a `provide…`
function. `Shell.svelte` provides every store. A test or a QA page provides only
the ones its component reads.

The filter and the period are in the URL, and `FilterStore` reads them from
there. Build a link to a page that reads them with `filter.href(path)`, which
keeps both.

## Money and Dates

An amount is a `DecimalString`, and it stays a string. Arithmetic, comparison
and formatting go through `bc-wasm`, imported from `#lib/wasm.ts`. Biome rejects
`Number` and `parseFloat`. `fraction`, `chartScale` and `chartShares` return
floats, for the width of a bar and the shapes of a chart only.

`Num` shows an amount, coloured by its sign. For plain text, call `formatAmount`
with what `displayMetaFor` returns for the currency.

## Styles

A component's styles are in its own `<style lang="scss">`, which Svelte scopes
to it. Class names are `snake_case`. The global shell styles use
`.top-bar__tab--active`, because no scope keeps those names apart.

`web/src/styles/` is on the Sass load path:

```scss
@use 'mixins/focus';
@use 'tokens/breakpoints' as bp;

.actions {
  @media (max-width: #{bp.$bp-md - 1px}) { display: none; }

  &:focus-visible { @include focus.focus-ring; }
}
```

A partial such as `budget/_columns.scss` holds the styles that several
components of one page share.

### Tokens

Colours, spacing, radii and font sizes come from the `--bc-*` custom properties
in `web/src/styles/tokens/`. Two kinds of value are written out:

- A size that belongs to one component, such as a column width or a bar height.
- The black of a shadow or of an overlay's backdrop, which is the same in both
  themes.

Pass a colour to a component as the name of a token, as `TagToken` does with
`tone`.

### Breakpoints

Use `@media` with a `$bp-*` variable when the layout depends on the window. Use
`@container` when it depends on the width that the sidebar and the page leave.

**A variable in a `@container` condition needs `#{…}`.** Sass copies the
condition as it stands, so `(min-width: bp.$bp-md)` reaches the browser as those
words and never matches. The build gives no error. In `@media`, Sass evaluates
the variable with or without `#{…}`. The transaction list and form name their
widths in pixels: 420, 560 and 760.

### Responsive Grids

A list draws its header and each of its rows as separate grids. They line up
only while all of them have the same columns.

- Give the main text column `minmax(0, 1fr)`, so that long text is cut off
  instead of widening the grid.
- Give amount columns a fixed width. With `auto`, each row would size its own.
- When a narrow layout drops a column, set `display: none` on its cell in the
  same condition that removes it from `grid-template-columns`. A cell left in
  place moves every cell after it.
- Change the header and the rows together. Where both can include one mixin, as
  in `budget/_columns.scss`, they cannot differ.

## Accessibility Baseline

- Use the element for the job: `<button>`, `<a>`, `<nav>`, `<main>`
  or a `popover`. A Biome or Svelte accessibility rule that is wrong for one line
  gets a `biome-ignore` with the reason.
- Put `aria-label` on a control that shows only an icon.
- Put `role="status"` or `aria-live="polite"` on text that changes by itself,
  and `role="alert"` on a failure.
- A list box keeps the focus in its input and names the current option with
  `aria-activedescendant`. ↑ and ↓ move, Enter picks and Escape closes.
