/** A tab left open across a deploy, whose next page's code is gone from the server. */
import { expect, test } from './support/app.js';

test('a click on a page whose code a deploy removed reloads into that page', async ({ page, ui }) => {
  test.skip(ui !== 'svelte', 'the Leptos bundle has no route chunks');
  await page.goto('/');
  const reports = page.getByTestId('nav-reports');
  await expect(reports).toBeVisible();

  // The new build answers from the reload on.
  let reloaded = false;
  let missing = 0;
  await page.route('**/*', async (route) => {
    const request = route.request();
    const { pathname } = new URL(request.url());
    if (request.isNavigationRequest()) reloaded = true;
    if (pathname === '/_app/version.json') {
      await route.fulfill({ json: { version: 'next' } });
    } else if (!reloaded && pathname.startsWith('/_app/immutable/')) {
      missing += 1;
      await route.fulfill({ status: 404 });
    } else {
      await route.fallback();
    }
  });
  await reports.click();

  await expect(page.getByText('reports — coming in phase 2')).toBeVisible();
  await expect(page).toHaveURL((url) => url.pathname === '/reports');
  expect(missing).toBeGreaterThan(0);
  expect(reloaded).toBe(true);
});
