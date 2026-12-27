/**
 * A save holds the edited row in view. The seed's Archive account holds 150
 * transactions, so it loads in two pages and is long enough to scroll.
 */
import type { Locator, Page } from '@playwright/test';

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

/** How far `row`'s top edge sits below the top of the main column. */
async function offset(page: Page, row: Locator): Promise<number> {
  const [main, box] = [await mainColumn(page).boundingBox(), await row.boundingBox()];
  if (main === null || box === null) throw new Error('the row or the main column is not rendered');
  return box.y - main.y;
}

/**
 * Opens Archive and loads both of its pages, in a window tall enough to show
 * a row and its whole editor at once.
 */
async function openWholeArchive(page: Page): Promise<void> {
  await page.setViewportSize({ width: 1280, height: 1400 });
  await page.goto('/');
  await openAccount(page, 'Archive');
  await expect(rows(page)).toHaveCount(100);
  await rows(page).last().scrollIntoViewIfNeeded();
  await expect(rows(page)).toHaveCount(150);
  await expect(register(page)).toHaveAttribute('aria-busy', 'false');
}

/** Opens the editor on a row of the second page, and returns the row by its transaction. */
async function editSecondPageRow(page: Page): Promise<Locator> {
  const target = rows(page).nth(120);
  await target.evaluate((el) => el.scrollIntoView({ block: 'center' }));
  const id = await target.getAttribute('data-tx-id');
  await target.click();
  const row = register(page).locator(`[data-tx-id="${id}"]`);
  await expect(row).toHaveAttribute('aria-expanded', 'true');
  return row;
}

/** Saves the edit to `row` without scrolling, and waits for the register to refresh. */
async function save(page: Page, row: Locator): Promise<void> {
  const button = page.getByRole('button', { name: 'save transaction' });
  await expect(button).toBeInViewport({ ratio: 1 });
  await expect(row).toBeInViewport({ ratio: 1 });
  expect(await scrollTop(page)).toBeGreaterThan(0);
  const refreshed = page.waitForResponse('**/rpc/register_page');
  await button.click();
  await refreshed;
  await expect(button).toBeHidden();
  await expect(register(page)).toHaveAttribute('aria-busy', 'false');
  await twoFrames(page);
}

test('a save keeps a second-page row where it was', async ({ page }) => {
  await openWholeArchive(page);
  const row = await editSecondPageRow(page);
  await page.getByPlaceholder('description').fill('Archive deposit, edited');
  const before = await offset(page, row);

  await save(page, row);

  await expect(rows(page)).toHaveCount(150);
  expect(Math.abs((await offset(page, row)) - before)).toBeLessThan(2);
  await expect(row).toBeInViewport({ ratio: 1 });
});

test('a save that re-sorts a row keeps it in view', async ({ page }) => {
  await openWholeArchive(page);
  const row = await editSecondPageRow(page);

  // Archive has no row dated past today, so tomorrow sorts first.
  const now = new Date();
  const tomorrow = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
  const iso = [
    tomorrow.getFullYear(),
    String(tomorrow.getMonth() + 1).padStart(2, '0'),
    String(tomorrow.getDate()).padStart(2, '0'),
  ].join('-');
  await page.getByPlaceholder('YYYY-MM-DD').fill(iso);

  await save(page, row);

  await expect(rows(page).first()).toHaveAttribute('data-tx-id', (await row.getAttribute('data-tx-id'))!);
  await expect(row).toContainText(iso);
  await expect(row).toBeInViewport({ ratio: 1 });
});
