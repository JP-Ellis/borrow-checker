<script lang="ts">
import type { BudgetOverview } from '#lib/api/generated/contract.ts';
import ErrorBanner from '#lib/components/ErrorBanner.svelte';
import { loadErrorText } from '#lib/load-error.ts';
import type { Loaded } from '#lib/requests.svelte.ts';
import BudgetBar from './BudgetBar.svelte';
import BudgetHeader from './BudgetHeader.svelte';
import BudgetTree from './BudgetTree.svelte';
import CreateBudget from './CreateBudget.svelte';
import { budgetFilter, inertHint } from './query.ts';

interface Props {
  overview: Loaded<BudgetOverview>;
  /** The global filter's query. */
  query: string;
}

/** The budgets of one window: a summary, and the tree in every state it loads through. */
const { overview, query }: Props = $props();

let creating = $state(false);
const failure = $derived(
  overview.error &&
    loadErrorText('Error loading budgets', overview.error, budgetFilter(query)?.query ?? ''),
);
</script>

<div class="budget">
  <BudgetHeader {overview} hint={inertHint(query)} />
  <BudgetBar {overview} />
  {#if creating}
    <div class="create"><CreateBudget onclose={() => (creating = false)} /></div>
  {/if}
  <div class="content">
    {#if failure !== undefined}
      <div class="failed">
        <ErrorBanner
          message={overview.value === undefined
            ? failure
            : `${failure}. The figures below are from before it.`}
        />
      </div>
    {/if}
    {#if overview.value !== undefined}
      <div class={{ busy: overview.busy }} aria-busy={overview.busy}>
        {#if overview.value.nodes.length === 0}
          <div class="notice empty">
            <p>// no budgets yet</p>
            {@render add()}
          </div>
        {:else}
          <div class="toolbar">{@render add()}</div>
          <BudgetTree nodes={overview.value.nodes} elapsed={overview.value.elapsed_fraction} />
        {/if}
      </div>
    {:else if failure === undefined}
      <div class="notice">Loading budgets…</div>
    {/if}
  </div>
</div>

{#snippet add()}
  <button type="button" onclick={() => (creating = true)}>New budget</button>
{/snippet}

<style lang="scss">
@use 'form';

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

.empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: var(--bc-space-3);
}

p { margin: 0; }

.toolbar { padding: var(--bc-space-2) var(--bc-space-6); }

.create {
  max-width: 480px;
  max-height: 100%;
  overflow-y: auto;
  padding: var(--bc-space-3) var(--bc-space-6);
}

button { @include form.button; }

/* The delay keeps a quick reply from flickering. */
.busy {
  opacity: 0.4;
  transition: opacity var(--bc-duration-fast) var(--bc-ease-out) 150ms;
}
</style>
