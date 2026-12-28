/**
 * Settings → Accounts folds the acquisition editor into an "Asset details"
 * disclosure on every asset row. It starts open only when an acquisition is
 * already recorded, and expense rows have none. A new asset draft starts
 * collapsed too. The accounts QA page renders
 * a plain asset (Cheque), an acquired asset (Car) and an expense (Food).
 */
import { expect, test } from '../web/support/app.js';

test.beforeEach(async ({ page }) => {
  await page.goto('/__test/page/settings/accounts');
});

test('an asset account offers a collapsed Asset details section', async ({ page }) => {
  const details = page.getByRole('row', { name: 'Cheque', exact: true }).locator('details');
  await expect(details).toHaveCount(1);
  await expect(details.locator('summary')).toHaveText('Asset details');
  await expect(details).not.toHaveAttribute('open', '');
});

test('an expense account has no Asset details section', async ({ page }) => {
  const row = page.getByRole('row', { name: 'Food', exact: true });
  await expect(row).toBeVisible();
  await expect(row.locator('details')).toHaveCount(0);
});

test('an asset with an acquisition starts with Asset details open', async ({ page }) => {
  const details = page.getByRole('row', { name: 'Car', exact: true }).locator('details');
  await expect(details).toHaveAttribute('open', '');
  await expect(details.getByLabel('cost')).toHaveValue(/^(A\$|AUD )12,000$/);
});

test('a new asset draft offers a collapsed Asset details section', async ({ page }) => {
  await page.getByRole('button', { name: '+ add account' }).first().click();
  const draft = page.getByTestId('account-draft');
  await draft.getByRole('combobox', { name: 'type', exact: true }).selectOption('asset');
  const details = draft.locator('details');
  await expect(details).toHaveCount(1);
  await expect(details.locator('summary')).toHaveText('Asset details');
  await expect(details).not.toHaveAttribute('open', '');
});
