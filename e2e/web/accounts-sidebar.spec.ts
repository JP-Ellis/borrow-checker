/** The account sidebar on its own: the branches it keeps open, and its drawer on a phone. */
import type { Page } from '@playwright/test';

import { chevron, sidebar, sidebarAccount, toggleBranch } from './support/accounts.js';
import { expect, test } from './support/app.js';

const ROOTS = ['Assets', 'Liabilities', 'Equity', 'Income', 'Expenses'] as const;

/** Leaves the Accounts page for Budget and comes back to it. */
async function remount(page: Page): Promise<void> {
  const nav = page.getByRole('navigation', { name: 'main navigation' });
  await nav.getByRole('link', { name: 'budget', exact: true }).click();
  await expect(page).toHaveURL((url) => url.pathname === '/budget');
  await expect(sidebar(page)).toHaveCount(0);
  await nav.getByRole('link', { name: 'accounts', exact: true }).click();
  await expect(page).toHaveURL((url) => url.pathname === '/accounts');
}

test('an open branch stays open after leaving the page', async ({ page }) => {
  await page.goto('/accounts');
  await toggleBranch(page, 'Utilities', true);
  await expect(sidebarAccount(page, 'Water')).toBeVisible();

  await remount(page);
  await expect(sidebarAccount(page, 'Water')).toBeVisible();
  await expect(chevron(page, 'Utilities')).toHaveAttribute('aria-expanded', 'true');
});

test('roots all closed stay closed after leaving the page', async ({ page }) => {
  await page.goto('/accounts');
  await expect(sidebarAccount(page, 'Checking')).toBeVisible();
  for (const root of ROOTS) await toggleBranch(page, root, false);
  await expect(sidebarAccount(page, 'Checking')).toHaveCount(0);

  await remount(page);
  for (const root of ROOTS) await expect(sidebarAccount(page, root)).toBeVisible();
  await expect(sidebar(page).locator('button[aria-expanded="true"]')).toHaveCount(0);
  // The sidebar answers clicks by now, so roots that reopen on load would show.
  await toggleBranch(page, 'Assets', true);
  await expect(sidebarAccount(page, 'Checking')).toBeVisible();
  await expect(sidebarAccount(page, 'CreditCard')).toHaveCount(0);
});

test('picking an account in the drawer closes it', async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 800 });
  await page.goto('/accounts');
  await page.getByRole('button', { name: 'Open account navigation' }).click();
  const drawer = page.locator('#bc-sidebar-drawer');
  await expect(drawer).toBeVisible();

  // A chevron opens a branch and leaves the drawer as it is.
  await drawer.getByRole('button', { name: 'toggle Utilities', exact: true }).click();
  await drawer.getByRole('link', { name: /^Water/ }).click();

  await expect(page).toHaveURL(/\/accounts\/[^/]+$/);
  await expect(drawer).toBeHidden();
});
