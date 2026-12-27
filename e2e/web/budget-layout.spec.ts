/** The budget detail's transaction rows at desktop width. */
import { expect, test } from './support/app.js';

let pageErrors: Error[] = [];
test.beforeEach(({ page }) => {
  pageErrors = [];
  page.on('pageerror', (e) => pageErrors.push(e));
});
test.afterEach(() => {
  expect(pageErrors).toEqual([]);
});

test('the budget detail keeps its full row at desktop width', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.goto('/');
  await page.getByTestId('nav-budget').click();
  const tree = page.getByLabel('budget tree');
  await expect(tree.getByText('Groceries', { exact: true }).first()).toBeVisible();
  const row = page.locator('[data-tx-id]').first();
  if ((await row.count()) === 0) {
    // Open a budget row so its transactions render.
    await tree.getByText('Groceries', { exact: true }).first().click();
  }
  await expect(row).toBeVisible();
  const area = await row.evaluate((el) => getComputedStyle(el).gridTemplateAreas);
  expect(area).toBe('none');
});
