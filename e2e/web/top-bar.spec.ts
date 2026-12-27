/** The top bar across viewport widths: which tabs stay inline, the overflow menu, and what fits. */
import { expect, test } from './support/app.js';
import { expectTopBarFits, settled } from './support/top-bar.js';

let pageErrors: Error[] = [];
test.beforeEach(({ page }) => {
  pageErrors = [];
  page.on('pageerror', (e) => pageErrors.push(e));
});
test.afterEach(() => {
  expect(pageErrors).toEqual([]);
});

test('the top bar shows no status pill', async ({ page }) => {
  await page.goto('/');
  const topBar = page.getByRole('banner');
  await expect(topBar).toBeVisible();
  await expect(topBar).not.toContainText('pending');
});

test('at 1280 px every tab is inline and the overflow button is hidden', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto('/');
  await expect(page.getByTestId('nav-more')).toBeHidden();
  await page.getByTestId('nav-settings').click();
  await expect(page).toHaveURL(/\/settings$/);
});

test('at 400 px settings is reachable through the overflow menu', async ({ page }) => {
  await page.setViewportSize({ width: 400, height: 800 });
  await page.goto('/');
  await expect(page.getByTestId('nav-accounts')).toBeVisible();
  await page.getByTestId('nav-more').click();
  await page.getByTestId('nav-more-settings').click();
  await expect(page).toHaveURL(/\/settings$/);
  // Choosing an item closes the menu; the button marks the active overflow route.
  await expect(page.locator('#bc-nav-more')).toBeHidden();
  const more = page.getByTestId('nav-more');
  await expect(more).toHaveClass(/top-bar__tab--active/);
  // The active style paints an accent underline and a filled background.
  await expect(more).not.toHaveCSS('border-bottom-color', 'rgba(0, 0, 0, 0)');
  await expect(more).toHaveCSS('border-bottom-width', '2px');
  await expect(more).not.toHaveCSS('background-color', 'rgba(0, 0, 0, 0)');
});

test('at 400 px the overflow menu closes on a route change', async ({ page }) => {
  await page.setViewportSize({ width: 400, height: 800 });
  await page.goto('/');
  await page.getByTestId('nav-accounts').click();
  await expect(page).toHaveURL(/\/accounts$/);
  await page.getByTestId('nav-more').click();
  await expect(page.locator('#bc-nav-more')).toBeVisible();
  // Back navigates without a click, so light dismiss cannot close the menu.
  await page.goBack();
  await expect(page).toHaveURL(/\/$/);
  await expect(page.locator('#bc-nav-more')).toBeHidden();
});

test('at 400 px the top bar fits without horizontal overflow', async ({ page }) => {
  await page.setViewportSize({ width: 400, height: 800 });
  await page.goto('/');
  await settled(page);
  const fits = await page.getByRole('banner').evaluate((el) => el.scrollWidth <= el.clientWidth);
  expect(fits).toBe(true);
  await expect(page.getByRole('button', { name: /open command palette/ })).toBeVisible();
});

for (const width of [360, 400, 768, 1024]) {
  test(`at ${width} px the top bar fits and nothing paints over a tab`, async ({ page }) => {
    await page.setViewportSize({ width, height: 800 });
    await page.goto('/');
    await expectTopBarFits(page, width);
  });
}
