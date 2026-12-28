/**
 * Settings → Transfers: merging a suggested pair fuses its two one-legged
 * transactions into one, and Undo restores both. The seed has three such pairs.
 */
import type { Locator, Page } from '@playwright/test';

import { type App, expect, test } from './support/app.js';
import { dbPostings } from './support/db.js';

interface Listed {
  id: string;
  description: string;
  postings: unknown[];
}

/** Every transaction, with all that the list says of it. */
function transactions(app: App): Listed[] {
  const listed = JSON.parse(app.cli('transaction', 'list', '--json')) as { value: { transaction: Listed }[] };
  return listed.value.map((row) => row.transaction);
}

/** The transactions with a single posting, as description → ID. */
function oneLegged(app: App): Map<string, string> {
  return new Map(transactions(app).filter((t) => t.postings.length === 1).map((t) => [t.description, t.id]));
}

async function openTransfers(page: Page): Promise<Locator> {
  await page.goto('/');
  await page.getByRole('navigation', { name: 'main navigation' })
    .getByRole('link', { name: 'settings', exact: true }).click();
  await expect(page).toHaveURL((url) => url.pathname === '/settings');
  await page.getByTestId('settings-nav-transfers').click();
  const suggestions = page.getByTestId('transfer-suggestion');
  await expect(suggestions).toHaveCount(3);
  return suggestions;
}

test('merging a suggested pair fuses its two legs', async ({ page, app }) => {
  const before = oneLegged(app);
  const suggestions = await openTransfers(page);
  const loan = suggestions.filter({ hasText: 'TFR TO CAR LOAN' });
  await expect(loan).toContainText('LOAN REPAYMENT');
  await loan.getByTestId('transfer-merge').click();
  await expect(loan).toHaveCount(0);
  await expect(suggestions).toHaveCount(2);

  const after = oneLegged(app);
  expect([...before.keys()].filter((description) => !after.has(description)).sort())
    .toEqual(['LOAN REPAYMENT', 'TFR TO CAR LOAN']);
  expect(after.size).toBe(before.size - 2);
  const legs = dbPostings(app.dbPath, before.get('TFR TO CAR LOAN')!);
  expect(legs.map((leg) => [leg.account_name, Number(leg.amount)]).sort())
    .toEqual([['CarLoan', 500], ['Savings', -500]]);
});

test('undoing a merge that warned restores both transactions', async ({ page, app }) => {
  const legs = oneLegged(app);
  const debit = legs.get('TFR TO CAR LOAN')!;
  const credit = legs.get('LOAN REPAYMENT')!;
  // The merge joins these with the other leg's, so Undo has to tell them apart.
  app.cli('transaction', 'edit', debit, '--meta', 'payee=Lender', '--tag', 'debit-half');
  app.cli('transaction', 'edit', credit, '--meta', 'note=received', '--tag', 'credit-half');
  const flagged = await page.request.post('/rpc/set_reconciliation', {
    data: { id: credit, reconciliation: 'Flagged' },
  });
  expect(flagged.ok()).toBe(true);

  // Only amounts that stopped matching warn, so one changes as the merge leaves.
  let before: Listed[] = [];
  await page.route('**/rpc/merge_transactions', async (route) => {
    app.cli('transaction', 'edit', credit, '--set', 'Liabilities:CarLoan', '--amount', '480', 'AUD');
    before = transactions(app);
    await route.continue();
  });

  const suggestions = await openTransfers(page);
  await suggestions.filter({ hasText: 'TFR TO CAR LOAN' }).getByTestId('transfer-merge').click();
  const toasts = page.getByRole('status');
  await expect(toasts).toContainText('Transactions merged with warnings');
  await expect(toasts).toContainText('merge left a residual of -20.00 AUD');
  expect(transactions(app)).toHaveLength(before.length - 1);
  expect(dbPostings(app.dbPath, debit)).toHaveLength(2);

  const undone = page.waitForResponse('**/rpc/unmerge_transaction');
  await toasts.getByRole('button', { name: 'Undo' }).click();
  expect((await undone).ok()).toBe(true);
  expect(before.map(({ id }) => id)).toEqual(expect.arrayContaining([debit, credit]));
  expect(transactions(app)).toEqual(before);
});
