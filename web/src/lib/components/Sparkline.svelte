<script lang="ts">
import type { Amount, SparkPoint } from '#lib/api/generated/contract.ts';
import { displayMetaFor } from '#lib/display-meta.ts';
import { useCurrencies } from '#lib/stores/currencies.svelte.ts';
import { formatAmount } from '#lib/wasm.ts';
import { areaPoints, heights, linePoints, type Point, plot } from './sparkline-geometry.ts';

interface Props {
  title: string;
  /** Oldest first, all in one commodity. */
  points: readonly SparkPoint[];
}

/**
 * Inflow (solid) and outflow (dashed) over time, on one scale. Pointing at the
 * chart reads out the nearest point.
 */
const { title, points }: Props = $props();

const HEIGHT = 52;
const TOP = 4;
const BOTTOM = HEIGHT - TOP;

const currencies = useCurrencies();
const uid = $props.id();
const series = $derived.by(() => {
  const [inflow = [], outflow = []] = heights(
    points.map((point) => point.inflow.value),
    points.map((point) => point.outflow.value),
  );
  // 100 wide, so an x is also a percentage.
  const box = { width: 100, top: TOP, bottom: BOTTOM };
  return [
    { name: 'inflow', tone: 'good', line: plot(inflow, box) },
    { name: 'outflow', tone: 'bad', line: plot(outflow, box) },
  ] as const;
});

let hovered = $state<number>();
const readout = $derived(hovered === undefined ? undefined : points[hovered]);

function point(event: MouseEvent & { currentTarget: HTMLElement }) {
  const { left, width } = event.currentTarget.getBoundingClientRect();
  if (width === 0) return;
  const steps = Math.max(points.length - 1, 0);
  const nearest = Math.round(((event.clientX - left) / width) * steps);
  hovered = Math.min(Math.max(nearest, 0), steps);
}

function text(amount: Amount): string {
  return formatAmount(amount, displayMetaFor(amount.currency_code, currencies.list), 'magnitude');
}
</script>

<!-- HTML, because the chart's stretch would squash an SVG circle. -->
{#snippet dot(tone: 'good' | 'bad', at: Point | undefined)}
  {#if at}
    <div
      class={['dot', tone]}
      style:left={`${at.x}%`}
      style:top={`${(at.y / HEIGHT) * 100}%`}
    ></div>
  {/if}
{/snippet}

<div class="sparkline">
  <div class="title">{title}</div>
  <div class="readout">
    {#if readout}
      {readout.label} — <span class="inflow">{text(readout.inflow)}</span> ·
      <span class="outflow">{text(readout.outflow)}</span>
    {/if}
  </div>
  <!-- biome-ignore lint/a11y/noStaticElementInteractions: the read-out only repeats the chart -->
  <div
    class="chart"
    role="presentation"
    onmousemove={point}
    onmouseleave={() => (hovered = undefined)}
  >
    <svg viewBox={`0 0 100 ${HEIGHT}`} preserveAspectRatio="none" aria-hidden="true">
      <defs>
        {#each series as { name, tone } (name)}
          <linearGradient
            id={`${uid}-${name}`}
            gradientUnits="userSpaceOnUse"
            x1="0"
            y1={TOP}
            x2="0"
            y2={BOTTOM}
          >
            <stop offset="0%" stop-color={`var(--bc-${tone})`} stop-opacity="0.3" />
            <stop offset="100%" stop-color={`var(--bc-${tone})`} stop-opacity="0" />
          </linearGradient>
        {/each}
      </defs>
      {#each series as { name, line } (name)}
        <polygon points={areaPoints(line, BOTTOM)} fill={`url(#${uid}-${name})`} />
      {/each}
      {#each series as { name, line } (name)}
        <polyline class={name} points={linePoints(line)} fill="none" />
      {/each}
      {#if hovered !== undefined && series[0].line[hovered]}
        {const { x } = $derived(series[0].line[hovered] ?? { x: 0 })}
        <line class="crosshair" x1={x} y1={TOP} x2={x} y2={BOTTOM} />
      {/if}
    </svg>
    {#each series as { name, tone, line } (name)}
      {@render dot(tone, line.at(-1))}
      {#if hovered !== undefined}
        {@render dot(tone, line[hovered])}
      {/if}
    {/each}
  </div>
  <div class="axis">
    {#each points as { label }, i (i)}
      <span>{label}</span>
    {/each}
  </div>
</div>

<style lang="scss">
.sparkline {
  display: flex;
  flex-direction: column;
  gap: var(--bc-space-2);
}

.title {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  color: var(--bc-ink-soft);
}

.readout {
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-caption);
  line-height: 1.2;
  color: var(--bc-ink-mute);
  height: 1.2em;
  overflow: hidden;
  white-space: nowrap;

  .inflow { color: var(--bc-good); }
  .outflow { color: var(--bc-bad); }
}

.chart {
  position: relative;
  width: 100%;
  cursor: crosshair;
}

svg {
  display: block;
  width: 100%;
  height: 52px; /* HEIGHT */
  overflow: visible;
}

polyline {
  stroke-width: 1.5;
  vector-effect: non-scaling-stroke;

  &.inflow { stroke: var(--bc-good); }

  &.outflow {
    stroke: var(--bc-bad);
    stroke-dasharray: 3 2;
    opacity: 0.85;
  }
}

.crosshair {
  stroke: var(--bc-ink-mute);
  stroke-width: 0.5;
  stroke-dasharray: 2 2;
  opacity: 0.6;
  vector-effect: non-scaling-stroke;
}

.dot {
  position: absolute;
  width: 5px;
  height: 5px;
  border-radius: 50%;
  transform: translate(-50%, -50%);
  pointer-events: none;

  &.good { background-color: var(--bc-good); }
  &.bad { background-color: var(--bc-bad); }
}

.axis {
  display: flex;
  justify-content: space-between;
  font-family: var(--bc-font-mono);
  font-size: var(--bc-text-eyebrow);
  color: var(--bc-ink-soft);
}
</style>
