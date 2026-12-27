import '../../app.scss';
import { afterEach, expect, onTestFinished, test, vi } from 'vitest';
import { page, userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-svelte';
import {
  type AccountNode,
  type AccountRef,
  ApiError,
  type NewTransaction,
} from '#lib/api/generated/contract.ts';
import { today } from '#lib/period.ts';
import type { ToastStore } from '#lib/stores/toasts.svelte.ts';
import { amount, assetNode } from '#lib/testing/accounts.ts';
import { provideEditing } from '#lib/testing/editing.ts';
import Harness from '#lib/testing/Harness.svelte';
import type { WriteEpoch } from '#lib/write-epoch.svelte.ts';
import type { Saved } from './editor.svelte.ts';
import NewTransactionDialog from './NewTransactionDialog.svelte';

afterEach(() => vi.unstubAllGlobals());

const NODES: AccountNode[] = [assetNode('Bank'), assetNode('Food')];
const BANK: AccountRef = { id: 'bank', name: 'Bank' };
const FAILED = () => Response.json({ kind: 'internal', detail: 'injected' }, { status: 500 });
const CREATED = () => Response.json({ value: { id: 'new' }, warnings: [] });

/** The dialog over a server that holds each `create_transaction` until the test answers. */
async function dialog(account: AccountRef | null = BANK) {
  await page.viewport(1000, 800);
  const outside = document.createElement('button');
  document.body.append(outside);
  onTestFinished(() => outside.remove());
  outside.focus();
  const sent: NewTransaction[] = [];
  let reply = Promise.withResolvers<Response>();
  vi.stubGlobal('fetch', async (url: string, init: RequestInit) => {
    if (!url.endsWith('create_transaction')) return Response.json({ value: [], warnings: [] });
    sent.push(JSON.parse(init.body as string).tx);
    return reply.promise;
  });
  const props = $state({
    account,
    accounts: { value: NODES as AccountNode[] | undefined, error: undefined as unknown },
    onsaved: vi.fn<(saved: Saved) => void>(),
    onclose: vi.fn<() => void>(),
  });
  let stores = {} as { toasts: ToastStore; writes: WriteEpoch };
  const screen = await render(Harness, {
    provide: () => {
      stores = provideEditing();
    },
    component: NewTransactionDialog,
    with: props,
  });
  const accounts = screen.getByTestId('account-input');
  return {
    screen,
    props,
    outside,
    sent,
    ...stores,
    /** Answers the save under way, and holds the next. */
    answer(outcome: () => Response) {
      const { resolve, reject } = reply;
      reply = Promise.withResolvers();
      try {
        resolve(outcome());
      } catch (cause) {
        reject(cause);
      }
    },
    /** Fills in a transaction that balances. */
    async fill() {
      await screen.getByTestId('meta-value').first().fill('Generic Grocer');
      await screen.getByTestId('posting-amount').nth(0).fill('-9');
      await accounts.nth(1).fill('Food');
      await userEvent.keyboard('{Enter}');
    },
    accounts,
    amounts: screen.getByTestId('posting-amount'),
    save: screen.getByRole('button', { name: 'save transaction' }),
    /** Focuses the panel, where the form's own keys work. */
    panel: () =>
      (screen.getByRole('region', { name: 'new transaction' }).element() as HTMLElement).focus(),
  };
}

// MARK: Saving

test('a save sends the draft, with a blank amount left blank', async () => {
  const { fill, amounts, save, sent, answer, props, writes } = await dialog();
  await expect.element(amounts.nth(0)).toHaveFocus();
  await fill();
  await save.click();
  answer(CREATED);

  await vi.waitFor(() => expect(props.onsaved).toHaveBeenCalledOnce());
  expect(props.onsaved.mock.calls[0]?.[0]).toEqual({
    id: 'new',
    date: today(),
    accounts: ['bank', 'food'],
    warnings: [],
  });
  expect(writes.value).toBe(1);
  const rest = { price: null, cost: null, metadata: [], tags: [] };
  const spread = { spread_from: null, spread_until: null };
  expect(sent).toEqual([
    {
      date: today(),
      description: '',
      reconciliation: 'Unreconciled',
      tags: [],
      metadata: [{ key: 'payee', value: { text: 'Generic Grocer' }, mismatched: false }],
      postings: [
        { account_id: 'bank', amount: amount('-9'), ...rest, ...spread },
        { account_id: 'food', amount: null, ...rest, ...spread },
      ],
    },
  ]);
});

type Dialog = Awaited<ReturnType<typeof dialog>>;

test.each<[string, (dialog: Dialog) => Promise<unknown>]>([
  ['a double click', ({ save }) => save.dblClick()],
  [
    'a repeated Ctrl+S',
    async ({ panel }) => {
      panel();
      await userEvent.keyboard('{Control>}sss{/Control}');
    },
  ],
])('%s creates one transaction, even once it is stored', async (_, press) => {
  const setup = await dialog();
  await setup.fill();
  await press(setup);
  await press(setup);
  setup.answer(CREATED);
  await vi.waitFor(() => expect(setup.props.onsaved).toHaveBeenCalledOnce());
  await press(setup);
  expect(setup.sent).toHaveLength(1);
});

test.each<[string, () => Response, RegExp, reloads: number]>([
  ['refused', FAILED, /^Couldn't save: internal error: injected\. Your draft is still here\.$/, 0],
  [
    'never answered',
    () => {
      throw new TypeError('Failed to fetch');
    },
    /may have been saved: .*Failed to fetch\. Your draft is still here\. Look for it/,
    1,
  ],
  [
    'answered by a proxy that gave up',
    () => new Response('Bad gateway', { status: 502 }),
    /may have been saved: .*HTTP 502/,
    1,
  ],
])('a save that is %s says so, keeps the draft and is not repeated', async (...row) => {
  const [, outcome, message, reloads] = row;
  const { screen, fill, amounts, accounts, save, sent, answer, props, writes } = await dialog();
  await fill();
  await save.click();
  answer(outcome);

  await expect.element(screen.getByText(message)).toBeVisible();
  await expect.element(screen.getByTestId('meta-value').first()).toHaveValue('Generic Grocer');
  await expect.element(amounts.nth(0)).toHaveValue('-9');
  await expect.element(accounts.nth(1)).toHaveValue('Food');
  await expect.element(save).toHaveFocus();
  expect(sent).toHaveLength(1);
  expect(writes.value).toBe(reloads);

  await save.click();
  answer(CREATED);
  await vi.waitFor(() => expect(props.onsaved).toHaveBeenCalledOnce());
});

test('nothing closes or edits the draft during a save', async () => {
  const { screen, fill, amounts, save, answer, props } = await dialog();
  await fill();
  await save.click();
  await userEvent.keyboard('5{Escape}');
  await expect.element(screen.getByTestId('new-transaction-close')).toBeDisabled();
  await screen.getByTestId('new-transaction-overlay').click({ position: { x: 5, y: 5 } });
  expect(props.onclose).not.toHaveBeenCalled();

  answer(FAILED);
  await expect.element(amounts.nth(0)).toHaveValue('-9');
  await userEvent.keyboard('{Escape}');
  expect(props.onclose).toHaveBeenCalledOnce();
});

test('a save that fails once its page has gone says what was lost', async () => {
  const { screen, fill, save, answer, toasts } = await dialog();
  await fill();
  await save.click();
  await screen.unmount();
  answer(FAILED);
  await vi.waitFor(() =>
    expect(toasts.items.map(({ message }) => message)).toEqual([
      `The new transaction on ${today()} was not saved: internal error: injected.`,
    ]),
  );
});

test('a save waits for a typed account to be chosen', async () => {
  const { screen, fill, accounts, amounts, save, sent } = await dialog();
  await fill();
  await accounts.nth(0).fill('Foo');
  await amounts.nth(0).click();
  await save.click();
  await expect
    .element(screen.getByText(/^Leg 1 \(Bank\): "Foo" was typed but not chosen/))
    .toBeVisible();
  expect(sent).toEqual([]);
});

test('an amount that does not parse cannot be saved', async () => {
  const { fill, amounts, save, panel, sent } = await dialog();
  await fill();
  await amounts.nth(0).fill('nine');
  await expect.element(save).toBeDisabled();
  panel();
  await userEvent.keyboard('{Control>}s{/Control}');
  expect(sent).toEqual([]);
});

// MARK: Dialog

test('the draft outlives a failed reload of the accounts', async () => {
  const { props, fill, amounts } = await dialog();
  await fill();
  props.accounts = { value: NODES, error: new ApiError({ kind: 'internal', detail: 'gone' }) };
  await expect.element(amounts.nth(0)).toHaveValue('-9');
});

test('Tab stays inside, and closing hands the focus back', async () => {
  const { screen, fill, save, outside } = await dialog(null);
  const first = screen.getByTestId('account-input').nth(0);
  await expect.element(first).toHaveFocus();
  await first.fill('Bank');
  await userEvent.keyboard('{Enter}');
  await fill();
  (save.element() as HTMLElement).focus();
  await userEvent.keyboard('{Tab}');
  await expect.element(screen.getByTestId('new-transaction-close')).toHaveFocus();
  await userEvent.keyboard('{Shift>}{Tab}{/Shift}');
  await expect.element(save).toHaveFocus();
  await screen.unmount();
  expect(document.activeElement).toBe(outside);
});

test('a drag that ends on the backdrop does not close it, and a click there does', async () => {
  const { screen, props } = await dialog();
  const overlay = screen.getByTestId('new-transaction-overlay').element();
  const inside = screen.getByRole('heading', { name: 'New transaction' }).element();
  const fire = (target: Element, type: string) =>
    target.dispatchEvent(new MouseEvent(type, { bubbles: true }));
  fire(inside, 'mousedown');
  fire(overlay, 'mouseup');
  fire(overlay, 'click');
  expect(props.onclose).not.toHaveBeenCalled();
  for (const type of ['mousedown', 'mouseup', 'click']) fire(overlay, type);
  expect(props.onclose).toHaveBeenCalledOnce();
});
