/**
 * The harness itself: which UI a test's server serves and how, and that its
 * server and CLI share one private database.
 */
import { expect, test } from './support/app.js';
import type { Reply } from './support/rpc.js';

// Both create the same account, which a shared ledger would refuse the second time.
for (const n of [1, 2]) {
  test(`a test sees only its own writes (${n} of 2)`, async ({ app, request }) => {
    app.cli('account', 'create', 'Assets:Isolation Probe');

    const listed = await request.post('/rpc/list_account_details', { data: {} });
    const { value: accounts } = (await listed.json()) as Reply<{ name: string }[]>;
    expect(accounts.filter((account) => account.name === 'Isolation Probe')).toHaveLength(1);
  });
}

test('a route is the app of the UI under test, and a missing file is a 404', async ({ request, ui }) => {
  const route = await request.get('/accounts/some-id?q=a.b');
  expect(route.headers()['content-type']).toBe('text/html; charset=utf-8');
  expect((await route.text()).includes('/_app/immutable/')).toBe(ui === 'svelte');

  expect((await request.get('/missing.js')).status()).toBe(404);
});
