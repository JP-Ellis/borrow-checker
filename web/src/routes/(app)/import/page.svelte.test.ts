import { afterEach, expect, test, vi } from 'vitest';
import { render } from 'vitest-browser-svelte';
import type { CommitResult, ImportBatchInfo } from '#lib/api/generated/contract.ts';
import { provideCatalog } from '#lib/stores/catalog.svelte.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { provideMetaKeys } from '#lib/stores/meta-keys.svelte.ts';
import { provideToasts, ToastStore } from '#lib/stores/toasts.svelte.ts';
import Harness from '#lib/testing/Harness.svelte';
import { aud, batch, discardCounts, importResult, leg, preview, row } from '#lib/testing/import.ts';
import { provideWriteEpoch, WriteEpoch } from '#lib/write-epoch.svelte.ts';
import Page from './+page.svelte';

afterEach(() => vi.unstubAllGlobals());

const success = (value: unknown) => Response.json({ value, warnings: [] });
const failure = (detail: string) => Response.json({ kind: 'internal', detail }, { status: 500 });

const PROFILES = {
  documents_root_set: true,
  profiles: [
    {
      id: 'profile_1',
      name: 'everyday',
      importer: 'csv',
      installed: true,
      config_text: '',
      created_at: '2026-01-05T09:00:00Z',
    },
  ],
};

/** The page over `replies`, which a test can change between requests. */
async function importPage(replies: Record<string, () => Response | Promise<Response>>) {
  const all: typeof replies = {
    list_import_profiles: () => success(PROFILES),
    list_import_batches: () => success([]),
    preview_import: () => success({ kind: 'ready', ...preview({ new_transactions: 1 }) }),
    ...replies,
  };
  const calls: string[] = [];
  vi.stubGlobal('fetch', async (url: string) => {
    const command = url.replace('/rpc/', '');
    calls.push(command);
    return all[command]?.() ?? failure(`no reply for ${command}`);
  });
  const refreshed: string[] = [];
  const writes = new WriteEpoch();
  const toasts = new ToastStore();
  const screen = await render(Harness, {
    provide: () => {
      provideCatalog({
        snapshot: null,
        failed: false,
        refresh: () => void refreshed.push('catalog'),
      });
      provideCurrencies({ list: [], refresh: () => void refreshed.push('currencies') });
      provideMetaKeys({
        list: [],
        add: () => {},
        refresh: () => void refreshed.push('metadata keys'),
      });
      provideWriteEpoch(writes);
      provideToasts(toasts);
    },
    component: Page,
    with: { params: {}, data: {} },
  });
  return {
    screen,
    replies: all,
    refreshed,
    writes,
    toasts,
    count: (command: string) => calls.filter((call) => call === command).length,
  };
}

const EVERY_STORE = ['catalog', 'currencies', 'metadata keys'];

/** Two clicks in one task, before the first can disable the button. */
function clickTwice(button: Element) {
  (button as HTMLElement).click();
  (button as HTMLElement).click();
}

test.each<[string, Response, Response, string | RegExp, string]>([
  [
    'both lists',
    success(PROFILES),
    success([batch()]),
    'everyday',
    '42 new · 3 attached · 7 skipped',
  ],
  [
    'neither',
    success({ documents_root_set: true, profiles: [] }),
    success([]),
    /^No import profiles\./,
    'No imports yet. Preview a profile above to start one.',
  ],
  [
    'two failures',
    failure('boom'),
    failure('bang'),
    'Failed to load import profiles: internal error: boom',
    'Failed to load import history: internal error: bang',
  ],
])('the page shows skeletons, then %s', async (_, profiles, batches, first, second) => {
  const gate = Promise.withResolvers<void>();
  const { screen } = await importPage({
    list_import_profiles: () => gate.promise.then(() => profiles),
    list_import_batches: () => gate.promise.then(() => batches),
  });
  const loading = screen.getByRole('table', { name: 'import profiles loading' });
  await expect.element(loading).toBeInTheDocument();
  await expect.element(screen.getByRole('status')).toBeInTheDocument();

  gate.resolve();

  const section = (name: string) => screen.getByRole('region', { name });
  await expect.element(section('Profiles').getByText(first)).toBeInTheDocument();
  await expect.element(section('History').getByText(second)).toBeInTheDocument();
  await expect.element(loading).not.toBeInTheDocument();
});

test('a double click on Commit commits once, then refreshes what an import can change', async () => {
  const { screen, count, refreshed, writes } = await importPage({
    commit_import: () => success({ kind: 'imported', ...importResult({ new_transactions: 1 }) }),
  });
  await screen.getByRole('button', { name: 'Preview', exact: true }).click();
  const commit = screen.getByTestId('import-commit');
  await expect.element(commit).toBeEnabled();

  const listed = count('list_import_batches');
  clickTwice(commit.element());

  await expect.element(screen.getByTestId('import-outcome').getByText('1 new')).toBeVisible();
  expect(count('commit_import')).toBe(1);
  expect(refreshed).toEqual(EVERY_STORE);
  expect(writes.value).toBe(1);
  await expect.poll(() => count('list_import_batches')).toBeGreaterThan(listed);
});

const failedCommit = (batch_id: string | null): CommitResult => ({
  kind: 'failed',
  stage: { kind: 'engine' },
  message: 'disk full',
  error: { kind: 'internal', detail: 'disk full' },
  batch_id,
});
const STAGE = 'Import failed at the engine stage: disk full';

