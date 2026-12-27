/**
 * A budget whose target changes currency inside the period in view: A$200 a
 * month from the start of last quarter, then US$150 a month from its second
 * month. Its row reads "mixed", judges nothing and draws no progress, and
 * expands into one sub-row per month in that month's own currency.
 */
import type { Locator, Page } from '@playwright/test';

import { type App, expect, test } from './support/app.js';
import { budgetTree, createBudget, granularity, isoDate, openBudget, stepBackTo } from './support/budget.js';

const MIXED = 'Overseas Pantry';

/** Last quarter's label, and a date in it by month (0 to 2) and day. */
function lastQuarter(): { label: string; date: (month: number, day: number) => string } {
  const now = new Date();
  const start = new Date(now.getFullYear(), Math.floor(now.getMonth() / 3) * 3 - 3, 1);
  return {
    label: `Q${start.getMonth() / 3 + 1} ${start.getFullYear()}`,
    date: (month, day) => isoDate(new Date(start.getFullYear(), start.getMonth() + month, day)),
  };
}

/** Records spending on the account `Expenses:<name>`. */
function spend(app: App, name: string, date: string, amount: string, commodity = 'AUD'): void {
  app.cli(
    'transaction', 'add', '--date', date, '--description', 'Pantry restock',
    '--posting', `Expenses:${name}`, amount, commodity,
    '--posting', 'Assets:Checking', `-${amount}`, commodity,
  );
}

/** Creates the mixed budget: A$120 spent in its first month, US$90 in its second. */
async function seedMixed(page: Page, app: App, date: (month: number, day: number) => string): Promise<void> {
  const budget = createBudget(app, MIXED, date(0, 1), '200');
  // The CLI cannot date a revision.
  const revised = await page.request.post('/rpc/revise_budget', {
    data: {
      budget_id: budget,
      revision_id: null,
      effective_from: date(1, 1),
      name: null,
      target: '150',
      target_currency: 'USD',
      intent: 'limit',
      rollover: 'reset_to_zero',
      period: { type: 'monthly' },
      tag_filter: null,
    },
  });
  expect(revised.ok(), await revised.text()).toBeTruthy();
  spend(app, MIXED, date(0, 15), '120');
  spend(app, MIXED, date(1, 10), '90', 'USD');
}

async function openQuarter(page: Page, label: string): Promise<void> {
  await openBudget(page);
  await granularity(page).selectOption('Quarterly');
  await stepBackTo(page, label);
}

/** The tree row of the budget `name`: the innermost element that also holds its `figure`. */
function row(page: Page, name: string, figure: string): Locator {
  return budgetTree(page).locator('*')
    .filter({ has: page.getByText(name, { exact: true }) })
    .filter({ hasText: figure })
    .last();
}

/** The colour of the budget's `figure`. */
function colour(page: Page, name: string, figure: string): Promise<string> {
  return row(page, name, figure).getByText(figure, { exact: true }).first()
    .evaluate((el) => getComputedStyle(el).color);
}

/** The widths of the row's textless elements, which draw its progress bar. */
function barWidths(page: Page, name: string, figure: string): Promise<number[]> {
  return row(page, name, figure).evaluate((el) =>
    Array.from(el.querySelectorAll('*'))
      .filter((e) => e.textContent === '')
      .map((e) => Math.round(e.getBoundingClientRect().width)));
}

test('a mixed row shows no verdict and no progress', async ({ page, app }) => {
  const quarter = lastQuarter();
  await seedMixed(page, app, quarter.date);
  // Without a target there is nothing to judge; without spend, nothing to draw.
  createBudget(app, 'Untargeted', quarter.date(0, 1));
  spend(app, 'Untargeted', quarter.date(0, 15), '70');
  createBudget(app, 'Unspent', quarter.date(0, 1), '100');
  // One budget per verdict, each against A$300 for the quarter.
  const judged = [
    { name: 'Well Under', spent: '90' },
    { name: 'Nearly There', spent: '290' },
    { name: 'Far Over', spent: '610' },
  ];
  for (const { name, spent } of judged) {
    createBudget(app, name, quarter.date(0, 1), '100');
    spend(app, name, quarter.date(0, 15), spent);
  }
  await openQuarter(page, quarter.label);

  // Both the actual and the target.
  await expect(row(page, MIXED, 'mixed').getByText('mixed', { exact: true })).toHaveCount(2);
  for (const { name, spent } of judged) {
    await expect(row(page, name, `A$${spent}.00`)).toBeVisible();
  }

  const unjudged = await colour(page, 'Untargeted', 'A$70.00');
  const verdicts = await Promise.all(judged.map(({ name, spent }) => colour(page, name, `A$${spent}.00`)));
  expect(new Set([unjudged, ...verdicts]).size).toBe(4);
  expect(await colour(page, MIXED, 'mixed')).toBe(unjudged);

  const empty = await barWidths(page, 'Unspent', 'A$0.00');
  expect(await barWidths(page, 'Well Under', 'A$90.00')).not.toEqual(empty);
  expect(await barWidths(page, MIXED, 'mixed')).toEqual(empty);
});

test('a mixed row expands into a sub-row per month in its own currency', async ({ page, app }) => {
  const quarter = lastQuarter();
  await seedMixed(page, app, quarter.date);
  await openQuarter(page, quarter.label);

  await row(page, MIXED, 'mixed').getByText(/^monthly/).click();
  const months = [
    { start: quarter.date(0, 1), spent: 'A$120.00', target: 'A$200.00' },
    { start: quarter.date(1, 1), spent: '$90.00', target: '$150.00' },
  ];
  for (const { start, spent, target } of months) {
    await expect(budgetTree(page)).toContainText(`${start} ${spent} ${target}`, { useInnerText: true });
  }
});
