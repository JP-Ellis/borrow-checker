/**
 * The URL a page is loaded with. A hand-edited link canonicalises in place, and
 * a tab's first load at bare `/` replays the last location.
 */
import { expect, test } from './support/app.js';

let pageErrors: Error[] = [];
test.beforeEach(({ page }) => {
  pageErrors = [];
  page.on('pageerror', (e) => pageErrors.push(e));
});
test.afterEach(() => {
  expect(pageErrors).toEqual([]);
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

test('a new tab at / replays the last location and a reload there does not', async ({ context, page }) => {
  const restored = /\/accounts\?q=tag%3Ame$/;
  await page.goto('/');
  await expect(page.getByRole('navigation', { name: 'main navigation' })).toBeVisible();

  const other = await context.newPage();
  other.on('pageerror', (e) => pageErrors.push(e));
  await other.goto('/accounts?q=tag%3Ame');
  await expect
    .poll(() => other.evaluate(() => window.localStorage.getItem('bc.last_location')))
    .toBe('/accounts?q=tag%3Ame');

  const fresh = await context.newPage();
  fresh.on('pageerror', (e) => pageErrors.push(e));
  await fresh.goto('/');
  await expect(fresh).toHaveURL(restored);
  await expect(fresh.getByRole('status').filter({ hasText: 'Restored filter: tag:me' })).toBeVisible();
  // The replay overwrote the entry for `/`.
  await fresh.goBack();
  await expect(fresh).toHaveURL('about:blank');

  // localStorage still holds the other tabs' location; this tab has loaded before.
  await page.reload();
  await expect(page.getByRole('navigation', { name: 'main navigation' })).toBeVisible();
  await page.waitForTimeout(1000);
  await expect(page).toHaveURL(/\/$/);
  await expect(page.getByRole('status').filter({ hasText: 'Restored filter' })).toHaveCount(0);
});
