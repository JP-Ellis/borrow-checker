<script lang="ts">
import type { NativePeriodRow } from '#lib/api/generated/contract.ts';
import StatusPill from '#lib/components/StatusPill.svelte';
import { useCurrencies } from '#lib/stores/currencies.svelte.ts';
import { formatPercent } from '#lib/wasm.ts';
import { fill } from './bar.ts';
import type { Loaded } from './requests.svelte.ts';
import { moneyText, unvaluedLabel, verdictColour } from './text.ts';
import { useBudgetView } from './view.svelte.ts';

interface Props {
  periods: Loaded<NativePeriodRow[]>;
  /** The nesting depth of the row above. */
  depth: number;
}

/** A budget's own periods, each in that period's currency. */
const { periods, depth }: Props = $props();

const view = useBudgetView();
const currencies = useCurrencies();

function actualText({ spent, effective_target, ratio }: NativePeriodRow): string {
  if (view.percentages && effective_target !== null) return formatPercent(ratio);
  return spent === null ? '—' : moneyText(spent, currencies.list);
}
</script>

{#if periods.error}
  <div class="notice error">Error: {periods.error.message}</div>
{:else if periods.value === undefined}
  <div class="notice">Loading periods…</div>
{:else}
  <div class={{ busy: periods.busy }} aria-busy={periods.busy}>
    {#each periods.value as period (period.period_start)}
      {const unvalued = $derived(unvaluedLabel(period.unvalued))}
      {const colour = $derived(verdictColour(period.verdict))}
      <div class="period" style:--depth={depth}>
        <span style:color={colour}>{period.label}</span>
        <div class="track">
          <div
            class={['fill', period.verdict === null && 'unjudged']}
            style:background={colour}
            style:width={`${fill(period)}%`}
          ></div>
        </div>
        <span class="amount">{actualText(period)}</span>
        <span class="amount"
          >{period.effective_target
            ? moneyText(period.effective_target, currencies.list)
            : ''}</span
        >
        {#if unvalued !== null}
          <span class="unvalued"><StatusPill label={unvalued} tone="warn" /></span>
        {/if}
      </div>
    {/each}
  </div>
{/if}

<style lang="scss">
@use 'tokens/breakpoints' as bp;
@use 'columns';

.period {
  @include columns.columns;

  align-items: center;
  padding: var(--bc-space-2) var(--bc-space-4) var(--bc-space-2)
    calc(var(--bc-space-8) + var(--depth) * var(--bc-space-4));
  border-bottom: 1px solid var(--bc-border);
  background: var(--bc-bg);
  font-size: var(--bc-text-caption);

  &:hover { background: var(--bc-surface-alt); }
}

.track {
  height: 3px;
  background: var(--bc-surface-alt);
  border-radius: 2px;
  overflow: hidden;

  @media (max-width: #{bp.$bp-md - 1px}) {
    display: none;
  }
}

.fill { height: 100%; }
.unjudged { opacity: 0.4; }

.amount {
  text-align: right;
  font-family: var(--bc-font-mono);
}

.unvalued {
  grid-column: 1 / -1;
  justify-self: start;
  margin-top: var(--bc-space-1);
}

.notice {
  padding: var(--bc-space-1) var(--bc-space-4);
  font-size: var(--bc-text-caption);
  color: var(--bc-ink-mute);
}

.error { color: var(--bc-bad); }

/* The delay keeps a quick reply from flickering. */
.busy {
  opacity: 0.4;
  transition: opacity var(--bc-duration-fast) var(--bc-ease-out) 150ms;
}
</style>
