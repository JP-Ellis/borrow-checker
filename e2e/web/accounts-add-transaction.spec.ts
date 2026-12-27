/**
 * The inline new-transaction draft on an account register.
 *
 * The add button opens a draft at the top of the register, seeded with the
 * viewed account as leg 1. `Expenses :: Dining` is closed before each test, so
 * a later posting into it draws a warning anchored to that account.
 */
import type { Locator, Page } from '@playwright/test';

import { type App, expect, test } from './support/app.js';
import { dbCloseAccount, dbCountByPayee, dbPostings, dbTransactionIdByPayee } from './support/db.js';
import {
  draft,
  expandedRows,
  leg,
  pickAccount,
  saveButton,
  setAmount,
  setPayee,
  toast,
  waitForEditor,
} from './support/entry.js';
import { openAccount } from './support/nav.js';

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

function register(page: Page): Locator {
  return page.getByLabel('transaction register');
}

function row(page: Page, id: string): Locator {
  return register(page).locator(`[data-tx-id="${id}"]`);
}

/** Opens the Checking register and its inline draft. */
async function openDraft(page: Page): Promise<Locator> {
  await page.goto('/');
  await openAccount(page, 'Checking');
  await page.getByTestId('add-tx').click();
  await waitForEditor(draft(page));
  return draft(page);
}

/** Saves a clean Checking → Groceries transaction inline and returns its id. */
async function saveCleanEntry(app: App, page: Page, payee: string): Promise<string> {
  const root = await openDraft(page);
  await setPayee(root, payee);
  await setAmount(root, 0, '-6.00');
  await pickAccount(root, 1, 'Groceries');
  await saveButton(root).click();
  await expect(root).toHaveCount(0);
  const id = dbTransactionIdByPayee(app.dbPath, payee);
  if (id === undefined) throw new Error(`${payee} was not saved`);
  return id;
}

/** Expands the row for `id` and moves its Groceries leg onto the closed Dining account. */
async function moveGroceriesLegToDining(page: Page, id: string): Promise<void> {
  await row(page, id).click();
  await waitForEditor(register(page));
  await expect(leg(register(page), 1).getByTestId('account-input')).toHaveValue('Expenses :: Groceries');
  await pickAccount(register(page), 1, 'Dining');
}

test('the draft is seeded with the viewed account', async ({ page }) => {
  const root = await openDraft(page);
  await expect(leg(root, 0).getByTestId('account-input')).toHaveValue('Assets :: Checking');
  await expect(leg(root, 0).getByTestId('posting-amount')).toHaveValue('');
  await expect(root.getByTestId('status-pill')).toHaveText('unreconciled', { ignoreCase: true });
  // One blank leg beside the seeded one.
  await expect(root.getByTestId('posting-row')).toHaveCount(2);
  await expect(leg(root, 1).getByTestId('account-input')).toHaveValue('');
});

test('a blank second amount saves as elided', async ({ app, page }) => {
  const root = await openDraft(page);
  await setPayee(root, 'Elided Payee');
  await setAmount(root, 0, '-12.50');
  await pickAccount(root, 1, 'Groceries');
  await saveButton(root).click();

  await expect(toast(page, 'success')).toContainText('Transaction saved');
  await expect(root).toHaveCount(0);

  const id = dbTransactionIdByPayee(app.dbPath, 'Elided Payee');
  expect(id).toBeDefined();
  expect(dbPostings(app.dbPath, id!)).toEqual([
    { account_name: 'Checking', amount: '-12.50', commodity: 'AUD' },
    { account_name: 'Groceries', amount: null, commodity: null },
  ]);
});

test('a double click on Save creates one transaction', async ({ app, page }) => {
  const root = await openDraft(page);
  await setPayee(root, 'Double Save Payee');
  await setAmount(root, 0, '-3.00');
  await pickAccount(root, 1, 'Groceries');

  // Held, so the second click lands while the first save is in flight.
  let creates = 0;
  let release!: () => void;
  const gate = new Promise<void>((r) => { release = r; });
  await page.route('**/rpc/create_transaction', async (route) => {
    creates += 1;
    await gate;
    await route.continue();
  });
  await saveButton(root).dblclick();
  await expect.poll(() => creates).toBe(1);
  release();

  await expect(root).toHaveCount(0);
  await expect(register(page)).toHaveAttribute('aria-busy', 'false');
  expect(creates).toBe(1);
  expect(dbCountByPayee(app.dbPath, 'Double Save Payee')).toBe(1);
});

test('a warned save keeps the row open with the band', async ({ page }) => {
  const root = await openDraft(page);
  await setPayee(root, 'Warned Inline Payee');
  await setAmount(root, 0, '-4.00');
  await pickAccount(root, 1, 'Dining');
  await saveButton(root).click();

  await expect(register(page).getByTestId('tx-warnings')).toContainText('Dining');
  await expect(root).toHaveCount(0);

  const warned = page.locator('[data-testid="posting-row"][data-warned="true"]');
  await expect(warned).toHaveCount(1);
  await expect(warned.getByTestId('account-input')).toHaveValue('Expenses :: Dining');
  // The row is expanded, so the user sees it.
  await expect(expandedRows(page)).toHaveCount(1);
  await expect(toast(page, 'warn')).toContainText('Transaction saved with warnings');
});

