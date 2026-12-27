<script lang="ts">
import type { ComponentProps } from 'svelte';
import { ApiError } from '#lib/api/generated/contract.ts';
import NativePeriodList from '#lib/budget/NativePeriodList.svelte';
import { BudgetView, provideBudgetView } from '#lib/budget/view.svelte.ts';
import { provideCurrencies } from '#lib/stores/currencies.svelte.ts';
import { amount } from '#lib/testing/accounts.ts';
import { loaded, nativePeriod } from '#lib/testing/budget.ts';
import Specimen from '../../../Specimen.svelte';

provideCurrencies({ list: [], refresh: () => {} });
provideBudgetView(new BudgetView());

const target = amount('800.00');
const WEEKS = [
  nativePeriod('2026-06-01', { spent: amount('124.00') }),
  nativePeriod('2026-06-08', {
    spent: amount('416.00'),
    effective_target: target,
    verdict: 'good',
  }),
  nativePeriod('2026-06-15', {
    spent: amount('680.00'),
    effective_target: target,
    verdict: 'warn',
  }),
  nativePeriod('2026-06-22', {
    spent: amount('960.00'),
    effective_target: target,
    verdict: 'bad',
  }),
  nativePeriod('2026-06-29', {
    label: '2026-06-29 (2 of 7 days)',
    spent: amount('120.00'),
    effective_target: amount('228.57'),
    verdict: 'good',
    unvalued: [amount('45.00', 'USD')],
  }),
];

const CASES: readonly [
  caption: string,
  periods: ComponentProps<typeof NativePeriodList>['periods'],
][] = [
  ['loading', { value: undefined, error: undefined, busy: true }],
  [
    'failed',
    {
      value: undefined,
      error: new ApiError({ kind: 'internal', detail: 'database is locked' }),
      busy: false,
    },
  ],
  ['no target, each verdict, and spend it could not value', loaded(WEEKS)],
];
</script>

<div class="showcase">
  {#each CASES as [caption, periods] (caption)}
    <Specimen {caption}><NativePeriodList {periods} depth={1} /></Specimen>
  {/each}
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 32px;
  padding: 24px;
  max-width: 900px;
}
</style>
