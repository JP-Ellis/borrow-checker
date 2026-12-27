<script lang="ts">
import type { ComponentProps } from 'svelte';
import BudgetRow from '#lib/budget/BudgetRow.svelte';
import { BudgetView, provideBudgetView } from '#lib/budget/view.svelte.ts';
import { FALLBACK_PERIOD_DEFAULTS } from '#lib/period.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { FilterStore, provideFilter } from '#lib/stores/filter.svelte.ts';
import { amount } from '#lib/testing/accounts.ts';
import { accountNode, budgetNode, decimal, leftoverNode, spentNode } from '#lib/testing/budget.ts';
import { provideWriteEpoch, WriteEpoch } from '#lib/write-epoch.svelte.ts';
import Specimen from '../../../Specimen.svelte';

provideCurrencies({ list: [], refresh: () => {} });
// A row that lists its own periods asks the server for them.
provideWriteEpoch(new WriteEpoch());
provideFilter(
  new FilterStore(
    () => ({ pathname: '/budget', search: '' }),
    () => {},
    FALLBACK_PERIOD_DEFAULTS,
  ),
);
const view = provideBudgetView(new BudgetView());

const food = budgetNode('Food', { account_id: 'food', target: amount('800.00') });
const tagged = { id: 't-anna', path: 'person:anna' };

type Row = Pick<ComponentProps<typeof BudgetRow>, 'node' | 'parent'>;
const CASES: readonly [caption: string, row: Row][] = [
  [
    'on track',
    {
      node: spentNode('Groceries', '416.00', '800.00', { verdict: 'good', ratio: decimal('0.52') }),
      parent: food,
    },
  ],
  [
    'near its limit',
    {
      node: spentNode('Dining', '680.00', '800.00', { verdict: 'warn', ratio: decimal('0.85') }),
      parent: food,
    },
  ],
  [
    'over its limit',
    {
      node: spentNode('Transport', '960.00', '800.00', { verdict: 'bad', ratio: decimal('1.2') }),
      parent: food,
    },
  ],
  [
    'nothing spent',
    {
      node: spentNode('Entertainment', '0.00', '500.00', { verdict: 'good', ratio: decimal('0') }),
      parent: food,
    },
  ],
  [
    'no target',
    { node: budgetNode('Subscriptions', { actual: [amount('249.00')] }), parent: food },
  ],
  [
    'a target from an expression',
    {
      node: spentNode('Rent', '1500.00', '2000.00', { verdict: 'good', target_expr: '24000 / 12' }),
      parent: food,
    },
  ],
  [
    'a tag of the row above',
    {
      node: spentNode('anna', '40.00', '100.00', {
        account_id: 'food',
        tag_filter: tagged,
        verdict: 'good',
      }),
      parent: food,
    },
  ],
  [
    'spend it could not value',
    {
      node: spentNode('Imports', '120.00', '500.00', {
        verdict: 'good',
        unvalued: [amount('45.00', 'USD')],
      }),
      parent: food,
    },
  ],
  [
    'every other warning',
    {
      node: spentNode('Household', '300.00', '400.00', {
        verdict: 'warn',
        double_counted: true,
        over_allocated: true,
        sign_flip: true,
      }),
      parent: food,
    },
  ],
  [
    'a target that changes currency',
    { node: budgetNode('Overseas Pantry', { mixed: true, has_mixed_period: true }), parent: food },
  ],
  [
    'unbudgeted spend in two currencies',
    {
      node: leftoverNode('unbudgeted', 'vehicle', {
        actual: [amount('300.00'), amount('123.00', 'USD')],
      }),
      parent: food,
    },
  ],
  [
    'a type root over two budgets',
    {
      node: accountNode(
        'Expenses',
        [
          spentNode('Fuel', '120.00', '150.00', { verdict: 'good' }),
          leftoverNode('unbudgeted', 'expenses', {
            actual: [amount('40.00')],
            unbudgeted: decimal('40.00'),
          }),
        ],
        {
          actual: [amount('160.00')],
          target: amount('150.00'),
          claimed: decimal('120.00'),
          unbudgeted: decimal('40.00'),
          worst_descendant: 'good',
        },
      ),
      parent: null,
    },
  ],
];
</script>

<div class="showcase">
  <label><input type="checkbox" bind:checked={view.percentages}> % target</label>
  {#each CASES as [caption, row] (caption)}
    <Specimen {caption}>
      <BudgetRow {...row} depth={row.parent === null ? 0 : 1} elapsed={decimal('0.6')} />
    </Specimen>
  {/each}
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 24px;
  padding: 24px;
  max-width: 900px;
}
</style>
