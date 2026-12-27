/**
 * Helpers for entering a transaction. The inline register draft and the
 * new-transaction dialog hold the same editor, so most take its `root`.
 */
import { expect, type Locator, type Page } from '@playwright/test';

/** The inline register draft. */
export function draft(page: Page): Locator {
  return page.getByTestId('register-draft');
}

/** The global new-transaction dialog. */
export function dialog(page: Page): Locator {
  return page.getByRole('dialog', { name: 'New transaction', exact: true });
}

/** The register rows that are expanded. */
export function expandedRows(page: Page): Locator {
  return page.getByLabel('transaction register').locator('[data-tx-id][aria-expanded="true"]');
}

/** Waits for the draft or dialog `root` to show its first leg. */
export async function waitForEditor(root: Locator): Promise<void> {
  await expect(root).toBeVisible();
  await expect(leg(root, 0)).toBeVisible();
}

/** The `index`th leg row inside `root`. */
export function leg(root: Locator, index: number): Locator {
  return root.getByTestId('posting-row').nth(index);
}

/**
 * Replaces leg `index`'s account by typing `query` (a substring of the full
 * path) and accepting the first suggestion.
 */
export async function pickAccount(root: Locator, index: number, query: string): Promise<void> {
  const row = leg(root, index);
  const input = row.getByTestId('account-input');
  await input.fill(query);
  await expect(row.locator('ul li').first()).toBeVisible();
  await input.press('Enter');
  await expect(row.locator('ul')).toHaveCount(0);
}

/** Types `value` into leg `index`'s amount, replacing what is there. */
export async function setAmount(root: Locator, index: number, value: string): Promise<void> {
  await leg(root, index).getByTestId('posting-amount').fill(value);
}

/** Sets the payee through the editor's first metadata row. */
export async function setPayee(root: Locator, payee: string): Promise<void> {
  await root.getByTestId('meta-value').first().fill(payee);
}

/** The Save button inside `root`. */
export function saveButton(root: Locator): Locator {
  return root.getByRole('button', { name: 'save transaction' });
}

/** The toasts of `kind`. */
export function toast(page: Page, kind: 'success' | 'warn'): Locator {
  return page.locator(`[popover] [data-kind="${kind}"]`);
}

/** Clicks the toast action labelled `label`. */
export async function clickToastAction(page: Page, label: string): Promise<void> {
  await page.locator('[popover] [data-kind]').getByRole('button', { name: label, exact: true }).click();
}
