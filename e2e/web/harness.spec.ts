/**
 * The harness itself: how a test's server serves the app, and that its server
 * and CLI share one private database.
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

test('a route is the app, revalidated on each load, and names files a browser may keep', async ({ request }) => {
  const route = await request.get('/accounts/some-id?q=a.b');
  expect(route.headers()['content-type']).toBe('text/html; charset=utf-8');
  expect(route.headers()['cache-control']).toBe('no-cache');

  const chunk = /\/_app\/immutable\/[^"]+\.js/.exec(await route.text())![0];
  const file = await request.get(chunk);
  expect(file.headers()['content-type']).toBe('text/javascript');
  expect(file.headers()['cache-control']).toBe('public, max-age=31536000, immutable');
});
