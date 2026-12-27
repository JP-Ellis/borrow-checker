/**
 * The account picker's "manage accounts ↗" link, followed from a half-filled
 * new transaction and from a register row's editor. It opens a new tab, so the
 * draft survives, and an account created there reaches the first tab's picker
 * when the user returns.
 */
import { expect, test } from './support/app.js';
import { dialog, leg, setAmount, setPayee, waitForEditor } from './support/entry.js';
import { openAccount } from './support/nav.js';
import { register } from './support/query.js';

let pageErrors: Error[] = [];
test.beforeEach(({ context }) => {
  pageErrors = [];
  context.on('weberror', (e) => pageErrors.push(e.error()));
});
test.afterEach(() => {
  expect(pageErrors).toEqual([]);
});

test('the link opens Settings → Accounts in a new tab and keeps the draft', async ({ context, page }) => {
  await page.goto('/');
  await page.getByTestId('new-transaction').click();
  const root = dialog(page);
  await waitForEditor(root);
  await setPayee(root, 'Picker Payee');
  await setAmount(root, 0, '-4.50');
  const account = leg(root, 0).getByTestId('account-input');
  await account.fill('quokka fund');

  const opening = context.waitForEvent('page');
  await leg(root, 0).getByRole('link', { name: 'manage accounts ↗' }).click();
  const settings = await opening;
  await expect(settings).toHaveURL(/\/settings\?section=accounts$/);
  await expect(settings.getByTestId('accounts-table')).toBeVisible();

  await settings.getByRole('button', { name: '+ add account' }).click();
  const added = settings.getByTestId('account-draft');
  await added.getByRole('textbox', { name: 'name', exact: true }).fill('Quokka Fund');
  await added.getByRole('combobox', { name: 'parent', exact: true }).selectOption({ label: 'Assets' });
  await settings.getByRole('button', { name: 'save 1 change' }).click();
  await expect(added).toHaveCount(0);
  await settings.close();
  await page.bringToFront();
  // Playwright keeps every tab focused, so a return to this one fires no
  // `focus` event of its own.
  await page.evaluate(() => window.dispatchEvent(new FocusEvent('focus')));

  await expect(account).toHaveValue('quokka fund');
  await expect(root.getByTestId('meta-value').first()).toHaveValue('Picker Payee');
  await expect(leg(root, 0).getByTestId('posting-amount')).toHaveValue('-4.50');

  // Reopening the menu on the same text now offers the new account.
  await account.press('End');
  await account.press('Space');
  await account.press('Backspace');
  await expect(leg(root, 0).getByRole('listitem').filter({ hasText: 'Quokka Fund' })).toContainText('Assets');
  await expect(account).toHaveValue('quokka fund');
});

test('picker with no match links to manage accounts', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Groceries', ['Expenses']);
  await register(page).getByText('Woolworths', { exact: true }).first().click();
  await page.getByTestId('account-input').first().fill('zzqx nothing');

  const link = page.getByRole('link', { name: 'manage accounts ↗' });
  await expect(link).toHaveAttribute('href', '/settings?section=accounts');
  await expect(link).toHaveAttribute('target', '_blank');
  await expect(page.getByText('// no account matches —')).toBeVisible();

  // The web build opens Settings in a new tab, so the half-edited
  // transaction survives in this one.
  const opened = page.context().waitForEvent('page');
  await link.click();
  const settings = await opened;
  await expect(settings).toHaveURL(/\/settings\?section=accounts$/);
  await expect(settings.getByTestId('accounts-table')).toBeVisible();
  await settings.close();

  await expect(page.getByTestId('account-input').first()).toHaveValue('zzqx nothing');
  await expect(page.getByText('// no account matches —')).toHaveCount(0);
});
