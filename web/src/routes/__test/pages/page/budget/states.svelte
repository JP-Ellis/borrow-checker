<script lang="ts">
import type { ComponentProps } from 'svelte';
import { ApiError } from '#lib/api/generated/contract.ts';
import Budget from '#lib/budget/Budget.svelte';
import { BudgetView, provideBudgetView } from '#lib/budget/view.svelte.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { provideSettings, settingsStore } from '#lib/stores/settings.svelte.ts';
import {
  accountNode,
  budgetOverviewOf,
  budgetSummary,
  decimal,
  loaded,
  spentNode,
} from '#lib/testing/budget.ts';
import { SETTINGS } from '#lib/testing/settings.ts';
import Specimen from '../../../Specimen.svelte';

provideCurrencies({ list: [], refresh: () => {} });
provideSettings(settingsStore(SETTINGS));
provideBudgetView(new BudgetView());

const TREE = budgetOverviewOf(
  [
    accountNode('Expenses', [
      spentNode('Groceries', '416.00', '800.00', { verdict: 'good' }),
      spentNode('Dining', '680.00', '800.00', { verdict: 'warn' }),
    ]),
  ],
  { summary: budgetSummary({ warn: 1, green: 1 }), elapsed_fraction: decimal('0.6') },
);
const REFUSED = new ApiError({
  kind: 'query',
  detail: [{ start: 0, end: 1, message: "unclosed '('" }],
});

const CASES: readonly [caption: string, props: ComponentProps<typeof Budget>][] = [
  ['loading', { overview: { value: undefined, error: undefined, busy: true }, query: '' }],
  [
    'a filter the server refused',
    { overview: { value: undefined, error: REFUSED, busy: false }, query: '(open' },
  ],
  ['no budgets', { overview: loaded(budgetOverviewOf([])), query: '' }],
  ['loaded, under a filter it ignores', { overview: loaded(TREE), query: 'date:2026' }],
  [
    'a reload that failed',
    {
      overview: {
        ...loaded(TREE),
        error: new ApiError({ kind: 'internal', detail: 'database is locked' }),
      },
      query: '',
    },
  ],
  ['reloading', { overview: { ...loaded(TREE), busy: true }, query: '' }],
];
</script>

<div class="showcase">
  {#each CASES as [caption, props] (caption)}
    <Specimen {caption}><Budget {...props} /></Specimen>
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