test('an unbalanced save shows the residual once, as the balance line does', async ({ page }) => {
  const root = await openDraft(page);
  await setPayee(root, 'Unbalanced Inline Payee');
  await setAmount(root, 0, '-4.00');
  await pickAccount(root, 1, 'Groceries');
  await setAmount(root, 1, '3.00');

  const balance = root.getByText(/unbalanced.*= /);
  await expect(balance).toBeVisible();
  const residual = (await balance.innerText()).split('= ')[1]?.trim();
  expect(residual).toMatch(/1\.00/);
  await saveButton(root).click();

  const notice = register(page).getByTestId('tx-warnings').getByText('unbalanced by');
  await expect(notice).toHaveText(`unbalanced by ${residual}`);

  await setAmount(register(page), 1, '2.00');
  await saveButton(register(page)).click();
  await expect(notice).toHaveText(/^unbalanced by .*2\.00$/);
});

test('a typed cost block moves into the cost chip', async ({ page }) => {
  const root = await openDraft(page);
  await pickAccount(root, 1, 'Groceries');
  const amount = leg(root, 1).getByTestId('posting-amount');

  await amount.pressSequentially('US$4 {A$1.50');
  await expect(leg(root, 1).getByTestId('posting-weight')).toContainText('cost block needs a closing }');

  await amount.clear();
  await amount.pressSequentially('US$4 {{A$6.37, "lot-e2e"}} @@ A$6.40');
  const chip = leg(root, 1).getByTestId('posting-cost-chip');
  await expect(chip).toContainText('lot-e2e');
  await expect(chip).toContainText('{{');
  await expect(amount).toHaveValue('US$4 @@ A$6.40');
});

test('changing the seeded account reports warnings in a toast', async ({ page }) => {
  const root = await openDraft(page);
  await setPayee(root, 'Moved Leg Payee');
  await pickAccount(root, 0, 'Savings');
  await setAmount(root, 0, '-5.00');
  await pickAccount(root, 1, 'Dining');
  await saveButton(root).click();

  await expect(toast(page, 'warn')).toContainText('Transaction saved with warnings');
  await expect(toast(page, 'warn').getByRole('button', { name: 'View', exact: true })).toBeVisible();
  await expect(root).toHaveCount(0);
  // No row for this transaction is in the Checking register to carry a band.
  await expect(register(page)).toHaveAttribute('aria-busy', 'false');
  await expect(page.getByTestId('tx-warnings')).toHaveCount(0);
});

test('a warned edit that stays in view shows the band', async ({ app, page }) => {
  const id = await saveCleanEntry(app, page, 'Warned Edit In View Payee');
  await moveGroceriesLegToDining(page, id);
  await saveButton(register(page)).click();

  await expect(register(page).getByTestId('tx-warnings')).toContainText('Dining');
  await expect(row(page, id)).toHaveAttribute('aria-expanded', 'true');
});

test('a warned edit that moves the row out of view shows a sticky toast', async ({ app, page }) => {
  await page.clock.install();
  const id = await saveCleanEntry(app, page, 'Warned Edit Moved Payee');
  // The window becomes the current month, which holds today's entry.
  await register(page).getByRole('combobox', { name: 'period' }).selectOption('monthly');
  await moveGroceriesLegToDining(page, id);
  // Dining closed on 2020-01-01, so a later date still warns.
  await register(page).getByPlaceholder('YYYY-MM-DD').fill('2021-06-15');
  await saveButton(register(page)).click();

  const warned = toast(page, 'warn').filter({ hasText: 'Transaction saved with warnings' });
  await expect(warned).toBeVisible();
  await expect(row(page, id)).toHaveCount(0);
  await expect(page.getByTestId('tx-warnings')).toHaveCount(0);

  // No band carries the warnings, so the toast stays until dismissed. The
  // clean save's toast shows the clock did pass the auto-dismiss.
  await page.clock.fastForward(PAST_AUTO_DISMISS_MS);
  await expect(toast(page, 'success')).toHaveCount(0);
  await expect(warned).toBeVisible();

  await warned.getByRole('button', { name: 'View', exact: true }).click();
  await expect(row(page, id)).toHaveAttribute('aria-expanded', 'true');
  await expect(register(page).getByTestId('tx-warnings')).toContainText('Dining');
});

test('the draft survives expanding another row', async ({ page }) => {
  const root = await openDraft(page);
  await setPayee(root, 'Survivor Payee');

  await register(page).locator('[data-tx-id]').first().click();
  await expect(expandedRows(page)).toHaveCount(1);
  await expect(root).toBeVisible();
  await expect(root.getByTestId('meta-value').first()).toHaveValue('Survivor Payee');
});

test('Escape closes the draft from a field, after any open account menu', async ({ page }) => {
  const root = await openDraft(page);
  await leg(root, 0).getByTestId('posting-amount').click();
  await page.keyboard.press('Escape');
  await expect(root).toHaveCount(0);

  await page.getByTestId('add-tx').click();
  await waitForEditor(root);
  await leg(root, 1).getByTestId('account-input').fill('a');
  await expect(leg(root, 1).locator('ul')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(leg(root, 1).locator('ul')).toHaveCount(0);
  await expect(root).toBeVisible();

  await page.keyboard.press('Escape');
  await expect(root).toHaveCount(0);
});

test('the account bar offers a new transaction', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Checking');
  // The accessible name carries the visible label, so voice control finds it.
  await expect(page.getByTestId('add-tx')).toHaveAccessibleName(/^\+ tx/);
});

test('the dashboard offers no inert actions or placeholder status', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Checking');
  await expect(page.getByTestId('add-tx')).toBeVisible();
  await expect(page.getByRole('button', { name: /^reconcile/ })).toHaveCount(0);
  await expect(page.getByRole('button', { name: /^import/ })).toHaveCount(0);
  await expect(page.getByText('• reconciled')).toHaveCount(0);
});
