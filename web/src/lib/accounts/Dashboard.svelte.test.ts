import '../../app.scss';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { page } from 'vitest/browser';
import { render } from 'vitest-browser-svelte';
import {
  type AccountNode,
  type AccountStats,
  type CommandName,
  call,
} from '#lib/api/generated/contract.ts';
import { FALLBACK_PERIOD_DEFAULTS } from '#lib/period.ts';
import { type Resource, resource } from '#lib/resource.svelte.ts';
import { provideCatalog } from '#lib/stores/catalog.svelte.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { FilterStore, provideFilter } from '#lib/stores/filter.svelte.ts';
import { provideToasts, ToastStore } from '#lib/stores/toasts.svelte.ts';
import { amount, assetNode, detailOf, statsOf } from '#lib/testing/accounts.ts';
import Harness from '#lib/testing/Harness.svelte';
import { provideWriteEpoch, WriteEpoch } from '#lib/write-epoch.svelte.ts';
import Dashboard from './Dashboard.svelte';
import { IncludeDescendants } from './preferences.svelte.ts';
import { type StatsKey, statsArgs } from './register-query.ts';

beforeEach(async () => {
  localStorage.clear();
  await page.viewport(1280, 800);
});
afterEach(() => vi.unstubAllGlobals());

const BANK = assetNode('Bank', {
  balance: amount('1', 'USD'),
  rollup: [amount('1'), amount('1', 'USD')],
  has_sub_accounts: true,
});
const SAVINGS = assetNode('Savings', { parent_id: 'bank', rollup: [amount('1')] });

type Body = [body: unknown, status?: number];
const success = (value: unknown): Body => [{ value, warnings: [] }];

/** The dashboard of `Bank`, all of whose requests are answered until `hold` runs. */
async function dashboard(search = '') {
  const location = $state({ pathname: '/accounts/bank', search });
  const shown = $state<{ node: AccountNode }>({ node: BANK });
  const replies: Partial<Record<CommandName, Body>> = {
    get_account_stats: success(statsOf('10')),
    get_account_sparkline: success([
      { label: 'jan', inflow: amount('5'), outflow: amount('2') },
      { label: 'feb', inflow: amount('0'), outflow: amount('0') },
    ]),
    get_account_detail: success(detailOf(BANK)),
  };
  const requests: { command: string; args: Record<string, unknown> }[] = [];
  let held = false;
  vi.stubGlobal('fetch', async (url: string, init: RequestInit) => {
    const command = url.replace('/rpc/', '') as CommandName;
    requests.push({ command, args: JSON.parse(init.body as string) });
    if (held) return new Promise<Response>(() => {});
    const [body, status = 200] = replies[command] ?? [{ kind: 'internal', detail: command }, 500];
    return Response.json(body, { status });
  });

  const writes = new WriteEpoch();
  const include = new IncludeDescendants();
  let figures: Resource<StatsKey, AccountStats>;
  const screen = await render(Harness, {
    provide: () => {
      provideCurrencies({ list: [], refresh: () => {} });
      provideCatalog({ snapshot: null, failed: false, refresh: () => {} });
      provideToasts(new ToastStore());
      provideWriteEpoch(writes);
      const filter = provideFilter(
        new FilterStore(
          () => location,
          () => {},
          FALLBACK_PERIOD_DEFAULTS,
        ),
      );
      figures = resource(
        (): StatsKey => ({
          args: statsArgs(filter.filter.query ?? '', filter.window, shown.node, include.on),
          writes: writes.value,
        }),
        async ({ args }) => (await call('get_account_stats', args)).value,
      );
    },
    component: Dashboard,
    with: {
      get node() {
        return shown.node;
      },
      include,
      get stats() {
        return figures;
      },
    },
  });
  return {
    screen,
    root: screen.getByLabelText('account dashboard'),
    balance: screen.getByTestId('dashboard-balance'),
    location,
    shown,
    writes,
    include,
    replies,
    hold: () => (held = true),
    /** The arguments of the last request for `command`. */
    asked: (command: CommandName) => requests.findLast((r) => r.command === command)?.args,
  };
}

type Subject = Awaited<ReturnType<typeof dashboard>>;

