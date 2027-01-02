<script lang="ts">
import { ApiError, type ReportParam } from '#lib/api/generated/contract.ts';
import { statementDocument } from '#lib/testing/reports.ts';
import Specimen from '../../../Specimen.svelte';
import StatementReport from '../../../StatementReport.svelte';

const REFUSED = new ApiError({
  kind: 'validation',
  detail: '`statement`: `1999-01` is not one of the choices',
});
const LOCKED = new ApiError({ kind: 'internal', detail: 'database is locked' });
const GONE = new ApiError({ kind: 'not_found', detail: "a report definition named 'split'" });
const OLD: ReportParam[] = [{ key: 'statement', value: { choice: '1999-01' } }];
const DOCUMENT = statementDocument();
const IDLE = { value: undefined, error: undefined, busy: false };
</script>

<div class="showcase">
  <Specimen caption="a parameter the report refuses">
    <StatementReport
      patch={{
        values: OLD,
        report: { value: DOCUMENT, answers: false, error: REFUSED, busy: false },
      }}
    />
  </Specimen>
  <Specimen caption="a report that no definition has">
    <StatementReport
      patch={{ info: { ...IDLE, error: GONE }, report: { ...IDLE, answers: false } }}
    />
  </Specimen>
  <Specimen caption="values in the address that could not be read">
    <StatementReport
      patch={{ ignored: ['colour', 'paid-on'], report: { ...IDLE, answers: false, busy: true } }}
    />
  </Specimen>
  <Specimen caption="a re-run that failed">
    <StatementReport
      patch={{ report: { value: DOCUMENT, answers: true, error: LOCKED, busy: false } }}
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
