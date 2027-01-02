<script lang="ts">
import type { Snippet } from 'svelte';
import Scroller from '../Scroller.svelte';
import { labelStep } from './geometry.ts';

interface Props {
  /** The name of the chart. */
  label: string;
  min: string;
  max: string;
  /** The label of each position, left to right. */
  xs: readonly string[];
  /** The least and the greatest width of a position, in px. */
  slot?: { min: number; max: number };
  /** The chart, whose view box is `0 0 100 60`. */
  children: Snippet;
}

/**
 * The labels around a plot. They are HTML, because the plot stretches. A plot
 * too wide for the page scrolls beside its value axis.
 */
const { label, min, max, xs, slot, children }: Props = $props();

let width = $state(0);
const step = $derived(
  labelStep({ count: xs.length, width, longest: Math.max(...xs.map((x) => x.length)) }),
);
</script>

<div class="axes">
  <div class="values" aria-hidden="true">
    <span>{max}</span>
    <span>{min}</span>
  </div>
  <Scroller {label}>
    <div
      bind:clientWidth={width}
      style:min-width={slot && `${slot.min * xs.length}px`}
      style:max-width={slot && `${slot.max * xs.length}px`}
    >
      {@render children()}
      <div
        class="positions"
        style:grid-template-columns={`repeat(${xs.length}, minmax(0, 1fr))`}
        aria-hidden="true"
      >
        {#each xs as x, i (i)}
          {#if i % step === 0 && i + step <= xs.length}
            <span class={{ centred: step === 1 }} style:grid-column={`${i + 1} / span ${step}`}>
              {x}
            </span>
          {/if}
        {/each}
      </div>
    </div>
  </Scroller>
</div>

<style lang="scss">
@use 'chart';

.axes {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  gap: var(--bc-space-3);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  line-height: 1;
  color: var(--bc-ink-soft);
}

/* The plot runs from 4 to 52 of the 60 units. Each label is centred on its end. */
.values {
  display: flex;
  flex-direction: column;
  justify-content: space-between;
  box-sizing: border-box;
  max-width: 14ch;
  height: 60 * chart.$unit;
  padding-block: calc(#{4 * chart.$unit} - 0.5em) calc(#{8 * chart.$unit} - 0.5em);
  text-align: end;
  overflow-wrap: anywhere;
}

.positions {
  display: grid;
  margin-block-start: calc(-5 * #{chart.$unit});
  padding-block-end: var(--bc-space-2);
  line-height: 1.3;

  span {
    padding-inline-end: var(--bc-space-1);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .centred {
    padding-inline: var(--bc-space-05);
    text-align: center;
  }
}
</style>
