import { flushSync } from 'svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { page, userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-svelte';
import type {
  AccountNode,
  Amount,
  DecimalString,
  RegisterRequest,
  RegisterRow,
} from '#lib/api/generated/contract.ts';
import { FALLBACK_PERIOD_DEFAULTS } from '#lib/period.ts';
import { provideCatalog } from '#lib/stores/catalog.svelte.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { FilterStore, provideFilter } from '#lib/stores/filter.svelte.ts';
import { PaletteStore, providePalette } from '#lib/stores/palette.svelte.ts';
import { provideSettings, settingsStore } from '#lib/stores/settings.svelte.ts';
import { provideToasts, ToastStore } from '#lib/stores/toasts.svelte.ts';
import Harness from '#lib/testing/Harness.svelte';
import { leg, payee, registerRow } from '#lib/testing/register.ts';
import { SETTINGS } from '#lib/testing/settings.ts';
import { provideWriteEpoch, WriteEpoch } from '#lib/write-epoch.svelte.ts';
import AccountView from './AccountView.svelte';
import { PAGE_SIZE } from './register-pages.svelte.ts';

beforeEach(async () => {
  localStorage.clear();
  // Wide enough for every column.
  await page.viewport(1280, 800);
});
afterEach(() => vi.unstubAllGlobals());

const aud = (value: string): Amount => ({ value: value as DecimalString, currency_code: 'AUD' });

function account(id: string, parent_id: string | null): AccountNode {
  return {
    id,
    name: id,
    parent_id,
    account_type: 'Asset',
    mask: null,
    balance: aud('0'),
    rollup: [aud('0')],
    has_postings: true,
    tags: [],
    opened_on: null,
    closed_on: null,
  };
}

const NODES = [account('Bank', null), account('Savings', 'Bank')];

function row(id: string, text: string, amount: string, after: string): RegisterRow {
  return registerRow(
    { id, metadata: payee(text), postings: [leg('Bank', amount), leg('Expenses', '1')] },
    { headline: [aud(amount)], balance_after: aud(after) },
  );
}

const ROWS = [
  row('a', 'Coles', '-1', '10'),
  row('b', 'Aldi', '-2', '11'),
  row('c', 'Salary', '14', '13'),
];

type Reply = { rows: readonly RegisterRow[] } | { refused: string };

/** `Bank` in the app. The test sends each reply to `register_page` by hand. */
async function accountView(search = '') {
  const location = $state({ pathname: '/accounts/Bank', search });
  const props = $state({
    node: NODES[0],
    nodes: NODES,
    include: { on: true },
    scroller: document.body,
  });
  const requests: { request: RegisterRequest; send: (reply: Reply) => void }[] = [];
  vi.stubGlobal('fetch', async (url: string, init: RequestInit) => {
    const { promise, resolve } = Promise.withResolvers<Response>();
    // The dashboard's own test answers its requests.
    if (!url.endsWith('register_page')) return promise;
    requests.push({
      request: JSON.parse(init.body as string).request,
      send: (reply) =>
        resolve(
          'rows' in reply
            ? Response.json({
                value: { ...reply, total: reply.rows.length, next_cursor: null },
                warnings: [],
              })
            : Response.json(
                {
                  kind: 'query',
                  detail: { start: 0, end: 4, message: reply.refused, suggestion: null },
                },
                { status: 400 },
              ),
        ),
    });
    return promise;
  });
  const writes = new WriteEpoch();
  const toasts = new ToastStore();
  const screen = await render(Harness, {
    provide: () => {
      provideCurrencies({ list: [], refresh: () => {} });
      provideCatalog({ snapshot: null, failed: false, refresh: () => {} });
      provideWriteEpoch(writes);
      providePalette(new PaletteStore());
      provideToasts(toasts);
      provideSettings(settingsStore(SETTINGS));
      provideFilter(
        new FilterStore(
          () => location,
          (url) => (location.search = new URL(url, 'http://localhost').search),
          FALLBACK_PERIOD_DEFAULTS,
        ),
      );
    },
    component: AccountView,
    with: props,
  });
  const register = screen.getByRole('region', { name: 'transaction register' });
  return {
    screen,
    location,
    props,
    writes,
    toasts,
    register,
    /** Answers every request for `limit` rows, once there is one. */
    async answer(reply: Reply, limit = PAGE_SIZE) {
      flushSync();
      const asked = () => requests.filter(({ request }) => request.limit === limit);
      await vi.waitFor(() => expect(asked()).not.toHaveLength(0));
      const answered = asked();
      for (const { send } of answered) send(reply);
      requests.splice(0, requests.length, ...requests.filter((each) => !answered.includes(each)));
      return answered.at(-1)?.request;
    },
  };
}

