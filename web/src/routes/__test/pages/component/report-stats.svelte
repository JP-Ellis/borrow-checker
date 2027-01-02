<script lang="ts">
import type { ReportStat, ReportTone } from '#lib/api/generated/contract.ts';
import ReportStats from '#lib/reports/ReportStats.svelte';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { amountCell, statementDocument, textCell } from '#lib/testing/reports.ts';
import Specimen from '../../Specimen.svelte';

provideCurrencies({ list: [], refresh: () => {} });

const TONES: readonly ReportTone[] = ['neutral', 'good', 'warn', 'bad'];
const PAID = statementDocument()
  .sections.flatMap(({ blocks }) => blocks)
  .flatMap((block) => ('stats' in block ? block.stats : []));
const UNPAID: ReportStat[] = [
  { label: 'Expected', value: amountCell('475.00'), tone: 'neutral' },
  { label: 'Recorded', value: 'empty', tone: 'neutral' },
  { label: 'Difference', value: 'empty', tone: 'neutral' },
];
const WIDE: ReportStat[] = [
  ...Array.from({ length: 6 }, (_, i) => ({
    label: `Figure ${i + 1}`,
    value: amountCell(`${i + 1}00.00`),
    tone: 'neutral' as const,
  })),
  { label: 'Large', value: amountCell('-1234567.89'), tone: 'bad' },
  {
    label: 'Account',
    value: { account: 'Expenses :: Household :: Subscriptions' },
    tone: 'neutral',
  },
  {
    label: 'Wohnungsbaugenossenschaftsmitgliedsbeitrag',
    value: textCell('Wohnungsbaugenossenschaftsmitgliedsbeitrag'),
    tone: 'warn',
  },
];
</script>

<div class="showcase">
  <Specimen caption="a paid statement"><ReportStats stats={PAID} /></Specimen>

  <Specimen caption="an unpaid statement — a missing figure is a dash">
    <ReportStats stats={UNPAID} />
  </Specimen>

  <Specimen caption="every tone">
    <ReportStats
      stats={TONES.map((tone) => ({ label: tone, value: amountCell('-10.00'), tone }))}
    />
  </Specimen>

  <Specimen caption="nine figures, with a large amount, a path and a long word"
    ><ReportStats stats={WIDE} /></Specimen
  >

  <Specimen caption="one figure, which is text">
    <ReportStats stats={[{ label: 'Status', value: textCell('Not yet paid'), tone: 'neutral' }]} />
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
