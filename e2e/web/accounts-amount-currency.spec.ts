/**
 * Currency markers on posting amounts. An amount may carry a marker
 * ("AUD 110", "A$110"); a bare number reads in the leg's own currency.
 *
 * The seed's Supermarket transaction posts AUD 95 to Groceries and AUD −95 to
 * Checking, and both amounts open with their marker.
 */
import { expect, test } from './support/app.js';
import { leg, saveButton, setAmount } from './support/entry.js';
import { openRow } from './support/row.js';

let pageErrors: Error[] = [];
test.beforeEach(({ page }) => {
  pageErrors = [];
  page.on('pageerror', (e) => pageErrors.push(e));
});
test.afterEach(() => {
  expect(pageErrors).toEqual([]);
});

for (const { name, index, value, enabled } of [
  { name: 'a bare amount reads in the leg currency and can be saved', index: 0, value: '999', enabled: true },
  { name: 'an unknown currency marker blocks Save', index: 0, value: 'XYZ 999', enabled: false },
  { name: 'a cleared amount is inferred and can be saved', index: 1, value: '', enabled: true },
]) {
  test(name, async ({ app, page }) => {
    const { editor } = await openRow(page, app.dbPath, 'Groceries', 'Supermarket');
    await expect(leg(editor, 0).getByTestId('posting-amount')).toHaveValue(/^AUD 95/);

    await setAmount(editor, index, value);

    // The save bar appears once the transaction is dirty.
    await expect(saveButton(editor)).toBeVisible();
    await expect(saveButton(editor)).toBeEnabled({ enabled });
  });
}
