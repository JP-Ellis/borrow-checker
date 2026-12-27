/**
 * The query and the accounts window live in the URL, as `q`, `period` and
 * `start`. A palette commit, a chip removal and a granularity choice push a
 * history entry; stepping and jump to latest replace it. Hand-edited links
 * canonicalise in place.
 *
 * The last location replays only on a tab's first load at bare `/`. The
 * debug build's `/__test` QA routes are never mirrored, a trip through them
 * never replays again, and a blocked localStorage leaves the app working.
 *
 * The seed is relative to today. Transport has nothing this month: its newest
 * transaction is last month, and its only `commute` one is six months ago.
 */
import type { Locator, Page } from '@playwright/test';

import { expect, test } from './support/app.js';
import { openAccount, searchParams } from './support/nav.js';
import { chipLabels, commitTagToken, monthsAgo, register, runQuery } from './support/query.js';

let pageErrors: Error[] = [];
test.beforeEach(({ page }) => {
  pageErrors = [];
  page.on('pageerror', (e) => pageErrors.push(e));
});
test.afterEach(() => {
  expect(pageErrors).toEqual([]);
});

/** Loads the app and opens `account` in all time. */
async function start(page: Page, account: string): Promise<void> {
  await page.goto('/');
  await openAccount(page, account);
}

/** The register's granularity select. */
function granularity(page: Page): Locator {
  return register(page).getByRole('combobox', { name: 'period' });
}

function periodButton(page: Page, name: 'previous' | 'latest'): Locator {
  return register(page).getByRole('button', { name: `${name} period` });
}

/** The label of the month `n` months before this one, such as "March 2026". */
function monthLabel(n: number): string {
  const d = new Date();
  d.setDate(1);
  d.setMonth(d.getMonth() - n);
  return `${d.toLocaleString('en', { month: 'long' })} ${d.getFullYear()}`;
}

/** Asserts that the register and the URL both show the month `n` months ago. */
async function expectMonth(page: Page, n: number): Promise<void> {
  await expect(granularity(page)).toHaveValue('monthly');
  await expect(register(page).getByText(monthLabel(n), { exact: true })).toBeVisible();
  await expect(page).toHaveURL((url) => url.searchParams.get('start') === `${monthsAgo(n)}-01`);
}

/** Asserts that the register shows all time, which has no window to step. */
async function expectAllTime(page: Page): Promise<void> {
  await expect(granularity(page)).toHaveValue('all_time');
  await expect(periodButton(page, 'previous')).toHaveCount(0);
  await expect(page).toHaveURL((url) => !url.searchParams.has('period') && !url.searchParams.has('start'));
}

/** Steps from this month back to the month `n` months ago. */
async function stepBack(page: Page, n: number): Promise<void> {
  for (let month = 1; month <= n; month++) {
    await periodButton(page, 'previous').click();
    await expectMonth(page, month);
  }
}

function restoredToast(page: Page): Locator {
  return page.locator('[popover] [data-kind]').filter({ hasText: 'Restored filter' });
}

test('back and forward replay a commit, and a removal after them clears the URL', async ({ page }) => {
  await start(page, 'Checking');
  await commitTagToken(page, 'recurring');
  await expect(chipLabels(page)).toHaveText(['tag:recurring']);

  await page.goBack();
  await expect(chipLabels(page)).toHaveCount(0);
  await page.goForward();
  await expect(chipLabels(page)).toHaveText(['tag:recurring']);

  await page.getByRole('button', { name: 'remove tag:recurring filter' }).click();
  await expect(chipLabels(page)).toHaveCount(0);
  await expect(page).toHaveURL((url) => !url.searchParams.has('q'));

  await page.reload();
  await expect(register(page).locator('[data-tx-id]').first()).toBeVisible();
  await expect(chipLabels(page)).toHaveCount(0);
});

test('back undoes a chip removal', async ({ page }) => {
  await start(page, 'Checking');
  await commitTagToken(page, 'recurring');
  await page.getByRole('button', { name: 'remove tag:recurring filter' }).click();
  await expect(chipLabels(page)).toHaveCount(0);

  await page.goBack();
  await expect(chipLabels(page)).toHaveText(['tag:recurring']);
  expect(searchParams(page).get('q')).toBe('tag:recurring');
});

test('a top-bar tab keeps the query', async ({ page }) => {
  await start(page, 'Checking');
  await commitTagToken(page, 'recurring');

  await page.getByTestId('nav-budget').click();
  await expect(page).toHaveURL((url) =>
    url.pathname === '/budget' && url.searchParams.get('q') === 'tag:recurring');
  await expect(chipLabels(page)).toHaveText(['tag:recurring']);
});

