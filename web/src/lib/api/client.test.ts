/** The generated client against replies no server of ours sends. */
import { afterEach, expect, test, vi } from 'vitest';
import { ApiError, type BcError, call, upload } from '#lib/api/generated/contract.ts';

afterEach(() => {
  vi.unstubAllGlobals();
});

const SIGN_IN = '<html>Sign in</html>';

test.each<{
  name: string;
  status: number;
  body: string;
  error: BcError;
  /** Left out where the server or a proxy says that the command did not run. */
  mayHaveRun?: true;
}>([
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
    mayHaveRun: true,
  },
  {
    name: 'JSON that is no BcError',
    status: 500,
    body: '{"kind":"teapot"}',
    error: { kind: 'internal', detail: 'HTTP 500: {"kind":"teapot"}' },
    mayHaveRun: true,
  },
  {
    name: 'a sign-in page with a success status',
    status: 200,
    body: SIGN_IN,
    error: { kind: 'internal', detail: 'HTTP 200: undecodable response' },
    mayHaveRun: true,
  },
  {
    name: 'a success body without the envelope',
    status: 200,
    body: '[]',
    error: { kind: 'internal', detail: 'HTTP 200: undecodable response' },
    mayHaveRun: true,
  },
  {
    name: 'a request that a proxy turned away',
    status: 413,
    body: 'too large',
    error: { kind: 'internal', detail: 'HTTP 413: too large' },
  },
])('the client reports $name', async ({ status, body, error, mayHaveRun = false }) => {
  vi.stubGlobal('fetch', async () => new Response(body, { status }));
  const failure = await call('list_accounts').catch((cause: unknown) => cause);
  expect(failure).toBeInstanceOf(ApiError);
  expect(failure).toMatchObject({ error, mayHaveRun });
});

test('the client reports a request that never arrived', async () => {
  vi.stubGlobal('fetch', async () => {
    throw new TypeError('Failed to fetch');
  });
  await expect(call('list_accounts')).rejects.toMatchObject({
    error: { kind: 'internal', detail: 'network error: TypeError: Failed to fetch' },
    mayHaveRun: true,
  });
});

test('an upload names its profile and file in the path', async () => {
  const reply = { value: { file_name: 'a/b?#.csv', already_present: false }, warnings: [] };
  const fetched = vi.fn(async () => new Response(JSON.stringify(reply)));
  vi.stubGlobal('fetch', fetched);
  const file = new File(['Date,Amount'], 'a/b?#.csv');

  await expect(upload('everyday été', file)).resolves.toEqual(reply);
  expect(fetched).toHaveBeenCalledWith('/uploads/everyday%20%C3%A9t%C3%A9/a%2Fb%3F%23.csv', {
    method: 'PUT',
    body: file,
  });
});
