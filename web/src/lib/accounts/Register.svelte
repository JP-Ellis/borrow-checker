<script lang="ts">
import { onDestroy, onMount, tick, untrack } from 'svelte';
import type { AccountNode, Posting } from '#lib/api/generated/contract.ts';
import ErrorBanner from '#lib/components/ErrorBanner.svelte';
import WindowNav from '#lib/components/WindowNav.svelte';
import { useFilter } from '#lib/stores/filter.svelte.ts';
import { useToasts } from '#lib/stores/toasts.svelte.ts';
import type { Saved } from '#lib/transactions/editor.svelte.ts';
import TransactionRow from '#lib/transactions/TransactionRow.svelte';
import { latestWindow } from '#lib/url-state.ts';
import { periodWindow, queryFacts, windowLabel } from '#lib/wasm.ts';
import { balanceAxes, balanceOf, modeLabel } from './balance-mode.ts';
import { BalanceColumn } from './preferences.svelte.ts';
import type { RegisterPages } from './register-pages.svelte.ts';
import { windowYear } from './register-query.ts';
import { captureAnchors, restoreAnchor, revealRow, scrollUpTo } from './register-scroll.ts';

interface Props {
  register: Omit<RegisterPages, 'scope' | 'refetch'>;
  /** What to say about `register.error`. */
  failure: string | undefined;
  /** Every account. */
  nodes: readonly AccountNode[];
  /** The accounts whose postings make up the rows' amounts. */
  focalAccounts: ReadonlySet<string>;
  /** Moves the window to the latest matching transaction. */
  latest: { run: () => void; busy: boolean };
  /** The element that scrolls the rows. */
  scroller: HTMLElement;
}

/**
 * One account's transactions, newest first, with the controls of the window
 * and the balance column. Mount one per account. It opens the transaction the
 * URL names once its rows settle.
 */
const { register, failure, nodes, focalAccounts, latest, scroller }: Props = $props();

const filter = useFilter();
const toasts = useToasts();
const balances = new BalanceColumn();

const rows = $derived(register.rows);
const settled = $derived(!register.busy && register.current);
const facts = $derived(queryFacts(filter.filter.query ?? ''));
const year = $derived(windowYear(filter.window));
const axes = $derived(balanceAxes(rows, balances.mode));
const count = $derived.by(() => {
  if (!register.current) return '—';
  return register.more ? `${rows.length} / ${register.total}` : `${register.total}`;
});

let element: HTMLElement;
/** The transaction under the keyboard cursor. */
let selected = $state<string | null>(null);
let expanded = $state<string | null>(null);

function isFocal({ account }: Posting): boolean {
  return focalAccounts.has(account.id);
}

function toggle(id: string) {
  expanded = expanded === id ? null : id;
  selected = id;
}

function isLoaded(id: string | null): boolean {
  return rows.some((row) => row.transaction.id === id);
}

// An id whose row has gone must not act if the row comes back.
$effect(() => {
  if (!settled) return;
  if (!isLoaded(selected)) selected = null;
  if (!isLoaded(expanded)) expanded = null;
});

// MARK: Saves

let mounted = true;
onDestroy(() => (mounted = false));
/** A save that warned, until the rows have reloaded. */
let warned = $state.raw<Saved>();

function onsaved(saved: Saved) {
  if (mounted) {
    warned = saved.warnings.length > 0 ? saved : undefined;
    sayIfOutside(saved);
  } else if (saved.warnings.length > 0) {
    showWarnings(saved);
  }
}

// An open editor shows the warnings itself. A closed one cannot.
$effect(() => {
  if (warned === undefined || !settled) return;
  if (expanded !== warned.id || !isLoaded(warned.id)) showWarnings(warned);
  warned = undefined;
});

function showWarnings({ warnings }: Saved) {
  const lines = ['Transaction saved with warnings', ...warnings.map(({ text }) => text)];
  toasts.pushSticky('warn', lines.join('\n'));
}

