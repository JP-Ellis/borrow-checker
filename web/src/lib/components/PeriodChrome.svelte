<script lang="ts">
import type { PeriodOption } from '#lib/period.ts';

interface Props {
  /** The window between the step buttons; `null` hides both. */
  label: string | null;
  /** The name of the option chosen. */
  selected: string;
  options: readonly PeriodOption[];
  onstep: (forward: boolean) => void;
  onselect: (name: string) => void;
  /** Adds a button that jumps to the latest period. */
  latest?: { run: () => void; busy: boolean } | undefined;
  compact: boolean;
  disabled?: boolean;
}

/** `◀ label ▶` and the list of periods. The wrapper decides what each does. */
const {
  label,
  selected,
  options,
  onstep,
  onselect,
  latest,
  compact,
  disabled = false,
}: Props = $props();
</script>

<div class={['nav', compact && 'compact', disabled && 'disabled']}>
  {#if label !== null}
    <button type="button" aria-label="previous period" {disabled} onclick={() => onstep(false)}>
      ◀
    </button>
    <span class="window">{label}</span>
    <button type="button" aria-label="next period" {disabled} onclick={() => onstep(true)}>
      ▶
    </button>
    {#if latest}
      <button
        type="button"
        aria-label="latest period"
        title="jump to the latest matching transaction"
        disabled={disabled || latest.busy}
        onclick={latest.run}
      >
        ⇥
      </button>
    {/if}
  {/if}
  <select aria-label="period" {disabled} bind:value={() => selected, onselect}>
    {#each options as [name, text] (name)}
      <option value={name}>{text}</option>
    {/each}
  </select>
</div>

<style lang="scss">
@use 'mixins/interactive';

.nav {
  display: flex;
  align-items: center;
  gap: var(--bc-space-2);
  flex-wrap: wrap;
}

button {
  background: none;
  border: 1px solid var(--bc-border);
  border-radius: var(--bc-radius-control);
  padding: var(--bc-space-1) var(--bc-space-3);
  font-family: var(--bc-font-mono);
  color: var(--bc-ink);
  cursor: pointer;

  @include interactive.button-interactive();
}

.window {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-body);
  font-weight: 600;
  min-width: 140px;
  text-align: center;
}

select {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  border: 1px solid var(--bc-border);
  border-radius: var(--bc-radius-control);
  padding: var(--bc-space-1) var(--bc-space-2);
  background: var(--bc-bg);
  color: var(--bc-ink);
}

.compact .window {
  min-width: 96px;
  font-size: var(--bc-text-caption);
}

.disabled {
  opacity: 0.4;
  pointer-events: none;
}
</style>
