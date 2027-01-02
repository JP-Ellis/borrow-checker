import { afterEach, expect, test, vi } from 'vitest';
import { render } from 'vitest-browser-svelte';
import Page from './+page.svelte';

afterEach(() => vi.unstubAllGlobals());

const PLUGIN = {
  name: 'acme',
  kind: 'reporter',
  sdk_abi: 1,
  file_name: 'acme-bank.wasm',
  is_deprecated: false,
};
const success = (value: unknown) => ({ value, warnings: [] });

test.each<[string, number, unknown, string | RegExp, number]>([
  ['a plugin', 200, success([PLUGIN]), 'reporter', 2],
  ['no plugins', 200, success([]), /^No plugins installed/, 0],
  [
    'a failure',
    500,
    { kind: 'internal', detail: 'boom' },
    'Error loading plugins: internal error: boom',
    0,
  ],
])('the page shows a skeleton, then %s', async (_, status, body, text, rows) => {
  const { promise, resolve } = Promise.withResolvers<Response>();
  vi.stubGlobal('fetch', () => promise);
  const screen = await render(Page);
  // The header and three placeholder rows.
  expect(screen.getByRole('row').elements()).toHaveLength(4);

  resolve(Response.json(body, { status }));

  await expect.element(screen.getByText(text)).toBeVisible();
  expect(screen.getByRole('row').elements()).toHaveLength(rows);
});
