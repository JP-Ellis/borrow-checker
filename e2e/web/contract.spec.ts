/** The generated client against a real server, and against replies no server of ours sends. */
import { ApiError, type BcError, call, decimalString } from '../../web/src/lib/api/generated/contract.js';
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
});

for (const { error, message } of errorMessages) {
  test(`a ${error.kind} error carries the text Rust displays`, async () => {
    globalThis.fetch = async () => new Response(JSON.stringify(error), { status: 500 });
    await expect(call('list_accounts')).rejects.toMatchObject({ error, message });
  });
}

const SIGN_IN = '<html>Sign in</html>';
for (const { name, status, body, error } of [
  { name: 'a 401 whatever its body', status: 401, body: SIGN_IN, error: { kind: 'signed_out' } },
  {
    name: 'an error page',
    status: 502,
    body: SIGN_IN,
    error: { kind: 'internal', detail: `HTTP 502: ${SIGN_IN}` },
  },
  {
    name: 'JSON that is no BcError',
    status: 500,
    body: '{"kind":"teapot"}',
    error: { kind: 'internal', detail: 'HTTP 500: {"kind":"teapot"}' },
  },
  {
    name: 'a sign-in page with a success status',
    status: 200,
    body: SIGN_IN,
    error: { kind: 'internal', detail: 'HTTP 200: undecodable response' },
  },
  {
    name: 'a success body without the envelope',
    status: 200,
    body: '[]',
    error: { kind: 'internal', detail: 'HTTP 200: undecodable response' },
  },
]) {
  test(`the client reports ${name}`, async () => {
    globalThis.fetch = async () => new Response(body, { status });
    expect(await failure(call('list_accounts'))).toEqual(error);
  });
}

test('the client reports a request that never arrived', async () => {
  globalThis.fetch = async () => {
    throw new TypeError('Failed to fetch');
  };
  expect(await failure(call('list_accounts'))).toEqual({
    kind: 'internal',
    detail: 'network error: TypeError: Failed to fetch',
  });
});
