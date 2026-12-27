/**
 * The account tree in the sidebar and the "include sub-accounts" toggle. The
 * seed nests Expenses ▸ Utilities ▸ Water ▸ Sewer, and Utilities holds no
 * postings of its own.
 */
import { dashboard, sidebarAccount, toggleBranch } from './support/accounts.js';
import { expect, test } from './support/app.js';
import { dbAccountId } from './support/db.js';
import { openAccount } from './support/nav.js';

test('chevrons open the tree one level at a time', async ({ app, page }) => {
  await page.goto('/accounts');

  // Roots start open, and the branches below them closed.
  await expect(sidebarAccount(page, 'Utilities')).toBeVisible();
  await expect(sidebarAccount(page, 'Water')).toHaveCount(0);
  await toggleBranch(page, 'Utilities', true);
  await expect(sidebarAccount(page, 'Water')).toBeVisible();
  await expect(sidebarAccount(page, 'Sewer')).toHaveCount(0);
  await toggleBranch(page, 'Water', true);

  await sidebarAccount(page, 'Sewer').click();
  const id = dbAccountId(app.dbPath, 'Sewer');
  await expect(page).toHaveURL((url) => url.pathname === `/accounts/${id}`);
  await expect(dashboard(page).getByText('Sewer', { exact: true })).toBeVisible();
  await expect(page.getByLabel('transaction register')).toBeVisible();

  // Closing a branch hides everything beneath it.
  await toggleBranch(page, 'Utilities', false);
  await expect(sidebarAccount(page, 'Water')).toHaveCount(0);
  await expect(sidebarAccount(page, 'Sewer')).toHaveCount(0);
});

test('the sub-accounts toggle folds child balances into the parent', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Utilities');
  const toggle = page.getByLabel('include sub-accounts');
  const balance = page.getByTestId('dashboard-balance');

  // Seven electricity bills and two from Sewer.
  await expect(toggle).toBeChecked();
  await expect(sidebarAccount(page, 'Utilities')).toContainText('+A$1.64K');
  await expect(balance).toHaveText('+A$1,640.00');

  // Off, Utilities has no figure of its own, nor a currency to show one in.
  await toggle.uncheck();
  await expect(sidebarAccount(page, 'Utilities')).toContainText('—');
  await expect(balance).toHaveText('0.00');

  await toggle.check();
  await expect(sidebarAccount(page, 'Utilities')).toContainText('+A$1.64K');
  await expect(balance).toHaveText('+A$1,640.00');
});
