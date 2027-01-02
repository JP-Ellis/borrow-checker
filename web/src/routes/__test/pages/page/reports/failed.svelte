<script lang="ts">
import { ApiError, type ReportParam } from '#lib/api/generated/contract.ts';
import { statementDocument, statementInfo } from '#lib/testing/reports.ts';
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
const NO_RUN = { ...IDLE, answers: false, withheld: false };
</script>

<div class="showcase">
  <Specimen caption="a parameter the report refuses">
    <StatementReport
      patch={{
        values: OLD,
        report: { ...NO_RUN, value: DOCUMENT, withheld: true, error: REFUSED },
      }}
    />
  </Specimen>
  <Specimen caption="a report that no definition has">
    <StatementReport patch={{ info: { ...IDLE, error: GONE }, report: NO_RUN }} />
  </Specimen>
  <Specimen caption="values in the address that the report did not use">
    <StatementReport
      patch={{ ignored: ['colour', 'paid-on'], report: { ...NO_RUN, busy: true } }}
    />
  </Specimen>
  <Specimen caption="a re-run that failed, with its parameters and the tags">
    <StatementReport
      patch={{
        info: { value: statementInfo(), error: LOCKED, busy: false },
        tags: { ...IDLE, error: LOCKED },
        report: { ...NO_RUN, value: DOCUMENT, answers: true, error: LOCKED },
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
