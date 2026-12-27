/** Helpers for the budget page, shared by the budget specs. */
import { expect, type Locator, type Page } from '@playwright/test';

import type { App } from './app.js';
import { dbAccountId } from './db.js';

/** Opens Budget from the top bar and waits for the seeded budgets. */
export async function openBudget(page: Page): Promise<void> {
  await page.goto('/');
  await page.getByRole('navigation', { name: 'main navigation' })
    .getByRole('link', { name: 'budget', exact: true }).click();
  await expect(page).toHaveURL((url) => url.pathname === '/budget');
  await expect(budgetName(page, 'Groceries')).toBeVisible();
}

/** The budget tree. */
export function budgetTree(page: Page): Locator {
  return page.getByLabel('budget tree');
}

/** The name of the budget `name` in the tree; clicking it toggles its detail panel. */
export function budgetName(page: Page, name: string): Locator {
  return budgetTree(page).getByText(name, { exact: true });
}

/** The detail panel of the open budget. */
export function budgetDetail(page: Page): Locator {
  return page.getByLabel('budget detail');
}

/** The label of the period in view: `March 2026`, or `Q1 2026` by quarter. */
export function periodLabel(page: Page): Locator {
  // The page header and its sticky bar both show the period.
  return page.getByText(/^(Q[1-4]|[A-Z][a-z]+) \d{4}$/).first();
}

/** The granularity select. */
export function granularity(page: Page): Locator {
  return page.getByRole('combobox', { name: 'period', exact: true }).first();
}

/** Steps one period and waits for the label to follow. */
export async function step(page: Page, direction: 'previous' | 'next'): Promise<void> {
  const before = await periodLabel(page).innerText();
  await page.getByRole('button', { name: `${direction} period` }).first().click();
  await expect(periodLabel(page)).not.toHaveText(before);
}

/**
 * Steps back until the period reads `label`, the one before the current. A
 * second step covers a period that rolled over after `label` was computed.
 */
export async function stepBackTo(page: Page, label: string): Promise<void> {
  for (let i = 0; i < 2 && (await periodLabel(page).innerText()) !== label; i++) {
    await step(page, 'previous');
  }
  await expect(periodLabel(page)).toHaveText(label);
}

/** `Month YYYY` for the month `offset` months from the one holding `date`. */
export function monthLabel(date: Date, offset = 0): string {
  return new Date(date.getFullYear(), date.getMonth() + offset, 1)
    .toLocaleDateString('en-US', { month: 'long', year: 'numeric' });
}

/** `YYYY-MM-DD` for `date` in local time. */
export function isoDate(date: Date): string {
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
}

/**
 * Creates the account `Expenses:<name>` with a monthly budget from `from`, and
 * returns the budget's ID. Without a `target` the budget only tracks spend.
 */
export function createBudget(app: App, name: string, from: string, target?: string): string {
  app.cli('account', 'create', `Expenses:${name}`);
  const created = app.cli(
    'budget', 'create', '--account', dbAccountId(app.dbPath, name), '--effective', from, '--json',
    ...(target === undefined ? [] : ['--target', target, '--commodity', 'AUD']),
  );
  return (JSON.parse(created) as { value: { id: string } }).value.id;
}
