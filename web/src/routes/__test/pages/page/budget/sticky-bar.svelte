<script lang="ts">
import BudgetBar from '#lib/budget/BudgetBar.svelte';
import { BudgetView, provideBudgetView } from '#lib/budget/view.svelte.ts';
import { provideSettings, settingsStore } from '#lib/stores/settings.svelte.ts';
import { budgetOverviewOf, budgetSummary, loaded } from '#lib/testing/budget.ts';
import { SETTINGS } from '#lib/testing/settings.ts';
import Specimen from '../../../Specimen.svelte';

provideSettings(settingsStore(SETTINGS));
const view = provideBudgetView(new BudgetView());
view.show({ type: 'weekly' }, '2026-06-15');

const summary = (red: number, warn: number, green: number) =>
  loaded(budgetOverviewOf([], { summary: budgetSummary({ red, warn, green }) }));
</script>

<div class="showcase">
  <Specimen caption="loading">
    <BudgetBar overview={{ value: undefined, error: undefined, busy: true }} />
  </Specimen>
  <Specimen caption="every verdict"><BudgetBar overview={summary(2, 1, 4)} /></Specimen>
  <Specimen caption="nothing over"><BudgetBar overview={summary(0, 0, 6)} /></Specimen>
  <Specimen caption="no budgets"><BudgetBar overview={summary(0, 0, 0)} /></Specimen>
</div>

<style lang="scss">
.showcase {
  display: flex;
  flex-direction: column;
  gap: 32px;
  padding: 24px;
}
</style>
