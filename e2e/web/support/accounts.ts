/** The Accounts page: its sidebar, its dashboard figures and its register rows. */
import { expect, type Locator, type Page } from '@playwright/test';

import { register } from './query.js';

/** The account tree beside the page, ahead of its copy in the drawer. */
export function sidebar(page: Page): Locator {
  return page.getByRole('navigation', { name: 'account navigation' }).first();
}

/** The sidebar link to the account named `name`. */
export function sidebarAccount(page: Page, name: string): Locator {
  return sidebar(page).getByRole('link').filter({ has: page.getByText(name, { exact: true }) });
}

/** The button that opens and closes the branch under `name`. */
export function chevron(page: Page, name: string): Locator {
  return sidebar(page).getByRole('button', { name: `toggle ${name}`, exact: true });
}

/** Clicks the chevron of `name` and waits for it to report `open`. */
export async function toggleBranch(page: Page, name: string, open: boolean): Promise<void> {
  await expect(chevron(page, name)).toHaveAttribute('aria-expanded', String(!open));
  await chevron(page, name).click();
  await expect(chevron(page, name)).toHaveAttribute('aria-expanded', String(open));
}

/** The per-account dashboard. */
export function dashboard(page: Page): Locator {
  return page.getByLabel('account dashboard');
}

/** The register's transaction rows, newest first. */
export function rows(page: Page): Locator {
  return register(page).locator('[data-tx-id]');
}

/**
 * The dashboard tile labelled `label`. Match its figure with `getByText` and
 * `exact`, so that a sign or an extra digit fails.
 */
export function stat(page: Page, label: 'inflow' | 'outflow' | 'internal' | 'transactions'): Locator {
  return dashboard(page).getByText(label, { exact: true }).locator('..');
}

/** Removes the filter chip labelled `label`. */
export async function removeChip(page: Page, label: string): Promise<void> {
  await page.getByTestId('filter-chips').getByRole('button', { name: `remove ${label} filter`, exact: true }).click();
}
