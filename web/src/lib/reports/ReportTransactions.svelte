<script lang="ts">
import { onDestroy, tick } from 'svelte';
import type { AccountNode, ReportTransactionGroups } from '#lib/api/generated/contract.ts';
import { useCurrencies } from '#lib/stores/currencies.svelte.ts';
import { useToasts } from '#lib/stores/toasts.svelte.ts';
import type { Saved } from '#lib/transactions/editor.svelte.ts';
import { isTyping } from '#lib/transactions/keys.ts';
import { warningsText } from '#lib/transactions/save-text.ts';
import TransactionRow from '#lib/transactions/TransactionRow.svelte';
import { cellText } from './cell.ts';
import { groupAnchor, itemRows } from './groups.ts';

interface Props {
  block: ReportTransactionGroups;
  /** Every account, for the editor. */
  nodes: readonly AccountNode[];
  /** The keys of the groups shown expanded. */
  open: ReadonlySet<string>;
  /** Runs with the key of a group whose heading is pressed. */
  ontoggle: (key: string) => void;
}

/**
 * The transactions behind a report's figures, in groups that fold. A row opens
 * the editor, one at a time, and Escape closes it.
 */
const { block, nodes, open, ontoggle }: Props = $props();

const currencies = useCurrencies();
const toasts = useToasts();

/** The row whose editor is open, and its group. */
let expanded = $state.raw<{ group: string; row: string } | null>(null);
const listed = $derived.by(() => {
  if (expanded === null || !open.has(expanded.group)) return false;
  const { group: name, row } = expanded;
  const group = block.groups.find(({ key }) => key === name);
  return group !== undefined && itemRows(group).some(({ key }) => key === row);
});

// A row that comes back later comes back closed.
$effect(() => {
  if (!listed) expanded = null;
});

// MARK: The focus

let list: HTMLElement;
/** What took the focus last in the open editor. Its save button goes with the save. */
let edited: Element | null = null;

function onfocusin({ target }: FocusEvent) {
  const element = target as Element;
  edited = element.closest('[data-tx-id], .heading') === null ? element : null;
}

/** Whether the editor has the focus, or had it until the part that held it went. */
function editorHasFocus(): boolean {
  if (edited === null) return false;
  const { activeElement } = document;
  return activeElement === edited || (activeElement === document.body && !edited.isConnected);
}

// Before the update that removes the editor, which would drop the focus.
$effect.pre(() => {
  if (expanded === null || listed || !editorHasFocus()) return;
  const { group } = expanded;
  void tick().then(() => {
    const home = document.getElementById(groupAnchor(group)) ?? list;
    home.querySelector<HTMLElement>('.heading')?.focus({ preventScroll: true });
  });
});

// MARK: Saves

/** The open row's last save if it warned, until a new run of the report has replaced `block`. */
let warned = $state.raw<{ saved: Saved; row: string; block: ReportTransactionGroups }>();
let mounted = true;
onDestroy(() => {
  mounted = false;
  if (warned !== undefined) showWarnings(warned.saved);
});

function settle(saved: Saved, row: string) {
  const raised = saved.warnings.length > 0;
  if (mounted && expanded?.row === row) warned = raised ? { saved, row, block } : undefined;
  else if (raised) showWarnings(saved);
}

// The open editor shows what its own save raised.
$effect(() => {
  if (warned === undefined) return;
  const { saved, row } = warned;
  if (!listed || expanded?.row !== row) showWarnings(saved);
  else if (warned.block === block) return;
  warned = undefined;
});

/** Keeps the warnings of `saved` on screen, for no row here shows them. */
function showWarnings({ warnings }: Saved) {
  toasts.pushSticky('warn', warningsText(warnings));
}

function toggle(group: string, row: string) {
  expanded = expanded?.row === row ? null : { group, row };
}

