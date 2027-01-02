<script lang="ts">
import type { DecimalString, ReportChart, ReportChartKind } from '#lib/api/generated/contract.ts';
import { amountTone, displayMetaFor } from '#lib/display-meta.ts';
import { useCurrencies } from '#lib/stores/currencies.svelte.ts';
import { chartScale, chartShares, formatAmount, percentText } from '#lib/wasm.ts';
import { cellText } from '../cell.ts';
import BarChart from './BarChart.svelte';
import ChartAxes from './ChartAxes.svelte';
import ChartData from './ChartData.svelte';
import { shareKey } from './colours.ts';
import { lineDash } from './geometry.ts';
import LineChart from './LineChart.svelte';
import ShareChart from './ShareChart.svelte';

interface Props {
  chart: ReportChart;
  /** The colour token of each label, from `seriesTokens`. */
  tokens: ReadonlyMap<string, string>;
}

/** One thing the legend names: a series, or a share. */
interface Entry {
  label: string;
  /** What the chart's `tokens` know it by. */
  key: string;
  percent?: string;
}

/** A report's chart, with its legend and its figures. */
const { chart, tokens }: Props = $props();

const KINDS: Record<ReportChartKind, string> = {
  bar: 'bar chart',
  stacked_bar: 'stacked bar chart',
  line: 'line chart',
  area: 'area chart',
  pie: 'pie chart',
  split_bar: 'split bar chart',
};

const currencies = useCurrencies();
const divided = $derived(chart.kind === 'pie' || chart.kind === 'split_bar');
const lines = $derived(chart.kind === 'line' || chart.kind === 'area');
/** Only the title says what a divided whole is, so its series stands in for one. */
const title = $derived(chart.title ?? ((divided && chart.series[0]?.label) || null));
const name = $derived(
  title === null ? `Untitled ${KINDS[chart.kind]}` : `${title}, ${KINDS[chart.kind]}`,
);
const stacked = $derived(chart.kind === 'stacked_bar');

const plot = $derived.by(() => {
  const values = chart.series.map(({ points }) => points.map(({ y }) => y));
  if (values.flat().every((y) => amountTone(y) === 'neutral')) return null;
  if (divided) {
    const shares = chartShares(values.flat());
    return shares && { shares };
  }
  const scale = chartScale(values, stacked);
  return scale && { scale };
});

const entries = $derived.by((): Entry[] => {
  if (plot === null) return [];
  if ('scale' in plot) return chart.series.map(({ label }) => ({ label, key: label }));
  const cells = chart.series.flatMap(({ points }) => points.map(({ x }) => x));
  return cells.map((cell, i) => ({
    label: cellText(cell, currencies.list),
    key: shareKey(cell),
    percent: percentText((plot.shares[i] ?? 0).toFixed(10) as DecimalString),
  }));
});
const colours = $derived(entries.map(({ key }) => `var(${tokens.get(key) ?? '--bc-ink-mute'})`));

/** An end of the value axis, with a sign only when it is negative. */
function axisText(value: DecimalString): string {
  if (chart.unit === null) return value;
  const amount = { value, currency_code: chart.unit };
  const meta = displayMetaFor(chart.unit, currencies.list);
  return formatAmount(amount, meta, 'compact').replace(/^\+/, '');
}

/** The widths of a position that keep each of its bars visible, and none of them huge. */
function barSlot() {
  const bars = stacked ? 1 : chart.series.length;
  return { min: 10 * bars, max: Math.max(88, 40 * bars) };
}
</script>

<div class="chart">
  {#if title !== null}
    <p class="title">{title}</p>
  {/if}

  {#if plot === null}
    <p class="empty">// nothing to plot</p>
  {:else}
    <div class={['figure', chart.kind === 'pie' && 'beside']}>
      {#if 'shares' in plot}
        <ShareChart label={name} shares={plot.shares} pie={chart.kind === 'pie'} {colours} />
      {:else}
        {const { scale } = $derived(plot)}
        <ChartAxes
          label={name}
          min={axisText(scale.min)}
          max={axisText(scale.max)}
          xs={chart.series[0]?.points.map(({ x }) => cellText(x, currencies.list)) ?? []}
          {...lines ? {} : { slot: barSlot() }}
        >
          {#if lines}
            <LineChart label={name} {scale} filled={chart.kind === 'area'} {colours} />
          {:else}
            <BarChart label={name} {scale} {stacked} {colours} />
          {/if}
        </ChartAxes>
      {/if}

      <ul aria-label="Legend">
        {#each entries as { label, percent }, i (i)}
          <li>
            <svg
              viewBox={`0 0 ${lines ? 32 : 10} 10`}
              width={lines ? 32 : 10}
              height="10"
              aria-hidden="true"
              style:color={colours[i]}
            >
              {#if lines}
                <line x1="0" x2="32" y1="5" y2="5" stroke-dasharray={lineDash(i)} />
              {:else}
                <rect width="10" height="10" />
              {/if}
            </svg>
            <span class="label">{label || '—'}</span>
            {#if percent !== undefined}
              <span class="percent">{percent}</span>
            {/if}
          </li>
        {/each}
      </ul>
    </div>
  {/if}

  <ChartData {chart} {name} />
</div>

<style lang="scss">
.chart {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-5);
  padding: var(--bc-space-6);
  background: var(--bc-surface);
  border: 1px solid var(--bc-border);
  border-radius: var(--bc-radius-card);
}

.title {
  font-size: var(--bc-text-label);
  font-weight: 600;
  overflow-wrap: anywhere;
}

.empty {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-data);
  color: var(--bc-ink-soft);
}

.figure {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-4);
}

.beside {
  flex-flow: row wrap;
  align-items: center;

  ul { flex-direction: column; }
}

ul {
  display: flex;
  flex-wrap: wrap;
  gap: var(--bc-space-2) var(--bc-space-6);
  min-width: 0;
  padding: 0;
  margin: 0;
  list-style: none;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-data);
  color: var(--bc-ink);
}

li {
  display: flex;
  align-items: center;
  gap: var(--bc-space-2);
  min-width: 0;
}

svg {
  flex: none;
  fill: currentColor;
}

line {
  stroke: currentColor;
  stroke-width: 2;
}

.label {
  min-width: 0;
  overflow-wrap: anywhere;
}

.percent {
  color: var(--bc-ink-soft);
  font-variant-numeric: tabular-nums;
}
</style>
