<script lang="ts">
import type { BudgetOverview } from '#lib/api/generated/contract.ts';
import PeriodNav from '#lib/components/PeriodNav.svelte';
import StatusPill from '#lib/components/StatusPill.svelte';
import { useCurrencies } from '#lib/stores/currencies.svelte.ts';
import type { Loaded } from './requests.svelte.ts';
import { moneyText, unbudgetedByRoot, verdictColour, verdictCounts, verdictLine } from './text.ts';
import { useBudgetView } from './view.svelte.ts';

interface Props {
  overview: Loaded<BudgetOverview>;
  /** What the page ignores of the global filter, or `null`. */
  hint: string | null;
}

/** The window, how figures read, and a summary of the tree's verdicts. */
const { overview, hint }: Props = $props();

const view = useBudgetView();
const currencies = useCurrencies();
const summary = $derived(overview.error ? undefined : overview.value?.summary);
</script>

<header>
  <div class="controls">
    <PeriodNav period={view.period} start={view.start} onchange={view.show} />
    <button
      type="button"
      class={{ percentages: view.percentages }}
      onclick={() => (view.percentages = !view.percentages)}
    >
      {view.percentages ? '% target' : '$ value'}
    </button>
    {#if hint !== null}
      <span class="hint">{hint}</span>
    {/if}
  </div>

  <div class={['summary', overview.busy && 'busy']} aria-busy={overview.busy}>
    {#if summary === undefined}
      –
    {:else}
      <span class="verdicts">
        {#each verdictCounts(summary) as { verdict, text }, i (verdict)}
          {i > 0 ? ' · ' : ''}<span
            style:color={verdict === 'good' ? undefined : verdictColour(verdict)}
            >{text}</span
          >
        {:else}
          {verdictLine(summary)}
        {/each}
      </span>
      {#each unbudgetedByRoot(summary.unbudgeted) as { root, amounts } (root)}
        {const totals = $derived(
          amounts.map((amount) => moneyText(amount, currencies.list)).join(', '),
        )}
        <span class="unbudgeted">{`${totals} unbudgeted ${root.toLowerCase()}`}</span>
      {/each}
      {#if summary.has_unvalued}
        <StatusPill label="unvalued" tone="warn" />
      {/if}
    {/if}
  </div>
</header>

<style lang="scss">
@use 'mixins/interactive';

header {
  padding: var(--bc-space-4) var(--bc-space-6) 0;
  border-bottom: 1px solid var(--bc-border);
  background: var(--bc-surface);
}

.controls {
  display: flex;
  align-items: center;
  gap: var(--bc-space-2);
  margin-bottom: var(--bc-space-4);
}

button {
  background: none;
  border: 1px solid var(--bc-border);
  border-radius: var(--bc-radius-control);
  padding: var(--bc-space-1) var(--bc-space-3);
  font-family: var(--bc-font-mono);
  color: var(--bc-ink-mute);
  cursor: pointer;

  @include interactive.button-interactive();

  &.percentages {
    border-color: var(--bc-accent);
    color: var(--bc-accent);
  }
}

.hint {
  font-size: var(--bc-text-caption);
  font-style: italic;
  color: var(--bc-ink-mute);
  margin-left: auto;
}

.summary {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--bc-space-2) var(--bc-space-4);
  padding: var(--bc-space-3) 0;
  border-top: 1px solid var(--bc-border);
}

/* The delay keeps a quick reply from flickering. */
.busy {
  opacity: 0.4;
  transition: opacity var(--bc-duration-fast) var(--bc-ease-out) 150ms;
}

.verdicts {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-body);
  font-weight: 600;
}

.unbudgeted {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  color: var(--bc-ink-mute);
}
</style>
