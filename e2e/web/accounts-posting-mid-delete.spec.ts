/**
 * Deleting a posting from the middle of a transaction leaves its neighbours
 * with their own data, on screen and in the database (#210). The seed's
 * Costco transaction is a three-way split.
 */
import Database from 'better-sqlite3';

import { expect, test } from './support/app.js';
import { leg, saveButton } from './support/entry.js';
import { openRow } from './support/row.js';

let pageErrors: Error[] = [];
test.beforeEach(({ page }) => {
  pageErrors = [];
  page.on('pageerror', (e) => pageErrors.push(e));
});
test.afterEach(() => {
  expect(pageErrors).toEqual([]);
});

interface StoredPosting {
  id: string;
  account_id: string;
  amount: string | null;
}

/** The stored postings of transaction `txId`, in display order. */
function storedPostings(dbPath: string, txId: string): StoredPosting[] {
  const db = new Database(dbPath, { readonly: true });
  try {
    return db
      .prepare('SELECT id, account_id, amount FROM postings WHERE transaction_id = ? ORDER BY position')
      .all(txId) as StoredPosting[];
  } finally {
    db.close();
  }
}

test('deleting the middle posting leaves the others with their own data', async ({ app, page }) => {
  const { editor, id } = await openRow(page, app.dbPath, 'Checking', 'Costco');
  const before = storedPostings(app.dbPath, id);
  expect(before).toHaveLength(3);
  await expect(editor.getByTestId('posting-row')).toHaveCount(3);
  const shown = async (index: number) => ({
    account: await leg(editor, index).getByTestId('account-input').inputValue(),
    amount: await leg(editor, index).getByTestId('posting-amount').inputValue(),
  });
  const kept = [await shown(0), await shown(2)];
  expect(kept[0]!.account).not.toBe(kept[1]!.account);

  await leg(editor, 1).getByRole('button', { name: 'remove posting' }).click();
  await expect(editor.getByTestId('posting-row')).toHaveCount(2);
  for (const [index, { account, amount }] of kept.entries()) {
    await expect(leg(editor, index).getByTestId('account-input')).toHaveValue(account);
    await expect(leg(editor, index).getByTestId('posting-amount')).toHaveValue(amount);
  }

  // The rest no longer balances, which warns and still saves.
  await saveButton(editor).click();
  await expect(saveButton(editor)).toHaveCount(0);
  expect(storedPostings(app.dbPath, id)).toEqual([before[0], before[2]]);
});
