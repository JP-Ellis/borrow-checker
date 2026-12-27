import { expect, test } from './support/app.js';

test('an app whose WASM module does not arrive says so and offers a reload', async ({ page, ui }) => {
  test.skip(ui !== 'svelte', 'the Leptos bundle is itself the module');
  await page.route('**/*.wasm', (route) => route.abort());
  await page.goto('/');
  await expect(page.getByRole('alert')).toContainText('The app could not load');

  await page.unroute('**/*.wasm');
  await page.getByRole('button', { name: 'Reload' }).click();
  await expect(page.getByRole('navigation', { name: 'main navigation' })).toBeVisible();
});
