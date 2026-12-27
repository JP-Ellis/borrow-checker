<script lang="ts">
import TagToken from '#lib/components/TagToken.svelte';
import Specimen from '../../Specimen.svelte';
</script>

<div class="showcase">
  <Specimen caption="default tone and various paths">
    <div class="row">
      <TagToken label="default" />
      <TagToken label="expenses:food" />
      <TagToken label="a:very:deeply:nested:path" />
    </div>
  </Specimen>

  <Specimen caption="all syntax-colour tone variables">
    <div class="row">
      <TagToken label="keyword" tone="--bc-keyword" />
      <TagToken label="string" tone="--bc-string" />
      <TagToken label="number" tone="--bc-number" />
      <TagToken label="type" tone="--bc-type" />
      <TagToken label="fn" tone="--bc-fn" />
      <TagToken label="comment" tone="--bc-comment" />
    </div>
  </Specimen>
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 24px;
  padding: 24px;
}

.row {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
</style>
