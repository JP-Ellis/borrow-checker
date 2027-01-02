import '../../app.scss';
import { tick } from 'svelte';
import { afterEach, expect, test, vi } from 'vitest';
import { page, userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-svelte';
import type {
  ReportGroup,
  ReportItem,
  ReportTransactionGroups,
} from '#lib/api/generated/contract.ts';
import type { ToastStore } from '#lib/stores/toasts.svelte.ts';
import { amount } from '#lib/testing/accounts.ts';
import { accountsOf, provideEditing } from '#lib/testing/editing.ts';
import Harness from '#lib/testing/Harness.svelte';
import { transactionBlocks } from '#lib/testing/reports.ts';
import { SaveServer } from '#lib/testing/saves.ts';
import { groupAnchor } from './groups.ts';
import ReportTransactions from './ReportTransactions.svelte';

afterEach(() => vi.unstubAllGlobals());
const [PURCHASES, PAYMENT] = transactionBlocks() as [
  ReportTransactionGroups,
  ReportTransactionGroups,
];
const [ALEX, SAM, JOINT] = PURCHASES.groups as [ReportGroup, ReportGroup, ReportGroup];
const [HAIRCUT, CINEMA] = ALEX.items as [ReportItem, ReportItem];

const block = (...groups: ReportGroup[]): ReportTransactionGroups => ({ title: null, groups });

async function show(shown: ReportTransactionGroups, ...open: string[]) {
  await page.viewport(1000, 800);
  const transactions = shown.groups.flatMap(({ items }) =>
    items.map(({ transaction }) => transaction),
  );
  const server = new SaveServer(transactions);
  vi.stubGlobal('fetch', server.fetch);
  const props = $state({
    block: shown,
    nodes: accountsOf(transactions),
    open: new Set(open),
    ontoggle: (key: string) => {
      props.open = props.open.symmetricDifference(new Set([key]));
    },
  });
  let toasts = {} as ToastStore;
  const screen = await render(Harness, {
    provide: () => {
      ({ toasts } = provideEditing());
    },
    component: ReportTransactions,
    with: props,
  });
  return {
    screen,
    props,
    server,
    toasts,
    heading: (name: RegExp) => screen.getByRole('button', { name }),
    row: (id: string) => screen.container.querySelectorAll<HTMLElement>(`[data-tx-id="${id}"]`),
    editor: screen.getByRole('region', { name: 'transaction details' }),
  };
}

test('a group heading shows its label, count and total', async () => {
  const { heading } = await show(PURCHASES);
  await expect.element(heading(/Alex/)).toMatchTextContent(/Alex \(2\)\s*A\$55\.00/);
  await expect.element(heading(/Alex/)).toHaveAttribute('aria-expanded', 'false');
});

test('opening a group lists its transactions with the counted amount', async () => {
  const { screen, heading, row } = await show(PURCHASES);
  await expect.element(screen.getByText('Haircut')).not.toBeInTheDocument();
  await heading(/Alex/).click();
  await expect.element(screen.getByText('Haircut')).toBeVisible();
  const cell = (name: string) => row('haircut')[0]?.querySelector(`.${name}`);
  expect(cell('amount')).toHaveTextContent('A$30.00');
  expect(cell('date')).toHaveTextContent('2026-12-02');
  await expect.element(screen.getByText('Groceries')).not.toBeInTheDocument();
});

test('a note shows beneath its row', async () => {
  const { screen, row } = await show(PURCHASES, JOINT.key);
  const note = screen.getByText('no usable processed date');
  await expect.element(note).toBeVisible();
  expect(row('cinema')[0]?.nextElementSibling).toBe(note.element());
});

test('an item without a figure shows a dash', async () => {
  const { row } = await show(PAYMENT, 'report:Payment');
  expect(row('payment')[0]?.querySelector('.amount')).toMatchTextContent(/^—/);
});

test('an empty group cannot be opened', async () => {
  const { screen, props, heading } = await show(block({ ...SAM, items: [] }), SAM.key);
  await expect.element(heading(/Sam/)).toHaveAttribute('aria-disabled', 'true');
  (heading(/Sam/).element() as HTMLElement).click();
  expect([...props.open]).toEqual([SAM.key]);
  await expect.element(heading(/Sam/)).toHaveAttribute('aria-expanded', 'false');
  await expect.element(screen.getByText('// no transactions')).toBeVisible();
});

test('a group is found by its anchor', async () => {
  const key = 'report:a b/ü"#%';
  await show(block({ ...SAM, key }));
  expect(document.getElementById(groupAnchor(key))).toMatchTextContent('Sam');
});

// MARK: The editor

test('a shared purchase opens one editor, and Escape closes it', async () => {
  const shared = { ...CINEMA, amount: amount('12.50') };
  const { row, editor } = await show(
    block({ ...ALEX, items: [shared] }, { ...SAM, items: [shared] }),
    ALEX.key,
    SAM.key,
  );
  const [, second] = row('cinema_alex');
  await userEvent.click(second as HTMLElement);
  await expect.element(editor).toBeVisible();
  expect(editor.elements()).toHaveLength(1);
  expect(second).toHaveAttribute('aria-expanded', 'true');

  await userEvent.keyboard('{Escape}');
  await expect.element(editor).not.toBeInTheDocument();
});

test('an open editor does not pass to the item that takes its place', async () => {
  const { row, props, editor } = await show(block(ALEX), ALEX.key);
  await userEvent.click(row('haircut')[0] as HTMLElement);
  await expect.element(editor).toBeVisible();
  props.block = block({ ...ALEX, items: [CINEMA] });
  await expect.element(editor).not.toBeInTheDocument();
});

test('an editor stays closed after its group was closed', async () => {
  const { row, heading, editor } = await show(block(ALEX), ALEX.key);
  await userEvent.click(row('haircut')[0] as HTMLElement);
  await heading(/Alex \(/).click();
  await expect.element(editor).not.toBeInTheDocument();
  await heading(/Alex \(/).click();
  await vi.waitFor(() => expect(row('haircut')).toHaveLength(1));
  await expect.element(editor).not.toBeInTheDocument();
});

test('an editor stays closed when a later report lists its row again', async () => {
  const { row, props, editor } = await show(block(ALEX), ALEX.key);
  await userEvent.click(row('haircut')[0] as HTMLElement);
  await expect.element(editor).toBeVisible();
  props.block = block({ ...ALEX, items: [CINEMA] });
  await vi.waitFor(() => expect(row('haircut')).toHaveLength(0));
  props.block = block(ALEX);
  await vi.waitFor(() => expect(row('haircut')).toHaveLength(1));
  await expect.element(editor).not.toBeInTheDocument();
});

// MARK: Saves

const WARNED = 'Transaction saved with warnings\nclosed';

/** Opens the haircut, and saves it over a server that warns. */
async function saveHaircut() {
  const setup = await show(block(ALEX), ALEX.key);
  const { screen, server, row } = setup;
  const button = screen.getByRole('button', { name: 'save transaction' });
  /** Presses save, without waiting for the answer. */
  const press = async (description: string) => {
    await screen.getByPlaceholder('description').fill(description);
    await button.click();
  };
  const save = async (description: string) => {
    await press(description);
    // It goes once the save has been read back.
    await expect.element(button).not.toBeInTheDocument();
  };
  server.warnings = ['closed'];
  await userEvent.click(row('haircut')[0] as HTMLElement);
  await save('Trim');
  const band = screen.getByTestId('tx-warnings');
  await expect.element(band).toMatchTextContent('closed');
  return { ...setup, band, press, save };
}

const messages = (toasts: ToastStore) => toasts.items.map(({ message }) => message);

test('the warnings of a save stay in the editor while the new report lists its row', async () => {
  const { props, toasts, band, heading } = await saveHaircut();
  props.block = block({ ...ALEX, label: 'Alex B' });
  await expect.element(heading(/Alex B/)).toBeVisible();
  await expect.element(band).toBeVisible();

  // They have been read, so closing the row does not repeat them.
  await userEvent.click(heading(/Alex B/).element());
  await expect.element(band).not.toBeInTheDocument();
  expect(messages(toasts)).toEqual([]);
});

test('a clean save drops the warnings of the one before', async () => {
  const { server, toasts, editor, row, save } = await saveHaircut();
  server.warnings = [];
  await save('Trim again');
  await userEvent.click(row('haircut')[0] as HTMLElement);
  await expect.element(editor).not.toBeInTheDocument();
  expect(messages(toasts)).toEqual([]);
});

test('a late save of a closed row leaves the warnings of the open one pending', async () => {
  const { props, server, toasts, row, press, save } = await saveHaircut();
  const { promise, resolve } = Promise.withResolvers<void>();
  server.hold = promise;
  await press('Trim again');
  await vi.waitFor(() => expect(row('haircut')).toHaveLength(1));
  await userEvent.click(row('cinema_alex')[0] as HTMLElement);
  // The haircut's first warning went to a toast with its editor.
  await vi.waitFor(() => expect(messages(toasts)).toEqual([WARNED]));
  server.hold = undefined;
  await save('Film');
  resolve();
  await vi.waitFor(() => expect(messages(toasts)).toEqual([WARNED, WARNED]));

  props.block = block({ ...ALEX, items: [HAIRCUT] });
  await vi.waitFor(() => expect(messages(toasts)).toEqual([WARNED, WARNED, WARNED]));
});

test('the warnings of a save outlast a row that the new report drops', async () => {
  const { props, toasts } = await saveHaircut();
  props.block = block({ ...ALEX, items: [CINEMA] });
  await vi.waitFor(() => expect(messages(toasts)).toEqual([WARNED]));
});

test('the warnings of a save outlast the list', async () => {
  const { screen, toasts } = await saveHaircut();
  await screen.unmount();
  expect(messages(toasts)).toEqual([WARNED]);
});

test('a save that ends after its list is gone still shows its warnings', async () => {
  const { screen, server, toasts, press } = await saveHaircut();
  const { promise, resolve } = Promise.withResolvers<void>();
  server.hold = promise;
  await press('Trim again');
  await screen.unmount();
  expect(messages(toasts)).toEqual([WARNED]);
  resolve();
  await vi.waitFor(() => expect(messages(toasts)).toEqual([WARNED, WARNED]));
});

// MARK: The focus

test.each<[string, ReportGroup[], RegExp]>([
  [
    'its group, when the row has left it',
    [
      { ...JOINT, items: [] },
      { ...ALEX, items: [] },
    ],
    /Alex/,
  ],
  ['the first group, when its own is gone', [SAM, JOINT], /Sam/],
])('a save moves the focus, without a scroll, to the heading of %s', async (_, groups, name) => {
  const { screen, props, heading } = await saveHaircut();
  screen.container.style.paddingBlockEnd = '3000px';
  window.scrollTo(0, 3000);
  props.block = block(...groups);
  await expect.element(heading(name)).toHaveFocus();
  await expect.element(heading(name)).not.toBeInViewport();
});

test('a row that leaves takes no focus from elsewhere', async () => {
  const { screen, props, row } = await saveHaircut();
  const elsewhere = document.createElement('input');
  screen.container.append(elsewhere);
  elsewhere.focus();
  props.block = block(SAM);
  await vi.waitFor(() => expect(row('haircut')).toHaveLength(0));
  await tick();
  expect(elsewhere).toHaveFocus();
});

test('Escape in an editor returns the focus to its row', async () => {
  const { screen, row, editor } = await show(block(ALEX), ALEX.key);
  await userEvent.click(row('haircut')[0] as HTMLElement);
  (screen.getByRole('button', { name: '+ posting' }).element() as HTMLElement).focus();
  await userEvent.keyboard('{Escape}');
  await expect.element(editor).not.toBeInTheDocument();
  expect(row('haircut')[0]).toHaveFocus();
});
