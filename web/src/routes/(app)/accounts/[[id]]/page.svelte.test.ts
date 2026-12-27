import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { page } from 'vitest/browser';
import { render } from 'vitest-browser-svelte';
import type { AccountNode, DecimalString } from '#lib/api/generated/contract.ts';
import { FALLBACK_PERIOD_DEFAULTS } from '#lib/period.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { FilterStore, provideFilter } from '#lib/stores/filter.svelte.ts';
import Harness from '#lib/testing/Harness.svelte';
import { provideWriteEpoch, WriteEpoch } from '#lib/write-epoch.svelte.ts';
import Page from './+page.svelte';

beforeEach(async () => {
  localStorage.clear();
  // Below 768 px the tree is hidden in the drawer.
  await page.viewport(1280, 800);
});
afterEach(() => vi.unstubAllGlobals());

/** An asset holding `own`, and `total` with everything below it. */
function asset(name: string, parent_id: string | null, own: string, total: string): AccountNode {
  const amount = (value: string) => ({ value: value as DecimalString, currency_code: 'AUD' });
  return {
    id: name.toLowerCase(),
    name,
    parent_id,
    account_type: 'Asset',
    mask: null,
    balance: amount(own),
    rollup: [amount(total)],
    has_postings: own !== '0',
    tags: [],
    opened_on: null,
    closed_on: null,
  };
}

const NODES = [
  asset('Assets', null, '0', '30'),
  asset('Bank', 'assets', '10', '30'),
  asset('Savings', 'bank', '20', '20'),
];

/** The page on `id`. `reply` answers the requests that follow. */
async function accountsPage(id?: string) {
  let next = () => Response.json({ value: NODES, warnings: [] });
  vi.stubGlobal('fetch', async () => next());
  const writes = new WriteEpoch();
  const screen = await render(Harness, {
    provide: () => {
      provideCurrencies({ list: [], refresh: () => {} });
      provideWriteEpoch(writes);
      provideFilter(
        new FilterStore(
          () => ({ pathname: '/accounts', search: '?q=tag%3Ame' }),
          () => {},
          FALLBACK_PERIOD_DEFAULTS,
        ),
      );
    },
    component: Page,
    with: { params: { id }, data: {} },
  });
  const reply = (body: unknown, status = 200) => {
    next = () => Response.json(body, { status });
  };
  return { screen, writes, reply };
}

test('only the roots open on a first visit, and rows keep the filter', async () => {
  const { screen } = await accountsPage();
  await expect
    .element(screen.getByRole('link', { name: /^Bank/ }))
    .toHaveAttribute('href', '/accounts/bank?q=tag%3Ame');
  await expect.element(screen.getByRole('link', { name: /^Savings/ })).not.toBeInTheDocument();
});

test('the branches above the selected account open, though the user closed all', async () => {
  localStorage.setItem('bc.sidebar.expanded', '[]');
  const { screen } = await accountsPage('savings');
  await expect
    .element(screen.getByRole('link', { name: /^Savings/ }))
    .toHaveAttribute('aria-current', 'page');
});

test.each([
  ['1', 'Bank+A$30'],
  ['0', 'Bank+A$10'],
])('with sub-accounts stored as %s a row reads %s', async (stored, text) => {
  localStorage.setItem('bc.accounts.rollup', stored);
  const { screen } = await accountsPage();
  await expect.element(screen.getByRole('link', { name: /^Bank/ })).toHaveTextContent(text);
});

test('a write elsewhere reloads the balances', async () => {
  const { screen, writes, reply } = await accountsPage();
  await expect.element(screen.getByRole('link', { name: /^Bank/ })).toHaveTextContent('Bank+A$30');

  reply({ value: [asset('Assets', null, '7', '7')], warnings: [] });
  writes.bump();

  await expect
    .element(screen.getByRole('link', { name: /^Assets/ }))
    .toHaveTextContent('Assets+A$7');
});

test('a reload that fails on focus replaces the balances with the error', async () => {
  const { screen, reply } = await accountsPage();
  await expect.element(screen.getByRole('link', { name: /^Bank/ })).toBeVisible();

  reply({ kind: 'internal', detail: 'boom' }, 500);
  window.dispatchEvent(new Event('focus'));

  await expect.element(screen.getByText('Error: internal error: boom')).toBeVisible();
  await expect.element(screen.getByRole('link', { name: /^Bank/ })).not.toBeInTheDocument();
});
