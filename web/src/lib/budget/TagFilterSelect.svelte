<script lang="ts">
import type { TagInfo } from '#lib/api/generated/contract.ts';
import { tagOptions } from './tag-options.ts';

interface Props {
  /** The tag that a budget counts, or `null` to count everything. */
  selected: TagInfo | null;
  /** Every tag; empty until they load. */
  known: readonly TagInfo[];
  onchange: (tag: TagInfo | null) => void;
  disabled?: boolean;
}

/** Chooses a budget's tag filter. */
const { selected, known, onchange, disabled = false }: Props = $props();

const options = $derived(tagOptions(known, selected));
</script>

<select
  aria-label="tag filter"
  {disabled}
  bind:value={
    () => selected?.id ?? '',
    (id) => onchange(options.find((tag) => tag.id === id) ?? null)
  }
>
  <option value="">none</option>
  {#each options as { id, path } (id)}
    <option value={id}>{path}</option>
  {/each}
</select>

<style lang="scss">
select {
  width: 100%;
  padding: var(--bc-space-1) var(--bc-space-2);
  border: 1px solid var(--bc-border);
  border-radius: var(--bc-radius-control);
  background: var(--bc-bg);
  color: var(--bc-ink);
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
}
</style>