test('a reload restores the query and window without a toast', async ({ page }) => {
  await start(page, 'Checking');
  await granularity(page).selectOption('monthly');
  await expectMonth(page, 0);
  await commitTagToken(page, 'recurring');

  await page.reload();
  await expectMonth(page, 0);
  await expect(chipLabels(page)).toHaveText(['tag:recurring']);
  expect(searchParams(page).get('q')).toBe('tag:recurring');
  await expect(restoredToast(page)).toHaveCount(0);
});

test('steps replace the history entry a granularity choice pushed', async ({ page }) => {
  await start(page, 'Checking');
  const allTime = page.url();
  await granularity(page).selectOption('monthly');
  await expectMonth(page, 0);
  await stepBack(page, 3);

  await page.goBack();
  await expect(page).toHaveURL(allTime);
  await expectAllTime(page);
});

test('switching accounts keeps the query and window, and back returns', async ({ page }) => {
  await start(page, 'Checking');
  const checking = new URL(page.url()).pathname;
  await granularity(page).selectOption('monthly');
  await expectMonth(page, 0);
  await stepBack(page, 1);
  await commitTagToken(page, 'recurring');

  await page.getByRole('navigation', { name: 'account navigation' }).first()
    .getByText('Transport', { exact: true }).click();
  await expect(page).toHaveURL((url) => url.pathname !== checking);
  await expectMonth(page, 1);
  await expect(chipLabels(page)).toHaveText(['tag:recurring']);

  await page.goBack();
  await expect(page).toHaveURL((url) => url.pathname === checking);
  await expectMonth(page, 1);
});

test('jump to latest lands on the newest transaction month', async ({ page }) => {
  await start(page, 'Transport');
  await granularity(page).selectOption('monthly');
  await expectMonth(page, 0);
  await stepBack(page, 3);

  await periodButton(page, 'latest').click();
  await expectMonth(page, 1);
});

test('jump to latest under a query lands on the newest matching month', async ({ page }) => {
  await start(page, 'Transport');
  await commitTagToken(page, 'commute');
  await granularity(page).selectOption('monthly');
  await expectMonth(page, 0);
  await stepBack(page, 1);

  await periodButton(page, 'latest').click();
  await expectMonth(page, 6);
});

test('jump to latest with no match shows a toast and keeps the window', async ({ page }) => {
  await start(page, 'Transport');
  await runQuery(page, 'zzzqxnomatch');
  await expect(chipLabels(page)).toHaveCount(1);
  await granularity(page).selectOption('monthly');
  await expectMonth(page, 0);
  await stepBack(page, 1);

  await periodButton(page, 'latest').click();
  await expect(page.locator('[popover] [data-kind]')).toContainText('No matching transactions');
  await expectMonth(page, 1);
});

test('jump to latest needs a period window and a query without dates', async ({ page }) => {
  await start(page, 'Checking');
  await expectAllTime(page);
  await expect(periodButton(page, 'latest')).toHaveCount(0);

  await granularity(page).selectOption('monthly');
  await expect(periodButton(page, 'latest')).toBeEnabled();

  await runQuery(page, `date:>=${monthsAgo(3)}-01`);
  await expect(chipLabels(page)).toHaveCount(1);
  await expect(periodButton(page, 'latest')).toBeDisabled();
});

test('a hand-edited window snaps to its period without a history entry', async ({ page }) => {
  await page.goto('/budget');
  await page.goto('/accounts?period=monthly&start=2025-12-15');
  await expect(page).toHaveURL(/\/accounts\?period=monthly&start=2025-12-01$/);
  await page.goBack();
  await expect(page).toHaveURL(/\/budget$/);
});

test('a half-specified window falls back to all time', async ({ page }) => {
  await page.goto('/accounts?period=monthly');
  await expect(page).toHaveURL(/\/accounts$/);
});

test('reserved characters in the query survive a reload and a commit', async ({ page }) => {
  const query = '"Coffee & Co #1"';
  await page.goto(`/accounts?q=${encodeURIComponent(query)}`);
  await expect(chipLabels(page)).toHaveCount(1);

  await page.reload();
  expect(new URL(page.url()).searchParams.get('q')).toBe(query);

  await runQuery(page, 'booking');
  const q = new URL(page.url()).searchParams.get('q') ?? '';
  expect(q).toContain('Coffee & Co #1');
  expect(q).toContain('booking');
});

test('the budget page keeps the filter across a reload', async ({ page }) => {
  await page.goto('/budget');
  await runQuery(page, 'tag:me');
  await expect(chipLabels(page)).toHaveText(['tag:me']);
  await page.reload();
  await expect(chipLabels(page)).toHaveText(['tag:me']);
});

