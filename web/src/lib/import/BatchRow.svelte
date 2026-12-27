<script lang="ts">
import { untrack } from 'svelte';
import type { ImportBatchInfo } from '#lib/api/generated/contract.ts';
import StatusPill from '#lib/components/StatusPill.svelte';
import DiscardPanel from './DiscardPanel.svelte';
import { consequences } from './discard.ts';
import type { Discards } from './discards.svelte.ts';
import {
  batchName,
  detailLines,
  isDiscarded,
  outcomeText,
  shortTimestamp,
  statePill,
} from './history.ts';
import { backupHref } from './links.ts';

interface Props {
  batch: ImportBatchInfo;
  highlighted: boolean;
  discards: Discards;
  /** Receives the row when it becomes the highlighted one. */
  onhighlight: (row: HTMLElement) => void;
}

/** One batch of History, with its details and its discard when they are open. */
const { batch, highlighted, discards, onhighlight }: Props = $props();

const pill = $derived(statePill(batch.state));
const open = $derived(discards.expanded === batch.id);
const discarded = $derived(isDiscarded(batch));

let body: HTMLElement;
$effect(() => {
  if (highlighted) untrack(() => onhighlight(body));
});
</script>

<tbody
  bind:this={body}
  class={{ highlighted }}
  data-testid={`import-batch-row-${batch.id}`}
  data-highlighted={highlighted}
>
  <tr class="row">
    <td class="date">{shortTimestamp(batch.started_at)}</td>
    <td>{batchName(batch)}</td>
    <td><code>{batch.importer}</code></td>
    <td><StatusPill label={pill.label} tone={pill.tone} /></td>
    <td>{outcomeText(batch)}</td>
    <td>
      <button type="button" aria-expanded={open} onclick={() => discards.toggle(batch.id)}>
        Details
      </button>{#if !discarded}
        <button type="button" data-testid="discard-arm" onclick={() => discards.arm(batch.id)}>
          Discard…
        </button>
      {/if}
    </td>
  </tr>
  {#if open}
    <tr>
      <td class="panel" colspan="6">
        <ul class="details">
          {#each detailLines(batch) as line, i (i)}
            <li>{line}</li>
          {/each}
        </ul>
        {#if discards.countsChanged === batch.id}
          <p class="warn" data-testid="discard-counts-changed">Counts changed since the preview.</p>
        {/if}
        {#if batch.discard}
          <ul class="consequences">
            {#each consequences(batch.discard.counts, 'past') as { warn, text }, i (i)}
              <li class={{ warn }}>{text}</li>
            {/each}
          </ul>
          {#if discarded}
            {const { discarded_at, snapshot } = $derived(batch.discard)}
            <p class="muted">Discarded {shortTimestamp(discarded_at)}.</p>
            {#if snapshot === null}
              <p class="muted">No snapshot was taken.</p>
            {:else}
              <a href={backupHref(snapshot)} title={snapshot} data-testid="restore-snapshot-link">
                Restore snapshot
              </a>
            {/if}
          {/if}
        {/if}
      </td>
    </tr>
  {/if}
  {#if discards.armed === batch.id}
    <tr>
      <td class="panel" colspan="6"><DiscardPanel batch={batch.id} {discards} /></td>
    </tr>
  {/if}
</tbody>

<style lang="scss">
@use 'import';

.highlighted {
  outline: 2px solid var(--bc-accent);
  outline-offset: -2px;
  background: var(--bc-accent-soft);
}

.row { border-block-start: 1px solid var(--bc-border); }
td { @include import.cell; }
td.date { @include import.date-cell; }
td.panel { @include import.panel-cell; }
button { @include import.button; }
code { font-family: var(--bc-font-mono); }
a { color: var(--bc-accent); }
.details { @include import.detail-list; }
.consequences { @include import.consequences; }
.muted { @include import.muted; }
.warn { @include import.warn; }
</style>