function onkeydown(event: KeyboardEvent) {
  if (event.key !== 'Escape' || event.defaultPrevented || isTyping(event)) return;
  if (editorHasFocus()) {
    list.querySelector<HTMLElement>('[data-tx-id][aria-expanded="true"]')?.focus();
  }
  expanded = null;
  event.preventDefault();
}
</script>

<!-- Escape reaches it from the rows. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div {onkeydown}>
  {#if block.title !== null}
    <p class="title">{block.title}</p>
  {/if}
  <div class="list" bind:this={list} {onfocusin}>
    {#each block.groups as group (group.key)}
      {const empty = $derived(group.items.length === 0)}
      {const shown = $derived(!empty && open.has(group.key))}
      {const rows = $derived(shown ? itemRows(group) : [])}
      <div id={groupAnchor(group.key)}>
        <button
          type="button"
          class="heading"
          aria-expanded={shown}
          aria-disabled={empty}
          onclick={() => !empty && ontoggle(group.key)}
        >
          <span class="label">{group.label} <span class="count">({group.items.length})</span></span>
          {#if group.total !== null}
            <span class="total">{cellText({ amount: group.total }, currencies.list)}</span>
          {/if}
          <span class="chevron" aria-hidden="true">{empty ? '' : shown ? '↓' : '›'}</span>
        </button>
        {#if empty}
          <div class="notice">// no transactions</div>
        {/if}
        {#each rows as { key, item } (key)}
          <TransactionRow
            row={{
              transaction: item.transaction,
              headline: item.amount === null ? [] : [item.amount],
              headline_price: null,
              matched_postings: item.postings,
            }}
            {nodes}
            isFocal={({ id }) => item.postings.includes(id)}
            year={null}
            plain
            selected={false}
            expanded={expanded?.row === key}
            ontoggle={() => toggle(group.key, key)}
            onsaved={(saved) => settle(saved, key)}
          />
          {#if item.note !== null}
            <div class="note">{item.note}</div>
          {/if}
        {/each}
      </div>
    {/each}
  </div>
</div>

<style lang="scss">
@use 'mixins/focus';

.title {
  margin-block-end: var(--bc-space-3);
  font-size: var(--bc-text-label);
  font-weight: 600;
  overflow-wrap: anywhere;
}

.list {
  container: txlist / inline-size;
  --bc-date-col: 80px;
  border: 1px solid var(--bc-border);
  /* Everything in it draws the line beneath itself, as a row does. */
  border-block-end: none;
  background: var(--bc-surface);
}

/* The columns of the amount and the chevron end where a row's do. */
.heading {
  display: flex;
  align-items: baseline;
  gap: var(--bc-space-3);
  width: 100%;
  padding: var(--bc-space-3) var(--bc-space-7);
  border: none;
  border-block-end: 1px solid var(--bc-border);
  background: var(--bc-surface-alt);
  color: var(--bc-ink);
  font-size: var(--bc-text-body);
  font-weight: 600;
  text-align: start;
  cursor: pointer;

  &[aria-disabled='true'] {
    color: var(--bc-ink-mute);
    cursor: default;
  }

  &:focus-visible { @include focus.focus-ring(-2px); }
}

.label {
  flex: 1;
  min-width: 0;
  overflow-wrap: anywhere;
}

.count {
  font-weight: 400;
  color: var(--bc-ink-mute);
}

.total {
  font-family: var(--bc-font-mono);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

.chevron {
  flex-shrink: 0;
  width: 20px;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  font-weight: 400;
  color: var(--bc-ink-dim);
  text-align: center;
}

.notice,
.note {
  padding: var(--bc-space-2) var(--bc-space-7);
  border-block-end: 1px solid var(--bc-border);
  font-size: var(--bc-text-caption);
  color: var(--bc-ink-mute);
  overflow-wrap: anywhere;
}

/* Covers the line of its row, so that the two read as one. */
.note {
  position: relative;
  margin-block-start: -1px;
  padding-block-start: 0;
  background: var(--bc-surface);
}
</style>
