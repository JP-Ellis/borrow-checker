<script lang="ts">
import ErrorBanner from '#lib/components/ErrorBanner.svelte';
import {
  confirmLabel,
  consequences,
  type DiscardState,
  dependantText,
  safetyLine,
} from './discard.ts';
import { historyHref } from './links.ts';

interface Props {
  current: DiscardState;
  /** Whether the discard is in flight, which locks Confirm and Cancel. */
  confirming: boolean;
  onconfirm: () => void;
  onclose: () => void;
}

/** What a discard would change, or why it cannot run. */
const { current, confirming, onconfirm, onclose }: Props = $props();
</script>

{#if current.kind === 'loading'}
  <p class="loading" role="status" aria-live="polite">Working out what discard would change…</p>
{:else if current.kind === 'blocked'}
  <div class="panel" role="alert" data-testid="discard-blocked">
    <p class="warn">Later batches built on this batch's transactions. Discard them first.</p>
    <ul class="dependants">
      {#each current.dependants as dependant (dependant.batch_id)}
        <li>
          <a href={historyHref(dependant.batch_id, false)}>{dependantText(dependant)}</a>
        </li>
      {/each}
    </ul>
    <button type="button" class="plain" onclick={onclose}>Close</button>
  </div>
{:else if current.kind === 'ready'}
  {const safety = $derived(safetyLine(current.snapshot_planned))}
  <div class="panel" data-testid="discard-consequences">
    <ul class="consequences">
      {#each consequences(current.counts, 'future') as { warn, text }, i (i)}
        <li class={{ warn }}>{text}</li>
      {/each}
    </ul>
    <p class={safety.warn ? 'warn' : 'muted'}>{safety.text}</p>
    <div class="actions">
      <button
        type="button"
        class="danger"
        data-testid="discard-confirm"
        disabled={confirming}
        onclick={onconfirm}
      >
        {confirmLabel(current.counts)}
      </button>
      <button
        type="button"
        class="plain"
        data-testid="discard-cancel"
        disabled={confirming}
        onclick={onclose}
      >
        Cancel
      </button>
    </div>
  </div>
{:else}
  <div class="panel">
    <ErrorBanner message={current.message} />
    {#if !confirming}
      <div class="actions">
        <button type="button" class="plain" data-testid="discard-close" onclick={onclose}>
          Close
        </button>
      </div>
    {/if}
  </div>
{/if}

<style lang="scss">
@use 'import';
@use 'mixins/focus';

.loading { color: var(--bc-ink-mute); }

.panel {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-2);
}

.dependants { @include import.detail-list; }
.consequences { @include import.consequences; }
.muted { @include import.muted; }
.warn { @include import.warn; }
.actions { @include import.actions; }
.plain { @include import.button; }
a { color: var(--bc-accent); }

.danger {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-data);
  padding: var(--bc-space-1) var(--bc-space-4);
  border: 1px solid var(--bc-bad);
  border-radius: var(--bc-radius-control);
  background: var(--bc-bad);
  color: var(--bc-surface);
  cursor: pointer;

  &:disabled {
    opacity: 0.6;
    cursor: not-allowed;
  }

  &:focus-visible { @include focus.focus-ring; }
}
</style>
