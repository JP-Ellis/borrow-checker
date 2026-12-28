# Design System

## Principles

**Calm shell, loud numbers.** The app chrome (surfaces, borders) is deliberately muted — off-white backgrounds, near-black ink, 1px hairline borders. Monetary values break the calm: monospace, tabular, with negative tracking and semantic colour.

**Syntax for context.** Colour carries meaning, not decoration. Good/warn/bad semantic roles map directly to financial outcomes. Syntax colour roles (keyword, string, number, type, fn, comment) apply to code-like output (log lines, tag paths, CLI output).

**Mono for chrome, sans for sentences.** Fira Code renders all data, labels, and navigation chrome. Inter Tight appears only for narrative text (page titles, descriptions, help copy).

______________________________________________________________________

## Where to Find Things

| Concern | File |
| ---------------------------------------------------- | -------------------------------------------------- |
| Colour tokens (light + dark + syntax + semantic) | `crates/bc-ui/style/tokens/_colors.scss` |
| Spacing scale | `crates/bc-ui/style/tokens/_spacing.scss` |
| Type ramp + radius | `crates/bc-ui/style/tokens/_typography.scss` |
| Breakpoint variables | `crates/bc-ui/style/tokens/_breakpoints.scss` |
| Z-index scale | `crates/bc-ui/style/tokens/_layout.scss` |
| Motion tokens | `crates/bc-ui/style/tokens/_motion.scss` |
| Shell layout (`.console-shell`, `.top-bar`, `.page`) | `crates/bc-ui/style/shell/` |
| Shared mixins (focus-ring, truncate, respond-above) | `crates/bc-ui/style/mixins/` |

______________________________________________________________________

## Pattern Catalogue

These patterns are the design target. Each entry marks whether it is implemented; build the unmarked ones as Leptos components with co-located `.module.scss` files following the conventions in `component-standards.md`.

### Primitive Components

**Num** — monetary value display. Always monospace, tabular-nums, negative tracking. Colour: `--bc-good` (positive), `--bc-bad` (negative), `--bc-ink` (neutral). Implemented: `components/num/`.

**TagToken** — inline tag badge. Fira Code, `--bc-radius-tag`, no background by default (caller provides context colour). Implemented: `components/tag_token/`.

**StatusPill** — coloured pill with dot indicator. Four variants: good/warn/bad/muted. Implemented: `components/status_pill/`.

**KbdHint** — keyboard shortcut display. Use `--bc-radius-kbd`, `--bc-surface`, `--bc-border`, `--bc-font-mono`, `var(--bc-text-eyebrow)`.

### Data Rows

**Account row** — institution logo (24px circle), account name (sans, label weight), masked number (mono, mute), balance (Num component, right-aligned). Separator: 1px `--bc-border`.

**Archived note** — says that a figure counts money in archived sub-accounts, which the sidebar does not list. The server decides per commodity. A sidebar row reads `includes archived` on a second line under the name, in the style of its close date, so it needs no hover. The dashboard shows `// includes archived accounts` beside the net, and the register shows it above the column headers. The chart puts `includes archived` in its title, because it covers other dates than the figures. Over a date window, a sub-account counts when it held a balance at the start or moved money within it. One that emptied earlier causes no note. The register also counts movement in any commodity, because it lists those transactions.

**Transaction row** — date (mono, mute, ISO format), description (sans), category tag (TagToken), amount (Num) with a second line under the amount for the price annotation and the split/unbalanced pills. Expandable inline for split transactions.

**Envelope row** — envelope name (sans), allocated/spent bar (full-width, 7px, `--bc-surface-alt` track, 0–125 % of target with a mark at 100 %; stacked segments in the verdict colour, solid for claimed spend, hatched for unallocated and unbudgeted), remaining amount (Num, right-aligned). Tree indent via `--bc-space-4` per level.

### Cards and KPI Tiles

**Card shell** — `--bc-radius-card` border-radius, `--bc-surface` background, `1px solid --bc-border` border, `--bc-space-6` padding.

**KPI tile** — card shell containing: eyebrow label (Fira Code, `--bc-text-eyebrow`, `--bc-ink-mute`), large value (Num, `--bc-text-page-title` or `--bc-text-section`), optional sparkline (48px tall, `--bc-accent` stroke).

### Navigation

**Top bar** — 52px fixed height. Logo mark (24px square, `--bc-accent` fill), wordmark (mono, label weight), tab strip (`.top-bar__tab` / `.top-bar__tab--active`), active filter chips, a "New transaction" button (`--bc-accent` fill), search trigger (280px, shrinking to 160px beside the chips; ⌘K hint), avatar (28px circle). Below 1280px the new-transaction button shrinks to its `+`. Below 1024px the filter chips fold into one `N ▾` chip that opens them in a popover, search shrinks to a 30px icon, and the avatar hides. Below 768px the wordmark hides, and import, reports, plugins and settings move into a `⋯` menu. All implemented in `style/shell/_top-bar.scss`.

**Command palette** — full-screen overlay at `z-index: 900`, `--bc-surface` panel `--bc-space-9` from the top, at most 560px wide. A text-first query input highlights the query as it is typed. A hint line below it shows errors and describes the term at the caret. A suggestion dropdown completes the token at the caret, with keyboard navigation. Inside a text key's value, it offers the values that key already holds, those starting with the typed text first, then the most used. Implemented: `src/shell/palette.rs`, and `web/src/lib/shell/CommandPalette.svelte` in the Svelte app. Both take their behaviour from `bc_wasm::palette`.

**New-transaction overlay** — modal at the palette's layer (`z-index: 900`), a `--bc-surface` dialog at most 960px wide holding the transaction editor's new mode. Focus is trapped inside and returns to the opener on close. Escape, a backdrop click or discard closes it. The top bar's "New transaction" button opens it blank; a budget detail opens it seeded with the budget's account. Implemented: `components/new_transaction/`.

### Log and Output

**Log line** — timestamp (mono, mute, ISO), level badge (StatusPill variant), message (mono, ink). Monospace grid alignment: timestamp fixed-width, message wraps.

______________________________________________________________________

## Best Practices

1. Numbers are the loudest element on any surface — never reduce their contrast.
1. One border weight everywhere: `1px solid var(--bc-border)`. Use `--bc-border-strong` only for active/focus states.
1. Colour signals meaning. Don't use `--bc-good` for decorative green.
1. Mono for data and chrome; sans for sentences and headings.
1. Calm shell, dense data — keep surfaces muted so numbers pop.
1. Expand inline, not in modals, for transaction detail and split views.
1. CLI tone in empty states and help copy — direct, imperative, no marketing language.
1. ⌘K is universal — every action reachable from the command palette.
1. Use real mock data in stubs: AUD amounts, ISO-8601 dates, realistic institution names.
1. Both light and dark modes ship together — test derived tokens with `[data-theme="dark"]` on `<html>`.
