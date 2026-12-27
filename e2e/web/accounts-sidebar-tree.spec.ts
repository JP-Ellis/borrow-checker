/**
 * The account tree in the sidebar and the "include sub-accounts" toggle. The
 * seed nests Expenses ▸ Utilities ▸ Water ▸ Sewer, and Utilities holds no
 * postings of its own.
 */
import type { Locator, Page } from '@playwright/test';

import { dashboard } from './support/accounts.js';
import { expect, test } from './support/app.js';
import { dbAccountId } from './support/db.js';
import { openAccount } from './support/nav.js';

const ROOTS = ['Assets', 'Liabilities', 'Equity', 'Income', 'Expenses'] as const;

function sidebar(page: Page): Locator {
  return page.getByRole('navigation', { name: 'account navigation' }).first();
}

/** The sidebar link to the account named `name`. */
function account(page: Page, name: string): Locator {
  return sidebar(page).getByRole('link').filter({ has: page.getByText(name, { exact: true }) });
}

/** The button that opens and closes the branch under `name`. */
function chevron(page: Page, name: string): Locator {
  return sidebar(page).getByRole('button', { name: `toggle ${name}`, exact: true });
}

/** Clicks the chevron of `name` and waits for it to report `open`. */
async function toggleBranch(page: Page, name: string, open: boolean): Promise<void> {
  await expect(chevron(page, name)).toHaveAttribute('aria-expanded', String(!open));
  await chevron(page, name).click();
  await expect(chevron(page, name)).toHaveAttribute('aria-expanded', String(open));
}

/** Leaves the Accounts page for Budget and comes back to it. */
async function remount(page: Page): Promise<void> {
  const nav = page.getByRole('navigation', { name: 'main navigation' });
  await nav.getByRole('link', { name: 'budget', exact: true }).click();
  await expect(page).toHaveURL((url) => url.pathname === '/budget');
  await expect(sidebar(page)).toHaveCount(0);
  await nav.getByRole('link', { name: 'accounts', exact: true }).click();
  await expect(page).toHaveURL((url) => url.pathname === '/accounts');
}

test('chevrons open the tree one level at a time', async ({ app, page }) => {
  await page.goto('/accounts');

  // Roots start open, and the branches below them closed.
  await expect(account(page, 'Utilities')).toBeVisible();
  await expect(account(page, 'Water')).toHaveCount(0);
  await toggleBranch(page, 'Utilities', true);
  await expect(account(page, 'Water')).toBeVisible();
  await expect(account(page, 'Sewer')).toHaveCount(0);
  await toggleBranch(page, 'Water', true);

  await account(page, 'Sewer').click();
  const id = dbAccountId(app.dbPath, 'Sewer');
  await expect(page).toHaveURL((url) => url.pathname === `/accounts/${id}`);
  await expect(dashboard(page).getByText('Sewer', { exact: true })).toBeVisible();
  await expect(page.getByLabel('transaction register')).toBeVisible();

  // Closing a branch hides everything beneath it.
  await toggleBranch(page, 'Utilities', false);
  await expect(account(page, 'Water')).toHaveCount(0);
  await expect(account(page, 'Sewer')).toHaveCount(0);
});

test('an open branch stays open after leaving the page', async ({ page }) => {
  await page.goto('/accounts');
  await toggleBranch(page, 'Utilities', true);
  await expect(account(page, 'Water')).toBeVisible();

  await remount(page);
  await expect(account(page, 'Water')).toBeVisible();
  await expect(chevron(page, 'Utilities')).toHaveAttribute('aria-expanded', 'true');
});

test('roots all closed stay closed after leaving the page', async ({ page }) => {
  await page.goto('/accounts');
  await expect(account(page, 'Checking')).toBeVisible();
  for (const root of ROOTS) await toggleBranch(page, root, false);
  await expect(account(page, 'Checking')).toHaveCount(0);

  await remount(page);
  for (const root of ROOTS) await expect(account(page, root)).toBeVisible();
  await expect(sidebar(page).locator('button[aria-expanded="true"]')).toHaveCount(0);
  // The sidebar answers clicks by now, so roots that reopen on load would show.
  await toggleBranch(page, 'Assets', true);
  await expect(account(page, 'Checking')).toBeVisible();
  await expect(account(page, 'CreditCard')).toHaveCount(0);
});

test('the sub-accounts toggle folds child balances into the parent', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Utilities');
  const toggle = page.getByLabel('include sub-accounts');
  const balance = page.getByTestId('dashboard-balance');

  // Seven electricity bills and two from Sewer.
  await expect(toggle).toBeChecked();
  await expect(account(page, 'Utilities')).toContainText('+A$1.64K');
  await expect(balance).toHaveText('+A$1,640.00');

  // Off, Utilities has no figure of its own, nor a currency to show one in.
  await toggle.uncheck();
  await expect(account(page, 'Utilities')).toContainText('—');
  await expect(balance).toHaveText('0.00');

  await toggle.check();
  await expect(account(page, 'Utilities')).toContainText('+A$1.64K');
  await expect(balance).toHaveText('+A$1,640.00');
});
