<script lang="ts">
import Chip from '#lib/components/Chip.svelte';
import ChipRow from '#lib/components/ChipRow.svelte';
import TagToken from '#lib/components/TagToken.svelte';
import Specimen from '../../Specimen.svelte';

const remove = (label: string) => ({ label, run: () => {} });
</script>

<div class="showcase">
  <Specimen caption="outlined — removable / plain">
    <ChipRow>
      <Chip remove={remove('remove amazon filter')}>text: amazon</Chip>
      <Chip>account: 3 selected</Chip>
    </ChipRow>
  </Specimen>

  <Specimen caption="filled — removable / plain">
    <ChipRow>
      <Chip variant="filled" remove={remove('Remove alias US$')}>US$</Chip>
      <Chip variant="filled">A$</Chip>
    </ChipRow>
  </Specimen>

  <Specimen caption="bare — removable / plain, TagToken label, nested in a bordered container">
    <div class="container">
      <Chip variant="bare" remove={remove('remove groceries')}><TagToken label="groceries" /></Chip>
      <Chip variant="bare"><TagToken label="rent" /></Chip>
    </div>
  </Specimen>

  <Specimen caption="accent — removable / plain (accrual spread chip)">
    <ChipRow>
      <Chip variant="accent" remove={remove('clear spread')}>↳ 30 Sep 2026</Chip>
      <Chip variant="accent">1 Jul 2026 ↳ 30 Sep 2026</Chip>
    </ChipRow>
  </Specimen>

  <Specimen caption="chip-row — mixed content (Outlined + Filled + Bare/TagToken)">
    <ChipRow>
      <Chip remove={remove('remove text filter')}>text: amazon</Chip>
      <Chip variant="filled" remove={remove('Remove alias US$')}>US$</Chip>
      <Chip variant="bare"><TagToken label="groceries" /></Chip>
    </ChipRow>
  </Specimen>
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 32px;
  padding: 24px;
}

.container {
  display: inline-flex;
  gap: 4px;
  padding: 4px 8px;
  border: 1px solid var(--bc-border);
  border-radius: var(--bc-radius-control);
  background: var(--bc-surface-alt);
}
</style>
