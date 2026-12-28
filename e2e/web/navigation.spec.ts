/** The shell: every top-bar link reaches its page, an unknown path gets the fallback, and settings that do not load do not stop it. */
import { expect, test } from './support/app.js';

const ROUTES = [
  ['accounts', '/accounts'],
  ['budget', '/budget'],
  ['import', '/import'],
  ['reports', '/reports'],
  ['plugins', '/plugins'],
  ['settings', '/settings'],
  // Last, so the click leaves another page.
  ['dashboard', '/'],
] as const;

test('every top-bar link opens its page inside the shell', async ({ page }) => {
  await page.goto('/');
  await expect(page).toHaveTitle('borrow-checker');
  const nav = page.getByRole('navigation', { name: 'main navigation' });
  for (const [name] of ROUTES) {
    await expect(nav.getByRole('link', { name, exact: true })).toBeVisible();
  }

  for (const [name, path] of ROUTES) {
    await test.step(name, async () => {
      await nav.getByRole('link', { name, exact: true }).click();
      await expect(page).toHaveURL((url) => url.pathname === path);
      await expect(page.getByRole('banner')).toBeVisible();
      // Settings nests a second `main` inside the shell's.
      await expect(page.getByRole('main').first()).toBeVisible();
      await expect(page.getByText('page not found')).toHaveCount(0);
    });
  }
});

test('an unknown path shows the not-found page', async ({ page }) => {
  await page.goto('/this-does-not-exist');
  await expect(page.getByText('page not found')).toBeVisible();
});

test('the app runs on default settings when its own do not load, and says so', async ({ page }) => {
  await page.route('**/rpc/get_settings', (route) =>
    route.fulfill({ status: 500, json: { kind: 'internal', detail: 'disk offline' } }),
  );
  await page.goto('/accounts?period=financial_year&start=2026-01-15');
  await expect(page.getByRole('status')).toContainText(
    'Could not load settings; using defaults: internal error: disk offline',
  );
  // The default financial year starts on 1 July.
  await expect(page).toHaveURL(/\/accounts\?period=financial_year&start=2025-07-01$/);
});

test('the default settings are the ones the server starts with', async ({ page }) => {
  const shown = page.locator('dt:text-is("Start"), dt:text-is("Fortnightly anchor"), dt:text-is("Currency")')
    .locator('xpath=following-sibling::dd');
  await page.goto('/settings');
  await expect(shown).toHaveCount(3);
  const served = await shown.allTextContents();

  await page.route('**/rpc/get_settings', (route) => route.abort());
  await page.reload();
  await expect(page.getByRole('status')).toContainText('Could not load settings; using defaults');
  await expect(shown).toHaveText(served);
});
