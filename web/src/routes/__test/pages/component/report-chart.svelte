<script lang="ts">
import type {
  ReportChart as Chart,
  ReportCell,
  ReportChartKind,
  ReportDocument,
} from '#lib/api/generated/contract.ts';
import { seriesTokens } from '#lib/reports/chart/colours.ts';
import ReportChart from '#lib/reports/chart/ReportChart.svelte';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { amount } from '#lib/testing/accounts.ts';
import { commodity } from '#lib/testing/definitions.ts';
import { statementDocument, textCell } from '#lib/testing/reports.ts';
import Specimen from '../../Specimen.svelte';

provideCurrencies({ list: [commodity('AUD', 'A$')], refresh: () => {} });

const OWNERS = ['Alex', 'Sam', 'Joint'];
const LONG = 'Donaudampfschifffahrtselektrizitätenhauptbetriebswerkbauunterbeamtengesellschaft';

/** Text cells for a position each. */
const cells = (...labels: string[]) => labels.map(textCell);
const months = (count: number): ReportCell[] =>
  Array.from({ length: count }, (_, i) =>
    textCell(`${2026 + Math.floor(i / 12)}-${String((i % 12) + 1).padStart(2, '0')}`),
  );

/** A chart of `labels` over `xs`. `value` gives whole dollars. */
function chart(
  kind: ReportChartKind,
  labels: readonly string[],
  xs: readonly ReportCell[],
  value: (point: number, series: number) => number,
  fields: Partial<Chart> = {},
): Chart {
  const series = labels.map((label, s) => ({
    label,
    points: xs.map((x, p) => ({ x, y: amount(String(value(p, s))).value })),
  }));
  return { title: null, kind, unit: 'AUD', series, ...fields };
}

const wave = (p: number, s: number) => 400 + ((p * 137 + s * 211) % 500) + s * 90;
const swing = (p: number, s: number) => wave(p, s) - 700;
const SPLIT = statementDocument()
  .sections.flatMap(({ blocks }) => blocks)
  .flatMap((block) => ('chart' in block ? [block.chart] : []));
const CATEGORIES = ['Food', 'Rent', 'Travel', 'Leisure', 'Health', 'Gifts', 'Other'];

const SPECIMENS: readonly [caption: string, chart: Chart][] = [
  ['bar', chart('bar', OWNERS, months(4), wave, { title: 'Spending by owner' })],
  ['stacked bar', chart('stacked_bar', OWNERS, months(4), wave, { title: 'Spending by owner' })],
  ['line', chart('line', OWNERS, months(6), wave, { title: 'Spending by owner' })],
  ['area', chart('area', OWNERS, months(6), wave, { title: 'Spending by owner' })],
  ['pie', chart('pie', ['Share'], cells(...OWNERS), wave, { title: 'Share of the statement' })],
  ...SPLIT.map((split): [string, Chart] => ['split bar — the example statement', split]),
  ['one point — bar', chart('bar', ['Alex'], months(1), wave)],
  ['one point — line', chart('line', ['Alex'], months(1), wave)],
  ['one point — area', chart('area', ['Alex'], months(1), wave)],
  ['one share — pie', chart('pie', ['Share'], cells('Alex'), wave)],
  ['negative values — bar', chart('bar', ['Alex', 'Sam'], months(5), swing)],
  ['negative values — stacked bar', chart('stacked_bar', OWNERS, months(5), swing)],
  ['negative values — area', chart('area', ['Alex', 'Sam'], months(5), swing)],
  ['twelve positions — stacked bar', chart('stacked_bar', OWNERS, months(12), wave)],
  [
    'twelve positions — bar, which scrolls on a phone',
    chart('bar', [...OWNERS, 'Shared'], months(12), wave),
  ],
  ['200 positions — bar, which scrolls', chart('bar', ['Alex'], months(200), wave)],
  ['200 positions — line', chart('line', OWNERS, months(200), wave)],
  [
    'seven series — the seventh has the colour of the first',
    chart('stacked_bar', CATEGORIES, months(4), wave),
  ],
  ['seven series — line', chart('line', CATEGORIES, months(6), wave)],
  ['seven shares — pie', chart('pie', ['Share'], cells(...CATEGORIES), wave)],
  [
    'labels that repeat, are empty or are one long word',
    chart('bar', ['', LONG], cells('Alex', 'Alex', '', LONG), wave, { title: LONG }),
  ],
  [
    'a stacked segment of 1% of the axis, between two others and at the top',
    chart('stacked_bar', CATEGORIES.slice(0, 4), months(3), (_, s) => [490, 10, 490, 10][s] ?? 0),
  ],
  ...(['pie', 'split_bar'] as const).map((kind): [string, Chart] => [
    `a share of 0.3% — ${kind}`,
    chart(kind, ['Expected'], cells(...OWNERS), (p) => [500, 3, 497][p] ?? 0),
  ]),
  [
    'shares that are tiny, zero or have a long label',
    chart(
      'split_bar',
      ['Share'],
      cells('Alex', 'Sam', 'Joint', LONG),
      (p) => [9000, 0, 9, 991][p] ?? 0,
    ),
  ],
  ['no unit, and many digits', chart('line', ['Ratio'], months(4), (p) => p / 3, { unit: null })],
  ['all zero', chart('bar', OWNERS, months(3), () => 0, { title: 'Spending by owner' })],
  ['no series', chart('line', [], [], () => 0)],
];

const REPORT: ReportDocument = {
  title: 'Charts',
  subtitle: null,
  sections: [
    { title: null, collapsed: false, blocks: SPECIMENS.map(([, one]) => ({ chart: one })) },
  ],
  warnings: [],
};
const tokens = seriesTokens(REPORT);
</script>

<div class="showcase">
  {#each SPECIMENS as [caption, one] (caption)}
    <Specimen {caption}><ReportChart chart={one} {tokens} /></Specimen>
  {/each}
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 32px;
  padding: 24px;
}
</style>
