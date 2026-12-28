<script lang="ts">
import { onDestroy, onMount, tick, untrack } from 'svelte';
import { on } from 'svelte/events';
import type { AccountNode, AccountRef, Posting } from '#lib/api/generated/contract.ts';
import ErrorBanner from '#lib/components/ErrorBanner.svelte';
import WindowNav from '#lib/components/WindowNav.svelte';
import { useFilter } from '#lib/stores/filter.svelte.ts';
import { useToasts } from '#lib/stores/toasts.svelte.ts';
import { useTransactionLink } from '#lib/stores/transaction-link.ts';
import type { Saved } from '#lib/transactions/editor.svelte.ts';
import NewTransaction from '#lib/transactions/NewTransaction.svelte';
import { type SaveWarning, warningsText } from '#lib/transactions/save-text.ts';
import TransactionRow from '#lib/transactions/TransactionRow.svelte';
import { latestWindow } from '#lib/url-state.ts';
import { periodWindow, queryFacts, windowLabel } from '#lib/wasm.ts';
import ArchivedNote from './ArchivedNote.svelte';
import { balanceAxes, balanceOf, modeLabel } from './balance-mode.ts';
import { BalanceColumn } from './preferences.svelte.ts';
import type { RegisterPages } from './register-pages.svelte.ts';
import { windowYear } from './register-query.ts';
import { captureAnchors, restoreAnchor, revealRow, scrollUpTo } from './register-scroll.ts';

interface Props {
  register: Omit<RegisterPages, 'refetch'>;
  /** What to say about `register.error`. */
  failure: string | undefined;
  /** The account, which a new transaction starts in. */
  node: AccountRef;
  /** Every account. */
  nodes: readonly AccountNode[];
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
const { register, failure, node, nodes, latest, scroller }: Props = $props();

const filter = useFilter();
const toasts = useToasts();
const link = useTransactionLink();
const balances = new BalanceColumn();

const rows = $derived(register.rows);
const focalAccounts = $derived(new Set(register.accounts));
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
/** The open transaction, with what a save elsewhere raised about it. */
let expanded = $state.raw<{ id: string; warnings: readonly SaveWarning[] } | null>(null);

function isFocal({ account }: Posting): boolean {
  return focalAccounts.has(account.id);
}

function toggle(id: string) {
  expanded = expanded?.id === id ? null : { id, warnings: [] };
  selected = id;
}

/** Opens the row of `id` on `warnings` and scrolls to it. */
function open(id: string, warnings: readonly SaveWarning[]) {
  expanded = { id, warnings };
  selected = id;
  void tick().then(() => revealRow(element, id));
}

function isLoaded(id: string): boolean {
  return rows.some((row) => row.transaction.id === id);
}

// An id whose row has gone must not act if the row comes back.
$effect(() => {
  if (!settled) return;
  if (selected !== null && !isLoaded(selected)) selected = null;
  if (expanded !== null && !isLoaded(expanded.id)) expanded = null;
});

// MARK: New transaction

let drafting = $state(false);
let draftRow = $state<HTMLElement>();
let draft = $state<NewTransaction>();

/** Starts a new transaction above the rows, or returns to the one begun. */
export function openDraft() {
  if (drafting) draft?.focus();
  drafting = true;
}

/** The elements that Enter means something else to. */
const TAKES_ENTER = 'a, button, input, select, textarea, [role="button"], [role="dialog"]';

// Enter that nothing else on the page takes.
$effect(() =>
  on(window, 'keydown', ({ key, defaultPrevented, target }) => {
    if (key !== 'Enter' || defaultPrevented) return;
    if (target instanceof Element && target.closest(TAKES_ENTER) !== null) return;
    drafting = true;
  }),
);

function oncreated(saved: Saved) {
  drafting = false;
  if (saved.warnings.length === 0) toasts.push('success', 'Transaction saved');
  onsaved(saved, true);
}

// MARK: Saves

let mounted = true;
onDestroy(() => (mounted = false));
/** A save that warned, until the rows have reloaded. */
let warned = $state.raw<{ saved: Saved; created: boolean }>();

function onsaved(saved: Saved, created = false) {
  const raised = saved.warnings.length > 0;
  if (mounted) {
    warned = raised ? { saved, created } : undefined;
    sayIfOutside(saved);
  } else if (raised) {
    showWarnings(saved);
  }
}

// An editor on screen shows what its own save raised. A new transaction has
// none until its row opens.
$effect(() => {
  if (warned === undefined || register.busy) return;
  const { saved, created } = warned;
  const shown = settled && isLoaded(saved.id);
  if (shown && created) {
    open(saved.id, saved.warnings);
    toasts.push('warn', warningsText(saved.warnings));
  } else if (!shown || expanded?.id !== saved.id) {
    showWarnings(saved);
  }
  warned = undefined;
});

/** Keeps the warnings of `saved` on screen, for no row here shows them. */
function showWarnings(saved: Saved) {
  toasts.pushSticky('warn', warningsText(saved.warnings), link.view(saved));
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
  const anchors = untrack(() => captureAnchors(scroller, expanded?.id ?? null));
  void tick().then(() => restoreAnchor(scroller, anchors));
});

// MARK: Linked transaction

$effect(() => {
  const id = filter.tx;
  if (id === null || !settled) return;
  untrack(() => {
    const warnings = link.take(id);
    if (isLoaded(id)) open(id, warnings);
    // The toast that led here has gone, and no row shows what it said.
    else if (warnings.length > 0) toasts.pushSticky('warn', warningsText(warnings));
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
  // The draft is no row.
  if (draftRow?.contains(target)) return;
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

  {#if register.includesArchived}
    <div class="archived"><ArchivedNote /></div>
  {/if}

  <div class="col_headers">
    <span class="col_date">date</span>
    <span>payee</span>
    <span class="col_category">category</span>
    <span class="col_amt">amount</span>
    <span class="col_balance">balance</span>
    <span></span>
  </div>

  {#if drafting}
    <div bind:this={draftRow} class="draft" data-testid="register-draft">
      <NewTransaction
        bind:this={draft}
        account={node}
        {nodes}
        onsaved={oncreated}
        onclose={() => {
          drafting = false;
        }}
      />
    </div>
  {/if}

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
        expanded={expanded?.id === row.transaction.id}
        ontoggle={() => toggle(row.transaction.id)}
        {onsaved}
        warnings={expanded?.warnings ?? []}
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

.archived {
  padding: var(--bc-space-2) var(--bc-space-7);
  border-bottom: 1px solid var(--bc-border);
  background: var(--bc-surface);
}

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

.draft { border-bottom: 1px solid var(--bc-border); }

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
