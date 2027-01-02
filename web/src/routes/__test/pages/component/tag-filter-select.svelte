<script lang="ts">
import type { TagInfo } from '#lib/api/generated/contract.ts';
import TagFilterSelect from '#lib/components/TagFilterSelect.svelte';
import Specimen from '../../Specimen.svelte';

const TAGS: readonly TagInfo[] = [
  { id: 't1', path: 'person:alice' },
  { id: 't2', path: 'person:bob' },
];

let chosen = $state.raw<TagInfo | null>(null);
const keep = () => {};
</script>

<div class="showcase">
  <Specimen caption="live">
    <TagFilterSelect selected={chosen} known={TAGS} onchange={(tag) => (chosen = tag)} />
  </Specimen>
  <Specimen caption="a tag the list lacks">
    <TagFilterSelect selected={{ id: 't3', path: 'old:tag' }} known={TAGS} onchange={keep} />
  </Specimen>
  <Specimen caption="a tag that must stay chosen">
    <TagFilterSelect
      label="owner"
      required
      selected={TAGS[0] ?? null}
      known={TAGS}
      onchange={keep}
    />
  </Specimen>
  <Specimen caption="disabled">
    <TagFilterSelect selected={TAGS[0] ?? null} known={TAGS} onchange={keep} disabled />
  </Specimen>
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 24px;
  padding: 24px;
  max-width: 320px;
}
</style>
