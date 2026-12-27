<script lang="ts">
import type { BudgetOverview } from '#lib/api/generated/contract.ts';
import ErrorBanner from '#lib/components/ErrorBanner.svelte';
import { loadErrorText } from '#lib/load-error.ts';
import BudgetBar from './BudgetBar.svelte';
import BudgetHeader from './BudgetHeader.svelte';
import BudgetTree from './BudgetTree.svelte';
import { budgetFilter, inertHint } from './query.ts';
import type { Loaded } from './requests.svelte.ts';

interface Props {
  overview: Loaded<BudgetOverview>;
  /** The global filter's query. */
  query: string;
}

/** The budgets of one window: a summary, and the tree in every state it loads through. */
const { overview, query }: Props = $props();
</script>

<div class="budget">
  <BudgetHeader {overview} hint={inertHint(query)} />
  <BudgetBar {overview} />
  <div class="content">
    {#if overview.error}
      <div class="failed">
        <ErrorBanner
          message={loadErrorText(
            'Error loading budgets',
            overview.error,
            budgetFilter(query)?.query ?? '',
          )}
        />
      </div>
    {:else if overview.value === undefined}
      <div class="notice">Loading budgets…</div>
    {:else if overview.value.nodes.length === 0}
      <div class="notice empty">// no budgets yet</div>
    {:else}
      <div class={{ busy: overview.busy }} aria-busy={overview.busy}>
        <BudgetTree nodes={overview.value.nodes} elapsed={overview.value.elapsed_fraction} />
      </div>
    {/if}
  </div>
</div>

<style lang="scss">
.budget {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
}

.content {
  flex: 1;
  overflow-y: auto;
  min-height: 0;
}

.failed { margin: var(--bc-space-4) var(--bc-space-6); }

.notice {
  padding: var(--bc-space-8) var(--bc-space-6);
  color: var(--bc-ink-mute);
  font-size: var(--bc-text-body);
  font-family: var(--bc-font-mono);
}

.empty { text-align: center; }

/* The delay keeps a quick reply from flickering. */
.busy {
  opacity: 0.4;
  transition: opacity var(--bc-duration-fast) var(--bc-ease-out) 150ms;
}
</style>
