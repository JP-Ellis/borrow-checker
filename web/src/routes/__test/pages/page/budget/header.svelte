<script lang="ts">
import type { ComponentProps } from 'svelte';
import BudgetHeader from '#lib/budget/BudgetHeader.svelte';
import { BudgetView, provideBudgetView } from '#lib/budget/view.svelte.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { provideSettings, settingsStore } from '#lib/stores/settings.svelte.ts';
import { amount } from '#lib/testing/accounts.ts';
import { budgetOverviewOf, budgetSummary, loaded } from '#lib/testing/budget.ts';
import { SETTINGS } from '#lib/testing/settings.ts';
import Specimen from '../../../Specimen.svelte';

provideCurrencies({ list: [], refresh: () => {} });
provideSettings(settingsStore(SETTINGS));
const view = provideBudgetView(new BudgetView());
view.show({ type: 'weekly' }, '2026-06-15');

const summary = (patch: Parameters<typeof budgetSummary>[0]) =>
  loaded(budgetOverviewOf([], { summary: budgetSummary(patch) }));

const CASES: readonly [caption: string, props: ComponentProps<typeof BudgetHeader>][] = [
  ['loading', { overview: { value: undefined, error: undefined, busy: true }, hint: null }],
  [
    'every verdict, one root with unbudgeted spend',
    {
      overview: summary({
        red: 1,
        warn: 2,
        green: 5,
        unbudgeted: [['Expenses', amount('187.55')]],
      }),
      hint: null,
    },
  ],
  [
    'unbudgeted spend in two currencies',
    {
      overview: summary({
        green: 2,
        unbudgeted: [
          ['Expenses', amount('300.00')],
          ['Expenses', amount('123.00', 'USD')],
          ['Income', amount('-50.00')],
        ],
      }),
      hint: null,
    },
  ],
  ['unvalued spend', { overview: summary({ green: 5, has_unvalued: true }), hint: null }],
  [
    'no budgets, under a filter it ignores',
    {
      overview: summary({}),
      hint: 'Date and balance filters don’t apply to budgets — ignoring date:2026; using the selected period.',
    },
  ],
];
</script>

<div class="showcase">
  {#each CASES as [caption, props] (caption)}
    <Specimen {caption}><BudgetHeader {...props} /></Specimen>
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