test('a new tab at / replays the last location and a reload there does not', async ({ context, page }) => {
  const restored = /\/accounts\?q=tag%3Ame$/;
  await page.goto('/');
  await expect(page.getByRole('navigation', { name: 'main navigation' })).toBeVisible();

  const other = await context.newPage();
  other.on('pageerror', (e) => pageErrors.push(e));
  await other.goto('/accounts');
  await runQuery(other, 'tag:me');
  await expect(other).toHaveURL(restored);

  const fresh = await context.newPage();
  fresh.on('pageerror', (e) => pageErrors.push(e));
  await fresh.goto('/');
  await expect(fresh).toHaveURL(restored);
  await expect(fresh.getByRole('status').filter({ hasText: 'Restored filter: tag:me' })).toBeVisible();

  // localStorage still holds the other tabs' location; this tab has loaded before.
  await page.reload();
  await expect(page.getByRole('navigation', { name: 'main navigation' })).toBeVisible();
  await page.waitForTimeout(1000);
  await expect(page).toHaveURL(/\/$/);
  await expect(page.getByRole('status').filter({ hasText: 'Restored filter' })).toHaveCount(0);
});

test('a cold start announces the restored window, and Clear undoes it', async ({ context, page }) => {
  await start(page, 'Checking');
  await granularity(page).selectOption('monthly');
  await expectMonth(page, 0);
  await commitTagToken(page, 'recurring');
  await expect(chipLabels(page)).toHaveText(['tag:recurring']);
  const saved = page.url();

  const fresh = await context.newPage();
  fresh.on('pageerror', (e) => pageErrors.push(e));
  await fresh.goto('/');
  await expect(fresh).toHaveURL(saved);
  await expect(restoredToast(fresh)).toContainText(`Restored filter: tag:recurring · ${monthLabel(0)}`);
  await restoredToast(fresh).getByRole('button', { name: 'Clear', exact: true }).click();
  await expect(chipLabels(fresh)).toHaveCount(0);
  await expectAllTime(fresh);

  await fresh.goBack();
  await expect(chipLabels(fresh)).toHaveText(['tag:recurring']);
  await expectMonth(fresh, 0);
  await expect(restoredToast(fresh)).toHaveCount(0);

  // The dashboard is bare `/`, reached inside a tab that has loaded.
  await fresh.getByTestId('nav-dashboard').click();
  await expect(fresh).toHaveURL((url) => url.pathname === '/');
  await expect(fresh.getByLabel('transaction register')).toHaveCount(0);
  await expect(restoredToast(fresh)).toHaveCount(0);
});

/** Navigates in-app, as a router link or back/forward would. */
async function routeTo(page: Page, path: string): Promise<void> {
  await page.evaluate((to) => {
    window.history.pushState(null, '', to);
    window.dispatchEvent(new PopStateEvent('popstate'));
  }, path);
}

test('a QA route never overwrites the mirrored location', async ({ page }) => {
  await page.goto('/accounts');
  await runQuery(page, 'tag:me');
  await expect(page).toHaveURL(/\/accounts\?q=tag%3Ame$/);

  await routeTo(page, '/__test');
  await expect(page.getByRole('heading', { name: '// QA component index' })).toBeVisible();
  await page.waitForTimeout(500);

  expect(await page.evaluate(() => window.localStorage.getItem('bc.last_location'))).toBe('/accounts?q=tag%3Ame');
});

test('a trip through a QA route after a replay does not replay again', async ({ context, page }) => {
  const restored = /\/accounts\?q=tag%3Ame$/;
  await page.goto('/accounts');
  await runQuery(page, 'tag:me');
  await expect(page).toHaveURL(restored);

  const fresh = await context.newPage();
  fresh.on('pageerror', (e) => pageErrors.push(e));
  await fresh.goto('/');
  await expect(fresh).toHaveURL(restored);
  const toasts = fresh.getByRole('status').filter({ hasText: 'Restored filter' });
  await expect(toasts).toHaveCount(1);

  await routeTo(fresh, '/__test');
  await expect(fresh.getByRole('heading', { name: '// QA component index' })).toBeVisible();
  await routeTo(fresh, '/');
  await expect(fresh.getByRole('navigation', { name: 'main navigation' })).toBeVisible();
  await fresh.waitForTimeout(1000);

  await expect(fresh).toHaveURL(/\/$/);
  await expect(toasts).toHaveCount(0);
});

test('the app loads at / when localStorage throws', async ({ page }) => {
  await page.addInitScript(() => {
    Object.defineProperty(window, 'localStorage', {
      configurable: true,
      get() {
        throw new DOMException('blocked', 'SecurityError');
      },
    });
  });
  await page.goto('/');
  await expect(page.getByRole('navigation', { name: 'main navigation' })).toBeVisible();
  await page.goto('/accounts');
  await runQuery(page, 'tag:me');
  await expect(page).toHaveURL(/\/accounts\?q=tag%3Ame$/);
});
