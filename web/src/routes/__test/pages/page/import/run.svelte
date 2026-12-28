<script lang="ts">
import type { RunState } from '#lib/import/model.ts';
import RunPanel from '#lib/import/RunPanel.svelte';
import { ImportRun } from '#lib/import/run.svelte.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { provideToasts, ToastStore } from '#lib/stores/toasts.svelte.ts';
import { aud, importResult, leg, preview, row } from '#lib/testing/import.ts';
import Specimen from '../../../Specimen.svelte';

provideCurrencies({ list: [], refresh: () => {} });
provideToasts(new ToastStore());

const open = preview({
  new_transactions: 1,
  rows: [row({ kind: 'create' }, { legs: [leg({ amount: aud('42.50') })] })],
});
const failure = {
  message: 'disk full',
  stage: { kind: 'engine' },
  error: { kind: 'internal', detail: 'disk full' },
} as const;

const STATES: [caption: string, state: RunState][] = [
  ['previewing', { kind: 'previewing' }],
  ['nothing to import', { kind: 'previewed', preview: preview(), changed: false }],
  ['committing', { kind: 'committing', preview: open }],
  [
    'done, with everything a run can report',
    {
      kind: 'done',
      warnings: [
        {
          kind: 'balance_drift',
          account_id: null,
          message: 'The statement balance differs.',
          amounts: [],
        },
      ],
      result: importResult({
        new_transactions: 42,
        attached_postings: 3,
        skipped_postings: 7,
        unresolved_account_postings: 7,
        skipped_rejected: 2,
        sources: [
          { source: 'statements/2026-03.csv', status: { kind: 'failed', reason: 'no header row' } },
        ],
        skips_by_cause: [{ cause: 'unresolved account', postings: 7 }],
        unresolved_accounts: ['Assets:Mock Bank:Savings'],
        unresolved_commodities: ['XYZ'],
        created_tags: ['holiday:cairns'],
        created_accounts: ['Expenses:Snacks'],
        declared: [{ account: 'Expenses:Snacks', kind: { kind: 'open' }, date: '2026-01-01' }],
        snapshot: '/backups/ledger_x/20261010-020000000.pre-import.sqlite',
      }),
    },
  ],
  ['failed before writing', { kind: 'failed', failure: { ...failure, batch_id: null } }],
  ['failed after writing', { kind: 'failed', failure: { ...failure, batch_id: 'batch-0001' } }],
  ['the call failed', { kind: 'error', message: 'internal error: connection reset' }],
];

const runs = STATES.map(([caption, state]) => {
  const run = new ImportRun({ written: () => {}, releaseFailed: () => {} });
  run.state = state;
  return { caption, run };
});
</script>

<div class="page">
  {#each runs as { caption, run } (caption)}
    <Specimen {caption}><RunPanel {run} /></Specimen>
  {/each}
</div>

<style lang="scss">
div {
  display: flex;
  flex-direction: column;
  gap: 32px;
}
</style>
