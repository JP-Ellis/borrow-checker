/** The budget page: stepping its period and reading the tree. */
import { expect, test } from './support/app.js';
import {
  budgetName, budgetTree, granularity, monthLabel, openBudget, periodLabel, step,
} from './support/budget.js';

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
