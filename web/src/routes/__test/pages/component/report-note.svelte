<script lang="ts">
import type { ReportTone } from '#lib/api/generated/contract.ts';
import ReportNote from '#lib/reports/ReportNote.svelte';
import Specimen from '../../Specimen.svelte';

const TONES: readonly ReportTone[] = ['neutral', 'good', 'warn', 'bad'];
const LONG =
  'Three purchases have no usable processed date, so their own dates placed them on this statement. ' +
  'Check that the bank processed them before the statement closed.';
</script>

<div class="showcase">
  {#each TONES as tone (tone)}
    <Specimen caption={tone}>
      <ReportNote note={{ text: 'No transactions on Liabilities:Card.', tone }} />
    </Specimen>
  {/each}

  <Specimen caption="long text"><ReportNote note={{ text: LONG, tone: 'warn' }} /></Specimen>

  <Specimen caption="one long word, and markup shown as text">
    <ReportNote
      note={{ text: `<b>${'https://example.com/statement/'.repeat(6)}</b>`, tone: 'neutral' }}
    />
  </Specimen>
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 32px;
  padding: 24px;
}
</style>
