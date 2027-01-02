<script lang="ts">
import type { ReportCell, ReportTone, ReportTable as Table } from '#lib/api/generated/contract.ts';
import ReportTable from '#lib/reports/ReportTable.svelte';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { amount } from '#lib/testing/accounts.ts';
import { amountCell, statementDocument, textCell } from '#lib/testing/reports.ts';
import Specimen from '../../Specimen.svelte';

provideCurrencies({ list: [], refresh: () => {} });

const TONES: readonly ReportTone[] = ['neutral', 'good', 'warn', 'bad'];
const SPLIT = statementDocument()
  .sections.flatMap(({ blocks }) => blocks)
  .flatMap((block) => ('table' in block ? [block.table] : []));

const OVERVIEW: Table = {
  title: 'Statements',
  columns: [
    { label: 'Statement', align: 'start' },
    { label: 'Paid', align: 'start' },
    { label: 'Largest difference', align: 'end' },
    { label: 'Status', align: 'start' },
  ],
  rows: TONES.map((tone, i) => ({
    cells: [
      textCell(['2026-12', '2026-11', '2026-10', '2026-09'][i] ?? ''),
      tone === 'neutral' ? 'empty' : { date: '2026-12-29' },
      tone === 'neutral' ? 'empty' : amountCell(tone === 'bad' ? '-10.00' : '0.00'),
      textCell(
        { neutral: 'Not yet paid', good: 'Matches', warn: 'Needs attention', bad: 'Differs' }[tone],
      ),
    ],
    tone,
    target: null,
  })),
  footer: null,
};

const KINDS: readonly [kind: string, cell: ReportCell][] = [
  ['empty', 'empty'],
  ['text', textCell('<b>plain</b>')],
  ['amount', amountCell('-1234.50')],
  ['number', { number: amount('3').value }],
  ['percent', { percent: amount('0.125').value }],
  ['date', { date: '2026-12-15' }],
  ['account', { account: 'Liabilities :: Card' }],
  ['tag', { tag: 'trip:example' }],
];
const CELLS: Table = {
  title: null,
  columns: [
    { label: 'Kind', align: 'start' },
    { label: 'Cell', align: 'start' },
  ],
  rows: KINDS.map(([kind, cell]) => ({
    cells: [textCell(kind), cell],
    tone: 'neutral',
    target: null,
  })),
  footer: null,
};
const TARGETS: Table = {
  ...CELLS,
  rows: KINDS.map(([kind, cell]) => ({
    cells: [cell, textCell(kind)],
    tone: 'neutral',
    target: kind,
  })),
};

const TONED: Table = {
  ...CELLS,
  title: 'Wohnungsbaugenossenschaftsmitgliedsbeitrag',
  rows: TONES.flatMap((tone) =>
    [
      textCell('Wohnungsbaugenossenschaftsmitgliedsbeitrag'),
      { account: 'Liabilities :: Card' },
      { tag: 'trip:example' },
    ].map((cell) => ({ cells: [cell, textCell(tone)], tone, target: tone })),
  ),
};

const MONTHS = ['Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
const WIDE: Table = {
  title: 'Half a year, by category',
  columns: ['Category', ...MONTHS, 'Total'].map((label, i) => ({
    label,
    align: i === 0 ? 'start' : 'end',
  })),
  rows: ['Food', 'Leisure'].map((category, i) => ({
    cells: [
      { account: `Expenses :: ${category}` },
      ...MONTHS.map(() => amountCell('1200.00')),
      amountCell('7200.00'),
    ],
    tone: i === 0 ? 'neutral' : 'warn',
    target: category,
  })),
  footer: {
    cells: [textCell('Total'), ...MONTHS.map(() => amountCell('2400.00')), amountCell('14400.00')],
    tone: 'neutral',
    target: null,
  },
};

let clicked = $state('none');
const ontarget = (key: string) => {
  clicked = key;
};
</script>

<div class="showcase">
  <Specimen caption={`a statement with a mismatch — last owner clicked: ${clicked}`}>
    {#each SPLIT as table, i (i)}
      <ReportTable {table} {ontarget} />
    {/each}
  </Specimen>

  <Specimen caption="every tone, with a title and no footer">
    <ReportTable table={OVERVIEW} {ontarget} />
  </Specimen>

  <Specimen caption="every kind of cell"><ReportTable table={CELLS} {ontarget} /></Specimen>

  <Specimen caption="every kind of cell as the button of its row">
    <ReportTable table={TARGETS} {ontarget} />
  </Specimen>

  <Specimen caption="buttons in every tone, and a long word">
    <ReportTable table={TONED} {ontarget} />
  </Specimen>

  <Specimen caption="eight columns — scrolls sideways, with a shadow on the edge that hides more">
    <ReportTable table={WIDE} {ontarget} />
  </Specimen>

  <Specimen caption="no rows">
    <ReportTable table={{ ...OVERVIEW, title: null, rows: [] }} {ontarget} />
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
