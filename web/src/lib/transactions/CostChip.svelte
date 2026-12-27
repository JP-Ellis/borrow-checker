<script lang="ts">
import { tick } from 'svelte';
import Chip from '#lib/components/Chip.svelte';
import { displayMetaFor } from '#lib/display-meta.ts';
import { useCurrencies } from '#lib/stores/currencies.svelte.ts';
import { type CostDraft, costText, settleLegs } from '#lib/wasm.ts';
import { NO_COST } from './draft.ts';

interface Props {
  cost: CostDraft;
  /** Whether a leg with no cost offers to add one. */
  offered: boolean;
  onchange: (cost: CostDraft) => void;
}

/**
 * The cost of a leg as a chip, which opens into an editor. The editor stays
 * open while its text is no cost, and the row says why.
 */
const { cost, offered, onchange }: Props = $props();

const currencies = useCurrencies();
/** What the text reads as, whatever the amount beside it. */
const reading = $derived(settleLegs([{ amount: '', currency: '', cost }], currencies.list).legs[0]);
const invalid = $derived(reading?.state === 'invalid');
const stored = $derived(reading?.state === 'elided' ? reading.cost : null);
const label = $derived.by(() => {
  if (stored === null) return '';
  const { currency_code } = 'per_unit' in stored.basis ? stored.basis.per_unit : stored.basis.total;
  return costText(stored, displayMetaFor(currency_code, currencies.list));
});

/** Whether the user is in the editor. Text that is no cost opens it too. */
let editing = $state(false);
const open = $derived(editing || invalid);
/** A box that was opened, or typed in, stays when it is blank. */
let dated = $state(false);
let labelled = $state(false);
let basis = $state<HTMLInputElement>();

function edit(change: Partial<CostDraft>) {
  onchange({ ...cost, ...change });
}

async function start() {
  editing = true;
  await tick();
  basis?.focus();
}

function close() {
  editing = false;
  dated = false;
  labelled = false;
}

function clear() {
  onchange(NO_COST);
  close();
}

function onkeydown(event: KeyboardEvent) {
  // The form would discard on it.
  if (event.key === 'Escape') event.stopPropagation();
  const enter = event.key === 'Enter' && event.target instanceof HTMLInputElement;
  if ((enter || event.key === 'Escape') && !invalid) close();
}

function onfocusout(event: FocusEvent & { currentTarget: HTMLElement }) {
  if (!event.currentTarget.contains(event.relatedTarget as Node | null)) close();
}
</script>

{#if open}
  <!-- It handles the keys of the controls inside it. -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="editor"
    data-testid="posting-cost-editor"
    onfocusin={() => {
      editing = true;
    }}
    {onfocusout}
    {onkeydown}
  >
    <span class="kinds">
      <button
        type="button"
        aria-pressed={!cost.is_total}
        title="cost of each unit"
        onclick={() => edit({ is_total: false })}
      >
        {'{ }'}
      </button>
      <button
        type="button"
        aria-pressed={cost.is_total}
        title="cost of the whole lot"
        onclick={() => edit({ is_total: true })}
      >
        {'{{ }}'}
      </button>
    </span>
    <input
      bind:this={basis}
      class="basis"
      bind:value={() => cost.basis, (basis) => edit({ basis })}
      placeholder="A$105.00"
      aria-label="cost"
      data-testid="posting-cost-basis"
    >
    {#if dated || cost.date !== ''}
      <span>on</span>
      <input
        class="date"
        bind:value={() => cost.date, (date) => edit({ date })}
        onfocus={() => {
          dated = true;
        }}
        placeholder="YYYY-MM-DD"
        aria-label="lot date"
      >
    {:else}
      <button
        type="button"
        class="more"
        onclick={() => {
          dated = true;
        }}
      >
        + date
      </button>
    {/if}
    {#if labelled || cost.label !== ''}
      <span>"</span>
      <input
        class="label"
        bind:value={() => cost.label, (label) => edit({ label })}
        onfocus={() => {
          labelled = true;
        }}
        placeholder="label"
        aria-label="lot label"
      >
      <span>"</span>
    {:else}
      <button
        type="button"
        class="more"
        onclick={() => {
          labelled = true;
        }}
      >
        + label
      </button>
    {/if}
    <button type="button" class="clear" aria-label="clear cost" onclick={clear}>×</button>
  </div>
{:else if stored !== null}
  <Chip variant="accent" remove={{ label: 'clear cost', run: clear }}>
    <button type="button" class="text" data-testid="posting-cost-chip" onclick={start}>
      {label}
    </button>
  </Chip>
{:else if offered}
  <button type="button" class="tool" onclick={start}>{'{ cost'}</button>
{/if}

<style lang="scss">
@use 'chip-editor';

.editor {
  @include chip-editor.editor;
  flex-wrap: wrap;
}

.text { @include chip-editor.text; }
.tool { @include chip-editor.tool; }
.clear { @include chip-editor.clear; }

input { @include chip-editor.input; }

.basis,
.date { width: 10ch; }
.label { width: 8ch; }

.kinds {
  display: inline-flex;
  overflow: hidden;
  border: 1px solid color-mix(in oklch, var(--bc-accent) 40%, var(--bc-border));
  border-radius: var(--bc-radius-tag);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-eyebrow);

  button {
    padding: 0 var(--bc-space-1);
    border: none;
    background: transparent;
    color: inherit;
    cursor: pointer;

    &[aria-pressed='true'] {
      background: var(--bc-accent);
      color: var(--bc-bg);
    }
  }
}

.more {
  padding: 0 var(--bc-space-05);
  border: none;
  background: none;
  color: color-mix(in oklch, var(--bc-accent) 70%, var(--bc-ink-dim));
  font-size: var(--bc-text-eyebrow);
  cursor: pointer;
}
</style>
