/** The shell: every top-bar link reaches its page, and an unknown path gets the fallback. */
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
