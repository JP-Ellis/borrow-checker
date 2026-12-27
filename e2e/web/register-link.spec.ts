/** A `tx` link that arrives inside the running app, as a toast's "View" sends it. */
import { rows } from './support/accounts.js';
import { expect, test } from './support/app.js';
import { dbAccountId } from './support/db.js';
import { expandedRows } from './support/entry.js';
import { openAccount, routeTo } from './support/nav.js';

let pageErrors: Error[] = [];
test.beforeEach(({ page }) => {
  pageErrors = [];
  page.on('pageerror', (e) => pageErrors.push(e));
});
test.afterEach(() => {
  expect(pageErrors).toEqual([]);
});

test('a link to an unknown transaction shows the plain register', async ({ app, page }) => {
  const checking = `/accounts/${dbAccountId(app.dbPath, 'Checking')}`;
  await page.goto('/');
  await openAccount(page, 'Archive');
  await expect(rows(page)).toHaveCount(100);

  await routeTo(page, `${checking}?tx=missing`);
  await expect(rows(page)).toHaveCount(54);
  await expect(page).toHaveURL((url) => url.pathname === checking && url.search === '');
  await expect(expandedRows(page)).toHaveCount(0);
  await expect(page.getByRole('alert')).toHaveCount(0);
});

test('a link into another account opens the row and brings it into view', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Checking');
  await expect(rows(page)).toHaveCount(54);
  const checking = new URL(page.url()).pathname;
  const id = await rows(page).last().getAttribute('data-tx-id');
  if (id === null) throw new Error('the row names no transaction');
  await openAccount(page, 'Archive');
  await expect(rows(page)).toHaveCount(100);

  await routeTo(page, `${checking}?tx=${id}`);
  await expect(expandedRows(page)).toHaveCount(1);
  await expect(expandedRows(page)).toHaveAttribute('data-tx-id', id);
  await expect(expandedRows(page)).toBeInViewport();
  await expect(page).toHaveURL((url) => url.pathname === checking && url.search === '');
});
