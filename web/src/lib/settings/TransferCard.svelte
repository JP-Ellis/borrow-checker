<script lang="ts">
import type { TransferSuggestion } from '#lib/api/generated/contract.ts';
import Num from '#lib/components/Num.svelte';
import { pairKey, type Review } from './transfer-review.svelte.ts';

interface Props {
  pair: TransferSuggestion;
  review: Review;
}

/** One suggested transfer, to merge or dismiss. */
const { pair, review }: Props = $props();

const running = $derived(review.merging === pairKey(pair));
</script>

<li data-testid="transfer-suggestion" aria-busy={running}>
  <div class="top">
    <span class="amount"><Num money={pair.amount} /></span>
    <span class="mono">{pair.date_debit}</span>
  </div>
  <div class="leg">
    <span class="mono">debit</span>
    <span>{pair.debit_account}</span>
    <span class="narration">{pair.debit_narration}</span>
  </div>
  <div class="leg">
    <span class="mono">credit</span>
    <span>{pair.credit_account}</span>
    <span class="narration">{pair.credit_narration}</span>
  </div>
  <div class="actions">
    <button type="button" disabled={running} onclick={() => review.dismiss(pair)}>Dismiss</button>
    <button
      type="button"
      class="primary"
      data-testid="transfer-merge"
      disabled={review.merging !== null}
      onclick={() => review.merge(pair)}
    >
      {running ? 'Merging…' : 'Merge'}
    </button>
  </div>
</li>

<style lang="scss">
@use 'settings';

li {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-3);
  padding: var(--bc-space-4);
  background: var(--bc-surface);
  border: 1px solid var(--bc-border);
  border-radius: var(--bc-radius-card);
}

.top {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: var(--bc-space-3);
}

.amount { font-weight: 600; }

.mono {
  font-family: var(--bc-font-mono);
  color: var(--bc-ink-mute);
  font-size: var(--bc-text-caption);
}

.leg {
  display: grid;
  grid-template-columns: 3.5rem auto 1fr;
  gap: var(--bc-space-3);
  align-items: baseline;
}

.narration {
  color: var(--bc-ink-dim);
  font-size: var(--bc-text-caption);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.actions {
  display: flex;
  justify-content: flex-end;
  gap: var(--bc-space-2);
}

button { @include settings.button; }

.primary {
  border-color: var(--bc-accent);
  background: var(--bc-accent);
  color: var(--bc-bg);
}
</style>
