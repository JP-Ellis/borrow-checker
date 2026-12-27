<script lang="ts">
import type { Period } from '#lib/api/generated/contract.ts';
import PeriodEditor from '#lib/budget/PeriodEditor.svelte';
import { FALLBACK_PERIOD_DEFAULTS } from '#lib/period.ts';
import { provideSettings, settingsStore } from '#lib/stores/settings.svelte.ts';
import { SETTINGS } from '#lib/testing/settings.ts';
import { type PeriodDraft, periodDraft } from '#lib/wasm.ts';
import Specimen from '../../../Specimen.svelte';

provideSettings(settingsStore(SETTINGS));

const MONTHLY: Period = { type: 'monthly' };
const draft = (period: Period) => periodDraft(period, FALLBACK_PERIOD_DEFAULTS);
const keep = () => {};

let live = $state.raw(draft(MONTHLY));

const CASES: readonly [caption: string, draft: PeriodDraft][] = [
  ['a fortnight from its anchor', draft({ type: 'fortnightly', anchor: '2026-06-05' })],
  ['a fortnight with no anchor', { ...draft(MONTHLY), kind: 'fortnightly', anchor: '' }],
  ['a financial year', draft({ type: 'financial_year', start_month: 7, start_day: 1 })],
  [
    'a day that not every month has',
    {
      ...draft({ type: 'financial_quarter', start_month: 7, start_day: 1 }),
      start_day: '31',
    },
  ],
  ['custom', draft({ type: 'custom', days: null, weeks: 6, months: null })],
  ['custom, left empty', { ...draft(MONTHLY), kind: 'custom', days: '', weeks: '', months: '' }],
];
</script>

<div class="showcase">
  <Specimen caption="live">
    <PeriodEditor draft={live} original={MONTHLY} onchange={(next) => (live = next)} />
  </Specimen>
  {#each CASES as [caption, draft] (caption)}
    <Specimen {caption}><PeriodEditor {draft} original={MONTHLY} onchange={keep} /></Specimen>
  {/each}
  <Specimen caption="disabled">
    <PeriodEditor
      draft={draft({ type: 'fortnightly', anchor: '2026-06-05' })}
      original={MONTHLY}
      onchange={keep}
      disabled
    />
  </Specimen>
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 24px;
  padding: 24px;
  max-width: 320px;
}
</style>
