/**
 * A bill spread over a year counts towards a month's budget at that month's
 * share. The transaction list shows the share, then the full amount and the
 * range it covers.
 */
import { expect, test } from './support/app.js';
import {
  budgetDetail, budgetName, createBudget, monthLabel, openBudget, stepBackTo,
} from './support/budget.js';

test('a spread bill lists the month’s share, the full amount and the range', async ({ page, app }) => {
  const now = new Date();
  const month = new Date(now.getFullYear(), now.getMonth() - 1, 1);
  const year = month.getFullYear();
  const daysInMonth = new Date(year, month.getMonth() + 1, 0).getDate();
  const daysInYear = new Date(year, 1, 29).getMonth() === 1 ? 366 : 365;
  const share = ((1200 * daysInMonth) / daysInYear).toFixed(2);

  createBudget(app, 'Spread Premium', `${year}-01-01`, '100');
  app.cli(
    'transaction', 'add', '--date', `${year}-01-01`, '--description', 'Annual premium',
    '--meta', 'payee=Insurance Co',
    '--posting', 'Expenses:Spread Premium', '1200', 'AUD', '--spread', `${year}-01-01`, `${year}-12-31`,
    '--posting', 'Assets:Checking', '-1200', 'AUD',
  );

  await openBudget(page);
  await stepBackTo(page, monthLabel(month));
  await budgetName(page, 'Spread Premium').click();

  await expect(budgetDetail(page)).toContainText(
    `Insurance Co Assets :: Checking +A$${share} › (1,200.00 · 1 Jan–31 Dec)`,
    { useInnerText: true },
  );
});
