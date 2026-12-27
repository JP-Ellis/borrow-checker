<script lang="ts">
import Chip from '#lib/components/Chip.svelte';
import ChipRow from '#lib/components/ChipRow.svelte';
import { useCatalog } from '#lib/stores/catalog.svelte.ts';
import { useFilter } from '#lib/stores/filter.svelte.ts';
import { chips } from '#lib/wasm.ts';

/**
 * One removable chip per top-level conjunct of the query. Once the catalog
 * loads, a path shortens to its unique ending and a chip with a problem is
 * underlined.
 */
const { testid = 'filter-chips' }: { testid?: string } = $props();

const filter = useFilter();
const catalog = useCatalog();
const list = $derived(chips(filter.filter.query ?? '', catalog.snapshot));
</script>

{#if list.length > 0}
  <ChipRow {testid}>
    {#each list as chip (chip.key)}
      <Chip
        title={chip.title}
        remove={{ label: `remove ${chip.label} filter`, run: () => filter.removeChip(chip.text) }}
      >
        <button
          type="button"
          class="label"
          data-severity={chip.severity}
          aria-label={`edit ${chip.label} filter`}
        >
          <span class={chip.severity && `mark_${chip.severity}`}>{chip.label}</span>
        </button>
      </Chip>
    {/each}
    <button type="button" class="edit_query">edit query</button>
  </ChipRow>
{/if}

<style lang="scss">
/* A chip's label doubles as the button that edits it. */
.label {
  all: unset;
  cursor: pointer;

  &:focus-visible {
    outline: 1px solid var(--bc-accent);
    outline-offset: 2px;
  }
}

.edit_query {
  all: unset;
  cursor: pointer;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  color: var(--bc-ink-dim);

  &:hover,
  &:focus-visible {
    color: var(--bc-accent);
  }
}

.mark_error {
  text-decoration: underline wavy var(--bc-bad);
  text-underline-offset: 3px;
}

.mark_warning {
  text-decoration: underline dotted var(--bc-warn);
  text-underline-offset: 3px;
}
</style>
