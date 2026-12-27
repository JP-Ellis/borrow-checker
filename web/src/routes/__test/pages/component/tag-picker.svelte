<script lang="ts">
import type { TagInfo } from '#lib/api/generated/contract.ts';
import TagPicker from '#lib/components/TagPicker.svelte';

let known = $state.raw<readonly TagInfo[]>([
  { id: 't1', path: 'person:alice' },
  { id: 't2', path: 'person:bob' },
  { id: 't3', path: 'category:food' },
  { id: 't4', path: 'category:transport' },
  { id: 't5', path: 'project:borrow-checker' },
]);
let tags = $state.raw<readonly TagInfo[]>([]);
</script>

<div class="showcase">
  <TagPicker
    {tags}
    {known}
    onchange={(chosen) => {
      tags = chosen;
    }}
    oncreated={(tag) => {
      known = [...known, tag];
    }}
  />
  <p>selected: {tags.map(({ path }) => path).join(', ')}</p>
</div>

<style lang="scss">
.showcase {
  max-width: 32rem;
  padding: 1rem;
}

p {
  margin-top: 1rem;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
}
</style>
