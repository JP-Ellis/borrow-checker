/** The register names each counterpart account by its full path, never by its id. */
import { expect, test } from './support/app.js';
import { openAccount } from './support/nav.js';

let pageErrors: Error[] = [];
test.beforeEach(({ page }) => {
  pageErrors = [];
  page.on('pageerror', (e) => pageErrors.push(e));
});
test.afterEach(() => {
  expect(pageErrors).toEqual([]);
});

test('counterparts show their account path instead of a raw id', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Checking');
  const register = page.getByLabel('transaction register');
  await expect(register.locator('[data-tx-id]').first()).toBeVisible();

  for (const path of ['Income :: Salary', 'Assets :: Savings', 'Liabilities :: CreditCard']) {
    await expect(register).toContainText(path);
  }
  // Account ids read `account_<ulid>`.
  await expect(register).not.toContainText('account_');
});
