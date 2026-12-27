<script lang="ts">
import type { Amount, DecimalString, Posting, RegisterRow } from '#lib/api/generated/contract.ts';
import type { Balance } from '#lib/components/BalanceCell.svelte';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { leg, payee, registerRow } from '#lib/testing/register.ts';
import TransactionRow from '#lib/transactions/TransactionRow.svelte';
import Specimen from '../../Specimen.svelte';

provideCurrencies({ list: [], refresh: () => {} });

const amount = (value: string, currency_code = 'AUD'): Amount => ({
  value: value as DecimalString,
  currency_code,
});
const tags = (...paths: string[]) => paths.map((path) => ({ id: path, path }));

const PAIR = [leg('Assets :: Checking', '-84.20'), leg('Expenses :: Groceries', '84.20')];
const SPLIT = [
  leg('Assets :: Checking', '-120.00'),
  leg('Expenses :: Food :: Dining', '80.00'),
  leg('Expenses :: Food :: Groceries', '40.00'),
];
const headline = [amount('-84.20')];

const CASES: readonly [caption: string, row: RegisterRow][] = [
  [
    'reconciled',
    registerRow({ id: 'a', metadata: payee('Generic Grocer'), postings: PAIR }, { headline }),
  ],
  [
    'unreconciled, named by its description, one tag',
    registerRow(
      {
        id: 'b',
        description: 'EFTPOS PURCHASE 0001',
        reconciliation: 'Unreconciled',
        tags: tags('shared'),
        postings: PAIR,
      },
      { headline },
    ),
  ],
  [
    'flagged, split and unbalanced, three tags, a long payee',
    registerRow(
      {
        id: 'c',
        metadata: payee('Generic Diner with a Name That Runs Past Any Column'),
        reconciliation: 'Flagged',
        balanced: false,
        tags: tags('recurring', 'person:me', 'shared'),
        postings: SPLIT,
      },
      { headline: [amount('-120.00')] },
    ),
  ],
  [
    'two commodities',
    registerRow(
      { id: 'd', metadata: payee('Currency Exchange'), postings: PAIR },
      { headline: [amount('-100.00'), amount('65.00', 'USD')] },
    ),
  ],
  [
    'a price under the amount',
    registerRow(
      { id: 'e', metadata: payee('Generic Broker'), postings: PAIR },
      { headline: [amount('10', 'ACME')], headline_price: { per_unit: amount('42.50') } },
    ),
  ],
  [
    'a transfer that cancels',
    registerRow(
      { id: 'f', metadata: payee('Own transfer'), postings: PAIR },
      { headline: [amount('0.00')] },
    ),
  ],
  ['no payee, no description, no amount', registerRow({ id: 'g' })],
];

const BALANCE: Balance = {
  amount: amount('1234.50'),
  axis: ['0' as DecimalString, '2000.00' as DecimalString],
};

const isFocal = ({ account }: Posting) => account.id === 'Assets :: Checking';
let expanded = $state('c');
</script>

<div class="showcase">
  {#each CASES as [caption, row] (caption)}
    <Specimen {caption}>
      <div class="list">
        <TransactionRow
          {row}
          {isFocal}
          balance={row.headline.length === 1 ? BALANCE : null}
          year={null}
          selected={row.transaction.id === 'b'}
          expanded={expanded === row.transaction.id}
          ontoggle={() => (expanded = expanded === row.transaction.id ? '' : row.transaction.id)}
        />
      </div>
    </Specimen>
  {/each}
  <Specimen caption="without a balance column, in a view of one year">
    <div class="list short">
      <TransactionRow
        row={registerRow(
          { id: 'h', metadata: payee('Generic Grocer'), postings: PAIR },
          { headline },
        )}
        {isFocal}
        year="2026"
        selected={false}
        expanded={false}
        ontoggle={() => {}}
      />
    </div>
  </Specimen>
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 24px;
  padding: 24px;
}

.list {
  container: txlist / inline-size;
  --bc-date-col: 80px;
}

.short { --bc-date-col: 44px; }
</style>
