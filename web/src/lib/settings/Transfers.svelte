<script lang="ts">
import type { TransferSuggestion } from '#lib/api/generated/contract.ts';
import ErrorBanner from '#lib/components/ErrorBanner.svelte';
import SkeletonBar from '#lib/components/SkeletonBar.svelte';
import type { Resource } from '#lib/resource.svelte.ts';
import TransferCard from './TransferCard.svelte';
import { pairKey, type Review } from './transfer-review.svelte.ts';

interface Props {
  suggestions: Pick<Resource<unknown, TransferSuggestion[]>, 'error'>;
  /** The review of what `suggestions` loaded. */
  review: Review;
  onrefresh: () => void;
}

/** Pairs of transactions that look like two halves of one transfer. */
const { suggestions, review, onrefresh }: Props = $props();
</script>

<div class="panel">
  <div class="header">
    <h1>Transfer suggestions</h1>
    <button type="button" onclick={onrefresh}>Refresh</button>
  </div>
  <p class="intro">
    Transactions that look like two halves of one transfer. A merge makes them one transaction.
  </p>

  {#if review.message !== null}
    <div class="message"><ErrorBanner message={review.message} /></div>
  {/if}
  {#if suggestions.error}
    <ErrorBanner message={`Failed to load transfer suggestions: ${suggestions.error.message}`} />
  {/if}
  {#if review.pairs !== undefined}
    {#if review.pairs.length === 0}
      <p class="empty">No transfer suggestions.</p>
    {/if}
    <ul>
      {#each review.pairs as pair (pairKey(pair))}
        <TransferCard {pair} {review} />
      {/each}
    </ul>
  {:else if !suggestions.error}
    <div class="loading" role="status" aria-label="transfer suggestions loading">
      <SkeletonBar width="100%" />
      <SkeletonBar width="100%" />
    </div>
  {/if}
</div>

<style lang="scss">
@use 'settings';

.panel { @include settings.panel; }
h1 { @include settings.title; }
.intro { @include settings.intro; }
button { @include settings.button; }

.header {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: var(--bc-space-3);
}

/* Stays in view when the pair is far down a long list. */
.message {
  position: sticky;
  top: var(--bc-space-3);
  z-index: 1;
  background: var(--bc-bg);
  margin-block-end: var(--bc-space-4);
}

.empty {
  color: var(--bc-ink-mute);
  margin: 0;
}

ul,
.loading {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-3);
}

ul {
  list-style: none;
  margin: 0;
  padding: 0;
}
</style>
