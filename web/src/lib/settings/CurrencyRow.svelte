<script lang="ts">
import Chip from '#lib/components/Chip.svelte';
import ChipRow from '#lib/components/ChipRow.svelte';
import { parseInteger } from '#lib/integer.ts';
import type { CurrencyDrafts, CurrencyRow } from './currency-drafts.svelte.ts';

/** One currency, edited in place. */
const { row, drafts }: { row: CurrencyRow; drafts: CurrencyDrafts } = $props();

const { info } = $derived(row);
const name = $derived(info.code === '' ? 'the new currency' : info.code);

let alias = $state('');

function commitAlias(event: KeyboardEvent) {
  if (event.key !== 'Enter') return;
  event.preventDefault();
  const typed = alias.trim();
  if (typed === '') return;
  drafts.addAlias(row, typed);
  alias = '';
}

/** Stages the digits typed, unless they are not a count the server can hold. */
function setDecimals(text: string) {
  const decimals = parseInteger(text);
  if (decimals !== null && decimals >= 0 && decimals <= 255) drafts.edit(row, { decimals });
}
</script>

<tr
  class={{ new: row.isNew, deleted: row.deleted }}
  data-testid="currency-row"
  data-deleted={row.deleted}
>
  <td>
    <input
      class="code"
      data-testid="currency-code"
      aria-label="code"
      value={info.code}
      readonly={!row.isNew}
      oninput={(event) => drafts.setCode(row.key, event.currentTarget.value)}
    >
  </td>
  <td>
    <input
      class="symbol"
      data-testid="currency-symbol"
      aria-label={`symbol of ${name}`}
      value={info.symbol ?? ''}
      oninput={(event) => drafts.edit(row, { symbol: event.currentTarget.value || null })}
    >
  </td>
  <td>
    <ChipRow>
      <!-- Two aliases can match until the conflict is fixed, so no alias is a key. -->
      {#each info.aliases as marker, i (i)}
        <Chip
          variant="filled"
          remove={{ label: `Remove alias ${marker}`, run: () => drafts.removeAlias(row, marker) }}
        >
          {marker}
        </Chip>
      {/each}
      <input
        class="alias"
        data-testid="currency-alias-input"
        aria-label={`new alias of ${name}`}
        placeholder="+ alias"
        bind:value={alias}
        onkeydown={commitAlias}
      >
    </ChipRow>
  </td>
  <td class="flag">
    <input
      class="decimals"
      type="number"
      min="0"
      max="255"
      aria-label={`decimals of ${name}`}
      value={info.decimals}
      oninput={(event) => setDecimals(event.currentTarget.value)}
      onchange={(event) => {
        // Shows what Save would store when the text was no such count.
        event.currentTarget.value = String(info.decimals);
      }}
    >
  </td>
  <td class="flag">
    <input
      type="checkbox"
      aria-label={`${name} is an ISO currency`}
      checked={info.is_iso}
      onchange={(event) => drafts.edit(row, { is_iso: event.currentTarget.checked })}
    >
  </td>
  <td class="flag">
    <input
      type="checkbox"
      aria-label={`symbol of ${name} follows the amount`}
      checked={info.symbol_after}
      onchange={(event) => drafts.edit(row, { symbol_after: event.currentTarget.checked })}
    >
  </td>
  <td class="actions">
    {#if row.deleted}
      <button
        type="button"
        data-testid="currency-undo"
        aria-label="Undo delete"
        onclick={() => drafts.restore(row)}
      >
        ↺
      </button>
    {:else}
      <button
        type="button"
        data-testid="currency-delete"
        aria-label="Delete currency"
        onclick={() => drafts.remove(row)}
      >
        🗑
      </button>
    {/if}
  </td>
</tr>

<style lang="scss">
@use 'mixins/focus';

td {
  padding: var(--bc-space-1) var(--bc-space-2);
  border-bottom: 1px solid color-mix(in oklch, var(--bc-border) 55%, transparent);
  vertical-align: middle;
}

.new td { background: color-mix(in oklch, var(--bc-good-soft) 55%, transparent); }
.deleted td { opacity: 0.5; }

input {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-data);
  color: var(--bc-ink);
  background: transparent;
  border: 1px solid transparent;
  border-radius: var(--bc-radius-control);
  padding: var(--bc-space-1) var(--bc-space-2);
  outline: none;

  &:hover { background: var(--bc-surface-alt); }

  &:focus {
    background: var(--bc-surface-alt);
    border-color: var(--bc-accent);
  }

  &:focus-visible { @include focus.focus-ring(2px); }
}

/* A code can be longer than a currency's three letters. */
.code {
  min-width: 6ch;
  field-sizing: content;
  font-weight: 600;
}

/* Save sends the code in the capitals shown here. */
.new .code { text-transform: uppercase; }

.symbol {
  width: 6ch;
  font-size: var(--bc-text-body);
}

/* The spinner would cover the digits in a box this narrow. */
.decimals {
  width: 6ch;
  appearance: textfield;
  text-align: center;
  color: var(--bc-ink-soft);
}

.alias {
  width: 9ch;
  color: var(--bc-ink-mute);
}

[type='checkbox'] {
  width: var(--bc-space-4);
  height: var(--bc-space-4);
  accent-color: var(--bc-accent);
}

.flag { text-align: center; }

.actions {
  text-align: end;
  white-space: nowrap;
}

button {
  font-family: var(--bc-font-mono);
  background: none;
  border: none;
  color: var(--bc-ink-dim);
  cursor: pointer;
  padding: var(--bc-space-1);
  border-radius: var(--bc-radius-control);

  &:hover {
    color: var(--bc-bad);
    background: var(--bc-bad-soft);
  }

  &:focus-visible { @include focus.focus-ring(2px); }
}
</style>
