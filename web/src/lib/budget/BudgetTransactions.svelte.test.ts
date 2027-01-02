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

/** The list of `descriptions`, whose reload after a save ends when `busy` is unset. */
async function listOf(...descriptions: string[]) {
  const rows = descriptions.map((description) =>
    countedRow(
      { id: description, description, postings: [leg('Bank', '-9'), leg('Food', '9')] },
      [],
    ),
  );
  const transactions = rows.map(({ transaction }) => transaction);
  const server = new SaveServer(transactions);
  vi.stubGlobal('fetch', server.fetch);
  const props = $state({
    title: 'Transactions',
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
  const button = screen.getByRole('button', { name: 'save transaction' });
  return {
    screen,
    server,
    props,
    button,
    messages: () => toasts.items.map(({ message }) => message),
    row: (name: RegExp) => screen.getByRole('button', { name }),
    async save(description: string) {
      await screen.getByPlaceholder('description').fill(description);
      await button.click();
      await expect.element(button).not.toBeInTheDocument();
    },
  };
}

test('a clean save drops the warnings of the one before', async () => {
  const { screen, server, props, button, messages, row, save } = await listOf('Shop');

  await row(/Shop/).click();
  server.warnings = ['closed'];
  await save('Market');
  await expect.element(screen.getByTestId('tx-warnings')).toMatchTextContent('closed');
  server.warnings = [];
  await save('Grocer');
  await row(/Shop/).click();
  await expect.element(button).not.toBeInTheDocument();
  props.transactions.busy = false;
  await expect.element(screen.getByRole('region')).not.toBeInTheDocument();
  expect(messages()).toEqual([]);
});

test('a clean save of another row keeps the warnings of the one before', async () => {
  const { server, messages, row, save } = await listOf('Shop', 'Bakery');

  await row(/Shop/).click();
  server.warnings = ['closed'];
  await save('Market');
  await row(/Bakery/).click();
  server.warnings = [];
  await save('Baker');

  await expect.poll(messages).toEqual([expect.stringContaining('closed')]);
});
