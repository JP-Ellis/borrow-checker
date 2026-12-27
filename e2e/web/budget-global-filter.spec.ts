/**
 * The budget page under the app-wide filter. A text term recomputes each
 * budget's spend. A date term does nothing, since the page's own period sets
 * the dates, and a hint says so. A query that does not parse shows an error
 * and no figures.
 *
 * Last month's three Groceries transactions total A$305.00 in the seed. The
 * one of A$110.00 alone has "fortnightly" in its description.
 */
import { expect, test } from './support/app.js';
import { budgetTree, monthLabel, openBudget, stepBackTo } from './support/budget.js';
import { chipLabels, failCatalog, monthsAgo, runQuery } from './support/query.js';

test('a text filter recomputes the spend, and removing it restores the total', async ({ page }) => {
  const lastMonth = monthLabel(new Date(), -1);
  await openBudget(page);
  await stepBackTo(page, lastMonth);
  await expect(budgetTree(page)).toContainText(/Groceries\s*A\$305\.00/);

  await runQuery(page, 'fortnightly');
  await expect(chipLabels(page)).toHaveText(['fortnightly']);
  await expect(budgetTree(page)).toContainText(/Groceries\s*A\$110\.00/);

  await page.getByRole('button', { name: 'remove fortnightly filter' }).click();
  await expect(chipLabels(page)).toHaveCount(0);
  await expect(budgetTree(page)).toContainText(/Groceries\s*A\$305\.00/);
});

test('a date filter shows a hint that budgets ignore it', async ({ page }) => {
  const term = `date:>=${monthsAgo(1)}-01`;
  const hint = page.getByText('don’t apply to budgets');
  await openBudget(page);
  await expect(hint).toHaveCount(0);

  await runQuery(page, term);
  await expect(chipLabels(page)).toHaveText([term]);
  await expect(hint).toHaveText(
    `Date and balance filters don’t apply to budgets — ignoring ${term}; using the selected period.`,
  );

  await page.getByRole('button', { name: `remove ${term} filter` }).click();
  await expect(hint).toHaveCount(0);
});

test('a query that does not parse shows an error and no figures', async ({ page }) => {
  await page.goto(`/budget?q=${encodeURIComponent('(open')}`);
  await expect(page.getByText('The filter didn’t run: unclosed \'(\' (at “(”).')).toBeVisible();
  await expect(budgetTree(page)).toHaveCount(0);
  await expect(page.locator('body')).not.toContainText('A$');
});

test('the server\'s complaint about a filter shows in the banner', async ({ page }) => {
  await failCatalog(page);
  await page.goto('/');
  await runQuery(page, 'account:NoSuchAccount');

  await page.getByRole('navigation', { name: 'main navigation' }).getByRole('link', { name: 'Budget' }).click();

  await expect(page.getByText('The filter didn’t run')).toContainText(
    "no account matches 'NoSuchAccount' (at “NoSuchAccount”)",
  );
});
