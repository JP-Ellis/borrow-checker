/**
 * The accounts window lives in the URL, as `period` and `start`. A granularity
 * choice pushes a history entry; stepping and jump to latest replace it.
 * `url-state.spec.ts` covers the window together with a query.
 *
 * The seed is relative to today. Transport's newest transaction is last month.
 */
import { expect, test } from './support/app.js';
import { openAccount } from './support/nav.js';
import { expectAllTime, expectMonth, granularity, periodButton, stepBack } from './support/period.js';

let pageErrors: Error[] = [];
test.beforeEach(({ page }) => {
  pageErrors = [];
  page.on('pageerror', (e) => pageErrors.push(e));
});
test.afterEach(() => {
  expect(pageErrors).toEqual([]);
});

test('steps replace the history entry a granularity choice pushed', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Checking');
  const allTime = page.url();
  await granularity(page).selectOption('monthly');
  await expectMonth(page, 0);
  await stepBack(page, 3);

  await page.goBack();
  await expect(page).toHaveURL(allTime);
  await expectAllTime(page);
});

test('jump to latest lands on the newest transaction month', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Transport');
  await granularity(page).selectOption('monthly');
  await expectMonth(page, 0);
  await stepBack(page, 3);

  await periodButton(page, 'latest').click();
  await expectMonth(page, 1);
});
