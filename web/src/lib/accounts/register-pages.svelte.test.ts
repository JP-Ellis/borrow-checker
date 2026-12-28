import { flushSync } from 'svelte';
import { afterEach, expect, test } from 'vitest';
import { ApiError, type RegisterPage, type RegisterRequest } from '#lib/api/generated/contract.ts';
import { registerRow } from '#lib/testing/register.ts';
import { type RegisterPages, registerPages } from './register-pages.svelte.ts';

interface Request extends RegisterRequest {
  /** Sends a page of rows with these ids, and waits until the register has seen it. */
  resolve(ids: readonly string[], page?: { total?: number; more?: boolean }): Promise<void>;
  reject(): Promise<void>;
}

let stop: (() => void) | undefined;
afterEach(() => stop?.());

/** A register whose replies the test sends by hand, in any order. */
function register() {
  const requests: Request[] = [];
  const asked = $state({ query: '', epoch: 0 });
  let it!: RegisterPages;
  stop = $effect.root(() => {
    it = registerPages(
      () => ({
        filter: { query: asked.query, date_from: null, date_until: null },
        account_id: 'bank',
        include_descendants: true,
      }),
      () => asked.epoch,
      (request) => {
        const { promise, resolve, reject } = Promise.withResolvers<RegisterPage>();
        requests.push({
          ...request,
          resolve: (ids, { total = ids.length, more = false } = {}) => {
            const id = ids.at(-1) ?? '';
            resolve({
              rows: ids.map((each) => registerRow({ id: each })),
              total,
              next_cursor: more ? { date: '2026-04-30', id } : null,
              account_ids: ['bank'],
              includes_archived: false,
            });
            return delivered();
          },
          reject: () => {
            reject(BOOM);
            return delivered();
          },
        });
        return promise;
      },
    );
  });
  flushSync();
  const change = (next: Partial<typeof asked>) => {
    Object.assign(asked, next);
    flushSync();
  };
  const ids = () => it.rows.map((row) => row.transaction.id);
  return { requests, it, change, ids };
}

/** A new task starts only once every queued promise callback has run. */
function delivered(): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve));
}

const BOOM = new ApiError({ kind: 'internal', detail: 'boom' });
const many = (count: number) => Array.from({ length: count }, (_, i) => `r${i}`);

test('the next page joins the rows, and a reload covers all of them', async () => {
  const { requests, it, change, ids } = register();
  expect(requests[0]).toMatchObject({ limit: 100, cursor: null });
  await requests[0]?.resolve(many(100), { total: 101, more: true });
  expect(it).toMatchObject({ total: 101, more: true, busy: false });

  it.extend('scroll');
  // The scroll handler asks again before the reply.
  it.extend('scroll');
  expect(it.busy).toBe(true);
  expect(requests).toHaveLength(2);
  expect(requests[1]).toMatchObject({ limit: 100, cursor: { id: 'r99' } });
  await requests[1]?.resolve(['last'], { total: 101 });
  expect(ids()).toEqual([...many(100), 'last']);
  expect(it).toMatchObject({ more: false, busy: false });

  // Everything is loaded, so there is nothing to ask for.
  it.extend('button');
  expect(requests).toHaveLength(2);

  change({ epoch: 1 });
  expect(requests[2]).toMatchObject({ limit: 101, cursor: null });
  expect(it).toMatchObject({ current: true, busy: true });
});

test('a page that arrives during a reload is dropped', async () => {
  const { requests, it, change, ids } = register();
  await requests[0]?.resolve(['a'], { total: 2, more: true });
  it.extend('scroll');
  change({ query: 'coles' });

  await requests[1]?.resolve(['b']);
  expect(ids()).toEqual(['a']);
  expect(it.busy).toBe(true);

  await requests[2]?.resolve(['c']);
  expect(ids()).toEqual(['c']);
  expect(it.busy).toBe(false);
});

test('a page that arrives after a reload is dropped', async () => {
  const { requests, it, change, ids } = register();
  await requests[0]?.resolve(['a'], { total: 2, more: true });
  it.extend('scroll');
  change({ epoch: 1 });

  await requests[2]?.resolve(['a', 'new'], { total: 3, more: true });
  await requests[1]?.resolve(['b']);
  expect(ids()).toEqual(['a', 'new']);
  expect(it.busy).toBe(false);
});

test('a transaction that moved into the next page shows there once', async () => {
  const { requests, it, ids } = register();
  await requests[0]?.resolve(['a', 'moved', 'b'], { total: 4, more: true });
  it.extend('scroll');
  await requests[1]?.resolve(['moved', 'c'], { total: 4 });
  expect(ids()).toEqual(['a', 'b', 'moved', 'c']);
});

test('only the button repeats a page that failed', async () => {
  const { requests, it, ids } = register();
  await requests[0]?.resolve(['a'], { total: 2, more: true });
  it.extend('scroll');
  await requests[1]?.reject();
  expect(it).toMatchObject({ error: BOOM, busy: false, current: true });

  it.extend('scroll');
  expect(requests).toHaveLength(2);

  it.extend('button');
  expect(it).toMatchObject({ error: undefined, busy: true });
  await requests[2]?.resolve(['b'], { total: 2 });
  expect(ids()).toEqual(['a', 'b']);
});

test('rows of the previous scope are not current, and a retry asks for the new one', async () => {
  const { requests, it, change, ids } = register();
  await requests[0]?.resolve(['a'], { total: 2, more: true });
  change({ query: 'account:' });
  expect(it).toMatchObject({ current: false, busy: true, scope: { filter: { query: '' } } });

  await requests[1]?.reject();
  expect(ids()).toEqual(['a']);
  expect(it).toMatchObject({ current: false, busy: false, error: BOOM });

  it.extend('button');
  flushSync();
  expect(requests[2]).toMatchObject({ filter: { query: 'account:' }, cursor: null });
  await requests[2]?.resolve(['b']);
  expect(ids()).toEqual(['b']);
  expect(it).toMatchObject({ current: true, error: undefined });
});
