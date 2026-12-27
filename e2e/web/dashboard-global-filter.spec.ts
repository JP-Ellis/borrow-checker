/**
 * The dashboard's figures, and the account bar that mirrors its headline,
 * follow the global filter. Under `tag:recurring` the seed's CreditCard
 * account keeps charges of 22.99 and 80.00 and a refund of 15.00.
 */
import type { Page } from '@playwright/test';

import { dashboard, removeChip, stat } from './support/accounts.js';
import { expect, test } from './support/app.js';
import { openAccount } from './support/nav.js';
import { chipLabels, commitTagToken } from './support/query.js';

const REAL = '+A$1,702.18';

async function expectUnfiltered(page: Page): Promise<void> {
  await expect(stat(page, 'transactions').getByText('69', { exact: true })).toBeVisible();
  for (const surface of ['dashboard', 'sticky']) {
    await expect(page.getByTestId(`${surface}-balance`)).toHaveText(REAL);
    await expect(page.getByTestId(`${surface}-real-balance`)).toHaveCount(0);
  }
}

test('a tag filter recomputes the figures and keeps the real balance beside them', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'CreditCard');
  await expectUnfiltered(page);

  await commitTagToken(page, 'recurring');
  await expect(chipLabels(page)).toHaveText(['tag:recurring']);
  await expect(stat(page, 'transactions').getByText('3', { exact: true })).toBeVisible();
  await expect(stat(page, 'inflow').getByText('A$15.00', { exact: true })).toBeVisible();
  await expect(stat(page, 'outflow').getByText('A$102.99', { exact: true })).toBeVisible();
  for (const surface of ['dashboard', 'sticky']) {
    await expect(page.getByTestId(`${surface}-balance`)).toHaveText('−A$87.99');
    await expect(page.getByTestId(`${surface}-real-balance`)).toHaveText(`real ${REAL}`);
  }

  await removeChip(page, 'tag:recurring');
  await expect(page.getByTestId('filter-chips')).toBeHidden();
  await expectUnfiltered(page);
});

test('a query that does not parse shows errors in place of the figures and the chart', async ({ page }) => {
  await page.goto(`/accounts?q=${encodeURIComponent('(open')}`);
  await openAccount(page, 'CreditCard');

  const failure = 'The filter didn’t run: unclosed \'(\' (at “(”).';
  const chart = page.getByTestId('dashboard-sparkline');
  await expect(chart.getByRole('alert')).toHaveText(failure);
  await expect(chart.locator('svg')).toHaveCount(0);
  await expect(dashboard(page).getByRole('alert')).toHaveText([failure, failure]);
  for (const surface of ['dashboard', 'sticky']) {
    await expect(page.getByTestId(`${surface}-balance`)).toHaveText('—');
  }
  await expect(dashboard(page)).not.toContainText('A$');
});
