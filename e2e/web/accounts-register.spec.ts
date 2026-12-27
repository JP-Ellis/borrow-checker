/** The register's rows: roll-up, keyboard handling, dates, and empty and hidden states. */
import { sidebar } from './support/accounts.js';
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

test('a rolled-up parent shows each row its amount and counterpart', async ({ page }) => {
  // Utilities has no postings of its own; every row comes from a child.
  await page.goto('/');
  await openAccount(page, 'Utilities', ['Expenses']);

  const row = register(page).locator('[data-tx-id]').filter({ hasText: 'Power Company' }).first();
  await expect(row).toContainText('A$120.00');
  await expect(row.getByTitle('Assets :: Checking')).toBeVisible();
  await expect(register(page).getByTitle('split transaction')).toHaveCount(0);
});

test('Enter on a selected row expands it without opening the add form', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Checking');
  await expect(register(page).locator('[data-tx-id]').first()).toBeVisible();

  await register(page).focus();
  await page.keyboard.press('j');
  await page.keyboard.press('Enter');

  await expect(register(page).locator('[data-tx-id][aria-expanded="true"]')).toHaveCount(1);
  await expect(page.getByTestId('register-draft')).toHaveCount(0);
});

test('register dates are ISO, dropping the year a period pins', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Checking');
  const firstDate = register(page).locator('[data-tx-id]').first().locator('span').first();
  await expect(firstDate).toHaveText(/^\d{4}-\d{2}-\d{2}$/);

  // The seed spans the months before today, so the current calendar year has rows.
  await register(page).getByLabel('period').selectOption('calendar_year');
  await expect(firstDate).toHaveText(/^\d{2}-\d{2}$/);
});

test('an account with no transactions says so', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Uncategorised', ['Expenses']);
  await expect(register(page).getByRole('status').filter({ hasText: '// no transactions' })).toBeVisible();
});

test('turning the balance off removes the column', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Checking');
  const header = register(page).getByText('balance', { exact: true });
  await expect(header).toBeVisible();

  const toggle = register(page).getByRole('button', { name: /^balance:/ });
  while ((await toggle.textContent()) !== 'balance: off') {
    await toggle.click();
  }
  await expect(header).toBeHidden();
});

test('the collapsed rail names accounts by full path in tree order', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Checking');
  await page.getByRole('button', { name: 'toggle sidebar' }).click();

  const dots = sidebar(page).locator('a[aria-label]');
  await expect(dots.first()).toHaveAttribute('aria-label', 'Assets');
  await expect(sidebar(page).getByLabel('Expenses :: Utilities :: Electricity')).toHaveCount(1);
});

test('the browser tab names the shown account', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Checking');
  await expect(page).toHaveTitle('Checking · borrow-checker');
});
