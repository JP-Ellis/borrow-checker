/** The account picker's menu in a register row's editor. */
import { expect, test } from './support/app.js';
import { openAccount } from './support/nav.js';
import { register } from './support/query.js';

let pageErrors: Error[] = [];
test.beforeEach(({ page }) => {
  pageErrors = [];
  page.on('pageerror', (e) => pageErrors.push(e));
});
test.afterEach(() => {
  expect(pageErrors).toEqual([]);
});

test('picker menu closes when the input loses focus', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Groceries', ['Expenses']);
  await register(page).getByText('Woolworths', { exact: true }).first().click();
  const input = page.getByTestId('account-input').first();
  await input.fill('zzqx nothing');
  await expect(page.getByText('// no account matches —')).toBeVisible();

  await input.blur();
  await expect(page.getByText('// no account matches —')).toHaveCount(0);
  await expect(input).toHaveValue('zzqx nothing');
});

test('a press inside the picker menu keeps it open', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Groceries', ['Expenses']);
  await register(page).getByText('Woolworths', { exact: true }).first().click();
  const input = page.getByTestId('account-input').first();
  await input.fill('zzqx nothing');
  const empty = page.getByText('// no account matches —');
  await expect(empty).toBeVisible();

  // A real press on the menu's text, off the link, as a scrollbar drag
  // would start: the input keeps focus and the menu stays.
  await empty.click({ position: { x: 4, y: 4 } });
  await expect(input).toBeFocused();
  await expect(empty).toBeVisible();
});
