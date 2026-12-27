<script lang="ts">
import type { ComponentProps } from 'svelte';
import { ApiError } from '#lib/api/generated/contract.ts';
import NewBudget from '#lib/budget/NewBudget.svelte';
import { provideSettings, settingsStore } from '#lib/stores/settings.svelte.ts';
import { assetNode } from '#lib/testing/accounts.ts';
import { loaded } from '#lib/testing/budget.ts';
import { idleWrite } from '#lib/testing/budget-write.ts';
import { provideEditing } from '#lib/testing/editing.ts';
import { SETTINGS } from '#lib/testing/settings.ts';
import Specimen from '../../../Specimen.svelte';

provideEditing();
provideSettings(settingsStore(SETTINGS));

const ACCOUNTS = loaded([
  assetNode('Expenses', { account_type: 'Expense' }),
  assetNode('Groceries', { account_type: 'Expense', parent_id: 'expenses' }),
]);
const LOST =
  'No answer came to the request to create the budget, so it may have gone through: ' +
  'network error. Check the budget before you try again.';

const CASES: readonly [caption: string, props: Partial<ComponentProps<typeof NewBudget>>][] = [
  ['ready', {}],
  ['accounts loading', { accounts: { value: undefined, error: undefined, busy: true } }],
  [
    'accounts failed',
    {
      accounts: {
        value: undefined,
        error: new ApiError({ kind: 'internal', detail: 'database is locked' }),
        busy: false,
      },
    },
  ],
  ['creating', { write: idleWrite('form', undefined, 'form') }],
  ['no answer', { write: idleWrite('form', LOST) }],
];
</script>

<div class="showcase">
  {#each CASES as [caption, props] (caption)}
    <Specimen {caption}>
      <NewBudget accounts={ACCOUNTS} tags={[]} write={idleWrite()} onclose={() => {}} {...props} />
    </Specimen>
  {/each}
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 32px;
  padding: 24px;
  max-width: 480px;
}
</style>
