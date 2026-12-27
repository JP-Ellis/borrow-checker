<script lang="ts">
import type { Amount, BudgetTreeNode } from '#lib/api/generated/contract.ts';
import BudgetTree from '#lib/budget/BudgetTree.svelte';
import { BudgetView, provideBudgetView } from '#lib/budget/view.svelte.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { amount } from '#lib/testing/accounts.ts';
import { accountNode, budgetNode, decimal, leftoverNode, spentNode } from '#lib/testing/budget.ts';
import Specimen from '../../../Specimen.svelte';

provideCurrencies({ list: [], refresh: () => {} });
provideBudgetView(new BudgetView());

const food = spentNode('Food', '612.00', '800.00', {
  claimed: decimal('581.00'),
  unallocated: decimal('31.00'),
  verdict: 'warn',
  children: [
    spentNode('Dining', '150.00', '200.00', { verdict: 'good' }),
    spentNode('Groceries', '431.00', '500.00', { verdict: 'good' }),
    leftoverNode('unallocated', 'food', {
      actual: [amount('31.00')],
      target: amount('100.00'),
      unallocated: decimal('31.00'),
      verdict: 'good',
    }),
  ],
});
const pets = accountNode(
  'Pets',
  [
    spentNode('Grooming', '95.00', '80.00', { verdict: 'bad' }),
    leftoverNode('unbudgeted', 'pets', {
      actual: [amount('120.00')],
      unbudgeted: decimal('120.00'),
    }),
  ],
  {
    actual: [amount('215.00')],
    target: amount('80.00'),
    claimed: decimal('95.00'),
    unbudgeted: decimal('120.00'),
    worst_descendant: 'bad',
  },
);
const expenses = accountNode('Expenses', [food, pets], {
  actual: [amount('827.00')],
  target: amount('880.00'),
  claimed: decimal('676.00'),
  unallocated: decimal('31.00'),
  unbudgeted: decimal('120.00'),
  worst_descendant: 'bad',
});
const income = accountNode(
  'Income',
  [
    spentNode('Salary', '-3188.00', '-6500.00', { intent: 'goal', verdict: 'good' }),
    spentNode('Interest', '-222.00', '-493.15', { intent: 'estimate', verdict: 'warn' }),
  ],
  {
    actual: [amount('-3410.00')],
    target: amount('-6993.15'),
    claimed: decimal('-3410.00'),
    worst_descendant: 'warn',
  },
);

const totals: Amount[] = [amount('300.00'), amount('99.00', 'CHF'), amount('123.00', 'USD')];
const native = accountNode(
  'Expenses',
  [budgetNode('Food'), leftoverNode('unbudgeted', 'expenses', { actual: totals })],
  { actual: totals, mixed: true },
);

const TREES: readonly [caption: string, nodes: BudgetTreeNode[]][] = [
  ['No rows', []],
  ['Leftovers, an overrun and income, halfway through the window', [expenses, income]],
  ['Native unbudgeted totals', [native]],
];
</script>

<div class="showcase">
  {#each TREES as [caption, nodes] (caption)}
    <section aria-label={caption}>
      <Specimen {caption}><BudgetTree {nodes} elapsed={decimal('0.5')} /></Specimen>
    </section>
  {/each}
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 32px;
  padding: 24px;
}
</style>
