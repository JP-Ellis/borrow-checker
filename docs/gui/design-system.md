# Design System

## Principles

**Calm shell, loud numbers.** The app chrome (surfaces, borders) is deliberately muted — off-white backgrounds, near-black ink, 1px hairline borders. Monetary values break the calm: monospace, tabular, with negative tracking and semantic colour.

**Syntax for context.** Colour carries meaning, not decoration. Good/warn/bad semantic roles map directly to financial outcomes. Syntax colour roles (keyword, string, number, type, fn, comment) apply to code-like output (log lines, tag paths, CLI output).

**Series for identity.** `--bc-series-1` to `--bc-series-6` tell the series of a report chart apart, and mean nothing else. Use them for fills and lines in a chart, with text in the ink tokens beside them. Assign them through `seriesTokens` (`web/src/lib/reports/chart/colours.ts`), which gives a label one colour across the whole report. A seventh label takes the first colour again, so a chart also names its series in text.

**Mono for chrome, sans for sentences.** Fira Code renders all data, labels, and navigation chrome. Inter Tight appears only for narrative text (page titles, descriptions, help copy).

______________________________________________________________________

## Where to Find Things

| Concern | File |
| --------------------------------------------------------- | -------------------------------------------------- |
| Colour tokens (light + dark + syntax + semantic + series) | `web/src/styles/tokens/_colors.scss` |
| Spacing scale | `web/src/styles/tokens/_spacing.scss` |
| Type ramp + radius | `web/src/styles/tokens/_typography.scss` |
| Breakpoint variables | `web/src/styles/tokens/_breakpoints.scss` |
| Z-index scale | `web/src/styles/tokens/_layout.scss` |
| Motion tokens | `web/src/styles/tokens/_motion.scss` |
| Shell layout (`.console-shell`, `.top-bar`, `.page`) | `web/src/styles/shell/` |
| Shared mixins (focus-ring, button-interactive) | `web/src/styles/mixins/` |

______________________________________________________________________

## Pattern Catalogue

An entry names the file that implements it. An entry marked *not built* is a design target: build it as a Svelte component that follows `component-standards.md`.

### Primitive Components

**Num** — monetary value display. Always monospace, tabular-nums, negative tracking. Colour: `--bc-good` (positive), `--bc-bad` (negative), `--bc-ink` (neutral). A plain one takes the colour of the text around it and has no plus. Implemented: `web/src/lib/components/Num.svelte`.

**TagToken** — inline tag badge. Fira Code, `--bc-radius-tag`. The caller may name a colour token, which colours the text and, at 12 %, the background. The default is `--bc-string`. Implemented: `web/src/lib/components/TagToken.svelte`.

**StatusPill** — coloured pill with dot indicator. Four variants: good/warn/bad/muted. Implemented: `web/src/lib/components/StatusPill.svelte`.

**KbdHint** — keyboard shortcut display. *Not built* as a component: the top bar's ⌘K hint is `.top-bar__kbd`. Use `--bc-radius-kbd`, `--bc-surface`, `--bc-border`, `--bc-font-mono`, `var(--bc-text-eyebrow)`.

### Data Rows

**Account row** — one line of the sidebar's account tree: a chevron when it has sub-accounts, the name, and the balance in compact notation, right-aligned. A negative balance is red. `+N` counts the further commodities. A closed account shows its close date on a second line. Implemented: `web/src/lib/accounts/Sidebar.svelte`.

**Archived note** — says that a figure counts money in archived sub-accounts, which the sidebar does not list. The server decides per commodity. A sidebar row reads `includes archived` on a second line under the name, in the style of its close date, so it needs no hover. The dashboard shows `// includes archived accounts` beside the net, and the register shows it above the column headers. The chart puts `includes archived` in its title, because it covers other dates than the figures. Over a date window, a sub-account counts when it held a balance at the start or moved money within it. One that emptied earlier causes no note. The register also counts movement in any commodity, because it lists those transactions.

