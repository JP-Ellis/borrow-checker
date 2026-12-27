/** The links from the accounts page into Settings → Accounts, each of which opens the panel on a task. */
import { sidebar } from './support/accounts.js';
import { expect, test } from './support/app.js';
import { openAccount } from './support/nav.js';

let pageErrors: Error[] = [];
test.beforeEach(({ page }) => {
  pageErrors = [];
  page.on('pageerror', (e) => pageErrors.push(e));
});
test.afterEach(() => {
  expect(pageErrors).toEqual([]);
});

test('root plus opens a new row of that type', async ({ page }) => {
  await page.goto('/');
  await page.getByTestId('nav-accounts').click();
  const plus = sidebar(page).getByRole('link', { name: 'new liability account' });
  await expect(plus).toHaveAttribute('href', '/settings?section=accounts&new=liability');
  // Hidden until hover, the link still takes keyboard focus and shows on it.
  await expect(plus).toHaveCSS('opacity', '0');
  await plus.focus();
  await expect(plus).toHaveCSS('opacity', '1');
  await page.keyboard.press('Enter');

  const draft = page.getByTestId('account-draft');
  await expect(draft).toHaveCount(1);
  await expect(
    draft.getByRole('combobox', { name: 'type', exact: true }).locator('option:checked'),
  ).toHaveText('liability');
  // The request is consumed: neither a section switch nor a reload repeats it.
  await expect(page).toHaveURL(/\/settings\?section=accounts$/);
  await page.getByTestId('settings-nav-backup').click();
  await page.getByTestId('settings-nav-accounts').click();
  await expect(page.getByTestId('accounts-table')).toBeVisible();
  await expect(draft).toHaveCount(0);
  await page.reload();
  await expect(page.getByTestId('accounts-table')).toBeVisible();
  await expect(draft).toHaveCount(0);
});

test('dashboard edit focuses the row in settings', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Checking');
  const edit = page.getByLabel('account dashboard').getByRole('link', { name: 'edit', exact: true });
  await expect(edit).toHaveAttribute('href', /^\/settings\?section=accounts&focus=[^&]+$/);
  await edit.click();

  await expect(page).toHaveURL(/\/settings\?section=accounts$/);
  const row = page.getByRole('row', { name: 'Checking', exact: true });
  await expect(row).toHaveAttribute('aria-current', 'true');
  await expect(row.getByRole('textbox', { name: 'name', exact: true })).toBeFocused();
  await expect(page.getByTestId('account-draft')).toHaveCount(0);
});

test('dashboard sub-account opens a draft with this parent', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Checking');
  const sub = page
    .getByLabel('account dashboard')
    .getByRole('link', { name: '+ sub-account', exact: true });
  await expect(sub).toHaveAttribute('href', /^\/settings\?section=accounts&new=asset&parent=[^&]+$/);
  await sub.click();

  await expect(page).toHaveURL(/\/settings\?section=accounts$/);
  const draft = page.getByTestId('account-draft');
  await expect(draft).toHaveCount(1);
  await expect(
    draft.getByRole('combobox', { name: 'parent', exact: true }).locator('option:checked'),
  ).toHaveText('Assets :: Checking');
  await expect(draft.getByRole('combobox', { name: 'type', exact: true })).toHaveCount(0);
});
