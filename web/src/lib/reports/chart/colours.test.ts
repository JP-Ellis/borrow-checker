import { expect, test } from 'vitest';
import type {
  ReportBlock,
  ReportCell,
  ReportChart,
  ReportChartKind,
  ReportDocument,
} from '#lib/api/generated/contract.ts';
import { amount } from '#lib/testing/accounts.ts';
import { seriesTokens } from './colours.ts';

const text = (value: string): ReportCell => ({ text: value });
const y = amount('1').value;

function chart(kind: ReportChartKind, series: ReportChart['series']): ReportBlock {
  return { chart: { title: null, kind, series, unit: null } };
}

/** A chart with one point per series. */
const stacked = (labels: string[]) =>
  chart(
    'stacked_bar',
    labels.map((label) => ({ label, points: [{ x: text('August'), y }] })),
  );

/** A chart of one series, whose label names no colour. */
const shares = (kind: 'pie' | 'split_bar', xs: ReportCell[]) =>
  chart(kind, [{ label: 'Share', points: xs.map((x) => ({ x, y })) }]);

/** A document with one section per list of blocks. */
const report = (...sections: ReportBlock[][]): ReportDocument => ({
  title: 'Card split',
  subtitle: null,
  sections: sections.map((blocks) => ({ title: null, collapsed: false, blocks })),
  warnings: [],
});

test('a label keeps its token across charts and sections, by first appearance', () => {
  const tokens = seriesTokens(
    report(
      [
        { note: { text: 'Sam', tone: 'neutral' } },
        shares('split_bar', [text('Alex'), text('Joint')]),
      ],
      [stacked(['Alex', 'Sam', 'Joint']), shares('pie', [text('Sam'), text('Rent')])],
    ),
  );
  expect([...tokens]).toEqual([
    ['Alex', '--bc-series-1'],
    ['Joint', '--bc-series-2'],
    ['Sam', '--bc-series-3'],
    ['Rent', '--bc-series-4'],
  ]);
});

test('the seventh label reuses the first token', () => {
  const tokens = seriesTokens(report([stacked(['a', 'b', 'c', 'd', 'e', 'f', 'g'])]));
  expect(tokens.get('f')).toBe('--bc-series-6');
  expect(tokens.get('g')).toBe('--bc-series-1');
});

test('a label may be any string', () => {
  const tokens = seriesTokens(report([stacked(['__proto__', '', 'constructor'])]));
  expect([...tokens.keys()]).toEqual(['__proto__', '', 'constructor']);
});

test('a share is labelled by the text of its cell, whatever its kind', () => {
  const cells: ReportCell[] = [
    'empty',
    { account: 'Liabilities :: Card' },
    { tag: 'trip:example' },
    { date: '2026-08-31' },
    { amount: amount('10.00') },
  ];
  expect([...seriesTokens(report([shares('pie', cells)])).keys()]).toEqual([
    '',
    'Liabilities :: Card',
    'trip:example',
    '2026-08-31',
    '10.00 AUD',
  ]);
});
