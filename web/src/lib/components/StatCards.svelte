<script module lang="ts">
const MIN_CARD_PX = 160;
const GAP_PX = 12;

/** The most columns that fit, less any that would leave one card alone on the last row. */
function columns(count: number, width: number): number {
  const fit = Math.max(Math.floor((width + GAP_PX) / (MIN_CARD_PX + GAP_PX)), 1);
  let cols = Math.min(count, fit);
  while (cols > 1 && count % cols === 1) cols -= 1;
  return cols;
}
</script>

<script lang="ts">
import type { Snippet } from 'svelte';

/** A row of `StatCard`s that wraps to fit. `count` is how many it holds. */
const { count, children }: { count: number; children: Snippet } = $props();

let width = $state(0);
// One row until the first measurement.
const cols = $derived(width > 0 ? columns(count, width) : count);
</script>

<div class="cards" style:--stat-cols={cols} bind:offsetWidth={width}>{@render children()}</div>

<style lang="scss">
.cards {
  display: flex;
  flex-wrap: wrap;
  gap: var(--bc-space-4);
}
</style>
