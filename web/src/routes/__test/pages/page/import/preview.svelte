<script lang="ts">
import RunPanel from '#lib/import/RunPanel.svelte';
import { ImportRun } from '#lib/import/run.svelte.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { provideToasts, ToastStore } from '#lib/stores/toasts.svelte.ts';
import { aud, leg, preview, row } from '#lib/testing/import.ts';

provideCurrencies({ list: [], refresh: () => {} });
provideToasts(new ToastStore());

const CHECKING = 'Assets:Mock Bank:Checking';
const paid = leg({ account: CHECKING, amount: aud('-42.50') });
const spent = leg({ amount: aud('42.50') });

const run = new ImportRun({ written: () => {}, releaseFailed: () => {} });
run.filter = new Set(['create', 'attach', 'already_imported', 'conflict', 'skipped', 'rejected']);
run.state = {
  kind: 'previewed',
  changed: true,
  preview: preview({
    new_transactions: 206,
    attached_postings: 1,
    already_imported: 1,
    skipped_postings: 3,
    unresolved_account_postings: 1,
    unresolved_commodity_postings: 1,
    other_skipped_postings: 1,
    skipped_rejected: 2,
    sources: [
      {
        source: 'statements/2026-03.csv',
        status: { kind: 'failed', reason: "bad value for field 'Date'" },
      },
    ],
    unresolved_accounts: [{ name: 'Assets:Mock Bank:Savings', postings: 1 }],
    unresolved_commodities: [{ name: 'XYZ', postings: 1 }],
    skips_by_cause: [
      { cause: 'unresolved account', postings: 1 },
      { cause: 'unregistered commodity', postings: 1 },
      { cause: 'ambiguous residual', postings: 1 },
    ],
    warnings: [
      {
        kind: 'posting_before_account_opened',
        account_id: null,
        message: 'A posting on 2026-01-05 but the account opened on 2026-01-10',
        amounts: [],
      },
    ],
    balance_checks: [
      {
        account: CHECKING,
        commodity: 'AUD',
        from: '2026-01-05',
        to: '2026-01-31',
        status: { kind: 'agreed' },
      },
    ],
    would_create_accounts: ['Expenses:Snacks'],
    declared: [{ account: 'Expenses:Snacks', kind: { kind: 'open' }, date: '2026-01-01' }],
    would_create_tags: ['holiday:cairns'],
    account_totals: [
      { account: CHECKING, amounts: [aud('-1284.56'), { ...aud('20'), currency_code: 'USD' }] },
      { account: 'Expenses:Groceries', amounts: [] },
    ],
    rows: [
      row({ kind: 'create' }, { legs: [paid, spent], drift: 'The statement balance differs.' }),
      row({ kind: 'attach', owner: 'transaction_1' }, { legs: [paid] }),
      row(
        { kind: 'already_imported', owner: 'transaction_2' },
        { legs: [paid, { ...spent, fate: { kind: 'rejected' }, tombstone: 'source_ref_1' }] },
      ),
      row({ kind: 'conflict', owners: ['transaction_3', 'transaction_4'] }, { legs: [paid] }),
      row(
        { kind: 'skipped', cause: 'unresolved account' },
        {
          legs: [{ ...paid, fate: { kind: 'skipped', cause: 'unresolved account' } }],
          diagnostics: [
            {
              location: 'statement.csv data row 1',
              cause: 'unresolved account',
              detail: 'Assets:Mock Bank:Savings names no account',
            },
          ],
        },
      ),
      row({ kind: 'rejected', deleted: 'transaction_5' }, { legs: [paid] }),
      ...Array.from({ length: 205 }, () => row({ kind: 'create' }, { legs: [paid, spent] })),
    ],
    other_diagnostics: [
      { location: 'statement.csv header', cause: 'ignored column', detail: 'Balance' },
    ],
  }),
};
</script>

<div class="page"><RunPanel {run} /></div>
