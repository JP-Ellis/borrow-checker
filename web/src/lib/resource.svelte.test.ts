import { flushSync } from 'svelte';
import { afterEach, expect, test } from 'vitest';
import { ApiError } from '#lib/api/generated/contract.ts';
import { type Resource, resource } from '#lib/resource.svelte.ts';
import { WriteEpoch } from '#lib/write-epoch.svelte.ts';

interface Request<K> {
  key: K;
  /** Sends the reply and waits until the resource has seen it. */
  resolve(value: string): Promise<void>;
  reject(cause: unknown): Promise<void>;
}

let stop: (() => void) | undefined;
afterEach(() => stop?.());

/** A resource whose replies the test sends by hand, in any order. */
function manual<K>(key: () => K | undefined): { requests: Request<K>[]; it: Resource<K, string> } {
  const requests: Request<K>[] = [];
  let it!: Resource<K, string>;
  stop = $effect.root(() => {
    it = resource(key, (requested: K) => {
      const { promise, resolve, reject } = Promise.withResolvers<string>();
      requests.push({
        key: requested,
        resolve: (value) => {
          resolve(value);
          return delivered();
        },
        reject: (cause) => {
          reject(cause);
          return delivered();
        },
      });
      return promise;
    });
  });
  flushSync();
  return { requests, it };
}

/** A new task starts only once every queued promise callback has run. */
function delivered(): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve));
}

const BOOM = new ApiError({ kind: 'internal', detail: 'boom' });

test('a slow reply for the previous key is dropped', async () => {
  let account = $state('a');
  const { requests, it } = manual(() => ({ account }));
  account = 'b';
  flushSync();

  await requests[1]?.resolve('figures for b');
  await requests[0]?.resolve('figures for a');

  expect(it).toMatchObject({ value: 'figures for b', valueKey: { account: 'b' }, busy: false });
});

test('a new key is busy at once, over the value of the old one', async () => {
  let account = $state('a');
  const { requests, it } = manual(() => ({ account }));
  await requests[0]?.resolve('figures for a');
  expect(it.busy).toBe(false);

  account = 'b';
  // No flush: a render in the same pass already sees it.
  expect(it).toMatchObject({ value: 'figures for a', valueKey: { account: 'a' }, busy: true });

  flushSync();
  await requests[1]?.reject(BOOM);
  expect(it).toMatchObject({ value: 'figures for a', valueKey: { account: 'a' }, busy: false });
  expect(it.error).toBe(BOOM);
});

test('a failure belongs to its key alone', async () => {
  let account = $state('a');
  const { requests, it } = manual(() => ({ account }));
  await requests[0]?.reject(BOOM);
  expect(it.error).toBe(BOOM);

  account = 'b';
  // No flush: the failure goes in the same render as the change.
  expect(it).toMatchObject({ error: undefined, busy: true });
  flushSync();
  expect(it).toMatchObject({ error: undefined, busy: true });

  account = 'a';
  expect(it).toMatchObject({ error: undefined, busy: true });
  flushSync();
  expect(it).toMatchObject({ error: undefined, busy: true });
});

test('a failed refetch keeps the value, and a success clears the error', async () => {
  const { requests, it } = manual(() => 'a');
  await requests[0]?.resolve('first');

  it.refetch();
  expect(it.busy).toBe(true);
  flushSync();
  await requests[1]?.reject(BOOM);
  expect(it).toMatchObject({ value: 'first', busy: false });
  expect(it.error).toBe(BOOM);

  it.refetch();
  flushSync();
  expect(it.error).toBe(BOOM);
  await requests[2]?.resolve('third');
  expect(it).toMatchObject({ value: 'third', error: undefined, busy: false });
});

test('a key that becomes undefined clears the value and drops the reply', async () => {
  let account = $state<string | undefined>('a');
  const { requests, it } = manual(() => account);
  await requests[0]?.resolve('first');
  it.refetch();
  flushSync();

  account = undefined;
  flushSync();
  await requests[1]?.resolve('late');

  expect(it).toMatchObject({ value: undefined, valueKey: undefined, busy: false });
  expect(requests).toHaveLength(2);

  account = 'a';
  expect(it).toMatchObject({ value: undefined, busy: true });
});

test('a write elsewhere reloads, and an equal key does not', () => {
  const epoch = new WriteEpoch();
  let account = $state.raw({ id: 'a' });
  const { requests } = manual(() => ({ account, epoch: epoch.value }));

  account = { id: 'a' };
  flushSync();
  expect(requests).toHaveLength(1);

  epoch.bump();
  flushSync();
  expect(requests.map((request) => request.key.epoch)).toEqual([0, 1]);
});

test('a failure that is no ApiError is reported as internal', async () => {
  const { requests, it } = manual(() => 'a');
  await requests[0]?.reject(new TypeError('no such field'));
  expect(it.error?.error).toEqual({ kind: 'internal', detail: 'TypeError: no such field' });
});
