/** The account dashboard's header: the roll-up toggle, the actions it offers and what waits for the details. */
import { dashboard, rows, sidebar } from './support/accounts.js';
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

test('the header shows the full path and offers rollup only with children', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Electricity', ['Expenses', 'Utilities']);
  await expect(page.getByText('Expenses :: Utilities :: Electricity', { exact: true })).toBeVisible();
  await expect(page.getByLabel('include sub-accounts')).toHaveCount(0);

  await sidebar(page).getByText('Utilities', { exact: true }).click();
  await expect(page.getByLabel('include sub-accounts')).toBeChecked();
});

test('the dashboard offers no inert actions or placeholder status', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Checking');
  await expect(page.getByTestId('add-tx')).toBeVisible();
  await expect(page.getByRole('button', { name: /^reconcile/ })).toHaveCount(0);
  await expect(page.getByRole('button', { name: /^import/ })).toHaveCount(0);
  await expect(page.getByText('• reconciled')).toHaveCount(0);
});

test('account dashboard has no last-import card', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Checking');
  await expect(page.getByTestId('dashboard-tx-count')).toBeVisible();
  await expect(page.getByText('last import')).toHaveCount(0);
});

test('dashboard says when its details are unavailable', async ({ page }) => {
  await page.route('**/rpc/get_account_detail', (route) =>
    route.fulfill({ status: 500, body: 'details offline' }),
  );
  await page.goto('/');
  await openAccount(page, 'Checking');
  await expect(page.getByTestId('dashboard-meta')).toHaveText('// details unavailable');
  // Without details the archive state is unknown, so only `edit` shows.
  const header = page.getByLabel('account dashboard');
  await expect(header.getByRole('link', { name: 'edit', exact: true })).toBeVisible();
  await expect(header.getByRole('button', { name: /close…|archive…|reopen|unarchive/ })).toHaveCount(0);
  await expect(header.getByRole('link', { name: '+ sub-account', exact: true })).toHaveCount(0);
  await page.unrouteAll({ behavior: 'ignoreErrors' });
});

test('dashboard lifecycle actions wait for the details', async ({ page }) => {
  let release: () => void = () => {};
  const held = new Promise<void>((resolve) => {
    release = resolve;
  });
  await page.route('**/rpc/get_account_detail', async (route) => {
    await held;
    await route.fallback();
  });
  await page.goto('/');
  await openAccount(page, 'Checking');
  const header = page.getByLabel('account dashboard');
  await expect(header.getByRole('link', { name: 'edit', exact: true })).toBeVisible();
  await expect(header.getByRole('button', { name: /close…|archive…|reopen|unarchive/ })).toHaveCount(0);
  await expect(header.getByRole('link', { name: '+ sub-account', exact: true })).toHaveCount(0);

  release();
  await expect(header.getByRole('button', { name: 'archive…', exact: true })).toBeVisible();
  await expect(header.getByRole('button', { name: 'close…', exact: true })).toBeVisible();
  await expect(header.getByRole('link', { name: '+ sub-account', exact: true })).toBeVisible();
  await page.unrouteAll({ behavior: 'ignoreErrors' });
});

test('a switch names the new account before its register arrives', async ({ page }) => {
  await page.goto('/');
  await openAccount(page, 'Archive');
  await expect(rows(page)).toHaveCount(100);

  let release!: () => void;
  const held = new Promise<void>((resolve) => { release = resolve; });
  await page.route('**/rpc/register_page', async (route) => {
    await held;
    await route.continue();
  });
  await sidebar(page).getByText('Checking', { exact: true }).click();

  await expect(dashboard(page).getByText('Checking', { exact: true })).toBeVisible();
  await expect(rows(page)).toHaveCount(0);
  release();
  await expect(rows(page)).toHaveCount(54);
});
