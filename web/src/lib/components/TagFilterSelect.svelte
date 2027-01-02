<script lang="ts">
import type { TagInfo } from '#lib/api/generated/contract.ts';
import { tagOptions } from './tag-options.ts';

interface Props {
  /** The accessible name. */
  label?: string;
  /** The select's `id`, for a visible label beside it. */
  id?: string;
  /** The `id` of a message about the value. */
  describedby?: string | undefined;
  /** The chosen tag, or `null` for none. */
  selected: TagInfo | null;
  /** Every tag; empty until they load. */
  known: readonly TagInfo[];
  onchange: (tag: TagInfo | null) => void;
  /** Whether `none` stops being on offer once a tag is chosen. */
  required?: boolean;
  disabled?: boolean;
}

/** Chooses one tag, such as the one a budget counts. It cannot create a tag. */
const {
  label = 'tag filter',
  id,
  describedby,
  selected,
  known,
  onchange,
  required = false,
  disabled = false,
}: Props = $props();

const options = $derived(tagOptions(known, selected));
</script>

<select
  {id}
  aria-label={label}
  aria-describedby={describedby}
  {disabled}
  bind:value={
    () => selected?.id ?? '',
    (id) => onchange(options.find((tag) => tag.id === id) ?? null)
  }
>
  {#if !required || selected === null}
    <option value="">none</option>
  {/if}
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