test.each<[string, () => Response, string, boolean]>([
  ['before writing', () => success(failedCommit(null)), STAGE, false],
  [
    'after writing',
    () => success(failedCommit('batch-0001')),
    `${STAGE} The run stopped after writing; its rows stay until the batch is discarded. Review and discard the batch`,
    true,
  ],
  ['with no answer', () => failure('connection reset'), 'internal error: connection reset', true],
])('a commit that failed %s keeps saying so', async (_, reply, message, refreshes) => {
  const { screen, replies, refreshed } = await importPage({ commit_import: reply });
  await screen.getByRole('button', { name: 'Preview', exact: true }).click();
  await screen.getByTestId('import-commit').click();
  const alert = screen.getByTestId('import-profile-row-everyday').getByRole('alert');
  await expect.element(alert).toHaveTextContent(message);
  expect(refreshed).toEqual(refreshes ? EVERY_STORE : []);

  replies.list_import_profiles = () => failure('boom');
  replies.list_import_batches = () => failure('boom');
  window.dispatchEvent(new Event('focus'));

  await expect.element(screen.getByText(/^Failed to load import history/)).toBeInTheDocument();
  await expect.element(alert).toHaveTextContent(message);
});

const COUNTS = discardCounts({ removed_postings: 4 });
const READY = () => success({ kind: 'ready', counts: COUNTS, snapshot_planned: true });
const DISCARD = { counts: COUNTS, discarded_at: '2026-10-10T02:00:00Z', snapshot: null };

test('a double click on Discard discards once, then refreshes what an import can change', async () => {
  let listed: ImportBatchInfo = batch();
  const { screen, count, refreshed, writes } = await importPage({
    list_import_batches: () => success([listed]),
    preview_discard: READY,
    discard_batch: () => {
      listed = batch({ state: { kind: 'discarded' }, discard: DISCARD });
      return success(DISCARD);
    },
  });
  await screen.getByTestId('discard-arm').click();
  const confirm = screen.getByTestId('discard-confirm');
  await expect.element(confirm).toBeEnabled();

  clickTwice(confirm.element());

  await expect.element(screen.getByText('Removed 4 postings.')).toBeInTheDocument();
  expect(count('discard_batch')).toBe(1);
  expect(refreshed).toEqual(EVERY_STORE);
  expect(writes.value).toBe(1);
  await expect.element(screen.getByTestId('discard-arm')).not.toBeInTheDocument();
});

test('a discard that failed keeps saying so while History fails and recovers', async () => {
  const { screen, replies, refreshed } = await importPage({
    list_import_batches: () => success([batch()]),
    preview_discard: READY,
    discard_batch: () => failure('disk full'),
  });
  await screen.getByTestId('discard-arm').click();
  await screen.getByTestId('discard-confirm').click();
  const message = screen.getByText('internal error: disk full');
  await expect.element(message).toBeInTheDocument();
  expect(refreshed).toEqual([]);

  replies.list_import_batches = () => failure('boom');
  window.dispatchEvent(new Event('focus'));
  await expect.element(screen.getByText(/^Failed to load import history/)).toBeInTheDocument();
  replies.list_import_batches = () => success([batch()]);
  window.dispatchEvent(new Event('focus'));

  await expect.element(message).toBeInTheDocument();
});

test('a discard that fails behind another open discard says so in a toast', async () => {
  const held = Promise.withResolvers<Response>();
  const { screen, toasts } = await importPage({
    list_import_batches: () => success([batch(), batch({ id: 'batch-0002' })]),
    preview_discard: READY,
    discard_batch: () => held.promise,
  });
  const first = screen.getByTestId('import-batch-row-batch-0001');
  const second = screen.getByTestId('import-batch-row-batch-0002');
  await first.getByTestId('discard-arm').click();
  await first.getByTestId('discard-confirm').click();
  await second.getByTestId('discard-arm').click();
  await expect.element(second.getByTestId('discard-confirm')).toBeEnabled();

  held.resolve(failure('disk full'));

  await expect
    .poll(() => toasts.items.map(({ message }) => message))
    .toEqual(['Could not discard the batch: internal error: disk full']);
  await expect.element(second.getByTestId('discard-confirm')).toBeEnabled();
});

test('rows, legs, totals and messages that repeat all show', async () => {
  const twice = <T>(item: T): [T, T] => [item, item];
  const diagnostic = { location: 'row 1', cause: 'ignored column', detail: 'Balance' };
  const repeated = row(
    { kind: 'create' },
    { legs: twice(leg({ amount: aud('5.00') })), diagnostics: twice(diagnostic) },
  );
  const { screen } = await importPage({
    preview_import: () =>
      success({
        kind: 'ready',
        ...preview({
          rows: twice(repeated),
          warnings: twice({
            kind: 'posting_into_archived_account' as const,
            account_id: null,
            message: 'A warning.',
            amounts: [],
          }),
          other_diagnostics: twice(diagnostic),
          sources: twice({ source: 'a.csv', status: { kind: 'failed', reason: 'empty' } }),
        }),
      }),
  });
  await screen.getByRole('button', { name: 'Preview', exact: true }).click();

  await expect.element(screen.getByTestId('import-preview')).toBeInTheDocument();
  expect(screen.getByText('Expenses:Groceries').elements()).toHaveLength(4);
  expect(screen.getByText('A warning.').elements()).toHaveLength(2);
  expect(screen.getByTestId('import-blocker-file').elements()).toHaveLength(2);
});
