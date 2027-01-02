<script lang="ts">
import { SERIES_COUNT } from '#lib/reports/chart/colours.ts';
import Specimen from '../../Specimen.svelte';

const SERIES = Array.from({ length: SERIES_COUNT }, (_, i) => `series-${i + 1}`);
const TONES = ['accent', 'good', 'warn', 'bad'];
/** Every series, then the first again, as a seventh label is drawn. */
const SEGMENTS = [...SERIES, 'series-1'];
</script>

{#snippet swatches(names: readonly string[])}
  <div class="swatches">
    {#each names as name (name)}
      <div class="swatch">
        <div class="fill" style:background={`var(--bc-${name})`}></div>
        {name}
      </div>
    {/each}
  </div>
{/snippet}

<div class="showcase">
  <Specimen caption="fills — one swatch per token">{@render swatches(SERIES)}</Specimen>

  <Specimen caption="the colours that carry meaning, for comparison">
    {@render swatches(TONES)}
  </Specimen>

  <Specimen caption="touching segments — in order, the seventh label wrapping to the first">
    <div class="segments">
      {#each SEGMENTS as name, i (i)}
        <div style:background={`var(--bc-${name})`}></div>
      {/each}
    </div>
  </Specimen>

  <Specimen caption="lines — 3px">
    <div class="lines">
      {#each SERIES as name (name)}
        <div style:background={`var(--bc-${name})`}></div>
      {/each}
    </div>
  </Specimen>
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 32px;
  padding: 24px;
}

.swatches,
.segments,
.lines {
  padding: 16px;
  background: var(--bc-surface);
  border: 1px solid var(--bc-border);
  border-radius: var(--bc-radius-card);
}

.swatches {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(80px, 1fr));
  gap: 16px;
}

.swatch {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
}

.fill {
  height: 40px;
  margin-bottom: 4px;
}

.segments {
  display: flex;

  div {
    flex: 1;
    height: 32px;
  }
}

.lines {
  display: grid;
  gap: 12px;

  div {
    height: 3px;
  }
}
</style>
