/**
 * What the register keeps and drops across an account switch, a save and an
 * append. The seed's Archive account holds 150 transactions, so it loads in
 * two pages and is long enough to scroll.
 */
import type { Locator, Page } from '@playwright/test';

import { dashboard, rows } from './support/accounts.js';
import { expect, test } from './support/app.js';
import { openAccount } from './support/nav.js';
import { register } from './support/query.js';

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

function mainColumn(page: Page): Locator {
  return page.getByTestId('accounts-main-scroll');
}

async function scrollTop(page: Page): Promise<number> {
  return mainColumn(page).evaluate((el) => el.scrollTop);
}

/** How far `row`'s top edge sits below the top of the main column. */
async function offset(page: Page, row: Locator): Promise<number> {
  const [main, box] = [await mainColumn(page).boundingBox(), await row.boundingBox()];
  if (main === null || box === null) throw new Error('the row or the main column is not rendered');
  return box.y - main.y;
}

/** Waits two frames, so a scroll correction that follows a render has run. */
async function twoFrames(page: Page): Promise<void> {
  await page.evaluate(() => new Promise<void>((resolve) => {
    requestAnimationFrame(() => requestAnimationFrame(() => resolve()));
  }));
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
  await expect(dashboard(page).getByText('Checking', { exact: true })).toBeVisible();
  await expect(rows(page)).toHaveCount(0);
  await expect(register(page).getByRole('status')).toHaveText('loading…');

  held.release();
  await expect(rows(page)).toHaveCount(54);
  await expect(rows(page).filter({ hasText: 'Archive Co' })).toHaveCount(0);
  await expect(register(page).locator('[data-tx-id][aria-expanded="true"]')).toHaveCount(0);
});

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
