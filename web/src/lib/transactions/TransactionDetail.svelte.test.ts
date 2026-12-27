import '../../app.scss';
import { flushSync } from 'svelte';
import { afterEach, expect, onTestFinished, test, vi } from 'vitest';
import { page, userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-svelte';
import type {
  EditTransaction,
  Posting,
  Transaction,
  Warning,
} from '#lib/api/generated/contract.ts';
import type { ToastStore } from '#lib/stores/toasts.svelte.ts';
import { amount } from '#lib/testing/accounts.ts';
import { accountsOf, provideEditing } from '#lib/testing/editing.ts';
import Harness from '#lib/testing/Harness.svelte';
import { leg, registerRow } from '#lib/testing/register.ts';
import type { WriteEpoch } from '#lib/write-epoch.svelte.ts';
import type { Saved } from './editor.svelte.ts';
import { CONFLICT } from './save-text.ts';
import TransactionDetail from './TransactionDetail.svelte';

afterEach(() => vi.unstubAllGlobals());

const PAIR = [leg('Bank', '-9'), leg('Food', '9')];

function stored(postings: Posting[], fields: Partial<Transaction> = {}): Transaction {
  return registerRow({ id: 't', description: 'shop', postings, ...fields }).transaction;
}

/** What the server holds after `tx` is saved. */
function saved({ postings, ...tx }: EditTransaction, before: Transaction): Transaction {
  return {
    ...before,
    ...tx,
    reconciliation: before.reconciliation,
    postings: postings.map(({ account_id, amount, id, ...posting }, i) => ({
      ...posting,
      id: id ?? `new ${i}`,
      account: { id: account_id, name: account_id },
      amount: amount === null ? 'Ambiguous' : { Stored: amount },
    })),
  };
}

type Hook = () => Promise<Response | undefined> | Response | undefined;

/** The editor of `transaction` over a server that stores what it is sent. */
async function detail(transaction: Transaction) {
  await page.viewport(1000, 800);
  const server = { transaction, warnings: [] as Warning[] };
  const sent: { tx: EditTransaction; base: EditTransaction }[] = [];
  /** Runs before a command answers, and can answer in its place. */
  const hooks: Record<string, Hook> = {};
  vi.stubGlobal('fetch', async (url: string, init: RequestInit) => {
    const command = url.replace('/rpc/', '');
    const args = JSON.parse(init.body as string);
    const reply = await hooks[command]?.();
    if (reply !== undefined) return reply;
    const answer = (value: unknown, warnings: Warning[] = []) => Response.json({ value, warnings });
    switch (command) {
      case 'edit_transaction':
        sent.push(args);
        server.transaction = saved(args.tx, server.transaction);
        return answer(null, server.warnings);
      case 'set_reconciliation':
        server.transaction = { ...server.transaction, reconciliation: args.reconciliation };
        return answer(null);
      case 'get_transaction':
        return answer(server.transaction);
      default:
        return answer([]);
    }
  });
  const props = $state({
    transaction,
    nodes: accountsOf([transaction, stored([leg('Travel', '1')])]),
    matched: [],
    onsaved: vi.fn<(saved: Saved) => void>(),
  });
  let stores = {} as { toasts: ToastStore; writes: WriteEpoch };
  const screen = await render(Harness, {
    provide: () => {
      stores = provideEditing();
    },
    component: TransactionDetail,
    with: props,
  });
  return {
    screen,
    props,
    server,
    sent,
    hooks,
    ...stores,
    rows: screen.getByTestId('posting-row'),
    accounts: screen.getByTestId('account-input'),
    amounts: screen.getByTestId('posting-amount'),
    description: screen.getByPlaceholder('description'),
    save: screen.getByRole('button', { name: 'save transaction' }),
  };
}

const FAILED = () => Response.json({ kind: 'internal', detail: 'injected' }, { status: 500 });

/** A hook that waits. */
function gate() {
  const { promise, resolve } = Promise.withResolvers<undefined>();
  return { hook: () => promise, open: () => resolve(undefined) };
}

// MARK: Postings

test('a leg can be added, filled in and saved, and it joins those stored', async () => {
  const { screen, rows, accounts, amounts, save, sent } = await detail(stored(PAIR));
  await screen.getByRole('button', { name: '+ posting' }).click();
  await expect.element(rows.nth(2)).toBeVisible();
  await accounts.nth(2).fill('trav');
  await userEvent.keyboard('{Enter}');
  // The new leg starts in the currency of the first.
  await amounts.nth(2).fill('4');
  await amounts.nth(1).fill('5');
  await save.click();
  await expect.element(save).not.toBeInTheDocument();
  expect(
    sent[0]?.tx.postings.map(({ id, account_id, amount }) => [id, account_id, amount]),
  ).toEqual([
    ['Bank -9', 'Bank', amount('-9')],
    ['Food 9', 'Food', amount('5')],
    [null, 'Travel', amount('4')],
  ]);
});

test('removing a leg leaves the boxes of the others alone', async () => {
  const { screen, rows, accounts } = await detail(stored([...PAIR, leg('Travel', '0')]));
  const last = accounts.nth(2).element();
  await rows.nth(1).hover();
  await screen.getByRole('button', { name: 'remove posting' }).nth(1).click();
  await expect.element(accounts.nth(1)).toHaveValue('Travel');
  expect(accounts.nth(1).element()).toBe(last);
});

test('legs that come back in another order keep their boxes', async () => {
  const { props, accounts, amounts } = await detail(stored(PAIR));
  const food = accounts.nth(1).element();
  props.transaction = stored(PAIR.toReversed());
  await expect.element(accounts.nth(0)).toHaveValue('Food');
  await expect.element(amounts.nth(0)).toHaveValue('AUD 9');
  expect(accounts.nth(0).element()).toBe(food);
});

// MARK: An account that was typed and not chosen

test('a save waits for a typed account to be chosen, and says which leg', async () => {
  const { screen, accounts, description, save, sent } = await detail(stored(PAIR));
  await accounts.nth(1).fill('Travel');
  await description.click();
  await save.click();
  const refusal = screen.getByText(/^Leg 2 \(Food\): "Travel" was typed but not chosen\./);
  await expect.element(refusal).toBeVisible();
  expect(sent).toEqual([]);

  await accounts.nth(1).fill('Trave');
  await userEvent.keyboard('{Enter}');
  await expect.element(refusal).not.toBeInTheDocument();
  await save.click();
  await expect.element(save).not.toBeInTheDocument();
  expect(sent[0]?.tx.postings[1]?.account_id).toBe('Travel');
});

test('a save waits for an account typed into a field', async () => {
  const metadata = [{ key: 'offset', value: { account: 'Bank' }, mismatched: false }];
  const { screen, accounts, description, save, sent } = await detail(stored(PAIR, { metadata }));
  await accounts.nth(2).fill('Food');
  await description.click();
  await save.click();
  await expect.element(screen.getByText(/^field "offset": "Food" was typed/)).toBeVisible();
  expect(sent).toEqual([]);

  await accounts.nth(2).click();
  await userEvent.keyboard('{Escape}');
  await expect.element(accounts.nth(2)).toHaveValue('Bank');
  await expect.element(save).not.toBeInTheDocument();
});

// MARK: The cost editor

/** The editor with a share leg, and its cost box open on `basis`. */
async function costing(basis: string) {
  const setup = await detail(stored([leg('Shares', '2', 'ACME'), leg('Bank', '-10')]));
  const box = setup.screen.getByTestId('posting-cost-basis');
  await setup.rows.nth(0).hover();
  await setup.screen.getByRole('button', { name: '{ cost' }).nth(0).click();
  await expect.element(box).toHaveFocus();
  await box.fill(basis);
  return { ...setup, box, chip: setup.screen.getByTestId('posting-cost-chip') };
}

test.each(['{Enter}', '{Escape}'])('%s closes the cost editor and keeps the draft', async (key) => {
  const { box, chip, description, save } = await costing('A$5');
  await userEvent.keyboard(key);
  await expect.element(box).not.toBeInTheDocument();
  await expect.element(chip).toMatchTextContent('5.00');
  await expect.element(description).toHaveValue('shop');
  await expect.element(save).toBeVisible();
});

test.each(['{Enter}', '{Escape}'])('%s leaves a cost that does not parse open', async (key) => {
  const { screen, box, save } = await costing('X$5');
  await userEvent.keyboard(key);
  await expect.element(box).toHaveValue('X$5');
  await expect.element(screen.getByTestId('posting-weight')).toBeVisible();
  await expect.element(save).toBeDisabled();

  // Correcting it keeps the box open and focused.
  await box.fill('A$5');
  await expect.element(box).toHaveFocus();
  await expect.element(save).toBeEnabled();
});

test('a cost pasted with the amount moves to the chip', async () => {
  const { amounts, chip, sent, save } = await costing('A$5');
  await userEvent.keyboard('{Enter}');
  await amounts.nth(0).fill('3 ACME {A$7, "lot"}');
  await expect.element(amounts.nth(0)).toHaveValue('3 ACME');
  await expect.element(chip).toMatchTextContent('lot');
  await save.click();
  await expect.element(save).not.toBeInTheDocument();
  expect(sent[0]?.tx.postings[0]).toMatchObject({
    amount: amount('3', 'ACME'),
    cost: { basis: { per_unit: amount('7') }, date: null, label: 'lot' },
  });
});

test('Tab goes between the two days of a spread, and half of one is refused', async () => {
  const { screen, rows, description, save, sent } = await detail(stored(PAIR));
  await rows.nth(0).hover();
  await screen.getByRole('button', { name: '↳ spread' }).nth(0).click();
  await expect.element(screen.getByLabelText('first day of the spread')).toHaveFocus();
  await userEvent.keyboard('{Tab}');
  const last = screen.getByLabelText('last day of the spread');
  await expect.element(last).toHaveFocus();
  await last.fill('');
  await description.click();
  await save.click();
  await expect.element(screen.getByText(/^Leg 1 \(Bank\): spread: it needs/)).toBeVisible();
  expect(sent).toEqual([]);
});

// MARK: Copies of the transaction

test('a save names the copy that the draft began on, whatever the list loads', async () => {
  const { props, description, save, sent, server } = await detail(stored(PAIR));
  await description.fill('mine');
  const renamed = { ...stored(PAIR), postings: PAIR.map((posting) => ({ ...posting })) };
  props.transaction = { ...renamed, tags: [] };
  flushSync();
  await save.click();
  await expect.element(save).not.toBeInTheDocument();
  expect(sent[0]?.base.description).toBe('shop');
  expect(server.transaction.description).toBe('mine');
});

test('a change saved by someone else during a save never becomes the base of a kept draft', async () => {
  const { screen, description, save, server, hooks } = await detail(stored(PAIR));
  const refetch = gate();
  hooks.get_transaction = refetch.hook;
  await description.fill('mine');
  await save.click();
  await vi.waitFor(() => expect(server.transaction.description).toBe('mine'));
  await description.fill('mine, and more');
  server.transaction = { ...server.transaction, date: '2026-01-01' };
  refetch.open();
  await expect.element(screen.getByText(CONFLICT)).toBeVisible();
  await expect.element(description).toHaveValue('mine, and more');
  await expect.element(save).not.toBeInTheDocument();

  hooks.get_transaction = () => undefined;
  await screen.getByRole('button', { name: 'discard and reload' }).click();
  await expect.element(screen.getByPlaceholder('YYYY-MM-DD')).toHaveValue('2026-01-01');
  await expect.element(description).toHaveValue('mine');
});

test('a leg added by a save keeps its id when the user typed on', async () => {
  const { screen, accounts, amounts, description, save, sent, hooks } = await detail(stored(PAIR));
  await screen.getByRole('button', { name: '+ posting' }).click();
  await accounts.nth(2).fill('Travel');
  await userEvent.keyboard('{Enter}');
  await amounts.nth(2).fill('0');
  const refetch = gate();
  hooks.get_transaction = refetch.hook;
  await save.click();
  await vi.waitFor(() => expect(sent).toHaveLength(1));
  await description.fill('typed on');
  refetch.open();
  await expect.element(screen.getByRole('button', { name: 'discard changes' })).toBeEnabled();
  await save.click();
  await expect.element(save).not.toBeInTheDocument();
  expect(sent[1]?.tx.postings[2]?.id).toBe('new 2');
  expect(sent[1]?.base.postings[2]?.id).toBe('new 2');
});

// MARK: Outcomes

test('an unbalanced save goes through and shows what the server says', async () => {
  const { screen, props, amounts, save, server, rows, writes } = await detail(stored(PAIR));
  server.warnings = [
    { kind: 'unbalanced', account_id: null, message: 'm', amounts: [amount('-1')] },
    { kind: 'posting_after_account_closed', account_id: 'Food', message: 'closed', amounts: [] },
  ];
  await amounts.nth(1).fill('8');
  await expect.element(screen.getByText(/^unbalanced — Σ = /)).toBeVisible();
  await save.click();
  await expect
    .element(screen.getByTestId('tx-warnings'))
    .toMatchTextContent(/unbalanced by .*closed/);
  await expect.element(rows.nth(1)).toHaveAttribute('data-warned', 'true');
  await expect.element(rows.nth(0)).toHaveAttribute('data-warned', 'false');
  await vi.waitFor(() => expect(props.onsaved).toHaveBeenCalledOnce());
  expect(writes.value).toBe(1);
});

test('a save that fails after the row closed says that the edit was lost', async () => {
  const { screen, description, save, hooks, toasts, writes } = await detail(stored(PAIR));
  onTestFinished(() => flushSync());
  const edit = gate();
  hooks.edit_transaction = async () => {
    await edit.hook();
    return FAILED();
  };
  await description.fill('mine');
  await save.click();
  await screen.unmount();
  edit.open();
  await vi.waitFor(() => expect(toasts.items).toHaveLength(1));
  expect(toasts.items[0]?.message).toBe(
    'Your edit of the transaction on 2026-04-30 was not saved: internal error: injected',
  );
  expect(writes.value).toBe(0);
});

test('a and Escape act on the panel, and not from inside a box', async () => {
  const { screen, description } = await detail(stored(PAIR));
  const trail = screen.getByRole('region', { name: 'audit trail' });
  await description.fill('mine');
  await userEvent.keyboard('a{Escape}');
  await expect.element(description).toHaveValue('minea');
  await screen.getByText('balances').click();
  await userEvent.keyboard('a');
  await expect.element(trail).toBeVisible();
  await userEvent.keyboard('{Escape}');
  await expect.element(description).toHaveValue('shop');
});

// MARK: Delete and reverse

test('Escape closes a confirmation first, and leaves the panel its keys', async () => {
  const { screen, description, sent } = await detail(stored(PAIR));
  await description.fill('mine');
  await screen.getByRole('button', { name: 'Reverse' }).click();
  await expect
    .element(screen.getByText('Add a reversing transaction dated 2026-04-30?'))
    .toBeVisible();
  await userEvent.keyboard('{Escape}');
  await expect.element(screen.getByRole('button', { name: 'Reverse' })).toHaveFocus();
  await expect.element(description).toHaveValue('mine');
  await userEvent.keyboard('{Control>}s{/Control}');
  await expect
    .element(screen.getByRole('button', { name: 'save transaction' }))
    .not.toBeInTheDocument();
  expect(sent).toHaveLength(1);
});
