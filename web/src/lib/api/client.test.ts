/** The generated client against replies no server of ours sends. */
import { afterEach, expect, test, vi } from 'vitest';
import { ApiError, type BcError, call } from '#lib/api/generated/contract.ts';

afterEach(() => {
  vi.unstubAllGlobals();
});

const SIGN_IN = '<html>Sign in</html>';

test.each<{ name: string; status: number; body: string; error: BcError }>([
  { name: 'a 401 with no body', status: 401, body: '', error: { kind: 'signed_out' } },
  { name: 'a 401 with a page', status: 401, body: SIGN_IN, error: { kind: 'signed_out' } },
  {
    name: 'a 401 with a BcError',
    status: 401,
    body: '{"kind":"internal","detail":"boom"}',
    error: { kind: 'signed_out' },
  },
  {
    name: 'a refusal',
    status: 409,
    body: '{"kind":"conflict","detail":"transaction tx-1 changed"}',
    error: { kind: 'conflict', detail: 'transaction tx-1 changed' },
  },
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
])('the client reports $name', async ({ status, body, error }) => {
  vi.stubGlobal('fetch', async () => new Response(body, { status }));
  const failure = await call('list_accounts').catch((cause: unknown) => cause);
  expect(failure).toBeInstanceOf(ApiError);
  expect((failure as ApiError).error).toEqual(error);
});

test('the client reports a request that never arrived', async () => {
  vi.stubGlobal('fetch', async () => {
    throw new TypeError('Failed to fetch');
  });
  await expect(call('list_accounts')).rejects.toMatchObject({
    error: { kind: 'internal', detail: 'network error: TypeError: Failed to fetch' },
  });
});
