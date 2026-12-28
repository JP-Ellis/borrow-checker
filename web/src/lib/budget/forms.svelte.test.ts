import type { Component } from 'svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { page, userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-svelte';
import type { BudgetRevisionView, Warning } from '#lib/api/generated/contract.ts';
import { FALLBACK_PERIOD_DEFAULTS } from '#lib/period.ts';
import { FilterStore, provideFilter } from '#lib/stores/filter.svelte.ts';
import { NewTransactionStore, provideNewTransaction } from '#lib/stores/new-transaction.svelte.ts';
import { provideSettings, settingsStore } from '#lib/stores/settings.svelte.ts';
import type { ToastStore } from '#lib/stores/toasts.svelte.ts';
import { amount, assetNode } from '#lib/testing/accounts.ts';
import { budgetNode, budgetRevision } from '#lib/testing/budget.ts';
import { provideEditing } from '#lib/testing/editing.ts';
import Harness from '#lib/testing/Harness.svelte';
import { SETTINGS } from '#lib/testing/settings.ts';
import type { WriteEpoch } from '#lib/write-epoch.svelte.ts';
import BudgetDetail from './BudgetDetail.svelte';
import CreateBudget from './CreateBudget.svelte';
import { BudgetView, provideBudgetView } from './view.svelte.ts';

