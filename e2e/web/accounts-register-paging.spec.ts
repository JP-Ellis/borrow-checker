/**
 * The register loads 100 rows at a time. The seed's Archive account holds 150
 * transactions, so it takes two pages.
 */
import { rows } from './support/accounts.js';
import { expect, test } from './support/app.js';
import { openAccount } from './support/nav.js';
import { register } from './support/query.js';

test('the load-more button fetches the rest', async ({ page }) => {
  // Tall enough to hold the first page whole: scrolling to the button would
  // load the next page without a click.
  await page.setViewportSize({ width: 1280, height: 6000 });
  await page.goto('/');
  await openAccount(page, 'Archive');

  const more = page.getByTestId('load-more');
  await expect(more).toHaveText('load more · 50 remaining');
  await expect(more).toBeInViewport();
  await expect(rows(page)).toHaveCount(100);
  await expect(register(page).getByText('100 / 150', { exact: true })).toBeVisible();

  await more.click();
  await expect(rows(page)).toHaveCount(150);
  await expect(register(page).getByText('150', { exact: true })).toBeVisible();
  await expect(more).toHaveCount(0);
});

test('scrolling near the bottom fetches the rest', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Archive');
  await expect(rows(page)).toHaveCount(100);
  await expect(register(page)).toHaveAttribute('aria-busy', 'false');

  await page.getByTestId('accounts-main-scroll').hover();
  await page.mouse.wheel(0, 100_000);
  await expect(rows(page)).toHaveCount(150);
});
