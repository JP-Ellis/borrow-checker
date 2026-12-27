<script lang="ts">
import type { ComponentProps } from 'svelte';
import RevisionForm from '#lib/budget/RevisionForm.svelte';
import { provideSettings, settingsStore } from '#lib/stores/settings.svelte.ts';
import { amount } from '#lib/testing/accounts.ts';
import { budgetRevision } from '#lib/testing/budget.ts';
import { idleWrite } from '#lib/testing/budget-write.ts';
import { provideEditing } from '#lib/testing/editing.ts';
import { SETTINGS } from '#lib/testing/settings.ts';
import Specimen from '../../../Specimen.svelte';

provideEditing();
provideSettings(settingsStore(SETTINGS));

const PLAIN = budgetRevision();
const EXPRESSION = budgetRevision({
  name: 'Food',
  target: amount('7.50'),
  target_expr: '(30.00 / 4)',
  period: { type: 'custom', days: null, weeks: 6, months: null },
  tag_filter: { id: 't1', path: 'person:alice' },
});

const CASES: readonly [caption: string, props: Partial<ComponentProps<typeof RevisionForm>>][] = [
  ['adding to a budget with nothing to copy', {}],
  ['adding, copied from the revision in force', { seed: PLAIN }],
  ['amending an expression', { revision: EXPRESSION }],
  ['saving', { revision: PLAIN, write: idleWrite('form', undefined, 'form') }],
  [
    'refused',
    {
      revision: PLAIN,
      write: idleWrite('form', "Couldn't save the revision: a revision starts on that date"),
    },
  ],
  ['changed elsewhere since it opened', { revision: PLAIN, stale: true }],
];
</script>

<div class="showcase">
  {#each CASES as [caption, props] (caption)}
    <Specimen {caption}>
      <RevisionForm
        budgetId="groceries"
        revision={null}
        defaultIntent="limit"
        tags={[{ id: 't1', path: 'person:alice' }]}
        write={idleWrite()}
        onclose={() => {}}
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
  max-width: 480px;
}
</style>
