import { afterEach, expect, test, vi } from 'vitest';
import { render } from 'vitest-browser-svelte';
import type { ToastStore } from '#lib/stores/toasts.svelte.ts';
import { countedRow, loaded } from '#lib/testing/budget.ts';
import { accountsOf, provideEditing } from '#lib/testing/editing.ts';
import Harness from '#lib/testing/Harness.svelte';
import { leg } from '#lib/testing/register.ts';
import { SaveServer } from '#lib/testing/saves.ts';
import BudgetTransactions from './BudgetTransactions.svelte';

afterEach(() => vi.unstubAllGlobals());

test('a clean save drops the warnings of the one before', async () => {
  const rows = [
    countedRow(
      { id: 'shop', description: 'Shop', postings: [leg('Bank', '-9'), leg('Food', '9')] },
      [],
    ),
  ];
  const transactions = rows.map(({ transaction }) => transaction);
  const server = new SaveServer(transactions);
  vi.stubGlobal('fetch', server.fetch);
  const props = $state({
    title: 'Transactions',
    // A save has the list reload, and no reload ends before both saves are done.
    transactions: { ...loaded(rows), busy: true },
    nodes: accountsOf(transactions),
    start: '2026-04-01',
  });
  let toasts = {} as ToastStore;
  const screen = await render(Harness, {
    provide: () => {
      ({ toasts } = provideEditing());
    },
    component: BudgetTransactions,
    with: props,
  });
  const row = screen.getByRole('button', { name: /Shop/ });
  const button = screen.getByRole('button', { name: 'save transaction' });
  const save = async (description: string) => {
    await screen.getByPlaceholder('description').fill(description);
    await button.click();
    await expect.element(button).not.toBeInTheDocument();
  };

  await row.click();
  server.warnings = ['closed'];
  await save('Market');
  await expect.element(screen.getByTestId('tx-warnings')).toMatchTextContent('closed');
  server.warnings = [];
  await save('Grocer');
  await row.click();
  await expect.element(button).not.toBeInTheDocument();
  props.transactions.busy = false;
  await expect.element(screen.getByRole('region')).not.toBeInTheDocument();
  expect(toasts.items).toEqual([]);
});
