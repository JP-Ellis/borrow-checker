/**
 * The dashboard's cash-flow chart follows the global filter. In all time it
 * plots the seed's seven months, this month last. Under `tag:recurring` the
 * CreditCard account keeps a charge of 22.99 six months back, and a charge of
 * 80.00 and a refund of 15.00 this month.
 */
import type { Locator, Page } from '@playwright/test';

import { removeChip } from './support/accounts.js';
import { expect, test } from './support/app.js';
import { openAccount } from './support/nav.js';
import { chipLabels, commitTagToken } from './support/query.js';

const MONTHS = 7;

function chart(page: Page): Locator {
  return page.getByTestId('dashboard-sparkline');
}

/**
 * The plotted heights of the inflow and the outflow line, oldest month first.
 * The lines share one axis, so 0 is the lowest point on either and 1 the
 * highest. A chart with no data yields two empty lines.
 */
async function heights(page: Page): Promise<number[][]> {
  const lines = await chart(page).locator('svg :is(polyline, path)[fill="none"]').evaluateAll(
    (shapes) => shapes.map((s) => s.getAttribute('points') ?? s.getAttribute('d') ?? ''),
  );
  // Coordinates alternate x and y.
  const ys = lines.map((line) => (line.match(/-?[\d.]+/g) ?? []).map(Number).filter((_, i) => i % 2 === 1));
  const top = Math.min(...ys.flat());
  const bottom = Math.max(...ys.flat());
  return ys.map((line) => line.map((y) => Math.round(((bottom - y) / (bottom - top)) * 100) / 100));
}

/** Points at the month `index` places from the left and asserts the figures the chart reads out. */
async function expectMonth(page: Page, index: number, inflow: string, outflow: string): Promise<void> {
  const now = new Date();
  const month = new Date(now.getFullYear(), now.getMonth() - (MONTHS - 1 - index), 1)
    .toLocaleDateString('en-US', { month: 'short' }).toLowerCase();
  const plot = chart(page).locator('svg');
  const readout = chart(page).getByText(`${inflow} · ${outflow}`);
  // A filter change can move the chart from under the pointer, so point again.
  await expect(async () => {
    const box = await plot.boundingBox();
    if (box === null) throw new Error('the chart is not rendered');
    const x = Math.min(Math.max((box.width * index) / (MONTHS - 1), 1), box.width - 1);
    await page.mouse.move(0, 0);
    // `force`: a marker dot may sit over the point.
    await plot.hover({ position: { x, y: box.height / 2 }, force: true });
    await expect(readout).toHaveText(new RegExp(`^${month}( '\\d\\d)? — `), { timeout: 500 });
  }).toPass({ timeout: 10_000 });
}

test('a tag filter redraws the chart from the tagged flows alone', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'CreditCard');

  await expect.poll(async () => (await heights(page)).map((line) => line.length)).toEqual([MONTHS, MONTHS]);
  await expectMonth(page, 0, 'A$800.00', 'A$898.97');
  await expectMonth(page, 6, 'A$1,015.00', 'A$86.50');
  const unfiltered = await heights(page);

  await commitTagToken(page, 'recurring');
  await expect(chipLabels(page)).toHaveText(['tag:recurring']);
  await expect.poll(() => heights(page)).toEqual([
    [0, 0, 0, 0, 0, 0, 0.19],
    [0.29, 0, 0, 0, 0, 0, 1],
  ]);
  await expectMonth(page, 0, 'A$0.00', 'A$22.99');
  for (const index of [1, 2, 3, 4, 5]) await expectMonth(page, index, 'A$0.00', 'A$0.00');
  await expectMonth(page, 6, 'A$15.00', 'A$80.00');

  await removeChip(page, 'tag:recurring');
  await expect(page.getByTestId('filter-chips')).toBeHidden();
  await expect.poll(() => heights(page)).toEqual(unfiltered);
  await expectMonth(page, 6, 'A$1,015.00', 'A$86.50');
});
