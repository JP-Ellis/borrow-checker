<script lang="ts">
import type { BudgetOverview } from '#lib/api/generated/contract.ts';
import PeriodNav from '#lib/components/PeriodNav.svelte';
import type { Loaded } from '#lib/requests.svelte.ts';
import { verdictLine } from './text.ts';
import { useBudgetView } from './view.svelte.ts';

/** The window and the verdicts on one line, which stays in view. */
const { overview }: { overview: Loaded<BudgetOverview> } = $props();

const view = useBudgetView();
const summary = $derived(overview.error ? undefined : overview.value?.summary);
</script>

<div class="bar">
  <PeriodNav period={view.period} start={view.start} onchange={view.show} compact />
  <span class="verdicts">{summary ? verdictLine(summary) : '–'}</span>
</div>

<style lang="scss">
.bar {
  position: sticky;
  top: var(--bc-topbar-height);
  z-index: var(--bc-z-raised);
  display: flex;
  align-items: center;
  gap: var(--bc-space-2);
  padding: var(--bc-space-2) var(--bc-space-6);
  background: var(--bc-surface);
  border-bottom: 1px solid var(--bc-border);
  box-shadow: var(--bc-shadow-sticky);
}

.verdicts {
  margin-left: auto;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  color: var(--bc-ink-soft);
}
</style>
