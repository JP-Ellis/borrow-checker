<script lang="ts">
import type { Snippet } from 'svelte';
import ErrorBanner from '#lib/components/ErrorBanner.svelte';
import { canConfirm, type Preview, sendsCascade } from './preview.ts';
import type { LifecycleWrite } from './write.svelte.ts';

interface Props {
  action: 'close' | 'archive';
  preview: Preview;
  write: Pick<LifecycleWrite, 'busy' | 'error'>;
  /** `cascade` is whether the descendants listed go too. */
  onconfirm: (cascade: boolean) => void;
  /** What the action needs from the user. */
  field?: Snippet;
  /** What the preview found besides the descendants. */
  warnings?: Snippet;
}

/** What closing or archiving an account would do, and the button that does it. */
const { action, preview, write, onconfirm, field, warnings }: Props = $props();

/** The descendants the user ticked the box for. A tick covers no other list. */
let tickedFor = $state<string>();
const listed = $derived(preview.state === 'ready' ? JSON.stringify(preview.cascade) : undefined);
const ticked = $derived(listed !== undefined && tickedFor === listed);
</script>

<section aria-label={`${action} account`}>
  {@render field?.()}
  {#if preview.state === 'loading'}
    <p class="muted">// previewing…</p>
  {:else if preview.state === 'failed'}
    <p class="warn" role="status">preview unavailable — {preview.message}</p>
  {:else if preview.state === 'ready'}
    {#if preview.cascade.length > 0}
      <label>
        <input
          type="checkbox"
          bind:checked={() => ticked, (on) => (tickedFor = on ? listed : undefined)}
        >
        {action} these too
      </label>
      <ul aria-label="cascade">
        {#each preview.cascade as { id, name } (id)}
          <li>{name}</li>
        {/each}
      </ul>
    {/if}
    {@render warnings?.()}
  {/if}
  {#if write.error !== undefined}
    <ErrorBanner message={write.error} />
  {/if}
  <div class="actions">
    <button
      type="button"
      disabled={write.busy || !canConfirm(preview, ticked)}
      onclick={() => onconfirm(sendsCascade(preview, ticked))}
    >
      {action}
    </button>
  </div>
</section>

<style lang="scss">
@use 'mixins/focus';

section {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-2);
  padding: var(--bc-space-3) var(--bc-space-4);
  border-left: 1px solid var(--bc-border);
  background: var(--bc-surface-alt);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-data);
  color: var(--bc-ink-soft);
  white-space: normal;
}

.muted { color: var(--bc-ink-mute); }
.warn { color: var(--bc-warn); }

label {
  display: flex;
  align-items: center;
  gap: var(--bc-space-2);

  input:focus-visible { @include focus.focus-ring(2px); }
}

ul {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-1);
  padding-left: var(--bc-space-5);
}

li { color: var(--bc-ink); }

.actions { display: flex; }

button {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  padding: var(--bc-space-1) var(--bc-space-3);
  border: 1px solid var(--bc-accent);
  border-radius: var(--bc-radius-control);
  background: var(--bc-accent);
  color: var(--bc-bg);
  cursor: pointer;

  &:focus-visible {
    border-color: var(--bc-border-strong);
    @include focus.focus-ring(2px);
  }

  &:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }
}
</style>
