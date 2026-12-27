/**
 * Settings → Transfers: merging a suggested pair fuses its two one-legged
 * transactions into one. The seed has three such pairs.
 */
import { type App, expect, test } from './support/app.js';
import { dbPostings } from './support/db.js';

/** The transactions with a single posting, as description → ID. */
function oneLegged(app: App): Map<string, string> {
  const listed = JSON.parse(app.cli('transaction', 'list', '--json')) as
    { value: { transaction: { id: string; description: string; postings: unknown[] } }[] };
  const all = listed.value.map((row) => row.transaction);
  return new Map(all.filter((t) => t.postings.length === 1).map((t) => [t.description, t.id]));
}

test('merging a suggested pair fuses its two legs', async ({ page, app }) => {
  const before = oneLegged(app);
  await page.goto('/');
  await page.getByRole('navigation', { name: 'main navigation' })
    .getByRole('link', { name: 'settings', exact: true }).click();
  await expect(page).toHaveURL((url) => url.pathname === '/settings');
  await page.getByTestId('settings-nav-transfers').click();

  const suggestions = page.getByTestId('transfer-suggestion');
  await expect(suggestions).toHaveCount(3);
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