beforeEach(async () => {
  vi.useFakeTimers({ toFake: ['Date'], now: new Date(2026, 5, 15) });
  await page.viewport(1280, 1000);
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

const OLD = budgetRevision({
  id: 'old',
  name: 'Food',
  target: amount('7.50', 'USD'),
  target_expr: '(30.00 / 4)',
  reign_end: '2026-05-01',
  rollover: 'cap_at_target',
  tag_filter: { id: 't1', path: 'person:alice' },
  window_overlap: null,
});
const NEW = budgetRevision({ id: 'new', effective_from: '2026-05-01' });

const FLIP: Warning = {
  kind: 'budget_sign_flip',
  account_id: null,
  message: 'neighbouring revisions have opposite target signs',
  amounts: [],
};
const REFUSED = Response.json({ kind: 'validation', detail: 'no such day' }, { status: 422 });
/** The connection drops, so the write may have run. */
const DROPPED = new TypeError('connection reset');

type Replies = Record<string, unknown>;
type Args = Record<string, unknown>;

/** `component` in June 2026. A command `replies` does not hold never answers. */
async function mount(component: unknown, props: object, answers: Replies = {}) {
  const replies: Replies = {
    list_budget_revisions: [OLD, NEW],
    get_budget_row_transactions: [],
    list_accounts: [
      assetNode('Expenses', { account_type: 'Expense' }),
      assetNode('Food', { account_type: 'Expense', parent_id: 'expenses' }),
      assetNode('Savings'),
    ],
    list_tags: [{ id: 't1', path: 'person:alice' }],
    ...answers,
  };
  const asked: { command: string; args: Args }[] = [];
  vi.stubGlobal('fetch', async (url: string, init: RequestInit) => {
    const command = url.replace('/rpc/', '');
    asked.push({ command, args: JSON.parse(init.body as string) as Args });
    const answer = replies[command];
    if (answer === undefined) return new Promise(() => {});
    if (answer instanceof Error) throw answer;
    if (answer instanceof Response) return answer.clone();
    const reply = answer instanceof Warned ? answer.reply : { value: answer, warnings: [] };
    return Response.json(JSON.parse(JSON.stringify(reply)));
  });
  let writes!: WriteEpoch;
  let toasts!: ToastStore;
  const view = new BudgetView();
  const newTransaction = new NewTransactionStore();
  const screen = await render(Harness, {
    provide: () => {
      ({ writes, toasts } = provideEditing());
      provideBudgetView(view);
      provideNewTransaction(newTransaction);
      provideSettings(settingsStore(SETTINGS));
      provideFilter(
        new FilterStore(
          () => ({ pathname: '/budget', search: '' }),
          () => {},
          FALLBACK_PERIOD_DEFAULTS,
        ),
      );
    },
    component: component as Component<never>,
    with: props,
  });
  return {
    screen,
    form: screen.getByRole('region', { name: 'revision form' }),
    target: screen.getByRole('textbox', { name: 'target amount' }),
    save: screen.getByRole('button', { name: 'Save', exact: true }),
    replies,
    writes,
    toasts,
    view,
    newTransaction,
    /** The arguments of each call of `command` so far. */
    sent: (command: string) => asked.filter((a) => a.command === command).map(({ args }) => args),
  };
}

/** A write that ran and warned. */
class Warned {
  readonly reply: { value: null; warnings: Warning[] };
  constructor(...warnings: Warning[]) {
    this.reply = { value: null, warnings };
  }
}

const openDetail = (answers: Replies = {}) =>
  mount(BudgetDetail, { node: budgetNode('Groceries'), title: 'Transactions' }, answers);

/** The detail with the older revision open in the form. */
async function amending(answers: Replies = {}) {
  const detail = await openDetail(answers);
  await detail.screen.getByRole('button', { name: /^from 2026-01-01/ }).click();
  await expect.element(detail.target).toHaveValue('(30.00 / 4)');
  return detail;
}

// MARK: Amend

test('amending one field sends that field alone', async () => {
  const { screen, form, save, sent } = await amending({ amend_budget: null });
  await screen.getByRole('textbox', { name: 'Name' }).fill('Meals');
  const listed = sent('list_budget_revisions').length;
  await save.click();
  await expect.element(form).not.toBeInTheDocument();
  expect(sent('amend_budget')).toEqual([
    { budget_id: 'groceries', as_of: '2026-01-01', patch: { name: 'Meals' } },
  ]);
  expect(sent('revise_budget')).toEqual([]);
  // The list shows what was stored.
  await expect.poll(() => sent('list_budget_revisions').length).toBeGreaterThan(listed);
});

test('moving a revision sends every field as stored', async () => {
  const { screen, form, save, sent } = await amending({
    revise_budget: null,
    resolve_effective_date: '2026-02-01',
  });
  await screen.getByLabelText('Effective').fill('2026-02-11');
  await screen.getByRole('button', { name: 'Snap to boundary' }).click();
  await expect.element(screen.getByText('stores 2026-02-01')).toBeVisible();
  await save.click();
  await expect.element(form).not.toBeInTheDocument();
  expect(sent('resolve_effective_date')[0]).toEqual({
    budget_id: 'groceries',
    date: '2026-02-11',
    exclude_revision_id: 'old',
  });
  expect(sent('revise_budget')).toEqual([
    {
      budget_id: 'groceries',
      revision_id: 'old',
      effective_from: '2026-02-01',
      name: 'Food',
      target: '(30.00 / 4)',
      target_currency: 'USD',
      intent: 'limit',
      rollover: 'cap_at_target',
      period: { type: 'monthly' },
      tag_filter: { id: 't1', path: 'person:alice' },
    },
  ]);
});

test('a new revision copies the one in force', async () => {
  const { screen, form, target, save, sent } = await openDetail({ revise_budget: null });
  await screen.getByRole('button', { name: /add revision/ }).click();
  await expect.element(target).toHaveValue('600.00');
  await target.fill('650');
  await save.click();
  await expect.element(form).not.toBeInTheDocument();
  expect(sent('revise_budget')).toMatchObject([
    { revision_id: null, effective_from: '2026-06-15', target: '650', target_currency: 'AUD' },
  ]);
});

test('a target the server would refuse says so and cannot be saved', async () => {
  const { form, target, save } = await amending();
  await target.fill('(30 / 8)');
  await expect.element(form).toMatchTextContent('= $3.75');
  await target.fill('1,50');
  await expect.element(form.getByRole('alert')).toMatchTextContent(/decimal point/);
  await expect.element(save).toBeDisabled();
});

test.each([
  ['refused', REFUSED, "Couldn't save the revision: no such day"],
  ['unanswered', DROPPED, 'so it may have gone through'],
])('a save that is %s keeps what was typed', async (_, answer, text) => {
  const { form, target, save, sent } = await amending({ amend_budget: answer });
  await target.fill('12');
  await save.click();
  await expect.element(form.getByRole('alert')).toMatchTextContent(text);
  await expect.element(target).toHaveValue('12');
  await expect.element(target).toBeEnabled();
  expect(sent('amend_budget')).toHaveLength(1);
});

test('one save runs at a time, and nothing else writes meanwhile', async () => {
  const { screen, target, save, sent } = await amending();
  await target.fill('12');
  await save.dblClick();
  await expect.element(screen.getByRole('button', { name: 'Saving…' })).toBeDisabled();
  await expect.element(screen.getByRole('button', { name: /^remove/ }).first()).toBeDisabled();
  expect(sent('amend_budget')).toHaveLength(1);
});

test('a save that warns stays open, locked, until it is acknowledged', async () => {
  const { screen, form, target, save, replies, sent } = await amending({
    amend_budget: new Warned(FLIP),
  });
  await target.fill('-12');
  // The list then holds the new target, which makes this form's copy old.
  replies.list_budget_revisions = [{ ...OLD, target: amount('-12', 'USD') }, NEW];
  await save.click();
  await expect.element(form).toMatchTextContent('opposite target signs');
  await expect.element(target).toBeDisabled();
  await expect.element(screen.getByRole('button', { name: 'Cancel' })).not.toBeInTheDocument();
  await expect.element(form).not.toMatchTextContent('changed since');
  await screen.getByRole('button', { name: 'Done' }).click();
  await expect.element(form).not.toBeInTheDocument();
  expect(sent('amend_budget')).toHaveLength(1);
});

test.each<[string, BudgetRevisionView[]]>([
  ['changed', [{ ...OLD, target: amount('9', 'USD') }, NEW]],
  ['removed', [NEW]],
])('a revision %s elsewhere is not overwritten', async (_, now) => {
  const { form, target, save, replies, writes } = await amending();
  await target.fill('12');
  replies.list_budget_revisions = now;
  writes.bump();
  await expect.element(form.getByRole('alert')).toMatchTextContent('changed since you opened it');
  await expect.element(save).toBeDisabled();
  await expect.element(target).toHaveValue('12');
});

test('a press on the open revision keeps what was typed', async () => {
  const { screen, target } = await amending();
  await target.fill('12');
  await screen.getByRole('button', { name: /^from 2026-01-01/ }).click();
  await expect.element(target).toHaveValue('12');
});

// MARK: Remove and archive

test.each(['{Enter}', '{Escape}'])('%s on the open question keeps the revision', async (key) => {
  const { screen, sent } = await openDetail();
  const remove = screen.getByRole('button', { name: 'remove the revision from 2026-05-01' });
  await remove.click();
  await expect
    .element(screen.getByRole('group', { name: /^Remove the revision from 2026-05-01\?/ }))
    .toBeVisible();
  await expect.element(screen.getByRole('button', { name: 'Cancel' })).toHaveFocus();
  await userEvent.keyboard(key);
  await expect.element(screen.getByRole('button', { name: 'Cancel' })).not.toBeInTheDocument();
  await expect.element(remove).toHaveFocus();
  expect(sent('remove_budget_revision')).toEqual([]);
});

test('a second press while a removal runs sends nothing', async () => {
  const { screen, sent } = await openDetail();
  await screen
    .getByRole('button', { name: /^remove/ })
    .first()
    .click();
  await screen.getByRole('button', { name: 'Yes, remove' }).dblClick();
  await expect.element(screen.getByRole('button', { name: 'Removing…' })).toBeDisabled();
  expect(sent('remove_budget_revision')).toHaveLength(1);
});

test('a revision that will not go says why, and one that goes closes its form', async () => {
  const { screen, form, replies, sent } = await amending({ remove_budget_revision: REFUSED });
  await screen.getByRole('button', { name: 'remove the revision from 2026-01-01' }).click();
  const yes = screen.getByRole('button', { name: 'Yes, remove' });
  await yes.click();
  await expect
    .element(screen.getByRole('alert'))
    .toMatchTextContent("Couldn't remove the revision from 2026-01-01: no such day");
  await expect.element(form).toBeVisible();
  await expect.element(yes).toHaveFocus();

  replies.remove_budget_revision = null;
  replies.list_budget_revisions = [NEW];
  await yes.click();
  await expect.element(form).not.toBeInTheDocument();
  await expect.element(screen.getByRole('region', { name: 'revisions' })).toHaveFocus();
  expect(sent('remove_budget_revision').at(-1)).toEqual({
    budget_id: 'groceries',
    revision_id: 'old',
  });
  // A budget keeps its last revision.
  await expect.element(screen.getByRole('button', { name: /^remove/ })).not.toBeInTheDocument();
});

test('an archive asks first, shows a failure and closes the detail', async () => {
  const { screen, view, replies, sent } = await openDetail({ archive_budget: REFUSED });
  view.open = 'groceries';
  await screen.getByRole('button', { name: /Archive budget/ }).click();
  expect(sent('archive_budget')).toEqual([]);
  const yes = screen.getByRole('button', { name: 'Yes, archive' });
  await yes.click();
  await expect.element(screen.getByRole('alert')).toMatchTextContent("Couldn't archive the budget");
  expect(view.open).toBe('groceries');

  replies.archive_budget = null;
  await yes.click();
  await expect.poll(() => view.open).toBeNull();
});

test('a new transaction starts on the budget’s account', async () => {
  const { screen, newTransaction } = await openDetail();
  await screen.getByRole('button', { name: /New transaction/ }).click();
  expect(newTransaction.seed?.account).toEqual({ id: 'groceries', name: 'Groceries' });
});

// MARK: Create

test('a new budget takes its intent from the account and starts today', async () => {
  const onclose = vi.fn();
  const { screen, target, sent } = await mount(CreateBudget, { onclose }, { create_budget: null });
  const create = screen.getByRole('button', { name: 'Create' });
  await create.click();
  await expect.element(screen.getByRole('alert')).toHaveTextContent('Please select an account');

  await screen.getByRole('combobox', { name: 'Account' }).selectOptions('Expenses :: Food');
  await expect.element(screen.getByRole('combobox', { name: 'Intent' })).toHaveValue('limit');
  await target.fill('(100 * 2)');
  await create.click();
  await expect.poll(() => onclose.mock.calls.length).toBe(1);
  expect(sent('create_budget')).toEqual([
    {
      account_id: 'food',
      effective_from: '2026-06-15',
      name: null,
      target: '(100 * 2)',
      target_currency: 'AUD',
      intent: 'limit',
      period: { type: 'monthly' },
      rollover: 'reset_to_zero',
      tag_filter: null,
    },
  ]);
});

test('a budget that may exist already is not said to have failed', async () => {
  const onclose = vi.fn();
  const { screen, target, sent } = await mount(
    CreateBudget,
    { onclose },
    { create_budget: DROPPED },
  );
  await screen.getByRole('combobox', { name: 'Account' }).selectOptions('Savings');
  await target.fill('5');
  await screen.getByRole('button', { name: 'Create' }).click();
  await expect
    .element(screen.getByRole('alert'))
    .toMatchTextContent('may have gone through: internal error: network error');
  await expect.element(target).toHaveValue('5');
  expect(onclose).not.toHaveBeenCalled();
  expect(sent('create_budget')).toHaveLength(1);
});
