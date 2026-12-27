/**
 * The budget page: stepping its period, reading the tree, archiving a budget
 * and editing its revisions.
 *
 * The seed's Groceries budget has two revisions: A$600 from six months ago and
 * A$700 from three months ago.
 */
import Database from 'better-sqlite3';
import type { Locator, Page } from '@playwright/test';

import { expect, test } from './support/app.js';
import {
  budgetDetail, budgetName, budgetTree, granularity, isoDate, monthLabel, openBudget, periodLabel, step,
} from './support/budget.js';
import { monthsAgo } from './support/query.js';

// MARK: Database reads

/** The stored revisions of the budget on the account `name`, oldest first. */
function dbRevisions(dbPath: string, name: string) {
  const db = new Database(dbPath, { readonly: true });
  try {
    return db
      .prepare(
        `SELECT r.effective_from, r.target_amount, r.target_expr
           FROM budget_revisions r
           JOIN budgets b ON b.id = r.budget_id
           JOIN accounts a ON a.id = b.account_id
          WHERE a.name = ?
          ORDER BY r.effective_from`,
      )
      .all(name) as { effective_from: string; target_amount: string; target_expr: string | null }[];
  } finally {
    db.close();
  }
}

/** When the budget on the account `name` was archived, or null. */
function dbArchivedAt(dbPath: string, name: string): string | null {
  const db = new Database(dbPath, { readonly: true });
  try {
    const row = db
      .prepare('SELECT b.archived_at FROM budgets b JOIN accounts a ON a.id = b.account_id WHERE a.name = ?')
      .get(name) as { archived_at: string | null } | undefined;
    if (row === undefined) throw new Error(`no budget on ${name}`);
    return row.archived_at;
  } finally {
    db.close();
  }
}

// MARK: Page

/** Opens the detail panel of the budget `name`. */
async function openDetail(page: Page, name: string): Promise<Locator> {
  await openBudget(page);
  await budgetName(page, name).click();
  await expect(budgetDetail(page)).toBeVisible();
  return budgetDetail(page);
}

/** The open panel's revisions, oldest first. */
function revisions(page: Page): Locator {
  return budgetDetail(page).getByTestId('revision-row');
}

function revisionForm(page: Page): Locator {
  return page.getByLabel('revision form');
}

function target(page: Page): Locator {
  return revisionForm(page).getByRole('textbox', { name: 'target amount' });
}

// MARK: Period

test('the page opens on the current month', async ({ page }) => {
  const before = monthLabel(new Date());
  await openBudget(page);
  const shown = await periodLabel(page).innerText();
  expect([before, monthLabel(new Date())]).toContain(shown);
});

test('the period steps back and forward by a month', async ({ page }) => {
  await openBudget(page);
  const start = await periodLabel(page).innerText();
  const shown = new Date(`1 ${start}`);

  await step(page, 'previous');
  await expect(periodLabel(page)).toHaveText(monthLabel(shown, -1));
  await step(page, 'next');
  await expect(periodLabel(page)).toHaveText(start);
  await step(page, 'next');
  await expect(periodLabel(page)).toHaveText(monthLabel(shown, 1));
});

test('the granularity switches to the quarter in view and back to months', async ({ page }) => {
  await openBudget(page);
  const shown = new Date(`1 ${await periodLabel(page).innerText()}`);
  const quarter = Math.floor(shown.getMonth() / 3);

  await granularity(page).selectOption('Quarterly');
  await expect(periodLabel(page)).toHaveText(`Q${quarter + 1} ${shown.getFullYear()}`);
  // Back from a quarter, the page shows its first month.
  await granularity(page).selectOption('Monthly');
  await expect(periodLabel(page)).toHaveText(monthLabel(new Date(shown.getFullYear(), quarter * 3, 1)));
});

test('the figures toggle between values and percentages of target', async ({ page }) => {
  await openBudget(page);
  const values = page.getByRole('button', { name: '$ value', exact: true });
  const percentages = page.getByRole('button', { name: '% target', exact: true });
  const groceries = (figure: string) => new RegExp(`Groceries\\s*${figure}`);

  await expect(budgetTree(page)).toContainText(groceries('A\\$95\\.00'));
  await values.click();
  await expect(percentages).toBeVisible();
  await expect(budgetTree(page)).toContainText(groceries('\\d+%'));
  await percentages.click();
  await expect(values).toBeVisible();
  await expect(budgetTree(page)).toContainText(groceries('A\\$95\\.00'));
});

// MARK: Tree

test('the tree lists every seeded budget under its column headers', async ({ page }) => {
  await openBudget(page);
  for (const header of ['ACCOUNT', 'PROGRESS', 'ACTUAL', 'TARGET']) {
    await expect(budgetTree(page).getByText(header, { exact: true })).toBeVisible();
  }
  for (const name of [
    'Groceries', 'Electricity', 'Transport', 'Dining', 'Entertainment', 'Subscriptions', 'Healthcare',
  ]) {
    await expect(budgetName(page, name)).toBeVisible();
  }
});

// MARK: Detail panel

