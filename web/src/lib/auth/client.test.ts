/** The `/auth/` client against the replies of the server's routes. */
import { afterEach, expect, test, vi } from 'vitest';
import { onSignedOut } from '#lib/api/generated/contract.ts';
import { deviceRequest, listTokens, revokeToken } from './client.ts';

afterEach(() => {
  vi.unstubAllGlobals();
});

/** A server that answers every request with `status` and `body`. */
function answering(status: number, body: string | null) {
  const fetched = vi.fn(
    async (_path: string, _init: RequestInit) => new Response(body, { status }),
  );
  vi.stubGlobal('fetch', fetched);
  return fetched;
}

test('a 401 throws signed_out and runs the listeners once', async () => {
  answering(401, '');
  const listener = vi.fn();
  const stop = onSignedOut(listener);

  await expect(listTokens()).rejects.toMatchObject({ error: { kind: 'signed_out' } });
  expect(listener).toHaveBeenCalledTimes(1);

  stop();
  await expect(listTokens()).rejects.toThrow();
  expect(listener).toHaveBeenCalledTimes(1);
});

test('a 204 resolves', async () => {
  answering(204, null);
  await expect(revokeToken('t1')).resolves.toBeUndefined();
});

test('a refusal throws the error the server wrote', async () => {
  answering(404, '{"kind":"not_found","detail":"you have no token with this ID"}');
  await expect(revokeToken('t1')).rejects.toMatchObject({
    error: { kind: 'not_found', detail: 'you have no token with this ID' },
  });
});

test('a code is percent-encoded in the path', async () => {
  const fetched = answering(200, '{"host":"laptop","address":"192.0.2.5"}');
  await deviceRequest('a/b?#');
  expect(fetched.mock.calls[0]?.[0]).toBe('/auth/device/a%2Fb%3F%23');
});
