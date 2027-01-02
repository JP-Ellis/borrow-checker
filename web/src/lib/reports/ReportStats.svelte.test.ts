import { expect, test } from 'vitest';
import { render } from 'vitest-browser-svelte';
import type { ReportStat } from '#lib/api/generated/contract.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import Harness from '#lib/testing/Harness.svelte';
import { amountCell } from '#lib/testing/reports.ts';
import ReportStats from './ReportStats.svelte';

test('a figure that is missing shows a dash, and one to look at a mark', async () => {
  const stats: ReportStat[] = [
    { label: 'Recorded', value: 'empty', tone: 'neutral' },
    { label: 'Carried', value: amountCell('12.00'), tone: 'warn' },
  ];
  const screen = await render(Harness, {
    provide: () => provideCurrencies({ list: [], refresh: () => {} }),
    component: ReportStats,
    with: { stats },
  });

  await expect.element(screen.getByText('—')).toBeVisible();
  const figure = screen.getByText(/A\$12\.00/);
  const mark = { name: 'needs attention' };
  await expect.element(figure.getByRole('img', mark)).toBeVisible();
  expect(screen.getByRole('img', mark).elements()).toHaveLength(1);
});
