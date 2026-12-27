/** Opening a seeded transaction's row, shared by the specs that edit one. */
import { expect, type Locator, type Page } from '@playwright/test';

import { dbTransactionIdByPayee } from './db.js';
import { waitForEditor } from './entry.js';
import { openAccount } from './nav.js';

/** A register row opened for editing. */
export interface OpenRow {
  /** The transaction's id. */
  id: string;
  /** The register, whose only editor is this row's. */
  editor: Locator;
}

/** Loads the app, opens `account` and expands its newest transaction from `payee`. */
export async function openRow(page: Page, dbPath: string, account: string, payee: string): Promise<OpenRow> {
  const id = dbTransactionIdByPayee(dbPath, payee);
  if (id === undefined) throw new Error(`the seed has no ${payee} transaction`);
  await page.goto('/');
  await openAccount(page, account);
  const editor = page.getByLabel('transaction register');
  await editor.locator(`[data-tx-id="${id}"]`).click();
  await waitForEditor(editor);
  await expect(editor).toHaveAttribute('aria-busy', 'false');
  return { id, editor };
}