test('the detail panel shows revisions and actions, and closes on a second click', async ({ page }) => {
  const detail = await openDetail(page, 'Groceries');
  await expect(detail.getByText('Revisions', { exact: true })).toBeVisible();
  await expect(detail.getByText('Actions', { exact: true })).toBeVisible();
  await expect(detail.getByRole('button', { name: 'Archive budget' })).toBeVisible();
  await expect(revisions(page)).toHaveText([
    new RegExp(`from ${monthsAgo(6)}-01.*A\\$600\\.00`),
    new RegExp(`from ${monthsAgo(3)}-01.*A\\$700\\.00`),
  ]);

  await budgetName(page, 'Groceries').click();
  await expect(detail).toBeHidden();
});

// MARK: Archive

test('cancelling an archive keeps the budget', async ({ page, app }) => {
  const detail = await openDetail(page, 'Subscriptions');
  const archive = detail.getByRole('button', { name: 'Archive budget' });
  const confirm = detail.getByRole('button', { name: 'Yes, archive', exact: true });

  await archive.click();
  await expect(confirm).toBeVisible();
  await detail.getByRole('button', { name: 'Cancel', exact: true }).click();
  await expect(confirm).toBeHidden();
  await expect(archive).toBeVisible();
  expect(dbArchivedAt(app.dbPath, 'Subscriptions')).toBeNull();
});

test('confirming an archive removes the budget from the tree', async ({ page, app }) => {
  const detail = await openDetail(page, 'Subscriptions');
  await detail.getByRole('button', { name: 'Archive budget' }).click();
  await detail.getByRole('button', { name: 'Yes, archive', exact: true }).click();

  await expect(budgetTree(page)).not.toContainText('Subscriptions');
  await expect(budgetName(page, 'Groceries')).toBeVisible();
  expect(dbArchivedAt(app.dbPath, 'Subscriptions')).not.toBeNull();
});

// MARK: Revisions

test('a new revision starts from the one in force and joins the timeline', async ({ page, app }) => {
  const now = new Date();
  const from = isoDate(new Date(now.getFullYear(), now.getMonth() + 3, 1));
  const detail = await openDetail(page, 'Groceries');
  await expect(revisions(page)).toHaveCount(2);

  await detail.getByRole('button', { name: 'add revision' }).click();
  await expect(target(page)).toHaveValue(/^700(\.00)?$/);
  await revisionForm(page).locator('input[type="date"]').fill(from);
  await target(page).fill('250.00');
  await revisionForm(page).getByRole('button', { name: 'Save', exact: true }).click();

  await expect(revisions(page)).toHaveCount(3);
  await expect(revisions(page).last()).toHaveText(new RegExp(`from ${from}.*A\\$250\\.00`));
  const stored = dbRevisions(app.dbPath, 'Groceries');
  expect(stored).toHaveLength(3);
  expect(stored[2]).toMatchObject({ effective_from: from, target_amount: expect.stringMatching(/^250(\.00)?$/) });
});

test('amending a revision changes that revision alone', async ({ page, app }) => {
  await openDetail(page, 'Groceries');
  await revisions(page).first().click();
  await expect(target(page)).toHaveValue(/^600(\.00)?$/);
  await target(page).fill('999.00');
  await revisionForm(page).getByRole('button', { name: 'Save', exact: true }).click();

  await expect(revisionForm(page)).toBeHidden();
  await expect(revisions(page)).toHaveText([/A\$999\.00/, /A\$700\.00/]);
  expect(dbRevisions(app.dbPath, 'Groceries').map((r) => Number(r.target_amount))).toEqual([999, 700]);
});

test('amending marks the revision, previews an expression and warns on a sign flip', async ({ page, app }) => {
  const detail = await openDetail(page, 'Groceries');
  const form = revisionForm(page);
  const [older, later] = [revisions(page).first(), revisions(page).last()];
  await expect(revisions(page)).toHaveCount(2);
  await expect(older).not.toHaveAttribute('aria-current');
  await expect(later).not.toHaveAttribute('aria-current');

  await test.step('the form names the revision it amends', async () => {
    await older.click();
    await expect(older).toHaveAttribute('aria-current', 'true');
    await expect(later).not.toHaveAttribute('aria-current');
    await expect(form.getByText(`Amend revision from ${monthsAgo(6)}-01`, { exact: true })).toBeVisible();
  });

  await test.step('an expression previews its value', async () => {
    await target(page).fill('(30 / 4)');
    await expect(form.getByText('= A$7.50', { exact: true })).toBeVisible();
  });

  await test.step('a target of the opposite sign saves with a warning', async () => {
    await target(page).fill('-(30 / 4)');
    await form.getByRole('button', { name: 'Save', exact: true }).click();
    await expect(form.getByText('opposite target sign')).toBeVisible();
    await expect(target(page)).toBeDisabled();
    await expect(form.getByRole('button', { name: 'Cancel', exact: true })).toHaveCount(0);
    await form.getByRole('button', { name: 'Done', exact: true }).click();
    await expect(form).toBeHidden();
  });

  await expect(older).toContainText('\u0192 -(30 / 4)');
  await expect(detail.getByText('sign flip', { exact: true }).first()).toBeVisible();
  const [stored] = dbRevisions(app.dbPath, 'Groceries');
  expect(Number(stored!.target_amount)).toBe(-7.5);
  expect(stored!.target_expr).toBe('-(30 / 4)');
});
