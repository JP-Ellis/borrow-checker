/**
 * What the register keeps and drops across an account switch and an append.
 * The seed's Archive account holds 150 transactions, so it loads in two pages
 * and is long enough to scroll.
 */
import type { Page } from '@playwright/test';

import { rows } from './support/accounts.js';
import { expect, test } from './support/app.js';
import { openAccount } from './support/nav.js';
import { register } from './support/query.js';
import { mainColumn, scrollTop, twoFrames } from './support/scroll.js';

let pageErrors: Error[] = [];
test.beforeEach(({ page }) => {
  pageErrors = [];
  page.on('pageerror', (e) => pageErrors.push(e));
});
test.afterEach(() => {
  expect(pageErrors).toEqual([]);
});

/** Holds every `register_page` request from now on until `release` is called. */
async function holdRegister(page: Page): Promise<{ reached: Promise<void>; release: () => void }> {
  let release!: () => void;
  const gate = new Promise<void>((r) => { release = r; });
  let arrive!: () => void;
  const reached = new Promise<void>((r) => { arrive = r; });
  await page.route('**/rpc/register_page', async (route) => {
    arrive();
    await gate;
    await route.continue();
  });
  return { reached, release };
}

test('a switch drops the old account\'s rows before the new ones arrive', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Archive');
  await rows(page).nth(2).click();
  await expect(register(page).locator('[data-tx-id][aria-expanded="true"]')).toHaveCount(1);

  const held = await holdRegister(page);
  await page.getByRole('navigation', { name: 'account navigation' }).first()
    .getByText('Checking', { exact: true }).click();
  await held.reached;

  // Checking's request is still open, so any row here would be Archive's.
  await expect(page.getByTestId('account-path')).toHaveText('Assets :: Checking');
  await expect(rows(page)).toHaveCount(0);
  await expect(register(page).getByRole('status')).toHaveText('loading…');

  held.release();
  await expect(rows(page)).toHaveCount(54);
  await expect(rows(page).filter({ hasText: 'Archive Co' })).toHaveCount(0);
  await expect(register(page).locator('[data-tx-id][aria-expanded="true"]')).toHaveCount(0);
});

test('an append holds the scroll position', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Archive');
  await expect(rows(page)).toHaveCount(100);
  const held = await holdRegister(page);

  // The next page is asked for within two viewports of the bottom.
  const target = await mainColumn(page).evaluate(
    (el) => Math.round(el.scrollHeight - el.clientHeight * 2.5),
  );
  await mainColumn(page).hover();
  await page.mouse.wheel(0, target);
  await held.reached;
  await expect.poll(() => scrollTop(page)).toBe(target);
  await expect(rows(page)).toHaveCount(100);

  held.release();
  await expect(rows(page)).toHaveCount(150);
  await twoFrames(page);
  expect(Math.abs((await scrollTop(page)) - target)).toBeLessThan(5);
});
