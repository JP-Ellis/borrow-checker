/**
 * Editing a transaction in its register row, checked against what was stored.
 * The seed's Supermarket transaction is reconciled and carries one metadata
 * entry, its payee.
 */
import Database from 'better-sqlite3';

import { expect, test } from './support/app.js';
import { dbMetadataKeyType, dbTransactionMetadata } from './support/db.js';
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

/** The stored reconciliation of transaction `id`. */
function dbReconciliation(dbPath: string, id: string): string | undefined {
  const db = new Database(dbPath, { readonly: true });
  try {
    const row = db.prepare('SELECT reconciliation FROM transactions WHERE id = ?').get(id) as
      { reconciliation: string } | undefined;
    return row?.reconciliation;
  } finally {
    db.close();
  }
}

test('an opened row shows its legs and no save bar', async ({ app, page }) => {
  const { editor } = await openRow(page, app.dbPath, 'Groceries', 'Supermarket');
  await expect(editor.getByTestId('posting-row')).toHaveCount(2);
  await expect(leg(editor, 0).getByTestId('account-input')).toHaveValue('Expenses :: Groceries');
  await expect(leg(editor, 0).getByTestId('posting-amount')).toHaveValue(/^AUD 95/);
  await expect(leg(editor, 1).getByTestId('account-input')).toHaveValue('Assets :: Checking');
  await expect(leg(editor, 1).getByTestId('posting-amount')).toHaveValue(/^AUD -95/);
  await expect(saveButton(editor)).toHaveCount(0);
});

test('a toggled status is stored on save', async ({ app, page }) => {
  const { editor, id } = await openRow(page, app.dbPath, 'Groceries', 'Supermarket');
  expect(dbReconciliation(app.dbPath, id)).toBe('reconciled');

  const pill = editor.getByTestId('status-pill');
  await expect(pill).toHaveText('reconciled', { ignoreCase: true });
  await pill.click();
  await expect(pill).toHaveText('unreconciled', { ignoreCase: true });
  await expect(saveButton(editor)).toBeEnabled();
  await saveButton(editor).click();
  await expect(saveButton(editor)).toHaveCount(0);

  expect(dbReconciliation(app.dbPath, id)).toBe('unreconciled');
});

test('an added metadata entry is stored on save', async ({ app, page }) => {
  const { editor, id } = await openRow(page, app.dbPath, 'Groceries', 'Supermarket');
  const keys = editor.getByTestId('meta-key');
  const values = editor.getByTestId('meta-value');
  await expect(keys).toHaveCount(1);

  await editor.getByTestId('meta-add').first().click();
  await expect(keys).toHaveCount(2);
  await expect(values).toHaveCount(2);
  await keys.last().fill('invoice');
  await values.last().fill('1502');
  await saveButton(editor).click();
  await expect(saveButton(editor)).toHaveCount(0);

  expect(dbTransactionMetadata(app.dbPath, id)).toEqual([
    { key: 'payee', value_text: 'Supermarket', mismatched: 0 },
    { key: 'invoice', value_text: '1502', mismatched: 0 },
  ]);
  // A key typed without picking a type registers as text, digits or not.
  expect(dbMetadataKeyType(app.dbPath, 'invoice')).toBe('text');
});

test('an edited metadata entry is stored on save', async ({ app, page }) => {
  const { editor, id } = await openRow(page, app.dbPath, 'Groceries', 'Supermarket');
  await expect(editor.getByTestId('meta-key')).toHaveValue('payee');
  await editor.getByTestId('meta-value').fill('Corner Store');
  await saveButton(editor).click();
  await expect(saveButton(editor)).toHaveCount(0);

  expect(dbTransactionMetadata(app.dbPath, id)).toEqual([
    { key: 'payee', value_text: 'Corner Store', mismatched: 0 },
  ]);
});
