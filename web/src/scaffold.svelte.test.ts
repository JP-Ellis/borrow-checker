import { expect, test } from 'vitest';
import { render } from 'vitest-browser-svelte';
import Page from './routes/(app)/+page.svelte';

test('the home page renders its heading', async () => {
  const screen = await render(Page);
  await expect.element(screen.getByRole('heading', { name: 'borrow-checker' })).toBeVisible();
});
