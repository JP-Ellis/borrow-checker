/**
 * The global "New transaction" overlay and the "View" link a warned save
 * leaves behind. `Expenses :: Dining` is closed before each test, so a posting
 * into it dated today draws a warning.
 */
import type { Locator, Page } from '@playwright/test';

import { expect, test } from './support/app.js';
import { dbAccountId, dbCloseAccount, dbTransactionIdByPayee } from './support/db.js';
import {
  clickToastAction,
  dialog,
  expandedRows,
  pickAccount,
  saveButton,
  setAmount,
  setPayee,
  toast,
  waitForEditor,
} from './support/entry.js';
import { openAccount, searchParams } from './support/nav.js';

/** Past the 7 s after which an ordinary toast dismisses itself. */
const PAST_AUTO_DISMISS_MS = 8_000;

let pageErrors: Error[] = [];
test.beforeEach(({ app, page }) => {
  dbCloseAccount(app.dbPath, 'Dining', '2020-01-01');
  pageErrors = [];
  page.on('pageerror', (e) => pageErrors.push(e));
});
test.afterEach(() => {
  expect(pageErrors).toEqual([]);
});

/** Loads the app and opens the overlay from the top bar. */
async function openOverlay(page: Page): Promise<Locator> {
  await page.goto('/');
  await page.getByTestId('new-transaction').click();
  await waitForEditor(dialog(page));
  return dialog(page);
}

test('the top-bar button opens an unseeded overlay', async ({ page }) => {
  const root = await openOverlay(page);
  const accounts = root.getByTestId('account-input');
  await expect(accounts).toHaveCount(2);
  await expect(accounts.nth(0)).toHaveValue('');
  await expect(accounts.nth(1)).toHaveValue('');
  await expect(root.getByTestId('status-pill')).toHaveText('unreconciled', { ignoreCase: true });
});

test('a clean save closes the overlay and its toast expires', async ({ app, page }) => {
  await page.clock.install();
  const root = await openOverlay(page);
  await setPayee(root, 'Overlay Clean Payee');
  await pickAccount(root, 0, 'Checking');
  await setAmount(root, 0, '-6.00');
  await pickAccount(root, 1, 'Groceries');
  await saveButton(root).click();

  await expect(toast(page, 'success')).toContainText('Transaction saved');
  await expect(root).toHaveCount(0);
  expect(dbTransactionIdByPayee(app.dbPath, 'Overlay Clean Payee')).toBeDefined();

  await page.clock.fastForward(PAST_AUTO_DISMISS_MS);
  await expect(toast(page, 'success')).toHaveCount(0);
});

test('View on a warned save opens the row', async ({ app, page }) => {
  await page.clock.install();
  const root = await openOverlay(page);
  await setPayee(root, 'Overlay Warned Payee');
  await pickAccount(root, 0, 'Checking');
  await setAmount(root, 0, '-8.00');
  await pickAccount(root, 1, 'Dining');
  await saveButton(root).click();

  await expect(toast(page, 'warn')).toContainText('Transaction saved with warnings');
  await expect(root).toHaveCount(0);
  // No band carries the warnings, so the toast stays until dismissed.
  await page.clock.fastForward(PAST_AUTO_DISMISS_MS);
  await expect(toast(page, 'warn')).toBeVisible();

  await clickToastAction(page, 'View');
  const checking = `/accounts/${dbAccountId(app.dbPath, 'Checking')}`;
  await expect(page).toHaveURL((url) => url.pathname === checking && !url.searchParams.has('tx'));
  await expect(page.getByTestId('tx-warnings')).toContainText('Dining');
  await expect(expandedRows(page)).toHaveCount(1);
  await expect(expandedRows(page)).toHaveAttribute(
    'data-tx-id',
    dbTransactionIdByPayee(app.dbPath, 'Overlay Warned Payee')!,
  );
  // An all-time window narrows to the month of the date.
  expect(searchParams(page).get('period')).toBe('monthly');
});

test('a stale tx link shows the plain register', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Checking');
  const path = new URL(page.url()).pathname;

  await page.goto(`${path}?tx=missing`);
  await expect(page.getByLabel('transaction register').locator('[data-tx-id]').first()).toBeVisible();
  await expect(page).toHaveURL((url) => url.pathname === path && url.search === '');
  await expect(expandedRows(page)).toHaveCount(0);
  await expect(page.getByRole('alert')).toHaveCount(0);
});
