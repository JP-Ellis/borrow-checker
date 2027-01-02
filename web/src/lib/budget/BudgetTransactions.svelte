<script lang="ts">
import { onDestroy } from 'svelte';
import type { AccountNode, BudgetRowTransaction, IsoDate } from '#lib/api/generated/contract.ts';
import ErrorBanner from '#lib/components/ErrorBanner.svelte';
import StatusPill from '#lib/components/StatusPill.svelte';
import type { Loaded } from '#lib/requests.svelte.ts';
import { useCurrencies } from '#lib/stores/currencies.svelte.ts';
import { useToasts } from '#lib/stores/toasts.svelte.ts';
import type { Saved } from '#lib/transactions/editor.svelte.ts';
import { isTyping } from '#lib/transactions/keys.ts';
import { warningsText } from '#lib/transactions/save-text.ts';
import TransactionRow from '#lib/transactions/TransactionRow.svelte';
import { sharedYear, spreadNote } from './row-transactions.ts';
import { unvaluedLabel, valueText } from './text.ts';

interface Props {
  title: string;
  transactions: Loaded<BudgetRowTransaction[]>;
  /** Every account, for the editor. */
  nodes: readonly AccountNode[];
  /** The first day of the window shown. */
  start: IsoDate;
}

/**
 * The transactions behind a row of the tree. Each leads with what it adds to
 * that row, and opens the editor. Escape closes the open one.
 */
const { title, transactions, nodes, start }: Props = $props();

const currencies = useCurrencies();
const toasts = useToasts();

const year = $derived(sharedYear(transactions.value ?? [], start));
let expanded = $state<string | null>(null);

// MARK: Saves

let mounted = true;
onDestroy(() => (mounted = false));
/** The open row's last save if it warned, until the list has reloaded. */
let warned = $state.raw<Saved>();

function onsaved(saved: Saved) {
  const raised = saved.warnings.length > 0;
  if (mounted && expanded === saved.id) warned = raised ? saved : undefined;
  else if (raised) showWarnings(saved);
}

// The open editor shows what its own save raised.
$effect(() => {
  if (warned === undefined || (expanded === warned.id && transactions.busy)) return;
  const { id } = warned;
  const listed = transactions.value?.some(({ transaction }) => transaction.id === id);
  if (!listed || expanded !== id) showWarnings(warned);
  warned = undefined;
});

/** Keeps the warnings of `saved` on screen, for no row here shows them. */
function showWarnings({ warnings }: Saved) {
  toasts.pushSticky('warn', warningsText(warnings));
}

function onkeydown(event: KeyboardEvent) {
  if (event.key !== 'Escape' || event.defaultPrevented || isTyping(event)) return;
  expanded = null;
  event.preventDefault();
}
</script>

<!-- Escape reaches it from the rows. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="column" {onkeydown}>
  <div class="heading">{title}</div>
  {#if transactions.error}
    <ErrorBanner
      message={`Error loading transactions: ${transactions.error.message}${
        transactions.value === undefined ? '' : '. The rows below are from before it.'
      }`}
    />
  {/if}
  {#if transactions.value === undefined}
    {#if !transactions.error}
      <div class="notice">Loading transactions…</div>
    {/if}
  {:else if transactions.value.length === 0}
    <div class="notice">// no transactions in this period</div>
  {:else}
    <div
      class="list"
      style:--bc-date-col={year === null ? '80px' : '44px'}
      aria-busy={transactions.busy}
    >
      {#each transactions.value as row (row.transaction.id)}
        {const { id } = $derived(row.transaction)}
        {const note = $derived(spreadNote(row, start.slice(0, 4)))}
        {const unvalued = $derived(unvaluedLabel(row.unvalued))}
        <TransactionRow
          row={{
            transaction: row.transaction,
            headline: row.contribution === null ? [] : [row.contribution],
            headline_price: null,
            matched_postings: [],
          }}
          {nodes}
          isFocal={({ id }) => row.counted.includes(id)}
          {year}
          selected={false}
          expanded={expanded === id}
          ontoggle={() => (expanded = expanded === id ? null : id)}
          {onsaved}
        />
        {#if note !== null}
          <div class="note">({valueText(note.amount, currencies.list)} · {note.range})</div>
        {/if}
        {#if row.bucket !== null || row.double_counted || unvalued !== null}
          <div class="chips">
            {#if row.bucket !== null}
              <span class="bucket">{row.bucket}</span>
            {/if}
            {#if row.double_counted}
              <StatusPill label="double-counted" tone="warn" />
            {/if}
            {#if unvalued !== null}
              <StatusPill label={unvalued} tone="warn" />
            {/if}
          </div>
        {/if}
      {/each}
    </div>
  {/if}
</div>

<style lang="scss">
@use 'form';

.column {
  display: flex;
  flex-direction: column;
  min-width: 0;
  padding: var(--bc-space-3);
}

.heading { @include form.heading; }

.notice {
  padding: var(--bc-space-2);
  font-size: var(--bc-text-caption);
  color: var(--bc-ink-mute);
}

.list {
  container: txlist / inline-size;
  overflow-y: auto;
  max-height: 440px;
  margin-top: var(--bc-space-1);
  border: 1px solid var(--bc-border);
  border-radius: var(--bc-radius-control);
}

/* The full amount and range of a spread posting, under its share. */
.note {
  padding: 0 var(--bc-space-7) var(--bc-space-1);
  text-align: right;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-eyebrow);
  font-variant-numeric: tabular-nums;
  color: var(--bc-ink-mute);
}

.chips {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--bc-space-1);
  padding: 0 var(--bc-space-7) var(--bc-space-2);
}

.bucket { @include form.badge; }
</style>
