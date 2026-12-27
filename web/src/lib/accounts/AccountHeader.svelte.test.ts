import { afterEach, expect, test, vi } from 'vitest';
import { userEvent } from 'vitest/browser';
import { render } from 'vitest-browser-svelte';
import type { AccountDetail, CommandName } from '#lib/api/generated/contract.ts';
import { today } from '#lib/period.ts';
import { provideCatalog } from '#lib/stores/catalog.svelte.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { provideToasts, ToastStore } from '#lib/stores/toasts.svelte.ts';
import { assetNode, detailOf } from '#lib/testing/accounts.ts';
import Harness from '#lib/testing/Harness.svelte';
import { provideWriteEpoch, WriteEpoch } from '#lib/write-epoch.svelte.ts';
import AccountHeader from './AccountHeader.svelte';

const navigation = vi.hoisted(() => ({ goto: vi.fn() }));
vi.mock('$app/navigation', () => navigation);

afterEach(() => {
  vi.unstubAllGlobals();
  navigation.goto.mockReset();
});

const JAR = assetNode('Jar');
const SPARE = { id: 'spare', name: 'Jar :: Spare' };
const TRAVEL = { id: 'travel', name: 'Jar :: Travel' };

const closePreview = (cascade = [SPARE], postings_after = 0) => ({
  cascade,
  balances: [],
  postings_after,
});

/** The header of `Jar`. A write stays open until the test settles it. */
async function header(fields: Partial<AccountDetail> = {}) {
  const detail = $state({ value: detailOf(JAR, fields), failed: false, outdated: false });
  const previews = {
    preview_close_account: closePreview([]) as unknown,
    preview_archive_account: { cascade: [], no_close_date: true } as unknown,
  };
  const sent: {
    command: string;
    args: unknown;
    settle: (body: unknown, status?: number) => void;
  }[] = [];
  vi.stubGlobal('fetch', (url: string, init: RequestInit) => {
    const command = url.replace('/rpc/', '') as CommandName;
    if (command === 'preview_close_account' || command === 'preview_archive_account') {
      return Promise.resolve(Response.json({ value: previews[command], warnings: [] }));
    }
    const { promise, resolve } = Promise.withResolvers<Response>();
    sent.push({
      command,
      args: JSON.parse(init.body as string),
      settle: (body, status = 200) => resolve(Response.json(body, { status })),
    });
    return promise;
  });
  const writes = new WriteEpoch();
  const toasts = new ToastStore();
  const refresh = vi.fn();
  const screen = await render(Harness, {
    provide: () => {
      provideCurrencies({ list: [], refresh: () => {} });
      provideWriteEpoch(writes);
      provideToasts(toasts);
      provideCatalog({ snapshot: null, failed: false, refresh });
    },
    component: AccountHeader,
    with: { node: JAR, detail },
  });
  const button = (name: string) => screen.getByRole('button', { name, exact: true });
  return { screen, detail, previews, sent, writes, toasts, refresh, button };
}

const DONE = { value: null, warnings: [] };
const REFUSED = [{ kind: 'internal', detail: 'disk full' }, 500] as const;

test.each<[string, Partial<AccountDetail>, string[], unknown]>([
  ['close', {}, ['close…', 'close'], { id: 'jar', on: today(), cascade: false }],
  ['archive', {}, ['archive…', 'archive'], { id: 'jar', cascade: false }],
  ['reopen', { closed_on: '2026-06-30' }, ['reopen'], { id: 'jar' }],
  ['unarchive', { archived: true }, ['unarchive'], { id: 'jar' }],
])(
  'a double click runs %s once, and a failure stays in view',
  async (action, fields, path, args) => {
    const { screen, sent, writes, refresh, button } = await header(fields);
    for (const name of path.slice(0, -1)) await button(name).click();
    const confirm = button(path.at(-1) ?? '');
    await expect.element(confirm).toBeEnabled();

    await userEvent.dblClick(confirm);
    await expect.element(confirm).toBeDisabled();
    expect(sent.map(({ command }) => command)).toEqual([`${action}_account`]);
    expect(sent[0]?.args).toEqual(args);

    sent[0]?.settle(...REFUSED);
    await expect.element(screen.getByRole('alert')).toHaveTextContent('internal error: disk full');
    expect([writes.value, refresh.mock.calls.length]).toEqual([0, 0]);

    await confirm.click();
    await expect.element(screen.getByRole('alert')).not.toBeInTheDocument();
    sent[1]?.settle(DONE);
    await expect.poll(() => [writes.value, refresh.mock.calls.length]).toEqual([1, 1]);
    expect(navigation.goto.mock.calls).toEqual(
      action === 'archive' ? [['/settings?section=accounts&focus=jar']] : [],
    );
  },
);

test('an action that landed waits for the details it changed', async () => {
  const { detail, button } = await header({ closed_on: '2026-06-30' });
  await expect.element(button('reopen')).toBeEnabled();
  detail.outdated = true;
  await expect.element(button('reopen')).toBeDisabled();
});

test('a failure after the header has gone shows as a toast', async () => {
  const { screen, sent, toasts, button } = await header({ archived: true });
  await button('unarchive').click();
  await screen.unmount();
  sent[0]?.settle(...REFUSED);
  await expect
    .poll(() => toasts.items.map(({ message }) => message))
    .toEqual(["Couldn't unarchive Jar: internal error: disk full"]);
});

test('a tick covers only the sub-accounts it was given for', async () => {
  const { screen, previews, sent, button } = await header();
  previews.preview_close_account = closePreview([SPARE], 1);
  await button('close…').click();
  const box = screen.getByRole('checkbox', { name: 'close these too' });
  await expect.element(button('close')).toBeDisabled();
  await box.click();
  await expect.element(button('close')).toBeEnabled();

  // A new date with the same sub-accounts keeps the tick.
  const date = screen.getByLabelText('close on');
  await date.fill('2026-06-01');
  await expect.element(screen.getByText('1 posting falls after 2026-06-01')).toBeVisible();
  await expect.element(box).toBeChecked();

  previews.preview_close_account = closePreview([SPARE, TRAVEL]);
  await date.fill('2026-05-01');
  await expect.element(screen.getByText('Jar :: Travel')).toBeVisible();
  await expect.element(box).not.toBeChecked();
  await expect.element(button('close')).toBeDisabled();

  await box.click();
  await button('close').click();
  await expect
    .poll(() => sent.map(({ args }) => args))
    .toEqual([{ id: 'jar', on: '2026-05-01', cascade: true }]);
});

test('closing needs a date', async () => {
  const { screen, button } = await header();
  await button('close…').click();
  await expect.element(button('close')).toBeEnabled();
  await screen.getByLabelText('close on').fill('');
  await expect.element(screen.getByText('enter a close date')).toBeVisible();
  await expect.element(button('close')).toBeDisabled();
});
