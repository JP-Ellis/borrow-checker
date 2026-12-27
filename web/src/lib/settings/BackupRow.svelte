<script lang="ts">
import type { BackupInfo } from '#lib/api/generated/contract.ts';
import { formatSize } from './backup.ts';
import type { BackupPool } from './backup-pool.svelte.ts';

interface Props {
  backup: BackupInfo;
  pool: BackupPool;
  /** Whether the link that opened the page names it. */
  highlighted: boolean;
}

/** One backup. Restore and Delete each ask for a second click. */
const { backup, pool, highlighted }: Props = $props();

let armed = $state<'restore' | 'delete' | null>(null);
let row: HTMLLIElement;

$effect(() => {
  if (highlighted) row.scrollIntoView();
});

function confirm(action: 'restore' | 'delete') {
  armed = null;
  void pool[action](backup);
}
</script>

<li
  bind:this={row}
  class={{ highlighted }}
  data-highlighted={highlighted}
  aria-current={highlighted ? 'true' : undefined}
>
  <span class="kind">{backup.kind}</span>
  <span class="when">{backup.created_at}</span>
  <span class="size">{formatSize(backup.size_bytes)}</span>
  <span class="spacer"></span>
  {@render gate('restore', 'confirm — BorrowChecker will restart')}
  {@render gate('delete', 'confirm delete')}
</li>

{#snippet gate(action: 'restore' | 'delete', label: string)}
  {#if armed === action}
    <button
      type="button"
      data-testid={`backup-${action}-confirm`}
      disabled={pool.busy}
      onclick={() => confirm(action)}
    >
      {label}
    </button>
    <button
      type="button"
      data-testid={`backup-${action}-cancel`}
      onclick={() => {
        armed = null;
      }}
    >
      cancel
    </button>
  {:else}
    <button
      type="button"
      data-testid={`backup-${action}`}
      disabled={pool.busy}
      onclick={() => {
        armed = action;
      }}
    >
      {action}
    </button>
  {/if}
{/snippet}

<style lang="scss">
@use 'settings';

li {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--bc-space-2) var(--bc-space-3);
  padding: var(--bc-space-2) 0;
  border-bottom: 1px solid var(--bc-border);
}

.highlighted {
  background: var(--bc-accent-soft);
  outline: 1px solid var(--bc-accent);
}

.kind {
  font-variant: small-caps;
  color: var(--bc-ink-dim);
}

.when { color: var(--bc-ink-soft); }

.size {
  color: var(--bc-ink-dim);
  font-size: var(--bc-text-caption);
}

.spacer { flex: 1; }
button { @include settings.button; }
</style>
