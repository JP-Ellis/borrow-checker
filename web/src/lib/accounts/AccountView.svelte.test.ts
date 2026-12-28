import { flushSync } from 'svelte';
import { afterEach, beforeEach, expect, onTestFinished, test, vi } from 'vitest';
import { page, userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-svelte';
import type {
  AccountNode,
  Amount,
  DecimalString,
  RegisterRequest,
  RegisterRow,
  Reply,
} from '#lib/api/generated/contract.ts';
import { FALLBACK_PERIOD_DEFAULTS } from '#lib/period.ts';
import { provideCatalog } from '#lib/stores/catalog.svelte.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { FilterStore, provideFilter } from '#lib/stores/filter.svelte.ts';
import { provideMetaKeys } from '#lib/stores/meta-keys.svelte.ts';
import { PaletteStore, providePalette } from '#lib/stores/palette.svelte.ts';
import { provideSettings, settingsStore } from '#lib/stores/settings.svelte.ts';
import { provideToasts, ToastStore } from '#lib/stores/toasts.svelte.ts';
import { provideTransactionLink, TransactionLink } from '#lib/stores/transaction-link.ts';
import { COMMODITIES } from '#lib/testing/editing.ts';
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
    rollup_archived: [],
    has_sub_accounts: false,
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

type Page = { rows: readonly RegisterRow[]; includes_archived?: boolean } | { refused: string };

/**
 * `Bank` in the app. The test sends each reply to `register_page` by hand.
 * `saves` answers other commands at once.
 */
async function accountView(search = '', saves: Record<string, Reply<unknown>> = {}) {
  const location = $state({ pathname: '/accounts/Bank', search });
  const props = $state({
    node: NODES[0],
    nodes: NODES,
    include: { on: true },
    scroller: document.body,
  });
  const requests: { request: RegisterRequest; send: (reply: Page) => void }[] = [];
  vi.stubGlobal('fetch', async (url: string, init: RequestInit) => {
    const { promise, resolve } = Promise.withResolvers<Response>();
    const written = saves[url.replace('/rpc/', '')];
    if (written !== undefined) return Response.json(written);
    // The dashboard's own test answers its requests.
    if (!url.endsWith('register_page')) return promise;
    const { request } = JSON.parse(init.body as string);
    requests.push({
      request,
      send: (reply) =>
        resolve(
          'rows' in reply
            ? Response.json({
                value: {
                  includes_archived: false,
                  ...reply,
                  total: reply.rows.length,
                  next_cursor: null,
                  account_ids: request.include_descendants ? ['Bank', 'Savings'] : ['Bank'],
                },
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
      provideCurrencies({ list: COMMODITIES, refresh: () => {} });
      provideCatalog({ snapshot: null, failed: false, refresh: () => {} });
      provideMetaKeys({ list: [], add: () => {}, refresh: () => {} });
      provideWriteEpoch(writes);
      providePalette(new PaletteStore());
      provideToasts(toasts);
      provideSettings(settingsStore(SETTINGS));
      const filter = provideFilter(
        new FilterStore(
          () => location,
          (url) => (location.search = new URL(url, 'http://localhost').search),
          FALLBACK_PERIOD_DEFAULTS,
        ),
      );
      provideTransactionLink(new TransactionLink(filter));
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
    async answer(reply: Page, limit = PAGE_SIZE) {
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

test('a row marks a status other than reconciled, and legs that do not balance', async () => {
  const { register, answer } = await accountView();
  await answer({
    rows: [
      registerRow({ id: 'plain' }),
      registerRow({ id: 'flagged', reconciliation: 'Flagged' }),
      registerRow({ id: 'open', reconciliation: 'Unreconciled', balanced: false }),
    ],
  });
  await expect.element(register).toMatchTextContent('register[3]');
  const marks = [...register.element().querySelectorAll('[data-tx-id]')].map((row) =>
    row.textContent?.match(/⚑|○|⚠ unbalanced/g),
  );
  expect(marks).toEqual([null, ['⚑'], ['○', '⚠ unbalanced']]);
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

test.each([true, false])(
  'the register says whether its rows include archived money: %s',
  async (includes_archived) => {
    const { screen, register, answer } = await accountView();
    await answer({ rows: ROWS, includes_archived });
    await expect.element(screen.getByText('Coles')).toBeVisible();
    const note = register.getByText('// includes archived accounts');
    expect(note.elements()).toHaveLength(includes_archived ? 1 : 0);
  },
);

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
  await expect.element(register.getByTestId('posting-amount').first()).toHaveValue('AUD -2');

  const mode = screen.getByTestId('balance-mode');
  const before = mode.element().textContent;
  (mode.element() as HTMLElement).focus();
  await userEvent.keyboard('{Enter}');
  await expect.element(mode).not.toHaveTextContent(before ?? '');
  await expect.element(aldi).toHaveAttribute('aria-expanded', 'true');
});

/** Saves a new date for `Coles`, which the server warns about, and reloads without the row. */
async function saveOutOfView(search: string) {
  const [coles, ...others] = ROWS;
  if (coles === undefined) throw new Error('no rows');
  const stored = { ...coles.transaction, date: '2026-07-09' };
  const text = 'posted after the account closed';
  const view = await accountView(search, {
    edit_transaction: {
      value: null,
      warnings: [
        { kind: 'posting_after_account_closed', account_id: 'Bank', message: text, amounts: [] },
      ],
    },
    get_transaction: { value: stored, warnings: [] },
  });
  await view.answer({ rows: ROWS });
  await view.screen.getByRole('button', { name: /Coles/ }).click();
  await view.screen.getByPlaceholder('YYYY-MM-DD').fill(stored.date);
  await view.screen.getByRole('button', { name: 'save transaction' }).click();
  await view.answer({ rows: others });
  await vi.waitFor(() =>
    expect(view.toasts.items.map(({ message }) => message)).toContain(
      `Transaction saved with warnings\n${text}`,
    ),
  );
  return view;
}

test('a save that takes its row out of the period says where it went and what it raised', async () => {
  const { toasts, location } = await saveOutOfView('?period=monthly&start=2026-04-01');
  const moved = toasts.items.find(({ action }) => action?.label === 'View');
  expect(moved?.message).toMatch(/^Transaction saved on 2026-07-09 — outside the current view \(/);
  moved?.action?.onActivate();
  expect(location.search).toBe('?period=monthly&start=2026-07-01');
});

test('a save under all time is never out of the period', async () => {
  const { toasts } = await saveOutOfView('');
  expect(toasts.items).toHaveLength(1);
});

test('the warnings of a save come back when View finds no row for it', async () => {
  const { toasts, answer } = await saveOutOfView('?period=monthly&start=2026-04-01');
  const shown = () => toasts.items.filter(({ message }) => message.includes('with warnings'));
  const [warned] = shown();
  if (warned === undefined) throw new Error('no toast');
  toasts.dismiss(warned.id);
  warned.action?.onActivate();
  await answer({ rows: [] });
  await vi.waitFor(() => expect(shown()).toHaveLength(1));
  expect(shown()[0]).toMatchObject({ message: warned.message, action: undefined });
});

test('Enter starts one transaction in the account, but not from a link', async () => {
  const { screen, answer } = await accountView();
  await answer({ rows: ROWS });
  const draft = screen.getByTestId('register-draft');
  const link = document.createElement('a');
  link.href = '#';
  link.onclick = (event) => event.preventDefault();
  document.body.append(link);
  onTestFinished(() => link.remove());

  link.focus();
  await userEvent.keyboard('{Enter}');
  await expect.element(draft).not.toBeInTheDocument();
  link.blur();
  await userEvent.keyboard('{Enter}');
  await expect.element(draft.getByTestId('posting-amount').nth(0)).toHaveFocus();
  await expect.element(draft.getByTestId('account-input').nth(0)).toHaveValue('Bank');

  await userEvent.keyboard('12');
  await screen.getByTestId('add-tx').click();
  await expect.element(draft.getByTestId('account-input').nth(0)).toHaveFocus();
  await expect.element(draft.getByTestId('posting-amount').nth(0)).toHaveValue('12');
});
