import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { page } from 'vitest/browser';
import { render } from 'vitest-browser-svelte';
import type {
  BudgetOverview,
  BudgetRevisionView,
  NativePeriodRow,
} from '#lib/api/generated/contract.ts';
import { FALLBACK_PERIOD_DEFAULTS } from '#lib/period.ts';
import { FilterStore, provideFilter } from '#lib/stores/filter.svelte.ts';
import { NewTransactionStore, provideNewTransaction } from '#lib/stores/new-transaction.svelte.ts';
import { provideSettings, settingsStore } from '#lib/stores/settings.svelte.ts';
import { amount } from '#lib/testing/accounts.ts';
import {
  accountNode,
  budgetOverviewOf,
  budgetRevision,
  budgetSummary,
  decimal,
  nativePeriod,
  spentNode,
} from '#lib/testing/budget.ts';
import { provideEditing } from '#lib/testing/editing.ts';
import Harness from '#lib/testing/Harness.svelte';
import { SETTINGS } from '#lib/testing/settings.ts';
import type { WriteEpoch } from '#lib/write-epoch.svelte.ts';
import Page from './+page.svelte';

beforeEach(async () => {
  vi.useFakeTimers({ toFake: ['Date'], now: new Date(2026, 5, 15) });
  await page.viewport(1280, 800);
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

const groceries = (spent: string) =>
  budgetOverviewOf(
    [
      accountNode(
        'Expenses',
        [
          spentNode('Groceries', spent, '400', {
            ratio: decimal('0.5'),
            verdict: 'warn',
            has_mixed_period: true,
            native_period_label: 'weekly',
          }),
        ],
        { worst_descendant: 'warn' },
      ),
    ],
    { summary: budgetSummary({ warn: 1 }) },
  );

type Args = Record<string, unknown>;

/** The page in June 2026. `replies` holds what each command answers; none never does. */
async function budgetPage(search = '') {
  const location = $state({ pathname: '/budget', search });
  const replies: {
    get_budget_overview?: BudgetOverview | Response;
    get_native_periods?: NativePeriodRow[];
    list_budget_revisions?: BudgetRevisionView[] | Response;
  } = { get_budget_overview: groceries('100') };
  const asked: { command: string; args: Args }[] = [];
  vi.stubGlobal('fetch', async (url: string, init: RequestInit) => {
    const command = url.replace('/rpc/', '') as keyof typeof replies;
    asked.push({ command, args: JSON.parse(init.body as string) as Args });
    const value = replies[command];
    if (value === undefined) return new Promise(() => {});
    return value instanceof Response
      ? value.clone()
      : Response.json({ value: JSON.parse(JSON.stringify(value)), warnings: [] });
  });
  let writes!: WriteEpoch;
  const screen = await render(Harness, {
    provide: () => {
      ({ writes } = provideEditing());
      provideSettings(settingsStore(SETTINGS));
      provideNewTransaction(new NewTransactionStore());
      provideFilter(
        new FilterStore(
          () => location,
          () => {},
          FALLBACK_PERIOD_DEFAULTS,
        ),
      );
    },
    component: Page,
    with: {},
  });
  return {
    screen,
    tree: screen.getByRole('region', { name: 'budget tree' }),
    next: screen.getByRole('button', { name: 'next period' }).first(),
    replies,
    asked,
    writes,
    location,
  };
}

test('a new period or filter takes the old figures away at once', async () => {
  const { screen, tree, next, replies, asked, location } =
    await budgetPage('?q=date%3A2026%20rent');
  await expect.element(tree).toMatchTextContent(/Groceries.*A\$100\.00.*≤A\$400\.00/);
  const june = {
    period_type: { type: 'monthly' },
    period_start: '2026-06-01',
    filter: { query: 'rent', date_from: null, date_until: null },
  };
  expect(asked.at(-1)?.args).toEqual(june);

  delete replies.get_budget_overview;
  await next.click();
  await expect.element(screen.getByText('Loading budgets…')).toBeVisible();
  await expect.element(tree).not.toBeInTheDocument();
  await expect.element(screen.getByText('1 warn')).not.toBeInTheDocument();
  expect(asked.at(-1)?.args).toEqual({ ...june, period_start: '2026-07-01' });

  replies.get_budget_overview = groceries('70');
  location.search = '';
  await expect.element(tree).toMatchTextContent(/Groceries.*A\$70\.00/);
  expect(asked.at(-1)?.args).toEqual({ ...june, period_start: '2026-07-01', filter: null });
});

test('a write elsewhere updates the figures and keeps a closed row closed', async () => {
  const { screen, tree, replies, writes } = await budgetPage();
  const arrow = screen.getByRole('button', { name: 'toggle Expenses' });
  await arrow.click();
  await expect.element(tree).not.toMatchTextContent('Groceries');

  replies.get_budget_overview = { ...groceries('250'), summary: budgetSummary({ warn: 2 }) };
  writes.bump();
  await expect.element(screen.getByText('2 warn').first()).toBeVisible();
  await expect.element(arrow).toHaveAttribute('aria-expanded', 'false');

  // A press anywhere on an account's row does what its arrow does.
  await screen.getByText('EXPENSES').click();
  await expect.element(tree).toMatchTextContent(/Groceries.*A\$250\.00/);
});

test('a row lists its own periods for the window and filter shown', async () => {
  const { screen, tree, replies, asked } = await budgetPage('?q=rent');
  replies.get_native_periods = [
    nativePeriod('2026-06-01', {
      spent: amount('30'),
      effective_target: amount('90'),
      ratio: decimal('0.333'),
    }),
    nativePeriod('2026-06-08', { spent: amount('70', 'USD'), unvalued: [amount('5.00', 'CHF')] }),
  ];
  await screen.getByRole('button', { name: /^weekly/ }).click();
  await expect.element(tree).toMatchTextContent(/2026-06-01.*A\$30\.00.*A\$90\.00/);
  await expect.element(tree).toMatchTextContent(/2026-06-08.*\$70\.00.*excludes 5\.00 CHF/);
  expect(asked.at(-1)).toEqual({
    command: 'get_native_periods',
    args: {
      budget_id: 'groceries',
      display_start: '2026-06-01',
      display_end: '2026-07-01',
      filter: { query: 'rent', date_from: null, date_until: null },
    },
  });

  // A period with no target has no percentage to show.
  await screen.getByRole('button', { name: '$ value' }).click();
  await expect.element(tree).toMatchTextContent(/Groceries.*50%.*2026-06-01.*33%/);
  await expect.element(tree).toMatchTextContent(/2026-06-08.*\$70\.00/);
});

test('the last budget gone leaves no tree', async () => {
  const { screen, tree, replies, writes } = await budgetPage();
  await expect.element(tree).toBeVisible();
  replies.get_budget_overview = budgetOverviewOf([]);
  writes.bump();
  await expect.element(screen.getByText('// no budgets yet')).toBeVisible();
  await expect.element(tree).not.toBeInTheDocument();
});

const BOOM = Response.json({ kind: 'internal', detail: 'boom' }, { status: 500 });

test('a failed reload keeps the figures and what is typed in a form below them', async () => {
  const { screen, tree, next, replies, writes } = await budgetPage();
  replies.list_budget_revisions = [budgetRevision()];
  await screen.getByRole('button', { name: 'Groceries' }).click();
  await screen.getByRole('button', { name: /add revision/ }).click();
  const target = screen.getByRole('textbox', { name: 'target amount' });
  await target.fill('123');

  replies.get_budget_overview = BOOM;
  replies.list_budget_revisions = BOOM;
  writes.bump();
  await expect
    .element(screen.getByText(/^Error loading budgets: internal error: boom\. The figures/))
    .toBeVisible();
  await expect.element(tree).toMatchTextContent(/A\$100\.00/);
  await expect.element(target).toHaveValue('123');

  // Another window has no figures to keep.
  await next.click();
  await expect.element(tree).not.toBeInTheDocument();
  await expect.element(screen.getByRole('alert')).toMatchTextContent(/internal error: boom$/);
});
