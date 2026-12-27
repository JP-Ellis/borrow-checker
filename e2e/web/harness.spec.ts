/**
 * The harness itself: each test's server and CLI share one private database.
 * Both tests create the same account, which a shared ledger would refuse the
 * second time.
 */
import { expect, test } from './support/app.js';
import type { Reply } from './support/rpc.js';

for (const n of [1, 2]) {
  test(`a test sees only its own writes (${n} of 2)`, async ({ app, request }) => {
    app.cli('account', 'create', 'Assets:Isolation Probe');

    const listed = await request.post('/rpc/list_account_details', { data: {} });
    const { value: accounts } = (await listed.json()) as Reply<{ name: string }[]>;
    expect(accounts.filter((account) => account.name === 'Isolation Probe')).toHaveLength(1);
  });
}
