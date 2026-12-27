<script lang="ts">
import type { ImportFailure } from '#lib/api/generated/contract.ts';
import ErrorBanner from '#lib/components/ErrorBanner.svelte';
import { historyHref } from './links.ts';
import { failureText } from './model.ts';

/** A failed run. One that wrote links to its batch, ready to discard. */
const { failure }: { failure: ImportFailure } = $props();
</script>

{#if failure.batch_id === null}
  <ErrorBanner message={failureText(failure)} />
{:else}
  <div class="failure" role="alert" data-testid="import-failure">
    <p>{failureText(failure)}</p>
    <p>
      The run stopped after writing; its rows stay until the batch is discarded.
      <a href={historyHref(failure.batch_id, true)} data-testid="import-failure-history"
        >Review and discard the batch</a
      >
    </p>
  </div>
{/if}

<style lang="scss">
.failure {
  border-left: 3px solid var(--bc-bad);
  background: var(--bc-bad-soft);
  color: var(--bc-bad);
  padding: var(--bc-space-3) var(--bc-space-4);
  border-radius: var(--bc-radius-card);
}

p { margin: 0 0 var(--bc-space-1); }
a { color: var(--bc-accent); }
</style>
