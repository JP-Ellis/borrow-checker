<script lang="ts">
import { statementDocument } from '#lib/testing/reports.ts';
import Specimen from '../../../Specimen.svelte';
import StatementReport from '../../../StatementReport.svelte';

const NOTHING = { value: undefined, error: undefined, busy: true };
</script>

<div class="showcase">
  <Specimen caption="before the parameters have loaded">
    <StatementReport patch={{ info: NOTHING, report: { ...NOTHING, answers: false } }} />
  </Specimen>
  <Specimen caption="the first run">
    <StatementReport patch={{ report: { ...NOTHING, answers: false } }} />
  </Specimen>
  <Specimen caption="another statement is on its way">
    <StatementReport
      patch={{
        values: [{ key: 'statement', value: { choice: '2026-11' } }],
        report: { ...NOTHING, value: statementDocument(), answers: false },
      }}
    />
  </Specimen>
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 32px;
  padding: 24px 0;
}
</style>
