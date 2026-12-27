/** The register's running-balance column and the button that switches its mode. */
import { rows } from './support/accounts.js';
import { expect, test } from './support/app.js';
import { openAccount } from './support/nav.js';
import { register } from './support/query.js';

test.beforeEach(async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Checking');
  await expect(rows(page)).toHaveCount(54);
});

test('the newest row carries the balance the account bar shows', async ({ page }) => {
  await expect(page.getByTestId('sticky-balance')).toHaveText('+A$25,870.50');
  await expect(rows(page).first().getByLabel('balance +A$25,870.50 AUD', { exact: true })).toBeVisible();
});

test('the balance mode cycles, and a reload keeps it', async ({ page }) => {
  const mode = register(page).getByRole('button', { name: /^balance:/ });
  const figures = register(page).getByLabel(/^balance [+−]/);

  await expect(mode).toHaveText('balance: real');
  await mode.click();
  await expect(mode).toHaveText('balance: sum');
  await expect(figures).toHaveCount(54);
  await mode.click();
  await expect(mode).toHaveText('balance: off');
  await expect(figures).toHaveCount(0);

  await page.reload();
  await expect(rows(page)).toHaveCount(54);
  await expect(mode).toHaveText('balance: off');
  await expect(figures).toHaveCount(0);

  await mode.click();
  await expect(mode).toHaveText('balance: real');
  await expect(figures).toHaveCount(54);
});

test('an account that fits one page offers no more to load', async ({ page }) => {
  await expect(register(page)).toHaveAttribute('aria-busy', 'false');
  await expect(register(page).getByText('54', { exact: true })).toBeVisible();
  await expect(page.getByTestId('load-more')).toHaveCount(0);
});