test.each<[string, (subject: Subject) => void, string]>([
  ['the account', ({ shown }) => (shown.node = SAVINGS), '—'],
  [
    'the window',
    ({ location }) => (location.search = '?period=monthly&start=2026-06-01'),
    '+A$10.00',
  ],
  ['the filter', ({ location }) => (location.search = '?q=tag%3Ame'), '+A$10.00'],
  ['the roll-up', ({ include }) => (include.on = false), '+A$10.00'],
  ['the ledger', ({ writes }) => writes.bump(), '+A$10.00'],
])('old figures are busy as soon as %s changes', async (_, change, balance) => {
  const subject = await dashboard();
  await expect.element(subject.root).toHaveAttribute('aria-busy', 'false');
  await expect.element(subject.balance).toHaveTextContent('+A$10.00');

  subject.hold();
  change(subject);

  await expect.element(subject.root).toHaveAttribute('aria-busy', 'true');
  await expect.element(subject.balance).toHaveTextContent(balance);
});

test('another account shows neither the figures, the chart nor the actions of the last', async () => {
  const { screen, shown, hold } = await dashboard();
  await expect.element(screen.getByText('jan')).toBeVisible();
  await expect.element(screen.getByRole('button', { name: 'close…' })).toBeVisible();

  hold();
  shown.node = SAVINGS;

  await expect.element(screen.getByText('Savings')).toBeVisible();
  await expect.element(screen.getByText('jan')).not.toBeInTheDocument();
  await expect.element(screen.getByRole('button', { name: 'close…' })).not.toBeInTheDocument();
  await expect
    .element(screen.getByTestId('dashboard-tx-count'))
    .toHaveTextContent('transactions — all time');
});

test.each([
  ['all time', '', [null, null], null, 'all time'],
  ['a month', '?period=monthly&start=2026-06-01', ['2026-06-01', '2026-07-01'], null, 'June 2026'],
  [
    'the dates of the query',
    '?q=date%3A%3E%3D2026-03-10+coles&period=monthly&start=2026-06-01',
    ['2026-03-10', null],
    'coles',
    'filter dates',
  ],
])('the figures cover %s', async (_, search, [date_from, date_until], query, label) => {
  const { screen, asked } = await dashboard(search);
  await expect
    .element(screen.getByTestId('dashboard-tx-count'))
    .toHaveTextContent(`transactions 4 ${label}`);
  expect(asked('get_account_stats')).toEqual({
    account_id: 'bank',
    commodity: 'AUD',
    include_descendants: true,
    date_from,
    date_until,
    filter: query === null ? null : { query, date_from: null, date_until: null },
  });
});

test('the sub-accounts box asks for the account alone and saves its state', async () => {
  const { screen, asked } = await dashboard();
  const box = screen.getByLabelText('include sub-accounts');
  await expect.element(box).toBeChecked();

  await box.click();

  await expect
    .poll(() => asked('get_account_sparkline'))
    .toMatchObject({ commodity: 'USD', include_descendants: false });
  expect(asked('get_account_stats')).toMatchObject({
    commodity: 'USD',
    include_descendants: false,
  });
  expect(new IncludeDescendants().on).toBe(false);
  await box.click();
  expect(new IncludeDescendants().on).toBe(true);
});

test.each([
  [false, false],
  [true, false],
  [false, true],
])('with archived money in the figures %s and in the chart %s', async (figures, bucket) => {
  const { screen, root, replies, writes } = await dashboard();
  replies.get_account_stats = success({ ...statsOf('10'), includes_archived: figures });
  replies.get_account_sparkline = success([
    { label: 'jan', inflow: amount('5'), outflow: amount('2'), includes_archived: bucket },
    { label: 'feb', inflow: amount('0'), outflow: amount('0'), includes_archived: false },
  ]);
  writes.bump();
  await expect.element(root).toHaveAttribute('aria-busy', 'false');

  const shown = (text: string | RegExp) => screen.getByText(text).elements().length === 1;
  await expect.poll(() => shown('// includes archived accounts')).toBe(figures);
  await expect.poll(() => shown(/^Cash Flow .*, includes archived\)$/)).toBe(bucket);
});

test('a refused filter replaces the figures and the chart', async () => {
  const { screen, balance, replies, location } = await dashboard();
  await expect.element(balance).toHaveTextContent('+A$10.00');

  const refusal: Body = [
    { kind: 'query', detail: [{ start: 0, end: 4, message: 'unknown tag' }] },
    422,
  ];
  replies.get_account_stats = refusal;
  replies.get_account_sparkline = refusal;
  location.search = '?q=tag%3Ame';

  const alerts = screen.getByRole('alert');
  await expect.element(alerts.nth(1)).toBeVisible();
  for (const alert of alerts.elements()) {
    expect(alert).toHaveTextContent('The filter didn’t run: unknown tag (at “tag:”).');
  }
  await expect.element(balance).toHaveTextContent('—');
  await expect.element(screen.getByText('jan')).not.toBeInTheDocument();
});
