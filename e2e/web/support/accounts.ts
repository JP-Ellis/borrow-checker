/** Reading the Accounts page: its dashboard figures and its register rows. */
import type { Locator, Page } from '@playwright/test';

import { register } from './query.js';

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
