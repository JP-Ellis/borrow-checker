import { flushSync } from 'svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { page } from 'vitest/browser';
import { render } from 'vitest-browser-svelte';
import type { AccountNode, DecimalString } from '#lib/api/generated/contract.ts';
import { FALLBACK_PERIOD_DEFAULTS } from '#lib/period.ts';
import { provideCatalog } from '#lib/stores/catalog.svelte.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { FilterStore, provideFilter } from '#lib/stores/filter.svelte.ts';
import { PaletteStore, providePalette } from '#lib/stores/palette.svelte.ts';
import { provideSettings, settingsStore } from '#lib/stores/settings.svelte.ts';
import { provideToasts, ToastStore } from '#lib/stores/toasts.svelte.ts';
import { provideTransactionLink, TransactionLink } from '#lib/stores/transaction-link.ts';
import { assetNode, detailOf, statsOf } from '#lib/testing/accounts.ts';
import Harness from '#lib/testing/Harness.svelte';
import { payee, registerRow } from '#lib/testing/register.ts';
import { SETTINGS } from '#lib/testing/settings.ts';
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
    rollup_archived: [],
    has_sub_accounts: false,
    has_postings: own !== '0',
    tags: [],
    opened_on: null,
    closed_on: null,
  };
}

const NODES = [
  asset('Assets', null, '0', '30'),
  { ...asset('Bank', 'assets', '10', '30'), rollup_archived: ['AUD'] },
  asset('Savings', 'bank', '20', '20'),
];

/**
 * The page on `id`. `reply` answers the account lists that follow. Only
 * Savings gets its figures and rows; the replies for the others never arrive.
 */
async function accountsPage(id?: string) {
  let next = () => Response.json({ value: NODES, warnings: [] });
  vi.stubGlobal('fetch', async (url: string, init: RequestInit) => {
    if (url.endsWith('list_accounts')) return next();
    if (url.endsWith('get_account_detail') && (init.body as string).includes('"old"')) {
      const value = detailOf(assetNode('Old'), { path: 'Assets :: Old', archived: true });
      return Response.json({ value, warnings: [] });
    }
    if (!(init.body as string).includes('"account_id":"savings"')) return new Promise(() => {});
    if (url.endsWith('register_page')) {
      const rows = [registerRow({ id: 't', metadata: payee('Coles') })];
      return Response.json({
        value: {
          rows,
          total: 1,
          next_cursor: null,
          account_ids: ['savings'],
          includes_archived: false,
        },
        warnings: [],
      });
    }
    // The dashboard's own test answers its other requests.
    if (!url.endsWith('get_account_stats')) return new Promise(() => {});
    return Response.json({ value: statsOf('20'), warnings: [] });
  });
  const props = $state({ params: { id }, data: {} });
  const writes = new WriteEpoch();
  const screen = await render(Harness, {
    provide: () => {
      provideCurrencies({ list: [], refresh: () => {} });
      provideWriteEpoch(writes);
      providePalette(new PaletteStore());
      provideToasts(new ToastStore());
      provideSettings(settingsStore(SETTINGS));
      provideCatalog({ snapshot: null, failed: false, refresh: () => {} });
      const filter = provideFilter(
        new FilterStore(
          () => ({ pathname: '/accounts', search: '?q=tag%3Ame' }),
          () => {},
          FALLBACK_PERIOD_DEFAULTS,
        ),
      );
      provideTransactionLink(new TransactionLink(filter));
    },
    component: Page,
    with: props,
  });
  const reply = (body: unknown, status = 200) => {
    next = () => Response.json(body, { status });
  };
  return { screen, props, writes, reply };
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

test('a change of account clears the figures and rows of the last one at once', async () => {
  const { screen, props } = await accountsPage('savings');
  const coles = screen.getByRole('button', { name: /Coles/ });
  const balance = screen.getByTestId('sticky-balance');
  await expect.element(coles).toBeVisible();
  await expect.element(balance).toMatchTextContent('A$20.00');
  expect(document.title).toBe('Savings · borrow-checker');

  props.params.id = 'bank';
  flushSync();
  expect(document.title).toBe('Bank · borrow-checker');
  expect(balance.element().textContent).toBe('—');
  expect(coles.query()).toBeNull();
});

test.each([
  ['1', 'Bankincludes archived+A$30'],
  ['0', 'Bank+A$10'],
])('with sub-accounts stored as %s a row reads %s', async (stored, text) => {
  localStorage.setItem('bc.accounts.rollup', stored);
  const { screen } = await accountsPage();
  await expect.element(screen.getByRole('link', { name: /^Bank/ })).toHaveTextContent(text);
});

test('the page of an archived account says so and leads to its settings', async () => {
  const { screen } = await accountsPage('old');
  await expect.element(screen.getByText(/^\/\/ Assets :: Old is archived/)).toBeVisible();
  await expect
    .element(screen.getByRole('link', { name: 'open in settings' }))
    .toHaveAttribute('href', '/settings?section=accounts&focus=old');
});

test('a write elsewhere reloads the balances', async () => {
  const { screen, writes, reply } = await accountsPage();
  await expect
    .element(screen.getByRole('link', { name: /^Bank/ }))
    .toHaveTextContent('Bankincludes archived+A$30');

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
