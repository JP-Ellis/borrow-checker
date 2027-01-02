import { expect, test } from 'vitest';
import { render } from 'vitest-browser-svelte';
import type { ReportChart as Chart, ReportCell } from '#lib/api/generated/contract.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { amount } from '#lib/testing/accounts.ts';
import Harness from '#lib/testing/Harness.svelte';
import { textCell } from '#lib/testing/reports.ts';
import { seriesTokens } from './colours.ts';
import ReportChart from './ReportChart.svelte';

const points = (xs: readonly ReportCell[], ys: readonly string[]) =>
  xs.map((x, i) => ({ x, y: amount(ys[i] ?? '0').value }));

/** Two owners over two statements. */
const OWNERS: Chart = {
  title: 'Spending',
  kind: 'bar',
  unit: 'AUD',
  series: ['Alex', 'Sam'].map((label) => ({
    label,
    points: points([textCell('2026-11'), textCell('2026-12')], ['1500.00', '-500.00']),
  })),
};
/** Two owners' shares of one statement. */
const SHARES: Chart = {
  ...OWNERS,
  kind: 'pie',
  series: [
    { label: 'Expected', points: points([textCell('Alex'), textCell('Sam')], ['1500.00', '500']) },
  ],
};

const show = (chart: Chart, tokens: ReadonlyMap<string, string> = new Map()) =>
  render(Harness, {
    provide: () => provideCurrencies({ list: [], refresh: () => {} }),
    component: ReportChart,
    with: { chart, tokens },
  });

/** How many marks of each shape `image` has. The bars of one column count once. */
function marks(image: Element): Record<string, number> {
  const seen = new Set<string>();
  const counts: Record<string, number> = {};
  for (const [i, mark] of image.querySelectorAll('rect, polyline, polygon, path').entries()) {
    const place = `${mark.tagName} ${mark.getAttribute('x') ?? i}`;
    if (!seen.has(place)) counts[mark.tagName] = (counts[mark.tagName] ?? 0) + 1;
    seen.add(place);
  }
  return counts;
}

test.each([
  ['bar', OWNERS, 'bar chart', 'Alex Sam', { rect: 4 }],
  ['stacked_bar', OWNERS, 'stacked bar chart', 'Alex Sam', { rect: 2 }],
  ['line', OWNERS, 'line chart', 'Alex Sam', { polyline: 2 }],
  ['area', OWNERS, 'area chart', 'Alex Sam', { polygon: 2, polyline: 2 }],
  ['pie', SHARES, 'pie chart', 'Alex 75% Sam 25%', { path: 2 }],
  ['split_bar', SHARES, 'split bar chart', 'Alex 75% Sam 25%', { rect: 2 }],
] as const)(
  '%s renders its marks, a legend and a data table',
  async (kind, data, type, names, drawn) => {
    const screen = await show({ ...data, kind });
    const image = screen.getByRole('img', { name: `Spending, ${type}`, exact: true });
    await expect.element(image).toBeVisible();
    expect(marks(image.element())).toEqual(drawn);

    const legend = screen.getByRole('list', { name: 'Legend' });
    await expect.element(legend).toHaveTextContent(names);

    const table = screen.getByRole('table');
    await expect.element(table).not.toBeInTheDocument();
    await screen.getByText('Data', { exact: true }).click();
    await expect.element(table).toBeVisible();
    await expect.element(table.getByRole('cell', { name: 'A$1,500.00' }).first()).toBeVisible();
  },
);

test.each([
  ['bar', 'A$1.5K', '\u2212A$500'],
  ['stacked_bar', 'A$3K', '\u2212A$1K'],
] as const)('the axis of a %s chart runs from %s to %s, without a plus', async (kind, max, min) => {
  const screen = await show({ ...OWNERS, kind });
  await expect.element(screen.getByText(max, { exact: true })).toBeVisible();
  await expect.element(screen.getByText(min, { exact: true })).toBeVisible();
});