/** Says where a transaction went when its new date is not in the window. */
function sayIfOutside({ date }: Saved) {
  const { window } = filter;
  if (window.kind === 'all_time' || facts.sets_dates) return;
  const { period, start } = window;
  const shown = periodWindow(period, start);
  if (date >= shown.start && date < shown.until) return;
  toasts.push(
    'warn',
    `Transaction saved on ${date} — outside the current view (${windowLabel(period, start)}).`,
    { label: 'View', onActivate: () => filter.setWindow(latestWindow(period, date), 'replace') },
  );
}

// MARK: Scroll

onMount(() => scrollUpTo(scroller, element));

$effect.pre(() => {
  void rows;
  const anchors = untrack(() => captureAnchors(scroller, expanded));
  void tick().then(() => restoreAnchor(scroller, anchors));
});

// MARK: Linked transaction

$effect(() => {
  const id = filter.tx;
  if (id === null || !settled) return;
  untrack(() => {
    if (isLoaded(id)) {
      expanded = id;
      selected = id;
      void tick().then(() => revealRow(element, id));
    }
    filter.clearTx();
  });
});

// MARK: Loading

const waiting = $derived(register.busy && rows.length === 0);
/** Shown late, so a fast reply goes straight to rows. */
let showLoading = $state(false);
$effect(() => {
  if (!waiting) return;
  const timer = setTimeout(() => (showLoading = true), 150);
  return () => {
    clearTimeout(timer);
    showLoading = false;
  };
});

// MARK: Keyboard

function onkeydown(event: KeyboardEvent) {
  // A focused row has already toggled itself on Enter.
  if (event.defaultPrevented || rows.length === 0) return;
  const target = event.target as HTMLElement;
  if (target.isContentEditable || target.closest('input, textarea, select') !== null) return;

  switch (event.key) {
    case 'j':
    case 'ArrowDown':
      if (selected === rows.at(-1)?.transaction.id) register.extend('button');
      step(1);
      break;
    case 'k':
    case 'ArrowUp':
      step(-1);
      break;
    case 'Enter':
      if (target.closest('button, a') !== null) return;
      if (selected !== null) toggle(selected);
      break;
    case 'Escape':
      expanded = null;
      break;
    default:
      return;
  }
  event.preventDefault();
}

/** Moves the cursor within the loaded rows. With no cursor, it goes to the first. */
function step(by: 1 | -1) {
  const at = rows.findIndex((row) => row.transaction.id === selected);
  const to = at === -1 ? 0 : Math.min(Math.max(at + by, 0), rows.length - 1);
  selected = rows[to]?.transaction.id ?? null;
}
</script>

<!-- The focused register takes j, k, the arrows, Enter and Escape. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<section
  bind:this={element}
  class="register"
  style:--bc-date-col={year === null ? '80px' : '44px'}
  data-balance={balances.mode === 'off' ? 'hidden' : 'shown'}
  aria-label="transaction register"
  aria-busy={register.busy}
  // biome-ignore lint/a11y/noNoninteractiveTabindex: it takes the keys above.
  tabindex="0"
  {onkeydown}
