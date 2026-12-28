<script lang="ts">
import type { ComponentProps } from 'svelte';
import { ApiError } from '#lib/api/generated/contract.ts';
import BudgetRevisions from '#lib/budget/BudgetRevisions.svelte';
import BudgetTransactions from '#lib/budget/BudgetTransactions.svelte';
import { NewTransactionStore, provideNewTransaction } from '#lib/stores/new-transaction.svelte.ts';
import { provideSettings, settingsStore } from '#lib/stores/settings.svelte.ts';
import { amount } from '#lib/testing/accounts.ts';
import { budgetNode, budgetRevision, countedRow, loaded } from '#lib/testing/budget.ts';
import { idleWrite } from '#lib/testing/budget-write.ts';
import { accountsOf, provideEditing } from '#lib/testing/editing.ts';
import { leg, payee } from '#lib/testing/register.ts';
import { SETTINGS } from '#lib/testing/settings.ts';
import Specimen from '../../../Specimen.svelte';

provideEditing();
provideSettings(settingsStore(SETTINGS));
provideNewTransaction(new NewTransactionStore());

const FAILED = new ApiError({ kind: 'internal', detail: 'database is locked' });
const LOADING = { value: undefined, error: undefined, busy: true };

// MARK: Revisions

const window = (start: string, end: string, covers_full_window = false) => ({
  start,
  end,
  covers_full_window,
});
const TIMELINE = [
  budgetRevision({ id: 'past', reign_end: '2026-04-01', window_overlap: null, target: null }),
  budgetRevision({
    id: 'expression',
    effective_from: '2026-04-01',
    reign_end: '2026-06-15',
    target: amount('-7.50'),
    target_expr: '-(30.00 / 4)',
    sign_flip: true,
    window_overlap: window('2026-06-01', '2026-06-15'),
  }),
  budgetRevision({
    id: 'latest',
    effective_from: '2026-06-15',
    rollover: 'cap_at_target',
    window_overlap: window('2026-06-15', '2026-07-01'),
  }),
];

const REVISIONS: readonly [
  caption: string,
  props: Partial<ComponentProps<typeof BudgetRevisions>>,
  /** The date of the revision whose × is pressed. */
  press?: string,
][] = [
  ['revisions loading', { revisions: LOADING }],
  ['revisions failed', { revisions: { value: undefined, error: FAILED, busy: false } }],
  ['one revision, which stays', { revisions: loaded([budgetRevision()]) }],
  ['past, tracking and partial, an expression, a sign flip', {}],
  ['the question before a removal', {}, '2026-04-01'],
  [
    'a removal the server refused',
    {
      write: idleWrite(
        'remove',
        "Couldn't remove the revision from 2026-04-01: database is locked",
      ),
    },
    '2026-04-01',
  ],
];

/** Presses the × of the revision from `date`. */
function removes(date: string | undefined) {
  return (element: HTMLElement) => {
    const label = `remove the revision from ${date}`;
    element.querySelector<HTMLElement>(`[aria-label="${label}"]`)?.click();
  };
}

// MARK: Transactions

const CHECKING = 'Assets :: Checking';
const PREMIUM = {
  ...leg('Expenses :: Insurance', '1200.00'),
  spread_from: '2026-01-01',
  spread_until: '2026-12-31',
};
const GROCER = leg('Expenses :: Groceries', '84.20');
const ABROAD = leg('Expenses :: Groceries', '20.00', 'USD');
const ROWS = [
  countedRow(
    {
      id: 'grocer',
      date: '2026-06-12',
      metadata: payee('Generic Grocer'),
      tags: [{ id: 'food', path: 'food' }],
      postings: [GROCER, leg(CHECKING, '-84.20')],
    },
    [GROCER.id],
    { contribution: amount('84.20'), bucket: 'Groceries', double_counted: true },
  ),
  countedRow(
    {
      id: 'abroad',
      date: '2026-06-03',
      metadata: payee('Foreign Shop'),
      postings: [ABROAD, leg(CHECKING, '-20.00', 'USD')],
    },
    [ABROAD.id],
    { unvalued: [amount('20.00', 'USD')] },
  ),
  countedRow(
    {
      id: 'premium',
      date: '2026-01-01',
      metadata: payee('Insurance Co'),
      postings: [PREMIUM, leg(CHECKING, '-1200.00')],
    },
    [PREMIUM.id],
    { contribution: amount('98.63') },
  ),
];
const NODES = accountsOf(ROWS.map((row) => row.transaction));

const TRANSACTIONS: readonly [
  caption: string,
  props: Partial<ComponentProps<typeof BudgetTransactions>>,
][] = [
  ['transactions loading', { transactions: LOADING }],
  ['transactions failed', { transactions: { value: undefined, error: FAILED, busy: false } }],
  ['a reload failed', { transactions: { value: ROWS, error: FAILED, busy: false } }],
  ['no transactions', { transactions: loaded([]) }],
  ['chips, a spread bill and a leftover row’s title', { title: 'Spend with no budget' }],
];
</script>

<div class="showcase">
  {#each REVISIONS as [caption, props, press] (caption)}
    <Specimen {caption}>
      <div class="narrow" {@attach removes(press)}>
        <BudgetRevisions
          budget={budgetNode('Groceries')}
          revisions={loaded(TIMELINE)}
          tags={[]}
          write={idleWrite()}
          onarchived={() => {}}
          {...props}
        />
      </div>
    </Specimen>
  {/each}
  {#each TRANSACTIONS as [caption, props] (caption)}
    <Specimen {caption}>
      <BudgetTransactions
        title="Transactions"
        transactions={loaded(ROWS)}
        nodes={NODES}
        start="2026-06-01"
        {...props}
      />
    </Specimen>
  {/each}
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 32px;
  padding: 24px;
  max-width: 1000px;
}

/* The width of the detail's first column. */
.narrow { max-width: 320px; }
</style>
