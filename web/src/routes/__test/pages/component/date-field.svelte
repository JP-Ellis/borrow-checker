<script lang="ts">
import type { IsoDate } from '#lib/api/generated/contract.ts';
import DateField from '#lib/components/DateField.svelte';
import Specimen from '../../Specimen.svelte';

let day = $state<IsoDate | null>('2026-12-16');
const set = (date: IsoDate | null) => {
  day = date;
};
</script>

<div class="showcase">
  <Specimen caption="live">
    <DateField label="live" value={day} onchange={set} />
  </Specimen>
  <Specimen caption="empty">
    <DateField label="empty" value={null} onchange={() => {}} />
  </Specimen>
  <Specimen caption="outlined, as in a form">
    <DateField label="outlined" value={day} onchange={set} outlined />
  </Specimen>
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 24px;
  padding: 24px;
}
</style>
