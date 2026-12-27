/**
 * A budget's detail panel: its revisions and actions, archiving the budget,
 * editing its revisions and creating a budget.
 *
 * The seed's Groceries budget has two revisions: A$600 from six months ago and
 * A$700 from three months ago.
 */
import Database from 'better-sqlite3';
import type { Locator, Page } from '@playwright/test';

import { expect, test } from './support/app.js';
import { budgetDetail, budgetName, budgetTree, createBudget, isoDate, openBudget } from './support/budget.js';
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

function target(page: Page, form = revisionForm(page)): Locator {
  return form.getByRole('textbox', { name: 'target amount' });
}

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

test('renaming a revision keeps the rest of it as stored', async ({ page, app }) => {
  const from = isoDate(new Date(new Date().getFullYear(), 0, 1));
  const id = createBudget(app, 'Tolls', from, '(30.00 / 4)');
  const columns = 'effective_from, name, target_amount, target_currency, target_expr, period, rollover, intent, tag_filter';
  const read = () => {
    const db = new Database(app.dbPath, { readonly: true });
    try {
      return db.prepare(`SELECT ${columns} FROM budget_revisions WHERE budget_id = ?`).all(id);
    } finally {
      db.close();
    }
  };
  const [before] = read() as Record<string, unknown>[];
  expect(before).toMatchObject({ name: null, target_expr: '(30.00 / 4)', target_currency: 'AUD' });

  await openDetail(page, 'Tolls');
  await revisions(page).click();
  // The name is the first text box.
  await revisionForm(page).locator('input[type="text"]').first().fill('Motorways');
  await revisionForm(page).getByRole('button', { name: 'Save', exact: true }).click();
  await expect(revisionForm(page)).toBeHidden();
  expect(read()).toEqual([{ ...before, name: 'Motorways' }]);
});

// MARK: Create

test('a new budget stores its target on the account chosen', async ({ page, app }) => {
  app.cli('account', 'create', 'Expenses:Parking');
  await openBudget(page);
  await page.getByRole('button', { name: 'New budget', exact: true }).click();
  const form = page.getByLabel('new budget');
  const parking = form.locator('option', { hasText: 'Parking' });
  await form.locator('select').first().selectOption(await parking.getAttribute('value'));
  await target(page, form).fill('(100 / 8)');
  await form.getByRole('button', { name: 'Create', exact: true }).click();

  await expect(budgetName(page, 'Parking')).toBeVisible();
  expect(dbRevisions(app.dbPath, 'Parking')).toMatchObject([
    { target_amount: expect.stringMatching(/^12\.50?$/), target_expr: '(100 / 8)' },
  ]);
});