**Transaction row** — date (without the year when the period makes it plain), payee with its initial and a reconciliation glyph, tags (TagToken), category, amount (Num) with a second line for the price annotation and the split/unbalanced pills, and the running balance. A click expands the editor below the row. Implemented: `web/src/lib/transactions/TransactionRow.svelte`.

**Budget row** — name, progress bar, actual and target. The bar is 7px on a `--bc-surface-alt` track, from 0 to 125 % of the target with a mark at 100 %. Its stacked segments are in the verdict colour: solid for claimed spend, hatched for unallocated spend. Unbudgeted spend is hatched in `--bc-ink-mute`. Tree indent via `--bc-space-4` per level. Implemented: `web/src/lib/budget/BudgetRow.svelte`.

### Cards

**Card shell** — `--bc-radius-card` border-radius, `--bc-surface` background, `1px solid --bc-border` border, `--bc-space-6` padding.

**Attention mark** — a `!` named `needs attention`, in the colour of the text beside it. It says without colour what a `warn` or `bad` tone says. Implemented: `web/src/lib/components/AttentionMark.svelte`.

**Stat card** — a compact card on `--bc-bg`: an eyebrow label (`--bc-text-eyebrow`, `--bc-ink-dim`), a value (`--bc-text-section`), an optional attention mark after it, and an optional second line. Implemented: `web/src/lib/components/StatCard.svelte`.

**Sparkline** — a 52px chart of inflow (`--bc-good`) and outflow (`--bc-bad`, dashed) over time, with a readout of the point under the pointer. Implemented: `web/src/lib/components/Sparkline.svelte`.

### Reports

A report plugin returns a document of typed blocks, and a component in `web/src/lib/reports/` draws each kind. Every string in the document is rendered as text. `cellText` words a cell. It gives a negative amount its sign and a positive one none.

**Report list** — a grid of cards on `--bc-surface`, one per saved report, with its title, its name and its description. The whole card is the link. Implemented: `web/src/lib/reports/ReportList.svelte`.

**Report page** — a link to the list, the title, the parameters, the warnings and then the sections. A key in the address that the report did not use is named above the document. A hidden status line tells a screen reader the title after each run. Implemented: `web/src/lib/reports/ReportView.svelte`.

**Report stats** — a stat card per headline figure. A missing figure is a dash, and an attention mark follows a `warn` or `bad` one. Implemented: `web/src/lib/reports/ReportStats.svelte`.

**Report table** — figures are mono and right-aligned. A row's tone colours its text, its account label and its button included. `warn` and `bad` add an attention mark after the label in the first cell. On a phone the cells stand closer together. A table that is still wider than the page scrolls sideways, has a shadow on each edge that hides more of it, and takes the focus, so that the arrow keys scroll it. A row that names a transaction group has an underlined button in its first cell. Implemented: `web/src/lib/reports/ReportTable.svelte`.

**Report note** — a line of text in the colour of its tone, with an attention mark before `warn` and `bad`. Implemented: `web/src/lib/reports/ReportNote.svelte`.

**Report chart** — bars, lines, areas, a pie or a split bar on `--bc-surface`, drawn as SVG with HTML labels. A 2px gap in the surface colour parts fills that touch. A share below 1.5% is drawn larger so that it shows, and the legend gives its true percentage. An untitled pie or split bar takes its series' name. A line has dashes of its own, and the legend names every series or share in the order it is drawn. A folded "Data" table holds the figures. Labels under the axis thin out to fit, and a plot with more bars than fit scrolls sideways under the same shadows as a table. A chart with no series, no points or only zeros says `// nothing to plot`. Implemented: `web/src/lib/reports/chart/ReportChart.svelte`.

