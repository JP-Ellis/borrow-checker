<script lang="ts">
import { untrack } from 'svelte';
import type { ImportBatchInfo } from '#lib/api/generated/contract.ts';
import ErrorBanner from '#lib/components/ErrorBanner.svelte';
import SkeletonBar from '#lib/components/SkeletonBar.svelte';
import type { Resource } from '#lib/resource.svelte.ts';
import { useToasts } from '#lib/stores/toasts.svelte.ts';
import BatchRow from './BatchRow.svelte';
import { Discards } from './discards.svelte.ts';
import { isDiscarded, shouldScroll } from './history.ts';

interface Props {
  /** Every batch, newest first. */
  batches: Pick<Resource<unknown, ImportBatchInfo[]>, 'value' | 'error'>;
  /** The batch to mark and scroll to. */
  highlighted: string | null;
  /** Whether the highlighted batch's discard opens too. */
  armDiscard: boolean;
  /** Runs after a discard. */
  onwritten: () => void;
}

const { batches, highlighted, armDiscard, onwritten }: Props = $props();

const toasts = useToasts();
const discards = new Discards({
  written: () => onwritten(),
  notify: (kind, message) => toasts.push(kind, message),
});

/** Arms each batch the URL asks for once, so a panel the user closes stays closed. */
let armed: string | null = null;
$effect(() => {
  if (!armDiscard || highlighted === null || highlighted === armed) return;
  if (batches.value?.some((batch) => batch.id === highlighted && !isDiscarded(batch))) {
    armed = highlighted;
    untrack(() => discards.arm(highlighted));
  }
});

let scrolled: string | null = null;
function reveal(batch: string, row: HTMLElement) {
  if (!shouldScroll(scrolled, batch)) return;
  row.scrollIntoView();
  scrolled = batch;
}
</script>

{#if batches.error}
  <ErrorBanner message={`Failed to load import history: ${batches.error.message}`} />
{:else if batches.value === undefined}
  <p role="status"><SkeletonBar width="20rem" /></p>
{:else if batches.value.length === 0}
  <p class="empty">No imports yet. Preview a profile above to start one.</p>
{:else}
  <div class="wide">
    <table aria-label="import history">
      <thead>
        <tr>
          <th>Started</th>
          <th>Profile</th>
          <th>Importer</th>
          <th>State</th>
          <th>Outcome</th>
          <th>Actions</th>
        </tr>
      </thead>
      {#each batches.value as batch (batch.id)}
        <BatchRow
          {batch}
          highlighted={batch.id === highlighted}
          {discards}
          onhighlight={(row) => reveal(batch.id, row)}
        />
      {/each}
    </table>
  </div>
{/if}

<style lang="scss">
@use 'import';

.empty { @include import.empty; }
.wide { @include import.wide; }
table { @include import.table; }
th { @include import.header-cell; }
</style>