test('a tiny share stays visible, and keeps its own percentage', async () => {
  const xs = ['Alex', 'Sam', 'Joint', 'Shared'].map(textCell);
  const screen = await show({
    ...SHARES,
    kind: 'split_bar',
    series: [{ label: 'Expected', points: points(xs, ['500', '3', '0', '497']) }],
  });
  const rects = screen.getByRole('img').element().querySelectorAll('rect');
  const widths = [...rects].map((rect) => rect.width.baseVal.value);

  expect(widths[1]).toBeCloseTo(1.5 / 1.012);
  expect(widths[2]).toBe(0);
  expect(widths.reduce((sum, width) => sum + width)).toBeCloseTo(100);
  await expect
    .element(screen.getByRole('list', { name: 'Legend' }))
    .toHaveTextContent('Alex 50% Sam 0.3% Joint 0% Shared 49.7%');
});

test.each(['pie', 'split_bar'] as const)('an untitled %s is titled by its series', async (kind) => {
  const screen = await show({ ...SHARES, kind, title: null });
  await expect.element(screen.getByText('Expected', { exact: true }).first()).toBeVisible();
  await expect.element(screen.getByRole('img', { name: /^Expected, / })).toBeVisible();
});

test('the data of a chart is named after it', async () => {
  const screen = await show(OWNERS);
  const summary = screen.getByText('Data', { exact: true });
  await expect.element(summary).toHaveAccessibleName('Data, Spending, bar chart');
});

test('the plot takes the focus only while it is wider than its page', async () => {
  const xs = Array.from({ length: 40 }, () => textCell('2026-12'));
  const series = [
    {
      label: 'Alex',
      points: points(
        xs,
        xs.map(() => '1'),
      ),
    },
  ];
  const screen = await show({ ...OWNERS, series });
  const region = screen.getByRole('region', { name: 'Spending, bar chart' });
  screen.container.style.width = '300px';
  await expect.element(region).toHaveAttribute('tabindex', '0');

  screen.container.style.width = '900px';
  await expect.element(region).not.toBeInTheDocument();
});

const uneven = OWNERS.series.map((series, i) => ({ ...series, points: series.points.slice(i) }));
test.each<[string, Partial<Chart>]>([
  ['all-zero values', { series: [{ label: 'Alex', points: points([textCell('a')], ['0.00']) }] }],
  ['no series', { series: [] }],
  ['series of different lengths', { series: uneven }],
  [
    'a negative share',
    { kind: 'pie', series: [{ label: 'Alex', points: points([textCell('a')], ['-1']) }] },
  ],
])('a chart with %s says there is nothing to plot', async (_, fields) => {
  const screen = await show({ ...OWNERS, ...fields });
  await expect.element(screen.getByText('// nothing to plot')).toBeVisible();
  await expect.element(screen.getByRole('img')).not.toBeInTheDocument();

  await screen.getByText('Data', { exact: true }).click();
  await expect.element(screen.getByRole('table')).toBeInTheDocument();
});

test('a label takes the colour the report assigned it', async () => {
  const cells = [{ account: 'Liabilities :: Card' }, { amount: amount('10.00') }];
  const chart: Chart = {
    ...SHARES,
    series: [{ label: 'Share', points: points(cells, ['3', '1']) }],
  };
  const blocks = [{ chart: OWNERS }, { chart }];
  const tokens = seriesTokens({
    title: 'Card split',
    subtitle: null,
    sections: [{ title: null, collapsed: false, blocks }],
    warnings: [],
  });
  const screen = await show(chart, tokens);
  const swatch = (text: string) =>
    screen.getByRole('listitem').filter({ hasText: text }).element().querySelector('svg');

  expect(swatch('Liabilities :: Card')?.style.color).toBe('var(--bc-series-3)');
  expect(swatch('A$10.00')?.style.color).toBe('var(--bc-series-4)');
});

test('labels may repeat or be empty', async () => {
  const xs = ['', '', 'Alex', 'Alex'].map(textCell);
  const screen = await show({
    ...SHARES,
    series: [{ label: '', points: points(xs, ['1', '1', '1', '1']) }],
  });
  const items = screen.getByRole('listitem').elements();
  expect(items.map((item) => item.textContent?.replaceAll(/\s+/g, ' ').trim())).toEqual([
    '— 25%',
    '— 25%',
    'Alex 25%',
    'Alex 25%',
  ]);
});