**Report transactions** — groups of transaction rows under headings that fold. A heading has the label, the count and the total, and a long label wraps beside the total. A group without transactions says `// no transactions` and cannot open. Its heading still takes the focus, because a table row can lead to it. A row leads with the figure that the report counts, or a dash when there is none, and opens the editor. That figure is plain, as the heading's is. When a save takes the row out of its group, the focus goes from the editor to the group's heading. An item's note is a line beneath its row. Implemented: `web/src/lib/reports/ReportTransactions.svelte`.

**Report parameters** — a labelled control per parameter, in the order the report asks for them. The parameter's label stands above its control, followed by `default` while no value is given and the default is in effect, or by `needs a value` when a required one has none. A `use default` button removes a given value that has a default, and `clear` an optional one that has none. A range shows its first and last day. A day picked in the calendar is given at once, and a typed one on Enter or when the focus leaves. A range that is half filled or ends before it starts says so beneath its boxes and is not given. The form stays usable while the report runs. A value that is no longer on offer still shows. Implemented: `web/src/lib/reports/ReportParams.svelte`.

**Report section** — a run of blocks, which folds when it has a title. Implemented: `web/src/lib/reports/ReportSection.svelte`.

### Navigation

**Top bar** — 52px fixed height. Logo mark (24px square, `--bc-accent` fill), wordmark (mono, label weight), tab strip (`.top-bar__tab` / `.top-bar__tab--active`), active filter chips, a "New transaction" button (`--bc-accent` fill), search trigger (280px, shrinking to 160px beside the chips; ⌘K hint), avatar (28px circle). Below 1280px the new-transaction button shrinks to its `+`. Below 1024px the filter chips fold into one `N ▾` chip that opens them in a popover, search shrinks to a 30px icon, and the avatar hides. Below 768px the wordmark hides, and import, reports, plugins and settings move into a `⋯` menu. Implemented: `web/src/lib/shell/TopBar.svelte`, with its styles in `web/src/styles/shell/_top-bar.scss`.

**Command palette** — full-screen overlay at `z-index: 900`, `--bc-surface` panel `--bc-space-9` from the top, at most 560px wide. A text-first query input highlights the query as it is typed. A hint line below it shows errors and describes the term at the caret. A suggestion dropdown completes the token at the caret, with keyboard navigation. Inside a text key's value, it offers the values that key already holds, those starting with the typed text first, then the most used. Implemented: `web/src/lib/shell/CommandPalette.svelte`. Its highlighting, suggestions and keys come from `bc-wasm` (`crates/bc-wasm/src/palette.rs`).

**New-transaction overlay** — modal at the palette's layer (`z-index: 900`), a `--bc-surface` dialog at most 960px wide holding the transaction editor's new mode. Focus is trapped inside and returns to the opener on close. Escape, a backdrop click or discard closes it. The top bar's "New transaction" button opens it blank; a budget detail opens it seeded with the budget's account. Implemented: `web/src/lib/transactions/NewTransactionOverlay.svelte`.

### Log and Output

**Log line** — timestamp (mono, mute, ISO), level badge (StatusPill variant), message (mono, ink). *Not built.* Monospace grid alignment: timestamp fixed-width, message wraps.

______________________________________________________________________

## Best Practices

1. Numbers are the loudest element on any surface — never reduce their contrast.
1. One border weight everywhere: `1px solid var(--bc-border)`. Use `--bc-border-strong` only for active/focus states.
1. Colour signals meaning. Don't use `--bc-good` for decorative green.
1. Mono for data and chrome; sans for sentences and headings.
1. Calm shell, dense data — keep surfaces muted so numbers pop.
1. Expand inline, not in modals, for transaction detail and split views.
1. CLI tone in empty states and help copy — direct, imperative, no marketing language.
1. ⌘K opens the command palette from every page. It edits the global filter.
1. Use invented data in QA pages: plausible AUD amounts, ISO-8601 dates, real shop and bank names. Never use a real person's records.
1. Both light and dark modes ship together. The app follows the system's setting. `data-theme` on `<html>` overrides it.