>
  <div class="header">
    <WindowNav
      window={filter.window}
      onchange={(window, history) => filter.setWindow(window, history)}
      {latest}
      compact
      disabled={facts.sets_dates}
    />
    <span class="reg_title">
      register<span class="bracket">[</span><span class="count">{count}</span
      ><span class="bracket">]</span>
    </span>
    <button
      type="button"
      class="mode_btn"
      data-testid="balance-mode"
      onclick={() => balances.cycle()}
    >
      {modeLabel(balances.mode, facts.membership !== null)}
    </button>
  </div>

  <div class="col_headers">
    <span class="col_date">date</span>
    <span>payee</span>
    <span class="col_category">category</span>
    <span class="col_amt">amount</span>
    <span class="col_balance">balance</span>
    <span></span>
  </div>

  {#if failure !== undefined && !register.current}
    <div class="failure">
      <ErrorBanner
        message={rows.length === 0
          ? failure
          : `${failure}. The rows below are from the view before this one.`}
      />
    </div>
  {/if}
  {#if showLoading}
    <div class="placeholder" role="status">loading…</div>
  {:else if settled && rows.length === 0}
    <div class="placeholder" role="status">
      {filter.window.kind === 'period' ? '// no transactions in this period' : '// no transactions'}
    </div>
  {/if}

  <div class={['rows', !register.current && 'stale']}>
    {#each rows as row (row.transaction.id)}
      {const amount = $derived(balanceOf(row, balances.mode))}
      {const axis = $derived(amount && axes.get(amount.currency_code))}
      <TransactionRow
        {row}
        {nodes}
        {isFocal}
        balance={amount && axis ? { amount, axis } : null}
        {year}
        selected={selected === row.transaction.id}
        expanded={expanded === row.transaction.id}
        ontoggle={() => toggle(row.transaction.id)}
        {onsaved}
      />
    {/each}
  </div>

  {#if register.more}
    <button
      type="button"
      class="load_more"
      data-testid="load-more"
      disabled={register.busy}
      onclick={() => register.extend('button')}
    >
      {#if register.busy}
        loading…
      {:else}
        {register.error ? 'retry' : 'load more'} · {register.total - rows.length} remaining
      {/if}
    </button>
  {/if}
</section>

<style lang="scss">
.register {
  container: txlist / inline-size;
  outline: none;
}

.header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: var(--bc-space-4) var(--bc-space-7);
  border-bottom: 1px solid var(--bc-border);
  background: var(--bc-surface);
  position: sticky;
  top: var(--bc-account-bar-height); /* directly below the account bar */
  z-index: 1; /* under the account bar's --bc-z-raised */
}

.reg_title {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-body);
  color: var(--bc-fn);
}

.bracket { color: var(--bc-ink-dim); }
.count   { color: var(--bc-number, var(--bc-warn)); }

.col_headers {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 110px 20px;
  gap: var(--bc-space-3);
  padding: var(--bc-space-2) var(--bc-space-7);
  border-bottom: 1px solid var(--bc-border);
  background: var(--bc-surface-accent);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-eyebrow);
  color: var(--bc-ink-soft);
  text-transform: uppercase;
  letter-spacing: 0.08em;
}

.col_amt  { text-align: right; }

.col_date,
.col_category,
.col_balance { display: none; }

.mode_btn {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  padding: var(--bc-space-1) var(--bc-space-3);
  border: 1px solid var(--bc-border);
  border-radius: var(--bc-radius-control);
  background: var(--bc-surface-accent);
  color: var(--bc-ink-soft);
  cursor: pointer;
}

/* The tiers match the rows', in `TransactionRow.svelte`. Below 420px only the
   payee and amount labels remain. */
@container txlist (min-width: 420px) {
  .col_headers { grid-template-columns: var(--bc-date-col, 40px) minmax(0, 1fr) 110px 20px; }
  .col_date { display: block; }
}

@container txlist (min-width: 560px) {
  .col_headers { grid-template-columns: var(--bc-date-col, 40px) minmax(0, 1fr) 110px 150px 20px; }
  .col_balance { display: block; text-align: right; }
  [data-balance='hidden'] .col_headers { grid-template-columns: var(--bc-date-col, 40px) minmax(0, 1fr) 110px 20px; }
  [data-balance='hidden'] .col_balance { display: none; }
}

@container txlist (min-width: 760px) {
  .col_headers { grid-template-columns: var(--bc-date-col, 40px) 2fr 1fr 110px 150px 20px; }
  .col_category { display: block; }
  [data-balance='hidden'] .col_headers { grid-template-columns: var(--bc-date-col, 40px) 2fr 1fr 110px 20px; }
}

.failure { padding: var(--bc-space-4) var(--bc-space-7); }

/* Rows of the previous filter or window. The delay spares a fast reply the
   flicker. */
.stale {
  opacity: 0.4;
  transition: opacity var(--bc-duration-fast) var(--bc-ease-out) 150ms;
}

.load_more {
  display: block;
  width: 100%;
  padding: var(--bc-space-3);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  color: var(--bc-ink-soft);
  background: var(--bc-surface-accent);
  border: 0;
  border-bottom: 1px solid var(--bc-border);
  cursor: pointer;
  &:disabled { cursor: progress; opacity: 0.6; }
}

.placeholder {
  padding: var(--bc-space-3);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  color: var(--bc-ink-soft);
}
</style>
