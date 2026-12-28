/**
 * The generated client against a real server, and its error messages against
 * Rust's. `web/src/lib/api/client.test.ts` covers replies the server never sends.
 */
import { ApiError, type BcError, call, decimalString, upload } from '../../web/src/lib/api/generated/contract.js';
import { errorMessages } from '../contract/samples.js';
import { expect, test } from './support/app.js';

const realFetch = globalThis.fetch;
test.afterEach(() => {
  globalThis.fetch = realFetch;
});

/** The `BcError` that `run` fails with. */
async function failure(run: Promise<unknown>): Promise<BcError> {
  const thrown = await run.then(
    () => undefined,
    (err: unknown) => err,
  );
  expect(thrown).toBeInstanceOf(ApiError);
  return (thrown as ApiError).error;
}

test('a read, a warned write and a refusal keep their types', async ({ app }) => {
  // A page's own origin resolves `/rpc/…`; Node has none.
  globalThis.fetch = (path, init) => realFetch(new URL(String(path), app.url), init);

  const accounts = (await call('list_account_details')).value;
  const cash = accounts.find((a) => a.account_type === 'Asset' && !a.archived && a.closed_on === null)!;
  const closed = await call('close_account', { id: cash.id, on: '2020-01-01', cascade: true });
  expect(closed.value).toBeNull();

  const amount = { value: decimalString('10.50')!, currency_code: 'AUD' };
  const leg = { metadata: [], tags: [], spread_from: null, spread_until: null, price: null, cost: null };
  const created = await call('create_transaction', {
    tx: {
      date: '2026-01-31',
      description: 'Supermarket',
      metadata: [],
      reconciliation: 'Unreconciled',
      tags: [],
      postings: [
        { ...leg, account_id: cash.id, amount },
        { ...leg, account_id: cash.id, amount: null },
      ],
    },
  });
  expect(created.warnings.map((w) => [w.kind, w.account_id])).toContainEqual([
    'posting_after_account_closed',
    cash.id,
  ]);

  expect(await failure(call('unarchive_account', { id: cash.id }))).toEqual({
    kind: 'not_archived',
    detail: cash.id,
  });

  const statement = new File(['Date,Amount'], 'june.csv');
  expect(await failure(upload('no such profile', statement))).toEqual({
    kind: 'not_found',
    detail: "import profile 'no such profile'",
  });
});

for (const { error, message } of errorMessages) {
  test(`a ${error.kind} error carries the text Rust displays`, async () => {
    globalThis.fetch = async () => new Response(JSON.stringify(error), { status: 500 });
    await expect(call('list_accounts')).rejects.toMatchObject({ error, message });
  });
}