test('a write changes the figures of a row together, and keeps the row itself', async () => {
  const { screen, writes, answer } = await accountView();
  await answer({ rows: ROWS });
  const coles = screen.getByRole('button', { name: /Coles/ });
  await expect.element(coles).toBeVisible();
  const element = coles.element();
  const figures = () => element.textContent?.match(/Coles|Woolworths|\$[\d.]+/g)?.join(' ');
  const seen = [figures()];
  const observer = new MutationObserver(() => seen.push(figures()));
  observer.observe(element, { subtree: true, childList: true, characterData: true });

  writes.bump();
  await answer({ rows: [...ROWS.slice(1), row('a', 'Woolworths', '-5', '6')] });
  await expect.element(screen.getByRole('button', { name: /Woolworths/ })).toBeVisible();
  observer.disconnect();

  expect([...new Set(seen)]).toEqual(['Coles $1.00 $10.00', 'Woolworths $5.00 $6.00']);
  expect(element.isConnected).toBe(true);
});

test('a refused filter is reported over the rows of the last one', async () => {
  const { screen, location, toasts, register, answer } = await accountView();
  await answer({ rows: ROWS });
  await expect.element(register).toMatchTextContent('register[3]');

  location.search = '?q=date%3A';
  await answer({ refused: 'expected a date' });

  await expect
    .element(screen.getByRole('alert'))
    .toMatchTextContent(/expected a date.*view before this one/s);
  await expect.element(register).toMatchTextContent('register[—]');
  await expect.element(screen.getByRole('button', { name: /Coles/ })).toBeVisible();
  expect(toasts.items.map((toast) => toast.kind)).toEqual(['error']);
});

test('the categories wait for the rows they belong to', async () => {
  const { screen, props, answer } = await accountView();
  const transfer = registerRow({ id: 't', postings: [leg('Bank', '-9'), leg('Savings', '9')] });
  await answer({ rows: [transfer] });
  const category = screen.getByRole('button', { expanded: false }).getByTitle(/./);
  await expect.element(category).toHaveTextContent('—');

  props.include.on = false;
  flushSync();
  await expect.element(category).toHaveTextContent('—');

  await answer({ rows: [transfer] });
  await expect.element(category).toHaveTextContent('Savings');
});

test('jump to latest says when nothing matches', async () => {
  const { screen, toasts, answer } = await accountView('?period=monthly&start=2026-04-01');
  await answer({ rows: [] });
  await screen.getByRole('button', { name: /latest/ }).click();
  const request = await answer({ rows: [] }, 1);
  expect(request).toMatchObject({ filter: { date_from: null, date_until: null } });
  await vi.waitFor(() =>
    expect(toasts.items.map((toast) => toast.message)).toEqual(['No matching transactions']),
  );
});

test.each([
  ['the first row, from no cursor', '{ArrowDown}', 'a'],
  ['the next row', 'jj', 'b'],
  ['the last row, and no further', 'jjjjj', 'c'],
  ['the row above', 'jjk', 'a'],
  ['the first row, and no further', 'jkk{ArrowUp}', 'a'],
])('the keys reach %s', async (_, keys, id) => {
  const { screen, register, answer } = await accountView();
  await answer({ rows: ROWS });
  await expect.element(screen.getByText('Coles')).toBeVisible();
  (register.element() as HTMLElement).focus();
  await userEvent.keyboard(`${keys}{Enter}`);

  await expect
    .element(screen.getByRole('button', { expanded: true }))
    .toHaveAttribute('data-tx-id', id);
  await userEvent.keyboard('{Escape}');
  await expect.element(screen.getByRole('button', { expanded: true })).not.toBeInTheDocument();
});

test('Enter opens the row with focus, and leaves the cursor row alone on a button', async () => {
  const { screen, register, answer } = await accountView();
  await answer({ rows: ROWS });
  const aldi = screen.getByRole('button', { name: /Aldi/ });
  await expect.element(aldi).toBeVisible();
  (aldi.element() as HTMLElement).focus();
  await userEvent.keyboard('{Enter}');
  await expect.element(aldi).toHaveAttribute('aria-expanded', 'true');
  await expect
    .element(register.getByRole('list', { name: 'postings' }))
    .toMatchTextContent('Bank −A$2.00');

  const mode = screen.getByTestId('balance-mode');
  const before = mode.element().textContent;
  (mode.element() as HTMLElement).focus();
  await userEvent.keyboard('{Enter}');
  await expect.element(mode).not.toHaveTextContent(before ?? '');
  await expect.element(aldi).toHaveAttribute('aria-expanded', 'true');
});
